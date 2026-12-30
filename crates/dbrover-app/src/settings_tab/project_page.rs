//! Settings › a project: whether MCP clients may use it, and what they may do there, each
//! choice either the project's own or the default it starts from. Every change is saved at
//! once, as on the other pages; see `mcp_settings` for why that is safe for the limits.

use std::collections::BTreeMap;

use dbrover_core::{DataSource, ProjectId, SafetyLevel};
use dbrover_engine::Event;
use dbrover_engine::read_only::McpServing;
use dbrover_engine::read_write;
use dbrover_store::{McpOverrides, McpPermissions, Project};
use egui::{Align, Label, Layout, RichText, Ui, WidgetType, vec2};

use super::{SettingsAction, search};
use crate::form::{self, Rows};
use crate::mcp_settings::{self, Permission, SchemasField};
use crate::theme::Palette;
use crate::{icons, widgets};

/// The column at the right of each row that says "Default" or offers Reset, wide enough for
/// either word, so the controls beside it line up.
const DEFAULT_COLUMN_WIDTH: f32 = 60.0;

/// What a project's page edits: the two things `Command::SaveProjectMcp` saves.
#[derive(Debug, Clone, PartialEq, Eq)]
struct McpChoice {
    enabled: bool,
    overrides: McpOverrides,
}

impl McpChoice {
    fn of(project: &Project) -> Self {
        Self {
            enabled: project.mcp_enabled,
            overrides: project.mcp.clone(),
        }
    }
}

/// A project's page as shown. A change is shown at once and sent to be saved; until the
/// engine answers, the page keeps showing it, so a second change builds on the first.
#[derive(Debug)]
struct ProjectEditor {
    shown: McpChoice,
    /// Saves sent that the engine hasn't answered yet.
    in_flight: usize,
    schemas: SchemasField,
    error: Option<String>,
}

impl ProjectEditor {
    fn new(project: &Project, defaults: &McpPermissions) -> Self {
        Self {
            shown: McpChoice::of(project),
            in_flight: 0,
            schemas: SchemasField::new(&schemas_of(&project.mcp, defaults)),
            error: None,
        }
    }

    /// Follows the project as the app knows it, once no save is on its way: after a save, a
    /// failed one, or another program's change to `projects.toml`.
    fn follow(&mut self, project: &Project, defaults: &McpPermissions) {
        let on_disk = McpChoice::of(project);
        if self.in_flight > 0 || self.shown == on_disk {
            return;
        }
        // A list being typed stays, unless the saved list is a different one.
        let schemas = schemas_of(&on_disk.overrides, defaults);
        if schemas_of(&self.shown.overrides, defaults) != schemas {
            self.schemas = SchemasField::new(&schemas);
        }
        self.shown = on_disk;
    }

    /// Takes in the choice as the page's controls left it. Returns it to save when it differs
    /// from what the page showed.
    fn change(&mut self, choice: McpChoice) -> Option<McpChoice> {
        if choice == self.shown {
            return None;
        }
        self.shown = choice.clone();
        self.in_flight += 1;
        self.error = None;
        Some(choice)
    }
}

/// The schemas a project allows: its own, or the default.
fn schemas_of(overrides: &McpOverrides, defaults: &McpPermissions) -> dbrover_store::SchemaScope {
    overrides
        .schemas
        .clone()
        .unwrap_or_else(|| defaults.schemas.clone())
}

/// Every project's page, by id, kept while the tab shows other pages or is closed.
#[derive(Debug, Default)]
pub struct ProjectEditors {
    editors: BTreeMap<ProjectId, ProjectEditor>,
}

impl ProjectEditors {
    /// Takes in a save's result.
    pub fn apply(&mut self, event: &Event) {
        let (id, error) = match event {
            Event::ProjectSaved(project) => (project.id, None),
            Event::ProjectSaveFailed { id, error } => (*id, Some(error)),
            _ => return,
        };
        if let Some(editor) = self.editors.get_mut(&id) {
            // A rename is saved the same way, with no save of the page's on its way.
            editor.in_flight = editor.in_flight.saturating_sub(1);
            if let Some(error) = error {
                editor.error = Some(error.clone());
            }
        }
    }
}

