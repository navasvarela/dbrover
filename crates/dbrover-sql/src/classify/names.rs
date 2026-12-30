//! Which schemas a statement names, so a project can limit an assistant to some of them.
//!
//! This reads names, not effects: a function can still reach another schema, and a name in
//! a string (`nextval('other.seq')`) isn't seen, but for the functions known to read the table
//! they are given so. The project's database login is what makes the limit airtight.

use std::collections::{BTreeSet, HashSet, VecDeque};

use sqlparser::ast::{
    AlterTableOperation, ColumnOption, CommentObject, CreateTable, CreateTableLikeKind, Expr,
    Ident, ObjectName, ObjectType, Query, RenameTableNameKind, Select, SetExpr, Statement,
    TableConstraint,
};

use crate::dialect::Dialect;

/// Where PostgreSQL finds its own tables and views, whose names all start with
/// [`POSTGRES_CATALOG_PREFIX`]. It looks here before the search path, even one that leaves this
/// schema out.
const POSTGRES_CATALOG: &str = "pg_catalog";
const POSTGRES_CATALOG_PREFIX: &str = "pg_";

/// One part of a qualified name, as written.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NamePart {
    pub value: String,
    /// Quoted names keep their case; unquoted ones fold to the dialect's.
    pub quoted: bool,
}

impl From<&Ident> for NamePart {
    fn from(ident: &Ident) -> Self {
        Self {
            value: ident.value.clone(),
            quoted: ident.quote_style.is_some(),
        }
    }
}

/// The schemas a statement names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedSchemas {
    /// Every table, view and function the statement names was found.
    Known {
        /// The schemas names were qualified with (`analytics` in `analytics.events`).
        qualified: BTreeSet<NamePart>,
        /// Whether some name had no schema, so it resolves to the connection's default.
        unqualified: bool,
        /// What came before the schemas: the database (`erp` in `erp.dbo.orders`), and a
        /// linked server's name before that.
        databases: BTreeSet<NamePart>,
    },
    /// The statement names objects this analysis doesn't look for, such as a `GRANT`'s
    /// or a procedure's, so which schemas it touches is unknown.
    Unknown,
}

/// Gathers names while [`super::Classifier`] walks the tree.
#[derive(Debug)]
pub(super) struct NameCollector {
    dialect: Dialect,
    qualified: BTreeSet<NamePart>,
    unqualified: bool,
    databases: BTreeSet<NamePart>,
    known: bool,
    /// The queries being visited, the innermost last.
    queries: Vec<WithNames>,
}

/// One query's `WITH` names, which look like unqualified tables where they are used.
///
/// A name stands for its definition only after it: in `WITH t AS (SELECT * FROM t) …`, the
/// second `t` is a table. In a `WITH RECURSIVE` it does within its definition too.
#[derive(Debug, Default)]
pub(super) struct WithNames {
    defined: HashSet<NamePart>,
    /// The names whose definitions haven't been visited to the end, in order.
    coming: VecDeque<NamePart>,
    recursive: bool,
}

impl WithNames {
    fn of(query: &Query) -> Self {
        let Some(with) = &query.with else {
            return Self::default();
        };
        let mut names = Self {
            defined: HashSet::new(),
            coming: with
                .cte_tables
                .iter()
                .map(|cte| NamePart::from(&cte.alias.name))
                .collect(),
            recursive: with.recursive,
        };
        names.define_recursive();
        names
    }

    /// The visitor goes through the definitions before the rest of a query, so the first
    /// queries to end directly within this one are they.
    fn query_ended(&mut self) {
        if let Some(name) = self.coming.pop_front() {
            self.defined.insert(name);
            self.define_recursive();
        }
    }

    fn define_recursive(&mut self) {
        if self.recursive {
            self.defined.extend(self.coming.front().cloned());
        }
    }
}

impl NameCollector {
    pub(super) fn new(dialect: Dialect) -> Self {
        Self {
            dialect,
            qualified: BTreeSet::new(),
            unqualified: false,
            databases: BTreeSet::new(),
            known: true,
            queries: Vec::new(),
        }
    }

