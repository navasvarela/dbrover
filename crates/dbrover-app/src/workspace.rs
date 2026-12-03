//! The dockable panel layout: which tabs exist, where they start, and what each one draws.

mod panes;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use dbrover_core::DataSource;
use dbrover_core::{DataSourceId, SourceColor};
use dbrover_engine::ConsoleId;
use dbrover_store::{
    ConsoleKey, CustomAction, DiagramKey, McpPermissions, Project, ReportName, Snippet,
};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Id, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{DockState, NodeIndex, TabStyle, TabViewer};
use serde::{Deserialize, Serialize};

use crate::command_runs::CommandRuns;
use dbrover_export::CustomFormat;
use dbrover_language::QueryLanguage;

use crate::activity_tab::{ActivityAction, ActivityTabs, ActivityView};
use crate::console::{
    self, CellMenuItems, ConsoleAction, ConsoleContext, LintOptions, QueryConsole,
    RecentCompletions, TreeCatalog,
};
use crate::consoles::SavedConsoles;
use crate::custom_actions::{SubjectKind, SubjectOn};
use crate::custom_files::CustomFiles;
use crate::definition_tab::{DefinitionAction, DefinitionId, DefinitionTabs};
use crate::diagram::{DiagramAction, Diagrams};
use crate::explorer::{self, ExplorerAction, ExplorerOptions};
use crate::folder_switch::FolderInUse;
use crate::fonts;
use crate::generate_tab::{GenerateAction, GenerateId, GenerateTabs, GenerateView};
use crate::history_tab::{HistoryAction, HistoryTabs};
use crate::icons::{self, Icon, Role};
use crate::keymap::Keymap;
use crate::log_console::LogConsole;
use crate::mcp_settings::McpDefaultsEditor;
use crate::query_folders::QueryFolders;
use crate::reports::{self, ReportAction, ReportView, Reports};
use crate::schema_compare::{Candidate, CompareAction, CompareId, SchemaCompares};
use crate::search_tab::{SearchAction, SearchTabs, SearchView};
use crate::settings::AppSettings;
use crate::settings_tab::{SettingsAction, SettingsTab, SettingsView};
use crate::state::DataSources;
use crate::theme::{self, Palette};
use crate::welcome;

pub use panes::{
    PaneNumber, SplitDirection, focus_pane, has_focused_pane, move_to_next_pane, pane_count, split,
};
use panes::{focused_pane, panes};

/// Tab titles are a little smaller than body text, like an IDE's.
const TAB_TITLE_SIZE: f32 = 12.5;
/// The band in a console's data source colour along the top of the console.
const SOURCE_BAND_HEIGHT: f32 = 2.0;

/// Share of the window's width for the explorer, a full-height column on the left. The rest
/// is the main area, where consoles run, with the log console underneath.
///
/// egui_dock's split `fraction` is the share of the first (left or top) node, whatever its
/// docs say about "the old node".
const EXPLORER_SHARE: f32 = 0.2;
/// Share of the main area's height for the consoles; the log console gets the rest.
const CONSOLES_SHARE_OF_MAIN_AREA: f32 = 0.75;

/// Every kind of tab the dock can hold.
///
/// Saved with the layout in eframe's storage. A saved layout that names a variant which no
/// longer exists fails to load, and the app falls back to [`default_layout`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    Explorer,
    Welcome,
    LogConsole,
    /// A console, by its file. Restored at start-up once the engine has read the console
    /// files; see [`restore_consoles`].
    QueryConsole(ConsoleKey),
    /// View › Settings…, beside the consoles.
    Settings,
    /// An ER diagram, by its file.
    Diagram(DiagramKey),
    /// A report, by its file in `reports/`.
    Report(ReportName),
    /// A data source's query history. Restored at start-up once the data sources are read;
    /// see [`restore_history`].
    History(DataSourceId),
    /// A catalog object's definition. Not restored; see [`forget_transient_tabs`].
    Definition(DefinitionId),
    /// Two schemas compared (W13). Not restored; see [`forget_transient_tabs`].
    SchemaCompare(CompareId),
    /// A data source's Server activity (W15). Not restored, which would connect at start-up
    /// to every server whose tab was open; see [`forget_transient_tabs`].
    Activity(DataSourceId),
    /// A data source's Search data (W16). Not restored, as an activity tab isn't; see
    /// [`forget_transient_tabs`].
    DataSearch(DataSourceId),
    /// Generate DDL… on a table or schema (W20). Not restored, as a definition tab isn't; see
    /// [`forget_transient_tabs`].
    GenerateDdl(GenerateId),
}

