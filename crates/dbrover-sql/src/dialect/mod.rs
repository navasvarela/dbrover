//! Everything that differs between SQL dialects, in one place: the lexer's rules, how scripts
//! split into statements, the `sqlparser` dialect, the built-in functions, how to explain a
//! statement, quoting and the catalog's system names.
//!
//! The rest of the crate asks a [`Dialect`] for these facts instead of matching on it, so a
//! new dialect is a new variant here, its rows in each method and, if its lexical rules are
//! new, the lexer code that applies them.

mod capabilities;
mod functions;
mod value_content;
mod value_kind;

pub(crate) use value_kind::unwrap_clickhouse;

pub use capabilities::{
    Capabilities, ForeignKeySwitch, SchemaCreation, TableChange, UserModel, ViewReplacement,
};

use dbrover_core::{BareNames, ManagedService, QuoteEscape, Quoting, RoutineNames, ServerInfo};
use dbrover_plan::PlanFormat;
use sqlparser::dialect::{
    BigQueryDialect, ClickHouseDialect, DatabricksDialect, DuckDbDialect, GenericDialect,
    MsSqlDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect, SnowflakeDialect,
};

use crate::ParameterBinding;

/// The SQL flavour of a data source.
///
/// A closed enum, like `DriverKind`: see `docs/adr/0002-native-drivers-behind-a-trait.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    Sqlite,
    /// MySQL and MariaDB, which one driver serves; their differences depend on the server's
    /// version, which only a connection knows.
    Mysql,
    /// Microsoft SQL Server and Azure SQL: Transact-SQL.
    SqlServer,
    /// DuckDB, whose parser derives from PostgreSQL's.
    DuckDb,
    ClickHouse,
    /// CQL, the Cassandra Query Language, for Apache Cassandra and ScyllaDB. It lexes and
    /// splits like SQL, but `sqlparser` has no dialect for it, so its statements are classified
    /// by a reader of their own (`classify::cql`) and checked by the server alone.
    Cassandra,
    /// Trino's SQL, which Starburst and Presto speak too, and Amazon Athena, whose engine is
    /// Trino's (`docs/cloud-data.md`, C3). Athena's DDL is Hive's, with backquoted names.
    Trino,
    /// GoogleSQL, BigQuery's SQL (`docs/cloud-data.md`, C4): names in backquotes that may hold
    /// a whole `project.dataset.table` path, strings in either quote, and a procedural
    /// language of `BEGIN … END`, `IF`, loops and variables.
    BigQuery,
    /// Snowflake's SQL (`docs/cloud-data.md`, C5): names in double quotes, unquoted ones
    /// folded to upper case, `$$` strings that hold procedures' bodies, `//` comments, and
    /// Snowflake Scripting's blocks of `DECLARE … BEGIN … END`.
    Snowflake,
    /// Databricks SQL, Spark SQL as Databricks's SQL warehouses speak it (`docs/cloud-data.md`,
    /// C6): names in backquotes, matched whatever their case and kept in lower case by Unity
    /// Catalog, strings in either quote with backslash escapes, and Delta Lake's statements
    /// (`MERGE`, `OPTIMIZE`, `VACUUM`, `RESTORE`).
    Databricks,
}

/// Names in backquotes, and strings in which a backslash escapes: MySQL's quoting, which the
/// other dialects with such names differ from in how they write a quote.
const BACKTICK_QUOTING: Quoting = Quoting {
    identifier_open: '`',
    identifier_close: '`',
    identifier_escape: QuoteEscape::Doubled,
    backslash_escapes: true,
    string_prefix: "",
    bare_names: BareNames::Lowercase,
    quote_escape: QuoteEscape::Doubled,
    routine_names: RoutineNames::Stored,
};

/// The lexical rules that differ between dialects. Strings in `'…'`, `--` line comments and
/// `/* … */` block comments are common to every dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LexicalRules {
    /// `E'…'` strings, in which a backslash escapes the next character.
    pub escape_strings: bool,
    /// Whether a backslash escapes the next character in every `'…'` (and `"…"`) string, as
    /// in MySQL's default SQL mode.
    pub backslash_escapes: bool,
    /// Whether `"…"` is a string, as in MySQL without `ANSI_QUOTES`, rather than an
    /// identifier.
    pub double_quoted_strings: bool,
    /// `$tag$ … $tag$` strings.
    pub dollar_quoting: bool,
    /// `$` inside identifiers after their first character.
    pub dollar_in_identifiers: bool,
    /// Whether `/* /* */ */` is one comment, rather than ending at the first `*/`.
    pub nested_block_comments: bool,
    /// `# …` line comments.
    pub hash_comments: bool,
    /// `// …` line comments.
    pub slash_comments: bool,
    /// Whether `--` starts a comment only before whitespace, as in MySQL, where `1--1` is
    /// arithmetic.
    pub dash_comments_need_space: bool,
    /// `` `backtick` `` identifiers.
    pub backtick_identifiers: bool,
    /// `[bracketed]` identifiers, in which `]]` stands for `]`.
    pub bracket_identifiers: bool,
    /// `N'…'` strings of national (Unicode) characters, one token like any string.
    pub national_strings: bool,
    /// Transact-SQL's names that start with `@` (variables), `@@` (system functions), `#` or
    /// `##` (temporary tables), and may hold `@`, `#` and `$` after their first character.
    pub sigil_identifiers: bool,
    /// Whether a backslash escapes the next character in a quoted identifier too, as in
    /// GoogleSQL and ClickHouse, where `` `a\`b` `` names `` a`b ``.
    pub backslash_escapes_in_identifiers: bool,
    /// `'''…'''` and `"""…"""` strings, which may hold quotes and newlines.
    pub triple_quoted_strings: bool,
    /// GoogleSQL's prefixes before a string's quote: `r` (raw), `b` (bytes), and both, in
    /// either order and case.
    pub string_prefixes: bool,
}

/// How a script divides into the statements DbRover sends one at a time, beyond splitting at
/// top-level semicolons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScriptRules {
    /// The MySQL client's `DELIMITER //` command, which changes the statement terminator so
    /// that a procedure's body can hold semicolons.
    pub delimiter_command: bool,
    /// `GO` alone on a line ends a batch, as in SQL Server's own tools. A procedure, function
    /// or trigger's body then runs to the end of its batch, as the server reads it.
    pub go_batches: bool,
    /// Whether `BEGIN … END` blocks (whose semicolons don't split) can appear in any
    /// statement, as Transact-SQL's control flow, rather than only in a `CREATE` statement's
    /// body.
    pub blocks_anywhere: bool,
    /// CQL's `BEGIN [UNLOGGED | COUNTER] BATCH … APPLY BATCH`, one statement whose semicolons
    /// don't split. Its only block: CQL has no `BEGIN … END` or `CASE … END`, and `end` may name
    /// a column.
    pub batches: bool,
    /// GoogleSQL's procedural language, whose blocks (`BEGIN … END`, `IF … END IF`, `LOOP`,
    /// `WHILE`, `REPEAT`, `FOR`, and `CASE … END CASE`) open where a statement starts, at the
    /// top level or inside another block, and keep their semicolons. Snowflake Scripting's
    /// are the same.
    pub procedural_blocks: bool,
    /// Snowflake Scripting's `DECLARE` section before a block's `BEGIN`, whose declarations
    /// end in semicolons that belong to the block. GoogleSQL's `DECLARE` is a statement of its
    /// own.
    pub declare_sections: bool,
}

/// The statements that mark a point inside an open transaction, so that a group of changes can
/// be undone without ending it: what `keep` and `undo` run after the changes succeed or fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Savepoint {
    pub open: &'static str,
    pub keep: &'static [&'static str],
    pub undo: &'static [&'static str],
}

/// A session setting that makes the server describe statements instead of running them,
/// switched on before the statement in a batch of its own and off again after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExplainSetting {
    pub on: &'static str,
    pub off: &'static str,
}

/// How far a plan goes: what the database expects, or also what happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplainDepth {
    /// The database's estimates, without running the statement.
    Estimated,
    /// The estimates and what each step did, by running the statement: `EXPLAIN ANALYZE`.
    Analysed,
}

