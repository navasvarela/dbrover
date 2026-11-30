//! Generated DDL with options (W20, `docs/ddl-generation.md`): one table, some tables or a
//! schema, leaving out the columns the data source's rules or the user say to, and whatever
//! names them, with the parts and style asked for.
//!
//! A table comes in one of two shapes, by how its engine keeps it:
//! - [`CatalogTable`], written from the catalog through the object helpers' builder, where the
//!   engine keeps no `CREATE TABLE` (PostgreSQL, SQL Server);
//! - [`StoredTable`], the statement the server stores, split and edited (MySQL, MariaDB,
//!   SQLite, DuckDB, ClickHouse), so that whatever DbRover leaves alone stays exactly as the
//!   server wrote it.
//!
//! Generating takes three steps: decide each table's columns ([`decide`]), write each table
//! leaving out what names a left-out column, and put the statements in an order that runs.

mod catalog;
mod names;
mod stored;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use dbrover_core::{ColumnDetail, DdlRules, RuleMatch, TableOptions};

use super::{ObjectName, TableSpec};
use crate::Dialect;

/// What to write besides the columns. Each is honoured where the engine has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// Unique keys, foreign keys, checks and exclusion constraints. The primary key is part
    /// of the table, always written unless it names a left-out column.
    pub constraints: bool,
    pub indexes: bool,
    pub comments: bool,
    pub partitioning: bool,
    pub storage: bool,
    /// The sequences the columns' defaults use, created before the table.
    pub sequences: bool,
    /// `DROP TABLE IF EXISTS` (and `DROP VIEW`) before creating.
    pub drop_first: bool,
}

/// How tables are named in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// With their schema.
    Qualified,
    /// Without it, for running in another schema.
    Bare,
    /// As the server stores the statement, or qualified where DbRover writes it: Copy DDL's.
    AsStored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerateOptions {
    pub parts: Parts,
    pub naming: Naming,
    /// `CREATE TABLE IF NOT EXISTS`, where the dialect has it.
    pub if_not_exists: bool,
}

impl GenerateOptions {
    /// What the Generate DDL tab starts with.
    pub const TAB: Self = Self {
        parts: Parts {
            constraints: true,
            indexes: true,
            comments: true,
            partitioning: false,
            storage: false,
            sequences: true,
            drop_first: false,
        },
        naming: Naming::Qualified,
        if_not_exists: false,
    };

    /// What Copy DDL writes from a stored statement, which W20 doesn't change: everything in
    /// it, as the server wrote it.
    pub const COPY_DDL: Self = Self {
        parts: Parts {
            constraints: true,
            indexes: true,
            comments: true,
            partitioning: true,
            storage: true,
            sequences: false,
            drop_first: false,
        },
        naming: Naming::AsStored,
        if_not_exists: false,
    };

    /// What Copy DDL writes from the catalog, as it has since E1: the columns, the primary
    /// key and the constraints.
    pub const COPY_DDL_FROM_CATALOG: Self = Self {
        parts: Parts {
            constraints: true,
            indexes: false,
            comments: false,
            partitioning: false,
            storage: false,
            sequences: false,
            drop_first: false,
        },
        naming: Naming::AsStored,
        if_not_exists: false,
    };

    /// Copy DDL's options for a table of this shape.
    pub fn copy_ddl(table: &TableModel) -> Self {
        match table {
            TableModel::Catalog(_) => Self::COPY_DDL_FROM_CATALOG,
            TableModel::Stored(_) => Self::COPY_DDL,
        }
    }
}

/// Whether `dialect` has `CREATE TABLE IF NOT EXISTS`.
pub fn has_if_not_exists(dialect: Dialect) -> bool {
    dialect != Dialect::SqlServer
}

/// A table whose DDL DbRover writes from the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogTable {
    /// Its name with its schema, its columns and primary key. Its constraint lists are not
    /// read: the constraints come as the catalog defines them, in `constraints`.
    pub spec: TableSpec,
    /// By column name; a column without one is ordinary.
    pub details: Vec<ColumnDetail>,
    pub options: TableOptions,
    /// `ALTER TABLE … ADD CONSTRAINT …` for each constraint, as the catalog defines it.
    pub constraints: Vec<Dependent>,
    pub indexes: Vec<Dependent>,
    /// `CREATE SEQUENCE` for each sequence a column's default uses; its `columns` are those
    /// columns.
    pub sequences: Vec<Dependent>,
}

