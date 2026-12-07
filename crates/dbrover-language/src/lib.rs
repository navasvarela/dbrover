//! The query languages DbRover's consoles speak, and what each knows about its own commands:
//! how a script splits into them, the tokens to highlight, the words to complete and what a
//! command may change.
//!
//! [`QueryLanguage`] is what a driver speaks. SQL is one language among several, with a
//! [`Dialect`] per engine; the features that only make sense in SQL (formatting, the linter,
//! parameters, explain, the grid's edits, the SQL export formats) ask a language for its
//! dialect and stay hidden when it has none.
//!
//! Code outside this crate asks a language through its methods and never matches on its
//! variants, so a language added for a new engine changes no other crate (see
//! `docs/nosql.md`, N0a).

mod chart_block;
mod documents;
pub mod mongo;
mod parameters;
pub mod partiql;
pub mod redis;
pub mod search;
#[cfg(any(test, feature = "test-language"))]
mod test_language;

use std::ops::Range;

pub use chart_block::ChartBlock;
use dbrover_core::{
    CatalogPath, DriverKind, NodeKind, Quoting, ResultShape, ServerInfo, object_source,
};
use dbrover_plan::PlanFormat;
use dbrover_sql::Dialect;
pub use dbrover_sql::{
    Analysis, ExplainDepth, NamedSchemas, StatementKind, Token, TokenKind, Unclassified,
};
pub use documents::{DocumentEdit, DocumentView};
pub use parameters::Literal;

/// How the grid's edits of rows are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditsRun {
    /// In a transaction of the dialect's, all or none.
    Transaction(Dialect),
    /// One command at a time, each taking effect as it runs: Redis, MongoDB, Elasticsearch and
    /// CQL have no transaction to undo the ones before a command that fails.
    OneByOne,
}

/// A command made to show its plan rather than run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explained {
    pub text: String,
    /// Where the original command starts in `text`, so an error's position can be moved back
    /// onto it.
    pub prefix_len: usize,
    /// The format of the plan the database answers with, when it is one value DbRover draws as
    /// a tree; `None` when the plan comes as rows to show as they are.
    pub plan: Option<PlanFormat>,
}

/// The language of a data source's console, of the MCP server's statements, and of the
/// commands the safety checks classify.
///
/// A closed enum, like `DriverKind`: see `docs/adr/0002-native-drivers-behind-a-trait.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryLanguage {
    Sql(Dialect),
    /// Redis's commands, for Redis, Valkey and Dragonfly.
    Redis,
    /// A subset of the MongoDB shell's syntax, read by DbRover itself.
    Mongo,
    /// Requests to Elasticsearch's and OpenSearch's REST APIs, as Kibana's Dev Tools write them.
    Search,
    /// PartiQL, as Amazon DynamoDB runs it.
    PartiQl,
    /// A language of one command per line, built only for tests: it has no dialect, so it runs
    /// through the paths a non-SQL engine will take.
    #[cfg(any(test, feature = "test-language"))]
    Test,
}

