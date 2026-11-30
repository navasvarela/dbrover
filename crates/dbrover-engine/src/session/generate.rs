//! Generated DDL (W20, `docs/ddl-generation.md`): a table, or a schema's tables and views,
//! read from the catalog as `dbrover_sql::generate`'s models, for Copy DDL and the Generate
//! DDL tab, which writes them again as its options change without asking the server.

use std::collections::{BTreeMap, BTreeSet};

use dbrover_core::{
    CatalogPath, Connection, DriverError, FolderKind, NodeKind, TableDescription, TableDetail,
    describe_error,
};
use dbrover_sql::generate::{
    CatalogTable, Dependent, Scope, StoredTable, TableModel, ViewDdl, order_tables,
    with_stated_kinds,
};
use dbrover_sql::{ColumnSpec, Dialect, ObjectName, TableSpec};

use super::SessionContext;
use super::ddl::{describe_at, is_copied, sql_dialect};
use crate::Event;

/// Reports [`Event::DdlScopeLoaded`] for the table, schema or tables folder at `path`.
pub(super) async fn load_scope(
    context: &SessionContext,
    connection: &mut dyn Connection,
    path: CatalogPath,
) {
    let result = scope(context, connection, &path).await;
    if let Err(error) = &result {
        tracing::warn!(data_source = %context.name(), "could not read {path} for its DDL: {error}");
    }
    context.send(Event::DdlScopeLoaded {
        data_source: context.data_source.id,
        path,
        result,
    });
}

async fn scope(
    context: &SessionContext,
    connection: &mut dyn Connection,
    path: &CatalogPath,
) -> Result<Scope, String> {
    read_ddl_scope(connection, sql_dialect(context)?, path).await
}

/// The table, schema or schema's tables folder at `path` as generated DDL's models, read on
/// `connection`: for the Generate DDL tab, and for MCP's `generate_ddl`.
///
/// # Errors
///
/// Why the scope couldn't be read: a path that is neither a table nor a schema, or a catalog
/// query that failed, described.
pub async fn read_ddl_scope(
    connection: &mut dyn Connection,
    dialect: Dialect,
    path: &CatalogPath,
) -> Result<Scope, String> {
    let kind = path.last().map(|segment| segment.kind);
    if kind == Some(NodeKind::Table) {
        let (model, _, _) = read_table(connection, path, dialect).await?;
        return Ok(Scope {
            dialect,
            tables: vec![model],
            views: Vec::new(),
        });
    }
    let schema = match kind {
        Some(NodeKind::Folder(FolderKind::Tables)) => path.parent(),
        Some(NodeKind::Schema) => Some(path.clone()),
        _ => None,
    }
    .ok_or_else(|| format!("{path} is neither a table nor a schema"))?;
    let tables = children(connection, &schema, FolderKind::Tables).await?;
    let mut models = Vec::new();
    let mut references: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut read_by: Vec<(String, String, String)> = Vec::new();
    for table in tables {
        let (model, description, detail) = read_table(connection, &table, dialect).await?;
        references.insert(
            description.name.to_lowercase(),
            description
                .foreign_keys
                .iter()
                .map(|key| key.referenced.name.to_lowercase())
                .collect(),
        );
        read_by.extend(
            detail
                .read_by
                .into_iter()
                .map(|(view, column)| (view, description.name.clone(), column)),
        );
        models.push(model);
    }
    let views = read_views(connection, &schema, &read_by).await?;
    Ok(Scope {
        dialect,
        tables: order_tables(models, &references),
        views,
    })
}

/// The nodes a schema's folder of `kind` lists.
async fn children(
    connection: &mut dyn Connection,
    schema: &CatalogPath,
    kind: FolderKind,
) -> Result<Vec<CatalogPath>, String> {
    let folder = schema.child(NodeKind::Folder(kind), kind.label());
    match connection.children(&folder).await {
        Ok(nodes) => Ok(nodes.into_iter().map(|node| node.path).collect()),
        // A schema without materialized views has no such folder.
        Err(DriverError::InvalidPath(_)) => Ok(Vec::new()),
        Err(error) => Err(describe_error(&error)),
    }
}