/// How to have the database explain a statement with a plan DbRover can draw as a tree, and
/// what it answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanRequest {
    /// What to put before the statement.
    pub prefix: &'static str,
    /// The format of the one value the database answers with.
    pub format: PlanFormat,
}

/// A construct `sqlparser` rejects although the dialect's database accepts it. A statement
/// with one isn't syntax-checked, because a false error is worse than a missed one; the
/// check that finds each kind is in `check::syntax`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParserGap {
    /// A sequence of words, compared lowercase.
    Words(&'static [&'static str]),
    /// PostgreSQL's XML functions, which take keyword arguments: `xmlelement(name foo)`.
    XmlFunctionArguments,
    /// `JOIN t USING (id) AS j` (PostgreSQL 14), which names the join's columns.
    JoinUsingAlias,
    /// `a IS b` with any expression after `IS`, which SQLite accepts.
    IsAnyExpression,
    /// A keyword used as an infix operator, `a MOD 3`, rather than as the function of the
    /// same name, `MOD(a, 3)`.
    InfixOperator(&'static str),
    /// An operator of several characters written together, such as DuckDB's `**`; the lexer
    /// reads each character as a token of its own.
    Operator(&'static str),
    /// A tuple's element by position, `t.2` or `tuple(1, 'a').2`: a number starting with a dot,
    /// written straight after what it indexes.
    ElementByPosition,
    /// ClickHouse's `WITH 5 AS n`, which names an expression, rather than the standard
    /// `WITH n AS (SELECT …)`.
    WithExpressionAlias,
    /// Trino's `VALUES 1, 2, 3`: rows of one value each, written without their parentheses.
    BareValues,
    /// A word and a dot before a function's name, `SAFE.SUBSTR(s, 1, 2)`: GoogleSQL's `SAFE.`
    /// prefix, which makes a function return `NULL` rather than fail.
    FunctionPrefix(&'static str),
    /// A table-valued function's argument that names an object by its kind, `TABLE t` or
    /// `MODEL m`, right after the `(` or a `,`.
    ObjectArgument(&'static str),
    /// GoogleSQL's `FULL`, `LEFT` (each optionally `OUTER`) or `INNER` before a `UNION`,
    /// `INTERSECT` or `EXCEPT`, which says which columns a set operation by name keeps.
    SetOperationMode,
    /// Snowflake's object built from a row's columns, `{*}`, `{t.*}` or `{* EXCLUDE a}`: a `{`
    /// and a `*`, or a `{`, a name, a dot and a `*`.
    ObjectWildcard,
}

impl Dialect {
    pub const ALL: [Self; 11] = [
        Self::Postgres,
        Self::Sqlite,
        Self::Mysql,
        Self::SqlServer,
        Self::DuckDb,
        Self::ClickHouse,
        Self::Cassandra,
        Self::Trino,
        Self::BigQuery,
        Self::Snowflake,
        Self::Databricks,
    ];

    /// The dialect's name in messages.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
            Self::Mysql => "MySQL",
            Self::SqlServer => "SQL Server",
            Self::DuckDb => "DuckDB",
            Self::ClickHouse => "ClickHouse",
            Self::Cassandra => "CQL",
            Self::Trino => "Trino",
            Self::BigQuery => "BigQuery",
            Self::Snowflake => "Snowflake",
            Self::Databricks => "Databricks",
        }
    }

    pub(crate) fn lexical_rules(self) -> LexicalRules {
        match self {
            // DuckDB reads text with PostgreSQL's lexer: checked against DuckDB 1.5.6 for
            // dollar quoting, nested comments, `E'…'`, `N'…'` and `$` inside names.
            Self::Postgres | Self::DuckDb => LexicalRules {
                escape_strings: true,
                backslash_escapes: false,
                double_quoted_strings: false,
                dollar_quoting: true,
                dollar_in_identifiers: true,
                nested_block_comments: true,
                hash_comments: false,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: false,
                bracket_identifiers: false,
                national_strings: true,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            Self::Sqlite => LexicalRules {
                escape_strings: false,
                backslash_escapes: false,
                double_quoted_strings: false,
                dollar_quoting: false,
                dollar_in_identifiers: false,
                nested_block_comments: false,
                hash_comments: false,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: true,
                bracket_identifiers: true,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            Self::Mysql => LexicalRules {
                escape_strings: false,
                backslash_escapes: true,
                double_quoted_strings: true,
                dollar_quoting: false,
                dollar_in_identifiers: true,
                nested_block_comments: false,
                hash_comments: true,
                slash_comments: false,
                dash_comments_need_space: true,
                backtick_identifiers: true,
                bracket_identifiers: false,
                national_strings: true,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            // `"…"` is an identifier while `QUOTED_IDENTIFIER` is on, as every client library
            // sets it and the driver does on connecting.
            // Checked against ClickHouse 25.8: `#` comments, nested block comments, dollar
            // quoting, backslash escapes, and `--` starting a comment even in `1--1`.
            Self::ClickHouse => LexicalRules {
                escape_strings: false,
                backslash_escapes: true,
                double_quoted_strings: false,
                dollar_quoting: true,
                dollar_in_identifiers: true,
                nested_block_comments: true,
                hash_comments: true,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: true,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: true,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            Self::SqlServer => LexicalRules {
                escape_strings: false,
                backslash_escapes: false,
                double_quoted_strings: false,
                dollar_quoting: false,
                dollar_in_identifiers: true,
                nested_block_comments: true,
                hash_comments: false,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: false,
                bracket_identifiers: true,
                national_strings: true,
                sigil_identifiers: true,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            // Checked against ScyllaDB 2026.3 and Cassandra 5.0: `//` comments, `$$` strings
            // without a tag, `''` for a quote and no backslash escapes, and block comments
            // that end at the first `*/`.
            Self::Cassandra => LexicalRules {
                escape_strings: false,
                backslash_escapes: false,
                double_quoted_strings: false,
                dollar_quoting: true,
                dollar_in_identifiers: false,
                nested_block_comments: false,
                hash_comments: false,
                slash_comments: true,
                dash_comments_need_space: false,
                backtick_identifiers: false,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            // Trino's grammar: `''` for a quote and no backslash escapes, block comments that
            // end at the first `*/`, and no `$` in unquoted names. Its lexer reads a
            // backquoted name only to refuse it, but Athena's DDL (Hive's) is written with
            // them, so they are names here and Trino says what it thinks of them.
            Self::Trino => LexicalRules {
                escape_strings: false,
                backslash_escapes: false,
                double_quoted_strings: false,
                dollar_quoting: false,
                dollar_in_identifiers: false,
                nested_block_comments: false,
                hash_comments: false,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: true,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            // GoogleSQL's lexical structure (BigQuery's documentation, "Lexical structure and
            // syntax", read on 2026-11-08): `"…"` is a string like `'…'`, both with backslash
            // escapes, which quoted names take too; triple-quoted strings; `r` and `b`
            // prefixes; `#` and `--` comments, and block comments that don't nest. A doubled
            // quote is no escape there (`'a''b'` is refused, for want of a space between two
            // strings), but it is read as one, as elsewhere, so that what `Quoting` writes
            // reads back as one token.
            Self::BigQuery => LexicalRules {
                escape_strings: false,
                backslash_escapes: true,
                double_quoted_strings: true,
                dollar_quoting: false,
                dollar_in_identifiers: false,
                nested_block_comments: false,
                hash_comments: true,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: true,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: true,
                triple_quoted_strings: true,
                string_prefixes: true,
            },
            // Snowflake's documentation ("String & binary data types", "Identifier
            // requirements", read on 2026-11-23): `'…'` strings with backslash escapes and
            // `''`, `$$…$$` strings, `"…"` names, `$` inside unquoted names, and `//` comments
            // beside `--` and block comments, which don't nest. Snowflake has no tagged
            // `$tag$` strings, but no valid Snowflake has `$` between two words either, so the
            // lexer reads them as PostgreSQL's, as it does CQL's.
            Self::Snowflake => LexicalRules {
                escape_strings: false,
                backslash_escapes: true,
                double_quoted_strings: false,
                dollar_quoting: true,
                dollar_in_identifiers: true,
                nested_block_comments: false,
                hash_comments: false,
                slash_comments: true,
                dash_comments_need_space: false,
                backtick_identifiers: false,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: false,
            },
            // Databricks's SQL reference ("String type", "Identifiers", read on 2026-11-24):
            // strings in `'…'` or `"…"` with backslash escapes, `r'…'` raw strings, names in
            // backquotes with a backquote doubled inside, `--` comments and block comments,
            // which nest as Spark's do.
            Self::Databricks => LexicalRules {
                escape_strings: false,
                backslash_escapes: true,
                double_quoted_strings: true,
                dollar_quoting: false,
                dollar_in_identifiers: false,
                nested_block_comments: true,
                hash_comments: false,
                slash_comments: false,
                dash_comments_need_space: false,
                backtick_identifiers: true,
                bracket_identifiers: false,
                national_strings: false,
                sigil_identifiers: false,
                backslash_escapes_in_identifiers: false,
                triple_quoted_strings: false,
                string_prefixes: true,
            },
        }
    }

    /// The client-side commands and blocks that decide where statements end: MySQL's
    /// `DELIMITER`, as the `mysql` client and every MySQL tool accept it, and SQL Server's
    /// `GO`, as SQL Server Management Studio and `sqlcmd` do.
    pub(crate) fn script_rules(self) -> ScriptRules {
        match self {
            Self::Postgres
            | Self::Sqlite
            | Self::DuckDb
            | Self::ClickHouse
            | Self::Trino
            | Self::Databricks => ScriptRules {
                delimiter_command: false,
                go_batches: false,
                blocks_anywhere: false,
                batches: false,
                procedural_blocks: false,
                declare_sections: false,
            },
            Self::Mysql => ScriptRules {
                delimiter_command: true,
                go_batches: false,
                blocks_anywhere: false,
                batches: false,
                procedural_blocks: false,
                declare_sections: false,
            },
            Self::SqlServer => ScriptRules {
                delimiter_command: false,
                go_batches: true,
                blocks_anywhere: true,
                batches: false,
                procedural_blocks: false,
                declare_sections: false,
            },
            Self::Cassandra => ScriptRules {
                delimiter_command: false,
                go_batches: false,
                blocks_anywhere: false,
                batches: true,
                procedural_blocks: false,
                declare_sections: false,
            },
            Self::BigQuery => ScriptRules {
                delimiter_command: false,
                go_batches: false,
                blocks_anywhere: false,
                batches: false,
                procedural_blocks: true,
                declare_sections: false,
            },
            Self::Snowflake => ScriptRules {
                delimiter_command: false,
                go_batches: false,
                blocks_anywhere: false,
                batches: false,
                procedural_blocks: true,
                declare_sections: true,
            },
        }
    }

    /// The dialect `sqlparser` parses this one with, for the syntax check and for reading the
    /// columns of a query; `None` for CQL, which it has no dialect for.
    pub(crate) fn sqlparser_dialect(self) -> Option<&'static dyn sqlparser::dialect::Dialect> {
        Some(match self {
            Self::Postgres => &PostgreSqlDialect {},
            Self::Sqlite => &SQLiteDialect {},
            Self::Mysql => &MySqlDialect {},
            Self::SqlServer => &MsSqlDialect {},
            Self::DuckDb => &DuckDbDialect {},
            Self::ClickHouse => &ClickHouseDialect {},
            // `sqlparser` has no Trino dialect; its generic one reads Trino's queries and,
            // with `CREATE EXTERNAL TABLE`, Athena's DDL, and the gaps below cover the rest.
            Self::Trino => &GenericDialect {},
            Self::BigQuery => &BigQueryDialect {},
            Self::Snowflake => &SnowflakeDialect {},
            Self::Databricks => &DatabricksDialect {},
            Self::Cassandra => return None,
        })
    }

    /// What `sqlparser` 0.63 rejects in valid statements of this dialect. The list came from
    /// running a corpus of valid statements through the parser (`check::tests`); a statement
    /// the parser wrongly rejects is a bug to add here.
    pub(crate) fn parser_gaps(self) -> &'static [ParserGap] {
        match self {
            Self::Postgres => &[
                // `SELECT * FROM ROWS FROM (f(), g())`
                ParserGap::Words(&["rows", "from"]),
                // `FOR NO KEY UPDATE`, `FOR KEY SHARE`
                ParserGap::Words(&["no", "key"]),
                ParserGap::Words(&["key", "share"]),
                ParserGap::Words(&["between", "symmetric"]),
                ParserGap::XmlFunctionArguments,
                ParserGap::JoinUsingAlias,
            ],
            Self::Sqlite => &[
                // `FROM t INDEXED BY i`, `FROM t NOT INDEXED`
                ParserGap::Words(&["indexed", "by"]),
                ParserGap::Words(&["not", "indexed"]),
                ParserGap::IsAnyExpression,
            ],
            Self::Mysql => &[
                ParserGap::Words(&["sounds", "like"]),
                ParserGap::Words(&["lock", "in", "share", "mode"]),
                // `UPDATE LOW_PRIORITY IGNORE t`, `DELETE QUICK IGNORE FROM t`
                ParserGap::Words(&["low_priority", "ignore"]),
                ParserGap::Words(&["quick", "ignore"]),
                ParserGap::InfixOperator("mod"),
            ],
            Self::SqlServer => &[
                // `… OPTION (MAXRECURSION 10)`: query hints.
                ParserGap::Words(&["option"]),
                // `INSERT INTO t EXEC p`
                ParserGap::Words(&["exec"]),
                ParserGap::Words(&["execute"]),
                ParserGap::Words(&["delete", "top"]),
            ],
            Self::ClickHouse => &[
                ParserGap::ElementByPosition,
                ParserGap::WithExpressionAlias,
                ParserGap::Words(&["global", "in"]),
                ParserGap::Words(&["global", "not", "in"]),
            ],
            Self::DuckDb => &[
                // `JOIN … ON t.ts >= q.ts`, a join on the nearest earlier row
                ParserGap::Words(&["asof", "join"]),
                // `FROM t USING SAMPLE 10%`
                ParserGap::Words(&["using", "sample"]),
                // `INSERT INTO t BY NAME SELECT …`; with `select` after it, so that `ORDER BY
                // name` is still checked.
                ParserGap::Words(&["by", "name", "select"]),
                ParserGap::Operator("**"),
            ],
            Self::Cassandra => &[],
            Self::Trino => TRINO_PARSER_GAPS,
            Self::BigQuery => BIGQUERY_PARSER_GAPS,
            Self::Snowflake => SNOWFLAKE_PARSER_GAPS,
            Self::Databricks => DATABRICKS_PARSER_GAPS,
        }
    }

    /// First words of statements that insert rows: `insert`, and SQLite's and MySQL's
    /// `replace` (which deletes a row with the same key first).
    pub(crate) fn insert_verbs(self) -> &'static [&'static str] {
        match self {
            Self::Postgres
            | Self::SqlServer
            | Self::DuckDb
            | Self::ClickHouse
            | Self::Cassandra
            | Self::Trino
            | Self::BigQuery
            | Self::Snowflake
            | Self::Databricks => &["insert"],
            Self::Sqlite | Self::Mysql => &["insert", "replace"],
        }
    }

    /// First words of statements that commit the open transaction before they run, and
    /// commit themselves at once, so `ROLLBACK` undoes neither: MySQL's DDL and account
    /// statements. PostgreSQL, SQLite and SQL Server run DDL inside the transaction.
    /// Snowflake's DDL commits too, but a Snowflake console never has a transaction open (see
    /// [`has_transactions`](Self::has_transactions)).
    pub(crate) fn implicit_commit_verbs(self) -> &'static [&'static str] {
        match self {
            Self::Postgres
            | Self::Sqlite
            | Self::SqlServer
            | Self::DuckDb
            | Self::ClickHouse
            | Self::Cassandra
            | Self::Trino
            | Self::BigQuery
            | Self::Snowflake
            | Self::Databricks => &[],
            Self::Mysql => &[
                "alter", "create", "drop", "grant", "rename", "revoke", "truncate",
            ],
        }
    }

    /// What to put before a statement to have the database describe how it would run it,
    /// without running it: `EXPLAIN` on PostgreSQL, `EXPLAIN QUERY PLAN` on SQLite (whose
    /// plain `EXPLAIN` lists virtual machine opcodes instead). On MySQL 8.0.16 and later,
    /// `EXPLAIN FORMAT=TREE`, which reads like PostgreSQL's plan; MariaDB, older MySQL, and a
    /// console that hasn't connected yet (`server` is `None`) get plain `EXPLAIN`, which they
    /// all accept. Nothing on SQL Server, which has no such prefix: see
    /// [`explain_setting`](Self::explain_setting).
    pub fn explain_prefix(self, server: Option<&ServerInfo>) -> &'static str {
        match self {
            Self::Postgres
            | Self::DuckDb
            | Self::ClickHouse
            | Self::Trino
            | Self::Snowflake
            | Self::Databricks => "EXPLAIN ",
            Self::Sqlite => "EXPLAIN QUERY PLAN ",
            Self::Mysql if server.is_some_and(has_tree_explain) => "EXPLAIN FORMAT=TREE ",
            Self::Mysql => "EXPLAIN ",
            Self::SqlServer | Self::Cassandra | Self::BigQuery => "",
        }
    }

    /// Whether the database can describe how it would run a statement. CQL has no `EXPLAIN`:
    /// a query's partitions are its plan. Nor has BigQuery: a job's plan is in its statistics,
    /// once it has run. Snowflake's `EXPLAIN` compiles the statement without a warehouse;
    /// Databricks's runs on the warehouse, which it starts if it is stopped.
    pub fn explains(self) -> bool {
        !matches!(self, Self::Cassandra | Self::BigQuery)
    }

    /// How to ask the database for a plan DbRover draws as a tree, for a console connected to
    /// `server` (`None` before it has connected):
    ///
    /// - PostgreSQL: `EXPLAIN (FORMAT JSON)`, with `ANALYZE` when analysed. Not Redshift,
    ///   which is reached through PostgreSQL's driver but explains only as text.
    /// - SQL Server: no prefix; [`explain_setting`](Self::explain_setting) has it answer with
    ///   its XML showplan, estimated or actual.
    /// - MySQL and MariaDB: `EXPLAIN FORMAT=JSON`. Analysed, `EXPLAIN ANALYZE FORMAT=JSON` on
    ///   MySQL 8.3 and later, where [`explain_setting`](Self::explain_setting) switches on the
    ///   iterator format that `EXPLAIN ANALYZE` needs, and MariaDB's `ANALYZE FORMAT=JSON`.
    ///   Older MySQL, and a console not connected yet, only get the estimate.
    ///
    /// `None` where the database's plan is text without costs to weigh, or where DbRover
    /// doesn't read its format yet: [`explain_prefix`](Self::explain_prefix) then explains the
    /// statement as rows, and it can't be analysed.
    pub fn plan_request(
        self,
        depth: ExplainDepth,
        server: Option<&ServerInfo>,
    ) -> Option<PlanRequest> {
        let prefix = match (self, depth) {
            (Self::Postgres, _) if server.is_some_and(is_redshift) => return None,
            (Self::Postgres, ExplainDepth::Estimated) => "EXPLAIN (FORMAT JSON) ",
            (Self::Postgres, ExplainDepth::Analysed) => "EXPLAIN (ANALYZE, FORMAT JSON) ",
            (Self::Mysql, ExplainDepth::Estimated) => "EXPLAIN FORMAT=JSON ",
            (Self::Mysql, ExplainDepth::Analysed) => match server.map(mysql_flavour) {
                Some(MysqlFlavour::MariaDb) => "ANALYZE FORMAT=JSON ",
                Some(MysqlFlavour::Iterators) => "EXPLAIN ANALYZE FORMAT=JSON ",
                Some(MysqlFlavour::QueryBlocks) | None => return None,
            },
            (Self::SqlServer, _) => "",
            (
                Self::Sqlite
                | Self::DuckDb
                | Self::ClickHouse
                | Self::Cassandra
                | Self::Trino
                | Self::BigQuery
                | Self::Snowflake
                | Self::Databricks,
                _,
            ) => return None,
        };
        let format = match self {
            Self::Mysql => PlanFormat::MysqlJson,
            Self::SqlServer => PlanFormat::SqlServerXml,
            _ => PlanFormat::PostgresJson,
        };
        Some(PlanRequest { prefix, format })
    }

    /// Whether the database has transactions a console can open and end. ClickHouse's are
    /// experimental and off unless the server is configured for them, so a ClickHouse console
    /// has no manual commit mode. CQL has none: a batch applies its statements together, and a
    /// lightweight transaction is one statement's condition. Athena has none, and Trino's
    /// depend on each catalog's connector, most of which write outside them. BigQuery's last
    /// only as long as one script or session, and each statement DbRover sends is a job of
    /// its own. Snowflake's last only as long as one request to its SQL API, which keeps no
    /// session between statements, and so do Databricks's through its Statement Execution API.
    pub fn has_transactions(self) -> bool {
        !matches!(
            self,
            Self::ClickHouse
                | Self::Cassandra
                | Self::Trino
                | Self::BigQuery
                | Self::Snowflake
                | Self::Databricks
        )
    }

    /// Opens a transaction. SQL Server needs the keyword: a bare `BEGIN` opens a block there.
    pub fn begin_transaction(self) -> &'static str {
        match self {
            Self::Postgres | Self::Sqlite | Self::Mysql | Self::DuckDb => "BEGIN",
            Self::SqlServer
            | Self::ClickHouse
            | Self::Cassandra
            | Self::BigQuery
            | Self::Snowflake
            | Self::Databricks => "BEGIN TRANSACTION",
            Self::Trino => "START TRANSACTION",
        }
    }

    /// A condition that holds when `value`, written as text in lowercase, contains `needle`
    /// (a string literal, already lowercase). Each dialect has its own way to make any value
    /// text and to find text in text; finding rather than `LIKE` means no character in the
    /// needle is a wildcard.
    pub fn contains_text(self, value: &str, needle: &str) -> String {
        match self {
            Self::Postgres => format!("strpos(lower(CAST({value} AS text)), {needle}) > 0"),
            Self::Sqlite => format!("instr(lower(CAST({value} AS TEXT)), {needle}) > 0"),
            Self::Mysql => format!("LOCATE({needle}, LOWER(CAST({value} AS CHAR))) > 0"),
            Self::SqlServer => {
                format!("CHARINDEX({needle}, LOWER(CAST({value} AS NVARCHAR(MAX)))) > 0")
            }
            Self::DuckDb | Self::Trino => {
                format!("strpos(lower(CAST({value} AS VARCHAR)), {needle}) > 0")
            }
            Self::ClickHouse => {
                format!("positionUTF8(lowerUTF8(toString({value})), {needle}) > 0")
            }
            Self::BigQuery => format!("strpos(lower(CAST({value} AS STRING)), {needle}) > 0"),
            // `TO_VARCHAR` writes any value as text, a `VARIANT` as its JSON, where a `CAST`
            // refuses an `OBJECT` or an `ARRAY`.
            Self::Snowflake => format!("contains(lower(to_varchar({value})), {needle})"),
            // `CAST(… AS STRING)` writes an array, a map or a struct as text too.
            Self::Databricks => format!("contains(lower(CAST({value} AS STRING)), {needle})"),
            // Never asked for: CQL can't select from a query, so its rows are never arranged
            // in the database (`arrange::can_arrange`). `LIKE` is the nearest it has, and only
            // on a column with a SASI or vector index.
            Self::Cassandra => format!("{value} LIKE {needle}"),
        }
    }

    /// Why rows can't be imported from a file here, or `None` where they can. An import runs
    /// in one transaction, so that a failure undoes it, and ClickHouse and CQL have none.
    pub fn import_refusal(self) -> Option<&'static str> {
        match self {
            Self::ClickHouse => Some(
                "ClickHouse has no transactions, so an import that failed halfway couldn't be undone",
            ),
            Self::Cassandra => {
                Some("CQL has no transactions, so an import that failed halfway couldn't be undone")
            }
            Self::Trino => Some(
                "Athena and Trino have no transactions an import could run in, so an import that \
                 failed halfway couldn't be undone",
            ),
            Self::BigQuery => Some(
                "BigQuery has no transactions an import could run in outside a script, so an \
                 import that failed halfway couldn't be undone",
            ),
            Self::Snowflake => Some(
                "Snowflake keeps no transaction from one statement to the next here, so an \
                 import that failed halfway couldn't be undone",
            ),
            Self::Databricks => Some(
                "Databricks keeps no transaction from one statement to the next here, so an \
                 import that failed halfway couldn't be undone",
            ),
            Self::Postgres | Self::Sqlite | Self::Mysql | Self::SqlServer | Self::DuckDb => None,
        }
    }

    /// What follows `INSERT INTO table` to add a row with every column at its default. MySQL
    /// and MariaDB have no `DEFAULT VALUES`, but read an empty column list as all defaults.
    /// ClickHouse is grouped with them, though the grid never inserts there (see
    /// [`read_only_results`](Self::read_only_results)).
    pub fn default_row(self) -> &'static str {
        match self {
            Self::Postgres | Self::Sqlite | Self::SqlServer | Self::DuckDb => "DEFAULT VALUES",
            // CQL has neither, and its grid inserts name every key column (N4·5).
            Self::Mysql | Self::ClickHouse | Self::Cassandra => "() VALUES ()",
            // Trino, BigQuery, Snowflake and Databricks have neither; never asked for, since
            // the grid doesn't insert there (see `read_only_results`).
            Self::Trino | Self::BigQuery | Self::Snowflake | Self::Databricks => "DEFAULT VALUES",
        }
    }

    /// Why the grid never edits this database's rows, or `None` where it may. A ClickHouse
    /// table has no key that tells its rows apart (its `PRIMARY KEY` is its sort order and
    /// may repeat), and its `UPDATE` rewrites data in the background rather than change a row
    /// at once.
    pub fn read_only_results(self) -> Option<&'static str> {
        match self {
            Self::ClickHouse => Some(
                "ClickHouse tables have no key that tells their rows apart, so rows can't be edited here",
            ),
            Self::Trino => Some(
                "Athena and Trino tables have no key that tells their rows apart, so rows can't be edited here",
            ),
            // A BigQuery primary key is declared `NOT ENFORCED`, so its values may repeat.
            Self::BigQuery => Some(
                "BigQuery tables have no enforced key that tells their rows apart, so rows can't be edited here",
            ),
            // Snowflake enforces only `NOT NULL`: its primary and unique keys are declared for
            // tools to read, and their values may repeat.
            Self::Snowflake => Some(
                "Snowflake tables have no enforced key that tells their rows apart, so rows can't be edited here",
            ),
            // Databricks's primary keys are informational, `NOT ENFORCED` like BigQuery's.
            Self::Databricks => Some(
                "Databricks tables have no enforced key that tells their rows apart, so rows can't be edited here",
            ),
            Self::Postgres
            | Self::Sqlite
            | Self::Mysql
            | Self::SqlServer
            | Self::DuckDb
            | Self::Cassandra => None,
        }
    }

    /// Whether an `UPDATE` may change a row's primary key. CQL's can't: a row's key is where it
    /// is stored, so the grid edits key columns only in a row being added.
    pub fn updates_keys(self) -> bool {
        self != Self::Cassandra
    }

    /// The savepoint grid edits use inside a transaction the console already has open, and an
    /// import around each batch of rows, to undo it alone and find the row that failed. SQL
    /// Server writes it `SAVE TRANSACTION` and has no way to release one: it lasts until the
    /// transaction ends. DuckDB has no savepoints at all, so `None`.
    pub fn edits_savepoint(self) -> Option<Savepoint> {
        Some(match self {
            Self::DuckDb
            | Self::ClickHouse
            | Self::Cassandra
            | Self::Trino
            | Self::BigQuery
            | Self::Snowflake
            | Self::Databricks => return None,
            Self::Postgres | Self::Sqlite | Self::Mysql => Savepoint {
                open: "SAVEPOINT dbrover_edits",
                keep: &["RELEASE SAVEPOINT dbrover_edits"],
                undo: &[
                    "ROLLBACK TO SAVEPOINT dbrover_edits",
                    "RELEASE SAVEPOINT dbrover_edits",
                ],
            },
            Self::SqlServer => Savepoint {
                open: "SAVE TRANSACTION dbrover_edits",
                keep: &[],
                undo: &["ROLLBACK TRANSACTION dbrover_edits"],
            },
        })
    }

    /// The setting to switch on around a statement, after its prefix, to have it explained to
    /// `depth` on `server`, which is how the database the engine is connected to answers:
    ///
    /// - SQL Server's `SHOWPLAN_XML`, which answers with the estimated plan as one XML document
    ///   and must be set in a batch of its own, or, analysed, `STATISTICS XML`, which runs the
    ///   statement and follows its results with its actual plan, which the driver reads in
    ///   their place.
    /// - MySQL 8.3 and later's `explain_json_format_version = 2`, for plans as a tree of the
    ///   iterators MySQL runs, which `EXPLAIN ANALYZE FORMAT=JSON` requires. It is a session
    ///   variable, so its value is kept in a user variable and put back afterwards.
    ///
    /// `None` where the prefix alone explains.
    pub fn explain_setting(
        self,
        depth: ExplainDepth,
        server: Option<&ServerInfo>,
    ) -> Option<ExplainSetting> {
        match (self, depth) {
            (Self::SqlServer, ExplainDepth::Estimated) => Some(ExplainSetting {
                on: "SET SHOWPLAN_XML ON",
                off: "SET SHOWPLAN_XML OFF",
            }),
            (Self::SqlServer, ExplainDepth::Analysed) => Some(ExplainSetting {
                on: "SET STATISTICS XML ON",
                off: "SET STATISTICS XML OFF",
            }),
            (Self::Mysql, _) if server.map(mysql_flavour) == Some(MysqlFlavour::Iterators) => {
                Some(ExplainSetting {
                    on: "SET @dbrover_explain_json_format_version = \
                         @@SESSION.explain_json_format_version, \
                         @@SESSION.explain_json_format_version = 2",
                    off: "SET @@SESSION.explain_json_format_version = \
                          @dbrover_explain_json_format_version",
                })
            }
            (
                Self::Postgres
                | Self::Sqlite
                | Self::Mysql
                | Self::DuckDb
                | Self::ClickHouse
                | Self::Cassandra
                | Self::Trino
                | Self::BigQuery
                | Self::Snowflake
                | Self::Databricks,
                _,
            ) => None,
        }
    }

    /// The built-in functions completion offers: the common ones, not every function the
    /// database has (the explorer's catalog adds the database's own). Sorted, and lowercase
    /// where the database ignores the case of function names (see
    /// [`names_ignore_case`](Self::names_ignore_case)).
    pub fn builtin_functions(self) -> &'static [&'static str] {
        match self {
            Self::Postgres => functions::POSTGRES,
            Self::Sqlite => functions::SQLITE,
            Self::Mysql => functions::MYSQL,
            Self::SqlServer => functions::SQL_SERVER,
            Self::DuckDb => functions::DUCKDB,
            Self::ClickHouse => functions::CLICKHOUSE,
            Self::Cassandra => functions::CQL,
            Self::Trino => functions::TRINO,
            Self::BigQuery => functions::BIGQUERY,
            Self::Snowflake => functions::SNOWFLAKE,
            Self::Databricks => functions::DATABRICKS,
        }
    }

    /// Whether names match whatever their case, so the formatter may re-case keywords and
    /// completion may write functions in the case the user is typing in. In ClickHouse,
    /// functions (`toDate`), types (`Array`) and columns are case-sensitive, and a column named
    /// like a keyword (`date`, `user`) is common: re-casing it would name another column.
    pub fn names_ignore_case(self) -> bool {
        !matches!(self, Self::ClickHouse)
    }

    /// How SQL that DbRover writes (qualified names, completions, grid edits) quotes
    /// identifiers and strings. Brackets on SQL Server, which mean an identifier whatever
    /// the session's `QUOTED_IDENTIFIER`. On Snowflake, which folds unquoted names to upper
    /// case, only an uppercase name that isn't reserved is left bare.
    pub fn quoting(self) -> Quoting {
        match self {
            Self::Sqlite | Self::DuckDb | Self::Trino => Quoting::STANDARD,
            Self::Postgres | Self::Cassandra => Quoting {
                routine_names: RoutineNames::Signature,
                ..Quoting::STANDARD
            },
            Self::Mysql => BACKTICK_QUOTING,
            // A backslash escapes in a name too, so one there must be written twice, and a
            // quote after one.
            Self::ClickHouse => Quoting {
                identifier_escape: QuoteEscape::Backslash,
                ..BACKTICK_QUOTING
            },
            // GoogleSQL has no doubled quotes, in strings or in names.
            Self::BigQuery => Quoting {
                identifier_escape: QuoteEscape::Backslash,
                quote_escape: QuoteEscape::Backslash,
                ..BACKTICK_QUOTING
            },
            Self::SqlServer => Quoting {
                identifier_open: '[',
                identifier_close: ']',
                identifier_escape: QuoteEscape::Doubled,
                backslash_escapes: false,
                string_prefix: "N",
                bare_names: BareNames::Lowercase,
                quote_escape: QuoteEscape::Doubled,
                routine_names: RoutineNames::Stored,
            },
            // A backslash escapes in Snowflake's strings as in MySQL's, and `''` too.
            Self::Snowflake => Quoting {
                backslash_escapes: true,
                bare_names: BareNames::Uppercase {
                    reserved: SNOWFLAKE_RESERVED_WORDS,
                },
                ..Quoting::STANDARD
            },
            // Spark reads `'it''s'` as two strings side by side, joined: `its`. A quote is
            // escaped with a backslash instead, and so is a backslash.
            Self::Databricks => Quoting {
                quote_escape: QuoteEscape::Backslash,
                ..BACKTICK_QUOTING
            },
        }
    }

    /// How the dialect's driver takes values for `:name` parameters (see
    /// [`crate::bind`]).
    ///
    /// PostgreSQL's consoles run over the simple query protocol, which returns every value as
    /// `psql` prints it but has no parameters; binding would need the extended protocol and
    /// decoding every type from binary. PostgreSQL types an untyped `'…'` literal from its
    /// context exactly as it would an untyped parameter. ClickHouse's own parameters need a
    /// type in the placeholder (`{name:String}`), and a `String` one doesn't compare with a
    /// number, where a literal is converted. CQL's bound values must be encoded in each
    /// column's type, which an unprepared statement's driver doesn't know. Trino's take a
    /// `PREPARE` and an `EXECUTE … USING` for every run, and Athena's an API call of their own.
    /// Snowflake's SQL API takes bound values, but not in a request of several statements,
    /// which a console's `USE` and scripts need, so its driver sends statements as text.
    /// Databricks's takes named ones, but each as a string with a type of its own to name, and
    /// no arrays, maps or structs; its driver sends statements as text too.
    pub fn parameter_binding(self) -> ParameterBinding {
        match self {
            Self::Sqlite => ParameterBinding::Numbered("?"),
            Self::DuckDb => ParameterBinding::Numbered("$"),
            Self::SqlServer => ParameterBinding::Numbered("@P"),
            Self::Mysql => ParameterBinding::Positional,
            Self::Postgres
            | Self::ClickHouse
            | Self::Cassandra
            | Self::Trino
            | Self::BigQuery
            | Self::Snowflake
            | Self::Databricks => ParameterBinding::Literal,
        }
    }

    /// Whether a table name belongs to the system catalog, which the explorer doesn't list:
    /// PostgreSQL's `pg_*` tables (always on the search path) and its catalog schemas,
    /// SQLite's `sqlite_*` tables, `pragma_*` functions and `temp` schema, MySQL's own
    /// databases, SQL Server's and DuckDB's catalog schemas, ClickHouse's `system` database,
    /// the keyspaces Cassandra and ScyllaDB keep for themselves, each Trino catalog's
    /// `information_schema` (Trino's own `system` catalog is hidden by its driver), and
    /// BigQuery's, each Snowflake database's and each Databricks catalog's `INFORMATION_SCHEMA`
    /// views. Names are compared
    /// case-insensitively.
    pub fn is_system_name(self, schema: Option<&str>, table: &str) -> bool {
        let (table_prefixes, schemas): (&[&str], &[&str]) = match self {
            Self::Postgres => (&["pg_"], &["pg_catalog", "information_schema", "pg_toast"]),
            Self::Sqlite => (&["sqlite_", "pragma_"], &["temp"]),
            Self::Mysql => (
                &[],
                &["mysql", "information_schema", "performance_schema", "sys"],
            ),
            Self::SqlServer => (&[], &["sys", "INFORMATION_SCHEMA"]),
            Self::DuckDb => (&[], &["information_schema", "pg_catalog"]),
            Self::ClickHouse => (&[], &["system", "information_schema"]),
            Self::Cassandra => (&[], CQL_SYSTEM_KEYSPACES),
            Self::Trino | Self::BigQuery | Self::Snowflake | Self::Databricks => {
                (&[], &["information_schema"])
            }
        };
        let table = table.to_ascii_lowercase();
        table_prefixes
            .iter()
            .any(|prefix| table.starts_with(prefix))
            || schema.is_some_and(|schema| {
                schemas
                    .iter()
                    .any(|system| schema.eq_ignore_ascii_case(system))
            })
    }
}

