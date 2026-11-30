//! What generated DDL needs about a table beyond its description (W20f): computed, hidden,
//! period, ledger and graph columns, system versioning, the filegroup, comments kept as
//! `MS_Description` extended properties, and the indexes that hold up no constraint.

use dbrover_core::{
    ColumnDetail, ColumnKind, ComputedColumn, DdlStatement, DriverError, PeriodColumn, TableDetail,
    TableName, TableOptions,
};

use crate::{SQL_SERVER_QUOTING, SqlClient, column, connection_error};

/// `sys.columns.generated_always_type`: 1 and 2 are a system-versioned table's period, 5 to 8
/// a ledger table's transaction and sequence columns (SQL Server 2022).
const ROW_START: u8 = 1;
const ROW_END: u8 = 2;
const LEDGER: std::ops::RangeInclusive<u8> = 5..=8;

pub(crate) async fn describe_table_detail(
    client: &mut SqlClient,
    table: &TableName,
    major_version: u32,
) -> Result<TableDetail, DriverError> {
    let object = format!(
        "{}.{}",
        SQL_SERVER_QUOTING.identifier(&table.schema),
        SQL_SERVER_QUOTING.identifier(&table.name)
    );
    Ok(TableDetail {
        columns: columns(client, &object, major_version).await?,
        options: options(client, &object).await?,
        indexes: indexes(client, &object).await?,
        ..TableDetail::default()
    })
}

/// `graph_type` arrived with graph tables in SQL Server 2017 (version 14).
const GRAPH_SINCE: u32 = 14;

async fn columns(
    client: &mut SqlClient,
    object: &str,
    major_version: u32,
) -> Result<Vec<ColumnDetail>, DriverError> {
    let graph = if major_version >= GRAPH_SINCE {
        "c.graph_type"
    } else {
        "CAST(NULL AS int)"
    };
    let sql = format!(
        "SELECT c.name, CAST(c.is_hidden AS int), CAST(c.generated_always_type AS int), \
         cc.definition, CAST(cc.is_persisted AS int), {graph}, \
         CAST(p.value AS nvarchar(max)) \
         FROM sys.columns c \
         LEFT JOIN sys.computed_columns cc \
           ON cc.object_id = c.object_id AND cc.column_id = c.column_id \
         LEFT JOIN sys.extended_properties p ON p.major_id = c.object_id \
           AND p.minor_id = c.column_id AND p.class = 1 AND p.name = N'MS_Description' \
         WHERE c.object_id = OBJECT_ID(@P1, N'U') ORDER BY c.column_id"
    );
    let rows = client
        .query(sql.as_str(), &[&object])
        .await
        .map_err(connection_error)?
        .into_first_result()
        .await
        .map_err(connection_error)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let name = column::<&str>(row, 0)?.to_owned();
            let hidden = column::<i32>(row, 1) == Some(1);
            let generated = column::<i32>(row, 2).and_then(|value| u8::try_from(value).ok());
            let computed = column::<&str>(row, 3).map(|definition| ComputedColumn {
                expression: unwrap_parentheses(definition).to_owned(),
                stored: column::<i32>(row, 4) == Some(1),
            });
            let graph = column::<i32>(row, 5).is_some();
            Some(detail(
                name,
                hidden,
                generated,
                computed,
                graph,
                column::<&str>(row, 6),
            ))
        })
        .collect())
}

fn detail(
    name: String,
    hidden: bool,
    generated: Option<u8>,
    computed: Option<ComputedColumn>,
    graph: bool,
    comment: Option<&str>,
) -> ColumnDetail {
    let mut detail = ColumnDetail {
        name,
        comment: comment.map(str::to_owned),
        ..ColumnDetail::default()
    };
    if hidden {
        detail.kinds.insert(ColumnKind::Hidden);
    }
    match generated {
        Some(ROW_START) => {
            detail.kinds.insert(ColumnKind::System);
            detail.period = Some(PeriodColumn::RowStart);
        }
        Some(ROW_END) => {
            detail.kinds.insert(ColumnKind::System);
            detail.period = Some(PeriodColumn::RowEnd);
        }
        Some(kind) if LEDGER.contains(&kind) => {
            detail.kinds.insert(ColumnKind::System);
            detail.required = Some("a ledger table can't be created without it".to_owned());
        }
        _ => {}
    }
    if graph {
        detail.kinds.insert(ColumnKind::System);
        detail.required = Some("a graph table can't be created without it".to_owned());
    }
    if computed.is_some() {
        detail.kinds.insert(ColumnKind::Computed);
    }
    detail.computed = computed;
    detail
}