/// A table whose DDL is the statement the server stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTable {
    pub name: ObjectName,
    pub statement: String,
    pub details: Vec<ColumnDetail>,
    /// Statements kept apart from the table's own: SQLite's and DuckDB's `CREATE INDEX`.
    pub indexes: Vec<Dependent>,
    /// The table's and columns' comments where they are not in the statement (DuckDB).
    pub options: TableOptions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableModel {
    Catalog(CatalogTable),
    Stored(StoredTable),
}

impl TableModel {
    pub fn name(&self) -> &ObjectName {
        match self {
            Self::Catalog(table) => &table.spec.name,
            Self::Stored(table) => &table.name,
        }
    }
}

/// The driver's details for a stored table, with the kinds its statement itself states:
/// generated columns, which DuckDB's catalog doesn't mark, and ClickHouse's `MATERIALIZED`,
/// `ALIAS` and `EPHEMERAL` columns. A statement DbRover can't split adds nothing.
pub fn with_stated_kinds(
    statement: &str,
    dialect: Dialect,
    mut details: Vec<ColumnDetail>,
) -> Vec<ColumnDetail> {
    let Ok(split) = stored::StoredStatement::split(statement, dialect) else {
        return details;
    };
    for item in &split.items {
        let stored::ItemKind::Column(name) = &item.kind else {
            continue;
        };
        let kinds = item.stated_kinds(dialect);
        if kinds.is_empty() {
            continue;
        }
        match details.iter_mut().find(|detail| detail.name == *name) {
            Some(detail) => detail.kinds.extend(kinds),
            None => details.push(ColumnDetail {
                name: name.clone(),
                kinds,
                ..ColumnDetail::default()
            }),
        }
    }
    details
}

/// What a Generate DDL tab works on: the tables and views read once from the catalog, which
/// [`generate`] writes again as the options change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub dialect: Dialect,
    /// In an order that creates each table before those whose foreign keys point at it.
    pub tables: Vec<TableModel>,
    pub views: Vec<ViewDdl>,
}

impl TableModel {
    /// The table's columns, in order, for the tab's list.
    pub fn columns(&self, dialect: Dialect) -> Vec<String> {
        match self {
            Self::Catalog(table) => table
                .spec
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect(),
            Self::Stored(table) => stored::StoredStatement::split(&table.statement, dialect)
                .map(|statement| {
                    statement
                        .items
                        .into_iter()
                        .filter_map(|item| match item.kind {
                            stored::ItemKind::Column(name) => Some(name),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// What the catalog says about the table's columns beyond their types.
    pub fn details(&self) -> &[ColumnDetail] {
        match self {
            Self::Catalog(table) => &table.details,
            Self::Stored(table) => &table.details,
        }
    }
}

/// A statement that belongs with a table: a constraint, an index, a sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependent {
    pub name: String,
    /// The whole statement; a `;` ending it is left out.
    pub sql: String,
    /// The table's columns it names.
    pub columns: Vec<String>,
    /// For a foreign key, the table it points at and the columns there.
    pub references: Option<(ObjectName, Vec<String>)>,
}

impl From<dbrover_core::DdlStatement> for Dependent {
    fn from(statement: dbrover_core::DdlStatement) -> Self {
        Self {
            name: statement.name,
            sql: statement.sql,
            columns: statement.columns,
            references: None,
        }
    }
}

impl Dependent {
    /// A statement whose columns are found by reading it: a check's or an index's names.
    pub fn read(name: &str, sql: &str, columns: &[String], dialect: Dialect) -> Self {
        let named = names::identifiers(after_first_parenthesis(sql), dialect);
        Self {
            name: name.to_owned(),
            sql: sql.to_owned(),
            columns: columns
                .iter()
                .filter(|column| named.contains(&column.to_lowercase()))
                .cloned()
                .collect(),
            references: None,
        }
    }
}

/// From the first `(` on, where a constraint's or index's columns are, past its own name and
/// its table's.
fn after_first_parenthesis(sql: &str) -> &str {
    sql.find('(').map_or(sql, |at| &sql[at..])
}

/// A view of the scope, written as the server keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewDdl {
    pub name: ObjectName,
    pub sql: String,
    /// The columns it reads, `(table, column)`, where the catalog says (PostgreSQL);
    /// `None` reads them from the text.
    pub reads: Option<Vec<(String, String)>>,
}

/// What the user decided for one column in the tab, over the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Keep,
    LeaveOut,
}

/// Everything one generation needs.
#[derive(Debug, Clone)]
pub struct Generation<'a> {
    /// In the order to create them: a table before those whose foreign keys point at it,
    /// where that matters (see [`order_tables`]).
    pub tables: &'a [TableModel],
    pub views: &'a [ViewDdl],
    pub rules: &'a DdlRules,
    /// By `(table, column)`.
    pub choices: &'a BTreeMap<(String, String), Choice>,
    pub options: GenerateOptions,
}

/// The text, and everything that went or stayed against a rule, for the tab to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Generated {
    pub text: String,
    pub left_out: Vec<LeftOut>,
}

impl Generated {
    /// The columns left out, for the status line after Copy DDL.
    pub fn columns_left_out(&self) -> usize {
        self.left_out
            .iter()
            .filter(|item| matches!(item, LeftOut::Column { .. }))
            .count()
    }