/// What `sqlparser` 0.63's generic dialect rejects in valid Trino and Athena statements, from
/// the corpus in `check::tests`.
const TRINO_PARSER_GAPS: &[ParserGap] = &[
    ParserGap::BareValues,
    // An Iceberg or Delta table as it was: `FROM t FOR VERSION AS OF 3`, and the same with
    // `TIMESTAMP`.
    ParserGap::Words(&["for", "version", "as", "of"]),
    ParserGap::Words(&["for", "timestamp", "as", "of"]),
];

/// What `sqlparser` 0.63's BigQuery dialect rejects in valid GoogleSQL statements, from the
/// corpus in `check::tests` (the statements BigQuery's documentation gives for each
/// construct; nothing here was run against BigQuery itself).
const BIGQUERY_PARSER_GAPS: &[ParserGap] = &[
    // `SAFE.` before the functions `sqlparser` reads as syntax of their own (`SUBSTR`, `CAST`,
    // `TRIM`, `EXTRACT`, `CEIL`, …); before the others it reads fine, but which are which
    // is the parser's detail, so every `SAFE.` call goes unchecked.
    ParserGap::FunctionPrefix("safe"),
    // `ML.PREDICT(MODEL m, TABLE t)`, `APPENDS(TABLE t, …)`, `VECTOR_SEARCH(TABLE t, …)`.
    ParserGap::ObjectArgument("table"),
    ParserGap::ObjectArgument("model"),
    // Set operations by name: `FULL UNION ALL BY NAME`, `UNION ALL BY NAME ON (a)`, and
    // `UNION ALL [STRICT] CORRESPONDING [BY (a)]`; a plain `UNION ALL BY NAME` reads fine.
    ParserGap::SetOperationMode,
    ParserGap::Words(&["by", "name", "on"]),
    ParserGap::Words(&["corresponding"]),
    ParserGap::Words(&["match_recognize"]),
    // Bit shifts, which `sqlparser` reads as operators it has no use for here. A nested
    // type's `>>` in a typed literal, `ARRAY<ARRAY<INT64>>[]`, is the same two characters,
    // and goes unchecked too.
    ParserGap::Operator("<<"),
    ParserGap::Operator(">>"),
];

