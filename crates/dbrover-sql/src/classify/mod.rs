//! What a statement does, read from its parse tree: whether it only reads, or changes data,
//! the schema or the server, and which schemas it names. The MCP server refuses what a
//! project doesn't allow before it reaches the database (see `docs/mcp-server.md`).
//!
//! Unlike the rest of this crate, this is strict: a statement the parser can't read is not
//! guessed at, it is [`Unclassified`], because what it does can't be known.

mod agreement;
mod cql;
mod functions;
mod names;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::ops::{ControlFlow, Range};

use sqlparser::ast::{
    CopyIntoSnowflakeKind, Expr, FunctionArg, ObjectName, ObjectType, Query, Select, Statement,
    TableFactor, Visit, Visitor,
};
use sqlparser::parser::Parser;

use self::functions::Effect;
use self::names::NameCollector;
pub use self::names::{NamePart, NamedSchemas};
use crate::dialect::Dialect;
use crate::lexer::tokenize;

/// What a statement may change, from least to most. A statement holding others (a `WITH`
/// clause with a `DELETE`, an `EXPLAIN ANALYZE`) is the most demanding of them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatementKind {
    /// Browsing the catalog, `SELECT`, `EXPLAIN`, `SHOW`.
    Read,
    /// `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `TRUNCATE`, and reads that lock rows.
    Write,
    /// `CREATE`, `ALTER`, `DROP`, `COMMENT ON`, `SELECT … INTO` a new table.
    Schema,
    /// `BEGIN`, `COMMIT`, `ROLLBACK`, savepoints: whoever runs the statement owns the
    /// transaction, so an MCP client may never send these.
    Transaction,
    /// Everything else: grants, roles and users, databases, `SET` and other server settings,
    /// `COPY`, `VACUUM`, `PRAGMA`, `ATTACH`, `CALL`, killing sessions, and any statement this
    /// classifier doesn't know.
    Admin,
}

impl StatementKind {
    pub fn description(self) -> &'static str {
        match self {
            Self::Read => "reads",
            Self::Write => "changes data",
            Self::Schema => "changes the schema",
            Self::Transaction => "controls the transaction",
            Self::Admin => "administers the database",
        }
    }
}

/// Why a statement has no kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unclassified {
    #[error("there is no statement")]
    Empty,
    #[error("send one statement at a time; this text holds {0}")]
    Several(usize),
    #[error("the statement can't be parsed, so what it does is unknown: {0}")]
    Unparseable(String),
    /// The database might not run the statement that was read.
    #[error("the database may read this text differently, so what it does is unknown: {0}")]
    Ambiguous(Ambiguity),
}

/// What a database may read differently in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Ambiguity {
    #[error("a carriage return inside a comment ends it for some databases; leave it out")]
    CarriageReturn,
    #[error("MySQL and MariaDB run what is in a /*! \u{2026} */ comment; leave it out")]
    ExecutableComment,
    #[error(
        "a backslash before a quote escapes it for some servers only; write the string as \
         E'\u{2026}', or a quote as ''"
    )]
    Backslash,
    #[error(
        "a space that isn't a plain one, as pasted text can hold, is part of a name for some \
         databases; type it again"
    )]
    Space,
    #[error(
        "where a comment, a string or a quoted name ends isn't certain; leave out comments, and \
         write strings in plain quotes, with '' for a quote"
    )]
    Enclosure,
}

/// What [`analyze`] reads from one statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub kind: StatementKind,
    /// The schemas the statement's tables, views and functions are in.
    pub schemas: NamedSchemas,
}

/// Classifies `sql`, which must hold exactly one statement.
///
/// # Errors
///
/// As [`analyze`].
pub fn classify(sql: &str, dialect: Dialect) -> Result<StatementKind, Unclassified> {
    analyze(sql, dialect).map(|analysis| analysis.kind)
}