    /// Everything else left out with them.
    pub fn others_left_out(&self) -> usize {
        self.left_out
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    LeftOut::Dependent { .. } | LeftOut::PrimaryKey { .. } | LeftOut::Part { .. }
                )
            })
            .count()
    }
}

/// Why a column was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnReason {
    Rule(RuleMatch),
    ByHand,
    /// It is computed from this left-out column.
    Computes(String),
}

/// One thing the preview lists under "Left out with the columns".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOut {
    Column {
        table: String,
        column: String,
        reason: ColumnReason,
    },
    /// Kept although a rule or the user would leave it out, since the table can't exist
    /// without it.
    Kept {
        table: String,
        column: String,
        why: String,
    },
    /// A constraint, index or sequence that names a left-out column.
    Dependent {
        table: String,
        what: &'static str,
        name: String,
        column: String,
    },
    /// The table is written without its primary key, which named a left-out column: shown
    /// in the warning colour, since nothing else says the key is gone.
    PrimaryKey { table: String, column: String },
    /// Partitioning or system versioning, left out with a column it names.
    Part {
        table: String,
        part: &'static str,
        column: String,
    },
    /// Written as the server keeps it, though it reads a left-out column.
    View { view: String, column: String },
    /// Every column was left out, so the table isn't written.
    Table { table: String },
    /// Copied as stored, since DbRover can't split its statement.
    Unsplit { table: String, why: &'static str },
}

impl LeftOut {
    /// Whether the tab shows it in the warning colour.
    pub fn is_warning(&self) -> bool {
        matches!(
            self,
            Self::PrimaryKey { .. } | Self::View { .. } | Self::Table { .. } | Self::Unsplit { .. }
        )
    }
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Column {
                table,
                column,
                reason,
            } => match reason {
                ColumnReason::Rule(rule) => write!(f, "{table}.{column} ({rule})"),
                ColumnReason::ByHand => write!(f, "{table}.{column} (unticked)"),
                ColumnReason::Computes(from) => {
                    write!(f, "{table}.{column} (computed from {from})")
                }
            },
            Self::Kept { table, column, why } => {
                write!(f, "{table}.{column} kept: {why}")
            }
            Self::Dependent {
                table,
                what,
                name,
                column,
            } => write!(f, "{table}: {what} {name}, which names {column}"),
            Self::PrimaryKey { table, column } => write!(
                f,
                "{table}: written without its primary key, which names {column}"
            ),
            Self::Part {
                table,
                part,
                column,
            } => write!(f, "{table}: {part}, which names {column}"),
            Self::View { view, column } => write!(
                f,
                "view {view} reads {column}; written as the server keeps it"
            ),
            Self::Table { table } => {
                write!(f, "{table}: every column left out, so not written")
            }
            Self::Unsplit { table, why } => {
                write!(f, "{table}: copied as stored, without options, since {why}")
            }
        }
    }
}

/// Each table's columns, decided: which go and why, and which stay against a rule.
struct Decision {
    /// Lowercased names of the columns left out.
    left_out: BTreeSet<String>,
}

