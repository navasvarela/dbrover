//! Reading a value the grid didn't keep whole, by its row's key (W19c,
//! `docs/value-viewers.md`, "Size limits and lazy loading").

use dbrover_core::{Connection, KeptInGrid, describe_error};
use dbrover_sql::{ColumnValue, RowSql};

use super::SessionContext;
use crate::{Event, RunId, ValueBytes, ValueRequest};

pub(super) async fn read(
    context: &SessionContext,
    connection: &mut dyn Connection,
    read: RunId,
    request: ValueRequest,
) {
    let result = read_bytes(context, connection, &request).await;
    if let Err(error) = &result {
        tracing::warn!(
            data_source = %context.name(),
            "could not read {} by its row's key: {error}",
            request.address.column
        );
    }
    context.send(Event::ValueRead { read, result });
}

/// Runs one `SELECT` of the value's first bytes and its length, with the connection keeping
/// as many bytes in a cell as were asked for, so the cell holds them all.
async fn read_bytes(
    context: &SessionContext,
    connection: &mut dyn Connection,
    request: &ValueRequest,
) -> Result<ValueBytes, String> {
    let dialect = context
        .dialect()
        .ok_or_else(|| context.needs_sql("its values can't be read by a row's key"))?;
    let language = context.language().display_name();
    let spelling = dialect.binary_spelling().ok_or_else(|| {
        format!("DbRover doesn't read {language}'s bytes back from its text, so this value can't be read again.")
    })?;
    let cant_read = || {
        format!("{language} has no way to read part of a binary value, so it can't be read again.")
    };
    let address = &request.address;
    let key: Vec<ColumnValue<'_>> = address
        .key
        .iter()
        .map(|(column, value)| ColumnValue { column, value })
        .collect();
    let sql = RowSql::new(dialect, &address.table)
        .read_value(&address.column, &key, request.max_bytes)
        .ok_or_else(cant_read)?;
    tracing::info!(data_source = %context.name(), "reading a value by its row's key: {sql}");

    connection.keep_in_grid(KeptInGrid::new(request.max_bytes));
    let row = first_row(connection, &sql).await;
    // The explorer's own statements keep what any result keeps.
    connection.keep_in_grid(KeptInGrid::DEFAULT);
    let row = row.map_err(|error| describe_error(&error))?;
    let Some([Some(part), Some(length)]) = row.as_deref() else {
        return Err(match row {
            None => "The row isn't there any more: its key matches nothing.".to_owned(),
            Some(_) => "The value is NULL now.".to_owned(),
        });
    };
    let bytes = spelling
        .read(part)
        .ok_or_else(|| "The value isn't bytes as the database wrote it.".to_owned())?;
    let length = length
        .parse()
        .map_err(|_| format!("The database gave {length:?} as the value's length."))?;
    Ok(ValueBytes { bytes, length })
}

async fn first_row(
    connection: &mut dyn Connection,
    sql: &str,
) -> Result<Option<dbrover_core::Row>, dbrover_core::DriverError> {
    let mut cursor = connection.execute(sql).await?;
    let row = cursor.next_page(1).await?.into_iter().next();
    cursor.finish().await?;
    Ok(row)
}
