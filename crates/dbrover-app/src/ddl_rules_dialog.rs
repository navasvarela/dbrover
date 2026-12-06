//! A data source's DDL rules (W20, `docs/ddl-generation.md`): the column names and kinds that
//! Generate DDL and Copy DDL leave out on it, saved with the data source.

use dbrover_core::{ColumnKind, DataSource, DataSourceId, DdlRules};
use egui::{Id, TextEdit, Ui};

use crate::dialog::{self, DialogSize};
use crate::form;
use crate::icons;
use crate::widgets;

const FIELD_WIDTH: f32 = 320.0;

/// Names common loaders and modelling tools add to every table they write, offered as a
/// starting point the user edits. Each tool's documentation names them.
const LOADERS: [(&str, &[&str]); 5] = [
    ("Fivetran", &["_fivetran_*"]),
    ("Airbyte", &["_airbyte_*"]),
    ("Stitch", &["_sdc_*"]),
    (
        "dbt snapshots",
        &[
            "dbt_scd_id",
            "dbt_updated_at",
            "dbt_valid_from",
            "dbt_valid_to",
        ],
    ),
    ("Databricks Auto Loader", &["_rescued_data"]),
];

pub enum DdlRulesAction {
    Save(DataSourceId, DdlRules),
    Close,
}

pub struct DdlRulesDialog {
    data_source: DataSourceId,
    name: String,
    leave_out: Vec<String>,
    keep: Vec<String>,
    kinds: std::collections::BTreeSet<ColumnKind>,
    /// Other data sources with rules, to copy theirs: id, name, rules.
    others: Vec<(DataSourceId, String, DdlRules)>,
}

impl DdlRulesDialog {
    pub fn new(data_source: &DataSource, all: &[DataSource]) -> Self {
        let rules = &data_source.ddl;
        Self {
            data_source: data_source.id,
            name: data_source.name.clone(),
            leave_out: rules.leave_out.clone(),
            keep: rules.keep.clone(),
            kinds: rules.leave_out_kinds.clone(),
            others: all
                .iter()
                .filter(|other| other.id != data_source.id && !other.ddl.is_empty())
                .map(|other| (other.id, other.name.clone(), (*other.ddl).clone()))
                .collect(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<DdlRulesAction> {
        let modal = dialog::modal(ctx, Id::new("ddl_rules_dialog"), DialogSize::Form)
            .show(ctx, |ui| self.contents(ui));
        if modal.should_close() {
            return Some(DdlRulesAction::Close);
        }
        modal.inner
    }

    fn contents(&mut self, ui: &mut Ui) -> Option<DdlRulesAction> {
        form::Header::new(icons::COLUMNS, "DDL rules")
            .subtitle(&self.name)
            .show(ui);
        ui.label("Leave out columns named:");
        patterns(ui, "leave_out", &mut self.leave_out);
        ui.horizontal(|ui| {
            if ui.button("+ Add").clicked() {
                self.leave_out.push(String::new());
            }
            ui.menu_button("Add a loader's columns\u{2026}", |ui| {
                for (loader, names) in LOADERS {
                    if ui.button(loader).clicked() {
                        for name in names {
                            if !self.leave_out.iter().any(|pattern| pattern == name) {
                                self.leave_out.push((*name).to_owned());
                            }
                        }
                        ui.close();
                    }
                }
            });
        });
        ui.weak(
            "* stands for any characters and ? for one; table.column matches one table's column.",
        );
        ui.add_space(6.0);
        ui.label("But keep:");
        patterns(ui, "keep", &mut self.keep);
        if ui.button("+ Add").clicked() {
            self.keep.push(String::new());
        }
        ui.add_space(6.0);
        ui.label("Leave out columns that are:");
        for kind in ColumnKind::ALL {
            let mut on = self.kinds.contains(&kind);
            if widgets::checkbox(ui, &mut on, kind.label()).changed() {
                if on {
                    self.kinds.insert(kind);
                } else {
                    self.kinds.remove(&kind);
                }
            }
        }
        ui.add_space(6.0);
        ui.weak("These apply to Generate DDL and Copy DDL on this data source.");
        form::footer(ui, |ui| {
            let save = form::primary_button(ui, "Save", true).clicked();
            if ui.button("Cancel").clicked() {
                return Some(DdlRulesAction::Close);
            }
            if !self.others.is_empty() {
                ui.menu_button("Copy rules from\u{2026}", |ui| {
                    for (_, name, rules) in &self.others {
                        if ui.button(name).clicked() {
                            self.leave_out.clone_from(&rules.leave_out);
                            self.keep.clone_from(&rules.keep);
                            self.kinds.clone_from(&rules.leave_out_kinds);
                            ui.close();
                        }
                    }
                });
            }
            save.then(|| DdlRulesAction::Save(self.data_source, self.rules()))
        })
    }

    /// The rules as typed, without blank or repeated patterns.
    fn rules(&self) -> DdlRules {
        DdlRules {
            leave_out: cleaned(&self.leave_out),
            keep: cleaned(&self.keep),
            leave_out_kinds: self.kinds.clone(),
        }
    }
}

/// A text field per pattern, each with a button that removes it.
fn patterns(ui: &mut Ui, salt: &str, list: &mut Vec<String>) {
    let mut removed = None;
    for (index, pattern) in list.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(pattern)
                    .id_salt((salt, index))
                    .desired_width(FIELD_WIDTH)
                    .code_editor(),
            );
            if ui
                .small_button("\u{2212}")
                .on_hover_text("Remove")
                .clicked()
            {
                removed = Some(index);
            }
        });
    }
    if let Some(index) = removed {
        list.remove(index);
    }
}

fn cleaned(patterns: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for pattern in patterns.iter().map(|pattern| pattern.trim()) {
        if !pattern.is_empty() && !out.iter().any(|kept| kept == pattern) {
            out.push(pattern.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_repeated_patterns_are_dropped() {
        let typed = vec![
            "_*".to_owned(),
            " ".to_owned(),
            " _* ".to_owned(),
            "tenant_id".to_owned(),
        ];
        assert_eq!(cleaned(&typed), vec!["_*", "tenant_id"]);
    }
}