/// What `sqlparser` 0.63's Snowflake dialect rejects in valid Snowflake statements, from the
/// corpus in `check::tests` (the statements Snowflake's documentation gives for each
/// construct; nothing here was run against Snowflake itself).
const SNOWFLAKE_PARSER_GAPS: &[ParserGap] = &[
    // `WITH p AS PROCEDURE (…) RETURNS … AS $$…$$ CALL p()`: an anonymous procedure, which a
    // `CALL` runs once.
    ParserGap::Words(&["as", "procedure"]),
    ParserGap::ObjectWildcard,
    // `t1 INNER DIRECTED JOIN t2`, `LEFT DIRECTED JOIN`: a join whose order is kept.
    ParserGap::Words(&["directed", "join"]),
];

/// What `sqlparser` 0.63's Databricks dialect rejects in valid Databricks statements, from the
/// corpus in `check::tests` (the statements Databricks's SQL reference gives for each construct;
/// nothing here was run against Databricks itself).
const DATABRICKS_PARSER_GAPS: &[ParserGap] = &[
    // Delta's version or time of a table after its name: `FROM orders@v3`,
    // `orders@20260101000000000`. Databricks has no other `@`.
    ParserGap::Operator("@"),
    // `INSERT INTO t BY NAME SELECT …`, which matches columns by name; with `select` after it,
    // so that `ORDER BY name` is still checked.
    ParserGap::Words(&["by", "name", "select"]),
    // `INSERT INTO t REPLACE WHERE <condition> SELECT …`, which replaces the rows the
    // condition picks.
    ParserGap::Words(&["replace", "where"]),
];