/// SQL Server keeps a computed column's definition in parentheses of its own.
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

/// The table's comment, its filegroup, and its system versioning by its history table.
async fn options(client: &mut SqlClient, object: &str) -> Result<TableOptions, DriverError> {
    let row = client
        .query(
            "SELECT CAST(t.temporal_type AS int), hs.name, h.name, ds.name, ds.type, \
             CAST(p.value AS nvarchar(max)) \
             FROM sys.tables t \
             LEFT JOIN sys.tables h ON h.object_id = t.history_table_id \
             LEFT JOIN sys.schemas hs ON hs.schema_id = h.schema_id \
             LEFT JOIN sys.indexes i ON i.object_id = t.object_id AND i.index_id IN (0, 1) \
             LEFT JOIN sys.data_spaces ds ON ds.data_space_id = i.data_space_id \
             LEFT JOIN sys.extended_properties p ON p.major_id = t.object_id \
               AND p.minor_id = 0 AND p.class = 1 AND p.name = N'MS_Description' \
             WHERE t.object_id = OBJECT_ID(@P1, N'U')",
            &[&object],
        )
        .await
        .map_err(connection_error)?
        .into_row()
        .await
        .map_err(connection_error)?;
    let Some(row) = row else {
        return Ok(TableOptions::default());
    };
    /// `sys.tables.temporal_type` of a system-versioned table.
    const SYSTEM_VERSIONED: i32 = 2;
    let history = match (
        column::<i32>(&row, 0),
        column::<&str>(&row, 1),
        column::<&str>(&row, 2),
    ) {
        (Some(SYSTEM_VERSIONED), Some(schema), Some(name)) => Some(TableName {
            schema: schema.to_owned(),
            name: name.to_owned(),
        }),
        _ => None,
    };
    // A filegroup, `FG`; a partition scheme is partitioning, which DbRover doesn't write here.
    let storage = match (column::<&str>(&row, 3), column::<&str>(&row, 4)) {
        (Some(filegroup), Some("FG")) => {
            Some(format!("ON {}", SQL_SERVER_QUOTING.identifier(filegroup)))
        }
        _ => None,
    };
    Ok(TableOptions {
        comment: column::<&str>(&row, 5).map(str::to_owned),
        storage,
        system_versioning: history,
        ..TableOptions::default()
    })
}

/// Row-store indexes that hold up no key, written as `CREATE INDEX`, from one row per column.
async fn indexes(client: &mut SqlClient, object: &str) -> Result<Vec<DdlStatement>, DriverError> {
    let rows = client
        .query(
            "SELECT i.name, CAST(i.is_unique AS int), i.type_desc, i.filter_definition, c.name, \
             CAST(ic.is_included_column AS int), CAST(ic.is_descending_key AS int) \
             FROM sys.indexes i \
             JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
             JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id \
             WHERE i.object_id = OBJECT_ID(@P1, N'U') AND i.is_primary_key = 0 \
             AND i.is_unique_constraint = 0 AND i.type IN (1, 2) AND i.is_hypothetical = 0 \
             ORDER BY i.name, ic.is_included_column, ic.key_ordinal, ic.index_column_id",
            &[&object],
        )
        .await
        .map_err(connection_error)?
        .into_first_result()
        .await
        .map_err(connection_error)?;
    let mut built: Vec<IndexRows> = Vec::new();
    for row in &rows {
        let (Some(name), Some(column_name)) = (column::<&str>(row, 0), column::<&str>(row, 4))
        else {
            continue;
        };
        if built.last().is_none_or(|index| index.name != name) {
            built.push(IndexRows {
                name: name.to_owned(),
                unique: column::<i32>(row, 1) == Some(1),
                clustered: column::<&str>(row, 2) == Some("CLUSTERED"),
                filter: column::<&str>(row, 3).map(str::to_owned),
                key: Vec::new(),
                include: Vec::new(),
            });
        }
        let Some(index) = built.last_mut() else {
            continue;
        };
        let quoted = SQL_SERVER_QUOTING.identifier(column_name);
        if column::<i32>(row, 5) == Some(1) {
            index.include.push((column_name.to_owned(), quoted));
        } else if column::<i32>(row, 6) == Some(1) {
            index
                .key
                .push((column_name.to_owned(), format!("{quoted} DESC")));
        } else {
            index.key.push((column_name.to_owned(), quoted));
        }
    }
    Ok(built
        .into_iter()
        .map(|index| index.statement(object))
        .collect())
}

