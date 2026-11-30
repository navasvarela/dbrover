//! What generated DDL needs about a table beyond `describe_table` (W20c): generated columns,
//! comments, partitioning, storage, indexes, the sequences its columns own, and the views that
//! read its columns.

use dbrover_core::{
    ColumnDetail, ColumnKind, ComputedColumn, DdlStatement, DriverError, Quoting, TableDetail,
    TableName, TableOptions,
};
use tokio_postgres::Client;
use tokio_postgres::types::Type;

use crate::connection_error;

pub(crate) async fn describe_table_detail(
    client: &Client,
    table: &TableName,
) -> Result<TableDetail, DriverError> {
    let written = format!(
        "{}.{}",
        Quoting::STANDARD.identifier(&table.schema),
        Quoting::STANDARD.identifier(&table.name)
    );
    let columns = columns(client, &written).await?;
    let names: Vec<String> = columns.iter().map(|(name, _)| name.clone()).collect();
    Ok(TableDetail {
        options: options(client, &written, &names).await?,
        columns: columns.into_iter().map(|(_, detail)| detail).collect(),
        indexes: indexes(client, &written).await?,
        sequences: sequences(client, &written).await?,
        read_by: read_by(client, &written).await?,
    })
}

/// Every column's name with its detail: `attgenerated` is `s` for a stored generated column
/// and `v` for a virtual one (PostgreSQL 18), whose expression `pg_attrdef` keeps where it
/// keeps a default.
async fn columns(client: &Client, table: &str) -> Result<Vec<(String, ColumnDetail)>, DriverError> {
    let rows = client
        .query_typed(
            "SELECT a.attname, a.attgenerated::text, col_description(a.attrelid, a.attnum), \
             CASE WHEN a.attgenerated <> '' THEN pg_get_expr(d.adbin, d.adrelid) END \
             FROM pg_attribute a \
             LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
             WHERE a.attrelid = $1::regclass AND a.attnum > 0 AND NOT a.attisdropped \
             ORDER BY a.attnum",
            &[(&table, Type::TEXT)],
        )
        .await
        .map_err(connection_error)?;
    rows.iter()
        .map(|row| {
            let name: String = row.try_get(0).map_err(connection_error)?;
            let generated: String = row.try_get(1).map_err(connection_error)?;
            let expression: Option<String> = row.try_get(3).map_err(connection_error)?;
            let computed = expression.map(|expression| ComputedColumn {
                expression: unwrap_parentheses(&expression).to_owned(),
                stored: generated == "s",
            });
            let detail = ColumnDetail {
                name: name.clone(),
                kinds: computed.iter().map(|_| ColumnKind::Computed).collect(),
                computed,
                comment: row.try_get(2).map_err(connection_error)?,
                ..ColumnDetail::default()
            };
            Ok((name, detail))
        })
        .collect()
}

/// `pg_get_expr` prints a generated column's expression in parentheses of its own, which
/// `GENERATED ALWAYS AS (…)` adds again.
fn unwrap_parentheses(expression: &str) -> &str {
    let trimmed = expression.trim();
    match trimmed
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) if balanced(inner) => inner,
        _ => trimmed,
    }
}

/// Whether `text`'s parentheses close in order, so `(a) + (b)` isn't taken for one pair.
fn balanced(text: &str) -> bool {
    let mut depth = 0i32;
    for character in text.chars() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

async fn options(
    client: &Client,
    table: &str,
    columns: &[String],
) -> Result<TableOptions, DriverError> {
    let row = client
        .query_typed_one(
            "SELECT obj_description(c.oid, 'pg_class'), c.relpersistence = 'u', \
             array_to_string(c.reloptions, ', '), t.spcname, \
             CASE WHEN c.relkind = 'p' THEN pg_get_partkeydef(c.oid) END, \
             CASE WHEN c.relispartition THEN pg_get_expr(c.relpartbound, c.oid) END, \
             pn.nspname, p.relname \
             FROM pg_class c \
             LEFT JOIN pg_tablespace t ON t.oid = c.reltablespace \
             LEFT JOIN pg_inherits i ON i.inhrelid = c.oid AND c.relispartition \
             LEFT JOIN pg_class p ON p.oid = i.inhparent \
             LEFT JOIN pg_namespace pn ON pn.oid = p.relnamespace \
             WHERE c.oid = $1::regclass",
            &[(&table, Type::TEXT)],
        )
        .await
        .map_err(connection_error)?;
    let reloptions: Option<String> = row.try_get(2).map_err(connection_error)?;
    let tablespace: Option<String> = row.try_get(3).map_err(connection_error)?;
    let mut storage = Vec::new();
    if let Some(reloptions) = reloptions.filter(|options| !options.is_empty()) {
        storage.push(format!("WITH ({reloptions})"));
    }
    if let Some(tablespace) = tablespace {
        storage.push(format!(
            "TABLESPACE {}",
            Quoting::STANDARD.identifier_if_needed(&tablespace)
        ));
    }
    let partition_key: Option<String> = row.try_get(4).map_err(connection_error)?;
    let bound: Option<String> = row.try_get(5).map_err(connection_error)?;
    let parent_schema: Option<String> = row.try_get(6).map_err(connection_error)?;
    let parent: Option<String> = row.try_get(7).map_err(connection_error)?;
    Ok(TableOptions {
        comment: row.try_get(0).map_err(connection_error)?,
        unlogged: row.try_get(1).map_err(connection_error)?,
        storage: (!storage.is_empty()).then(|| storage.join(" ")),
        partition_by: partition_key.map(|key| {
            let named = named_columns(&key, columns);
            (key, named)
        }),
        partition_of: match (parent_schema, parent, bound) {
            (Some(schema), Some(name), Some(bound)) => Some((TableName { schema, name }, bound)),
            _ => None,
        },
        system_versioning: None,
    })
}

/// The columns a partition key names, read from its text: a key may be an expression, which
/// `partattrs` records as 0.
fn named_columns(key: &str, columns: &[String]) -> Vec<String> {
    let words: Vec<String> = key
        .split(|character: char| {
            !(character.is_alphanumeric()
                || character == '_'
                || character == '$'
                || character == '"')
        })
        .map(|word| word.trim_matches('"').to_lowercase())
        .collect();
    columns
        .iter()
        .filter(|column| words.contains(&column.to_lowercase()))
        .cloned()
        .collect()
}

/// Indexes that hold up no constraint, with every column they use, in their key, their
/// expressions or their predicate, which `pg_depend` records for each.
async fn indexes(client: &Client, table: &str) -> Result<Vec<DdlStatement>, DriverError> {
    let rows = client
        .query_typed(
            "SELECT ic.relname, pg_get_indexdef(i.indexrelid), \
             ARRAY(SELECT a.attname FROM pg_depend d \
               JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
               WHERE d.classid = 'pg_class'::regclass AND d.objid = i.indexrelid \
               AND d.refobjid = i.indrelid AND d.refobjsubid > 0 \
               UNION SELECT a.attname FROM pg_attribute a \
               WHERE a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey::int2[])) \
             FROM pg_index i JOIN pg_class ic ON ic.oid = i.indexrelid \
             WHERE i.indrelid = $1::regclass \
             AND NOT EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = i.indexrelid \
               AND c.conrelid = i.indrelid) \
             ORDER BY ic.relname",
            &[(&table, Type::TEXT)],
        )
        .await
        .map_err(connection_error)?;
    rows.iter()
        .map(|row| {
            Ok(DdlStatement {
                name: row.try_get(0).map_err(connection_error)?,
                sql: row.try_get(1).map_err(connection_error)?,
                columns: row.try_get(2).map_err(connection_error)?,
            })
        })
        .collect()
}