/// The schema's views and materialized views, as the server keeps them, with the columns
/// each reads where the catalog says.
async fn read_views(
    connection: &mut dyn Connection,
    schema: &CatalogPath,
    read_by: &[(String, String, String)],
) -> Result<Vec<ViewDdl>, String> {
    let schema_name = schema.name_of(NodeKind::Schema).map(str::to_owned);
    let mut views = Vec::new();
    for kind in [FolderKind::Views, FolderKind::MaterializedViews] {
        for path in children(connection, schema, kind).await? {
            let Some(name) = path.last().map(|segment| segment.name.clone()) else {
                continue;
            };
            let sql = connection
                .definition(&path)
                .await
                .map_err(|error| describe_error(&error))?;
            let reads: Vec<(String, String)> = read_by
                .iter()
                .filter(|(view, _, _)| *view == name)
                .map(|(_, table, column)| (table.clone(), column.clone()))
                .collect();
            views.push(ViewDdl {
                name: ObjectName::new(schema_name.as_deref(), &name),
                sql,
                reads: (!read_by.is_empty()).then_some(reads),
            });
        }
    }
    Ok(views)
}

/// The table at `path` as generated DDL's model: written from the catalog where the engine
/// keeps no `CREATE TABLE`, its stored statement elsewhere.
pub(super) async fn read_table(
    connection: &mut dyn Connection,
    path: &CatalogPath,
    dialect: Dialect,
) -> Result<(TableModel, TableDescription, TableDetail), String> {
    let description = describe_at(connection, path).await?;
    let detail = match connection
        .describe_table_detail(&description.table_name())
        .await
    {
        Ok(detail) => detail,
        Err(DriverError::Unsupported(_)) => TableDetail::default(),
        Err(error) => return Err(describe_error(&error)),
    };
    let name = ObjectName::new(Some(&description.schema), &description.name);
    let model = if dialect.capabilities().rebuilds_table_ddl {
        let constraints = constraints(connection, path, &description, dialect).await?;
        TableModel::Catalog(CatalogTable {
            spec: TableSpec {
                name,
                columns: description
                    .columns
                    .iter()
                    .cloned()
                    .map(ColumnSpec::from)
                    .collect(),
                primary_key: description.primary_key.clone(),
                unique_keys: Vec::new(),
                foreign_keys: Vec::new(),
                checks: Vec::new(),
            },
            details: detail.columns.clone(),
            options: detail.options.clone(),
            constraints,
            indexes: detail
                .indexes
                .iter()
                .cloned()
                .map(Dependent::from)
                .collect(),
            sequences: detail
                .sequences
                .iter()
                .cloned()
                .map(Dependent::from)
                .collect(),
        })
    } else {
        let statement = connection
            .definition(path)
            .await
            .map_err(|error| describe_error(&error))?;
        TableModel::Stored(StoredTable {
            name,
            details: with_stated_kinds(&statement, dialect, detail.columns.clone()),
            statement,
            indexes: detail
                .indexes
                .iter()
                .cloned()
                .map(Dependent::from)
                .collect(),
            options: detail.options.clone(),
        })
    };
    Ok((model, description, detail))
}

/// The table's constraints as the catalog defines them, each with the columns it names: a
/// foreign key's from its description, with the table it points at; another's read from its
/// text.
async fn constraints(
    connection: &mut dyn Connection,
    path: &CatalogPath,
    description: &TableDescription,
    dialect: Dialect,
) -> Result<Vec<Dependent>, String> {
    let nodes = connection
        .children(&path.child(
            NodeKind::Folder(FolderKind::Constraints),
            FolderKind::Constraints.label(),
        ))
        .await
        .map_err(|error| describe_error(&error))?;
    let columns: Vec<String> = description
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let foreign_keys = connection
        .describe_constraints(&description.table_name())
        .await
        .map_err(|error| describe_error(&error))?
        .foreign_keys;
    let mut constraints = Vec::new();
    for node in nodes.iter().filter(|node| is_copied(node)) {
        let sql = connection
            .definition(&node.path)
            .await
            .map_err(|error| describe_error(&error))?;
        let name = node
            .path
            .last()
            .map(|segment| segment.name.clone())
            .unwrap_or_default();
        let mut constraint = Dependent::read(&name, &sql, &columns, dialect);
        if let Some(key) = foreign_keys
            .iter()
            .find(|key| key.name.as_deref() == Some(name.as_str()))
        {
            constraint.columns = key.columns.clone();
            constraint.references = Some((
                ObjectName::new(Some(&key.referenced.schema), &key.referenced.name),
                key.referenced_columns.clone(),
            ));
        }
        constraints.push(constraint);
    }
    Ok(constraints)
}