/// The words Snowflake reserves ("Reserved & limited keywords", read on 2026-11-23), which
/// can't name a column or table without quotes. Uppercase, as a bare name must be on
/// Snowflake to read the same quoted or not.
const SNOWFLAKE_RESERVED_WORDS: &[&str] = &[
    "ACCOUNT",
    "ALL",
    "ALTER",
    "AND",
    "ANY",
    "AS",
    "BETWEEN",
    "BY",
    "CASE",
    "CAST",
    "CHECK",
    "COLUMN",
    "CONNECT",
    "CONNECTION",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "CURRENT",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "CURRENT_USER",
    "DATABASE",
    "DELETE",
    "DISTINCT",
    "DROP",
    "ELSE",
    "EXISTS",
    "FALSE",
    "FOLLOWING",
    "FOR",
    "FROM",
    "FULL",
    "GRANT",
    "GROUP",
    "GSCLUSTER",
    "HAVING",
    "ILIKE",
    "IN",
    "INCREMENT",
    "INNER",
    "INSERT",
    "INTERSECT",
    "INTO",
    "IS",
    "ISSUE",
    "JOIN",
    "LATERAL",
    "LEFT",
    "LIKE",
    "LOCALTIME",
    "LOCALTIMESTAMP",
    "MINUS",
    "NATURAL",
    "NOT",
    "NULL",
    "OF",
    "ON",
    "OR",
    "ORDER",
    "ORGANIZATION",
    "QUALIFY",
    "REGEXP",
    "REVOKE",
    "RIGHT",
    "RLIKE",
    "ROW",
    "ROWS",
    "SAMPLE",
    "SCHEMA",
    "SELECT",
    "SET",
    "SOME",
    "START",
    "TABLE",
    "TABLESAMPLE",
    "THEN",
    "TO",
    "TRIGGER",
    "TRUE",
    "TRY_CAST",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHENEVER",
    "WHERE",
    "WINDOW",
    "WITH",
];

