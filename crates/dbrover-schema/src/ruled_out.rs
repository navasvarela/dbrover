//! Comparing without the columns a data source's DDL rules leave out (W20h): a loader's
//! columns on production then don't show as differences from a development database that
//! doesn't have them, and the script never adds or drops them.

use std::collections::BTreeSet;

use dbrover_core::DdlRules;
use dbrover_sql::{Dialect, TokenKind, tokenize};

use crate::model::{Index, Schema, Table};

impl Schema {
    /// The schema without the columns `rules` leave out by name, and without the keys,
    /// constraints and indexes that name them. A schema compared knows no column's kind, so
    /// only name patterns apply; a snapshot is filtered the same way when it is compared.
    pub fn without_ruled_out_columns(&self, rules: &DdlRules) -> Self {
        let mut filtered = self.clone();
        for table in filtered.tables.values_mut() {
            let name = table.name().to_owned();
            let gone: BTreeSet<String> = table
                .spec
                .columns
                .iter()
                .filter(|column| {
                    rules
                        .leaves_out(&name, &column.name, &BTreeSet::new())
                        .is_some()
                })
                .map(|column| column.name.to_lowercase())
                .collect();
            if !gone.is_empty() {
                without_columns(table, &gone, self.dialect);
            }
        }
        let gone_by_table: Vec<(String, BTreeSet<String>)> = self
            .tables
            .iter()
            .map(|(name, table)| {
                let kept: BTreeSet<String> = filtered.tables[name]
                    .spec
                    .columns
                    .iter()
                    .map(|column| column.name.to_lowercase())
                    .collect();
                let gone = table
                    .spec
                    .columns
                    .iter()
                    .map(|column| column.name.to_lowercase())
                    .filter(|column| !kept.contains(column))
                    .collect();
                (name.clone(), gone)
            })
            .collect();
        filtered.indexes.retain(|_, index| {
            gone_by_table
                .iter()
                .find(|(table, _)| *table == index.table)
                .is_none_or(|(_, gone)| !names_any(index, gone, self.dialect))
        });
        filtered
    }
}

fn without_columns(table: &mut Table, gone: &BTreeSet<String>, dialect: Dialect) {
    let spec = &mut table.spec;
    let names = |columns: &[String]| {
        columns
            .iter()
            .any(|column| gone.contains(&column.to_lowercase()))
    };
    spec.columns
        .retain(|column| !gone.contains(&column.name.to_lowercase()));
    if names(&spec.primary_key) {
        spec.primary_key.clear();
        table.primary_key_name = None;
    }
    spec.unique_keys.retain(|key| !names(&key.columns));
    spec.foreign_keys.retain(|key| !names(&key.columns));
    spec.checks
        .retain(|check| identifiers(&check.expression, dialect).is_disjoint(gone));
}

fn names_any(index: &Index, gone: &BTreeSet<String>, dialect: Dialect) -> bool {
    index
        .key
        .iter()
        .chain(&index.include)
        .chain(index.predicate.iter())
        .any(|part| !identifiers(part, dialect).is_disjoint(gone))
}

/// The words and quoted names in `sql`, lowercased.
fn identifiers(sql: &str, dialect: Dialect) -> BTreeSet<String> {
    tokenize(sql, dialect)
        .into_iter()
        .filter_map(|token| {
            let text = &sql[token.range];
            match token.kind {
                TokenKind::Word => Some(text.to_lowercase()),
                TokenKind::QuotedIdentifier => Some(
                    text.trim_matches(|character| matches!(character, '"' | '`' | '[' | ']'))
                        .to_lowercase(),
                ),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use dbrover_sql::{Check, ColumnSpec, ForeignKey, ObjectName, ReferentialAction, TableSpec};

    use super::*;

    fn column(name: &str) -> ColumnSpec {
        ColumnSpec {
            name: name.to_owned(),
            data_type: "integer".to_owned(),
            nullable: false,
            default: None,
            identity: None,
        }
    }

    #[test]
    fn leaves_out_ruled_columns_and_what_names_them() {
        let mut schema = Schema::empty(Dialect::Postgres, "public");
        schema.tables.insert(
            "orders".into(),
            Table {
                spec: TableSpec {
                    name: ObjectName::new(None, "orders"),
                    columns: vec![column("tenant_id"), column("id"), column("_loaded_at")],
                    primary_key: vec!["tenant_id".into(), "id".into()],
                    unique_keys: Vec::new(),
                    foreign_keys: vec![ForeignKey {
                        name: Some("orders_tenant_fk".into()),
                        columns: vec!["tenant_id".into()],
                        target: ObjectName::new(None, "tenants"),
                        target_columns: vec!["id".into()],
                        on_delete: ReferentialAction::NoAction,
                        on_update: ReferentialAction::NoAction,
                    }],
                    checks: vec![
                        Check {
                            name: Some("orders_id_check".into()),
                            expression: "id > 0".into(),
                        },
                        Check {
                            name: Some("orders_loaded_check".into()),
                            expression: "_loaded_at IS NOT NULL".into(),
                        },
                    ],
                },
                primary_key_name: Some("orders_pkey".into()),
            },
        );
        for (name, key) in [("orders_loaded", "_loaded_at"), ("orders_id", "id")] {
            schema.indexes.insert(
                name.into(),
                Index {
                    table: "orders".into(),
                    unique: false,
                    method: "btree".into(),
                    key: vec![key.into()],
                    include: Vec::new(),
                    predicate: None,
                },
            );
        }
        let rules = DdlRules {
            leave_out: vec!["_*".into(), "tenant_id".into()],
            ..DdlRules::default()
        };
        let filtered = schema.without_ruled_out_columns(&rules);
        let orders = &filtered.tables["orders"];
        let columns: Vec<&str> = orders
            .spec
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(columns, ["id"]);
        assert!(orders.spec.primary_key.is_empty());
        assert!(orders.spec.foreign_keys.is_empty());
        assert_eq!(orders.spec.checks.len(), 1);
        assert_eq!(filtered.indexes.keys().collect::<Vec<_>>(), ["orders_id"]);
        assert_eq!(
            schema.without_ruled_out_columns(&DdlRules::default()),
            schema
        );
    }
}
