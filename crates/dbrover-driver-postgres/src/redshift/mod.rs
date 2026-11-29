//! Amazon Redshift's catalog (C1d, `docs/cloud-data.md`), read through its `svv_all_*` views.
//!
//! Redshift speaks PostgreSQL 8.0's protocol, but `pg_class` doesn't hold its external
//! (Spectrum) tables or late-binding views' columns, and it has no sequences, indexes or
//! triggers to list. The `svv_all_*` views cover local, external and shared tables of every
//! database the user may see, so every level is read on the connection's own database rather
//! than on a connection per database, as PostgreSQL's catalog does.
//!
//! Redshift takes no arrays as parameters, and has no `COLLATE "C"`: levels are listed whole
//! and filtered here, and nothing here sends either.
//!
//! A table's and a column's details are Redshift's own description of them (`layout`, C7c);
//! materialized views, functions and procedures are listed from views of their own
//! (`objects`, C7d).

mod layout;
mod objects;

/// Views with the names and columns of the Redshift system views this module reads, made from
/// `information_schema` on PostgreSQL, and a schema to find in them: Redshift's catalog for
/// tests, here and in the Redshift Data API driver's (C7f). Run it, then put
/// `dbrover_redshift_stand_in` first on the search path, as Redshift's own views are in
/// `pg_catalog`.
#[cfg(any(test, feature = "stand-in"))]
pub const STAND_IN_SQL: &str = include_str!("stand_in.sql");

#[cfg(test)]
pub(crate) use layout::NO_TABLE_INFO;

use dbrover_core::{
    CatalogMatches, CatalogNode, CatalogPath, CatalogSearch, DriverError, FolderKind, NodeKind,
    PathSegment, Quoting, like_contains,
};
use std::collections::HashMap;

use async_trait::async_trait;
use layout::InfoReach;
use tokio_postgres::types::Type;
use tokio_postgres::{Client, SimpleQueryMessage};

use crate::connection_error;

const SCHEMA_FOLDERS: &[FolderKind] = &[
    FolderKind::Tables,
    FolderKind::Views,
    FolderKind::MaterializedViews,
    FolderKind::Functions,
    FolderKind::Procedures,
];
const RELATION_FOLDERS: &[FolderKind] = &[FolderKind::Columns];

/// `svv_all_tables.table_type` of a view; every other type (`TABLE`, `EXTERNAL TABLE`, a
/// datashare's) is listed with the tables.
const VIEW_TYPE: &str = "VIEW";
const EXTERNAL_TYPE: &str = "EXTERNAL TABLE";

/// Whether `version()`'s text is Redshift's: `PostgreSQL 8.0.2 on i686-pc-linux-gnu, compiled
/// by GCC gcc (GCC) 3.4.2 20041017 (Red Hat 3.4.2-6.fc3), Redshift 1.0.77467`.
pub(crate) fn redshift_version(version: &str) -> Option<&str> {
    let (_, after) = version.rsplit_once("Redshift ")?;
    Some(after.split_whitespace().next().unwrap_or(after))
}

/// Which level of the tree a path points at, with the names its query needs.
enum Level<'a> {
    Databases,
    Schemas {
        database: &'a str,
    },
    SchemaFolders,
    Relations {
        database: &'a str,
        schema: &'a str,
        folder: FolderKind,
    },
    RelationFolders,
    Columns {
        database: &'a str,
        schema: &'a str,
        relation: &'a str,
    },
}

impl<'a> Level<'a> {
    fn of(path: &'a CatalogPath) -> Option<Self> {
        let is = |segment: &PathSegment, kind| segment.kind == kind;
        match path.segments() {
            [] => Some(Self::Databases),
            [database] if is(database, NodeKind::Database) => Some(Self::Schemas {
                database: &database.name,
            }),
            [database, schema, rest @ ..]
                if is(database, NodeKind::Database) && is(schema, NodeKind::Schema) =>
            {
                Self::within_schema(&database.name, &schema.name, rest)
            }
            _ => None,
        }
    }