/// The consoles whose tabs the layout holds, so they can be reopened at start-up.
pub fn console_tabs(layout: &DockState<Tab>) -> Vec<ConsoleKey> {
    layout
        .iter_all_tabs()
        .filter_map(|(_, tab)| match tab {
            Tab::QueryConsole(key) => Some(key.clone()),
            _ => None,
        })
        .collect()
}

/// Drops the console tabs `reopen` can't reopen (their file or data source is gone), so a
/// restored layout never shows an empty tab.
pub fn restore_consoles(layout: &mut DockState<Tab>, mut reopen: impl FnMut(&ConsoleKey) -> bool) {
    for key in console_tabs(layout) {
        if !reopen(&key) {
            close_console_tab(layout, &key);
        }
    }
}

pub fn close_console_tab(layout: &mut DockState<Tab>, key: &ConsoleKey) {
    if let Some(path) = layout.find_tab(&Tab::QueryConsole(key.clone())) {
        layout.remove_tab(path);
    }
}

/// Adds a console tab next to the other consoles (or the Welcome tab), and makes it the
/// active tab and its area the focused one.
pub fn open_console_tab(layout: &mut DockState<Tab>, key: ConsoleKey) {
    open_in_main_area(layout, Tab::QueryConsole(key));
}

/// Makes the console's tab the active tab and its area the focused one, if the tab exists.
pub fn focus_console_tab(layout: &mut DockState<Tab>, key: &ConsoleKey) {
    focus_tab(layout, &Tab::QueryConsole(key.clone()));
}

/// Brings a diagram's tab to the front, opening it next to the consoles if it isn't open.
pub fn open_diagram_tab(layout: &mut DockState<Tab>, key: DiagramKey) {
    let tab = Tab::Diagram(key);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

pub fn close_diagram_tab(layout: &mut DockState<Tab>, key: &DiagramKey) {
    if let Some(path) = layout.find_tab(&Tab::Diagram(key.clone())) {
        layout.remove_tab(path);
    }
}

/// Drops the diagram tabs `reopen` can't reopen (their file or data source is gone), so a
/// restored layout never shows an empty tab.
pub fn restore_diagrams(layout: &mut DockState<Tab>, mut reopen: impl FnMut(&DiagramKey) -> bool) {
    let keys: Vec<DiagramKey> = layout
        .iter_all_tabs()
        .filter_map(|(_, tab)| match tab {
            Tab::Diagram(key) => Some(key.clone()),
            _ => None,
        })
        .collect();
    for key in keys {
        if !reopen(&key) {
            close_diagram_tab(layout, &key);
        }
    }
}

/// Brings a data source's history tab to the front, opening it next to the consoles if it
/// isn't open.
pub fn open_history_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    let tab = Tab::History(data_source);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

pub fn close_history_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    if let Some(path) = layout.find_tab(&Tab::History(data_source)) {
        layout.remove_tab(path);
    }
}

/// Drops the history tabs `reopen` can't reopen (their data source is gone), so a restored
/// layout never shows an empty tab.
pub fn restore_history(layout: &mut DockState<Tab>, mut reopen: impl FnMut(DataSourceId) -> bool) {
    let data_sources: Vec<DataSourceId> = layout
        .iter_all_tabs()
        .filter_map(|(_, tab)| match tab {
            Tab::History(data_source) => Some(*data_source),
            _ => None,
        })
        .collect();
    for data_source in data_sources {
        if !reopen(data_source) {
            close_history_tab(layout, data_source);
        }
    }
}

