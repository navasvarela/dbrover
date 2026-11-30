//! A table's DDL written from the catalog, through the object helpers' builder: what Copy DDL
//! has done on PostgreSQL and SQL Server since E1, with the columns and parts W20 adds.

use std::collections::BTreeSet;

use dbrover_core::{ColumnDetail, PeriodColumn, TableName, TableOptions};

use super::super::table::column_definition;
use super::super::{ColumnSpec, ObjectName, column_list, quote_name};
use super::{
    CatalogTable, Dependent, Generation, LeftOut, Naming, Statement, Written, decide, drop_table,
    has_if_not_exists, named, names, table_name,
};
use crate::Dialect;

/// Indentation of each column inside `CREATE TABLE ( … )`, as New table writes it.
const INDENT: &str = "    ";

pub(super) fn write(
    table: &CatalogTable,
    generation: &Generation<'_>,
    dialect: Dialect,
    notes: &mut Vec<LeftOut>,
) -> Written {
    let options = generation.options;
    let name = table.spec.name.name.clone();
    let schema = table.spec.name.schema.as_deref();
    let columns: Vec<(String, BTreeSet<String>)> = table
        .spec
        .columns
        .iter()
        .map(|column| {
            let named = detail(&table.details, &column.name)
                .and_then(|detail| detail.computed.as_ref())
                .map(|computed| names::identifiers(&computed.expression, dialect))
                .unwrap_or_default();
            (column.name.clone(), named)
        })
        .collect();
    let decision = decide(&name, &columns, &table.details, generation, notes);
    let left_out = decision.left_out;
    let mut written = Written {
        table: name.clone(),
        ..Written::default()
    };
    let kept: Vec<&ColumnSpec> = table
        .spec
        .columns
        .iter()
        .filter(|column| !left_out.contains(&column.name.to_lowercase()))
        .collect();
    if kept.is_empty() {
        notes.push(LeftOut::Table { table: name });
        written.left_out = left_out;
        return written;
    }
    let target = table_name(&table.spec.name, options.naming);
    written.create = Some(create(
        table, &kept, &left_out, &target, generation, dialect, notes,
    ));
    if options.parts.drop_first {
        written.drop = Some(drop_table(&target, dialect));
    }
    let rename = |sql: &str| named(sql, schema, options.naming, dialect);
    if options.parts.sequences {
        for sequence in &table.sequences {
            let all_gone = !sequence.columns.is_empty()
                && sequence
                    .columns
                    .iter()
                    .all(|column| left_out.contains(&column.to_lowercase()));
            if !all_gone {
                written.sequences.push(rename(&sequence.sql));
            }
        }
    }
    if options.parts.constraints {
        for (position, constraint) in table.constraints.iter().enumerate() {
            if let Some(column) = names::first_named(&left_out, &constraint.columns_lowered()) {
                notes.push(LeftOut::Dependent {
                    table: name.clone(),
                    what: if constraint.references.is_some() {
                        "foreign key"
                    } else {
                        "constraint"
                    },
                    name: constraint.name.clone(),
                    column: column.clone(),
                });
                continue;
            }
            let statement = Statement {
                sql: rename(&constraint.sql),
                name: constraint.name.clone(),
                references: constraint.references.as_ref().map(|(target, columns)| {
                    (
                        target.name.clone(),
                        columns.iter().map(|column| column.to_lowercase()).collect(),
                    )
                }),
                position,
            };
            if constraint.references.is_some() {
                written.foreign_keys.push(statement);
            } else {
                written.constraints.push(statement);
            }
        }
    }
    if options.parts.indexes {
        for index in &table.indexes {
            match names::first_named(&left_out, &index.columns_lowered()) {
                Some(column) => notes.push(LeftOut::Dependent {
                    table: name.clone(),
                    what: "index",
                    name: index.name.clone(),
                    column: column.clone(),
                }),
                None => written.indexes.push(rename(&index.sql)),
            }
        }
    }
    if options.parts.comments {
        written.comments = comments(&target, &table.options, &table.details, &left_out, dialect);
    }
    written.left_out = left_out;
    written
}

impl Dependent {
    fn columns_lowered(&self) -> Vec<String> {
        self.columns
            .iter()
            .map(|column| column.to_lowercase())
            .collect()
    }
}