    /// The statement uses a table whose name isn't there to read.
    pub(super) fn hidden(&mut self) {
        self.known = false;
    }

    /// Statements whose names sqlparser's visitor shows as relations are covered by
    /// [`Self::relation`]; a few others carry their names in fields of their own; any other
    /// statement makes the names unknown, so a limit on schemas refuses it rather than
    /// letting through what it can't check.
    pub(super) fn statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Query(_)
            | Statement::Explain { .. }
            | Statement::Insert(_)
            | Statement::Update(_)
            | Statement::Delete(_)
            | Statement::Merge(_)
            | Statement::Truncate(_)
            | Statement::CreateIndex(_) => {}
            Statement::CreateTable(table) => self.new_table(table),
            // The table a ClickHouse materialized view writes to.
            Statement::CreateView(view) => self.relations(&view.to),
            Statement::AlterTable(alter) => {
                for operation in &alter.operations {
                    self.alteration(operation);
                }
            }
            Statement::Drop {
                object_type: ObjectType::Schema,
                names,
                ..
            } => {
                for name in names {
                    match name.0.as_slice() {
                        [part] => self.qualified.extend(part.as_ident().map(NamePart::from)),
                        _ => self.known = false,
                    }
                }
            }
            Statement::Drop {
                object_type:
                    ObjectType::Table
                    | ObjectType::View
                    | ObjectType::MaterializedView
                    | ObjectType::Index
                    | ObjectType::Sequence
                    | ObjectType::Type,
                names,
                table,
                ..
            } => {
                self.relations(names.iter().chain(table));
            }
            Statement::Comment {
                object_type: CommentObject::Column,
                object_name,
                ..
            } => {
                // `schema.table.column`: the column isn't a level of its own.
                let parts = &object_name.0[..object_name.0.len().saturating_sub(1)];
                self.relation(&ObjectName(parts.to_vec()));
            }
            Statement::Comment {
                object_type:
                    CommentObject::Table
                    | CommentObject::View
                    | CommentObject::MaterializedView
                    | CommentObject::Index
                    | CommentObject::Sequence
                    | CommentObject::Type,
                object_name,
                ..
            } => self.relation(object_name),
            _ => self.known = false,
        }
    }

    /// The tables a new one is made from or refers to.
    fn new_table(&mut self, table: &CreateTable) {
        let like = table.like.iter().map(|like| match like {
            CreateTableLikeKind::Parenthesized(like) | CreateTableLikeKind::Plain(like) => {
                &like.name
            }
        });
        self.relations(
            like.chain(&table.clone)
                .chain(table.inherits.iter().flatten()),
        );
        for constraint in &table.constraints {
            self.constraint(constraint);
        }
        for column in &table.columns {
            self.column_options(column.options.iter().map(|option| &option.option));
        }
    }

    fn alteration(&mut self, operation: &AlterTableOperation) {
        match operation {
            AlterTableOperation::AddConstraint { constraint, .. } => self.constraint(constraint),
            AlterTableOperation::AddColumn { column_def, .. } => {
                self.column_options(column_def.options.iter().map(|option| &option.option));
            }
            AlterTableOperation::ChangeColumn { options, .. }
            | AlterTableOperation::ModifyColumn { options, .. } => self.column_options(options),
            AlterTableOperation::RenameTable {
                table_name: RenameTableNameKind::As(name) | RenameTableNameKind::To(name),
            }
            | AlterTableOperation::SwapWith { table_name: name } => self.relation(name),
            _ => {}
        }
    }

    fn constraint(&mut self, constraint: &TableConstraint) {
        if let TableConstraint::ForeignKey(key) = constraint {
            self.relation(&key.foreign_table);
        }
    }

    fn column_options<'a>(&mut self, options: impl IntoIterator<Item = &'a ColumnOption>) {
        for option in options {
            if let ColumnOption::ForeignKey(key) = option {
                self.relation(&key.foreign_table);
            }
        }
    }

    pub(super) fn query_starts(&mut self, query: &Query) {
        if holds_table_command(&query.body) {
            self.hidden();
        }
        self.queries.push(WithNames::of(query));
    }

    pub(super) fn query_ends(&mut self) {
        self.queries.pop();
        if let Some(around) = self.queries.last_mut() {
            around.query_ended();
        }
    }

    /// Sets the queries being visited aside, for a statement that runs on its own and so sees
    /// none of their `WITH` names; [`Self::resume`] puts them back.
    pub(super) fn set_aside(&mut self) -> Vec<WithNames> {
        std::mem::take(&mut self.queries)
    }

    pub(super) fn resume(&mut self, queries: Vec<WithNames>) {
        self.queries = queries;
    }

    /// `SELECT … INTO new_table`; MySQL's `INTO` takes variables and files.
    pub(super) fn select(&mut self, select: &Select) {
        if self.dialect == Dialect::Mysql {
            return;
        }
        for target in select.into.iter().flat_map(|into| &into.targets) {
            self.expression(target);
        }
    }

    /// A table's name where the parser reads an expression. Anything but a name is none.
    pub(super) fn expression(&mut self, expression: &Expr) {
        match expression {
            Expr::Identifier(name) => self.name(&[NamePart::from(name)]),
            Expr::CompoundIdentifier(names) => {
                let parts: Vec<NamePart> = names.iter().map(NamePart::from).collect();
                self.name(&parts);
            }
            Expr::Nested(inner) => self.expression(inner),
            _ => {}
        }
    }

    fn relations<'a>(&mut self, names: impl IntoIterator<Item = &'a ObjectName>) {
        for name in names {
            self.relation(name);
        }
    }

    pub(super) fn relation(&mut self, name: &ObjectName) {
        let parts: Option<Vec<NamePart>> = name
            .0
            .iter()
            .map(|part| part.as_ident().map(NamePart::from))
            .collect();
        match parts {
            Some(parts) => self.name(&parts),
            // A name computed by a function (Snowflake's `IDENTIFIER(…)`) can't be read.
            None => self.hidden(),
        }
    }

    fn name(&mut self, parts: &[NamePart]) {
        match parts {
            [] => self.hidden(),
            [only] if self.is_with_name(only) => {}
            [only] if is_postgres_catalog_name(only, self.dialect) => {
                self.qualified.insert(NamePart {
                    value: POSTGRES_CATALOG.to_owned(),
                    quoted: false,
                });
            }
            [_] => self.unqualified = true,
            [before @ .., schema, _] => {
                self.qualified.insert(schema.clone());
                self.databases.extend(before.iter().cloned());
            }
        }
    }

    /// Whether an unqualified name is a `WITH` name where it is used. One spelt another way,
    /// in its case or its quotes, is taken for a table: databases differ in which of those
    /// they tell apart.
    fn is_with_name(&self, name: &NamePart) -> bool {
        self.queries
            .iter()
            .any(|query| query.defined.contains(name))
    }

    /// A function counts only when qualified: an unqualified one is usually built in, and
    /// resolves through the search path like any other function.
    pub(super) fn function(&mut self, name: &ObjectName) {
        if name.0.len() > 1 {
            self.relation(name);
        }
    }

    pub(super) fn finish(self) -> NamedSchemas {
        if !self.known {
            return NamedSchemas::Unknown;
        }
        NamedSchemas::Known {
            qualified: self.qualified,
            unqualified: self.unqualified,
            databases: self.databases,
        }
    }
}

/// Whether a query holds a `TABLE name`, whose name `sqlparser` keeps without its quotes, so
/// which schema it means isn't certain.
fn holds_table_command(body: &SetExpr) -> bool {
    match body {
        SetExpr::Table(_) => true,
        SetExpr::SetOperation { left, right, .. } => {
            holds_table_command(left) || holds_table_command(right)
        }
        _ => false,
    }
}

/// Whether a name without a schema is one of PostgreSQL's own tables or views, going by its
/// prefix. A table of the user's called `pg_…` is taken for one too, unless it is qualified.
fn is_postgres_catalog_name(name: &NamePart, dialect: Dialect) -> bool {
    let starts = |value: &str| value.starts_with(POSTGRES_CATALOG_PREFIX);
    dialect == Dialect::Postgres
        && if name.quoted {
            starts(&name.value)
        } else {
            starts(&name.value.to_ascii_lowercase())
        }
}