/// What a project's page needs of the app: the project, the defaults it starts from, and its
/// data sources, which the warnings name.
pub struct ProjectView<'a> {
    pub project: &'a Project,
    pub defaults: &'a McpPermissions,
    /// What the project allows that MCP clients can't do until the user agrees.
    pub held_back: &'a [&'static str],
    pub members: Vec<&'a DataSource>,
}

/// The line under the page's title.
pub const SUMMARY: &str = "Whether MCP clients may use this project, and what they may do there.";

/// Whether a search finds `project`: by its name and slug, and by the words of its page.
pub fn matches(project: &Project, query: &str) -> bool {
    let haystack = format!(
        "{} {} project mcp clients allow read write schema admin reports activity sessions row limit \
         timeout schemas \
         permissions agent",
        project.name, project.slug
    )
    .to_lowercase();
    search::has_every_word(&haystack, query)
}

/// What the project allows MCP clients, in a few words, for a search result.
pub fn allows(project: &Project, defaults: &McpPermissions) -> String {
    if !project.mcp_enabled {
        return "MCP off".to_owned();
    }
    let permissions = project.mcp.apply_to(defaults);
    let allowed: Vec<&str> = [
        ("read", permissions.read),
        ("write", permissions.write),
        ("schema", permissions.schema),
        ("admin", permissions.admin),
        ("reports", permissions.reports),
        ("activity", permissions.activity),
    ]
    .into_iter()
    .filter_map(|(name, allowed)| allowed.then_some(name))
    .collect();
    if allowed.is_empty() {
        "MCP on, allowed nothing".to_owned()
    } else {
        format!("MCP: {}", allowed.join(", "))
    }
}

/// A search result: the project's name, what it allows under it, and Open, which this returns
/// whether was clicked.
pub fn found_row(rows: &mut Rows<'_>, project: &Project, defaults: &McpPermissions) -> bool {
    rows.row(&project.name, Some(&allows(project, defaults)), |ui| {
        ui.link("Open").clicked()
    })
}

impl ProjectEditors {
    /// Draws the project's page below its title.
    pub fn show(&mut self, ui: &mut Ui, view: &ProjectView<'_>, actions: &mut Vec<SettingsAction>) {
        let project = view.project;
        let defaults = view.defaults;
        let editor = self
            .editors
            .entry(project.id)
            .or_insert_with(|| ProjectEditor::new(project, defaults));
        editor.follow(project, defaults);
        if let Some(error) = &editor.error {
            let palette = Palette::for_visuals(ui.visuals());
            let error = format!("Could not save: {error}");
            widgets::status(ui, icons::X_CIRCLE, palette.error, &error);
            ui.add_space(8.0);
        }
        if !view.held_back.is_empty() && held_back_note(ui, view.held_back) {
            // Saving what the page shows is how the user agrees to it.
            editor.in_flight += 1;
            actions.push(SettingsAction::SaveProject {
                id: project.id,
                mcp_enabled: editor.shown.enabled,
                overrides: editor.shown.overrides.clone(),
            });
        }
        let mut choice = editor.shown.clone();
        form::section(ui, "MCP clients", |ui| {
            form::card(ui, |rows| {
                clients(rows, project, &mut choice.enabled, actions)
            });
        });
        let overrides = &mut choice.overrides;
        ui.add_enabled_ui(choice.enabled, |ui| {
            form::section(ui, "What MCP clients may do", |ui| {
                form::card(ui, |rows| {
                    for permission in Permission::ALL {
                        permission_row(rows, permission, overrides, defaults);
                    }
                });
            });
            form::section(ui, "Limits", |ui| {
                form::card(ui, |rows| {
                    limit_rows(
                        rows,
                        project.slug.as_str(),
                        overrides,
                        defaults,
                        &mut editor.schemas,
                    );
                });
            });
        });
        if choice.enabled {
            warnings(ui, &choice.overrides.apply_to(defaults), &view.members);
        }
        if let Some(choice) = editor.change(choice) {
            actions.push(SettingsAction::SaveProject {
                id: project.id,
                mcp_enabled: choice.enabled,
                overrides: choice.overrides,
            });
        }
    }
}

