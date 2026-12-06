//! What MCP clients may do, edited in two places from the same controls: the defaults on
//! Settings › MCP, and a project's own choices on its page. Both save every change at once,
//! as the rest of the Settings tab does. A limit is picked from a menu rather than typed, so
//! nothing is saved half typed; the one field, the schema list, is saved when it loses focus.

use std::num::{NonZeroU32, NonZeroU64};

use dbrover_store::{McpOverrides, McpPermissions, SchemaScope, StatementTimeout};
use egui::{ComboBox, TextEdit, Ui, WidgetType};

use crate::form::{self, Segment};
use crate::widgets;

/// Something MCP clients may or may not do, one switch each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Read,
    Write,
    Schema,
    Admin,
    Reports,
    Activity,
}

impl Permission {
    pub const ALL: [Self; 6] = [
        Self::Read,
        Self::Write,
        Self::Schema,
        Self::Admin,
        Self::Reports,
        Self::Activity,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Write => "Write",
            Self::Schema => "Schema",
            Self::Admin => "Admin",
            Self::Reports => "Run reports",
            Self::Activity => "Server activity",
        }
    }

    /// What it allows, as the plan's table puts it (`docs/mcp-server.md`).
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Read => "Browse the catalog, SELECT, EXPLAIN, SHOW",
            Self::Write => "INSERT, UPDATE, DELETE, MERGE, TRUNCATE",
            Self::Schema => "CREATE, ALTER, DROP, COMMENT ON and other DDL",
            Self::Admin => "Grants, roles, databases, settings, files, sessions, procedures",
            Self::Reports => "Run the reports whose data sources are all in the project",
            Self::Activity => {
                "List the server's sessions and their statements; with Admin, stop them"
            }
        }
    }

    pub fn allowed(self, permissions: &McpPermissions) -> bool {
        match self {
            Self::Read => permissions.read,
            Self::Write => permissions.write,
            Self::Schema => permissions.schema,
            Self::Admin => permissions.admin,
            Self::Reports => permissions.reports,
            Self::Activity => permissions.activity,
        }
    }

    pub fn allowed_mut(self, permissions: &mut McpPermissions) -> &mut bool {
        match self {
            Self::Read => &mut permissions.read,
            Self::Write => &mut permissions.write,
            Self::Schema => &mut permissions.schema,
            Self::Admin => &mut permissions.admin,
            Self::Reports => &mut permissions.reports,
            Self::Activity => &mut permissions.activity,
        }
    }

    /// The project's own choice, or `None` for the default.
    pub fn overridden_mut(self, overrides: &mut McpOverrides) -> &mut Option<bool> {
        match self {
            Self::Read => &mut overrides.read,
            Self::Write => &mut overrides.write,
            Self::Schema => &mut overrides.schema,
            Self::Admin => &mut overrides.admin,
            Self::Reports => &mut overrides.reports,
            Self::Activity => &mut overrides.activity,
        }
    }
}

/// What each limit does, under its title on both pages.
pub const ROW_LIMIT_MEANING: &str =
    "The most rows one call returns; the reply says when there were more.";
pub const TIMEOUT_MEANING: &str = "How long one statement may run before it is cancelled.";
pub const SCHEMAS_MEANING: &str = "The schemas the catalog tools show and statements may name.";

/// The row limits offered, from a glance at a table to the most a client may ask for. The
/// default, 500, is among them; a limit set by hand in `projects.toml` shows as it is.
const ROW_LIMITS: [(u32, &str); 6] = [
    (100, "100 rows"),
    (500, "500 rows"),
    (1_000, "1,000 rows"),
    (5_000, "5,000 rows"),
    (10_000, "10,000 rows"),
    (100_000, "100,000 rows"),
];

/// The statement timeouts offered, in seconds: the default, 30, and up to an hour, enough
/// for any real call and low enough that a mistake doesn't turn the limit off.
const TIMEOUTS: [(u64, &str); 7] = [
    (5, "5 s"),
    (10, "10 s"),
    (30, "30 s"),
    (60, "1 min"),
    (300, "5 min"),
    (900, "15 min"),
    (3_600, "1 hour"),
];