    fn within_schema(database: &'a str, schema: &'a str, rest: &'a [PathSegment]) -> Option<Self> {
        match rest {
            [] => Some(Self::SchemaFolders),
            [folder] => folder_kind(folder)
                .filter(|folder| SCHEMA_FOLDERS.contains(folder))
                .map(|folder| Self::Relations {
                    database,
                    schema,
                    folder,
                }),
            [folder, relation] if is_relation_in(folder, relation) => Some(Self::RelationFolders),
            [folder, relation, columns]
                if is_relation_in(folder, relation)
                    && folder_kind(columns) == Some(FolderKind::Columns) =>
            {
                Some(Self::Columns {
                    database,
                    schema,
                    relation: &relation.name,
                })
            }
            _ => None,
        }
    }
}

fn folder_kind(segment: &PathSegment) -> Option<FolderKind> {
    match segment.kind {
        NodeKind::Folder(folder) => Some(folder),
        _ => None,
    }
}

fn relation_kind(folder: FolderKind) -> Option<NodeKind> {
    match folder {
        FolderKind::Tables => Some(NodeKind::Table),
        FolderKind::Views => Some(NodeKind::View),
        FolderKind::MaterializedViews => Some(NodeKind::MaterializedView),
        _ => None,
    }
}

fn is_relation_in(folder: &PathSegment, relation: &PathSegment) -> bool {
    folder_kind(folder).and_then(relation_kind) == Some(relation.kind)
}

/// Redshift's own schemas, and PostgreSQL's it keeps.
fn is_system_schema(name: &str) -> bool {
    matches!(
        name,
        "pg_catalog" | "information_schema" | "pg_internal" | "pg_automv" | "catalog_history"
    ) || name.starts_with("pg_toast")
        || name.starts_with("pg_temp_")
}

pub async fn children(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
) -> Result<Vec<CatalogNode>, DriverError> {
    let level = Level::of(path).ok_or_else(|| DriverError::InvalidPath(path.clone()))?;
    match level {
        Level::Databases => databases(client, path).await,
        Level::Schemas { database } => schemas(client, path, database).await,
        Level::SchemaFolders => Ok(folders(path, SCHEMA_FOLDERS)),
        Level::Relations {
            database,
            schema,
            folder: FolderKind::MaterializedViews,
        } => objects::materialized_views(client, path, database, schema).await,
        Level::Relations {
            database,
            schema,
            folder: FolderKind::Functions,
        } => objects::routines(client, path, database, schema, NodeKind::Function).await,
        Level::Relations {
            database,
            schema,
            folder: FolderKind::Procedures,
        } => objects::routines(client, path, database, schema, NodeKind::Procedure).await,
        Level::Relations {
            database,
            schema,
            folder,
        } => relations(client, path, database, schema, folder).await,
        Level::RelationFolders => Ok(folders(path, RELATION_FOLDERS)),
        Level::Columns {
            database,
            schema,
            relation,
        } => columns(client, path, database, schema, relation).await,
    }
}

fn folders(parent: &CatalogPath, folders: &[FolderKind]) -> Vec<CatalogNode> {
    folders
        .iter()
        .map(|folder| CatalogNode::folder(parent, *folder))
        .collect()
}

fn node(parent: &CatalogPath, kind: NodeKind, name: String) -> CatalogNode {
    CatalogNode {
        path: parent.child(kind, name.clone()),
        label: name,
        detail: None,
        has_children: false,
        has_definition: false,
        system: false,
    }
}

/// A row of a catalog query, each of its columns cast to text.
pub type TextRow = Vec<Option<String>>;

/// What runs Redshift's catalog queries: a PostgreSQL connection, or the Redshift Data API
/// (C7f), which both send the same queries.
#[async_trait]
pub trait CatalogQueries: Send + Sync {
    /// The rows of `sql`, whose `$1`, `$2`… are `params`, each sent as text.
    ///
    /// # Errors
    ///
    /// [`DriverError::Connection`] if the query fails.
    async fn text_rows(&self, sql: &str, params: &[&str]) -> Result<Vec<TextRow>, DriverError>;
}

