//! Generate DDL… (W20, `docs/ddl-generation.md`): a table's, some tables' or a schema's DDL in
//! a dock tab, with the columns to leave out, the parts and the style beside a preview that
//! changes with every tick.
//!
//! The engine reads the scope's tables once ([`Command::LoadDdlScope`]); the tab writes them
//! again with `dbrover_sql::generate` whenever an option, a tick or the data source's rules
//! change, without asking the server. Like definition tabs, these aren't restored after a
//! restart: their keys are numbers handed out while the app runs.

use std::collections::{BTreeMap, BTreeSet};

use dbrover_core::{CatalogPath, DataSourceId, DdlRules, RuleMatch};
use dbrover_engine::Event;
use dbrover_language::QueryLanguage;
use dbrover_sql::generate::{
    Choice, GenerateOptions, Generated, Generation, Naming, Scope, generate, has_if_not_exists,
};
use egui::{RichText, ScrollArea, TextEdit, Ui};
use serde::{Deserialize, Serialize};

use crate::code_editor::highlight::{self, Marks};
use crate::form;
use crate::widgets;

/// A Generate DDL tab's key in the dock, unique while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GenerateId(u64);

#[derive(Default)]
pub struct GenerateTabs {
    tabs: BTreeMap<GenerateId, GenerateTab>,
    next: u64,
}

/// What the user asked of a Generate DDL tab this frame.
pub enum GenerateAction {
    OpenInConsole {
        data_source: DataSourceId,
        text: String,
    },
    Save {
        text: String,
        /// The file name to suggest: the scope's, and today's date.
        file_name: String,
    },
    EditRules(DataSourceId),
    /// Turn the columns unticked by hand into `table.column` rules.
    Remember {
        data_source: DataSourceId,
        patterns: Vec<String>,
    },
}

/// What a new tab shows.
pub struct OpenedGenerate {
    pub data_source: DataSourceId,
    pub path: CatalogPath,
    /// The scope's name: the table's or the schema's.
    pub title: String,
    pub language: QueryLanguage,
}

/// What the tab shows besides the scope: the data source's name and rules.
pub struct GenerateView<'a> {
    pub name: &'a str,
    pub rules: &'a DdlRules,
}

impl GenerateTabs {
    pub fn open(&mut self, opened: OpenedGenerate) -> GenerateId {
        let id = GenerateId(self.next);
        self.next += 1;
        self.tabs.insert(
            id,
            GenerateTab {
                data_source: opened.data_source,
                path: opened.path,
                title: opened.title,
                language: opened.language,
                content: Content::Loading,
                choices: BTreeMap::new(),
                options: GenerateOptions::TAB,
                written: None,
                show_left_out: false,
            },
        );
        id
    }

    pub fn find(&self, data_source: DataSourceId, path: &CatalogPath) -> Option<GenerateId> {
        self.tabs
            .iter()
            .find(|(_, tab)| tab.data_source == data_source && tab.path == *path)
            .map(|(id, _)| *id)
    }

    pub fn close(&mut self, id: GenerateId) {
        self.tabs.remove(&id);
    }