/// Brings a definition's tab to the front, opening it next to the consoles if it isn't open.
pub fn open_definition_tab(layout: &mut DockState<Tab>, id: DefinitionId) {
    let tab = Tab::Definition(id);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

/// Brings a Generate DDL tab to the front, opening it next to the consoles if it isn't open.
pub fn open_generate_tab(layout: &mut DockState<Tab>, id: GenerateId) {
    let tab = Tab::GenerateDdl(id);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

pub fn close_generate_tab(layout: &mut DockState<Tab>, id: GenerateId) {
    if let Some(path) = layout.find_tab(&Tab::GenerateDdl(id)) {
        layout.remove_tab(path);
    }
}

pub fn close_definition_tab(layout: &mut DockState<Tab>, id: DefinitionId) {
    if let Some(path) = layout.find_tab(&Tab::Definition(id)) {
        layout.remove_tab(path);
    }
}

/// Drops a saved layout's definition, compare and activity tabs: the first two's keys mean
/// nothing to this run, and an activity tab would connect at start-up.
pub fn forget_transient_tabs(layout: &mut DockState<Tab>) {
    let transient: Vec<Tab> = layout
        .iter_all_tabs()
        .filter(|(_, tab)| {
            matches!(
                tab,
                Tab::Definition(_)
                    | Tab::SchemaCompare(_)
                    | Tab::Activity(_)
                    | Tab::DataSearch(_)
                    | Tab::GenerateDdl(_)
            )
        })
        .map(|(_, tab)| tab.clone())
        .collect();
    for tab in transient {
        if let Some(path) = layout.find_tab(&tab) {
            layout.remove_tab(path);
        }
    }
}

/// Brings a data source's activity tab to the front, opening it next to the consoles if it
/// isn't open.
pub fn open_activity_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    let tab = Tab::Activity(data_source);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

pub fn close_activity_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    if let Some(path) = layout.find_tab(&Tab::Activity(data_source)) {
        layout.remove_tab(path);
    }
}

/// Brings a data source's search tab to the front, opening it next to the consoles if it
/// isn't open.
pub fn open_search_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    let tab = Tab::DataSearch(data_source);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

pub fn close_search_tab(layout: &mut DockState<Tab>, data_source: DataSourceId) {
    if let Some(path) = layout.find_tab(&Tab::DataSearch(data_source)) {
        layout.remove_tab(path);
    }
}

/// Brings a compare tab to the front, opening it next to the consoles if it isn't open.
pub fn open_compare_tab(layout: &mut DockState<Tab>, id: CompareId) {
    let tab = Tab::SchemaCompare(id);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

/// Opens a report's tab beside the consoles, or brings it to the front.
pub fn open_report_tab(layout: &mut DockState<Tab>, name: ReportName) {
    let tab = Tab::Report(name);
    if !focus_tab(layout, &tab) {
        open_in_main_area(layout, tab);
    }
}

/// Closes the report's tab, if it is open.
pub fn close_report_tab(layout: &mut DockState<Tab>, name: &ReportName) {
    if let Some(path) = layout.find_tab(&Tab::Report(name.clone())) {
        layout.remove_tab(path);
    }
}

/// Points the tab of the report `from`, if one is open, at `to`, its new name, where it is.
pub fn rename_report_tab(layout: &mut DockState<Tab>, from: &ReportName, to: &ReportName) {
    for (_, tab) in layout.iter_all_tabs_mut() {
        if matches!(tab, Tab::Report(name) if name == from) {
            *tab = Tab::Report(to.clone());
        }
    }
}

/// Brings the Settings tab to the front, opening it beside the consoles the first time, as an
/// editor opens its settings.
pub fn open_settings_tab(layout: &mut DockState<Tab>) {
    if !focus_tab(layout, &Tab::Settings) {
        open_in_main_area(layout, Tab::Settings);
    }
}

/// Whether `tab` belongs in the main area, beside the consoles, rather than in the explorer's
/// column or under the consoles with the log.
fn is_main_area_tab(tab: &Tab) -> bool {
    match tab {
        Tab::QueryConsole(_)
        | Tab::Welcome
        | Tab::Settings
        | Tab::Diagram(_)
        | Tab::Report(_)
        | Tab::History(_)
        | Tab::Definition(_)
        | Tab::SchemaCompare(_)
        | Tab::Activity(_)
        | Tab::DataSearch(_)
        | Tab::GenerateDdl(_) => true,
        Tab::Explorer | Tab::LogConsole => false,
    }
}

/// Adds `tab` to the focused pane of the main area, or its first pane while the focus is
/// elsewhere, and makes it the active tab and its pane the focused one.
fn open_in_main_area(layout: &mut DockState<Tab>, tab: Tab) {
    let pane = focused_pane(layout).or_else(|| panes(layout).first().copied());
    let tree = layout.main_surface_mut();
    match pane {
        Some(node) => tree[node].append_tab(tab.clone()),
        // The consoles' area was closed; give them a new one beside everything else, taking
        // what the main area would.
        None => {
            tree.split_right(NodeIndex::root(), EXPLORER_SHARE, vec![tab.clone()]);
        }
    }
    focus_tab(layout, &tab);
}

/// Makes `tab` the active tab and its area the focused one. Returns whether the tab exists.
fn focus_tab(layout: &mut DockState<Tab>, tab: &Tab) -> bool {
    let Some(path) = layout.find_tab(tab) else {
        return false;
    };
    // The tab was just found, so activating it can't fail.
    let _ = layout.set_active_tab(path);
    // Focused too, so menus acting on "the current console" act on this one.
    layout.set_focused_node_and_surface(path.node_path());
    true
}

pub fn default_layout() -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::Welcome]);
    let tree = dock.main_surface_mut();
    let [main_area, _explorer] =
        tree.split_left(NodeIndex::root(), EXPLORER_SHARE, vec![Tab::Explorer]);
    tree.split_below(
        main_area,
        CONSOLES_SHARE_OF_MAIN_AREA,
        vec![Tab::LogConsole],
    );
    dock
}

