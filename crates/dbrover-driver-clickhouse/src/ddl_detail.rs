//! What generated DDL needs about a table beyond `SHOW CREATE TABLE` (W20g): which columns are
//! `MATERIALIZED`, `ALIAS` or `EPHEMERAL`, and which the table's keys name, which it can't be
//! created without.

use clickhouse::Client;
use dbrover_core::{ColumnDetail, ColumnKind, DriverError, TableDetail, TableName};

use crate::execution::rows;

const COLUMNS: &str = "SELECT name, default_kind, is_in_sorting_key, is_in_primary_key, \
     is_in_partition_key, is_in_sampling_key FROM system.columns \
     WHERE database = {database:String} AND table = {table:String} ORDER BY position";

pub(crate) async fn describe_table_detail(
    session: &Client,
    table: &TableName,
) -> Result<TableDetail, DriverError> {
    let params = [
        ("database", table.schema.as_str()),
        ("table", table.name.as_str()),
    ];
    let columns = rows(session, COLUMNS, &params)
        .await?
        .into_iter()
        .filter_map(|row| {
            let cell = |index: usize| row.get(index).cloned().flatten().unwrap_or_default();
            let flags = [cell(2), cell(3), cell(4), cell(5)].map(|flag| flag == "1");
            Some(detail(row.first()?.clone()?, &cell(1), flags))
        })
        .filter(|detail| !detail.kinds.is_empty() || detail.required.is_some())
        .collect();
    Ok(TableDetail {
        columns,
        ..TableDetail::default()
    })
}

/// A column's kinds from its `default_kind`, and why the table needs it from the keys that
/// name it: sorting, primary, partition and sampling, in that order.
fn detail(name: String, default_kind: &str, keys: [bool; 4]) -> ColumnDetail {
    let mut detail = ColumnDetail {
        name,
        ..ColumnDetail::default()
    };
    match default_kind {
        // Left out of `SELECT *` and computed from the row.
        "MATERIALIZED" | "ALIAS" => {
            detail.kinds.insert(ColumnKind::Hidden);
            detail.kinds.insert(ColumnKind::Computed);
        }
        // Never stored: it feeds other columns' defaults on insert.
        "EPHEMERAL" => {
            detail.kinds.insert(ColumnKind::Hidden);
        }
        _ => {}
    }
    let key = [
        "sorting key",
        "primary key",
        "partition key",
        "sampling key",
    ]
    .into_iter()
    .zip(keys)
    .find(|(_, named)| *named)
    .map(|(key, _)| key);
    detail.required = key.map(|key| format!("in the {key}"));
    detail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_kinds_and_keys() {
        let materialized = detail("domain".into(), "MATERIALIZED", [false; 4]);
        assert!(materialized.kinds.contains(&ColumnKind::Hidden));
        assert!(materialized.kinds.contains(&ColumnKind::Computed));
        assert!(
            detail("x".into(), "EPHEMERAL", [false; 4])
                .kinds
                .contains(&ColumnKind::Hidden)
        );
        assert!(detail("x".into(), "DEFAULT", [false; 4]).kinds.is_empty());
        let key = detail("tenant_id".into(), "", [true, true, false, false]);
        assert_eq!(key.required.as_deref(), Some("in the sorting key"));
        let partition = detail("at".into(), "", [false, false, true, false]);
        assert_eq!(partition.required.as_deref(), Some("in the partition key"));
    }
}