/// Says what waits for the user to agree, and returns whether they chose Allow.
fn held_back_note(ui: &mut Ui, held_back: &[&'static str]) -> bool {
    let palette = Palette::for_visuals(ui.visuals());
    let text = format!(
        "projects.toml allows MCP clients more than you agreed to on this computer: {}. They \
         can't until you allow it here.",
        held_back.join(", ")
    );
    let allow = ui
        .horizontal_top(|ui| {
            ui.label(widgets::glyph(icons::WARNING).color(palette.warning));
            ui.vertical(|ui| {
                ui.add(Label::new(RichText::new(text).color(palette.warning)).wrap());
                ui.button("Allow").clicked()
            })
            .inner
        })
        .inner;
    ui.add_space(8.0);
    allow
}

/// A permission's switch, starting at the default.
fn permission_row(
    rows: &mut Rows<'_>,
    permission: Permission,
    overrides: &mut McpOverrides,
    defaults: &McpPermissions,
) {
    let title = permission.title();
    let default = permission.allowed(defaults);
    let value = permission.overridden_mut(overrides);
    rows.row(title, Some(permission.meaning()), |ui| {
        default_or_reset(ui, title, value, on_off(default));
        let mut allowed = value.unwrap_or(default);
        if form::toggle(ui, &mut allowed, title).changed() {
            *value = Some(allowed);
        }
    });
}

/// The row limit, the statement timeout and the schemas, each starting at the default.
fn limit_rows(
    rows: &mut Rows<'_>,
    slug: &str,
    overrides: &mut McpOverrides,
    defaults: &McpPermissions,
    schemas: &mut SchemasField,
) {
    let title = "Row limit";
    rows.row(title, Some(mcp_settings::ROW_LIMIT_MEANING), |ui| {
        let default = defaults.max_rows;
        default_or_reset(ui, title, &mut overrides.max_rows, default.to_string());
        let mut max_rows = overrides.max_rows.unwrap_or(default);
        if mcp_settings::row_limit(ui, slug, &mut max_rows) {
            overrides.max_rows = Some(max_rows);
        }
    });
    let title = "Statement timeout";
    rows.row(title, Some(mcp_settings::TIMEOUT_MEANING), |ui| {
        let default = defaults.statement_timeout;
        let value = &mut overrides.statement_timeout;
        default_or_reset(ui, title, value, default.to_string());
        let mut timeout = value.unwrap_or(default);
        if mcp_settings::statement_timeout(ui, slug, &mut timeout) {
            *value = Some(timeout);
        }
    });
    let title = "Schemas";
    rows.row(title, Some(mcp_settings::SCHEMAS_MEANING), |ui| {
        let default = &defaults.schemas;
        let described = mcp_settings::describe_schemas(default);
        if default_or_reset(ui, title, &mut overrides.schemas, described) {
            *schemas = SchemasField::new(default);
        }
        if let Some(scope) = schemas.show(ui) {
            overrides.schemas = Some(scope);
        }
    });
}

/// At a row's right: "Default" while the project takes the default, or Reset once it has a
/// choice of its own. Returns whether it was reset.
fn default_or_reset<T>(ui: &mut Ui, name: &str, value: &mut Option<T>, default: String) -> bool {
    let size = vec2(DEFAULT_COLUMN_WIDTH, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_width(DEFAULT_COLUMN_WIDTH);
        if value.is_none() {
            let palette = Palette::for_visuals(ui.visuals());
            ui.label(RichText::new("Default").small().color(palette.text_weak))
                .on_hover_text(format!("The default from Settings › MCP: {default}"));
            return false;
        }
        let reset = ui
            .link("Reset")
            .on_hover_text(format!("Back to the default: {default}"));
        let reset = widgets::name(reset, WidgetType::Button, &format!("Reset {name}"), true);
        if reset.clicked() {
            *value = None;
        }
        reset.clicked()
    })
    .inner
}