/// Draws the content of each tab.
pub struct Panels<'a> {
    pub palette: &'a Palette,
    pub log_console: &'a mut LogConsole,
    pub data_sources: &'a DataSources,
    pub projects: &'a [Project],
    pub saved_consoles: &'a SavedConsoles,
    pub explorer_options: &'a mut ExplorerOptions,
    /// From `actions.toml`, for the explorer's and the grid's menus.
    pub custom_actions: &'a [CustomAction],
    /// The formats from `exports.toml`, for Copy as.
    pub custom_formats: &'a [CustomFormat],
    /// From `snippets.toml`, for completion in the consoles.
    pub snippets: &'a [Snippet],
    /// What the user asked for in the explorer this frame, for the app to act on.
    pub explorer_actions: &'a mut Vec<ExplorerAction>,
    pub consoles: &'a mut BTreeMap<ConsoleKey, QueryConsole>,
    pub keymap: &'a Keymap,
    pub keymap_path: Option<&'a Path>,
    pub custom_files: &'a CustomFiles,
    pub command_runs: &'a CommandRuns,
    /// The MCP defaults as saved, which projects' settings start from.
    pub mcp_defaults_saved: &'a McpPermissions,
    pub lint: &'a LintOptions,
    pub recent_completions: &'a RecentCompletions,
    /// What the user asked of each console this frame.
    pub console_actions: &'a mut Vec<(ConsoleKey, ConsoleAction)>,
    /// Consoles whose tabs the user asked to close this frame. The tabs stay until the app
    /// closes them, which may first ask about rolling back an open transaction.
    pub close_requests: &'a mut Vec<ConsoleKey>,
    /// Report tabs asked to close with unsaved text, which the app asks about first.
    pub report_close_requests: &'a mut Vec<ReportName>,
    pub settings_tab: &'a mut SettingsTab,
    pub settings: &'a AppSettings,
    pub mcp_defaults: &'a mut McpDefaultsEditor,
    pub folder_in_use: Option<&'a FolderInUse>,
    /// What the user asked of the Settings tab this frame.
    pub settings_actions: &'a mut Vec<SettingsAction>,
    pub diagrams: &'a mut Diagrams,
    /// What the user asked of the diagram tabs this frame.
    pub diagram_actions: &'a mut Vec<DiagramAction>,
    pub reports: &'a mut Reports,
    pub query_folders: &'a QueryFolders,
    /// The saved data sources, which reports name.
    pub report_sources: &'a [DataSource],
    /// What the user asked of the report tabs this frame.
    pub report_actions: &'a mut Vec<ReportAction>,
    pub history: &'a mut HistoryTabs,
    /// What the user asked of the history tabs this frame, by their data source.
    pub history_actions: &'a mut Vec<(DataSourceId, HistoryAction)>,
    pub definitions: &'a mut DefinitionTabs,
    /// What the user asked of the definition tabs this frame.
    pub definition_actions: &'a mut Vec<DefinitionAction>,
    pub generate: &'a mut GenerateTabs,
    /// What the user asked of the Generate DDL tabs this frame.
    pub generate_actions: &'a mut Vec<GenerateAction>,
    pub compares: &'a mut SchemaCompares,
    /// What the user asked of the compare tabs this frame.
    pub compare_actions: &'a mut Vec<CompareAction>,
    pub activity: &'a mut ActivityTabs,
    /// What the user asked of the activity tabs this frame.
    pub activity_actions: &'a mut Vec<ActivityAction>,
    pub search: &'a mut SearchTabs,
    /// What the user asked of the search tabs this frame.
    pub search_actions: &'a mut Vec<SearchAction>,
    /// Open consoles' titles, by id, for the activity tabs to name DbRover's sessions.
    pub console_titles: &'a HashMap<ConsoleId, String>,
}