    pub fn of(&self, data_source: DataSourceId) -> Vec<GenerateId> {
        self.tabs
            .iter()
            .filter(|(_, tab)| tab.data_source == data_source)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Each tab's state, for tests: loading, the error, or how many tables it read.
    #[cfg(test)]
    pub fn states(&self) -> Vec<String> {
        self.tabs
            .values()
            .map(|tab| match &tab.content {
                Content::Loading => "loading".to_owned(),
                Content::Failed(error) => format!("failed: {error}"),
                Content::Loaded(scope) => format!("{} tables", scope.tables.len()),
            })
            .collect()
    }

    pub fn title(&self, id: GenerateId) -> Option<&str> {
        self.tabs.get(&id).map(|tab| tab.title.as_str())
    }

    pub fn data_source(&self, id: GenerateId) -> Option<DataSourceId> {
        self.tabs.get(&id).map(|tab| tab.data_source)
    }

    /// Forgets the columns unticked by hand in the data source's tabs, once they are rules.
    pub fn forget_choices(&mut self, data_source: DataSourceId) {
        for tab in self.tabs.values_mut() {
            if tab.data_source == data_source {
                tab.choices.retain(|_, choice| *choice != Choice::LeaveOut);
            }
        }
    }

    pub fn apply(&mut self, event: &Event) {
        if let Event::DdlScopeLoaded {
            data_source,
            path,
            result,
        } = event
        {
            for tab in self.tabs.values_mut() {
                if tab.data_source == *data_source && tab.path == *path {
                    tab.content = match result {
                        Ok(scope) => Content::Loaded(scope.clone()),
                        Err(error) => Content::Failed(error.clone()),
                    };
                    tab.written = None;
                }
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        id: GenerateId,
        view: &GenerateView<'_>,
    ) -> Option<GenerateAction> {
        self.tabs.get_mut(&id)?.show(ui, view)
    }
}

struct GenerateTab {
    data_source: DataSourceId,
    path: CatalogPath,
    title: String,
    language: QueryLanguage,
    content: Content,
    choices: BTreeMap<(String, String), Choice>,
    options: GenerateOptions,
    /// The text for the inputs it was written from, written again only when they change.
    written: Option<(Inputs, Generated)>,
    show_left_out: bool,
}

#[derive(Clone, PartialEq)]
struct Inputs {
    rules: DdlRules,
    choices: BTreeMap<(String, String), Choice>,
    options: GenerateOptions,
}

enum Content {
    Loading,
    Loaded(Scope),
    Failed(String),
}

/// How a column stands: kept or left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    Kept,
    KeptAgainst(RuleMatch),
    Ruled(RuleMatch),
    Unticked,
}

impl GenerateTab {
    fn show(&mut self, ui: &mut Ui, view: &GenerateView<'_>) -> Option<GenerateAction> {
        let scope = match &self.content {
            Content::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the tables\u{2026}");
                });
                return None;
            }
            Content::Failed(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
                return None;
            }
            Content::Loaded(scope) => scope.clone(),
        };
        let inputs = Inputs {
            rules: view.rules.clone(),
            choices: self.choices.clone(),
            options: self.options,
        };
        if self.written.as_ref().map(|(written, _)| written) != Some(&inputs) {
            let generated = generate(
                &Generation {
                    tables: &scope.tables,
                    views: &scope.views,
                    rules: view.rules,
                    choices: &self.choices,
                    options: self.options,
                },
                scope.dialect,
            );
            self.written = Some((inputs, generated));
        }
        let generated = self
            .written
            .as_ref()
            .map(|(_, generated)| generated.clone())
            .unwrap_or_default();
        let mut action = None;
        ui.label(format!(
            "{} in {} \u{b7} {} table{}, {} view{}",
            self.title,
            view.name,
            scope.tables.len(),
            plural(scope.tables.len()),
            scope.views.len(),
            plural(scope.views.len())
        ));
        egui::Panel::bottom(ui.id().with("generate_options"))
            .frame(egui::Frame::new())
            .resizable(false)
            .show(ui, |ui| {
                action = self.options_and_buttons(ui, &scope, &generated);
            });
        egui::Panel::left(ui.id().with("generate_columns"))
            .frame(egui::Frame::new())
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                if let Some(columns) = self.columns(ui, &scope, view) {
                    action = Some(columns);
                }
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| self.preview(ui, &generated.text));
        action
    }

    /// The rules' summary, then each table's columns with tick boxes.
    fn columns(
        &mut self,
        ui: &mut Ui,
        scope: &Scope,
        view: &GenerateView<'_>,
    ) -> Option<GenerateAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.strong("Columns");
            if ui
                .small_button("Edit rules\u{2026}")
                .on_hover_text(format!("The columns {}'s DDL leaves out", view.name))
                .clicked()
            {
                action = Some(GenerateAction::EditRules(self.data_source));
            }
        });
        let counts = rule_counts(scope, view.rules);
        if counts.is_empty() {
            ui.weak(format!(
                "{} has no rules: every column is written.",
                view.name
            ));
        } else {
            for (rule, count) in counts {
                ui.weak(format!("{rule}: {count} column{}", plural(count)));
            }
        }
        ui.separator();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for table in &scope.tables {
                let name = table.name().name.clone();
                let columns = table.columns(scope.dialect);
                let header = format!(
                    "{name} \u{b7} {} column{}",
                    columns.len(),
                    plural(columns.len())
                );
                egui::CollapsingHeader::new(header)
                    .id_salt(&name)
                    .default_open(scope.tables.len() == 1)
                    .show(ui, |ui| {
                        for column in columns {
                            let kinds = table
                                .details()
                                .iter()
                                .find(|detail| detail.name == column)
                                .map(|detail| detail.kinds.clone())
                                .unwrap_or_default();
                            let key = (name.clone(), column.clone());
                            let rule = view.rules.leaves_out(&name, &column, &kinds);
                            let standing = match (self.choices.get(&key), rule) {
                                (Some(Choice::Keep), Some(rule)) => Standing::KeptAgainst(rule),
                                (Some(Choice::LeaveOut), _) => Standing::Unticked,
                                (_, Some(rule)) => Standing::Ruled(rule),
                                _ => Standing::Kept,
                            };
                            let mut kept =
                                matches!(standing, Standing::Kept | Standing::KeptAgainst(_));
                            ui.horizontal(|ui| {
                                if widgets::checkbox(ui, &mut kept, &column).changed() {
                                    self.tick(key, &standing, kept);
                                }
                                match &standing {
                                    Standing::Ruled(rule) | Standing::KeptAgainst(rule) => {
                                        ui.weak(rule.to_string());
                                    }
                                    Standing::Unticked => {
                                        ui.weak("unticked");
                                    }
                                    Standing::Kept => {
                                        for kind in &kinds {
                                            ui.weak(kind_word(*kind));
                                        }
                                    }
                                }
                            });
                        }
                    });
            }
        });
        action
    }

    /// Records a tick: a rule's column ticked is kept this time; a column unticked by hand is
    /// left out this time; ticking either back forgets the choice.
    fn tick(&mut self, key: (String, String), standing: &Standing, kept: bool) {
        match (standing, kept) {
            (Standing::Ruled(_), true) => {
                self.choices.insert(key, Choice::Keep);
            }
            (Standing::KeptAgainst(_) | Standing::Unticked, _) => {
                self.choices.remove(&key);
            }
            (Standing::Kept, false) => {
                self.choices.insert(key, Choice::LeaveOut);
            }
            _ => {}
        }
    }

    fn options_and_buttons(
        &mut self,
        ui: &mut Ui,
        scope: &Scope,
        generated: &Generated,
    ) -> Option<GenerateAction> {
        let parts = &mut self.options.parts;
        ui.horizontal_wrapped(|ui| {
            ui.label("Parts:");
            widgets::checkbox(ui, &mut parts.constraints, "Constraints");
            widgets::checkbox(ui, &mut parts.indexes, "Indexes");
            widgets::checkbox(ui, &mut parts.comments, "Comments");
            widgets::checkbox(ui, &mut parts.partitioning, "Partitioning");
            widgets::checkbox(ui, &mut parts.storage, "Storage options");
            widgets::checkbox(ui, &mut parts.sequences, "Sequences the columns use");
            widgets::checkbox(ui, &mut parts.drop_first, "DROP first");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Style:");
            let mut qualified = self.options.naming != Naming::Bare;
            if widgets::checkbox(ui, &mut qualified, "Schema-qualified names").changed() {
                self.options.naming = if qualified {
                    Naming::Qualified
                } else {
                    Naming::Bare
                };
            }
            let has = has_if_not_exists(scope.dialect);
            ui.add_enabled_ui(has, |ui| {
                widgets::checkbox(ui, &mut self.options.if_not_exists, "IF NOT EXISTS")
            })
            .response
            .on_disabled_hover_text("SQL Server has no CREATE TABLE \u{2026} IF NOT EXISTS");
            if !has {
                self.options.if_not_exists = false;
            }
        });
        self.left_out(ui, generated);
        let remembered: Vec<String> = self
            .choices
            .iter()
            .filter(|(_, choice)| **choice == Choice::LeaveOut)
            .map(|((table, column), _)| format!("{table}.{column}"))
            .collect();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let empty = generated.text.is_empty();
            if ui.add_enabled(!empty, egui::Button::new("Copy")).clicked() {
                ui.ctx().copy_text(generated.text.clone());
            }
            if form::primary_button(ui, "Open in console", !empty)
                .on_hover_text("Put it in a new console, where it runs only when you run it")
                .clicked()
            {
                return Some(GenerateAction::OpenInConsole {
                    data_source: self.data_source,
                    text: generated.text.clone(),
                });
            }
            if ui
                .add_enabled(!empty, egui::Button::new("Save\u{2026}"))
                .clicked()
            {
                return Some(GenerateAction::Save {
                    text: generated.text.clone(),
                    file_name: format!("{}-{}.sql", self.title, today()),
                });
            }
            let remember = ui
                .add_enabled(
                    !remembered.is_empty(),
                    egui::Button::new("Remember these columns"),
                )
                .on_hover_text("Leave out the columns unticked here every time, as rules")
                .on_disabled_hover_text("Untick a column to leave it out every time");
            remember.clicked().then(|| GenerateAction::Remember {
                data_source: self.data_source,
                patterns: remembered.clone(),
            })
        })
        .inner
    }

    /// What went with the columns, and what stayed against a rule, warnings first in colour.
    fn left_out(&mut self, ui: &mut Ui, generated: &Generated) {
        let followers: Vec<_> = generated
            .left_out
            .iter()
            .filter(|item| !matches!(item, dbrover_sql::generate::LeftOut::Column { .. }))
            .collect();
        if followers.is_empty() {
            return;
        }
        let warning = ui.visuals().warn_fg_color;
        ui.horizontal(|ui| {
            ui.label(format!(
                "Left out with the columns, or kept: {}",
                followers.len()
            ));
            let label = if self.show_left_out { "Hide" } else { "Show" };
            if ui.small_button(label).clicked() {
                self.show_left_out = !self.show_left_out;
            }
        });
        if self.show_left_out {
            ScrollArea::vertical()
                .id_salt("left_out")
                .max_height(120.0)
                .show(ui, |ui| {
                    for item in followers {
                        let text = RichText::new(item.to_string());
                        if item.is_warning() {
                            ui.label(text.color(warning));
                        } else {
                            ui.label(text);
                        }
                    }
                });
        }
    }

    /// The text, coloured as a console colours it, selectable but not editable.
    fn preview(&self, ui: &mut Ui, text: &str) {
        let marks = Marks::default();
        let mut layouter = highlight::layouter(&self.language, &marks);
        ScrollArea::both()
            .id_salt("preview")
            .auto_shrink(false)
            .show(ui, |ui| {
                if text.is_empty() {
                    ui.weak("Nothing to write: every column is left out.");
                    return;
                }
                ui.add(
                    TextEdit::multiline(&mut &*text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .layouter(&mut layouter),
                );
            });
    }
}

/// How many of the scope's columns each rule leaves out, by the rule's description.
fn rule_counts(scope: &Scope, rules: &DdlRules) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for table in &scope.tables {
        let name = &table.name().name;
        for column in table.columns(scope.dialect) {
            let kinds: BTreeSet<_> = table
                .details()
                .iter()
                .find(|detail| detail.name == column)
                .map(|detail| detail.kinds.clone())
                .unwrap_or_default();
            if let Some(rule) = rules.leaves_out(name, &column, &kinds) {
                *counts.entry(rule.to_string()).or_default() += 1;
            }
        }
    }
    counts.into_iter().collect()
}

fn kind_word(kind: dbrover_core::ColumnKind) -> &'static str {
    match kind {
        dbrover_core::ColumnKind::Hidden => "hidden",
        dbrover_core::ColumnKind::System => "system",
        dbrover_core::ColumnKind::Computed => "computed",
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Today's date, `2026-11-30`, for a saved file's name.
fn today() -> String {
    jiff::Zoned::now().date().to_string()
}