/// The sequences a column owns (`serial`, or `OWNED BY`), which its default names; an
/// identity column's sequence is part of the column, and isn't one of them.
async fn sequences(client: &Client, table: &str) -> Result<Vec<DdlStatement>, DriverError> {
    let rows = client
        .query_typed(
            "SELECT n.nspname, s.relname, a.attname, format_type(q.seqtypid, NULL), \
             q.seqstart, q.seqincrement \
             FROM pg_depend d \
             JOIN pg_class s ON s.oid = d.objid AND s.relkind = 'S' \
             JOIN pg_namespace n ON n.oid = s.relnamespace \
             JOIN pg_sequence q ON q.seqrelid = s.oid \
             JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
             WHERE d.classid = 'pg_class'::regclass AND d.refclassid = 'pg_class'::regclass \
             AND d.refobjid = $1::regclass AND d.deptype = 'a' \
             ORDER BY s.relname",
            &[(&table, Type::TEXT)],
        )
        .await
        .map_err(connection_error)?;
    rows.iter()
        .map(|row| {
            let schema: String = row.try_get(0).map_err(connection_error)?;
            let name: String = row.try_get(1).map_err(connection_error)?;
            let column: String = row.try_get(2).map_err(connection_error)?;
            let data_type: String = row.try_get(3).map_err(connection_error)?;
            let start: i64 = row.try_get(4).map_err(connection_error)?;
            let increment: i64 = row.try_get(5).map_err(connection_error)?;
            Ok(DdlStatement {
                sql: format!(
                    "CREATE SEQUENCE {}.{} AS {data_type} START WITH {start} INCREMENT BY {increment}",
                    Quoting::STANDARD.identifier_if_needed(&schema),
                    Quoting::STANDARD.identifier_if_needed(&name)
                ),
                name,
                columns: vec![column],
            })
        })
        .collect()
}

/// `(view, column)` for each of the table's columns a view or materialized view reads, as
/// its rewrite rule's dependencies record.
async fn read_by(client: &Client, table: &str) -> Result<Vec<(String, String)>, DriverError> {
    let rows = client
        .query_typed(
            "SELECT DISTINCT v.relname, a.attname \
             FROM pg_depend d \
             JOIN pg_rewrite r ON r.oid = d.objid \
             JOIN pg_class v ON v.oid = r.ev_class \
             JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
             WHERE d.classid = 'pg_rewrite'::regclass AND d.refclassid = 'pg_class'::regclass \
             AND d.refobjid = $1::regclass AND d.refobjsubid > 0 AND v.oid <> d.refobjid \
             ORDER BY 1, 2",
            &[(&table, Type::TEXT)],
        )
        .await
        .map_err(connection_error)?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get(0).map_err(connection_error)?,
                row.try_get(1).map_err(connection_error)?,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_only_the_outer_parentheses() {
        assert_eq!(unwrap_parentheses("(subtotal * 1.2)"), "subtotal * 1.2");
        assert_eq!(unwrap_parentheses("(a) + (b)"), "(a) + (b)");
        assert_eq!(unwrap_parentheses("lower(name)"), "lower(name)");
    }

    #[test]
    fn a_partition_key_names_its_columns() {
        let columns = vec![
            "created_at".to_owned(),
            "id".to_owned(),
            "Region".to_owned(),
        ];
        assert_eq!(
            named_columns("RANGE (created_at)", &columns),
            vec!["created_at"]
        );
        assert_eq!(
            named_columns("LIST (lower((\"Region\")::text))", &columns),
            vec!["Region"]
        );
    }
}