/// Classifies `sql`, which must hold exactly one statement, and finds the schemas it names.
///
/// # Errors
///
/// [`Unclassified`] when the text holds no statement, several, one the dialect's parser can't
/// read, or one the database could read as another.
pub fn analyze(sql: &str, dialect: Dialect) -> Result<Analysis, Unclassified> {
    let Some(statement) = read(sql, dialect)? else {
        return cql::analyze(sql);
    };
    let mut classifier = Classifier {
        dialect,
        nested: 0,
        kind: StatementKind::Read,
        names: NameCollector::new(dialect),
    };
    // The visitor never breaks, so the flow it returns says nothing.
    let _ = statement.visit(&mut classifier);
    Ok(Analysis {
        kind: classifier.kind,
        schemas: classifier.names.finish(),
    })
}

/// The one statement `sql` holds, once it is certain that the database reads the same one;
/// `None` for a dialect `sqlparser` doesn't read (CQL).
fn read(sql: &str, dialect: Dialect) -> Result<Option<Statement>, Unclassified> {
    let statement = dialect
        .sqlparser_dialect()
        .map(|parser| parse_one(parser, &as_parsed(sql, dialect)))
        .transpose()?;
    agreement::check(sql, dialect).map_err(Unclassified::Ambiguous)?;
    Ok(statement)
}

fn parse_one(
    parser: &dyn sqlparser::dialect::Dialect,
    sql: &str,
) -> Result<Statement, Unclassified> {
    let mut statements = Parser::parse_sql(parser, sql).map_err(|error| {
        let message = error.to_string();
        let message = message
            .strip_prefix("sql parser error: ")
            .unwrap_or(&message);
        Unclassified::Unparseable(message.to_owned())
    })?;
    match (statements.pop(), statements.len()) {
        (None, _) => Err(Unclassified::Empty),
        (Some(statement), 0) => Ok(statement),
        (Some(_), others) => Err(Unclassified::Several(others + 1)),
    }
}

/// The text to parse for `sql`: the statement itself, or, for a few that `sqlparser` can't
/// read, one it can that does the same.
fn as_parsed(sql: &str, dialect: Dialect) -> Cow<'_, str> {
    match dialect {
        Dialect::Mysql => mysql_as_parsed(sql),
        Dialect::Snowflake => snowflake_as_parsed(sql),
        Dialect::Databricks => databricks_as_parsed(sql),
        _ => Cow::Borrowed(sql),
    }
}

/// MariaDB's `ANALYZE` before a statement runs the statement and explains it, as MySQL's
/// `EXPLAIN ANALYZE` does, but `sqlparser` only reads `ANALYZE TABLE`; so such a statement is
/// read as the `EXPLAIN ANALYZE` it is, which classifies it by the statement it runs. `ANALYZE
/// TABLE`, and its `LOCAL` and `NO_WRITE_TO_BINLOG` forms, are left as they are.
fn mysql_as_parsed(sql: &str) -> Cow<'_, str> {
    match leading_words(sql, Dialect::Mysql, 2).as_slice() {
        [(first, _), (second, _)]
            if first == "analyze"
                && !matches!(second.as_str(), "table" | "local" | "no_write_to_binlog") =>
        {
            Cow::Owned(format!("EXPLAIN {sql}"))
        }
        _ => Cow::Borrowed(sql),
    }
}

/// The kinds of object, besides a table, that Snowflake's `DESCRIBE` takes in one word.
const SNOWFLAKE_DESCRIBED_KINDS: &[&str] = &[
    "alert",
    "database",
    "function",
    "integration",
    "pipe",
    "procedure",
    "schema",
    "sequence",
    "share",
    "stage",
    "stream",
    "task",
    "user",
    "view",
    "warehouse",
];