impl TabViewer for Panels<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> Id {
        Id::new(&*tab)
    }

    fn title(&mut self, tab: &mut Tab) -> WidgetText {
        let palette = self.palette;
        let tool_window = |icon: Icon, title: &str| {
            tab_title(palette, icon, title, fonts::semibold(TAB_TITLE_SIZE))
        };
        match tab {
            Tab::Explorer => tool_window(icons::node(dbrover_core::NodeKind::Database), "Explorer"),
            Tab::Welcome => tool_window(
                Icon {
                    glyph: icons::SPARKLE,
                    role: Role::Primary,
                },
                "Welcome",
            ),
            Tab::LogConsole => tool_window(
                Icon {
                    glyph: icons::LIST_DASHES,
                    role: Role::Weak,
                },
                "Log console",
            ),
            Tab::Settings => tool_window(
                Icon {
                    glyph: icons::GEAR,
                    role: Role::Primary,
                },
                "Settings",
            ),
            Tab::Diagram(key) => tab_title(
                palette,
                Icon {
                    glyph: icons::GRAPH,
                    role: Role::Primary,
                },
                key.name.as_str(),
                FontId::proportional(TAB_TITLE_SIZE),
            ),
            Tab::Report(name) => {
                let mut title = self
                    .reports
                    .find(name)
                    .map_or_else(|| name.to_string(), |listed| listed.title().to_owned());
                if self.reports.is_unsaved(name) {
                    title.push_str(" \u{2022}");
                }
                tab_title(
                    palette,
                    Icon {
                        glyph: icons::CLIPBOARD_TEXT,
                        role: Role::Primary,
                    },
                    &title,
                    FontId::proportional(TAB_TITLE_SIZE),
                )
            }
            Tab::History(data_source) => {
                let name = self
                    .data_sources
                    .entries()
                    .iter()
                    .find(|entry| entry.data_source.id == *data_source)
                    .map_or("a removed data source", |entry| {
                        entry.data_source.name.as_str()
                    });
                tab_title(
                    palette,
                    Icon {
                        glyph: icons::CLOCK_COUNTER_CLOCKWISE,
                        role: Role::Primary,
                    },
                    &format!("History of {name}"),
                    FontId::proportional(TAB_TITLE_SIZE),
                )
            }
            Tab::Activity(data_source) => {
                let name = self.data_source_name(*data_source);
                tab_title(
                    palette,
                    Icon {
                        glyph: icons::PULSE,
                        role: Role::Primary,
                    },
                    &format!("Activity on {name}"),
                    FontId::proportional(TAB_TITLE_SIZE),
                )
            }
            Tab::DataSearch(data_source) => {
                let name = self.data_source_name(*data_source);
                tab_title(
                    palette,
                    Icon {
                        glyph: icons::MAGNIFYING_GLASS,
                        role: Role::Primary,
                    },
                    &format!("Search in {name}"),
                    FontId::proportional(TAB_TITLE_SIZE),
                )
            }
            Tab::Definition(id) => tab_title(
                palette,
                Icon {
                    glyph: icons::CODE,
                    role: Role::Primary,
                },
                self.definitions.title(*id).unwrap_or("Definition"),
                FontId::proportional(TAB_TITLE_SIZE),
            ),
            Tab::GenerateDdl(id) => tab_title(
                palette,
                Icon {
                    glyph: icons::FILE_SQL,
                    role: Role::Primary,
                },
                &format!("DDL of {}", self.generate.title(*id).unwrap_or("tables")),
                FontId::proportional(TAB_TITLE_SIZE),
            ),
            Tab::SchemaCompare(id) => tab_title(
                palette,
                Icon {
                    glyph: icons::GIT_DIFF,
                    role: Role::Primary,
                },
                &self.compares.title(*id),
                FontId::proportional(TAB_TITLE_SIZE),
            ),
            Tab::QueryConsole(key) => {
                let title = self
                    .consoles
                    .get(key)
                    .map_or_else(|| "console".to_owned(), QueryConsole::tab_title);
                let role = self
                    .console_color(key)
                    .map_or(Role::Secondary, Role::Source);
                let icon = Icon {
                    glyph: icons::FILE_SQL,
                    role,
                };
                tab_title(palette, icon, &title, FontId::proportional(TAB_TITLE_SIZE))
            }
        }
    }

    /// A console showing a `.sql` file names its path on hover.
    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        if let Tab::QueryConsole(key) = tab
            && let Some(path) = self.consoles.get(key).and_then(QueryConsole::file_path)
        {
            response.clone().on_hover_text(path.display().to_string());
        }
    }

    /// A report's tab fills its height with panes that scroll on their own (its file, its
    /// inputs, its run); a scroll bar around them all would scroll the toolbar away.
    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        let scrolls = !matches!(tab, Tab::Report(_));
        [scrolls, scrolls]
    }

    fn tab_style_override(&self, tab: &Tab, global_style: &TabStyle) -> Option<TabStyle> {
        let Tab::QueryConsole(key) = tab else {
            return None;
        };
        let color = self.console_color(key)?;
        Some(theme::source_tab_style(global_style, self.palette, color))
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        match tab {
            Tab::Explorer => explorer::show(
                ui,
                &explorer::ExplorerView {
                    data_sources: self.data_sources,
                    projects: self.projects,
                    saved_consoles: self.saved_consoles,
                    saved_diagrams: self.diagrams.saved(),
                    actions: self.custom_actions,
                    reports: self.reports,
                    query_folders: self.query_folders,
                },
                self.explorer_options,
                self.explorer_actions,
            ),
            Tab::Welcome => welcome::show(ui, self.data_sources, self.explorer_actions),
            Tab::LogConsole => self.log_console.ui(ui),
            Tab::Settings => self.settings_tab.show(
                ui,
                SettingsView {
                    settings: self.settings,
                    mcp: self.mcp_defaults,
                    keymap: self.keymap,
                    keymap_path: self.keymap_path,
                    custom_files: self.custom_files,
                    command_runs: self.command_runs,
                    projects: self.projects,
                    data_sources: self.data_sources,
                    mcp_defaults: self.mcp_defaults_saved,
                    folder: self.folder_in_use,
                },
                self.settings_actions,
            ),
            Tab::Diagram(key) => self.diagram_actions.extend(self.diagrams.show(ui, key)),
            Tab::Report(name) => reports::show(
                ui,
                self.reports,
                name,
                &ReportView {
                    data_sources: self.report_sources,
                    presets: self.custom_formats,
                    defaults: &reports::limit_defaults(&self.settings.settings().reports),
                    keymap: self.keymap,
                    lint: self.lint,
                },
                self.report_actions,
            ),
            Tab::History(data_source) => match self.history.get_mut(*data_source) {
                Some(history) => {
                    let action = history.show(ui);
                    self.history_actions
                        .extend(action.map(|action| (*data_source, action)));
                }
                // Restored from the saved layout, waiting for the data sources to be read.
                None => {
                    ui.weak("Loading…");
                }
            },
            Tab::Activity(data_source) => self.show_activity(ui, *data_source),
            Tab::DataSearch(data_source) => self.show_search(ui, *data_source),
            Tab::Definition(id) => self
                .definition_actions
                .extend(self.definitions.show(ui, *id)),
            Tab::GenerateDdl(id) => self.show_generate(ui, *id),
            Tab::SchemaCompare(id) => {
                let candidates = compare_candidates(self.data_sources);
                self.compare_actions
                    .extend(self.compares.show(ui, *id, &candidates));
            }
            Tab::QueryConsole(key) => match self.consoles.get_mut(key) {
                Some(query_console) => {
                    let data_source = query_console.data_source();
                    if let Some(color) = self.data_sources.color_of(data_source) {
                        source_band(ui, self.palette.source(color));
                    }
                    let entry = self
                        .data_sources
                        .entries()
                        .iter()
                        .find(|entry| entry.data_source.id == data_source);
                    let driver = entry.map(|entry| entry.data_source.config.driver());
                    let snippets: Vec<&Snippet> = driver
                        .map(|driver| {
                            self.snippets
                                .iter()
                                .filter(|snippet| snippet.runs_on(driver))
                                .collect()
                        })
                        .unwrap_or_default();
                    let cell_actions: Vec<&CustomAction> = driver
                        .map(|driver| {
                            let on_cells = SubjectKind {
                                driver,
                                on: SubjectOn::Cells,
                            };
                            self.custom_actions
                                .iter()
                                .filter(|action| on_cells.offers(action))
                                .collect()
                        })
                        .unwrap_or_default();
                    let basemap = crate::map_tiles::Basemap::from_setting(
                        &self.settings.settings().value_panel.map_background,
                    );
                    let context = ConsoleContext {
                        keymap: self.keymap,
                        lint: self.lint,
                        recent: self.recent_completions,
                        catalog: entry.map(|entry| {
                            TreeCatalog::new(&entry.catalog, &entry.data_source.config)
                        }),
                        cell_menu: CellMenuItems {
                            actions: &cell_actions,
                            copy_formats: self.custom_formats,
                        },
                        snippets: &snippets,
                        basemap: basemap.as_ref(),
                    };
                    let mut actions = Vec::new();
                    console::show(ui, query_console, &context, &mut actions);
                    self.console_actions
                        .extend(actions.into_iter().map(|action| (key.clone(), action)));
                }
                // Restored from the saved layout, waiting for the engine to read its file.
                None => {
                    ui.weak("Loading…");
                }
            },
        }
    }

    /// The explorer and log console can't be reopened from a menu yet, so they can't be closed.
    fn is_closeable(&self, tab: &Tab) -> bool {
        matches!(
            tab,
            Tab::Welcome
                | Tab::QueryConsole(_)
                | Tab::Settings
                | Tab::Diagram(_)
                | Tab::Report(_)
                | Tab::History(_)
                | Tab::Definition(_)
                | Tab::SchemaCompare(_)
                | Tab::Activity(_)
                | Tab::DataSearch(_)
                | Tab::GenerateDdl(_)
        )
    }

    fn on_close(&mut self, tab: &mut Tab) -> OnCloseResponse {
        match tab {
            Tab::QueryConsole(key) => {
                self.close_requests.push(key.clone());
                OnCloseResponse::Ignore
            }
            Tab::Diagram(key) => {
                self.diagrams.close(key);
                OnCloseResponse::Close
            }
            Tab::History(data_source) => {
                self.history.close(*data_source);
                OnCloseResponse::Close
            }
            Tab::Activity(data_source) => {
                self.activity.close(*data_source);
                OnCloseResponse::Close
            }
            Tab::DataSearch(data_source) => {
                self.search.close(*data_source);
                OnCloseResponse::Close
            }
            Tab::Report(name) if self.reports.is_unsaved(name) => {
                self.report_close_requests.push(name.clone());
                OnCloseResponse::Ignore
            }
            Tab::Report(name) => {
                self.reports.close(name);
                OnCloseResponse::Close
            }
            Tab::Definition(id) => {
                self.definitions.close(*id);
                OnCloseResponse::Close
            }
            Tab::GenerateDdl(id) => {
                self.generate.close(*id);
                OnCloseResponse::Close
            }
            Tab::SchemaCompare(id) => {
                self.compares.close(*id);
                OnCloseResponse::Close
            }
            _ => OnCloseResponse::Close,
        }
    }
}

