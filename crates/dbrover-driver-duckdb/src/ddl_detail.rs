//! What generated DDL needs about a table beyond its stored `CREATE TABLE` (W20g): the
//! `CREATE INDEX` statements DuckDB keeps apart, and the comments it keeps outside the
//! statement. Its generated columns are in the statement, and `duckdb_columns()` doesn't mark
//! them, so `dbrover-sql` reads them from there.

use dbrover_core::{ColumnDetail, DdlStatement, DriverError, TableDetail, TableName, TableOptions};

use crate::connection_error;

pub(crate) fn describe_table_detail(
    connection: &duckdb::Connection,
    table: &TableName,
) -> Result<TableDetail, DriverError> {
    let columns = column_comments(connection, table)?;
    let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    Ok(TableDetail {
        indexes: indexes(connection, table, &names)?,
        options: TableOptions {
            comment: table_comment(connection, table)?,
            ..TableOptions::default()
        },
        columns: columns
            .into_iter()
            .filter(|column| column.comment.is_some())
            .collect(),
        ..TableDetail::default()
    })
}

fn column_comments(
    connection: &duckdb::Connection,
    table: &TableName,
) -> Result<Vec<ColumnDetail>, DriverError> {
    let mut statement = connection
        .prepare(
            "SELECT column_name, comment FROM duckdb_columns() \
             WHERE database_name = current_database() AND schema_name = ? AND table_name = ? \
             ORDER BY column_index",
        )
        .map_err(connection_error)?;
    statement
        .query_map([&table.schema, &table.name], |row| {
            Ok(ColumnDetail {
                name: row.get(0)?,
                comment: row.get::<_, Option<String>>(1)?,
                ..ColumnDetail::default()
            })
        })
        .map_err(connection_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(connection_error)
}

fn table_comment(
    connection: &duckdb::Connection,
    table: &TableName,
) -> Result<Option<String>, DriverError> {
    let mut statement = connection
        .prepare(
            "SELECT comment FROM duckdb_tables() \
             WHERE database_name = current_database() AND schema_name = ? AND table_name = ?",
        )
        .map_err(connection_error)?;
    let comments = statement
        .query_map([&table.schema, &table.name], |row| {
            row.get::<_, Option<String>>(0)
        })
        .map_err(connection_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(connection_error)?;
    Ok(comments.into_iter().flatten().next())
}

/// The table's `CREATE INDEX` statements as DuckDB keeps them, with the columns each names,
/// found by name in its column list.
fn indexes(
    connection: &duckdb::Connection,
    table: &TableName,
    columns: &[String],
) -> Result<Vec<DdlStatement>, DriverError> {
    let mut statement = connection
        .prepare(
            "SELECT index_name, sql FROM duckdb_indexes() \
             WHERE database_name = current_database() AND schema_name = ? AND table_name = ? \
             AND sql IS NOT NULL ORDER BY index_name",
        )
        .map_err(connection_error)?;
    let found = statement
        .query_map([&table.schema, &table.name], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(connection_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(connection_error)?;
    Ok(found
        .into_iter()
        .map(|(name, sql)| {
            let listed = sql.find('(').map_or("", |at| &sql[at..]);
            DdlStatement {
                columns: named_columns(listed, columns),
                name,
                sql,
            }
        })
        .collect())
}

/// The columns `text` names as whole words, ignoring case and quotes.
fn named_columns(text: &str, columns: &[String]) -> Vec<String> {
    let words: Vec<String> = text
        .split(|character: char| {
            !(character.is_alphanumeric() || character == '_' || character == '"')
        })
        .map(|word| word.trim_matches('"').to_lowercase())
        .collect();
    columns
        .iter()
        .filter(|column| words.contains(&column.to_lowercase()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn reads_indexes_and_comments() {
        let connection = duckdb::Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, _batch VARCHAR, price DOUBLE, \
                 doubled DOUBLE GENERATED ALWAYS AS (price * 2) VIRTUAL); \
                 CREATE INDEX items_batch ON items (_batch, price); \
                 COMMENT ON TABLE items IS 'the items'; \
                 COMMENT ON COLUMN items.price IS 'in euros';",
            )
            .unwrap();
        let table = TableName {
            schema: "main".into(),
            name: "items".into(),
        };
        let detail = describe_table_detail(&connection, &table).unwrap();
        assert_eq!(detail.options.comment.as_deref(), Some("the items"));
        assert_eq!(detail.columns.len(), 1);
        assert_eq!(detail.columns[0].comment.as_deref(), Some("in euros"));
        assert_eq!(detail.indexes.len(), 1);
        assert_eq!(detail.indexes[0].columns, ["_batch", "price"]);
        assert!(
            detail.indexes[0]
                .sql
                .starts_with("CREATE INDEX items_batch ON items")
        );
    }
}