/// `sqlparser` reads Snowflake's `DESCRIBE TABLE t` but not `DESCRIBE VIEW v`, `DESCRIBE
/// STAGE s` or `DESCRIBE WAREHOUSE w`, which read as much as it does: every `DESCRIBE` only
/// reads, so those kinds are read as `TABLE`. A kind of two words (`DESCRIBE FILE FORMAT f`),
/// or what doesn't parse as a table's name (`DESCRIBE FUNCTION f(NUMBER)`), stays unknown.
/// Nor does it read `EXPLAIN USING JSON …`, whose format changes nothing about the statement
/// it explains, so the format is left out.
fn snowflake_as_parsed(sql: &str) -> Cow<'_, str> {
    let words = leading_words(sql, Dialect::Snowflake, 3);
    let replace = |range: &Range<usize>, with: &str| {
        Cow::Owned(format!(
            "{}{with}{}",
            &sql[..range.start],
            &sql[range.end..]
        ))
    };
    match words.as_slice() {
        [(first, _), (kind, kind_range), ..]
            if matches!(first.as_str(), "describe" | "desc")
                && SNOWFLAKE_DESCRIBED_KINDS.contains(&kind.as_str()) =>
        {
            replace(kind_range, "TABLE")
        }
        [(first, _), (using, using_range), (_, format_range)]
            if first == "explain" && using == "using" =>
        {
            replace(&(using_range.start..format_range.end), "")
        }
        _ => Cow::Borrowed(sql),
    }
}

/// The words after Databricks's `DESCRIBE` that say what to describe, or how much: every
/// `DESCRIBE` only reads.
const DATABRICKS_DESCRIBED: &[&str] = &[
    "catalog",
    "database",
    "detail",
    "extended",
    "formatted",
    "function",
    "history",
    "schema",
    "table",
    "volume",
];

/// The modes Databricks's `EXPLAIN` takes before the statement it explains.
const DATABRICKS_EXPLAIN_MODES: &[&str] = &["codegen", "cost", "extended", "formatted"];

/// `sqlparser` reads Databricks's `DESCRIBE orders` but not `DESCRIBE TABLE orders`, `DESCRIBE
/// HISTORY orders` or `DESCRIBE DETAIL orders`, and reads `EXPLAIN EXTENDED` but not `EXPLAIN
/// COST`: the word is left out, since it changes nothing about what the statement reads. A
/// `DESCRIBE` of something that doesn't parse as a table's name (`DESCRIBE FUNCTION f(INT)`)
/// stays unknown.
fn databricks_as_parsed(sql: &str) -> Cow<'_, str> {
    let words = leading_words(sql, Dialect::Databricks, 2);
    let without =
        |range: &Range<usize>| Cow::Owned(format!("{}{}", &sql[..range.start], &sql[range.end..]));
    match words.as_slice() {
        [(first, _), (kind, kind_range)]
            if matches!(first.as_str(), "describe" | "desc")
                && DATABRICKS_DESCRIBED.contains(&kind.as_str()) =>
        {
            without(kind_range)
        }
        [(first, _), (mode, mode_range)]
            if first == "explain" && DATABRICKS_EXPLAIN_MODES.contains(&mode.as_str()) =>
        {
            without(mode_range)
        }
        _ => Cow::Borrowed(sql),
    }
}

/// The first `count` meaningful tokens of `sql`, lowercased, with where each is.
fn leading_words(sql: &str, dialect: Dialect, count: usize) -> Vec<(String, Range<usize>)> {
    tokenize(sql, dialect)
        .into_iter()
        .filter(|token| !token.kind.is_trivia())
        .take(count)
        .map(|token| (sql[token.range.clone()].to_ascii_lowercase(), token.range))
        .collect()
}

/// How deep SQL inside a function's text inside another's is read. Every level is parsed again
/// as part of all those around it: 3,000 of them, in 150 kB, took nine seconds. Chosen above the
/// one level that is of any use.
const MOST_NESTED_TEXTS: usize = 4;

/// Walks every statement, query, expression and table in the tree, nested ones included,
/// keeping the most demanding kind seen. Nesting is how writes hide: `WITH d AS (DELETE …)
/// SELECT …` is a query whose `WITH` holds a `DELETE` statement.
struct Classifier {
    dialect: Dialect,
    /// How many functions' texts deep the statement being visited is.
    nested: usize,
    kind: StatementKind,
    names: NameCollector,
}

impl Classifier {
    fn raise(&mut self, kind: StatementKind) {
        self.kind = self.kind.max(kind);
    }
}