/// On a PostgreSQL connection: a query with parameters as an unnamed statement whose
/// parameters are all text (see `catalog::query`), and one without, such as `SHOW TABLE`, over
/// the simple protocol, which Redshift's `SHOW` statements answer.
#[async_trait]
impl CatalogQueries for Client {
    async fn text_rows(&self, sql: &str, params: &[&str]) -> Result<Vec<TextRow>, DriverError> {
        if params.is_empty() {
            let messages = self.simple_query(sql).await.map_err(connection_error)?;
            return Ok(messages
                .iter()
                .filter_map(|message| match message {
                    SimpleQueryMessage::Row(row) => Some(
                        (0..row.len())
                            .map(|column| row.get(column).map(str::to_owned))
                            .collect(),
                    ),
                    _ => None,
                })
                .collect());
        }
        let typed: Vec<_> = params
            .iter()
            .map(|param| {
                (
                    param as &(dyn tokio_postgres::types::ToSql + Sync),
                    Type::TEXT,
                )
            })
            .collect();
        let rows = self
            .query_typed(sql, &typed)
            .await
            .map_err(connection_error)?;
        rows.iter()
            .map(|row| {
                (0..row.len())
                    .map(|column| row.try_get::<_, Option<String>>(column))
                    .collect::<Result<TextRow, _>>()
                    .map_err(connection_error)
            })
            .collect()
    }
}

async fn query(
    client: &dyn CatalogQueries,
    sql: &str,
    params: &[&str],
) -> Result<Vec<TextRow>, DriverError> {
    client.text_rows(sql, params).await
}

/// A column the query never answers `NULL` in.
fn text(row: &[Option<String>], column: usize) -> Result<String, DriverError> {
    optional_text(row, column).ok_or_else(|| {
        DriverError::Connection(format!("a catalog row's column {column} was NULL").into())
    })
}

fn optional_text(row: &[Option<String>], column: usize) -> Option<String> {
    row.get(column).cloned().flatten()
}

async fn databases(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
) -> Result<Vec<CatalogNode>, DriverError> {
    let sql = "SELECT database_name::text FROM svv_redshift_databases ORDER BY 1";
    query(client, sql, &[])
        .await?
        .iter()
        .map(|row| {
            Ok(CatalogNode {
                has_children: true,
                ..node(path, NodeKind::Database, text(row, 0)?)
            })
        })
        .collect()
}

async fn schemas(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
    database: &str,
) -> Result<Vec<CatalogNode>, DriverError> {
    let sql = "SELECT schema_name::text FROM svv_all_schemas \
               WHERE database_name = $1 ORDER BY 1";
    query(client, sql, &[database])
        .await?
        .iter()
        .map(|row| {
            let name = text(row, 0)?;
            Ok(CatalogNode {
                has_children: true,
                system: is_system_schema(&name),
                ..node(path, NodeKind::Schema, name)
            })
        })
        .collect()
}

/// A schema's tables or views. Only the connected database's have a definition: `SHOW TABLE`
/// and `SHOW VIEW` read nowhere else.
async fn relations(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
    database: &str,
    schema: &str,
    folder: FolderKind,
) -> Result<Vec<CatalogNode>, DriverError> {
    let kind = relation_kind(folder).ok_or_else(|| DriverError::InvalidPath(path.clone()))?;
    let wanted = if kind == NodeKind::View { "=" } else { "<>" };
    let sql = format!(
        "SELECT table_name::text, table_type::text, \
         (database_name = current_database())::text FROM svv_all_tables \
         WHERE database_name = $1 AND schema_name = $2 AND table_type {wanted} '{VIEW_TYPE}' \
         ORDER BY 1"
    );
    let mut rows = query(client, &sql, &[database, schema]).await?;
    if kind == NodeKind::View {
        let materialized = objects::materialized_view_names(client, database, schema).await?;
        rows.retain(|row| text(row, 0).is_ok_and(|name| !materialized.contains(&name)));
    }
    let in_connected_database = match rows.first() {
        Some(row) => is_true(&text(row, 2)?),
        None => return Ok(Vec::new()),
    };
    let layouts = match kind {
        NodeKind::Table => {
            layout::tables(client, database, schema, reach_of(in_connected_database)).await?
        }
        _ => HashMap::new(),
    };
    rows.iter()
        .map(|row| {
            let name = text(row, 0)?;
            let external = text(row, 1)? == EXTERNAL_TYPE;
            let detail = match (external, kind) {
                (true, _) => Some("external".to_owned()),
                (false, NodeKind::Table) => layouts
                    .get(&name)
                    .cloned()
                    .unwrap_or_default()
                    .detail(reach_of(in_connected_database)),
                (false, _) => None,
            };
            Ok(CatalogNode {
                detail,
                has_children: true,
                has_definition: in_connected_database && !external,
                ..node(path, kind, name)
            })
        })
        .collect()
}