impl QueryLanguage {
    /// The language's name in messages.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Sql(dialect) => dialect.display_name(),
            Self::Redis => "Redis",
            Self::Mongo => "MongoDB",
            Self::Search => "Elasticsearch",
            Self::PartiQl => "PartiQL",
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => "the test language",
        }
    }

    /// The SQL dialect, for features with no meaning outside SQL. `None` hides them.
    pub fn dialect(self) -> Option<Dialect> {
        match self {
            Self::Sql(dialect) => Some(dialect),
            Self::Redis | Self::Mongo | Self::Search | Self::PartiQl => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// How the grid's edits are applied, for a language whose results the grid can edit;
    /// `None` for one whose results it can't.
    pub fn edits_run(self) -> Option<EditsRun> {
        match self {
            Self::Sql(dialect) if dialect.has_transactions() => {
                Some(EditsRun::Transaction(dialect))
            }
            Self::Sql(_) => Some(EditsRun::OneByOne),
            Self::Redis | Self::Mongo | Self::Search | Self::PartiQl => Some(EditsRun::OneByOne),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// The key `command` reads whole, which the grid edits a command at a time and the key bar
    /// acts on; `None` for any other command, and in a language without keys.
    pub fn key_view(self, command: &str) -> Option<redis::KeyView> {
        match self {
            Self::Redis => redis::KeyView::of(command),
            Self::Sql(_) | Self::Mongo | Self::Search | Self::PartiQl => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// Whether the language has a way to show a command's plan to `depth`, on `server`.
    pub fn can_explain(self, depth: ExplainDepth, server: Option<&ServerInfo>) -> bool {
        match (self.explain_style(), depth) {
            (None, _) => false,
            (Some(_), ExplainDepth::Estimated) => true,
            (Some(ExplainStyle::Prefix(dialect)), ExplainDepth::Analysed) => {
                dialect.plan_request(depth, server).is_some()
            }
            (
                Some(ExplainStyle::MongoShell | ExplainStyle::SearchProfile),
                ExplainDepth::Analysed,
            ) => false,
        }
    }

    /// `command` made to show its plan, to `depth`, on `server`: SQL's `EXPLAIN` prefix,
    /// asking for a plan to draw where the dialect has one, a MongoDB `find` or `aggregate`
    /// with `.explain("executionStats")` after it, or a search with `"profile": true` in its
    /// body, which runs it and shows its profile. `None` for a command, or a language, that
    /// has no plan to show to that depth: only a drawn plan is analysed.
    pub fn explain(
        self,
        command: &str,
        server: Option<&ServerInfo>,
        depth: ExplainDepth,
    ) -> Option<Explained> {
        match (self.explain_style()?, depth) {
            (ExplainStyle::Prefix(dialect), depth) => {
                let (prefix, plan) = match (dialect.plan_request(depth, server), depth) {
                    (Some(request), _) => (request.prefix, Some(request.format)),
                    (None, ExplainDepth::Estimated) => (dialect.explain_prefix(server), None),
                    (None, ExplainDepth::Analysed) => return None,
                };
                Some(Explained {
                    text: format!("{prefix}{command}"),
                    prefix_len: prefix.len(),
                    plan,
                })
            }
            (ExplainStyle::MongoShell, ExplainDepth::Estimated) => {
                mongo::explain(command).map(|text| Explained {
                    text,
                    prefix_len: 0,
                    plan: None,
                })
            }
            (ExplainStyle::MongoShell, ExplainDepth::Analysed) => None,
            (ExplainStyle::SearchProfile, ExplainDepth::Estimated) => {
                search::explain(command).map(|text| Explained {
                    text,
                    prefix_len: 0,
                    plan: None,
                })
            }
            (ExplainStyle::SearchProfile, ExplainDepth::Analysed) => None,
        }
    }

    fn explain_style(self) -> Option<ExplainStyle> {
        match self {
            Self::Sql(dialect) if dialect.explains() => Some(ExplainStyle::Prefix(dialect)),
            Self::Sql(_) => None,
            Self::Mongo => Some(ExplainStyle::MongoShell),
            Self::Search => Some(ExplainStyle::SearchProfile),
            Self::Redis | Self::PartiQl => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// What `command` returns, as Run to file must know before it runs: rows for SQL, and
    /// documents for a MongoDB `find` or `aggregate` and for a search. `None` for a command
    /// whose result DbRover
    /// doesn't write straight to a file.
    pub fn result_shape(self, command: &str) -> Option<ResultShape> {
        match self {
            Self::Sql(_) => Some(ResultShape::Rows),
            Self::Mongo => mongo::returns_documents(command).then_some(ResultShape::Documents),
            Self::Search => search::returns_documents(command).then_some(ResultShape::Documents),
            Self::PartiQl => partiql::returns_documents(command).then_some(ResultShape::Documents),
            Self::Redis => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// Where the documents `command` reads can be changed, when they can be edited in the grid
    /// a command at a time: a MongoDB `find` on one collection, or a search whose hits are
    /// documents. `None` for any other command, and in another language.
    pub fn document_view(self, command: &str) -> Option<DocumentView> {
        match self {
            Self::Mongo => mongo::CollectionView::of(command).map(DocumentView::Collection),
            Self::Search => search::IndexView::of(command).map(DocumentView::Index),
            Self::Sql(_) | Self::Redis | Self::PartiQl => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// The table whose description a result of `command`'s documents waits for before it can
    /// be edited: a DynamoDB `SELECT` of one table, whose items are found by a primary key only
    /// the database knows. `None` for any other command, and in another language, whose view
    /// [`Self::document_view`] gives at once.
    pub fn documents_table(self, command: &str) -> Option<String> {
        match self {
            Self::PartiQl => partiql::TableView::source(command),
            Self::Sql(_) | Self::Redis | Self::Mongo | Self::Search => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// The view of `command`'s documents once [`Self::documents_table`]'s table is described,
    /// with `primary_key` its key's attributes in order.
    pub fn described_view(self, command: &str, primary_key: &[String]) -> Option<DocumentView> {
        match self {
            Self::PartiQl if !primary_key.is_empty() => {
                let table = partiql::TableView::source(command)?;
                Some(DocumentView::Table(partiql::TableView::new(
                    table,
                    primary_key.to_vec(),
                )))
            }
            _ => None,
        }
    }

    /// Why a result of documents that [`Self::document_view`] has no view of can't be edited.
    pub fn uneditable_documents(self) -> &'static str {
        match self {
            Self::Search => {
                "Only the hits of a search can be edited, not an aggregation's or another answer"
            }
            Self::Mongo | Self::Sql(_) | Self::Redis => {
                "Only the documents a find returns from one collection can be edited"
            }
            Self::PartiQl => "Only the items a SELECT reads from one table can be edited",
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => "This language's documents can't be edited",
        }
    }

    /// How names are quoted when DbRover writes them in a message: the dialect's way, or
    /// standard SQL's for a language without one.
    pub fn quoting(self) -> Quoting {
        self.dialect().map_or(Quoting::STANDARD, Dialect::quoting)
    }

    /// Splits a console's text into the commands DbRover sends one at a time.
    ///
    /// Each range covers one command from its first to its last meaningful token, as
    /// [`dbrover_sql::split_statements`] does for SQL: surrounding whitespace, comments and
    /// terminators are left out, and a stretch with no command in it is dropped.
    pub fn split(self, script: &str) -> Vec<Range<usize>> {
        match self {
            Self::Sql(dialect) => dbrover_sql::split_statements(script, dialect),
            Self::Redis => redis::split(script),
            Self::Mongo => mongo::split(script),
            Self::Search => search::split(script),
            Self::PartiQl => partiql::split(script),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::split(script),
        }
    }

    /// Splits `text` into tokens that together cover every byte of it, in order: what the
    /// editor highlights and the splitter reads.
    pub fn tokens(self, text: &str) -> Vec<Token> {
        match self {
            Self::Sql(dialect) => dbrover_sql::tokenize(text, dialect),
            Self::Redis => redis::tokenize(text),
            Self::Mongo => mongo::tokenize(text),
            Self::Search => search::tokenize(text),
            Self::PartiQl => partiql::tokenize(text),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::tokenize(text),
        }
    }

    /// Whether `word`, a [`TokenKind::Word`], is highlighted as one of the language's own
    /// words: ignoring case, except in MongoDB's case-sensitive shell and a search request's
    /// endpoints.
    pub fn is_keyword(self, word: &str) -> bool {
        match self {
            Self::Sql(dialect) => dialect.is_keyword(word),
            Self::Redis => redis::is_command(word),
            Self::Mongo => mongo::is_keyword(word),
            Self::Search => search::is_keyword(word),
            Self::PartiQl => partiql::is_keyword(word),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::is_keyword(word),
        }
    }

    /// The language's own words, sorted, for completion: lowercase, except where
    /// [`Self::completion_keeps_case`] says they are written as listed.
    pub fn completion_words(self) -> &'static [&'static str] {
        match self {
            Self::Sql(dialect) => dialect.keywords(),
            Self::Redis => redis::completion_words(),
            Self::Mongo => mongo::completion_words(),
            Self::Search => search::completion_words(),
            Self::PartiQl => partiql::completion_words(),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::KEYWORDS,
        }
    }

    /// Whether completion inserts the language's words as listed, whatever the case typed:
    /// MongoDB's methods and operators are case-sensitive (`insertOne`), and so are a search
    /// request's endpoints and keys (`_search`, `match_all`), while SQL's keywords and Redis's
    /// commands follow the case being typed.
    pub fn completion_keeps_case(self) -> bool {
        matches!(self, Self::Mongo | Self::Search)
    }

    /// The kinds of catalog objects completion offers by name, from what the explorer has
    /// loaded: an Elasticsearch cluster's indices, aliases and data streams, or DynamoDB's
    /// tables. Empty for SQL, whose names completion finds by the clause, and for a language
    /// whose commands name no object of the explorer's.
    pub fn named_objects(self) -> &'static [NodeKind] {
        match self {
            Self::Search => &[NodeKind::SearchIndex],
            Self::PartiQl => &[NodeKind::Table],
            Self::Sql(_) | Self::Redis | Self::Mongo => &[],
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => &[],
        }
    }

    /// What **Open data** runs on the catalog object at `path`, for a language that reads a
    /// table or index whole in its own words: PartiQL's `SELECT *` of a DynamoDB table or of
    /// one of its indexes, DuckDB's of a file in a bucket (C2), by its address, and Trino's of
    /// a table by its catalog, schema and name, limited (C3). `None` for any other object, and
    /// for the languages whose objects the app reads by their kind (SQL's tables, Redis's keys,
    /// MongoDB's collections and search indices).
    pub fn read_all(self, path: &CatalogPath) -> Option<String> {
        match self {
            Self::PartiQl => partiql::read_all(path),
            Self::Sql(Dialect::DuckDb) => read_object(path),
            Self::Sql(Dialect::Trino) => read_catalog_table(path),
            Self::Sql(Dialect::BigQuery) => read_bigquery_table(path),
            Self::Sql(Dialect::Snowflake) => read_snowflake_table(path),
            Self::Sql(Dialect::Databricks) => read_databricks_table(path),
            Self::Sql(_) | Self::Redis | Self::Mongo | Self::Search => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// What completion shows beside `word`, one of [`Self::completion_words`]: the arguments
    /// a Redis command or a MongoDB method takes, or how a search endpoint is called. `None`
    /// where the language has nothing to add.
    pub fn completion_detail(self, word: &str) -> Option<&'static str> {
        match self {
            Self::Redis => redis::syntax(word),
            Self::Mongo => mongo::syntax(word),
            Self::Search => search::syntax(word),
            Self::PartiQl => partiql::syntax(word),
            Self::Sql(_) => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => None,
        }
    }

    /// Why `command` may touch everything, which is rarely what was meant, for the warning
    /// before it runs: an `UPDATE` or `DELETE` without `WHERE` in SQL. `None` for any other
    /// command. Each language lists its own.
    pub fn hazard(self, command: &str) -> Option<&'static str> {
        match self {
            Self::Sql(dialect) => {
                dbrover_sql::hazard(command, dialect).map(dbrover_sql::Hazard::description)
            }
            Self::Redis => redis::hazard(command),
            Self::Mongo => mongo::hazard(command),
            Self::Search => search::hazard(command),
            // Each UPDATE and DELETE changes one item; a SELECT that reads everything is the
            // scan guard's to catch, since only the database knows a table's keys.
            Self::PartiQl => None,
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::hazard(command),
        }
    }

    /// What `command`, which must hold exactly one command, may change.
    ///
    /// # Errors
    ///
    /// [`Unclassified`] when the text holds no command, several, or one the language can't
    /// read. What such a command does is unknown, and the safety checks refuse it.
    pub fn classify(self, command: &str) -> Result<StatementKind, Unclassified> {
        self.analyze(command).map(|analysis| analysis.kind)
    }

    /// What `command` may change, as [`Self::classify`] says, and the schemas it names, for
    /// the MCP server's allow-list. A language without schemas names none it can be sure of,
    /// which the allow-list treats as unknown.
    ///
    /// # Errors
    ///
    /// [`Unclassified`], as [`Self::classify`].
    pub fn analyze(self, command: &str) -> Result<Analysis, Unclassified> {
        match self {
            Self::Sql(dialect) => dbrover_sql::analyze(command, dialect),
            Self::Redis => redis::classify(command).map(|kind| Analysis {
                kind,
                schemas: NamedSchemas::Unknown,
            }),
            Self::Mongo => mongo::classify(command).map(|kind| Analysis {
                kind,
                schemas: NamedSchemas::Unknown,
            }),
            Self::Search => search::classify(command).map(|kind| Analysis {
                kind,
                schemas: NamedSchemas::Unknown,
            }),
            Self::PartiQl => partiql::classify(command).map(|kind| Analysis {
                kind,
                schemas: NamedSchemas::Unknown,
            }),
            #[cfg(any(test, feature = "test-language"))]
            Self::Test => test_language::classify(command).map(|kind| Analysis {
                kind,
                schemas: NamedSchemas::Unknown,
            }),
        }
    }
}

/// How a language shows a command's plan.
#[derive(Debug, Clone, Copy)]
enum ExplainStyle {
    /// A prefix before the statement, the dialect's own.
    Prefix(Dialect),
    /// `.explain("executionStats")` after a `find` or `aggregate`.
    MongoShell,
    /// `"profile": true` in a search's body.
    SearchProfile,
}

impl From<DriverKind> for QueryLanguage {
    fn from(driver: DriverKind) -> Self {
        match driver {
            DriverKind::Postgres => Self::Sql(Dialect::Postgres),
            DriverKind::Sqlite => Self::Sql(Dialect::Sqlite),
            DriverKind::Mysql => Self::Sql(Dialect::Mysql),
            DriverKind::SqlServer => Self::Sql(Dialect::SqlServer),
            DriverKind::DuckDb => Self::Sql(Dialect::DuckDb),
            DriverKind::ClickHouse => Self::Sql(Dialect::ClickHouse),
            DriverKind::Redis => Self::Redis,
            DriverKind::Mongo => Self::Mongo,
            DriverKind::Elasticsearch => Self::Search,
            DriverKind::Cassandra => Self::Sql(Dialect::Cassandra),
            DriverKind::DynamoDb => Self::PartiQl,
            DriverKind::Athena | DriverKind::Trino => Self::Sql(Dialect::Trino),
            DriverKind::BigQuery => Self::Sql(Dialect::BigQuery),
            DriverKind::Snowflake => Self::Sql(Dialect::Snowflake),
            DriverKind::Databricks => Self::Sql(Dialect::Databricks),
        }
    }
}

/// The index of the command to run for a cursor at byte offset `cursor`, among `commands` as
/// [`QueryLanguage::split`] gives them: the command containing it, else the nearest one before
/// it, else the first one after it. The same for every language.
pub fn command_at(commands: &[Range<usize>], cursor: usize) -> Option<usize> {
    dbrover_sql::statement_at(commands, cursor)
}

/// `SELECT *` of the file or table at `path` in a bucket, as DuckDB reads it (C2).
fn read_object(path: &CatalogPath) -> Option<String> {
    Some(format!("SELECT * FROM {};", object_source(path)?))
}

/// How many rows **Open data** asks Athena or Trino for: two of the console's pages. Athena
/// runs a query to its end whatever the console reads, and bills what it scanned, so a table's
/// rows are never read whole unasked (`docs/cloud-data.md`, C3); a `LIMIT` also lets it stop
/// reading files early. Trino would stop when the console stops reading, but both engines
/// share the dialect, and the limit is as useful to see what a table holds.
const OPEN_DATA_LIMIT: usize = 1000;

/// `SELECT *` of the table or view at `path` by its catalog, schema and name, as Athena's and
/// Trino's explorers list them, with [`OPEN_DATA_LIMIT`].
fn read_catalog_table(path: &CatalogPath) -> Option<String> {
    let object = path.last()?;
    if !matches!(object.kind, NodeKind::Table | NodeKind::View) {
        return None;
    }
    let quoting = Dialect::Trino.quoting();
    let name = [
        path.name_of(NodeKind::Database)?,
        path.name_of(NodeKind::Schema)?,
        &object.name,
    ]
    .map(|name| quoting.identifier_if_needed(name))
    .join(".");
    Some(format!("SELECT * FROM {name} LIMIT {OPEN_DATA_LIMIT};"))
}

/// `SELECT *` of the table or view at `path` as BigQuery's explorer lists it, by its project,
/// dataset and name in one pair of backquotes, as BigQuery's own console writes it, with
/// [`OPEN_DATA_LIMIT`]. BigQuery bills the whole scan whatever the `LIMIT`; its dry run says
/// how much before it runs (`docs/cloud-data.md`, C4).
fn read_bigquery_table(path: &CatalogPath) -> Option<String> {
    let object = path.last()?;
    if !matches!(
        object.kind,
        NodeKind::Table | NodeKind::View | NodeKind::MaterializedView
    ) {
        return None;
    }
    let name = format!(
        "{}.{}.{}",
        path.name_of(NodeKind::Database)?,
        path.name_of(NodeKind::Schema)?,
        object.name
    );
    // GoogleSQL escapes a quote inside a quoted name with a backslash, never by doubling it.
    let quoted = name.replace('\\', "\\\\").replace('`', "\\`");
    Some(format!("SELECT * FROM `{quoted}` LIMIT {OPEN_DATA_LIMIT};"))
}

/// `SELECT *` of the table, view or materialized view at `path` by its catalog, schema and
/// name, each in backquotes unless plain and lower case, with [`OPEN_DATA_LIMIT`]. It runs on
/// the warehouse, which it starts if it is stopped, as Databricks's own sample data does
/// (`docs/cloud-data.md`, C6).
fn read_databricks_table(path: &CatalogPath) -> Option<String> {
    let object = path.last()?;
    if !matches!(
        object.kind,
        NodeKind::Table | NodeKind::View | NodeKind::MaterializedView
    ) {
        return None;
    }
    let quoting = Dialect::Databricks.quoting();
    let name = [
        path.name_of(NodeKind::Database)?,
        path.name_of(NodeKind::Schema)?,
        &object.name,
    ]
    .map(|name| quoting.identifier_if_needed(name))
    .join(".");
    Some(format!("SELECT * FROM {name} LIMIT {OPEN_DATA_LIMIT};"))
}

/// `SELECT *` of the table, view or materialized view at `path` by its database, schema and
/// name, each quoted where Snowflake's upper-case folding would change it, with
/// [`OPEN_DATA_LIMIT`]. It runs on the warehouse, which it resumes if it is suspended, as
/// Snowflake's own preview does (`docs/cloud-data.md`, C5).
fn read_snowflake_table(path: &CatalogPath) -> Option<String> {
    let object = path.last()?;
    if !matches!(
        object.kind,
        NodeKind::Table | NodeKind::View | NodeKind::MaterializedView
    ) {
        return None;
    }
    let quoting = Dialect::Snowflake.quoting();
    let name = [
        path.name_of(NodeKind::Database)?,
        path.name_of(NodeKind::Schema)?,
        &object.name,
    ]
    .map(|name| quoting.identifier_if_needed(name))
    .join(".");
    Some(format!("SELECT * FROM {name} LIMIT {OPEN_DATA_LIMIT};"))
}

#[cfg(test)]
mod tests {
    use dbrover_core::{FolderKind, ObjectKind, TableFormat};

    use super::*;

    #[test]
    fn trino_opens_a_table_by_its_three_names_and_a_limit() {
        let schema = CatalogPath::root()
            .child(NodeKind::Database, "AwsDataCatalog")
            .child(NodeKind::Schema, "sales");
        let trino = QueryLanguage::Sql(Dialect::Trino);
        let cases = [
            (
                schema.child(NodeKind::Table, "orders"),
                Some("SELECT * FROM \"AwsDataCatalog\".sales.orders LIMIT 1000;"),
            ),
            (
                schema.child(NodeKind::View, "Monthly Totals"),
                Some("SELECT * FROM \"AwsDataCatalog\".sales.\"Monthly Totals\" LIMIT 1000;"),
            ),
            (schema.child(NodeKind::Column, "id"), None),
            (schema.clone(), None),
        ];
        for (path, expected) in cases {
            assert_eq!(trino.read_all(&path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn bigquery_opens_a_table_by_its_whole_path_in_backquotes() {
        let dataset = CatalogPath::root()
            .child(NodeKind::Database, "my-project")
            .child(NodeKind::Schema, "sales");
        let bigquery = QueryLanguage::Sql(Dialect::BigQuery);
        let cases = [
            (
                dataset.child(NodeKind::Table, "orders"),
                Some("SELECT * FROM `my-project.sales.orders` LIMIT 1000;"),
            ),
            (
                dataset.child(NodeKind::View, "monthly totals"),
                Some("SELECT * FROM `my-project.sales.monthly totals` LIMIT 1000;"),
            ),
            (
                dataset.child(NodeKind::MaterializedView, "it`s"),
                Some("SELECT * FROM `my-project.sales.it\\`s` LIMIT 1000;"),
            ),
            (dataset.child(NodeKind::Column, "id"), None),
            (dataset.clone(), None),
        ];
        for (path, expected) in cases {
            assert_eq!(bigquery.read_all(&path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn databricks_opens_a_table_by_its_catalog_schema_and_name() {
        let schema = CatalogPath::root()
            .child(NodeKind::Database, "main")
            .child(NodeKind::Schema, "Sales EU");
        let tables = schema.child(NodeKind::Folder(FolderKind::Tables), "tables");
        let databricks = QueryLanguage::Sql(Dialect::Databricks);
        for (path, expected) in [
            (
                tables.child(NodeKind::Table, "orders"),
                Some("SELECT * FROM main.`Sales EU`.orders LIMIT 1000;"),
            ),
            (
                tables.child(NodeKind::MaterializedView, "Daily"),
                Some("SELECT * FROM main.`Sales EU`.`Daily` LIMIT 1000;"),
            ),
            (schema.child(NodeKind::Volume, "landing"), None),
            (schema.clone(), None),
        ] {
            assert_eq!(databricks.read_all(&path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn snowflake_opens_a_table_by_its_database_schema_and_name() {
        let schema = CatalogPath::root()
            .child(NodeKind::Database, "SHOP")
            .child(NodeKind::Schema, "Sales EU");
        let tables = schema.child(NodeKind::Folder(FolderKind::Tables), "tables");
        let snowflake = QueryLanguage::Sql(Dialect::Snowflake);
        for (path, expected) in [
            (
                tables.child(NodeKind::Table, "ORDERS"),
                Some("SELECT * FROM SHOP.\"Sales EU\".ORDERS LIMIT 1000;"),
            ),
            (
                tables.child(NodeKind::MaterializedView, "daily"),
                Some("SELECT * FROM SHOP.\"Sales EU\".\"daily\" LIMIT 1000;"),
            ),
            (schema.child(NodeKind::Stage, "LANDING"), None),
            (schema.clone(), None),
        ] {
            assert_eq!(snowflake.read_all(&path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn duckdb_opens_a_file_or_table_in_a_bucket_by_its_address() {
        let folder = CatalogPath::root()
            .child(NodeKind::Object(ObjectKind::Bucket), "s3://dbrover")
            .child(NodeKind::Object(ObjectKind::Folder), "sales");
        let file = |name: &str| folder.child(NodeKind::Object(ObjectKind::File), name);
        let duckdb = QueryLanguage::Sql(Dialect::DuckDb);
        let cases = [
            (
                duckdb,
                file("O'Brien.parquet"),
                Some("SELECT * FROM 's3://dbrover/sales/O''Brien.parquet';"),
            ),
            (duckdb, file("_SUCCESS"), None),
            (
                duckdb,
                folder.child(NodeKind::Object(ObjectKind::Table(TableFormat::Delta)), ""),
                Some("SELECT * FROM delta_scan('s3://dbrover/sales/');"),
            ),
            (duckdb, folder.clone(), None),
            (
                QueryLanguage::Sql(Dialect::Postgres),
                file("orders.parquet"),
                None,
            ),
        ];
        for (language, path, expected) in cases {
            assert_eq!(language.read_all(&path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn every_sql_driver_speaks_its_own_dialect() {
        let dialects: Vec<Option<Dialect>> = DriverKind::ALL
            .into_iter()
            .map(|driver| QueryLanguage::from(driver).dialect())
            .collect();
        assert_eq!(
            dialects,
            [
                Some(Dialect::Postgres),
                Some(Dialect::Sqlite),
                Some(Dialect::Mysql),
                Some(Dialect::SqlServer),
                Some(Dialect::DuckDb),
                Some(Dialect::ClickHouse),
                None,
                None,
                None,
                Some(Dialect::Cassandra),
                None,
                Some(Dialect::Trino),
                Some(Dialect::Trino),
                Some(Dialect::BigQuery),
                Some(Dialect::Snowflake),
                Some(Dialect::Databricks),
            ]
        );
        assert_eq!(QueryLanguage::from(DriverKind::Redis), QueryLanguage::Redis);
        assert_eq!(QueryLanguage::from(DriverKind::Mongo), QueryLanguage::Mongo);
        assert_eq!(
            QueryLanguage::from(DriverKind::Elasticsearch),
            QueryLanguage::Search
        );
    }

    #[test]
    fn sql_splits_and_classifies_as_dbrover_sql_does() {
        let language = QueryLanguage::Sql(Dialect::Postgres);
        let script = "select 1;\n-- note\ndelete from t";
        let commands = language.split(script);
        assert_eq!(
            commands,
            dbrover_sql::split_statements(script, Dialect::Postgres)
        );
        let kinds: Vec<_> = commands
            .iter()
            .map(|range| language.classify(&script[range.clone()]))
            .collect();
        assert_eq!(kinds, [Ok(StatementKind::Read), Ok(StatementKind::Write)]);
        assert_eq!(command_at(&commands, script.len()), Some(1));
    }

    #[test]
    fn sql_warns_of_what_dbrover_sql_does() {
        let language = QueryLanguage::Sql(Dialect::Mysql);
        assert_eq!(
            language.hazard("DELETE FROM orders"),
            Some(dbrover_sql::Hazard::DeleteWithoutWhere.description())
        );
        assert_eq!(language.hazard("DELETE FROM orders WHERE id = 1"), None);
    }

    #[test]
    fn cql_is_sql_without_explain_with_words_of_its_own() {
        let cql = QueryLanguage::Sql(Dialect::Cassandra);
        assert!(!cql.can_explain(ExplainDepth::Estimated, None));
        assert_eq!(
            cql.explain("SELECT * FROM t", None, ExplainDepth::Estimated),
            None
        );
        assert!(cql.is_keyword("KEYSPACE"));
        assert!(!QueryLanguage::Sql(Dialect::Postgres).is_keyword("keyspace"));
        assert!(cql.completion_words().contains(&"filtering"));
        assert_eq!(
            cql.hazard("TRUNCATE orders"),
            Some(dbrover_sql::Hazard::Truncate.description())
        );
        let script = "BEGIN BATCH INSERT INTO a (id) VALUES (1); APPLY BATCH; SELECT * FROM a";
        let kinds: Vec<_> = cql
            .split(script)
            .into_iter()
            .map(|range| cql.classify(&script[range]))
            .collect();
        assert_eq!(kinds, [Ok(StatementKind::Write), Ok(StatementKind::Read)]);
    }

    /// A Redshift console explains with plain `EXPLAIN`, whose text plan comes back as rows
    /// rather than a plan to draw, and offers no analysed plan.
    #[test]
    fn redshift_is_explained_as_text() {
        let redshift = dbrover_core::ServerInfo::new("Redshift", "1.0.123456")
            .on_service(Some(dbrover_core::ManagedService::Redshift));
        let sql = QueryLanguage::Sql(Dialect::Postgres);

        let explained = sql.explain("SELECT 1", Some(&redshift), ExplainDepth::Estimated);

        assert_eq!(
            explained,
            Some(Explained {
                text: "EXPLAIN SELECT 1".to_owned(),
                prefix_len: "EXPLAIN ".len(),
                plan: None,
            })
        );
        assert!(sql.can_explain(ExplainDepth::Estimated, Some(&redshift)));
        assert!(!sql.can_explain(ExplainDepth::Analysed, Some(&redshift)));
    }

    #[test]
    fn the_test_language_has_no_dialect() {
        assert_eq!(QueryLanguage::Test.dialect(), None);
    }
}