/// Decides a table's columns: required columns stay, the user's ticks win over the rules,
/// and a computed column goes with a column it is computed from.
fn decide(
    table: &str,
    columns: &[(String, BTreeSet<String>)],
    details: &[ColumnDetail],
    generation: &Generation<'_>,
    notes: &mut Vec<LeftOut>,
) -> Decision {
    let detail = |name: &str| details.iter().find(|detail| detail.name == name);
    let mut left_out = BTreeSet::new();
    for (column, _) in columns {
        let kinds = detail(column)
            .map(|detail| detail.kinds.clone())
            .unwrap_or_default();
        let reason = match generation.choices.get(&(table.to_owned(), column.clone())) {
            Some(Choice::Keep) => None,
            Some(Choice::LeaveOut) => Some(ColumnReason::ByHand),
            None => generation
                .rules
                .leaves_out(table, column, &kinds)
                .map(ColumnReason::Rule),
        };
        let Some(reason) = reason else { continue };
        if let Some(why) = detail(column).and_then(|detail| detail.required.clone()) {
            notes.push(LeftOut::Kept {
                table: table.to_owned(),
                column: column.clone(),
                why,
            });
            continue;
        }
        left_out.insert(column.to_lowercase());
        notes.push(LeftOut::Column {
            table: table.to_owned(),
            column: column.clone(),
            reason,
        });
    }
    // A computed column goes with what it is computed from, and may take others with it.
    loop {
        let follower = columns.iter().find_map(|(column, named)| {
            if left_out.contains(&column.to_lowercase()) {
                return None;
            }
            named
                .iter()
                .find(|name| left_out.contains(*name))
                .map(|from| (column.clone(), from.clone()))
        });
        let Some((column, from)) = follower else {
            break;
        };
        left_out.insert(column.to_lowercase());
        notes.push(LeftOut::Column {
            table: table.to_owned(),
            column,
            reason: ColumnReason::Computes(from),
        });
    }
    Decision { left_out }
}

/// Writes the DDL.
pub fn generate(generation: &Generation<'_>, dialect: Dialect) -> Generated {
    let mut notes = Vec::new();
    let mut out = Output::default();
    let mut all_left_out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let several = generation.tables.len() > 1;
    for table in generation.tables {
        let written = match table {
            TableModel::Catalog(table) => catalog::write(table, generation, dialect, &mut notes),
            TableModel::Stored(table) => {
                write_stored(table, generation, dialect, several, &mut notes)
            }
        };
        all_left_out.insert(table.name().name.to_lowercase(), written.left_out.clone());
        out.add(written);
    }
    // A foreign key from one table of the scope to a left-out column of another goes too.
    out.drop_foreign_keys_into(&all_left_out, &mut notes);
    let views = write_views(generation, dialect, &all_left_out, &mut notes);
    Generated {
        text: out.text(generation.options, &views, dialect),
        left_out: notes,
    }
}

/// One table's statements, by where they go in the text.
#[derive(Debug, Default)]
struct Written {
    table: String,
    left_out: BTreeSet<String>,
    drop: Option<String>,
    sequences: Vec<String>,
    create: Option<String>,
    /// Constraints that aren't foreign keys, in the catalog's order.
    constraints: Vec<Statement>,
    foreign_keys: Vec<Statement>,
    indexes: Vec<String>,
    comments: Vec<String>,
}

/// A statement written after the tables, with what it points at for a foreign key.
#[derive(Debug, Clone)]
struct Statement {
    sql: String,
    name: String,
    references: Option<(String, BTreeSet<String>)>,
    /// For a single table, constraints keep the catalog's order, foreign keys among them.
    position: usize,
}

#[derive(Debug, Default)]
struct Output {
    tables: Vec<Written>,
}

impl Output {
    fn add(&mut self, written: Written) {
        self.tables.push(written);
    }

    fn drop_foreign_keys_into(
        &mut self,
        left_out: &BTreeMap<String, BTreeSet<String>>,
        notes: &mut Vec<LeftOut>,
    ) {
        for table in &mut self.tables {
            let name = table.table.clone();
            table.foreign_keys.retain(|key| {
                let Some((target, columns)) = &key.references else {
                    return true;
                };
                let gone = left_out
                    .get(&target.to_lowercase())
                    .and_then(|gone| columns.iter().find(|column| gone.contains(*column)));
                match gone {
                    Some(column) => {
                        notes.push(LeftOut::Dependent {
                            table: name.clone(),
                            what: "foreign key",
                            name: key.name.clone(),
                            column: format!("{target}.{column}"),
                        });
                        false
                    }
                    None => true,
                }
            });
        }
    }