/// A menu of row limits. Returns whether the choice changed.
pub fn row_limit(ui: &mut Ui, id_salt: &str, limit: &mut NonZeroU32) -> bool {
    let label = |rows: NonZeroU32| {
        ROW_LIMITS
            .iter()
            .find(|(choice, _)| *choice == rows.get())
            .map_or_else(|| format!("{rows} rows"), |(_, label)| (*label).to_owned())
    };
    let before = *limit;
    ComboBox::from_id_salt(("mcp_row_limit", id_salt))
        .selected_text(label(*limit))
        .show_ui(ui, |ui| {
            for (rows, text) in ROW_LIMITS {
                if let Some(rows) = NonZeroU32::new(rows) {
                    ui.selectable_value(limit, rows, text);
                }
            }
        });
    *limit != before
}

/// A menu of statement timeouts. Returns whether the choice changed.
pub fn statement_timeout(ui: &mut Ui, id_salt: &str, timeout: &mut StatementTimeout) -> bool {
    let seconds = timeout.duration().as_secs();
    let label = TIMEOUTS
        .iter()
        .find(|(choice, _)| *choice == seconds)
        .map_or_else(|| timeout.to_string(), |(_, label)| (*label).to_owned());
    let mut chosen = seconds;
    ComboBox::from_id_salt(("mcp_statement_timeout", id_salt))
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (choice, text) in TIMEOUTS {
                ui.selectable_value(&mut chosen, choice, text);
            }
        });
    match NonZeroU64::new(chosen).filter(|_| chosen != seconds) {
        Some(chosen) => {
            *timeout = StatementTimeout::from_secs(chosen);
            true
        }
        None => false,
    }
}

/// The schema allow-list as typed: all schemas, or a comma-separated list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemasField {
    only: bool,
    text: String,
}

impl SchemasField {
    pub fn new(scope: &SchemaScope) -> Self {
        match scope {
            SchemaScope::All => Self {
                only: false,
                text: String::new(),
            },
            SchemaScope::Only(schemas) => Self {
                only: true,
                text: schemas.join(", "),
            },
        }
    }

    /// The scope typed, or `None` while "Only" names no schema.
    pub fn scope(&self) -> Option<SchemaScope> {
        if !self.only {
            return Some(SchemaScope::All);
        }
        let schemas: Vec<String> = self
            .text
            .split(',')
            .map(str::trim)
            .filter(|schema| !schema.is_empty())
            .map(str::to_owned)
            .collect();
        (!schemas.is_empty()).then_some(SchemaScope::Only(schemas))
    }

    /// Draws the choice and the list, for a card row's right-to-left layout. Returns the scope
    /// to save: once All or Only is picked, or once the list loses focus, and only when it
    /// names a schema.
    pub fn show(&mut self, ui: &mut Ui) -> Option<SchemaScope> {
        let field = ui.add_enabled(
            self.only,
            TextEdit::singleline(&mut self.text)
                .hint_text("public, analytics")
                .desired_width(SCHEMAS_FIELD_WIDTH),
        );
        let field = widgets::name(field, WidgetType::TextEdit, "Allowed schemas", self.only);
        let picked = form::segmented(
            ui,
            &mut self.only,
            &[
                Segment::new(false, "All"),
                Segment::new(true, "Only").hint("Only the schemas listed"),
            ],
        );
        (picked || field.lost_focus())
            .then(|| self.scope())
            .flatten()
    }
}

/// Wide enough for two or three schema names.
const SCHEMAS_FIELD_WIDTH: f32 = 180.0;

/// The scope in a few words, for a project's "Default" hint.
pub fn describe_schemas(scope: &SchemaScope) -> String {
    match scope {
        SchemaScope::All => "all".to_owned(),
        SchemaScope::Only(schemas) => schemas.join(", "),
    }
}