impl Panels<'_> {
    fn data_source_name(&self, data_source: DataSourceId) -> &str {
        self.data_sources
            .entries()
            .iter()
            .find(|entry| entry.data_source.id == data_source)
            .map_or("a removed data source", |entry| {
                entry.data_source.name.as_str()
            })
    }

    fn show_generate(&mut self, ui: &mut Ui, id: GenerateId) {
        let Some(data_source) = self.generate.data_source(id) else {
            return;
        };
        let Some(entry) = self
            .data_sources
            .entries()
            .iter()
            .find(|entry| entry.data_source.id == data_source)
        else {
            ui.weak("The data source was removed.");
            return;
        };
        let view = GenerateView {
            name: &entry.data_source.name,
            rules: &entry.data_source.ddl,
        };
        self.generate_actions
            .extend(self.generate.show(ui, id, &view));
    }

    fn show_search(&mut self, ui: &mut Ui, data_source: DataSourceId) {
        let Some(entry) = self
            .data_sources
            .entries()
            .iter()
            .find(|entry| entry.data_source.id == data_source)
        else {
            ui.weak("The data source was removed.");
            return;
        };
        let Some(tab) = self.search.get_mut(data_source) else {
            return;
        };
        let view = SearchView {
            name: &entry.data_source.name,
        };
        self.search_actions.extend(tab.show(ui, &view));
    }

    fn show_activity(&mut self, ui: &mut Ui, data_source: DataSourceId) {
        let Some(entry) = self
            .data_sources
            .entries()
            .iter()
            .find(|entry| entry.data_source.id == data_source)
        else {
            ui.weak("The data source was removed.");
            return;
        };
        let Some(tab) = self.activity.get_mut(data_source) else {
            return;
        };
        let view = ActivityView {
            name: &entry.data_source.name,
            safety: entry.data_source.safety,
            consoles: self.console_titles,
        };
        self.activity_actions.extend(tab.show(ui, &view));
    }

    /// The colour of the data source a console runs on, looked up every frame so a colour
    /// changed in the data source dialog shows at once.
    fn console_color(&self, key: &ConsoleKey) -> Option<SourceColor> {
        let data_source = self.consoles.get(key)?.data_source();
        self.data_sources.color_of(data_source)
    }
}