fn detail<'a>(details: &'a [ColumnDetail], column: &str) -> Option<&'a ColumnDetail> {
    details.iter().find(|detail| detail.name == column)
}

/// `CREATE TABLE`, as E1's builder writes it for the columns kept, with the computed and
/// period columns, the partitioning, storage and versioning the options ask for.
fn create(
    table: &CatalogTable,
    kept: &[&ColumnSpec],
    left_out: &BTreeSet<String>,
    target: &ObjectName,
    generation: &Generation<'_>,
    dialect: Dialect,
    notes: &mut Vec<LeftOut>,
) -> String {
    let options = generation.options;
    let parts = options.parts;
    let name = table.spec.name.name.clone();
    let table_options = &table.options;
    let unlogged = if parts.storage && table_options.unlogged {
        "UNLOGGED "
    } else {
        ""
    };
    let if_not_exists = if options.if_not_exists && has_if_not_exists(dialect) {
        "IF NOT EXISTS "
    } else {
        ""
    };
    let head = format!(
        "CREATE {unlogged}TABLE {if_not_exists}{}",
        target.to_sql(dialect)
    );
    if parts.partitioning
        && let Some((parent, bound)) = &table_options.partition_of
    {
        let parent = partition_parent(parent, options.naming);
        return format!("{head} PARTITION OF {} {bound}", parent.to_sql(dialect));
    }
    let mut lines: Vec<String> = kept
        .iter()
        .map(|column| column_sql(column, detail(&table.details, &column.name), dialect))
        .collect();
    match names::first_named(
        left_out,
        &table
            .spec
            .primary_key
            .iter()
            .map(|column| column.to_lowercase())
            .collect::<Vec<_>>(),
    ) {
        Some(column) => notes.push(LeftOut::PrimaryKey {
            table: name.clone(),
            column: column.clone(),
        }),
        None if !table.spec.primary_key.is_empty() => lines.push(format!(
            "PRIMARY KEY {}",
            column_list(dialect, &table.spec.primary_key)
        )),
        None => {}
    }
    let period = period_columns(kept, &table.details);
    let versioned = table_options.system_versioning.is_some();
    match (&period, versioned || has_period(&table.details)) {
        (Some((start, end)), _) => lines.push(format!(
            "PERIOD FOR SYSTEM_TIME ({}, {})",
            quote_name(dialect, start),
            quote_name(dialect, end)
        )),
        (None, true) => {
            if let Some(column) = table.details.iter().find(|detail| {
                detail.period.is_some() && left_out.contains(&detail.name.to_lowercase())
            }) {
                notes.push(LeftOut::Part {
                    table: name.clone(),
                    part: "system versioning",
                    column: column.name.clone(),
                });
            }
        }
        (None, false) => {}
    }
    let body = lines
        .iter()
        .map(|line| format!("{INDENT}{line}"))
        .collect::<Vec<_>>()
        .join(",\n");
    let mut sql = format!("{head} (\n{body}\n)");
    if parts.partitioning
        && let Some((key, columns)) = &table_options.partition_by
    {
        let lowered: Vec<String> = columns.iter().map(|column| column.to_lowercase()).collect();
        match names::first_named(left_out, &lowered) {
            Some(column) => notes.push(LeftOut::Part {
                table: name.clone(),
                part: "partitioning",
                column: column.clone(),
            }),
            None => sql.push_str(&format!(" PARTITION BY {key}")),
        }
    }
    if parts.storage
        && let Some(storage) = &table_options.storage
    {
        sql.push(' ');
        sql.push_str(storage);
    }
    if period.is_some()
        && let Some(history) = &table_options.system_versioning
    {
        let history = ObjectName {
            schema: Some(history.schema.clone()),
            name: history.name.clone(),
        };
        sql.push_str(&format!(
            " WITH (SYSTEM_VERSIONING = ON (HISTORY_TABLE = {}))",
            history.to_sql(dialect)
        ));
    }
    sql
}

fn partition_parent(parent: &TableName, naming: Naming) -> ObjectName {
    let parent = ObjectName {
        schema: Some(parent.schema.clone()),
        name: parent.name.clone(),
    };
    super::table_name(&parent, naming)
}

fn has_period(details: &[ColumnDetail]) -> bool {
    details.iter().any(|detail| detail.period.is_some())
}