fn on_off(allowed: bool) -> String {
    if allowed { "on" } else { "off" }.to_owned()
}

/// The switch, the command an MCP client runs, and Copy MCP configuration.
fn clients(
    rows: &mut Rows<'_>,
    project: &Project,
    enabled: &mut bool,
    actions: &mut Vec<SettingsAction>,
) {
    let title = "Allow MCP clients to use this project";
    let command = format!(
        "An MCP client runs it as: dbrover mcp --project {}",
        project.slug
    );
    rows.row(title, Some(&command), |ui| {
        form::toggle(ui, enabled, title);
    });
    rows.row(
        "Copy MCP configuration",
        Some("The entry an MCP client's configuration needs to run DbRover for this project"),
        |ui| {
            if ui.button("Copy").clicked() {
                actions.push(SettingsAction::CopyMcpConfiguration(project.id));
            }
        },
    );
}

/// What the plan asks the settings to say plainly: beyond reading, only a dedicated login's
/// grants are airtight, a Read-only data source stays so whatever the project allows, and
/// some data sources aren't served at all yet.
fn warnings(ui: &mut Ui, permissions: &McpPermissions, members: &[&DataSource]) {
    let palette = &Palette::for_visuals(ui.visuals());
    let changes = permissions.write || permissions.schema || permissions.admin;
    let served = |data_source: &&&DataSource| McpServing::of(data_source) == McpServing::Served;
    let read_only = |data_source: &&&DataSource| data_source.safety == SafetyLevel::ReadOnly;
    // A Read-only data source is opened read-only for MCP clients too, so a shared login
    // risks nothing there.
    let changeable = |data_source: &&&DataSource| served(data_source) && !read_only(data_source);
    let without_login: Vec<&str> = members
        .iter()
        .filter(changeable)
        .filter(|data_source| {
            data_source.config.driver().uses_password() && data_source.mcp_login.is_none()
        })
        .map(|data_source| data_source.name.as_str())
        .collect();
    if changes && !without_login.is_empty() {
        let text = format!(
            "No MCP login on {}. Beyond reading, DbRover's own checks can be fooled (a function \
             can do anything), so only a dedicated login's grants are airtight. Set one in the \
             data source's settings.",
            without_login.join(", ")
        );
        // A plain status line doesn't wrap, and this one is long enough to widen the dialog.
        ui.horizontal_top(|ui| {
            ui.label(widgets::glyph(icons::WARNING).color(palette.warning));
            ui.add(Label::new(RichText::new(text).color(palette.warning)).wrap());
        });
    }
    // DuckDB files have no logins either, but the MCP server runs no changes on them.
    let without_logins = members.iter().filter(changeable).any(|data_source| {
        let driver = data_source.config.driver();
        !driver.uses_password() && read_write::mode(driver).is_some()
    });
    if changes && without_logins {
        ui.weak("SQLite files have no logins: for them, DbRover's own checks are all there is.");
    }
    let kept_read_only: Vec<&str> = members
        .iter()
        .filter(served)
        .filter(read_only)
        .map(|data_source| data_source.name.as_str())
        .collect();
    if changes && !kept_read_only.is_empty() {
        ui.weak(format!(
            "MCP clients can't change data sources that are Read-only in DbRover, whatever \
             this project allows: {}.",
            kept_read_only.join(", ")
        ));
    }
    let unserved = |serving: McpServing| -> Vec<&str> {
        members
            .iter()
            .filter(|data_source| McpServing::of(data_source) == serving)
            .map(|data_source| data_source.name.as_str())
            .collect()
    };
    let without_mcp_login = unserved(McpServing::NeedsMcpLogin);
    if !without_mcp_login.is_empty() {
        ui.weak(format!(
            "Not served to MCP clients until they have an MCP login, since their engine has no \
             read-only mode: {}.",
            without_mcp_login.join(", ")
        ));
    }
    let not_served = unserved(McpServing::NotServed);
    if !not_served.is_empty() {
        ui.weak(format!(
            "Not served to MCP clients, since their database can't be opened read-only (a \
             DuckDB database in memory): {}.",
            not_served.join(", ")
        ));
    }
}