/// One index's rows, gathered.
struct IndexRows {
    name: String,
    unique: bool,
    clustered: bool,
    filter: Option<String>,
    /// Each column's name, and how the key writes it.
    key: Vec<(String, String)>,
    include: Vec<(String, String)>,
}

impl IndexRows {
    fn statement(self, table: &str) -> DdlStatement {
        let written = |columns: &[(String, String)]| {
            columns
                .iter()
                .map(|(_, written)| written.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut sql = format!(
            "CREATE {}{}INDEX {} ON {table} ({})",
            if self.unique { "UNIQUE " } else { "" },
            if self.clustered { "CLUSTERED " } else { "" },
            SQL_SERVER_QUOTING.identifier(&self.name),
            written(&self.key)
        );
        if !self.include.is_empty() {
            sql.push_str(&format!(" INCLUDE ({})", written(&self.include)));
        }
        if let Some(filter) = &self.filter {
            sql.push_str(&format!(" WHERE {filter}"));
        }
        let columns = self
            .key
            .iter()
            .chain(&self.include)
            .map(|(name, _)| name.clone())
            .collect();
        DdlStatement {
            name: self.name,
            sql,
            columns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_each_column_into_its_kinds() {
        let period = detail(
            "valid_from".into(),
            true,
            Some(ROW_START),
            None,
            false,
            None,
        );
        assert_eq!(period.period, Some(PeriodColumn::RowStart));
        assert!(period.kinds.contains(&ColumnKind::Hidden));
        assert!(period.kinds.contains(&ColumnKind::System));
        let ledger = detail(
            "ledger_start_transaction_id".into(),
            true,
            Some(5),
            None,
            false,
            None,
        );
        assert!(ledger.required.is_some());
        let computed = detail(
            "doubled".into(),
            false,
            None,
            Some(ComputedColumn {
                expression: unwrap_parentheses("([balance]*(2))").to_owned(),
                stored: true,
            }),
            false,
            Some("twice"),
        );
        assert_eq!(
            computed
                .computed
                .as_ref()
                .map(|computed| computed.expression.as_str()),
            Some("[balance]*(2)")
        );
        assert!(computed.kinds.contains(&ColumnKind::Computed));
        assert_eq!(computed.comment.as_deref(), Some("twice"));
        let graph = detail("$node_id_ABC".into(), false, None, None, true, None);
        assert!(graph.required.is_some());
    }

    #[test]
    fn writes_an_index_from_its_rows() {
        let index = IndexRows {
            name: "orders_customer".into(),
            unique: true,
            clustered: false,
            filter: Some("([customer_id] IS NOT NULL)".into()),
            key: vec![
                ("customer_id".into(), "[customer_id]".into()),
                ("at".into(), "[at] DESC".into()),
            ],
            include: vec![("total".into(), "[total]".into())],
        };
        let statement = index.statement("[dbo].[orders]");
        assert_eq!(
            statement.sql,
            "CREATE UNIQUE INDEX [orders_customer] ON [dbo].[orders] ([customer_id], [at] DESC) \
             INCLUDE ([total]) WHERE ([customer_id] IS NOT NULL)"
        );
        assert_eq!(statement.columns, ["customer_id", "at", "total"]);
    }
}