/// The kept period columns, start then end, when both are kept.
fn period_columns(kept: &[&ColumnSpec], details: &[ColumnDetail]) -> Option<(String, String)> {
    let find = |which: PeriodColumn| {
        kept.iter()
            .find(|column| {
                detail(details, &column.name).and_then(|detail| detail.period) == Some(which)
            })
            .map(|column| column.name.clone())
    };
    Some((find(PeriodColumn::RowStart)?, find(PeriodColumn::RowEnd)?))
}

/// A column's definition: an ordinary one as New table writes it; a computed or period column
/// as what it is.
fn column_sql(column: &ColumnSpec, detail: Option<&ColumnDetail>, dialect: Dialect) -> String {
    let name = quote_name(dialect, &column.name);
    let data_type = column.data_type.trim();
    if let Some(computed) = detail.and_then(|detail| detail.computed.as_ref()) {
        let expression = computed.expression.trim();
        return match dialect {
            Dialect::SqlServer => {
                let persisted = if computed.stored { " PERSISTED" } else { "" };
                let not_null = if computed.stored && !column.nullable {
                    " NOT NULL"
                } else {
                    ""
                };
                format!("{name} AS ({expression}){persisted}{not_null}")
            }
            _ => {
                let storage = if computed.stored { "STORED" } else { "VIRTUAL" };
                let not_null = if column.nullable { "" } else { " NOT NULL" };
                format!("{name} {data_type} GENERATED ALWAYS AS ({expression}) {storage}{not_null}")
            }
        };
    }
    if let Some(period) = detail.and_then(|detail| detail.period) {
        let edge = match period {
            PeriodColumn::RowStart => "START",
            PeriodColumn::RowEnd => "END",
        };
        let hidden = if detail
            .is_some_and(|detail| detail.kinds.contains(&dbrover_core::ColumnKind::Hidden))
        {
            " HIDDEN"
        } else {
            ""
        };
        return format!("{name} {data_type} GENERATED ALWAYS AS ROW {edge}{hidden} NOT NULL");
    }
    column_definition(column, dialect)
}

/// The table's and its kept columns' comments, as the dialect sets them.
pub(super) fn comments(
    table: &ObjectName,
    options: &TableOptions,
    details: &[ColumnDetail],
    left_out: &BTreeSet<String>,
    dialect: Dialect,
) -> Vec<String> {
    let quoting = dialect.quoting();
    let mut statements = Vec::new();
    let column_comments = details
        .iter()
        .filter(|detail| !left_out.contains(&detail.name.to_lowercase()))
        .filter_map(|detail| {
            detail
                .comment
                .as_ref()
                .map(|comment| (detail.name.as_str(), comment))
        });
    match dialect {
        Dialect::Postgres | Dialect::DuckDb => {
            if let Some(comment) = &options.comment {
                statements.push(format!(
                    "COMMENT ON TABLE {} IS {}",
                    table.to_sql(dialect),
                    quoting.string_literal(comment)
                ));
            }
            for (column, comment) in column_comments {
                statements.push(format!(
                    "COMMENT ON COLUMN {}.{} IS {}",
                    table.to_sql(dialect),
                    quote_name(dialect, column),
                    quoting.string_literal(comment)
                ));
            }
        }
        Dialect::SqlServer => {
            let schema = table.schema.as_deref().unwrap_or("dbo");
            let property = |comment: &str, column: Option<&str>| {
                let mut sql = format!(
                    "EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = {}, \
                     @level0type = N'SCHEMA', @level0name = {}, @level1type = N'TABLE', \
                     @level1name = {}",
                    quoting.string_literal(comment),
                    quoting.string_literal(schema),
                    quoting.string_literal(&table.name)
                );
                if let Some(column) = column {
                    sql.push_str(&format!(
                        ", @level2type = N'COLUMN', @level2name = {}",
                        quoting.string_literal(column)
                    ));
                }
                sql
            };
            if let Some(comment) = &options.comment {
                statements.push(property(comment, None));
            }
            for (column, comment) in column_comments {
                statements.push(property(comment, Some(column)));
            }
        }
        _ => {}
    }
    statements
}

#[cfg(test)]
pub(super) fn dependent(name: &str, sql: &str, columns: &[&str]) -> Dependent {
    Dependent {
        name: name.to_owned(),
        sql: sql.to_owned(),
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        references: None,
    }
}