/// The keyspaces Cassandra 5 and ScyllaDB 2026 create for themselves.
pub(crate) const CQL_SYSTEM_KEYSPACES: &[&str] = &[
    "system",
    "system_auth",
    "system_distributed",
    "system_distributed_everywhere",
    "system_replicated_keys",
    "system_schema",
    "system_traces",
    "system_views",
    "system_virtual_schema",
    "audit",
];

/// Redshift's `EXPLAIN` takes no options but `VERBOSE`, so it refuses PostgreSQL's
/// `(FORMAT JSON)` and `ANALYZE`, and answers a text plan, a row per step: "EXPLAIN [ VERBOSE ]
/// query", in the Amazon Redshift Database Developer Guide's EXPLAIN page,
/// <https://docs.aws.amazon.com/redshift/latest/dg/r_EXPLAIN.html>. A console then explains
/// with [`Dialect::explain_prefix`]'s plain `EXPLAIN` and shows the plan's rows, as on DuckDB.
/// A console that hasn't connected yet can't tell Redshift from PostgreSQL.
fn is_redshift(server: &ServerInfo) -> bool {
    server.service == Some(ManagedService::Redshift)
}

/// `EXPLAIN FORMAT=TREE` arrived in MySQL 8.0.16; MariaDB has never had it.
fn has_tree_explain(server: &ServerInfo) -> bool {
    server.product == "MySQL" && version(server) >= (8, 0, 16)
}