fn reach_of(in_connected_database: bool) -> InfoReach {
    if in_connected_database {
        InfoReach::ConnectedDatabase
    } else {
        InfoReach::OtherDatabase
    }
}

/// `true` as `bool::text` writes it on PostgreSQL (`true`) and on Redshift (`true`, or `t`
/// from older clusters).
fn is_true(text: &str) -> bool {
    matches!(text, "true" | "t")
}

/// A table's or view's columns, as Redshift describes them; an external table's, which
/// `SVV_REDSHIFT_COLUMNS` doesn't hold, from `svv_all_columns`.
async fn columns(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
    database: &str,
    schema: &str,
    relation: &str,
) -> Result<Vec<CatalogNode>, DriverError> {
    let described = layout::columns(client, database, schema, relation).await?;
    if !described.is_empty() {
        return Ok(described
            .into_iter()
            .map(|column| CatalogNode {
                detail: Some(column.detail()),
                ..node(path, NodeKind::Column, column.name)
            })
            .collect());
    }
    let sql = "SELECT column_name::text, data_type::text, is_nullable::text \
               FROM svv_all_columns \
               WHERE database_name = $1 AND schema_name = $2 AND table_name = $3 \
               ORDER BY ordinal_position";
    query(client, sql, &[database, schema, relation])
        .await?
        .iter()
        .map(|row| {
            let data_type = text(row, 1)?;
            let detail = if text(row, 2)? == "NO" {
                format!("{data_type}, not null")
            } else {
                data_type
            };
            Ok(CatalogNode {
                detail: Some(detail),
                ..node(path, NodeKind::Column, text(row, 0)?)
            })
        })
        .collect()
}

/// The connected database's tables, views and materialized views whose names contain the
/// search's text, by name.
pub async fn search(
    client: &dyn CatalogQueries,
    search: &CatalogSearch,
) -> Result<CatalogMatches, DriverError> {
    // A number DbRover chose, written into the SQL rather than sent as a parameter.
    let read = search.limit.saturating_add(1);
    let sql = format!(
        "SELECT database_name::text, schema_name::text, table_name::text, table_type::text \
         FROM svv_all_tables \
         WHERE database_name = current_database() AND table_name ILIKE $1 \
         ORDER BY table_name, schema_name LIMIT {read}"
    );
    let pattern = like_contains(&search.text);
    let rows = query(client, &sql, &[pattern.as_str()]).await?;
    let materialized = objects::connected_materialized_views(client).await?;
    let nodes = rows
        .iter()
        .map(|row| {
            let (database, schema, name) = (text(row, 0)?, text(row, 1)?, text(row, 2)?);
            let table_type = text(row, 3)?;
            let (kind, folder) = match table_type.as_str() {
                VIEW_TYPE if materialized.contains(&(schema.clone(), name.clone())) => {
                    (NodeKind::MaterializedView, FolderKind::MaterializedViews)
                }
                VIEW_TYPE => (NodeKind::View, FolderKind::Views),
                _ => (NodeKind::Table, FolderKind::Tables),
            };
            let folder_path = CatalogPath::root()
                .child(NodeKind::Database, database)
                .child(NodeKind::Schema, schema.clone())
                .child(NodeKind::Folder(folder), folder.label());
            Ok(CatalogNode {
                detail: Some(schema.clone()),
                system: is_system_schema(&schema),
                has_children: true,
                has_definition: table_type != EXTERNAL_TYPE,
                ..node(&folder_path, kind, name)
            })
        })
        .collect::<Result<Vec<_>, DriverError>>()?;
    Ok(CatalogMatches::cut(nodes, search.limit))
}