impl Visitor for Classifier {
    type Break = ();

    fn pre_visit_statement(&mut self, statement: &Statement) -> ControlFlow<()> {
        self.raise(statement_kind(statement));
        self.names.statement(statement);
        ControlFlow::Continue(())
    }

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<()> {
        // `FOR UPDATE` and its kin take row locks, which only writers need.
        if !query.locks.is_empty() {
            self.raise(StatementKind::Write);
        }
        self.names.query_starts(query);
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &Query) -> ControlFlow<()> {
        self.names.query_ends();
        ControlFlow::Continue(())
    }

    fn pre_visit_select(&mut self, select: &Select) -> ControlFlow<()> {
        // `SELECT … INTO new_table` (PostgreSQL) creates a table; MySQL's `INTO @variable`
        // sets variables. Neither only reads.
        if select.into.is_some() {
            self.raise(StatementKind::Schema);
        }
        self.names.select(select);
        ControlFlow::Continue(())
    }

    fn pre_visit_relation(&mut self, relation: &ObjectName) -> ControlFlow<()> {
        self.names.relation(relation);
        ControlFlow::Continue(())
    }

    /// A function in `FROM` is a table with arguments to the parser, or a function of its own
    /// after `LATERAL`.
    fn pre_visit_table_factor(&mut self, table: &TableFactor) -> ControlFlow<()> {
        match table {
            TableFactor::Function { name, args, .. } => self.call(name, args),
            TableFactor::Table {
                name,
                args: Some(arguments),
                ..
            } => self.call(name, &arguments.args),
            // Snowflake's `TABLE('name')`. A function's call within is visited on its own.
            TableFactor::TableFunction { expr, .. } if !matches!(expr, Expr::Function(_)) => {
                self.names.hidden();
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
        match expr {
            Expr::Function(function) => {
                self.call(&function.name, functions::arguments(function));
            }
            // What ClickHouse's `IN` compares with may be a table, by its name alone.
            Expr::InList { list, .. } if self.dialect == Dialect::ClickHouse => {
                if let [only] = list.as_slice() {
                    self.names.expression(only);
                }
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }
}

impl Classifier {
    fn call(&mut self, name: &ObjectName, arguments: &[FunctionArg]) {
        self.names.function(name);
        match functions::effect(name, self.dialect) {
            Effect::Unknown => {}
            Effect::ReadsNamed => self.names.hidden(),
            Effect::Administers => self.raise(StatementKind::Admin),
            Effect::RunsSql { texts } => {
                for sql in functions::sql_texts(arguments, texts) {
                    self.run_sql(sql);
                }
            }
        }
    }

    /// Visits the statement in `sql`, which a function runs, as part of the one that calls it.
    /// What can't be read, is only known when it runs, or is nested too deep could be anything.
    fn run_sql(&mut self, sql: Option<&str>) {
        let statement = sql
            .filter(|_| self.nested < MOST_NESTED_TEXTS)
            .and_then(|sql| read(sql, self.dialect).ok().flatten());
        match statement {
            Some(statement) => {
                self.nested += 1;
                let queries = self.names.set_aside();
                let _ = statement.visit(self);
                self.names.resume(queries);
                self.nested -= 1;
            }
            None => self.raise(StatementKind::Admin),
        }
    }
}

/// The kind of one statement on its own; what it holds is visited separately.
fn statement_kind(statement: &Statement) -> StatementKind {
    use StatementKind::{Admin, Read, Schema, Transaction, Write};
    match statement {
        // EXPLAIN's own kind is reading; the statement it explains is visited too, which is
        // what makes `EXPLAIN ANALYZE DELETE …` (which runs the DELETE) a write.
        Statement::Query(_)
        | Statement::Explain { .. }
        | Statement::ExplainTable { .. }
        | Statement::ShowFunctions { .. }
        | Statement::ShowVariable { .. }
        | Statement::ShowStatus { .. }
        | Statement::ShowVariables { .. }
        | Statement::ShowCreate { .. }
        | Statement::ShowColumns { .. }
        | Statement::ShowCatalogs { .. }
        | Statement::ShowDatabases { .. }
        | Statement::ShowSchemas { .. }
        | Statement::ShowCharset(_)
        | Statement::ShowObjects(_)
        | Statement::ShowTables { .. }
        | Statement::ShowViews { .. }
        | Statement::ShowCollation { .. }
        // Snowflake's `LIST @stage`, which lists a stage's files.
        | Statement::List(_) => Read,

        Statement::Insert(_)
        | Statement::Update(_)
        | Statement::Delete(_)
        | Statement::Merge(_)
        | Statement::Truncate(_)
        | Statement::Lock(_)
        | Statement::LockTables { .. }
        | Statement::UnlockTables
        // Snowflake's `COPY INTO t` loads a stage's files into a table, as an `INSERT` would.
        // `COPY INTO @stage` writes files instead, as `COPY` does elsewhere, and falls through
        // to administration.
        | Statement::CopyIntoSnowflake {
            kind: CopyIntoSnowflakeKind::Table,
            ..
        } => Write,

        // Dropping a database, a role or a user is administration, like creating one (which
        // falls through to the last arm).
        Statement::Drop {
            object_type: ObjectType::Database | ObjectType::Role | ObjectType::User,
            ..
        } => Admin,

        Statement::CreateView(_)
        | Statement::CreateTable(_)
        | Statement::CreateVirtualTable { .. }
        | Statement::CreateIndex(_)
        | Statement::CreateSchema { .. }
        | Statement::CreateFunction(_)
        | Statement::CreateTrigger(_)
        | Statement::CreateProcedure { .. }
        | Statement::CreateSequence { .. }
        | Statement::CreateDomain(_)
        | Statement::CreateType { .. }
        | Statement::CreatePolicy(_)
        | Statement::CreateCollation(_)
        | Statement::CreateOperator(_)
        | Statement::CreateOperatorFamily(_)
        | Statement::CreateOperatorClass(_)
        | Statement::CreateTextSearch(_)
        | Statement::AlterTable(_)
        | Statement::AlterSchema(_)
        | Statement::AlterIndex { .. }
        | Statement::AlterView { .. }
        | Statement::AlterFunction(_)
        | Statement::AlterType(_)
        | Statement::AlterCollation(_)
        | Statement::AlterOperator(_)
        | Statement::AlterOperatorFamily(_)
        | Statement::AlterOperatorClass(_)
        | Statement::AlterTextSearch(_)
        | Statement::AlterPolicy(_)
        | Statement::Drop { .. }
        | Statement::DropFunction(_)
        | Statement::DropDomain(_)
        | Statement::DropProcedure { .. }
        | Statement::DropPolicy(_)
        | Statement::DropOperator(_)
        | Statement::DropOperatorFamily(_)
        | Statement::DropOperatorClass(_)
        | Statement::DropTrigger(_)
        | Statement::Comment { .. }
        | Statement::RenameTable(_) => Schema,

        // GoogleSQL's and Snowflake Scripting's `BEGIN … END` block, which `sqlparser` reads as
        // a `BEGIN` holding statements: no transaction, but a script, which is administration
        // like the rest of their procedural languages (`IF`, `DECLARE`, `SET`, `CALL`). Its
        // statements are visited too.
        Statement::StartTransaction {
            has_end_keyword: true,
            ..
        } => Admin,

        Statement::StartTransaction { .. }
        | Statement::Commit { .. }
        | Statement::Rollback { .. }
        | Statement::Savepoint { .. }
        | Statement::ReleaseSavepoint { .. } => Transaction,

        // Not listed, so administration:
        // - `CALL`: a procedure's body can do anything, grants and DDL included, and the
        //   parser can't see into it, which is the rule for statements it can't read.
        // - `LOAD DATA`, like `COPY`, reads files.
        // - Extensions load code into the server.
        // - Anything else, deliberately not listed one by one: a statement added to
        //   sqlparser later, or one overlooked here, must not slip through as anything less.
        _ => Admin,
    }
}
