//! Asks before connecting with settings the user hasn't accepted on this computer: a data source
//! whose settings changed outside DbRover (a `git pull`, a synced folder), or a new one that
//! would be sent a secret DbRover already has. Opened by [`Event::SettingsNotAccepted`];
//! connecting records them in `accepted_settings.toml`.

use dbrover_core::{ConnectionConfig, DataSource, DataSourceId, DestinationChange};
use dbrover_engine::{Event, SettingsToReview};
use egui::{Grid, Id, Label, RichText};

use crate::dialog::{self, DialogSize};
use crate::form;
use crate::icons;
use crate::theme::Palette;

/// What a table's cell shows for a setting that wasn't there, or no longer is.
const NOT_SET: &str = "\u{2014}";

/// How wide a column gets before its text wraps: half of what the dialog's 560 points leave
/// beside the longest setting's name, so the name and both texts fit side by side.
const MAX_COLUMN_WIDTH: f32 = 200.0;

pub enum SettingsPromptAction {
    /// Accept these settings, then connect again.
    Accept(Box<ConnectionConfig>),
    Cancel,
}

pub struct SettingsPrompt {
    data_source: DataSourceId,
    name: String,
    /// The settings shown, which accepting accepts even if the file changes meanwhile.
    config: Box<ConnectionConfig>,
    kind: Kind,
    changes: Vec<DestinationChange>,
    accepting: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Changed,
    New,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Changed => "Connect with the changed settings?",
            Self::New => "Connect to this new data source?",
        }
    }

    fn explanation(self) -> &'static str {
        match self {
            Self::Changed => {
                "These settings changed outside DbRover since you last accepted them on this \
                 computer. Nothing has been sent yet. Connecting uses the new ones, and sends the \
                 data source's password or sign-in there:"
            }
            Self::New => {
                "You haven't connected to this data source from this computer. Nothing has been \
                 sent yet. Connecting sends it a password DbRover has saved, your cloud account's \
                 token, or the values of the environment variables below:"
            }
        }
    }
}

impl SettingsPrompt {
    pub fn new(data_source: &DataSource, review: SettingsToReview) -> Self {
        let SettingsToReview { config, accepted } = review;
        let before = accepted.as_ref().and_then(ConnectionConfig::destination);
        let changes = config
            .destination()
            .map(|now| now.changes_since(before.as_ref()))
            .unwrap_or_default();
        Self {
            data_source: data_source.id,
            name: data_source.name.clone(),
            config: Box::new(config),
            kind: if accepted.is_some() {
                Kind::Changed
            } else {
                Kind::New
            },
            changes,
            accepting: false,
        }
    }

    pub fn data_source(&self) -> DataSourceId {
        self.data_source
    }

    /// Whether `event` says the settings are now accepted, meaning the prompt is done.
    pub fn apply(&self, event: &Event) -> bool {
        matches!(event, Event::SettingsAccepted(id) if *id == self.data_source)
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<SettingsPromptAction> {
        let id = Id::new("settings_prompt");
        let modal = dialog::modal(ctx, id, DialogSize::Wide).show(ctx, |ui| self.contents(ui));
        if modal.should_close() {
            return Some(SettingsPromptAction::Cancel);
        }
        modal.inner
    }

    fn contents(&mut self, ui: &mut egui::Ui) -> Option<SettingsPromptAction> {
        form::Header::new(icons::WARNING, self.kind.title())
            .subtitle(&self.name)
            .show(ui);
        ui.label(self.kind.explanation());
        ui.add_space(ui.spacing().item_spacing.y);
        self.settings(ui);
        let (connect, cancel) = form::footer(ui, |ui| {
            let connect = form::primary_button(ui, "Connect", !self.accepting).clicked();
            (connect, ui.button("Cancel").clicked())
        });
        if cancel {
            return Some(SettingsPromptAction::Cancel);
        }
        if connect && !self.accepting {
            self.accepting = true;
            return Some(SettingsPromptAction::Accept(self.config.clone()));
        }
        None
    }

    fn settings(&self, ui: &mut egui::Ui) {
        let columns: &[&str] = match self.kind {
            Kind::Changed => &["", "Before", "Now"],
            Kind::New => &["", "Setting"],
        };
        let weak = Palette::for_visuals(ui.visuals()).text_weak;
        Grid::new("settings_prompt_changes")
            .num_columns(columns.len())
            .max_col_width(MAX_COLUMN_WIDTH)
            .show(ui, |ui| {
                for heading in columns {
                    ui.label(RichText::new(*heading).small().color(weak));
                }
                ui.end_row();
                for change in &self.changes {
                    ui.label(change.part.label());
                    if self.kind == Kind::Changed {
                        setting(ui, change.before.as_deref());
                    }
                    setting(ui, change.now.as_deref());
                    ui.end_row();
                }
            });
    }
}

/// One setting's text, wrapped rather than cut, so nothing in it is hidden.
fn setting(ui: &mut egui::Ui, text: Option<&str>) {
    ui.add(Label::new(RichText::new(text.unwrap_or(NOT_SET)).monospace()).wrap());
}
