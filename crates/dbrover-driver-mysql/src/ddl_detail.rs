//! What generated DDL needs about a table beyond `SHOW CREATE TABLE` (W20e): which columns
//! are invisible, generated, or maintained by the server.

use dbrover_core::{ColumnDetail, ColumnKind, DriverError, PeriodColumn, TableDetail, TableName};
use mysql_async::Conn;
use mysql_async::prelude::Queryable;

use crate::{Flavour, connection_error};

/// The name MySQL gives the primary key it adds to a table created without one, when
/// `sql_generate_invisible_primary_key` is on (8.0.30 and later).
const GENERATED_KEY: &str = "my_row_id";

pub(crate) async fn describe_table_detail(
    conn: &mut Conn,
    table: &TableName,
    flavour: Flavour,
) -> Result<TableDetail, DriverError> {
    let rows: Vec<(String, String, String, Option<String>)> = conn
        .exec(
            "SELECT COLUMN_NAME, COLUMN_KEY, EXTRA, GENERATION_EXPRESSION \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? \
             ORDER BY ORDINAL_POSITION",
            (&table.schema, &table.name),
        )
        .await
        .map_err(connection_error)?;
    let columns = rows
        .into_iter()
        .map(|(name, key, extra, expression)| {
            column(name, &key, &extra, expression.as_deref(), flavour)
        })
        .filter(|detail| !detail.kinds.is_empty())
        .collect();
    Ok(TableDetail {
        columns,
        ..TableDetail::default()
    })
}

/// A column's kinds from `information_schema.COLUMNS`:
/// - `EXTRA` says `INVISIBLE` for an invisible column on both flavours;
/// - MySQL's generated invisible primary key is `my_row_id`, `auto_increment INVISIBLE`, the key;
/// - a generated column is `VIRTUAL GENERATED` or `STORED GENERATED`, and on MariaDB a
///   system-versioned table's declared period columns are `STORED GENERATED` with `ROW START`
///   or `ROW END` as their expression.
fn column(
    name: String,
    key: &str,
    extra: &str,
    expression: Option<&str>,
    flavour: Flavour,
) -> ColumnDetail {
    let extra = extra.to_ascii_uppercase();
    let mut detail = ColumnDetail {
        name,
        ..ColumnDetail::default()
    };
    if extra.contains("INVISIBLE") {
        detail.kinds.insert(ColumnKind::Hidden);
    }
    let generated_key = flavour == Flavour::Mysql
        && detail.name == GENERATED_KEY
        && key == "PRI"
        && extra.contains("AUTO_INCREMENT")
        && extra.contains("INVISIBLE");
    if generated_key {
        detail.kinds.insert(ColumnKind::System);
    }
    if extra.contains("GENERATED") && !extra.contains("DEFAULT_GENERATED") {
        let period = match expression.map(str::trim) {
            Some(edge) if flavour == Flavour::MariaDb && edge.eq_ignore_ascii_case("ROW START") => {
                Some(PeriodColumn::RowStart)
            }
            Some(edge) if flavour == Flavour::MariaDb && edge.eq_ignore_ascii_case("ROW END") => {
                Some(PeriodColumn::RowEnd)
            }
            _ => None,
        };
        match period {
            Some(period) => {
                detail.kinds.insert(ColumnKind::System);
                detail.period = Some(period);
            }
            None => {
                detail.kinds.insert(ColumnKind::Computed);
            }
        }
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_kind_from_the_catalog() {
        let kinds = |name: &str, key: &str, extra: &str, expression: Option<&str>, flavour| {
            column(name.to_owned(), key, extra, expression, flavour).kinds
        };
        let set = |list: &[ColumnKind]| {
            list.iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(
            kinds(
                "my_row_id",
                "PRI",
                "auto_increment INVISIBLE",
                None,
                Flavour::Mysql
            ),
            set(&[ColumnKind::Hidden, ColumnKind::System])
        );
        assert_eq!(
            kinds("b", "", "INVISIBLE", None, Flavour::Mysql),
            set(&[ColumnKind::Hidden])
        );
        assert_eq!(
            kinds(
                "c",
                "",
                "VIRTUAL GENERATED",
                Some("(`a` * 2)"),
                Flavour::Mysql
            ),
            set(&[ColumnKind::Computed])
        );
        assert_eq!(
            kinds("e", "", "DEFAULT_GENERATED", None, Flavour::Mysql),
            set(&[])
        );
        assert_eq!(
            kinds("id", "PRI", "auto_increment", None, Flavour::Mysql),
            set(&[])
        );
        let row_end = column(
            "row_end".into(),
            "PRI",
            "STORED GENERATED",
            Some("ROW END"),
            Flavour::MariaDb,
        );
        assert_eq!(row_end.kinds, set(&[ColumnKind::System]));
        assert_eq!(row_end.period, Some(PeriodColumn::RowEnd));
    }
}