/// The statement that shows an object of the connected database's DDL, which is how Redshift
/// keeps it: there is no `pg_get_tabledef`. `SHOW VIEW` shows a materialized view's too, and
/// `SHOW PROCEDURE` needs the procedure's argument types.
pub(crate) fn definition_statement(path: &CatalogPath) -> Option<String> {
    let [database, schema, folder, object] = path.segments() else {
        return None;
    };
    if database.kind != NodeKind::Database || schema.kind != NodeKind::Schema {
        return None;
    }
    let shown = |keyword: &str| {
        format!(
            "SHOW {keyword} {}.{}",
            Quoting::STANDARD.identifier(&schema.name),
            Quoting::STANDARD.identifier(&object.name)
        )
    };
    match (folder_kind(folder), object.kind) {
        (Some(FolderKind::Procedures), NodeKind::Procedure) => {
            objects::show_procedure(&schema.name, &object.name)
        }
        _ if !is_relation_in(folder, object) => None,
        (_, NodeKind::Table) => Some(shown("TABLE")),
        _ => Some(shown("VIEW")),
    }
}

pub async fn definition(
    client: &dyn CatalogQueries,
    path: &CatalogPath,
) -> Result<String, DriverError> {
    let statement =
        definition_statement(path).ok_or_else(|| DriverError::InvalidPath(path.clone()))?;
    query(client, &statement, &[])
        .await?
        .into_iter()
        .find_map(|row| row.into_iter().next().flatten())
        .ok_or_else(|| DriverError::InvalidPath(path.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_redshifts_version_and_not_postgresqls() {
        for (version, expected) in [
            (
                "PostgreSQL 8.0.2 on i686-pc-linux-gnu, compiled by GCC gcc (GCC) 3.4.2 \
                 20041017 (Red Hat 3.4.2-6.fc3), Redshift 1.0.77467",
                Some("1.0.77467"),
            ),
            (
                "PostgreSQL 8.0.2 on i686-pc-linux-gnu, compiled by GCC gcc (GCC) 3.4.2 \
                 20041017 (Red Hat 3.4.2-6.fc3), Redshift 1.0.12103",
                Some("1.0.12103"),
            ),
            (
                "PostgreSQL 17.6 (Debian 17.6-1.pgdg13+1) on aarch64-unknown-linux-gnu, \
                 compiled by gcc (Debian 14.2.0-19) 14.2.0, 64-bit",
                None,
            ),
        ] {
            assert_eq!(redshift_version(version), expected, "{version}");
        }
    }

    #[test]
    fn shows_the_ddl_of_relations_and_procedures_only() {
        let schema = CatalogPath::root()
            .child(NodeKind::Database, "dev")
            .child(NodeKind::Schema, "Sales");
        let tables = schema.child(NodeKind::Folder(FolderKind::Tables), "Tables");
        let views = schema.child(NodeKind::Folder(FolderKind::Views), "Views");
        let table = tables.child(NodeKind::Table, "orders");
        for (path, expected) in [
            (table.clone(), Some(r#"SHOW TABLE "Sales"."orders""#)),
            (
                views.child(NodeKind::View, "big \"orders\""),
                Some(r#"SHOW VIEW "Sales"."big ""orders""""#),
            ),
            (
                table
                    .child(NodeKind::Folder(FolderKind::Columns), "Columns")
                    .child(NodeKind::Column, "id"),
                None,
            ),
            (views.child(NodeKind::Table, "misfiled"), None),
            (
                schema
                    .child(
                        NodeKind::Folder(FolderKind::MaterializedViews),
                        "materialized views",
                    )
                    .child(NodeKind::MaterializedView, "order_totals"),
                Some(r#"SHOW VIEW "Sales"."order_totals""#),
            ),
            (
                schema
                    .child(NodeKind::Folder(FolderKind::Procedures), "procedures")
                    .child(NodeKind::Procedure, "refresh(integer, character varying)"),
                Some(r#"SHOW PROCEDURE "Sales"."refresh"(integer, character varying)"#),
            ),
            (
                schema
                    .child(NodeKind::Folder(FolderKind::Functions), "functions")
                    .child(NodeKind::Function, "total(integer)"),
                None,
            ),
        ] {
            assert_eq!(definition_statement(&path).as_deref(), expected, "{path}");
        }
    }
}
