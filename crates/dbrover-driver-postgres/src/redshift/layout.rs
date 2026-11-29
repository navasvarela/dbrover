//! Redshift's own description of its tables (C7c, `docs/cloud-data.md`): each column's
//! encoding, its place in the distribution and sort keys and its comment, from
//! `SVV_REDSHIFT_COLUMNS`, which every user may read; and each table's distribution style, rows
//! and size from `SVV_TABLE_INFO`, which lists only tables with rows, and only to superusers
//! and the users granted it. A table it doesn't list says so rather than show nothing.
//!
//! Only the explorer shows them. Rows stay read-only (`describe_table` gives nothing): Redshift
//! doesn't enforce its keys, so an edit by one could change several rows.

use std::collections::HashMap;

use tokio_postgres::{Client, Row};

use super::{is_true, query, text};
use dbrover_core::DriverError;

/// What `SVV_TABLE_INFO` doesn't list, said where a table's size would be.
pub(crate) const NO_TABLE_INFO: &str =
    "no rows or size: SVV_TABLE_INFO lists only tables with rows, to superusers and its grantees";

/// A column as `SVV_REDSHIFT_COLUMNS` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ColumnLayout {
    pub(super) name: String,
    pub(super) data_type: String,
    pub(super) nullable: bool,
    /// `None` for Redshift's choice, `none` and `raw` alike: neither compresses.
    pub(super) encoding: Option<String>,
    pub(super) distribution_key: bool,
    pub(super) sort_key: SortPlace,
    pub(super) comment: Option<String>,
}

/// A column's place in its table's sort key, as `sortkey` numbers it: 0 for none, its place
/// in a compound key, or its place negated in an interleaved one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SortPlace {
    None,
    Compound(u32),
    Interleaved(u32),
}

impl SortPlace {
    fn from_number(number: i32) -> Self {
        match number {
            0 => Self::None,
            place if place > 0 => Self::Compound(place.unsigned_abs()),
            place => Self::Interleaved(place.unsigned_abs()),
        }
    }

    fn place(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Compound(place) | Self::Interleaved(place) => Some(place),
        }
    }
}

impl ColumnLayout {
    /// `integer, not null, encode az64, distribution key, sort key 1 — the order's id`.
    pub(super) fn detail(&self) -> String {
        let mut parts = vec![self.data_type.clone()];
        if !self.nullable {
            parts.push("not null".to_owned());
        }
        if let Some(encoding) = &self.encoding {
            parts.push(format!("encode {encoding}"));
        }
        if self.distribution_key {
            parts.push("distribution key".to_owned());
        }
        match self.sort_key {
            SortPlace::None => {}
            SortPlace::Compound(place) => parts.push(format!("sort key {place}")),
            SortPlace::Interleaved(place) => parts.push(format!("interleaved sort key {place}")),
        }
        let detail = parts.join(", ");
        match &self.comment {
            Some(comment) => format!("{detail} — {comment}"),
            None => detail,
        }
    }
}

fn optional_text(row: &Row, column: usize) -> Result<Option<String>, DriverError> {
    row.try_get::<_, Option<String>>(column)
        .map(|text| text.filter(|text| !text.trim().is_empty()))
        .map_err(crate::connection_error)
}

fn sort_number(text: &str) -> SortPlace {
    SortPlace::from_number(text.trim().parse().unwrap_or(0))
}

/// The columns of a table or view, as `SVV_REDSHIFT_COLUMNS` has them; empty for an external
/// table's, which it doesn't hold.
pub(super) async fn columns(
    client: &Client,
    database: &str,
    schema: &str,
    relation: &str,
) -> Result<Vec<ColumnLayout>, DriverError> {
    let sql = "SELECT column_name::text, data_type::text, is_nullable::text, encoding::text, \
               distkey::text, sortkey::text, remarks::text \
               FROM svv_redshift_columns \
               WHERE database_name = $1 AND schema_name = $2 AND table_name = $3 \
               ORDER BY ordinal_position";
    query(client, sql, &[&database, &schema, &relation])
        .await?
        .iter()
        .map(|row| {
            let encoding = optional_text(row, 3)?
                .filter(|encoding| !matches!(encoding.as_str(), "none" | "raw"));
            Ok(ColumnLayout {
                name: text(row, 0)?,
                data_type: text(row, 1)?,
                nullable: text(row, 2)? != "NO",
                encoding,
                distribution_key: is_true(&optional_text(row, 4)?.unwrap_or_default()),
                sort_key: sort_number(&optional_text(row, 5)?.unwrap_or_default()),
                comment: optional_text(row, 6)?,
            })
        })
        .collect()
}

/// A table's keys, its rows and its size, as far as they can be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TableLayout {
    distribution_key: Option<String>,
    /// In key order.
    sort_key: Vec<String>,
    interleaved: bool,
    info: Option<TableInfo>,
}

/// A table's row of `SVV_TABLE_INFO`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TableInfo {
    /// `EVEN`, `KEY(id)`, `ALL` or `AUTO(…)`.
    diststyle: String,
    /// In 1 MB blocks.
    size: String,
    rows: String,
}

/// Where a table's [`TableInfo`] can come from: `SVV_TABLE_INFO` holds only the connected
/// database's tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InfoReach {
    ConnectedDatabase,
    OtherDatabase,
}