/// Settings › MCP: the defaults as the page shows them. A change is shown at once and sent to
/// be saved; until the engine answers, the page keeps showing it, so a second change made in
/// between builds on the first rather than on what the file held before.
pub struct McpDefaultsEditor {
    /// What `projects.toml` holds, to go back to when a save fails.
    saved: McpPermissions,
    shown: McpPermissions,
    /// Saves sent that the engine hasn't answered yet.
    in_flight: usize,
    schemas: SchemasField,
    error: Option<String>,
}

impl McpDefaultsEditor {
    pub fn new(saved: &McpPermissions) -> Self {
        Self {
            saved: saved.clone(),
            shown: saved.clone(),
            in_flight: 0,
            schemas: SchemasField::new(&saved.schemas),
            error: None,
        }
    }

    pub fn shown(&self) -> &McpPermissions {
        &self.shown
    }

    pub fn schemas(&mut self) -> &mut SchemasField {
        &mut self.schemas
    }

    /// Why the last save failed, until the next one.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Takes in the defaults as the page's controls left them. Returns them to save when they
    /// differ from what the page showed.
    pub fn change(&mut self, defaults: McpPermissions) -> Option<McpPermissions> {
        if defaults == self.shown {
            return None;
        }
        self.shown = defaults.clone();
        self.in_flight += 1;
        self.error = None;
        Some(defaults)
    }

    /// Follows `projects.toml` as read, when another program changed it. A change still on
    /// its way stays shown.
    pub fn follow(&mut self, saved: &McpPermissions) {
        self.saved = saved.clone();
        if self.in_flight == 0 {
            self.show_saved();
        }
    }

    /// Takes in the engine's answer to a save.
    pub fn saved(&mut self, saved: &McpPermissions) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.follow(saved);
    }

    pub fn failed(&mut self, error: &str) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.error = Some(error.to_owned());
        if self.in_flight == 0 {
            self.show_saved();
        }
    }

    fn show_saved(&mut self) {
        // A list being typed stays, unless the saved list is a different one.
        if self.shown.schemas != self.saved.schemas {
            self.schemas = SchemasField::new(&self.saved.schemas);
        }
        self.shown = self.saved.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_typed_schema_list() {
        let mut field = SchemasField::new(&SchemaScope::All);
        assert_eq!(field.scope(), Some(SchemaScope::All));

        field.only = true;
        assert_eq!(field.scope(), None, "Only, with nothing named");
        field.text = " public, ,Reporting ".to_owned();
        assert_eq!(
            field.scope(),
            Some(SchemaScope::Only(vec![
                "public".to_owned(),
                "Reporting".to_owned()
            ]))
        );
        assert_eq!(
            SchemasField::new(&field.scope().unwrap()).text,
            "public, Reporting"
        );
    }

    #[test]
    fn keeps_showing_a_change_until_the_engine_answers_it() {
        let saved = McpPermissions::default();
        let mut editor = McpDefaultsEditor::new(&saved);
        let write = McpPermissions {
            write: true,
            ..saved.clone()
        };
        assert_eq!(editor.change(saved.clone()), None, "nothing changed");
        assert_eq!(editor.change(write.clone()), Some(write.clone()));
        let schema = McpPermissions {
            schema: true,
            ..write.clone()
        };
        assert_eq!(editor.change(schema.clone()), Some(schema.clone()));

        // The file is read again before either save is answered.
        editor.follow(&saved);
        assert_eq!(
            editor.shown(),
            &schema,
            "the changes on their way stay shown"
        );
        editor.saved(&write);
        assert_eq!(
            editor.shown(),
            &schema,
            "the second save is still on its way"
        );
        editor.saved(&schema);
        assert_eq!(editor.shown(), &schema);
    }

    #[test]
    fn shows_the_saved_defaults_again_when_a_save_fails() {
        let saved = McpPermissions::default();
        let mut editor = McpDefaultsEditor::new(&saved);
        let only = McpPermissions {
            schemas: SchemaScope::Only(vec!["public".to_owned()]),
            ..saved.clone()
        };
        editor.change(only);
        editor.failed("projects.toml is read-only");
        assert_eq!(editor.shown(), &saved);
        assert_eq!(editor.error(), Some("projects.toml is read-only"));
        assert_eq!(editor.schemas().scope(), Some(SchemaScope::All));
    }
}
