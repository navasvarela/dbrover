//! What generated DDL needs about a table beyond its stored `CREATE TABLE` (W20d): which
//! columns are generated or hidden, and the `CREATE INDEX` statements SQLite keeps apart.

use dbrover_core::{
    ColumnDetail, ColumnKind, DdlStatement, DriverError, Quoting, TableDetail, TableName,
};
use rusqlite::{Connection, params};

use crate::connection_error;

pub(crate) fn describe_table_detail(
    connection: &Connection,
    table: &TableName,
) -> Result<TableDetail, DriverError> {
    Ok(TableDetail {
        columns: columns(connection, table)?,
        indexes: indexes(connection, table)?,
        ..TableDetail::default()
    })
}

/// `pragma_table_xinfo`'s `hidden`: 1 for a virtual table's hidden column, 2 for a `VIRTUAL`
/// generated column, 3 for a `STORED` one.
fn columns(connection: &Connection, table: &TableName) -> Result<Vec<ColumnDetail>, DriverError> {
    let mut statement = connection
        .prepare("SELECT name, hidden FROM pragma_table_xinfo(?1, ?2) WHERE hidden <> 0")
        .map_err(connection_error)?;
    statement
        .query_map(params![table.name, table.schema], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(connection_error)?
        .map(|row| {
            let (name, hidden) = row.map_err(connection_error)?;
            let kind = match hidden {
                1 => ColumnKind::Hidden,
                _ => ColumnKind::Computed,
            };
            Ok(ColumnDetail {
                name,
                kinds: [kind].into_iter().collect(),
                ..ColumnDetail::default()
            })
        })
        .collect()
}

/// The table's `CREATE INDEX` statements, as SQLite keeps them, with the columns each names;
/// the indexes SQLite makes for keys have none and come with the table.
fn indexes(connection: &Connection, table: &TableName) -> Result<Vec<DdlStatement>, DriverError> {
    let schema = Quoting::STANDARD.identifier(&table.schema);
    let mut statement = connection
        .prepare(&format!(
            "SELECT i.name, i.sql FROM {schema}.sqlite_schema i \
             WHERE i.type = 'index' AND i.tbl_name = ?1 AND i.sql IS NOT NULL ORDER BY i.name"
        ))
        .map_err(connection_error)?;
    let found = statement
        .query_map([&table.name], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(connection_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(connection_error)?;
    let mut columns = connection
        .prepare("SELECT name FROM pragma_index_xinfo(?1, ?2) WHERE name IS NOT NULL")
        .map_err(connection_error)?;
    found
        .into_iter()
        .map(|(name, sql)| {
            let named = columns
                .query_map(params![name, table.schema], |row| row.get::<_, String>(0))
                .map_err(connection_error)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(connection_error)?;
            Ok(DdlStatement {
                name,
                sql,
                columns: named,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn reads_generated_columns_and_indexes() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, price REAL, _batch TEXT UNIQUE, \
                 doubled REAL GENERATED ALWAYS AS (price * 2) VIRTUAL, \
                 tripled REAL GENERATED ALWAYS AS (price * 3) STORED); \
                 CREATE INDEX items_batch ON items (_batch, price); \
                 CREATE INDEX items_double ON items (doubled);",
            )
            .unwrap();
        let table = TableName {
            schema: "main".into(),
            name: "items".into(),
        };
        let detail = describe_table_detail(&connection, &table).unwrap();
        let generated: Vec<&str> = detail
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(generated, ["doubled", "tripled"]);
        assert!(detail.columns[0].kinds.contains(&ColumnKind::Computed));
        assert_eq!(
            detail.indexes,
            vec![
                DdlStatement {
                    name: "items_batch".into(),
                    sql: "CREATE INDEX items_batch ON items (_batch, price)".into(),
                    columns: vec!["_batch".into(), "price".into()],
                },
                DdlStatement {
                    name: "items_double".into(),
                    sql: "CREATE INDEX items_double ON items (doubled)".into(),
                    columns: vec!["doubled".into()],
                },
            ]
        );
    }
}