impl TableLayout {
    /// `distribution KEY(customer_id), sort key (created_at, id), 1234 rows, 12 MB`; the line
    /// saying why where the connected database's table has no row in `SVV_TABLE_INFO`.
    pub(super) fn detail(&self, reach: InfoReach) -> Option<String> {
        let mut parts = Vec::new();
        match (&self.info, &self.distribution_key) {
            (Some(info), _) => parts.push(format!("distribution {}", info.diststyle)),
            (None, Some(key)) => parts.push(format!("distribution KEY({key})")),
            (None, None) => {}
        }
        if !self.sort_key.is_empty() {
            let kind = if self.interleaved {
                "interleaved sort key"
            } else {
                "sort key"
            };
            parts.push(format!("{kind} ({})", self.sort_key.join(", ")));
        }
        match (&self.info, reach) {
            (Some(info), _) => parts.push(format!("{} rows, {} MB", info.rows, info.size)),
            (None, InfoReach::ConnectedDatabase) => parts.push(NO_TABLE_INFO.to_owned()),
            (None, InfoReach::OtherDatabase) => {}
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

/// Every table of a schema's layout, by its name: the keys from `SVV_REDSHIFT_COLUMNS`, the
/// rest from `SVV_TABLE_INFO` where `reach` says it holds them.
pub(super) async fn tables(
    client: &Client,
    database: &str,
    schema: &str,
    reach: InfoReach,
) -> Result<HashMap<String, TableLayout>, DriverError> {
    let mut layouts: HashMap<String, TableLayout> = HashMap::new();
    let keys = "SELECT table_name::text, column_name::text, distkey::text, sortkey::text \
                FROM svv_redshift_columns \
                WHERE database_name = $1 AND schema_name = $2 AND (distkey OR sortkey <> 0) \
                ORDER BY table_name, ordinal_position";
    let mut sorted: HashMap<String, Vec<(u32, String)>> = HashMap::new();
    for row in query(client, keys, &[&database, &schema]).await? {
        let (table, column) = (text(&row, 0)?, text(&row, 1)?);
        let layout = layouts.entry(table.clone()).or_default();
        if is_true(&text(&row, 2)?) {
            layout.distribution_key = Some(column.clone());
        }
        let place = sort_number(&text(&row, 3)?);
        layout.interleaved |= matches!(place, SortPlace::Interleaved(_));
        if let Some(place) = place.place() {
            sorted.entry(table).or_default().push((place, column));
        }
    }
    for (table, mut columns) in sorted {
        columns.sort_unstable();
        layouts.entry(table).or_default().sort_key =
            columns.into_iter().map(|(_, column)| column).collect();
    }
    if reach == InfoReach::ConnectedDatabase {
        for (table, info) in table_info(client, schema).await? {
            layouts.entry(table).or_default().info = Some(info);
        }
    }
    Ok(layouts)
}

/// The schema's rows of `SVV_TABLE_INFO`, which a user who may not read it gets none of.
async fn table_info(
    client: &Client,
    schema: &str,
) -> Result<Vec<(String, TableInfo)>, DriverError> {
    let sql = "SELECT \"table\"::text, diststyle::text, size::text, tbl_rows::text \
               FROM svv_table_info WHERE \"schema\" = $1";
    query(client, sql, &[&schema])
        .await?
        .iter()
        .map(|row| {
            Ok((
                text(row, 0)?,
                TableInfo {
                    diststyle: optional_text(row, 1)?.unwrap_or_else(|| "AUTO".to_owned()),
                    size: optional_text(row, 2)?.unwrap_or_else(|| "0".to_owned()),
                    rows: optional_text(row, 3)?.unwrap_or_else(|| "0".to_owned()),
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column() -> ColumnLayout {
        ColumnLayout {
            name: "id".to_owned(),
            data_type: "integer".to_owned(),
            nullable: false,
            encoding: Some("az64".to_owned()),
            distribution_key: true,
            sort_key: SortPlace::Compound(1),
            comment: Some("the order's id".to_owned()),
        }
    }

    #[test]
    fn a_columns_detail_says_its_encoding_keys_and_comment() {
        assert_eq!(
            column().detail(),
            "integer, not null, encode az64, distribution key, sort key 1 — the order's id"
        );
        let plain = ColumnLayout {
            nullable: true,
            encoding: None,
            distribution_key: false,
            sort_key: SortPlace::Interleaved(2),
            comment: None,
            ..column()
        };
        assert_eq!(plain.detail(), "integer, interleaved sort key 2");
    }

    #[test]
    fn sortkeys_numbers_are_places_negated_when_interleaved() {
        for (number, expected) in [
            ("0", SortPlace::None),
            ("2", SortPlace::Compound(2)),
            ("-1", SortPlace::Interleaved(1)),
            ("", SortPlace::None),
        ] {
            assert_eq!(sort_number(number), expected, "{number:?}");
        }
    }

    #[test]
    fn a_tables_detail_says_why_its_size_is_missing_only_where_it_could_be_read() {
        let keyed = TableLayout {
            distribution_key: Some("customer_id".to_owned()),
            sort_key: vec!["created_at".to_owned(), "id".to_owned()],
            interleaved: false,
            info: None,
        };
        assert_eq!(
            keyed.detail(InfoReach::OtherDatabase).as_deref(),
            Some("distribution KEY(customer_id), sort key (created_at, id)")
        );
        assert_eq!(
            keyed.detail(InfoReach::ConnectedDatabase),
            Some(format!(
                "distribution KEY(customer_id), sort key (created_at, id), {NO_TABLE_INFO}"
            ))
        );
        let read = TableLayout {
            info: Some(TableInfo {
                diststyle: "AUTO(EVEN)".to_owned(),
                size: "12".to_owned(),
                rows: "1234".to_owned(),
            }),
            ..TableLayout::default()
        };
        assert_eq!(
            read.detail(InfoReach::ConnectedDatabase).as_deref(),
            Some("distribution AUTO(EVEN), 1234 rows, 12 MB")
        );
        assert_eq!(
            TableLayout::default().detail(InfoReach::OtherDatabase),
            None
        );
    }
}