/// Which JSON plans a MySQL driver's server writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MysqlFlavour {
    /// MariaDB: query blocks, and `ANALYZE` for actual figures.
    MariaDb,
    /// MySQL 8.3 and later: iterator plans, once `explain_json_format_version` is 2, which
    /// `EXPLAIN ANALYZE FORMAT=JSON` needs.
    Iterators,
    /// Older MySQL: query blocks, and no `EXPLAIN ANALYZE` in JSON.
    QueryBlocks,
}

/// `explain_json_format_version` arrived in MySQL 8.3.0.
fn mysql_flavour(server: &ServerInfo) -> MysqlFlavour {
    match server.product.as_str() {
        "MySQL" if version(server) >= (8, 3, 0) => MysqlFlavour::Iterators,
        "MySQL" => MysqlFlavour::QueryBlocks,
        _ => MysqlFlavour::MariaDb,
    }
}

/// The server's major, minor and patch version; a part that isn't a number counts as 0.
fn version(server: &ServerInfo) -> (u32, u32, u32) {
    let mut numbers = server
        .version
        .split(['.', '-'])
        .map(|part| part.parse::<u32>().unwrap_or(0));
    (
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
    )
}

/// The dialect each engine speaks.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_system_names_case_insensitively() {
        let cases = [
            (Dialect::Postgres, None, "pg_class", true),
            (
                Dialect::Postgres,
                Some("Information_Schema"),
                "tables",
                true,
            ),
            (Dialect::Postgres, Some("public"), "orders", false),
            (Dialect::Sqlite, None, "SQLITE_master", true),
            (Dialect::Sqlite, None, "pragma_table_info", true),
            (Dialect::Sqlite, Some("temp"), "scratch", true),
            (Dialect::Sqlite, Some("main"), "orders", false),
            (Dialect::Mysql, Some("Performance_Schema"), "threads", true),
            (Dialect::Mysql, Some("shop"), "orders", false),
            (Dialect::Mysql, None, "orders", false),
            (Dialect::SqlServer, Some("sys"), "objects", true),
            (Dialect::SqlServer, Some("dbo"), "orders", false),
            (Dialect::DuckDb, Some("information_schema"), "tables", true),
            (Dialect::DuckDb, Some("main"), "orders", false),
            (Dialect::ClickHouse, Some("system"), "tables", true),
            (Dialect::ClickHouse, Some("default"), "events", false),
            (Dialect::Trino, Some("INFORMATION_SCHEMA"), "tables", true),
            (Dialect::Trino, Some("tiny"), "orders", false),
            (
                Dialect::BigQuery,
                Some("INFORMATION_SCHEMA"),
                "TABLES",
                true,
            ),
            (Dialect::BigQuery, Some("sales"), "orders", false),
            (
                Dialect::Snowflake,
                Some("INFORMATION_SCHEMA"),
                "TABLES",
                true,
            ),
            (Dialect::Snowflake, Some("PUBLIC"), "ORDERS", false),
        ];
        for (dialect, schema, table, expected) in cases {
            assert_eq!(
                dialect.is_system_name(schema, table),
                expected,
                "{dialect:?} {schema:?}.{table}"
            );
        }
    }

    #[test]
    fn asks_for_a_plan_to_draw_where_dbrover_reads_the_format() {
        let server = |product: &str, version: &str| ServerInfo::new(product, version.to_owned());
        let mysql_84 = server("MySQL", "8.4.13");
        let mysql_80 = server("MySQL", "8.0.40");
        let mariadb = server("MariaDB", "11.4.13");
        let cases = [
            (
                Dialect::Postgres,
                None,
                "EXPLAIN (FORMAT JSON) ",
                Some("EXPLAIN (ANALYZE, FORMAT JSON) "),
            ),
            (
                Dialect::Mysql,
                Some(&mysql_84),
                "EXPLAIN FORMAT=JSON ",
                Some("EXPLAIN ANALYZE FORMAT=JSON "),
            ),
            (
                Dialect::Mysql,
                Some(&mysql_80),
                "EXPLAIN FORMAT=JSON ",
                None,
            ),
            (
                Dialect::Mysql,
                Some(&mariadb),
                "EXPLAIN FORMAT=JSON ",
                Some("ANALYZE FORMAT=JSON "),
            ),
            (Dialect::Mysql, None, "EXPLAIN FORMAT=JSON ", None),
        ];
        for (dialect, server, estimated, analysed) in cases {
            let prefix = |depth| {
                dialect
                    .plan_request(depth, server)
                    .map(|request| request.prefix)
            };
            assert_eq!(
                prefix(ExplainDepth::Estimated),
                Some(estimated),
                "{server:?}"
            );
            assert_eq!(prefix(ExplainDepth::Analysed), analysed, "{server:?}");
        }
        assert_eq!(
            Dialect::Mysql
                .plan_request(ExplainDepth::Estimated, None)
                .map(|request| request.format),
            Some(PlanFormat::MysqlJson)
        );
        for dialect in [
            Dialect::Sqlite,
            Dialect::DuckDb,
            Dialect::ClickHouse,
            Dialect::BigQuery,
            Dialect::Snowflake,
            Dialect::Databricks,
        ] {
            for depth in [ExplainDepth::Estimated, ExplainDepth::Analysed] {
                assert_eq!(dialect.plan_request(depth, None), None, "{dialect:?}");
            }
        }
        for depth in [ExplainDepth::Estimated, ExplainDepth::Analysed] {
            let request = Dialect::SqlServer.plan_request(depth, None);
            assert_eq!(
                request.map(|request| (request.prefix, request.format)),
                Some(("", PlanFormat::SqlServerXml))
            );
        }
        // Only MySQL with iterator plans needs its format switched, for either depth.
        let switched = |server| {
            Dialect::Mysql
                .explain_setting(ExplainDepth::Estimated, server)
                .is_some()
        };
        assert!(switched(Some(&mysql_84)));
        assert!(!switched(Some(&mysql_80)));
        assert!(!switched(Some(&mariadb)));
        assert!(
            Dialect::SqlServer
                .explain_setting(ExplainDepth::Estimated, None)
                .is_some()
        );
    }

    /// Snowflake explains as rows, without a warehouse, and has no transaction a console could
    /// keep open, for the SQL API keeps no session.
    #[test]
    fn snowflake_explains_as_rows_and_keeps_no_transaction() {
        assert!(Dialect::Snowflake.explains());
        assert_eq!(Dialect::Snowflake.explain_prefix(None), "EXPLAIN ");
        assert!(!Dialect::Snowflake.has_transactions());
        assert!(Dialect::Snowflake.read_only_results().is_some());
        assert!(Dialect::Snowflake.import_refusal().is_some());
        assert_eq!(Dialect::Snowflake.edits_savepoint(), None);
        assert!(!Dialect::Snowflake.writes_ddl());
    }

    /// Redshift, reached through PostgreSQL's driver, refuses `EXPLAIN (FORMAT JSON)` and
    /// `ANALYZE`: it is explained with plain `EXPLAIN`, as rows of text, and not analysed.
    /// PostgreSQL itself, and a console not connected yet, still ask for a plan to draw.
    #[test]
    fn redshift_explains_as_rows_of_text() {
        let redshift =
            ServerInfo::new("Redshift", "1.0.123456").on_service(Some(ManagedService::Redshift));
        let postgres = ServerInfo::new("PostgreSQL", "17.6");

        for depth in [ExplainDepth::Estimated, ExplainDepth::Analysed] {
            assert_eq!(
                Dialect::Postgres.plan_request(depth, Some(&redshift)),
                None,
                "{depth:?}"
            );
        }
        assert_eq!(
            Dialect::Postgres.explain_prefix(Some(&redshift)),
            "EXPLAIN "
        );
        for server in [Some(&postgres), None] {
            assert_eq!(
                Dialect::Postgres
                    .plan_request(ExplainDepth::Estimated, server)
                    .map(|request| request.prefix),
                Some("EXPLAIN (FORMAT JSON) "),
                "{server:?}"
            );
        }
    }

    /// Databricks explains as rows, and has no transaction a console could keep open, for the
    /// Statement Execution API keeps no session.
    #[test]
    fn databricks_explains_as_rows_and_keeps_no_transaction() {
        assert!(Dialect::Databricks.explains());
        assert_eq!(Dialect::Databricks.explain_prefix(None), "EXPLAIN ");
        assert!(!Dialect::Databricks.has_transactions());
        assert!(Dialect::Databricks.read_only_results().is_some());
        assert!(Dialect::Databricks.import_refusal().is_some());
        assert_eq!(Dialect::Databricks.edits_savepoint(), None);
        assert!(!Dialect::Databricks.writes_ddl());
        assert!(Dialect::Databricks.is_system_name(Some("information_schema"), "tables"));
    }

    /// Databricks matches names whatever their case and Unity Catalog keeps them in lower case,
    /// so a plain lowercase name is left bare and any other backquoted; a quote in a string is
    /// escaped with a backslash, since Spark joins `'it''s'` into `its`.
    #[test]
    fn quotes_names_and_strings_as_databricks_reads_them() {
        let quoting = Dialect::Databricks.quoting();
        let cases = [
            ("orders", "orders"),
            ("order_items_2", "order_items_2"),
            ("Orders", "`Orders`"),
            ("my catalog", "`my catalog`"),
            ("a`b", "`a``b`"),
        ];
        for (name, written) in cases {
            assert_eq!(quoting.identifier_if_needed(name), written, "{name}");
        }
        assert_eq!(quoting.string_literal(r"it's C:\temp"), r"'it\'s C:\\temp'");
    }

    /// Snowflake folds unquoted names to upper case: what DbRover writes leaves an uppercase
    /// name bare and quotes any other, and a reserved word, so each names what it was read as.
    #[test]
    fn quotes_names_as_snowflake_folds_them() {
        let quoting = Dialect::Snowflake.quoting();
        let cases = [
            ("ORDERS", "ORDERS"),
            ("ORDER_ITEMS_2", "ORDER_ITEMS_2"),
            ("MY$TABLE", "MY$TABLE"),
            ("orders", "\"orders\""),
            ("Orders", "\"Orders\""),
            ("ORDER", "\"ORDER\""),
            ("SAMPLE", "\"SAMPLE\""),
            ("Order \"Items\"", "\"Order \"\"Items\"\"\""),
            ("2024_SALES", "\"2024_SALES\""),
        ];
        for (name, written) in cases {
            assert_eq!(quoting.identifier_if_needed(name), written, "{name}");
        }
        assert_eq!(quoting.string_literal(r"it's C:\temp"), r"'it''s C:\\temp'");
        assert!(
            SNOWFLAKE_RESERVED_WORDS
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
    }

    #[test]
    fn explains_as_tree_on_mysql_8_only() {
        let server = |product: &str, version: &str| ServerInfo::new(product, version.to_owned());
        let cases = [
            (Some(server("MySQL", "8.4.3")), "EXPLAIN FORMAT=TREE "),
            (Some(server("MySQL", "8.0.16")), "EXPLAIN FORMAT=TREE "),
            (Some(server("MySQL", "8.0.15")), "EXPLAIN "),
            (Some(server("MariaDB", "11.4.4")), "EXPLAIN "),
            (None, "EXPLAIN "),
        ];
        for (server, expected) in cases {
            assert_eq!(
                Dialect::Mysql.explain_prefix(server.as_ref()),
                expected,
                "{server:?}"
            );
        }
    }
}