/// The data sources a compare tab's sides may read: those whose schemas can be compared.
fn compare_candidates(data_sources: &DataSources) -> Vec<Candidate> {
    data_sources
        .entries()
        .iter()
        .filter_map(|entry| {
            let dialect = QueryLanguage::from(entry.data_source.config.driver()).dialect()?;
            let capabilities = dialect.capabilities_on(entry.service())?;
            capabilities.schema_compare.then(|| Candidate {
                id: entry.data_source.id,
                name: entry.data_source.name.clone(),
                dialect,
                rules: (*entry.data_source.ddl).clone(),
            })
        })
        .collect()
}

/// An icon in its palette colour, then the title in the tab's own text colour.
fn tab_title(palette: &Palette, icon: Icon, title: &str, font: FontId) -> WidgetText {
    let mut job = LayoutJob::default();
    job.append(
        icon.glyph,
        0.0,
        TextFormat::simple(fonts::icon(TAB_TITLE_SIZE + 1.0), icon.role.color(palette)),
    );
    // PLACEHOLDER takes the tab's text colour, which egui_dock varies with the tab's state.
    job.append(title, 6.0, TextFormat::simple(font, Color32::PLACEHOLDER));
    job.into()
}

/// A thin band in the data source's colour along the top of a console.
fn source_band(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), SOURCE_BAND_HEIGHT),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, 1.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_is_a_column_beside_the_consoles_and_the_log_console() {
        let dock = default_layout();
        let tree = dock.main_surface();
        let tabs_at = |node: NodeIndex| tree[node].tabs().unwrap_or_default().to_vec();
        let main_area = NodeIndex::root().right();

        assert_eq!(tabs_at(NodeIndex::root().left()), [Tab::Explorer]);
        assert_eq!(tabs_at(main_area.left()), [Tab::Welcome]);
        assert_eq!(tabs_at(main_area.right()), [Tab::LogConsole]);
    }

    #[test]
    fn default_layout_has_every_tab_once() {
        let dock = default_layout();

        for tab in [Tab::Explorer, Tab::Welcome, Tab::LogConsole] {
            let count = dock.iter_all_tabs().filter(|(_, t)| **t == tab).count();
            assert_eq!(count, 1, "{tab:?}");
        }
    }
}