    /// The statements in an order that runs: what is dropped first, sequences, tables, their
    /// constraints with foreign keys last, indexes, views and comments, as `pg_dump` orders a
    /// schema. A single table keeps its constraints in the catalog's order, as Copy DDL has.
    fn text(
        &self,
        options: GenerateOptions,
        views: &[(ObjectName, String)],
        dialect: Dialect,
    ) -> String {
        let mut statements: Vec<String> = Vec::new();
        if options.parts.drop_first {
            statements.extend(views.iter().rev().map(|(name, _)| {
                format!(
                    "DROP VIEW IF EXISTS {}",
                    table_name(name, options.naming).to_sql(dialect)
                )
            }));
            statements.extend(
                self.tables
                    .iter()
                    .rev()
                    .filter_map(|table| table.drop.clone()),
            );
        }
        for table in &self.tables {
            statements.extend(table.sequences.iter().cloned());
        }
        let single = self.tables.len() == 1;
        if single {
            for table in &self.tables {
                statements.extend(table.create.iter().cloned());
                let mut constraints: Vec<&Statement> = table
                    .constraints
                    .iter()
                    .chain(&table.foreign_keys)
                    .collect();
                constraints.sort_by_key(|statement| statement.position);
                statements.extend(
                    constraints
                        .into_iter()
                        .map(|statement| statement.sql.clone()),
                );
                statements.extend(table.indexes.iter().cloned());
                statements.extend(table.comments.iter().cloned());
            }
        } else {
            for table in &self.tables {
                statements.extend(table.create.iter().cloned());
            }
            for table in &self.tables {
                statements.extend(
                    table
                        .constraints
                        .iter()
                        .map(|statement| statement.sql.clone()),
                );
            }
            for table in &self.tables {
                statements.extend(
                    table
                        .foreign_keys
                        .iter()
                        .map(|statement| statement.sql.clone()),
                );
            }
            for table in &self.tables {
                statements.extend(table.indexes.iter().cloned());
            }
            statements.extend(views.iter().map(|(_, sql)| sql.clone()));
            for table in &self.tables {
                statements.extend(table.comments.iter().cloned());
            }
        }
        statements
            .iter()
            .map(|statement| {
                format!(
                    "{};\n",
                    statement.trim_end().trim_end_matches(';').trim_end()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The name a statement gives a table, by the naming asked for.
fn table_name(name: &ObjectName, naming: Naming) -> ObjectName {
    match naming {
        Naming::Qualified | Naming::AsStored => name.clone(),
        Naming::Bare => ObjectName {
            schema: None,
            name: name.name.clone(),
        },
    }
}

/// `sql` as the naming asks: without the table's schema when bare.
fn named(sql: &str, schema: Option<&str>, naming: Naming, dialect: Dialect) -> String {
    match (naming, schema) {
        (Naming::Bare, Some(schema)) => names::unqualify(sql, schema, dialect),
        _ => sql.to_owned(),
    }
}

fn write_views(
    generation: &Generation<'_>,
    dialect: Dialect,
    left_out: &BTreeMap<String, BTreeSet<String>>,
    notes: &mut Vec<LeftOut>,
) -> Vec<(ObjectName, String)> {
    let every_left_out: BTreeSet<&String> = left_out.values().flatten().collect();
    generation
        .views
        .iter()
        .map(|view| {
            let read = match &view.reads {
                Some(reads) => reads
                    .iter()
                    .find(|(table, column)| {
                        left_out
                            .get(&table.to_lowercase())
                            .is_some_and(|gone| gone.contains(&column.to_lowercase()))
                    })
                    .map(|(table, column)| format!("{table}.{column}")),
                None => {
                    let named = names::identifiers(&view.sql, dialect);
                    every_left_out
                        .iter()
                        .find(|column| named.contains(**column))
                        .map(|column| (*column).clone())
                }
            };
            if let Some(column) = read {
                notes.push(LeftOut::View {
                    view: view.name.name.clone(),
                    column,
                });
            }
            let sql = named(
                &view.sql,
                view.name.schema.as_deref(),
                generation.options.naming,
                dialect,
            );
            (view.name.clone(), sql)
        })
        .collect()
}

/// `DROP TABLE IF EXISTS` for `name`.
fn drop_table(name: &ObjectName, dialect: Dialect) -> String {
    format!("DROP TABLE IF EXISTS {}", name.to_sql(dialect))
}

fn write_stored(
    table: &StoredTable,
    generation: &Generation<'_>,
    dialect: Dialect,
    several: bool,
    notes: &mut Vec<LeftOut>,
) -> Written {
    let options = generation.options;
    let name = table.name.name.clone();
    let mut written = Written {
        table: name.clone(),
        ..Written::default()
    };
    let split = stored::StoredStatement::split(&table.statement, dialect);
    let mut statement = match split {
        Ok(statement) => statement,
        Err(why) => {
            if !generation.rules.is_empty() || options != GenerateOptions::COPY_DDL {
                notes.push(LeftOut::Unsplit { table: name, why });
            }
            written.create = Some(table.statement.clone());
            return written;
        }
    };
    let columns: Vec<(String, BTreeSet<String>)> = statement
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            stored::ItemKind::Column(column) => Some((column.clone(), item.names.clone())),
            _ => None,
        })
        .collect();
    let decision = decide(&name, &columns, &table.details, generation, notes);
    if columns
        .iter()
        .all(|(column, _)| decision.left_out.contains(&column.to_lowercase()))
    {
        notes.push(LeftOut::Table { table: name });
        written.left_out = decision.left_out;
        return written;
    }
    let untouched = decision.left_out.is_empty() && options == GenerateOptions::COPY_DDL;
    if untouched {
        written.create = Some(table.statement.clone());
        written.indexes = table
            .indexes
            .iter()
            .map(|index| index.sql.clone())
            .collect();
        written.left_out = decision.left_out;
        return written;
    }
    let mut foreign_keys = Vec::new();
    let move_foreign_keys = several && dialect == Dialect::Mysql;
    let left_out = decision.left_out.clone();
    // MariaDB adds a system-versioned table's `row_end` to its primary key; a key that loses
    // only that keeps the columns the user gave it.
    let periods: BTreeSet<String> = table
        .details
        .iter()
        .filter(|detail| detail.period.is_some())
        .map(|detail| detail.name.to_lowercase())
        .filter(|name| left_out.contains(name))
        .collect();
    for item in &mut statement.items {
        let only_periods = item.kind == stored::ItemKind::PrimaryKey
            && !periods.is_empty()
            && item.names.iter().any(|name| periods.contains(name))
            && item
                .names
                .iter()
                .all(|name| periods.contains(name) || !left_out.contains(name));
        if only_periods {
            item.text = item.without_columns(&periods, dialect);
            item.names.retain(|name| !periods.contains(name));
        }
    }
    let mut versioning_gone = !periods.is_empty();
    let mut keep = Vec::with_capacity(statement.items.len());
    for item in &statement.items {
        let gone = names::first_named(&left_out, item.names.iter());
        let kept = match (&item.kind, gone) {
            (stored::ItemKind::Column(column), _) => !left_out.contains(&column.to_lowercase()),
            (stored::ItemKind::PrimaryKey, Some(column)) => {
                notes.push(LeftOut::PrimaryKey {
                    table: name.clone(),
                    column: column.clone(),
                });
                false
            }
            (stored::ItemKind::Period, Some(column)) => {
                versioning_gone = true;
                notes.push(LeftOut::Part {
                    table: name.clone(),
                    part: "system versioning",
                    column: column.clone(),
                });
                false
            }
            (kind, Some(column)) => {
                notes.push(LeftOut::Dependent {
                    table: name.clone(),
                    what: match kind {
                        stored::ItemKind::Index => "index",
                        stored::ItemKind::ForeignKey => "foreign key",
                        _ => "constraint",
                    },
                    name: item_label(item, dialect),
                    column: column.clone(),
                });
                false
            }
            (stored::ItemKind::Index, None) => options.parts.indexes,
            (stored::ItemKind::Unique | stored::ItemKind::Check, None) => options.parts.constraints,
            (stored::ItemKind::ForeignKey, None) if !options.parts.constraints => false,
            (stored::ItemKind::ForeignKey, None) if move_foreign_keys => {
                foreign_keys.push(item.clone());
                false
            }
            _ => true,
        };
        keep.push(kept);
    }
    let mut keep = keep.into_iter();
    statement.retain(|_| keep.next().unwrap_or(true));
    if !options.parts.comments {
        for item in &mut statement.items {
            item.text = item.without_comment(dialect);
        }
    }
    let tail_edits = stored::tail_options(&statement.tail, dialect);
    match tail_edits {
        Ok(clauses) => {
            let drop: Vec<_> = clauses
                .into_iter()
                .filter(|(_, kind)| match kind {
                    stored::OptionKind::Required => false,
                    stored::OptionKind::Storage => !options.parts.storage,
                    stored::OptionKind::Counter => !options.parts.storage,
                    stored::OptionKind::Comment => !options.parts.comments,
                    stored::OptionKind::Partitioning => !options.parts.partitioning,
                    stored::OptionKind::Versioning => versioning_gone,
                })
                .map(|(range, _)| range)
                .collect();
            statement.tail = stored::tail_without(&statement.tail, &drop);
        }
        Err(why) => notes.push(LeftOut::Unsplit {
            table: name.clone(),
            why,
        }),
    }
    let target_name = table_name(&table.name, options.naming);
    if (options.naming != Naming::AsStored || options.if_not_exists)
        && let Some(head) =
            statement.rename_head(&target_name.to_sql(dialect), options.if_not_exists, dialect)
    {
        statement.head = head;
    }
    written.create = Some(statement.join());
    if options.parts.drop_first {
        written.drop = Some(drop_table(&target_name, dialect));
    }
    for (position, item) in foreign_keys.into_iter().enumerate() {
        let references = item.reference(dialect);
        written.foreign_keys.push(Statement {
            sql: format!(
                "ALTER TABLE {} ADD {}",
                target_name.to_sql(dialect),
                item.text.trim()
            ),
            name: item_label(&item, dialect),
            references,
            position,
        });
    }
    if options.parts.indexes {
        for index in &table.indexes {
            match names::first_named(&left_out, &index.columns) {
                Some(column) => notes.push(LeftOut::Dependent {
                    table: name.clone(),
                    what: "index",
                    name: index.name.clone(),
                    column: column.clone(),
                }),
                None => written.indexes.push(named(
                    &index.sql,
                    table.name.schema.as_deref(),
                    options.naming,
                    dialect,
                )),
            }
        }
    }
    if options.parts.comments {
        written.comments = catalog::comments(
            &target_name,
            &table.options,
            &table.details,
            &left_out,
            dialect,
        );
    }
    written.left_out = left_out;
    written
}

/// How the preview names an item it left out: a constraint's or index's name where it has
/// one, else its first words.
fn item_label(item: &stored::Item, dialect: Dialect) -> String {
    let tokens = crate::tokenize(&item.text, dialect);
    let words: Vec<String> = tokens
        .iter()
        .filter(|token| !token.kind.is_trivia())
        .filter_map(|token| names::identifier(&item.text, token, dialect))
        .take(3)
        .collect();
    let lowered: Vec<String> = words.iter().map(|word| word.to_ascii_lowercase()).collect();
    match lowered.first().map(String::as_str) {
        Some("constraint") | Some("key") | Some("index") | Some("projection")
        | Some("fulltext") | Some("spatial") => words.get(1).cloned().unwrap_or_default(),
        Some("unique") if matches!(lowered.get(1).map(String::as_str), Some("key" | "index")) => {
            words.get(2).cloned().unwrap_or_default()
        }
        _ => item.text.trim().chars().take(40).collect(),
    }
}

/// The tables in an order that creates each before the tables whose foreign keys point at it,
/// where the engine needs that (DuckDB checks the target exists). A cycle keeps the order
/// given for the tables in it.
pub fn order_tables(
    tables: Vec<TableModel>,
    references: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<TableModel> {
    let mut remaining = tables;
    let mut ordered: Vec<TableModel> = Vec::new();
    while !remaining.is_empty() {
        let created: BTreeSet<String> = ordered
            .iter()
            .map(|table| table.name().name.to_lowercase())
            .collect();
        let ready = remaining.iter().position(|table| {
            let name = table.name().name.to_lowercase();
            references.get(&name).is_none_or(|targets| {
                targets.iter().all(|target| {
                    *target == name
                        || created.contains(target)
                        || !remaining
                            .iter()
                            .any(|other| other.name().name.to_lowercase() == *target)
                })
            })
        });
        let next = ready.unwrap_or(0);
        ordered.push(remaining.remove(next));
    }
    ordered
}
