use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dbrover_core::{
    CatalogPath, ChildrenQuery, DataSource, DataSourceId, NodeKind, ProjectId, TableName,
};
use dbrover_engine::{
    Command, DumpRun, DumpRunId, EngineConfig, EngineError, EngineHandle, Event, PasswordKept,
    ProgramPaths, Repaint, Restart, RestoreRun, RunOrigin, SessionState,
};
use dbrover_export::{CustomFormatId, CustomFormatKind, ExportSpec};
use dbrover_language::QueryLanguage;
use dbrover_store::{
    ActionBody, ActionId, ConsoleKey, CustomFileKind, DiagramFolder, DiagramKey, DiagramName,
    KeymapBindings, McpPermissions, SqlFileContents,
};
use egui::{Align, Frame, Layout, Margin, RichText, Sense};
use egui_dock::{DockArea, DockState};

use crate::about_dialog;
use crate::activity_tab::{ActivityAction, ActivityTabs};
use crate::background_runs::BackgroundRuns;
use crate::command_runs::{CommandRuns, Finished};
use crate::commands::{self, AppCommand, CommandState};
use crate::console::{
    CellAt, ClipboardCopy, ConsoleAction, ExportedRows, FormatScope, RowsToOpen, RunDestination,
};
use crate::consoles::Consoles;
use crate::csv_import::{CsvImportAction, CsvImportDialog};
use crate::custom_actions::{self, Subject, SubjectKind, SubjectOn};
use crate::custom_exports;
use crate::custom_files::CustomFiles;
use crate::data_source_dialog::{DataSourceDialog, DialogAction};
use crate::data_source_form::McpPasswordChange;
use crate::ddl_rules_dialog::{DdlRulesAction, DdlRulesDialog};
use crate::definition_tab::{DefinitionAction, DefinitionTabs, OpenedDefinition};
use crate::delete_dialog::{DeleteChoice, DeleteConfirmation};
use crate::diagram::{
    Diagram, DiagramAction, DiagramDialog, DiagramDialogAction, Diagrams, Growth,
};
use crate::dump_dialog::{self, DumpAction, DumpDialog};
use crate::explorer::{self, ExplorerAction, ExplorerOptions, Reveal};
use crate::export_dialog::{
    self, ExportChoices, ExportDialog, ExportDialogAction, ExportPreview, ExportSubject, FileType,
    TableTarget,
};
use crate::export_sources_dialog::{ExportAction, ExportSourcesDialog};
use crate::file_picker;
use crate::folder_notice::FolderNotice;
use crate::folder_switch::{
    self, FolderInUse, FolderRequest, FolderSwitch, PendingSwitch, SwitchAction,
};
use crate::generate_tab::{GenerateAction, GenerateTabs, OpenedGenerate};
use crate::history_tab::{HistoryAction, HistoryTabs};
use crate::host_key_prompt::{HostKeyAction, HostKeyPrompt};
use crate::import_dialog::{ImportAction, ImportDialog};
use crate::keymap::{self, Keymap};
use crate::log_console::{LogConsole, LogFeed};
use crate::map_tiles;
use crate::mcp_client_config;
use crate::mcp_settings::McpDefaultsEditor;
use crate::menu_bar;
use crate::native_menu::{Chosen, CustomEntries, NativeMenu};
use crate::object_dialog::{self, ObjectDialog, ObjectDialogAction, Target};
use crate::password_command_prompt::{PasswordCommandAction, PasswordCommandPrompt};
use crate::password_prompt::{PasswordPrompt, PromptAction};
use crate::picture::PictureFormat;
use crate::project_dialog::{
    DeleteProjectChoice, DeleteProjectConfirmation, ProjectDialogAction, ProjectNameDialog,
};
use crate::query_folders::{
    self, CreatedQuery, NewQueryAction, NewQueryDialog, QueryFolderAction, QueryFolders,
};
use crate::quick_open::{self, QuickOpen};
use crate::reports::{self, RenameAction, RenameReportDialog, ReportAction, Reports, ReportsSetup};
use crate::restore_dialog::{RestoreAction, RestoreDialog};
use crate::rollback_dialog::{Closing, RollbackChoice, RollbackConfirmation};
use crate::saved_dumps_dialog::{SavedDumpsAction, SavedDumpsDialog};
use crate::schema_compare::{CompareAction, LiveSchema, Reading, SchemaCompares};
use crate::search_tab::{SearchAction, SearchDefaults, SearchTabs};
use crate::settings::AppSettings;
use crate::settings_prompt::{SettingsPrompt, SettingsPromptAction};
use crate::settings_tab::{Page, SettingsAction, SettingsTab};
use crate::sql_files::{self, Destination, OpenFileAction, OpenFileDialog, Placement, SqlFiles};
use crate::state::{AppState, DataSourceEntry, DataSources, EngineStatus};
use crate::system_look::SystemLook;
use crate::theme::{self, Palette};
use crate::title_bar;
use crate::unsaved_dialog::{UnsavedChoice, UnsavedConfirmation, UnsavedFile};
use crate::update_dialog::{self, UpdateAction};
use crate::updates::Updates;
use crate::workspace::{self, Panels, Tab};
use crate::{feedback, fonts, relaunch, repaint, version, welcome, widgets};

mod vim_requests;

/// Where the dock layout is saved. Versioned so a change to the default layout reaches people
/// who already have one saved: layouts under an older key are ignored once, and the default
/// takes their place. Version 2: the explorer became a full-height column, and layouts saved
/// before it could give the explorer four fifths of the window. Open console tabs aren't
/// restored after a version change, but their files are, under Open saved console.
const LAYOUT_STORAGE_KEY: &str = "dock_layout_v2";

/// Asks where to export `what` ("rows", "history") in a format; `None` if cancelled.
type PickExportPath = dyn Fn(&FileType, &str) -> Option<PathBuf>;

/// Asks for a folder, starting beside the one given.
type PickFolder = dyn Fn(&Path) -> Option<PathBuf>;

/// How long typing in the explorer's filter must pause before a level the server pages is asked
/// for again with it. Chosen to sit between keystrokes of steady typing, and short enough that
/// the tree follows without seeming to wait.
const SERVER_FILTER_PAUSE: Duration = Duration::from_millis(300);

fn is_connected(entry: &DataSourceEntry) -> bool {
    matches!(entry.session, SessionState::Connected(_))
}

/// The explorer's filter text, and when it last changed, until the pause after that passes.
#[derive(Default)]
struct ServerFilter {
    text: String,
    changed: Option<Instant>,
}

/// Asks where to save a file, suggesting a name for it.
type PickSavePath = Box<dyn Fn(&str) -> Option<PathBuf>>;

/// Asks where to export a diagram named by the `&str` as a picture; `None` if cancelled.
/// The largest file **Load from file…** sets a cell to: a photo or a document, while the
/// grid's change, and the statement that writes it, stay of a size a database takes in one go.
const MAX_LOADED_BYTES: u64 = 16 << 20;

/// A file's bytes for **Load from file…**, unless it is past [`MAX_LOADED_BYTES`].
fn read_value_file(path: &Path) -> Result<Vec<u8>, String> {
    let describe = |error: std::io::Error| format!("{} can't be read: {error}", path.display());
    let length = std::fs::metadata(path).map_err(describe)?.len();
    if length > MAX_LOADED_BYTES {
        return Err(format!(
            "{} is {}, past the {} a cell is set to from a file",
            path.display(),
            dbrover_core::ByteCount(length),
            dbrover_core::ByteSize(MAX_LOADED_BYTES)
        ));
    }
    std::fs::read(path).map_err(describe)
}

type PickPicturePath = dyn Fn(&str, PictureFormat) -> Option<PathBuf>;
type PickSnapshot = dyn Fn() -> Option<PathBuf>;
type PickSnapshotPath = dyn Fn(&str) -> Option<PathBuf>;
/// Where to save generated DDL, starting from the file name the tab suggests.
type PickDdlPath = dyn Fn(&str) -> Option<PathBuf>;

pub struct DbRoverApp {
    /// `None` once the engine has been shut down, at exit or after it stopped unexpectedly.
    engine: Option<EngineHandle>,
    state: AppState,
    dock: DockState<Tab>,
    log_console: LogConsole,
    explorer_options: ExplorerOptions,
    /// The explorer's filter as the server last saw it, or is about to.
    server_filter: ServerFilter,
    data_source_dialog: Option<DataSourceDialog>,
    delete_confirmation: Option<DeleteConfirmation>,
    project_dialog: Option<ProjectNameDialog>,
    rename_report_dialog: Option<RenameReportDialog>,
    /// Reports **Save and run** saved, to run once the frame can start a worker.
    reports_to_run: Vec<dbrover_store::ReportName>,
    /// Whether the window had focus last frame, to list the reports folder again when it
    /// regains it: another program may have added a report.
    window_focused: bool,
    /// View › Settings › MCP's draft, kept while the window is closed.
    mcp_defaults: McpDefaultsEditor,
    settings_tab: SettingsTab,
    delete_project_confirmation: Option<DeleteProjectConfirmation>,
    /// The object helper being used: New table, Drop…, and so on.
    object_dialog: Option<ObjectDialog>,
    /// The table whose DDL Copy DDL is waiting for.
    copying_ddl: Option<(DataSourceId, CatalogPath)>,
    /// Text to put on the clipboard on the next frame, from an engine event.
    clipboard: Option<String>,
    definitions: DefinitionTabs,
    /// Generate DDL tabs (W20).
    generate: GenerateTabs,
    /// A data source's DDL rules being edited (W20).
    ddl_rules_dialog: Option<DdlRulesDialog>,
    /// What the last Copy DDL left out, or where generated DDL was saved, for the status bar.
    ddl_notice: Option<Result<String, String>>,
    compares: SchemaCompares,
    /// Server activity tabs, one per data source (W15).
    activity: ActivityTabs,
    /// Search data tabs, one per data source (W16).
    search: SearchTabs,
    history: HistoryTabs,
    rollback_confirmation: Option<RollbackConfirmation>,
    password_prompt: Option<PasswordPrompt>,
    host_key_prompt: Option<HostKeyPrompt>,
    password_command_prompt: Option<PasswordCommandPrompt>,
    settings_prompt: Option<SettingsPrompt>,
    export_sources_dialog: Option<ExportSourcesDialog>,
    export_dialog: Option<ExportDialog>,
    /// The export dialog's format and options, as last used.
    export_choices: ExportChoices,
    import_dialog: Option<ImportDialog>,
    csv_import: Option<CsvImportDialog>,
    /// Dump… and Restore… (W17).
    dump_dialog: Option<DumpDialog>,
    restore_dialog: Option<RestoreDialog>,
    saved_dumps_dialog: Option<SavedDumpsDialog>,
    /// The id the next dump or restore runs under.
    next_dump_run: u64,
    /// The folder each data source was last dumped to, where its next dump goes first.
    dump_folders: HashMap<DataSourceId, PathBuf>,
    /// The data source each restore under way writes to, whose tree is refreshed once it has.
    restoring: HashMap<DumpRunId, DataSourceId>,
    /// Ask where a dump goes and which dump to restore. The platform's file dialogs, except in
    /// tests.
    pub(crate) pick_dump_file: Box<PickDumpFile>,
    pub(crate) pick_restore_file: Box<dyn Fn() -> Option<PathBuf>>,
    /// Table exports and CSV imports under way, once their dialog has closed.
    background_runs: BackgroundRuns,
    /// Ask where to export data sources to and which file to import. The platform's file
    /// dialogs, except in tests.
    pick_data_sources_export: Box<dyn Fn() -> Option<PathBuf>>,
    pick_data_sources_import: Box<dyn Fn() -> Option<PathBuf>>,
    /// Set once quitting may roll back open transactions, so the close isn't asked again.
    quit_confirmed: bool,
    keymap: Keymap,
    /// What `keymap.toml` holds, kept to bind custom actions again when `actions.toml` changes.
    keymap_file: Result<KeymapBindings, String>,
    /// Where `keymap.toml` is, once the engine has reported it.
    keymap_path: Option<PathBuf>,
    custom_files: CustomFiles,
    /// `theme.toml` was read, and its colours are yet to be installed.
    theme_changed: bool,
    /// Why the last custom action couldn't run, shown in the status bar until the next one.
    action_problem: Option<String>,
    /// What an export program wrote for Copy as, for the clipboard on the next frame.
    copied_by_program: Option<String>,
    /// Map tiles the engine fetched, for the next frame to make textures of (W19g).
    fetched_tiles: Vec<(String, Result<Vec<u8>, String>)>,
    command_runs: CommandRuns,
    about_open: bool,
    /// What happened to the settings folder at start-up, until dismissed.
    folder_notice: Option<FolderNotice>,
    /// The settings folder Copy MCP configuration names, when it came from `--config-dir` or
    /// `DBROVER_CONFIG_DIR`, which an MCP client doesn't get.
    mcp_config_dir: Option<PathBuf>,
    /// The settings folder, for Settings › Files. Unknown in tests that don't give one.
    pub(crate) folder_in_use: Option<FolderInUse>,
    /// Confirming a switch of the settings folder.
    folder_switch: Option<FolderSwitch>,
    /// A switch confirmed, saved once DbRover has quit and written everything.
    pending_switch: Option<PendingSwitch>,
    /// Asks for a settings folder. A field so tests can answer it.
    pub(crate) pick_settings_folder: Box<PickFolder>,
    settings: AppSettings,
    updates: Updates,
    /// Asks where to export rows or the history (named by the `&str`). The platform's save
    /// dialog, except in tests.
    pick_export_path: Box<PickExportPath>,
    /// Asks for a CSV file to import into a table. A field so tests can answer it.
    pub(crate) pick_csv_file: Box<dyn Fn() -> Option<PathBuf>>,
    consoles: Consoles,
    diagrams: Diagrams,
    reports: Reports,
    /// Asks for the folder a report's files go in. A field so tests can answer it.
    pub(crate) pick_report_folder: Box<PickFolder>,
    /// **Diagram…**, choosing a schema's tables.
    diagram_dialog: Option<DiagramDialog>,
    /// The `.sql` files consoles show, and the recent ones.
    sql_files: SqlFiles,
    /// The explorer's **Query folders**, as `settings.toml` lists them.
    query_folders: QueryFolders,
    quick_open: QuickOpen,
    /// Asks for a folder of `.sql` files to list. A field so tests can answer it.
    pub(crate) pick_query_folder: Box<dyn Fn() -> Option<PathBuf>>,
    /// **New query here**, asking for the new file's name.
    new_query_dialog: Option<NewQueryDialog>,
    /// The console last focused, whose data source a new query opens on. The focused tab
    /// alone won't do: right-clicking the explorer focuses the explorer.
    last_console: Option<ConsoleKey>,
    open_file_dialog: Option<OpenFileDialog>,
    /// Files to open once the data sources are known: from the command line.
    files_to_open: Vec<PathBuf>,
    unsaved_confirmation: Option<UnsavedConfirmation>,
    /// A close waiting for these consoles' files to be written; a failed save cancels it.
    closing_after_saves: Option<(Closing, Vec<UnsavedFile>)>,
    /// Ask for a SQL file to open, and where to save a console. The platform's file dialogs,
    /// except in tests.
    pub(crate) pick_sql_file: Box<dyn Fn() -> Option<PathBuf>>,
    pub(crate) pick_sql_save_path: PickSavePath,
    /// Asks where to export a diagram's picture, suggesting a name. The platform's save
    /// dialog, except in tests.
    pub(crate) pick_picture: Box<PickPicturePath>,
    /// Where to save the value panel's bytes, suggesting a name. The platform's save dialog,
    /// except in tests.
    pub(crate) pick_value_path: Box<PickSnapshotPath>,
    /// A file whose bytes Load from file sets a cell to. The platform's open dialog, except in
    /// tests.
    pub(crate) pick_value_file: Box<PickSnapshot>,
    /// A schema snapshot for a compare tab's side.
    pub(crate) pick_schema_snapshot: Box<PickSnapshot>,
    /// Where to save a schema's snapshot, by the schema's name.
    pub(crate) pick_schema_snapshot_path: Box<PickSnapshotPath>,
    pub(crate) pick_ddl_path: Box<PickDdlPath>,
    /// Where the last schema snapshot was saved, or why it wasn't, for the status bar.
    snapshot_notice: Option<Result<PathBuf, String>>,
    /// Set on first launch until the window has been asked to maximize. After that, eframe
    /// restores whatever size the user left it at.
    maximize_window: bool,
    /// The menu bar macOS draws, when `main` installed one; egui's is drawn only without it.
    native_menu: Option<NativeMenu>,
    /// The window's content runs under its title bar, so the app draws the top strip itself.
    integrated_title_bar: bool,
    /// The system's faces and accent colour, when `main` took them.
    system_look: Option<SystemLook>,
}

impl DbRoverApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        log_feed: LogFeed,
        engine_config: EngineConfig,
    ) -> Result<Self, EngineError> {
        let saved_layout: Option<DockState<Tab>> = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, LAYOUT_STORAGE_KEY));
        // No saved layout means a first launch (or a layout version change): maximize the
        // window rather than keep the small default size.
        let maximize_window = saved_layout.is_none();
        let mut dock = saved_layout.unwrap_or_else(workspace::default_layout);
        workspace::forget_transient_tabs(&mut dock);
        let export_choices = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, export_dialog::STORAGE_KEY))
            .unwrap_or_default();
        let picked_lately = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, quick_open::STORAGE_KEY))
            .unwrap_or_default();
        let remembered_files = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, sql_files::STORAGE_KEY))
            .unwrap_or_default();
        // Asked before the engine takes the config: it only looks at how this copy was
        // installed, so the update dialog knows at once whether to offer installing.
        let install_support = engine_config.updater.support();
        let engine = EngineHandle::start(engine_config, EguiRepaint(cc.egui_ctx.clone()))?;
        fonts::install(&cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        Ok(Self {
            engine: Some(engine),
            state: AppState::default(),
            dock,
            log_console: LogConsole::new(log_feed, &cc.egui_ctx),
            explorer_options: ExplorerOptions::default(),
            server_filter: ServerFilter::default(),
            data_source_dialog: None,
            delete_confirmation: None,
            project_dialog: None,
            rename_report_dialog: None,
            reports_to_run: Vec::new(),
            window_focused: true,
            mcp_defaults: McpDefaultsEditor::new(&McpPermissions::default()),
            settings_tab: SettingsTab::default(),
            delete_project_confirmation: None,
            object_dialog: None,
            copying_ddl: None,
            clipboard: None,
            definitions: DefinitionTabs::default(),
            generate: GenerateTabs::default(),
            ddl_rules_dialog: None,
            ddl_notice: None,
            compares: SchemaCompares::default(),
            activity: ActivityTabs::default(),
            search: SearchTabs::default(),
            history: HistoryTabs::default(),
            rollback_confirmation: None,
            password_prompt: None,
            host_key_prompt: None,
            password_command_prompt: None,
            settings_prompt: None,
            export_sources_dialog: None,
            export_dialog: None,
            export_choices,
            import_dialog: None,
            csv_import: None,
            dump_dialog: None,
            restore_dialog: None,
            saved_dumps_dialog: None,
            next_dump_run: 0,
            dump_folders: HashMap::new(),
            restoring: HashMap::new(),
            pick_dump_file: Box::new(file_picker::pick_dump_file),
            pick_restore_file: Box::new(file_picker::pick_restore_file),
            background_runs: BackgroundRuns::default(),
            pick_data_sources_export: Box::new(file_picker::pick_data_sources_export),
            pick_data_sources_import: Box::new(file_picker::pick_data_sources_import),
            quit_confirmed: false,
            pick_export_path: Box::new(export_dialog::pick_export_path),
            pick_csv_file: Box::new(file_picker::pick_csv_file),
            keymap: Keymap::default(),
            keymap_file: Ok(KeymapBindings::new()),
            keymap_path: None,
            custom_files: CustomFiles::default(),
            theme_changed: false,
            action_problem: None,
            copied_by_program: None,
            fetched_tiles: Vec::new(),
            command_runs: CommandRuns::default(),
            about_open: false,
            folder_notice: None,
            mcp_config_dir: None,
            folder_in_use: None,
            folder_switch: None,
            pending_switch: None,
            pick_settings_folder: Box::new(file_picker::pick_settings_folder),
            settings: AppSettings::default(),
            updates: Updates::new(install_support),
            consoles: Consoles::default(),
            diagrams: Diagrams::default(),
            reports: Reports::default(),
            pick_report_folder: Box::new(file_picker::pick_report_folder),
            diagram_dialog: None,
            sql_files: SqlFiles::new(remembered_files),
            query_folders: QueryFolders::new(std::env::home_dir()),
            quick_open: QuickOpen::new(picked_lately),
            pick_query_folder: Box::new(file_picker::pick_query_folder),
            new_query_dialog: None,
            last_console: None,
            open_file_dialog: None,
            files_to_open: Vec::new(),
            unsaved_confirmation: None,
            closing_after_saves: None,
            pick_sql_file: Box::new(file_picker::pick_sql_file),
            pick_sql_save_path: Box::new(file_picker::pick_sql_save_path),
            pick_picture: Box::new(file_picker::pick_picture),
            pick_value_path: Box::new(file_picker::pick_value_path),
            pick_value_file: Box::new(file_picker::pick_value_file),
            pick_schema_snapshot: Box::new(file_picker::pick_schema_snapshot),
            pick_schema_snapshot_path: Box::new(file_picker::pick_schema_snapshot_path),
            pick_ddl_path: Box::new(file_picker::pick_ddl_path),
            snapshot_notice: None,
            maximize_window,
            native_menu: None,
            integrated_title_bar: false,
            system_look: None,
        })
    }

    /// Opens these files once the data sources and consoles are loaded: the ones named on the
    /// command line.
    pub fn with_files_to_open(mut self, paths: Vec<PathBuf>) -> Self {
        self.files_to_open = paths;
        self
    }

    /// Tells the user once what happened to the settings folder at start-up (see
    /// `settings_folder`).
    pub fn with_folder_notice(mut self, notice: Option<FolderNotice>) -> Self {
        self.folder_notice = notice;
        self
    }

    /// The settings folder MCP clients must be told about, if any (see
    /// `Session::folder_for_mcp_clients`).
    pub fn with_mcp_config_dir(mut self, folder: Option<PathBuf>) -> Self {
        self.mcp_config_dir = folder;
        self
    }

    /// Where reports are kept and how they run, which turns on the explorer's **Reports**.
    pub fn with_reports(mut self, setup: ReportsSetup) -> Self {
        self.use_reports(setup);
        self
    }

    /// Closes the log console's tab, for a picture with room for what is above it.
    #[cfg(test)]
    pub(crate) fn close_log_console(&mut self) {
        if let Some(path) = self.dock.find_tab(&Tab::LogConsole) {
            self.dock.remove_tab(path);
        }
    }

    /// Lists and runs reports as `setup` says, from now on.
    pub(crate) fn use_reports(&mut self, setup: ReportsSetup) {
        self.reports = Reports::new(setup);
        self.send_if(self.reports.reload());
    }

    /// The settings folder in use, which Settings › Files shows and changes.
    pub fn with_folder_in_use(mut self, folder: FolderInUse) -> Self {
        self.folder_in_use = Some(folder);
        self
    }

    /// Uses the operating system's menu bar instead of drawing egui's, if there is one.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only macOS has a native menu bar")
    )]
    pub fn with_native_menu(mut self, menu: Option<NativeMenu>) -> Self {
        self.native_menu = menu;
        self
    }

    /// Draws the strip under a transparent title bar: `main` makes the title bar so on macOS.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        expect(dead_code, reason = "only macOS integrates the title bar")
    )]
    pub fn with_integrated_title_bar(mut self) -> Self {
        self.integrated_title_bar = true;
        self
    }

    /// Draws with the system's faces and accent colour, following changes to the accent.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only macOS has a system look DbRover takes")
    )]
    pub fn with_system_look(mut self, look: SystemLook) -> Self {
        self.system_look = Some(look);
        self
    }

    /// Makes the export and import file dialogs answer `path`, for tests and screenshots.
    #[cfg(test)]
    pub fn answer_file_dialogs_with(&mut self, path: &std::path::Path) {
        let export = path.to_owned();
        let import = path.to_owned();
        self.pick_data_sources_export = Box::new(move || Some(export.clone()));
        self.pick_data_sources_import = Box::new(move || Some(import.clone()));
    }

    /// The open diagrams, for tests that look at what a diagram holds.
    #[cfg(test)]
    pub fn open_diagrams(&self) -> impl Iterator<Item = (&DiagramKey, &Diagram)> {
        self.diagrams.iter()
    }

    /// Where a diagram's table was last drawn on screen.
    #[cfg(test)]
    pub fn diagram_table_on_screen(&self, key: &DiagramKey, table: &str) -> Option<egui::Rect> {
        self.diagrams.screen_rect(key, table)
    }

    /// The open consoles, for tests that look at what a console drew.
    #[cfg(test)]
    pub fn open_consoles(&self) -> impl Iterator<Item = &crate::console::QueryConsole> {
        self.consoles.open_consoles()
    }

    /// Whether everything the engine reports at startup has arrived, for tests that must not
    /// act on a half-loaded app.
    ///
    /// The engine sends its files (keymap, settings, custom files, projects, data sources,
    /// consoles, diagrams) in that order before it handles any command. The update check is a
    /// command the app sends once the settings arrive, so its answer comes after all of them.
    /// That holds only while the settings check for updates at startup, as the defaults do;
    /// with the check off this stays false.
    #[cfg(test)]
    pub fn has_finished_starting(&self) -> bool {
        use crate::updates::UpdateStatus;
        !matches!(
            self.updates.status(),
            UpdateStatus::NotChecked | UpdateStatus::Checking
        )
    }

    /// Hands the value panel's maps the tiles that came, and asks for those they want.
    fn exchange_map_tiles(&mut self, ctx: &egui::Context) {
        for (url, result) in std::mem::take(&mut self.fetched_tiles) {
            map_tiles::receive(ctx, &url, &result);
        }
        let wanted = map_tiles::take_wanted(ctx);
        self.send_all(wanted.into_iter().map(Command::FetchTile));
    }

    fn drain_engine_events(&mut self) {
        loop {
            let Some(engine) = &mut self.engine else {
                return;
            };
            match engine.try_recv() {
                Ok(Some(event)) => self.apply(&event),
                Ok(None) => return,
                Err(error) => {
                    tracing::error!("{error}");
                    self.shut_down_engine();
                    return;
                }
            }
        }
    }

    fn apply(&mut self, event: &Event) {
        self.state.apply(event);
        let applied = self.reports.apply(event);
        if let Some(name) = applied.open {
            self.open_report_tab(name);
        }
        self.send_if(applied.command);
        self.reports_to_run.extend(applied.run);
        match event {
            Event::ProjectsLoaded(projects) => self.mcp_defaults.follow(&projects.mcp_defaults),
            Event::McpDefaultsSaved(defaults) => self.mcp_defaults.saved(defaults),
            Event::McpDefaultsSaveFailed { error } => self.mcp_defaults.failed(error),
            Event::CatalogSearched { id, search, result } => {
                self.quick_open.searched(*id, search, result);
            }
            Event::TileFetched { url, result } => {
                self.fetched_tiles.push((url.clone(), result.clone()));
            }
            _ => {}
        }
        if self
            .data_source_dialog
            .as_mut()
            .is_some_and(|dialog| dialog.apply(event))
        {
            self.data_source_dialog = None;
        }
        if self
            .project_dialog
            .as_mut()
            .is_some_and(|dialog| dialog.apply(event))
        {
            self.project_dialog = None;
        }
        if self
            .rename_report_dialog
            .as_mut()
            .is_some_and(|dialog| dialog.apply(event))
        {
            self.rename_report_dialog = None;
        }
        if let Event::ReportRenamed {
            from,
            result: Ok(to),
        } = event
        {
            workspace::rename_report_tab(&mut self.dock, from, to);
        }
        self.settings_tab.apply(event);
        if let Some(changed) = self
            .object_dialog
            .as_mut()
            .and_then(|dialog| dialog.apply(event))
            && let Some(dialog) = self.object_dialog.take()
        {
            self.show_change(dialog.data_source(), changed);
        }
        self.apply_to_copied_ddl(event);
        match self.command_runs.apply(event) {
            Some(Finished::OpenConsole { data_source, text }) => {
                self.open_program_output(data_source, text);
            }
            Some(Finished::Copy(text)) => self.copied_by_program = Some(text),
            None => {}
        }
        self.definitions.apply(event);
        self.generate.apply(event);
        if let Event::DdlFileSaved { path, result } = event {
            self.ddl_notice = Some(
                result
                    .clone()
                    .map(|()| format!("DDL saved to {}", path.display())),
            );
        }
        self.compares.apply(event);
        self.activity.apply(event);
        self.search.apply(event);
        if let Event::SchemaSnapshotSaved { path, result, .. } = event {
            self.snapshot_notice = Some(result.clone().map(|()| path.clone()));
        }
        let searches = self.history.apply(event);
        self.send_all(searches);
        self.apply_to_password_prompt(event);
        self.apply_to_host_key_prompt(event);
        self.apply_to_password_command_prompt(event);
        self.apply_to_settings_prompt(event);
        if let Some(dialog) = &mut self.export_sources_dialog {
            dialog.apply(event);
        }
        if let Some(dialog) = &mut self.import_dialog {
            dialog.apply(event);
        }
        self.background_runs.apply(event);
        if let Some(dialog) = &mut self.csv_import {
            dialog.apply(event);
        }
        if let Some(dialog) = &mut self.dump_dialog {
            dialog.apply(event);
        }
        if let Some(dialog) = &mut self.saved_dumps_dialog {
            dialog.apply(event);
        }
        if let Some(dialog) = &mut self.restore_dialog {
            let command = dialog.apply(event);
            self.send_if(command);
        }
        self.refresh_after_restore(event);
        if let Some(dialog) = &mut self.export_dialog {
            dialog.apply(event);
        }
        let command = self.consoles.apply(event);
        self.send_if(command);
        let batches = self.diagrams.apply(event);
        self.send_all(batches);
        self.apply_to_sql_files(event);
        let reload = self.settings.apply(event);
        self.send_if(reload);
        let reads = self.query_folders.apply(event);
        self.send_all(reads);
        let created = self
            .new_query_dialog
            .as_mut()
            .and_then(|dialog| dialog.apply(event));
        if let Some(created) = created {
            self.new_query_dialog = None;
            self.open_new_query(created);
        }
        if matches!(event, Event::SettingsLoaded { .. }) {
            let reads = self
                .query_folders
                .follow(&self.settings.settings().explorer.query_folders);
            self.send_all(reads);
        }
        self.updates.apply(event);
        if matches!(event, Event::SettingsLoaded { .. }) {
            let check = self.updates.start(self.settings.settings());
            self.send_if(check);
        }
        match self.custom_files.apply(event) {
            // Both can be bound in keymap.toml.
            Some(CustomFileKind::Actions | CustomFileKind::Exports) => self.rebuild_keymap(),
            Some(CustomFileKind::Theme) => self.theme_changed = true,
            Some(CustomFileKind::Snippets) | None => {}
        }
        if let Event::KeymapLoaded { path, result } = event {
            self.keymap_file = result.clone();
            self.keymap_path = Some(path.clone());
            self.rebuild_keymap();
        }
        if matches!(event, Event::DiagramsLoaded(_)) {
            self.restore_diagram_tabs();
        }
        if matches!(event, Event::DataSourcesLoaded(_)) {
            self.restore_history_tabs();
        }
        if let Event::DataSourceDeleted(id) = event {
            self.history.close(*id);
            workspace::close_history_tab(&mut self.dock, *id);
            self.activity.close(*id);
            workspace::close_activity_tab(&mut self.dock, *id);
            self.search.close(*id);
            workspace::close_search_tab(&mut self.dock, *id);
            for definition in self.definitions.of(*id) {
                self.definitions.close(definition);
                workspace::close_definition_tab(&mut self.dock, definition);
            }
            for tab in self.generate.of(*id) {
                self.generate.close(tab);
                workspace::close_generate_tab(&mut self.dock, tab);
            }
        }
        if matches!(event, Event::ConsolesLoaded(_)) {
            self.restore_console_tabs();
            for path in std::mem::take(&mut self.files_to_open) {
                self.open_sql_file(path, Placement::Focused);
            }
        }
    }

    fn apply_to_sql_files(&mut self, event: &Event) {
        match event {
            Event::SqlFileRead { path, result } => self.sql_file_read(path, result),
            Event::SqlFileSaved {
                console, result, ..
            } => self.close_once_saved(&UnsavedFile::Console(console.clone()), result.is_ok()),
            Event::ReportSaved { name, result } => {
                self.close_once_saved(&UnsavedFile::Report(name.clone()), result.is_ok());
            }
            _ => {}
        }
    }

    /// Shows a file just read where it was asked for: in a new console, or in a tab restored
    /// from the last session.
    fn sql_file_read(&mut self, path: &Path, result: &Result<SqlFileContents, String>) {
        for destination in self.sql_files.read(path) {
            match (destination, result) {
                (Destination::NewConsole(id, placement), Ok(contents)) => {
                    if let Some(key) = self.consoles.showing_file(path) {
                        workspace::focus_console_tab(&mut self.dock, &key);
                        continue;
                    }
                    let Some(entry) = self.state.data_source(id) else {
                        continue;
                    };
                    let tabs = workspace::console_tabs(&self.dock);
                    let key = self.consoles.open_file(
                        &entry.data_source,
                        path.to_owned(),
                        contents.clone(),
                        |key| tabs.contains(key),
                    );
                    self.sql_files.remember(path.to_owned(), id);
                    self.place_console_tab(key, placement);
                }
                (Destination::NewConsole(..), Err(error)) => {
                    self.sql_files.forget(path);
                    self.open_file_dialog = Some(OpenFileDialog::Failed {
                        error: error.clone(),
                    });
                }
                (Destination::Restored(key), Ok(contents)) => {
                    match self.state.data_source(key.data_source) {
                        Some(entry) => self.consoles.reopen_file(
                            &entry.data_source,
                            key,
                            path.to_owned(),
                            contents.clone(),
                        ),
                        None => workspace::close_console_tab(&mut self.dock, &key),
                    }
                }
                // The engine logged why; the tab goes, as for a console file that is gone.
                (Destination::Restored(key), Err(_)) => {
                    workspace::close_console_tab(&mut self.dock, &key);
                }
            }
        }
    }

    fn handle_query_folder_action(&mut self, action: QueryFolderAction) {
        match action {
            QueryFolderAction::Add => self.add_query_folder(),
            QueryFolderAction::Remove(written) => {
                let listed = &self.settings.settings().explorer.query_folders;
                let kept = query_folders::without_folder(listed, &written);
                self.save_query_folders(kept);
            }
            QueryFolderAction::Reload => {
                let reads = self.query_folders.reload();
                self.send_all(reads);
            }
            QueryFolderAction::Open(path, placement) => self.open_sql_file(path, placement),
            QueryFolderAction::NewQuery(folder) => {
                let open = workspace::console_tabs(&self.dock);
                let data_source = self
                    .last_console
                    .as_ref()
                    .filter(|key| open.contains(key))
                    .map(|key| key.data_source);
                self.new_query_dialog = Some(NewQueryDialog::new(folder, data_source));
            }
        }
    }

    fn show_new_query_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .new_query_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        else {
            return;
        };
        match action {
            NewQueryAction::Create(path) => self.send(Command::CreateSqlFile(path)),
            NewQueryAction::Close => self.new_query_dialog = None,
        }
    }

    /// Shows a file **New query here** created in its folder's tree, and opens it on the
    /// focused console's data source, or as **File › Open…** would without one.
    fn open_new_query(&mut self, created: CreatedQuery) {
        let reads = self.query_folders.reload();
        self.send_all(reads);
        if let Some(folder) = created.path.parent() {
            self.explorer_options
                .query_folders
                .expanded
                .insert(folder.to_owned());
        }
        match created
            .data_source
            .filter(|id| self.state.data_source(*id).is_some())
        {
            Some(id) => self.read_sql_file(created.path, id, Placement::Focused),
            None => self.open_sql_file(created.path, Placement::Focused),
        }
    }

    /// Notes the focused console, for **New query here**.
    fn remember_focused_console(&mut self) {
        if let Some(key) = self.focused_console() {
            self.last_console = Some(key);
        }
    }

    /// Asks for a folder and lists it, open, in the explorer, unless it is listed already.
    fn add_query_folder(&mut self) {
        let Some(path) = (self.pick_query_folder)() else {
            return;
        };
        let listed = &self.settings.settings().explorer.query_folders;
        if let Some(folders) = self.query_folders.with_folder(listed, &path) {
            self.save_query_folders(folders);
        }
        self.explorer_options.query_folders.collapsed = false;
        self.explorer_options.query_folders.expanded.insert(path);
    }

    /// Writes the list to `settings.toml`, and shows it at once rather than once written.
    fn save_query_folders(&mut self, folders: Vec<PathBuf>) {
        let mut settings = self.settings.settings().clone();
        settings.explorer.query_folders = folders;
        let reads = self.query_folders.follow(&settings.explorer.query_folders);
        self.send_all(reads);
        self.settings.set(settings.clone());
        self.send(Command::SaveSettings(settings));
    }

    /// Turns the editors' Vim mode on or off, and writes it to `settings.toml`.
    fn toggle_vim(&mut self) {
        let mut settings = self.settings.settings().clone();
        settings.editor.vim = !settings.editor.vim;
        tracing::info!(on = settings.editor.vim, "vim mode toggled");
        self.settings.set(settings.clone());
        self.send(Command::SaveSettings(settings));
    }

    /// Asks for a SQL file, and opens it.
    fn choose_sql_file(&mut self) {
        if let Some(path) = (self.pick_sql_file)() {
            self.open_sql_file(path, Placement::Focused);
        }
    }

    /// Opens `path` in a console: the one already showing it, or a new one on the data source
    /// it was last opened on (or the only one there is). Otherwise asks which data source.
    fn open_sql_file(&mut self, path: PathBuf, placement: Placement) {
        if let Some(key) = self.consoles.showing_file(&path) {
            workspace::focus_console_tab(&mut self.dock, &key);
            return;
        }
        let focused = self.focused_console().map(|key| key.data_source);
        let entries = self.state.data_sources.entries();
        let remembered = self
            .sql_files
            .data_source_of(&path, |id| self.state.data_source(id).is_some());
        let only = match entries {
            [only] => Some(only.data_source.id),
            _ => None,
        };
        let data_source = remembered.or(only);
        match data_source {
            Some(id) => self.read_sql_file(path, id, placement),
            None => {
                let chosen = focused.or_else(|| entries.first().map(|entry| entry.data_source.id));
                self.open_file_dialog = Some(OpenFileDialog::ChooseDataSource {
                    path,
                    chosen,
                    placement,
                });
            }
        }
    }

    fn read_sql_file(&mut self, path: PathBuf, data_source: DataSourceId, placement: Placement) {
        self.sql_files.reading(
            path.clone(),
            Destination::NewConsole(data_source, placement),
        );
        self.send(Command::OpenSqlFile(path));
    }

    fn show_open_file_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.open_file_dialog else {
            return;
        };
        let data_sources: Vec<&DataSource> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| &entry.data_source)
            .collect();
        let Some(action) = dialog.show(ctx, &data_sources) else {
            return;
        };
        self.open_file_dialog = None;
        if let OpenFileAction::Open(path, data_source, placement) = action {
            self.read_sql_file(path, data_source, placement);
        }
    }

    /// Writes the console to its `.sql` file, or asks where if it has none. Returns whether
    /// a write went out.
    fn save_console(&mut self, key: &ConsoleKey) -> bool {
        match self.consoles.save_file(key) {
            Some(save) => {
                self.send(save);
                true
            }
            None => self.save_console_as(key),
        }
    }

    /// Asks where to write the console, which then shows that file. Returns whether a write
    /// went out: not when the question was cancelled.
    fn save_console_as(&mut self, key: &ConsoleKey) -> bool {
        let Some(console) = self.consoles.get_mut(key) else {
            return false;
        };
        let suggested = match console.file_path() {
            Some(_) => console.title().to_owned(),
            None => format!("{}.sql", console.title()),
        };
        let Some(path) = (self.pick_sql_save_path)(&suggested) else {
            return false;
        };
        let Some(save) = self.consoles.save_file_as(key, path.clone()) else {
            return false;
        };
        self.send(save);
        self.sql_files.remember(path, key.data_source);
        true
    }

    /// Looks at the open files for changes other programs made, when it is time to.
    fn check_sql_files(&mut self, ctx: &egui::Context) {
        // A window whose focus isn't known (in tests) counts as focused.
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if focused && !self.window_focused {
            self.send(Command::LookForOutsideChanges);
            self.send_if(self.reports.reload());
            let reads = self.query_folders.reload();
            self.send_all(reads);
        }
        self.window_focused = focused;
        let mut files = self.consoles.watched_files();
        files.extend(self.reports.watched_files());
        if files.is_empty() {
            return;
        }
        if self.sql_files.check_due(Instant::now(), focused) {
            self.send(Command::CheckSqlFiles(files));
        }
        ctx.request_repaint_after(sql_files::CHECK_EVERY);
    }

    /// Opens the files dropped on the window.
    fn open_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect()
        });
        for path in dropped {
            self.open_sql_file(path, Placement::Focused);
        }
    }

    /// The keys that open and save files, and those that split and focus panes, wherever the
    /// focus is.
    fn app_shortcuts(&mut self, ctx: &egui::Context) {
        let triggered = ctx.input_mut(|input| {
            self.keymap.consume(
                input,
                &[
                    keymap::Action::OpenFile,
                    keymap::Action::Save,
                    keymap::Action::SaveAs,
                    keymap::Action::Settings,
                    keymap::Action::QuickOpen,
                    keymap::Action::Commands,
                    keymap::Action::ToggleVim,
                    keymap::Action::SplitRight,
                    keymap::Action::SplitDown,
                    keymap::Action::MoveToNextPane,
                    keymap::Action::FocusPane(workspace::PaneNumber::One),
                    keymap::Action::FocusPane(workspace::PaneNumber::Two),
                    keymap::Action::FocusPane(workspace::PaneNumber::Three),
                    keymap::Action::FocusPane(workspace::PaneNumber::Four),
                ],
            )
        });
        for command in triggered.into_iter().filter_map(AppCommand::for_action) {
            self.run_command(command, ctx);
        }
    }

    fn rebuild_keymap(&mut self) {
        let custom: Vec<&ActionId> = self
            .custom_files
            .actions()
            .iter()
            .map(|action| &action.id)
            .collect();
        let formats: Vec<&CustomFormatId> = self
            .custom_files
            .exports()
            .iter()
            .filter(|format| format.writes_text())
            .map(|format| &format.id)
            .collect();
        self.keymap = match &self.keymap_file {
            Ok(bindings) => Keymap::from_file(bindings, &custom, &formats),
            Err(error) => Keymap::unreadable(error.clone()),
        };
    }

    /// The keys `keymap.toml` gives custom actions, wherever the focus is.
    fn custom_action_shortcuts(&mut self, ctx: &egui::Context) {
        let triggered = ctx.input_mut(|input| self.keymap.consume_custom(input));
        for action in triggered {
            self.run_action_on_selection(&action);
        }
    }

    /// Copies the console's selected cells as `copy` says: at once, or through an export
    /// program, whose output reaches the clipboard when it finishes.
    fn copy_cells(&mut self, console: &ConsoleKey, copy: ClipboardCopy, ctx: &egui::Context) {
        if let ClipboardCopy::Custom(format) = &copy
            && matches!(format.kind, CustomFormatKind::Program(_))
        {
            if let Some((spec, stdin)) = self.consoles.program_input(console, format) {
                let run = self
                    .command_runs
                    .start_copy(format, spec, console.data_source, stdin);
                self.send_if(run);
            }
            return;
        }
        if let Some(text) = self
            .consoles
            .copy(console, copy, &self.export_choices.options)
        {
            ctx.copy_text(text);
        }
    }

    /// The keys `keymap.toml` gives copying as custom formats: the focused console's selected
    /// cells, copied as the Edit menu would.
    fn custom_format_shortcuts(&mut self, ctx: &egui::Context) {
        let triggered = ctx.input_mut(|input| self.keymap.consume_formats(input));
        for id in triggered {
            let format = self
                .custom_files
                .exports()
                .iter()
                .find(|format| format.id == id)
                .cloned();
            if let Some(format) = format {
                self.run_command(
                    AppCommand::Copy(ClipboardCopy::Custom(Box::new(format))),
                    ctx,
                );
            }
        }
    }

    /// Runs a custom action from a key or the Actions menu, on what is selected: the focused
    /// console's cells, or else the explorer's node.
    fn run_action_on_selection(&mut self, id: &ActionId) {
        let subject = self.action_subject();
        let Some(action) = self
            .custom_files
            .actions()
            .iter()
            .find(|action| action.id == *id)
        else {
            return;
        };
        match subject {
            Some((data_source, subject, kind)) if kind.offers(action) => {
                self.run_action(id, data_source, &subject);
            }
            _ => {
                let targets: Vec<&str> = action
                    .applies_to
                    .iter()
                    .map(|target| target.name())
                    .collect();
                self.action_problem = Some(format!(
                    "{}: select something it applies to first ({})",
                    action.name,
                    targets.join(", ")
                ));
            }
        }
    }

    /// What keys and the Actions menu act on: the focused console's selected cells, or else
    /// the explorer's selected node.
    fn action_subject(&mut self) -> Option<(DataSourceId, Subject, SubjectKind)> {
        let kind = self.action_subject_kind()?;
        let (data_source, subject) = match kind.on {
            SubjectOn::Cells => {
                let key = self.focused_console()?;
                let cells = self.consoles.get_mut(&key)?.selected_cells()?;
                (key.data_source, Subject::Cells(cells))
            }
            SubjectOn::Node(_) => {
                let (data_source, path) = self.explorer_options.selected.clone()?;
                (data_source, Subject::Node(path))
            }
        };
        Some((data_source, subject, kind))
    }

    /// What [`Self::action_subject`] would act on, without copying the cells: the menus ask
    /// every frame.
    fn action_subject_kind(&mut self) -> Option<SubjectKind> {
        let cells = self.focused_console().filter(|key| {
            self.consoles
                .get_mut(key)
                .is_some_and(|console| console.has_selected_cells())
        });
        let (data_source, on) = match cells {
            Some(key) => (key.data_source, SubjectOn::Cells),
            None => {
                let (data_source, path) = self.explorer_options.selected.as_ref()?;
                (
                    *data_source,
                    SubjectOn::Node(custom_actions::node_target(path)?),
                )
            }
        };
        let driver = self
            .state
            .data_source(data_source)?
            .data_source
            .config
            .driver();
        Some(SubjectKind { driver, on })
    }

    /// Puts the DDL Copy DDL asked for on the clipboard once it arrives.
    fn apply_to_copied_ddl(&mut self, event: &Event) {
        let Event::DdlLoaded {
            data_source,
            path,
            result,
            left_out,
        } = event
        else {
            return;
        };
        if self.copying_ddl.as_ref() != Some(&(*data_source, path.clone())) {
            return;
        }
        self.copying_ddl = None;
        match result {
            Ok(ddl) => {
                tracing::info!("copied the DDL of {path}");
                self.clipboard = Some(ddl.clone());
                let name = path
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or_default();
                self.ddl_notice = left_out
                    .as_ref()
                    .map(|left_out| Ok(format!("Copied the DDL of {name}, {left_out}")));
            }
            Err(error) => tracing::error!("could not copy the DDL of {path}: {error}"),
        }
    }

    /// Opens the prompt when a connection needs a password, unless one is open already (the
    /// explorer and a console may both have asked), and connects again once it is given.
    fn apply_to_password_prompt(&mut self, event: &Event) {
        if let Event::PasswordNeeded {
            data_source,
            secret,
            reason,
        } = event
            && self.password_prompt.is_none()
            && let Some(entry) = self.state.data_source(*data_source)
        {
            self.password_prompt = Some(PasswordPrompt::new(
                &entry.data_source,
                *secret,
                reason.clone(),
            ));
        }
        let Some(prompt) = &self.password_prompt else {
            return;
        };
        let Some(kept) = prompt.apply(event) else {
            return;
        };
        let data_source = prompt.data_source();
        self.password_prompt = None;
        if let PasswordKept::SaveFailed(error) = kept {
            tracing::warn!(
                "the password was not saved to the keychain, so it is kept until DbRover quits: \
                 {error}"
            );
        }
        self.send(Command::Connect(data_source));
    }

    /// Opens the prompt when a connection meets an SSH server whose host key isn't trusted
    /// yet, and connects again once the user has trusted it.
    fn apply_to_host_key_prompt(&mut self, event: &Event) {
        if let Event::HostKeyUnknown { data_source, key } = event
            && self.host_key_prompt.is_none()
            && let Some(entry) = self.state.data_source(*data_source)
        {
            self.host_key_prompt = Some(HostKeyPrompt::new(&entry.data_source, key.clone()));
        }
        let Some(prompt) = &mut self.host_key_prompt else {
            return;
        };
        if !prompt.apply(event) {
            return;
        }
        let data_source = prompt.data_source();
        self.host_key_prompt = None;
        self.send(Command::Connect(data_source));
    }

    /// Opens the prompt when a connection's password command hasn't been trusted yet, and
    /// connects again once the user has trusted it.
    fn apply_to_password_command_prompt(&mut self, event: &Event) {
        if let Event::PasswordCommandUntrusted {
            data_source,
            command,
        } = event
            && self.password_command_prompt.is_none()
            && let Some(entry) = self.state.data_source(*data_source)
        {
            self.password_command_prompt = Some(PasswordCommandPrompt::new(
                &entry.data_source,
                command.clone(),
            ));
        }
        let Some(prompt) = &self.password_command_prompt else {
            return;
        };
        if !prompt.apply(event) {
            return;
        }
        let data_source = prompt.data_source();
        self.password_command_prompt = None;
        self.send(Command::Connect(data_source));
    }

    fn show_password_command_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.password_command_prompt else {
            return;
        };
        let data_source = prompt.data_source();
        match prompt.show(ctx) {
            Some(PasswordCommandAction::Trust { shown, command }) => {
                self.send(Command::TrustPasswordCommand {
                    data_source,
                    shown,
                    command,
                });
            }
            Some(PasswordCommandAction::Cancel) => self.password_command_prompt = None,
            None => {}
        }
    }

    /// Opens the prompt when a data source's settings lead somewhere the user hasn't accepted,
    /// and connects again once they have.
    fn apply_to_settings_prompt(&mut self, event: &Event) {
        if let Event::SettingsNotAccepted {
            data_source,
            review,
        } = event
            && self.settings_prompt.is_none()
            && let Some(entry) = self.state.data_source(*data_source)
        {
            self.settings_prompt = Some(SettingsPrompt::new(
                &entry.data_source,
                review.as_ref().clone(),
            ));
        }
        let Some(prompt) = &self.settings_prompt else {
            return;
        };
        if !prompt.apply(event) {
            return;
        }
        let data_source = prompt.data_source();
        self.settings_prompt = None;
        self.send(Command::Connect(data_source));
    }

    fn show_settings_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.settings_prompt else {
            return;
        };
        let data_source = prompt.data_source();
        match prompt.show(ctx) {
            Some(SettingsPromptAction::Accept(config)) => {
                self.send(Command::AcceptSettings {
                    data_source,
                    config,
                });
            }
            Some(SettingsPromptAction::Cancel) => self.settings_prompt = None,
            None => {}
        }
    }

    fn show_host_key_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.host_key_prompt else {
            return;
        };
        let data_source = prompt.data_source();
        match prompt.show(ctx) {
            Some(HostKeyAction::Trust(key)) => {
                self.send(Command::TrustHostKey { data_source, key });
            }
            Some(HostKeyAction::Cancel) => self.host_key_prompt = None,
            None => {}
        }
    }

    fn show_password_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.password_prompt else {
            return;
        };
        let data_source = prompt.data_source();
        let secret = prompt.secret();
        let Some(action) = prompt.show(ctx) else {
            return;
        };
        match action {
            PromptAction::Provide {
                shown,
                password,
                save,
            } => self.send(Command::ProvidePassword {
                data_source,
                shown,
                secret,
                password,
                save,
            }),
            PromptAction::Cancel => self.password_prompt = None,
        }
    }

    /// Reopens the consoles whose tabs the saved layout holds. The engine reports the data
    /// sources before the console files, so both are known by now.
    /// A tab that showed a `.sql` file stays, showing "Loading…", while the file is read.
    fn restore_console_tabs(&mut self) {
        let Self {
            dock,
            consoles,
            state,
            sql_files,
            ..
        } = self;
        let mut reads = Vec::new();
        workspace::restore_consoles(dock, |key| {
            if let Some(path) = sql_files.restore(key) {
                reads.push(Command::OpenSqlFile(path));
                return true;
            }
            state
                .data_source(key.data_source)
                .and_then(|entry| consoles.reopen(&entry.data_source, key))
                .is_some()
        });
        self.send_all(reads);
    }

    /// Reopens the diagram tabs the saved layout holds, now that their files are read.
    fn restore_diagram_tabs(&mut self) {
        let Self {
            dock,
            diagrams,
            state,
            ..
        } = self;
        let mut first_batches = Vec::new();
        workspace::restore_diagrams(dock, |key| {
            let data_source_exists = diagrams
                .data_source_of(key)
                .is_some_and(|id| state.data_source(id).is_some());
            if !data_source_exists {
                return false;
            }
            first_batches.extend(diagrams.reopen(key));
            diagrams.is_open(key)
        });
        self.send_all(first_batches);
    }

    fn save_diagrams(&mut self, ctx: &egui::Context) {
        let (saves, next_due) = self.diagrams.due_saves(Instant::now());
        self.send_all(saves);
        if let Some(delay) = next_due {
            repaint::request_repaint_after_pause(ctx, delay);
        }
    }

    fn handle_report_action(&mut self, action: ReportAction, ctx: &egui::Context) {
        match action {
            ReportAction::Open(name) => self.open_report_tab(name),
            ReportAction::New => {
                let first = self
                    .state
                    .data_sources
                    .entries()
                    .first()
                    .map(|entry| entry.data_source.name.clone());
                self.send_if(self.reports.create(first.as_deref()));
            }
            ReportAction::Reload => self.send_if(self.reports.reload()),
            ReportAction::OpenFolder => {
                if let Some(folder) = self.reports.folder() {
                    // Made on first use, so the system has a folder to show.
                    if let Err(error) = std::fs::create_dir_all(folder) {
                        tracing::warn!("could not make {}: {error}", folder.display());
                    }
                    reports::open_path(folder);
                }
            }
            ReportAction::Run(name) if self.reports.is_unsaved(&name) => {
                let save = self.reports.save_and_run(&name);
                self.send_if(save);
            }
            ReportAction::Run(name) => self.run_report(&name, ctx),
            ReportAction::Explain(name) => self.explain_report(&name, ctx),
            ReportAction::Save(name) => {
                let save = self.reports.save(&name);
                self.send_if(save);
            }
            ReportAction::Format(name) => self.format_report(&name),
            ReportAction::Editor(name, request) => {
                self.editor_request(UnsavedFile::Report(name), request, ctx);
            }
            ReportAction::Cancel => self.reports.cancel(),
            ReportAction::Pause => self.reports.pause(),
            ReportAction::Resume(name) => self.resume_report(&name, ctx),
            ReportAction::Discard(name) => self.reports.discard(&name),
            ReportAction::ChooseFolder(name) => {
                let current = self.reports.output_folder(&name).unwrap_or_default();
                if let Some(folder) = (self.pick_report_folder)(&current) {
                    self.reports.state_mut(&name).folder = Some(folder);
                }
            }
            ReportAction::OpenPath(path) => reports::open_path(&path),
            ReportAction::ClearRuns(name) => {
                // The results kept for the reports a run used go with the runs (RS9f): what
                // the history no longer holds, nothing on disk should still answer for.
                if let Some(results) = self.reports.results_root() {
                    dbrover_engine::clear_results(&results);
                }
                self.send(Command::ClearReportRuns(name));
            }
            ReportAction::OpenSettings => self.open_settings_page(Page::REPORTS),
            ReportAction::Rename(name) => {
                // The engine writes the file before it renames it: commands run in order.
                let save = self
                    .reports
                    .is_unsaved(&name)
                    .then(|| self.reports.save(&name))
                    .flatten();
                self.send_if(save);
                self.rename_report_dialog = Some(RenameReportDialog::new(name));
            }
        }
    }

    fn show_rename_report_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .rename_report_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        else {
            return;
        };
        match action {
            RenameAction::Rename { from, to } => self.send_if(self.reports.rename(&from, &to)),
            RenameAction::Close => self.rename_report_dialog = None,
        }
    }

    /// Opens a report's tab, and asks the history for its runs.
    fn open_report_tab(&mut self, name: dbrover_store::ReportName) {
        self.send(Reports::list_runs(&name));
        workspace::open_report_tab(&mut self.dock, name);
    }

    /// Starts the report in its worker, if it plans against the data sources as they are, and
    /// reads the reports folder again so the tab shows the file the worker runs.
    fn run_report(&mut self, name: &dbrover_store::ReportName, ctx: &egui::Context) {
        let Some((plan, settings)) = self.plan_report(name) else {
            return;
        };
        let ctx = ctx.clone();
        self.reports
            .start(name, &plan, &settings, move || ctx.request_repaint());
        self.send_if(self.reports.reload());
    }

    /// Carries on from the report's stopped run, if it plans against the data sources as they
    /// are (RS5f).
    fn resume_report(&mut self, name: &dbrover_store::ReportName, ctx: &egui::Context) {
        let Some((plan, settings)) = self.plan_report(name) else {
            return;
        };
        let ctx = ctx.clone();
        self.reports
            .resume(name, &plan, &settings, move || ctx.request_repaint());
    }

    /// Explains the report in a worker, if it plans against the data sources as they are.
    fn explain_report(&mut self, name: &dbrover_store::ReportName, ctx: &egui::Context) {
        let Some((plan, settings)) = self.plan_report(name) else {
            return;
        };
        let ctx = ctx.clone();
        self.reports
            .explain(name, &plan, &settings, move || ctx.request_repaint());
    }

    /// The report planned against the data sources as they are, under Settings' limits.
    fn plan_report(
        &self,
        name: &dbrover_store::ReportName,
    ) -> Option<(dbrover_report::Plan, reports::RunSettings)> {
        let data_sources: Vec<dbrover_core::DataSource> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| entry.data_source.clone())
            .collect();
        let settings = reports::RunSettings::of(&self.settings.settings().reports);
        let named = self.reports.named();
        let plan = self.reports.find(name).map(|listed| {
            listed.plan(
                &data_sources,
                self.custom_files.exports(),
                &named,
                &settings.defaults,
            )
        });
        let Some(Ok(plan)) = plan else {
            return None;
        };
        Some((plan, settings))
    }

    fn handle_diagram_action(&mut self, action: DiagramAction) {
        match action {
            DiagramAction::Delete(key) => {
                self.diagrams.forget(&key);
                workspace::close_diagram_tab(&mut self.dock, &key);
                self.send(Command::DeleteDiagram(key));
            }
            DiagramAction::Export(key, format) => {
                let Some(path) = (self.pick_picture)(key.name.as_str(), format) else {
                    return;
                };
                let export = self.diagrams.export(&key, format, &path);
                self.send_if(export);
            }
        }
    }

    /// Asks where to write the console's chart as `format`, then writes it.
    fn export_chart(&mut self, key: &ConsoleKey, format: PictureFormat) {
        let Some(name) = self.consoles.get_mut(key).and_then(|c| c.chart_file_name()) else {
            return;
        };
        let Some(path) = (self.pick_picture)(&name, format) else {
            return;
        };
        let export = self
            .consoles
            .get_mut(key)
            .and_then(|console| console.export_chart(format, &path));
        self.send_if(export);
    }

    /// Asks where to save the value panel's bytes, suggesting `file_name`, and writes them.
    fn save_value(&mut self, key: &ConsoleKey, file_name: &str, bytes: Vec<u8>) {
        let Some(path) = (self.pick_value_path)(file_name) else {
            return;
        };
        if let Some(console) = self.consoles.get_mut(key) {
            console.saving_value_to(&path);
        }
        self.send(Command::SaveValue { path, bytes });
    }

    /// Asks for a file and sets the value panel's cell to its bytes, as a change the grid's
    /// Submit writes. A file past [`MAX_LOADED_BYTES`] is refused.
    fn load_value(&mut self, key: &ConsoleKey, at: CellAt) {
        let Some(path) = (self.pick_value_file)() else {
            return;
        };
        let bytes = read_value_file(&path);
        if let Some(console) = self.consoles.get_mut(key) {
            console.load_value(at, bytes);
        }
    }

    fn send_all(&self, commands: impl IntoIterator<Item = Command>) {
        for command in commands {
            self.send(command);
        }
    }

    /// Writes the consoles whose edits have settled, and wakes up when the next ones will.
    fn save_consoles(&mut self, ctx: &egui::Context) {
        let (saves, next_due) = self.consoles.due_saves(Instant::now());
        self.send_all(saves);
        if let Some(delay) = next_due {
            repaint::request_repaint_after_pause(ctx, delay);
        }
    }

    fn send_if(&self, command: Option<Command>) {
        if let Some(command) = command {
            self.send(command);
        }
    }

    fn send(&self, command: Command) {
        let Some(engine) = &self.engine else {
            tracing::warn!("the engine is not running; ignoring {command:?}");
            return;
        };
        if let Err(error) = engine.send(command) {
            tracing::error!("{error}");
        }
    }

    /// Maximizes the window, once, on first launch.
    ///
    /// Why not size it from the monitor: with several screens, egui reported another screen's
    /// size than the one the window opened on (a laptop's 1512×982 for a window on a 2560×1440
    /// display), so the window came out barely bigger and on the wrong screen. Maximizing lets
    /// the OS fill whichever screen the window is on.
    fn maximize_window_once(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.maximize_window) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    fn shut_down_engine(&mut self) {
        if let Some(engine) = self.engine.take()
            && let Err(error) = engine.shutdown()
        {
            tracing::error!("engine shutdown failed: {:#}", anyhow::Error::new(error));
        }
        self.state.engine_status = EngineStatus::Stopped;
    }

    fn handle_explorer_action(&mut self, action: ExplorerAction, ctx: &egui::Context) {
        match action {
            ExplorerAction::New { driver, project } => {
                self.data_source_dialog = Some(DataSourceDialog::create(driver, project));
            }
            ExplorerAction::NewService { service, project } => {
                self.data_source_dialog =
                    Some(DataSourceDialog::create_for_service(service, project));
            }
            ExplorerAction::Edit(id) => {
                if let Some(entry) = self.state.data_source(id) {
                    let looser = self.state.held_back.safety.get(&id).copied();
                    self.data_source_dialog =
                        Some(DataSourceDialog::edit(&entry.data_source, looser));
                }
            }
            ExplorerAction::Delete(id) => {
                if let Some(entry) = self.state.data_source(id) {
                    self.delete_confirmation = Some(DeleteConfirmation::new(&entry.data_source));
                }
            }
            ExplorerAction::Connect(id) => self.send(Command::Connect(id)),
            ExplorerAction::Disconnect(id) => self.close_connections(Closing::Disconnect(id), ctx),
            ExplorerAction::Expand(id, path) => {
                let needs_loading = self
                    .state
                    .catalog_mut(id)
                    .is_some_and(|catalog| catalog.expand(&path));
                self.load_children_if(needs_loading, id, path);
            }
            ExplorerAction::Collapse(id, path) => {
                if let Some(catalog) = self.state.catalog_mut(id) {
                    catalog.collapse(&path);
                }
            }
            ExplorerAction::LoadMore(id, path) => {
                let more = self
                    .state
                    .catalog_mut(id)
                    .and_then(|catalog| catalog.load_more(&path));
                if let Some(query) = more {
                    self.send(Command::LoadChildren { id, path, query });
                }
            }
            ExplorerAction::Refresh(id, path) => {
                let needs_loading = self
                    .state
                    .catalog_mut(id)
                    .is_some_and(|catalog| catalog.refresh(&path));
                self.load_children_if(needs_loading, id, path);
            }
            ExplorerAction::ShowDefinition { id, path, title } => {
                self.show_definition(id, path, title);
            }
            ExplorerAction::NewConsole(id) => {
                if let Some(entry) = self.state.data_source(id) {
                    let console = self.consoles.open(&entry.data_source, String::new());
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
            ExplorerAction::OpenSavedConsole(key) => {
                let reopened = self
                    .state
                    .data_source(key.data_source)
                    .and_then(|entry| self.consoles.reopen(&entry.data_source, &key));
                if let Some(console) = reopened {
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
            ExplorerAction::OpenData(id, path) => {
                let opened = self
                    .state
                    .data_source(id)
                    .and_then(|entry| self.consoles.open_data(&entry.data_source, &path));
                if let Some((console, command)) = opened {
                    workspace::open_console_tab(&mut self.dock, console);
                    self.send(command);
                }
            }
            ExplorerAction::ImportCsv(id, path) => self.open_csv_import(id, &path),
            ExplorerAction::Dump(id, path) => self.open_dump(id, &path),
            ExplorerAction::Restore(id, database) => self.open_restore(id, database),
            ExplorerAction::SavedDumps(id) => {
                if let Some(entry) = self.state.data_source(id) {
                    let (dialog, command) = SavedDumpsDialog::open(id, &entry.data_source.name);
                    self.saved_dumps_dialog = Some(dialog);
                    self.send(command);
                }
            }
            ExplorerAction::ExportData(id, path) => self.open_table_export(id, &path),
            ExplorerAction::Diagram(id, path) => self.open_diagram_dialog(id, &path),
            ExplorerAction::CompareSchema(id, path) => self.open_schema_compare(id, &path),
            ExplorerAction::ServerActivity(id) => self.open_activity(id),
            ExplorerAction::SearchData(id, path) => self.open_search(id, path),
            ExplorerAction::SaveSchemaSnapshot(id, path) => {
                if let Some(schema) = path.name_of(NodeKind::Schema) {
                    self.save_schema_snapshot(LiveSchema {
                        data_source: id,
                        schema: schema.to_owned(),
                    });
                }
            }
            ExplorerAction::Report(action) => self.handle_report_action(action, ctx),
            ExplorerAction::QueryFolder(action) => self.handle_query_folder_action(action),
            ExplorerAction::OpenDiagram(key) => {
                let first = self.diagrams.reopen(&key);
                if self.diagrams.is_open(&key) {
                    workspace::open_diagram_tab(&mut self.dock, key);
                }
                self.send_if(first);
            }
            ExplorerAction::DiagramRelated(id, path) => {
                let schema = path.name_of(NodeKind::Schema).map(str::to_owned);
                if let (Some(schema), Some(table)) = (schema, path.last()) {
                    let start = TableName {
                        schema: schema.clone(),
                        name: table.name.clone(),
                    };
                    let name = DiagramName::from_text(&table.name);
                    self.open_diagram(id, schema, vec![start], Some(Growth::Related), &name);
                }
            }
            ExplorerAction::Select(id, path) => self.explorer_options.selected = Some((id, path)),
            ExplorerAction::RunAction {
                data_source,
                path,
                action,
            } => self.run_action(&action, data_source, &Subject::Node(path)),
            ExplorerAction::NewProject { then_move } => {
                self.project_dialog = Some(ProjectNameDialog::create(then_move));
            }
            ExplorerAction::RenameProject(id) => {
                if let Some(project) = self.state.projects.get(id) {
                    self.project_dialog = Some(ProjectNameDialog::rename(project));
                }
            }
            ExplorerAction::ProjectSettings(id) => self.open_settings_page(Page::Project(id)),
            ExplorerAction::CopyMcpConfiguration(id) => self.copy_mcp_configuration(id, ctx),
            ExplorerAction::DeleteProject(id) => {
                if let Some(project) = self.state.projects.get(id) {
                    let members = self
                        .state
                        .data_sources
                        .entries()
                        .iter()
                        .filter(|entry| entry.data_source.project == Some(id))
                        .count();
                    self.delete_project_confirmation =
                        Some(DeleteProjectConfirmation::new(project, members));
                }
            }
            ExplorerAction::MoveToProject(data_source, project) => {
                self.send(Command::MoveToProject {
                    data_source,
                    project,
                });
            }
            ExplorerAction::CopyDdl(data_source, path) => {
                self.copying_ddl = Some((data_source, path.clone()));
                let rules = self
                    .state
                    .data_source(data_source)
                    .map(|entry| (*entry.data_source.ddl).clone())
                    .unwrap_or_default();
                self.send(Command::LoadDdl {
                    data_source,
                    path,
                    rules,
                });
            }
            ExplorerAction::GenerateDdl(data_source, path) => self.open_generate(data_source, path),
            ExplorerAction::DdlRules(data_source) => self.open_ddl_rules(data_source),
            ExplorerAction::Helper(id, helper) => {
                if let Some(entry) = self.state.data_source(id) {
                    let Some(target) = Target::new(&entry.data_source) else {
                        return;
                    };
                    let Some(form) = object_dialog::form(helper, &target) else {
                        return;
                    };
                    let dialog = ObjectDialog::new(target, form);
                    if let Some(path) = dialog.definition_request() {
                        self.send(Command::LoadDefinition { id, path });
                    }
                    if let Some(path) = dialog.role_request() {
                        self.send(Command::DescribeRole {
                            data_source: id,
                            path,
                        });
                    }
                    if let Some(path) = dialog.table_request() {
                        self.send(Command::LoadTable {
                            data_source: id,
                            path,
                        });
                    }
                    if let Some(path) = dialog.principal_request() {
                        self.send(Command::DescribePrincipal {
                            data_source: id,
                            path,
                        });
                    }
                    if dialog.needs_user_management() {
                        self.send(Command::LoadUserManagement(id));
                    }
                    self.object_dialog = Some(dialog);
                }
            }
        }
    }

    fn show_object_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.object_dialog else {
            return;
        };
        let id = dialog.data_source();
        let Some(entry) = self.state.data_source(id) else {
            self.object_dialog = None;
            return;
        };
        let action = dialog.show(ctx, &entry.catalog);
        let requests = dialog.catalog_requests();
        self.load_catalog(id, requests);
        let Some(action) = action else {
            return;
        };
        match action {
            ObjectDialogAction::Execute {
                data_source,
                statements,
            } => self.send(Command::ApplyDdl {
                data_source,
                statements,
            }),
            ObjectDialogAction::OpenInConsole { data_source, text } => {
                self.object_dialog = None;
                if let Some(entry) = self.state.data_source(data_source) {
                    let console = self.consoles.open(&entry.data_source, text);
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
            ObjectDialogAction::Close => self.object_dialog = None,
        }
    }

    /// Shows what a helper changed: reloads the node whose children changed, and opens it and
    /// every node above it, loading those that never were (a new index's table may have been
    /// closed).
    fn show_change(&mut self, id: DataSourceId, changed: CatalogPath) {
        let Some(catalog) = self.state.catalog_mut(id) else {
            return;
        };
        let refreshed = catalog.refresh(&changed);
        let mut ancestors = Vec::new();
        let mut path = changed.parent();
        while let Some(ancestor) = path {
            path = ancestor.parent();
            ancestors.push(ancestor);
        }
        let mut loads: Vec<CatalogPath> = ancestors
            .into_iter()
            .rev()
            .filter(|ancestor| catalog.expand(ancestor))
            .collect();
        if catalog.expand(&changed) || refreshed {
            loads.push(changed);
        }
        for path in loads {
            self.send(Command::LoadChildren {
                id,
                path,
                query: ChildrenQuery::default(),
            });
        }
    }

    /// Passes the explorer's filter to the server for the levels it pages, once typing has
    /// paused, so each keystroke doesn't send a catalog query per paged level.
    fn filter_paged_levels(&mut self, ctx: &egui::Context) {
        let typed = self.explorer_options.filter.trim();
        let now = Instant::now();
        if typed != self.server_filter.text {
            self.server_filter = ServerFilter {
                text: typed.to_owned(),
                changed: Some(now),
            };
        }
        if let Some(changed) = self.server_filter.changed {
            if let Some(left) = SERVER_FILTER_PAUSE.checked_sub(now.duration_since(changed)) {
                repaint::request_repaint_after_pause(ctx, left);
                return;
            }
            self.server_filter.changed = None;
        }
        let filter = Some(self.server_filter.text.as_str()).filter(|text| !text.is_empty());
        let DataSources::Loaded(entries) = &mut self.state.data_sources else {
            return;
        };
        let mut requests = Vec::new();
        for entry in entries {
            let id = entry.data_source.id;
            requests.extend(
                entry
                    .catalog
                    .filter_paged_levels(filter)
                    .into_iter()
                    .map(|(path, query)| Command::LoadChildren { id, path, query }),
            );
            // Only on an open connection: typing in the filter never connects anything.
            let connected = is_connected(entry);
            let search = entry.catalog.search_for(filter.filter(|_| connected));
            requests.extend(search.map(|search| Command::SearchCatalog { id, search }));
        }
        for request in requests {
            self.send(request);
        }
    }

    /// Loads catalog levels completion asked for, without expanding them in the explorer.
    fn load_catalog(&mut self, id: DataSourceId, paths: Vec<CatalogPath>) {
        for path in paths {
            let needs_loading = self
                .state
                .catalog_mut(id)
                .is_some_and(|catalog| catalog.request(&path));
            self.load_children_if(needs_loading, id, path);
        }
    }

    fn load_children_if(&self, needs_loading: bool, id: DataSourceId, path: CatalogPath) {
        if needs_loading {
            self.send(Command::LoadChildren {
                id,
                path,
                query: ChildrenQuery::default(),
            });
        }
    }

    fn show_data_source_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .data_source_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        else {
            return;
        };
        match action {
            DialogAction::Test {
                data_source,
                password,
                ssh_secret,
            } => self.send(Command::TestConnection {
                data_source,
                password,
                ssh_secret,
            }),
            DialogAction::Save {
                data_source,
                password,
                ssh_secret,
                mcp_password,
            } => {
                let id = data_source.id;
                self.send(Command::SaveDataSource {
                    data_source,
                    password,
                    ssh_secret,
                });
                let password = match mcp_password {
                    McpPasswordChange::Keep => return,
                    McpPasswordChange::Set(password) => Some(password),
                    McpPasswordChange::Remove => None,
                };
                self.send(Command::SaveMcpPassword { id, password });
            }
            DialogAction::CreateDatabaseFile(file) => {
                self.send(Command::CreateDatabaseFile(file));
            }
            DialogAction::Close => self.data_source_dialog = None,
        }
    }

    fn show_project_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .project_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        else {
            return;
        };
        match action {
            ProjectDialogAction::Create {
                id,
                name,
                then_move,
            } => {
                self.send(Command::CreateProject { id, name });
                // Commands are handled in order, so the project exists by the time this runs.
                if let Some(data_source) = then_move {
                    self.send(Command::MoveToProject {
                        data_source,
                        project: Some(id),
                    });
                }
            }
            ProjectDialogAction::Rename { id, name } => {
                self.send(Command::RenameProject { id, name });
            }
            ProjectDialogAction::Close => self.project_dialog = None,
        }
    }

    fn show_delete_project_confirmation(&mut self, ctx: &egui::Context) {
        let Some(choice) = self
            .delete_project_confirmation
            .as_ref()
            .and_then(|confirmation| confirmation.show(ctx))
        else {
            return;
        };
        self.delete_project_confirmation = None;
        if let DeleteProjectChoice::Confirmed(id) = choice {
            self.send(Command::DeleteProject(id));
        }
    }

    fn show_delete_confirmation(&mut self, ctx: &egui::Context) {
        let Some(choice) = self
            .delete_confirmation
            .as_ref()
            .and_then(|confirmation| confirmation.show(ctx))
        else {
            return;
        };
        self.delete_confirmation = None;
        if let DeleteChoice::Confirmed(id) = choice {
            self.send(Command::DeleteDataSource(id));
        }
    }

    /// Does what `closing` asks, first asking whether to save the files it would close with
    /// unsaved changes, then whether to roll back the transactions it would end.
    fn request_close(&mut self, closing: Closing, ctx: &egui::Context) {
        let mut unsaved: Vec<(UnsavedFile, String)> = self
            .consoles
            .unsaved_files(&closing)
            .into_iter()
            .map(|(key, title)| (UnsavedFile::Console(key), title))
            .collect();
        unsaved.extend(
            self.reports
                .unsaved()
                .into_iter()
                .filter(|(name, _)| match &closing {
                    Closing::Quit => true,
                    Closing::Report(closed) => closed == name,
                    Closing::Console(_) | Closing::Disconnect(_) => false,
                })
                .map(|(name, title)| (UnsavedFile::Report(name), title)),
        );
        if unsaved.is_empty() {
            self.close_connections(closing, ctx);
        } else if self.unsaved_confirmation.is_none() && self.closing_after_saves.is_none() {
            self.unsaved_confirmation = Some(UnsavedConfirmation {
                closing,
                files: unsaved,
            });
        }
    }

    fn show_unsaved_confirmation(&mut self, ctx: &egui::Context) {
        let Some(choice) = self
            .unsaved_confirmation
            .as_ref()
            .and_then(|confirmation| confirmation.show(ctx))
        else {
            return;
        };
        let Some(confirmation) = self.unsaved_confirmation.take() else {
            return;
        };
        match choice {
            UnsavedChoice::Save => {
                let mut waiting = Vec::new();
                for (file, _) in confirmation.files {
                    let save = match &file {
                        UnsavedFile::Console(key) => self.consoles.save_file(key),
                        UnsavedFile::Report(name) => self.reports.save(name),
                    };
                    if let Some(save) = save {
                        self.send(save);
                        waiting.push(file);
                    }
                }
                self.closing_after_saves = Some((confirmation.closing, waiting));
                self.close_once_saved_all(ctx);
            }
            UnsavedChoice::Discard => self.close_connections(confirmation.closing, ctx),
            UnsavedChoice::Cancel if matches!(confirmation.closing, Closing::Quit) => {
                self.updates.cancel_restart();
            }
            UnsavedChoice::Cancel => {}
        }
    }

    /// Takes in a save that a close may be waiting for: a failure cancels the close, so the
    /// text stays open with its error showing.
    fn close_once_saved(&mut self, file: &UnsavedFile, saved: bool) {
        let Some((closing, waiting)) = &mut self.closing_after_saves else {
            return;
        };
        if !waiting.contains(file) {
            return;
        }
        if !saved {
            if matches!(closing, Closing::Quit) {
                self.updates.cancel_restart();
            }
            self.closing_after_saves = None;
            return;
        }
        waiting.retain(|waited| waited != file);
    }

    fn close_once_saved_all(&mut self, ctx: &egui::Context) {
        if self
            .closing_after_saves
            .as_ref()
            .is_some_and(|(_, waiting)| waiting.is_empty())
            && let Some((closing, _)) = self.closing_after_saves.take()
        {
            self.close_connections(closing, ctx);
        }
    }

    /// Does what `closing` asks, first asking whether to roll back the open transactions it
    /// would end, if there are any.
    fn close_connections(&mut self, closing: Closing, ctx: &egui::Context) {
        let rolled_back = self.consoles.rolled_back_by(&closing);
        if rolled_back.is_empty() {
            self.finish_closing(closing, ctx);
        } else if self.rollback_confirmation.is_none() {
            self.rollback_confirmation = Some(RollbackConfirmation::new(closing, rolled_back));
        }
    }

    fn finish_closing(&mut self, closing: Closing, ctx: &egui::Context) {
        match closing {
            Closing::Console(key) => {
                let commands = self.consoles.close(&key);
                self.send_all(commands);
                workspace::close_console_tab(&mut self.dock, &key);
            }
            Closing::Report(name) => {
                self.reports.close(&name);
                workspace::close_report_tab(&mut self.dock, &name);
            }
            Closing::Disconnect(id) => self.send(Command::Disconnect(id)),
            Closing::Quit => {
                self.quit_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Holds the window open while quitting would roll back transactions the user hasn't
    /// agreed to lose.
    fn confirm_quit(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.viewport().close_requested()) || self.quit_confirmed {
            return;
        }
        if !self.consoles.rolled_back_by(&Closing::Quit).is_empty()
            || !self.consoles.unsaved_files(&Closing::Quit).is_empty()
            || !self.reports.unsaved().is_empty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request_close(Closing::Quit, ctx);
        }
    }

    fn show_rollback_confirmation(&mut self, ctx: &egui::Context) {
        let Some(choice) = self
            .rollback_confirmation
            .as_ref()
            .and_then(|confirmation| confirmation.show(ctx))
        else {
            return;
        };
        let Some(confirmation) = self.rollback_confirmation.take() else {
            return;
        };
        match choice {
            RollbackChoice::Proceed => self.finish_closing(confirmation.closing, ctx),
            RollbackChoice::Cancel if matches!(confirmation.closing, Closing::Quit) => {
                self.updates.cancel_restart();
            }
            RollbackChoice::Cancel => {}
        }
    }

    /// Runs a custom action on `subject`: a command action's program, or its SQL, filled in
    /// and opened in a new console, run unless the action says to edit it first. What the
    /// action can't fill is said in the status bar.
    fn run_action(&mut self, id: &ActionId, data_source: DataSourceId, subject: &Subject) {
        let Some(action) = self
            .custom_files
            .actions()
            .iter()
            .find(|action| action.id == *id)
        else {
            return;
        };
        let Some(entry) = self.state.data_source(data_source) else {
            return;
        };
        let quoting = QueryLanguage::from(entry.data_source.config.driver()).quoting();
        if let ActionBody::Command(command) = &action.body {
            self.action_problem = None;
            let values = custom_actions::command_values(&entry.data_source, subject, quoting);
            let run = self
                .command_runs
                .start(action, command, data_source, values);
            self.send_if(run);
            return;
        }
        match custom_actions::fill(action, &entry.data_source, subject, quoting) {
            Ok(text) => {
                self.action_problem = None;
                let run = matches!(action.body, ActionBody::Sql { run: true, .. })
                    .then(|| RunOrigin::Action(action.id.clone()));
                let (key, command) = self.consoles.open_action(&entry.data_source, text, run);
                workspace::open_console_tab(&mut self.dock, key);
                self.send_if(command);
            }
            Err(problem) => {
                tracing::warn!("{problem}");
                self.action_problem = Some(problem);
            }
        }
    }

    /// Opens what a command action's program wrote, SQL, in a new console on the data source
    /// it ran on, without running it.
    fn open_program_output(&mut self, data_source: DataSourceId, text: String) {
        let Some(entry) = self.state.data_source(data_source) else {
            return;
        };
        let (key, command) = self.consoles.open_action(&entry.data_source, text, None);
        workspace::open_console_tab(&mut self.dock, key);
        self.send_if(command);
    }

    /// ⌘. stops running programs, unless the focused console has a run of its own to stop,
    /// which the console then handles.
    fn program_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.command_runs.is_running() {
            return;
        }
        let console_busy = self.focused_console().is_some_and(|key| {
            self.consoles
                .get_mut(&key)
                .is_some_and(|console| console.cancellable_run().is_some())
        });
        if console_busy {
            return;
        }
        let stop = ctx.input_mut(|input| {
            !self
                .keymap
                .consume(input, &[keymap::Action::Cancel])
                .is_empty()
        });
        if stop {
            self.send_all(self.command_runs.stop_all());
        }
    }

    /// Opens the rows a foreign key leads to from `console`'s grid, in a new console on the
    /// same data source.
    fn open_rows(&mut self, console: &ConsoleKey, rows: &RowsToOpen) {
        let opened = self
            .state
            .data_source(console.data_source)
            .and_then(|entry| self.consoles.open_rows(&entry.data_source, rows));
        if let Some((key, command)) = opened {
            workspace::open_console_tab(&mut self.dock, key);
            self.send(command);
        }
    }

    fn open_history(&mut self, console: ConsoleKey) {
        let data_source = console.data_source;
        let search = self
            .history
            .open(data_source, Some(console), self.data_source_names());
        self.send_if(search);
        workspace::open_history_tab(&mut self.dock, data_source);
    }

    /// Brings the definition of `path` to the front, opening a tab and loading it the first
    /// time.
    fn show_definition(&mut self, data_source: DataSourceId, path: CatalogPath, title: String) {
        if let Some(open) = self.definitions.find(data_source, &path) {
            workspace::open_definition_tab(&mut self.dock, open);
            return;
        }
        let Some(entry) = self.state.data_source(data_source) else {
            return;
        };
        let language = QueryLanguage::from(entry.data_source.config.driver());
        let tab = self.definitions.open(OpenedDefinition {
            data_source,
            path: path.clone(),
            title,
            language,
        });
        workspace::open_definition_tab(&mut self.dock, tab);
        self.send(Command::LoadDefinition {
            id: data_source,
            path,
        });
    }

    /// A compare tab with the schema at `path` on its left, the right still to pick.
    fn open_schema_compare(&mut self, data_source: DataSourceId, path: &CatalogPath) {
        let Some(schema) = path.name_of(NodeKind::Schema) else {
            return;
        };
        let tab = self.compares.open(LiveSchema {
            data_source,
            schema: schema.to_owned(),
        });
        workspace::open_compare_tab(&mut self.dock, tab);
    }

    /// Asks where to save `live`'s snapshot, then has the engine read and write it.
    fn save_schema_snapshot(&mut self, live: LiveSchema) {
        let Some(path) = (self.pick_schema_snapshot_path)(&live.schema) else {
            return;
        };
        self.send(Command::SaveSchemaSnapshot {
            data_source: live.data_source,
            schema: live.schema,
            path,
        });
    }

    fn handle_compare_action(&mut self, action: CompareAction) {
        match action {
            CompareAction::Read(readings) => {
                for reading in readings {
                    self.send(match reading {
                        Reading::Live(live) => Command::DescribeSchema {
                            data_source: live.data_source,
                            schema: live.schema,
                        },
                        Reading::Snapshot(path) => Command::ReadSchemaSnapshot { path },
                    });
                }
            }
            CompareAction::PickSnapshot { tab, side } => {
                if let Some(path) = (self.pick_schema_snapshot)() {
                    self.compares.set_snapshot(tab, side, path);
                }
            }
            CompareAction::SaveSnapshot(live) => self.save_schema_snapshot(live),
            CompareAction::OpenInConsole { data_source, text } => {
                if let Some(entry) = self.state.data_source(data_source) {
                    let console = self.consoles.open(&entry.data_source, text);
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
        }
    }

    /// Brings the Generate DDL tab of `path` to the front, opening one and reading its tables
    /// the first time (W20).
    fn open_generate(&mut self, data_source: DataSourceId, path: CatalogPath) {
        if let Some(open) = self.generate.find(data_source, &path) {
            workspace::open_generate_tab(&mut self.dock, open);
            return;
        }
        let Some(entry) = self.state.data_source(data_source) else {
            return;
        };
        let language = QueryLanguage::from(entry.data_source.config.driver());
        let title = path
            .name_of(NodeKind::Table)
            .or_else(|| path.name_of(NodeKind::Schema))
            .unwrap_or("DDL")
            .to_owned();
        let tab = self.generate.open(OpenedGenerate {
            data_source,
            path: path.clone(),
            title,
            language,
        });
        workspace::open_generate_tab(&mut self.dock, tab);
        self.send(Command::LoadDdlScope { data_source, path });
    }

    fn open_ddl_rules(&mut self, data_source: DataSourceId) {
        let all: Vec<_> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| entry.data_source.clone())
            .collect();
        if let Some(entry) = self.state.data_source(data_source) {
            self.ddl_rules_dialog = Some(DdlRulesDialog::new(&entry.data_source, &all));
        }
    }

    /// Saves the data source with new DDL rules; its tabs follow them once the engine says it
    /// is saved.
    fn save_ddl_rules(&mut self, data_source: DataSourceId, rules: dbrover_core::DdlRules) {
        self.send(Command::SaveDdlRules {
            data_source,
            rules: Box::new(rules),
        });
    }

    fn show_ddl_rules_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .ddl_rules_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        else {
            return;
        };
        self.ddl_rules_dialog = None;
        if let DdlRulesAction::Save(data_source, rules) = action {
            self.save_ddl_rules(data_source, rules);
        }
    }

    fn handle_generate_action(&mut self, action: GenerateAction) {
        match action {
            GenerateAction::OpenInConsole { data_source, text } => {
                if let Some(entry) = self.state.data_source(data_source) {
                    let console = self.consoles.open(&entry.data_source, text);
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
            GenerateAction::Save {
                text, file_name, ..
            } => {
                if let Some(path) = (self.pick_ddl_path)(&file_name) {
                    self.send(Command::SaveDdlFile { path, text });
                }
            }
            GenerateAction::EditRules(data_source) => self.open_ddl_rules(data_source),
            GenerateAction::Remember {
                data_source,
                patterns,
            } => {
                let Some(entry) = self.state.data_source(data_source) else {
                    return;
                };
                let mut rules = (*entry.data_source.ddl).clone();
                for pattern in patterns {
                    if !rules.leave_out.contains(&pattern) {
                        rules.leave_out.push(pattern);
                    }
                }
                self.save_ddl_rules(data_source, rules);
                self.generate.forget_choices(data_source);
            }
        }
    }

    fn handle_definition_action(&mut self, action: DefinitionAction) {
        match action {
            DefinitionAction::OpenInConsole { data_source, text } => {
                if let Some(entry) = self.state.data_source(data_source) {
                    let console = self.consoles.open(&entry.data_source, text);
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
        }
    }

    /// Opens the data source's Server activity tab, or brings it to the front; a new tab reads
    /// at once, then as often as the settings say.
    fn open_activity(&mut self, data_source: DataSourceId) {
        let every = self.settings.settings().activity.refresh();
        self.activity.open(data_source, every);
        workspace::open_activity_tab(&mut self.dock, data_source);
    }

    /// Opens the data source's Search data tab on `scope`, or brings it to the front pointed
    /// at `scope`.
    fn open_search(&mut self, data_source: DataSourceId, scope: CatalogPath) {
        let defaults = SearchDefaults::from_settings(self.settings.settings().data_search);
        self.search.open(data_source, scope, defaults);
        workspace::open_search_tab(&mut self.dock, data_source);
    }

    fn handle_search_action(&mut self, action: SearchAction, ctx: &egui::Context) {
        match action {
            SearchAction::Plan {
                data_source,
                run,
                request,
            } => self.send(Command::PlanDataSearch {
                data_source,
                run,
                request,
            }),
            SearchAction::Run { data_source, run } => {
                self.send(Command::RunDataSearch { data_source, run });
            }
            SearchAction::Cancel { data_source, run } => {
                self.send(Command::CancelDataSearch { data_source, run });
            }
            SearchAction::ListTables {
                data_source,
                tables,
            } => self.send(Command::ListSearchTables {
                data_source,
                tables,
            }),
            SearchAction::OpenRows(data_source, rows) => {
                let opened = self
                    .state
                    .data_source(data_source)
                    .and_then(|entry| self.consoles.open_rows(&entry.data_source, &rows));
                if let Some((key, command)) = opened {
                    workspace::open_console_tab(&mut self.dock, key);
                    self.send(command);
                }
            }
            SearchAction::RunInConsole(data_source, sql) => {
                let Some(entry) = self.state.data_source(data_source) else {
                    return;
                };
                let (key, command) =
                    self.consoles
                        .open_action(&entry.data_source, sql, Some(RunOrigin::Console));
                workspace::open_console_tab(&mut self.dock, key);
                self.send_if(command);
            }
            SearchAction::OpenInConsole(data_source, sql) => {
                self.open_program_output(data_source, sql);
            }
            SearchAction::Copy(text) => ctx.copy_text(text),
        }
    }

    fn handle_activity_action(&mut self, action: ActivityAction, ctx: &egui::Context) {
        match action {
            ActivityAction::Read(data_source) => self.send(Command::ReadActivity(data_source)),
            ActivityAction::Stop {
                data_source,
                session,
                kind,
            } => self.send(Command::StopSession {
                data_source,
                session,
                kind,
            }),
            ActivityAction::OpenInConsole(data_source, text) => {
                self.open_program_output(data_source, text);
            }
            ActivityAction::Copy(text) => ctx.copy_text(text),
        }
    }

    /// Every data source's name, for a history search of them all.
    fn data_source_names(&self) -> HashMap<DataSourceId, String> {
        self.state
            .data_sources
            .entries()
            .iter()
            .map(|entry| (entry.data_source.id, entry.data_source.name.clone()))
            .collect()
    }

    /// Reopens the history tabs the saved layout holds, now that the data sources are read.
    fn restore_history_tabs(&mut self) {
        let names = self.data_source_names();
        let mut searches = Vec::new();
        let Self {
            dock,
            history,
            state,
            ..
        } = self;
        workspace::restore_history(dock, |data_source| {
            if state.data_source(data_source).is_none() {
                return false;
            }
            searches.extend(history.open(data_source, None, names.clone()));
            true
        });
        self.send_all(searches);
    }

    fn handle_history_action(&mut self, data_source: DataSourceId, action: HistoryAction) {
        match action {
            HistoryAction::Search(query) => self.send(Command::SearchHistory(query)),
            HistoryAction::Insert(sql) => self.insert_from_history(data_source, &sql),
            HistoryAction::Export(spec) => {
                let file = spec.format().map(FileType::of);
                if let Some(path) = file.and_then(|file| (self.pick_export_path)(&file, "history"))
                    && let Some(tab) = self.history.get_mut(data_source)
                {
                    let command = tab.export(path, spec);
                    self.send(command);
                }
            }
        }
    }

    /// Puts `sql` into the console the history tab was opened from, or, once that console is
    /// closed or after a restart, into a new console of the data source, and shows it.
    fn insert_from_history(&mut self, data_source: DataSourceId, sql: &str) {
        let Some(tab) = self.history.get_mut(data_source) else {
            return;
        };
        let open = tab
            .console()
            .filter(|console| self.consoles.get_mut(console).is_some())
            .cloned();
        let console = match open {
            Some(console) => console,
            None => {
                let Some(entry) = self.state.data_source(data_source) else {
                    return;
                };
                let console = self.consoles.open(&entry.data_source, String::new());
                workspace::open_console_tab(&mut self.dock, console.clone());
                tab.set_console(console.clone());
                console
            }
        };
        self.consoles.insert_statement(&console, sql);
        workspace::focus_console_tab(&mut self.dock, &console);
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let state = self.command_state(ui.ctx());
        let recent = self.sql_files.recent().iter().map(|file| file.path.clone());
        let menus = commands::egui_menu_bar(recent, self.custom_files.actions());
        if let Some(command) = menu_bar::show(ui, &menus, &state, &self.keymap) {
            self.run_command(command, ui.ctx());
        }
    }

    /// Draws Quick open, if it is open, and opens what was picked in it.
    fn show_quick_open(&mut self, ctx: &egui::Context) {
        self.search_servers_for_quick_open(ctx);
        let Some(search) = self.quick_open.search() else {
            return;
        };
        let (entries, note) = match search {
            quick_open::Search::Everything => (self.quick_open_entries(), self.quick_open_note()),
            quick_open::Search::Commands => {
                let state = self.command_state(ctx);
                let menus = commands::egui_menu_bar([], self.custom_files.actions());
                let entries = quick_open::commands(&menus, &state, &self.keymap);
                (entries, String::new())
            }
        };
        if let Some(picked) = self.quick_open.show(ctx, entries, &note) {
            self.open_picked(picked, ctx);
        }
    }

    /// Asks the connected servers for the objects named as typed in Quick open, once typing
    /// pauses, as the explorer's filter does. Typing never connects anything.
    fn search_servers_for_quick_open(&mut self, ctx: &egui::Context) {
        let connected: Vec<DataSourceId> = self
            .state
            .data_sources
            .entries()
            .iter()
            .filter(|entry| is_connected(entry))
            .map(|entry| entry.data_source.id)
            .collect();
        let next = self
            .quick_open
            .follow_servers(&connected, Instant::now(), SERVER_FILTER_PAUSE);
        match next {
            quick_open::Next::Wait(left) => repaint::request_repaint_after_pause(ctx, left),
            quick_open::Next::Send(searches) => {
                for (id, search) in searches {
                    self.send(Command::SearchCatalog { id, search });
                }
            }
        }
    }

    /// Under Quick open's list while something is typed: which data sources' servers were
    /// searched, and which aren't connected, so their unloaded objects can't be found.
    fn quick_open_note(&self) -> String {
        if !self.quick_open.has_text() {
            return String::new();
        }
        let notes: Vec<String> = self
            .state
            .data_sources
            .entries()
            .iter()
            .filter_map(|entry| {
                let name = &entry.data_source.name;
                if self.quick_open.searched_on_server(entry.data_source.id) {
                    Some(format!("{name}: searched on the server"))
                } else if is_connected(entry) {
                    None
                } else {
                    Some(format!("{name}: not connected"))
                }
            })
            .collect();
        notes.join("  \u{b7}  ")
    }

    /// Quick open's rows besides commands. The explorer isn't one: Quick open is a way into it.
    fn quick_open_entries(&self) -> Vec<quick_open::Entry> {
        let names = workspace::TabNames {
            data_sources: &self.state.data_sources,
            consoles: self.consoles.by_key(),
            reports: &self.reports,
            definitions: &self.definitions,
            generate: &self.generate,
            compares: &self.compares,
        };
        let tabs = self
            .dock
            .iter_all_tabs()
            .filter(|(_, tab)| **tab != Tab::Explorer)
            .map(|(_, tab)| (tab.clone(), names.title(tab)))
            .collect();
        quick_open::index(quick_open::Sources {
            tabs,
            query_folders: self.query_folders.listed(),
            recent_files: self.sql_files.recent(),
            reports: self.reports.listed(),
            data_sources: self.state.data_sources.entries(),
            projects: self.state.projects.projects(),
            found_on_server: self.quick_open.found_on_server(),
            home: self.query_folders.home(),
        })
    }

    fn open_picked(&mut self, picked: quick_open::Picked, ctx: &egui::Context) {
        use quick_open::{Opening, Target};
        match (picked.target, picked.opening) {
            (Target::Tab(tab), _) => {
                workspace::focus_tab(&mut self.dock, &tab);
            }
            (Target::File(path), Opening::Primary) => self.open_sql_file(path, Placement::Focused),
            (Target::File(path), Opening::Alternate) => self.open_sql_file(path, Placement::Beside),
            (Target::Report(name), _) => self.open_report_tab(name),
            (Target::Object(object), Opening::Primary) => {
                self.select_in_explorer(object.data_source, object.path, ctx);
            }
            (Target::Object(object), Opening::Alternate) => self.handle_explorer_action(
                ExplorerAction::OpenData(object.data_source, object.path),
                ctx,
            ),
            (Target::Object(object), Opening::Shifted) => {
                let title = object
                    .path
                    .last()
                    .map(|segment| segment.name.clone())
                    .unwrap_or_default();
                let action = ExplorerAction::ShowDefinition {
                    id: object.data_source,
                    path: object.path,
                    title,
                };
                self.handle_explorer_action(action, ctx);
            }
            (Target::DataSource(id), Opening::Primary) => {
                self.select_in_explorer(id, CatalogPath::root(), ctx);
            }
            (Target::DataSource(id), Opening::Alternate) => {
                if let Some(entry) = self.state.data_source(id) {
                    let console = self.consoles.open(&entry.data_source, String::new());
                    workspace::open_console_tab(&mut self.dock, console);
                }
            }
            (Target::File(_) | Target::DataSource(_), Opening::Shifted) => {}
            (Target::Project(id), _) => {
                self.show_in_explorer(Reveal::Group(explorer::Group::Project(id)), Some(id));
            }
            (Target::Command(command), _) => self.run_command(command, ctx),
        }
    }

    /// Selects the node at `path` in the explorer, expanding the nodes above it (which loads
    /// those not loaded yet, on a data source Quick open found the node on, so connected), and
    /// shows it.
    fn select_in_explorer(&mut self, id: DataSourceId, path: CatalogPath, ctx: &egui::Context) {
        let mut above = Vec::new();
        let mut parent = path.parent();
        while let Some(level) = parent {
            parent = level.parent();
            above.push(level);
        }
        for level in above.into_iter().rev() {
            self.handle_explorer_action(ExplorerAction::Expand(id, level), ctx);
        }
        let project = self
            .state
            .data_source(id)
            .and_then(|entry| entry.data_source.project);
        self.explorer_options.selected = Some((id, path));
        self.show_in_explorer(Reveal::Selected, project);
    }

    /// Brings the explorer to the front and scrolls `reveal` into view, unfolding the group it
    /// is in and clearing the filter, which could hide it.
    fn show_in_explorer(&mut self, reveal: Reveal, project: Option<ProjectId>) {
        let options = &mut self.explorer_options;
        options.collapsed_groups.remove(&explorer::Group::NoProject);
        if let Some(project) = project {
            options
                .collapsed_groups
                .remove(&explorer::Group::Project(project));
        }
        options.filter.clear();
        options.reveal = Some(reveal);
        workspace::focus_tab(&mut self.dock, &Tab::Explorer);
    }

    /// The title bar strip, the egui menu bar, both, or neither (macOS with a native menu bar
    /// and a title bar of its own, which never happens).
    fn top_strip(&mut self, ui: &mut egui::Ui, bar: Frame) {
        let draws_menu = self.native_menu.is_none();
        if self.integrated_title_bar {
            egui::Panel::top("title_bar")
                .frame(bar.inner_margin(Margin::ZERO))
                .exact_size(title_bar::HEIGHT)
                .show(ui, |ui| {
                    title_bar::show(ui, "DbRover", |ui| {
                        if draws_menu {
                            self.menu_bar(ui);
                        }
                    });
                });
        } else if draws_menu {
            egui::Panel::top("menu_bar")
                .frame(bar)
                .show(ui, |ui| self.menu_bar(ui));
        }
    }

    fn sync_native_menu(&mut self, ctx: &egui::Context) {
        if self.native_menu.is_none() {
            return;
        }
        let state = self.command_state(ctx);
        let recent: Vec<_> = self
            .sql_files
            .recent()
            .iter()
            .map(|file| file.path.clone())
            .collect();
        if let Some(menu) = &mut self.native_menu {
            let custom = CustomEntries {
                actions: self.custom_files.actions(),
                formats: self.custom_files.exports(),
            };
            menu.sync(&state, &self.keymap, &recent, custom);
        }
    }

    fn command_state(&mut self, ctx: &egui::Context) -> CommandState {
        CommandState {
            console_focused: self.focused_console().is_some(),
            has_data_sources: !self.state.data_sources.entries().is_empty(),
            theme: ctx.options(|options| options.theme_preference),
            subject: self.action_subject_kind(),
            panes: workspace::pane_count(&self.dock),
            pane_focused: workspace::has_focused_pane(&self.dock),
            vim: self.settings.settings().editor.vim,
        }
    }

    /// Does what a menu item, or its shortcut, asks for.
    fn run_command(&mut self, command: AppCommand, ctx: &egui::Context) {
        tracing::debug!(command = %command.id(), "running a menu command");
        match command {
            AppCommand::OpenFile => self.choose_sql_file(),
            AppCommand::OpenRecent(path) => self.open_sql_file(path, Placement::Focused),
            AppCommand::ClearRecentFiles => self.sql_files.clear_recent(),
            AppCommand::AddQueryFolder => self.add_query_folder(),
            AppCommand::Save => {
                if let Some(console) = self.focused_console() {
                    self.save_console(&console);
                } else if let Some(name) = self.focused_report() {
                    let save = self.reports.save(&name);
                    self.send_if(save);
                }
            }
            AppCommand::SaveAs => {
                if let Some(console) = self.focused_console() {
                    self.save_console_as(&console);
                }
            }
            AppCommand::ExportDataSources => {
                self.export_sources_dialog = Some(ExportSourcesDialog::new());
            }
            AppCommand::ImportDataSources => self.import_data_sources(),
            AppCommand::Theme(preference) => ctx.set_theme(preference),
            AppCommand::ShowKeymap => self.open_settings_page(Page::Keymap),
            AppCommand::ShowActions => self.open_settings_page(Page::Actions),
            AppCommand::ShowExports => self.open_settings_page(Page::Exports),
            AppCommand::ShowSettings => workspace::open_settings_tab(&mut self.dock),
            AppCommand::ResetLayout => {
                self.dock = workspace::default_layout();
                tracing::info!("layout reset");
            }
            AppCommand::QuickOpen => self.quick_open.open(quick_open::Search::Everything),
            AppCommand::ShowCommands => self.quick_open.open(quick_open::Search::Commands),
            AppCommand::ToggleVim => self.toggle_vim(),
            AppCommand::SplitRight => self.split_focused_console(workspace::SplitDirection::Right),
            AppCommand::SplitDown => self.split_focused_console(workspace::SplitDirection::Down),
            AppCommand::MoveToNextPane => {
                workspace::move_to_next_pane(&mut self.dock);
            }
            AppCommand::FocusPane(pane) => {
                workspace::focus_pane(&mut self.dock, pane);
            }
            AppCommand::Format | AppCommand::FormatAll if self.focused_report().is_some() => {
                if let Some(name) = self.focused_report() {
                    self.format_report(&name);
                }
            }
            AppCommand::Format => self.format_focused_console(FormatScope::Current),
            AppCommand::ToggleComment => self.toggle_comment_in_focused_tab(),
            AppCommand::RunToFile => {
                if let Some(console) = self.focused_console() {
                    self.open_run_to_file(console);
                }
            }
            AppCommand::Copy(copy) => {
                if let Some(console) = self.focused_console() {
                    self.copy_cells(&console, copy, ctx);
                }
            }
            AppCommand::FormatAll => self.format_focused_console(FormatScope::All),
            AppCommand::CheckForUpdates => {
                let check = self.updates.check_now();
                self.send(check);
            }
            AppCommand::About => self.about_open = true,
            AppCommand::OpenManual => ctx.open_url(egui::OpenUrl::new_tab(welcome::MANUAL_URL)),
            AppCommand::ReportProblem => {
                ctx.open_url(egui::OpenUrl::new_tab(feedback::bug_report_url()));
            }
            AppCommand::AskQuestion => {
                ctx.open_url(egui::OpenUrl::new_tab(feedback::new_question_url()));
            }
            AppCommand::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            AppCommand::RunAction(action) => self.run_action_on_selection(&action.id),
        }
    }

    fn import_data_sources(&mut self) {
        if let Some(path) = (self.pick_data_sources_import)() {
            let (dialog, read) = ImportDialog::open(path);
            self.import_dialog = Some(dialog);
            self.send(read);
        }
    }

    /// Formats a report's text, its SQL laid out as the settings say.
    fn format_report(&mut self, name: &dbrover_store::ReportName) {
        let data_sources: Vec<dbrover_core::DataSource> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| entry.data_source.clone())
            .collect();
        let options = self.settings.format_options();
        self.reports.format(name, &data_sources, &options);
    }

    /// Shows a console just opened from a file in the focused pane, or in a new pane beside it.
    fn place_console_tab(&mut self, console: ConsoleKey, placement: Placement) {
        let placed = match placement {
            Placement::Focused => false,
            Placement::Beside => workspace::split(
                &mut self.dock,
                workspace::SplitDirection::Right,
                Tab::QueryConsole(console.clone()),
            ),
        };
        if !placed {
            workspace::open_console_tab(&mut self.dock, console);
        }
    }

    /// Split right and Split down: a new console on the focused console's data source, in a pane
    /// beside the focused one.
    fn split_focused_console(&mut self, direction: workspace::SplitDirection) {
        let Some(focused) = self.focused_console() else {
            return;
        };
        let Some(entry) = self.state.data_source(focused.data_source) else {
            return;
        };
        let console = self.consoles.open(&entry.data_source, String::new());
        if !workspace::split(
            &mut self.dock,
            direction,
            Tab::QueryConsole(console.clone()),
        ) {
            workspace::open_console_tab(&mut self.dock, console);
        }
    }

    /// Toggle comment from the Code menu, in the focused console or report file.
    fn toggle_comment_in_focused_tab(&mut self) {
        if let Some(name) = self.focused_report() {
            self.reports.toggle_comment(&name);
        } else if let Some(console) = self.focused_console() {
            self.consoles.toggle_comment(&console);
        }
    }

    fn format_focused_console(&mut self, scope: FormatScope) {
        if let Some(console) = self.focused_console() {
            self.consoles
                .format(&console, scope, &self.settings.format_options());
        }
    }

    fn open_export_dialog(&mut self, console: ConsoleKey) {
        if let Some(preview) = self.consoles.export_preview(&console) {
            let subject = ExportSubject::Grid(console);
            self.export_dialog = Some(ExportDialog::new(
                subject,
                preview,
                &self.export_choices,
                self.custom_files.exports(),
            ));
        }
    }

    /// Run to file: the export dialog for the statement at the console's cursor.
    fn open_run_to_file(&mut self, console: ConsoleKey) {
        let Some(run) = self.consoles.statement_to_file(&console) else {
            return;
        };
        let Some(language) = self.consoles.language(&console) else {
            return;
        };
        let Some(sql) = run
            .statements
            .first()
            .map(|statement| statement.sql.clone())
        else {
            return;
        };
        let Some(shape) = language.result_shape(&sql) else {
            return;
        };
        let preview = ExportPreview {
            columns: Vec::new(),
            sample: Vec::new(),
            document_sample: Vec::new(),
            loaded: 0,
            source: dbrover_export::RowSource {
                dialect: language.dialect(),
                table: None,
                shape,
            },
            context: self
                .consoles
                .context_for(&console, &sql)
                .unwrap_or_default(),
        };
        let subject = ExportSubject::Statement { console, run };
        self.export_dialog = Some(ExportDialog::new(
            subject,
            preview,
            &self.export_choices,
            self.custom_files.exports(),
        ));
    }

    /// Export data… on a table or view: the export dialog, while the table is described.
    fn open_table_export(&mut self, id: DataSourceId, path: &CatalogPath) {
        let opened = self
            .state
            .data_source(id)
            .and_then(|entry| TableTarget::open(&entry.data_source, path));
        if let Some((target, describe)) = opened {
            let preview = target.preview();
            let subject = ExportSubject::Table(target);
            self.export_dialog = Some(ExportDialog::new(
                subject,
                preview,
                &self.export_choices,
                self.custom_files.exports(),
            ));
            self.send(describe);
        }
    }

    /// Opens **Diagram…** on a schema, loading its tables folder if the explorer hasn't.
    fn open_diagram_dialog(&mut self, id: DataSourceId, schema: &CatalogPath) {
        let Some(dialog) = DiagramDialog::new(id, schema) else {
            return;
        };
        let needs_loading = self
            .state
            .catalog_mut(id)
            .is_some_and(|catalog| catalog.request(dialog.tables_path()));
        self.load_children_if(needs_loading, id, dialog.tables_path().clone());
        self.diagram_dialog = Some(dialog);
    }

    fn show_diagram_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.diagram_dialog else {
            return;
        };
        let catalog = self
            .state
            .data_source(dialog.data_source)
            .map(|entry| &entry.catalog);
        let Some(action) = dialog.show(ctx, catalog) else {
            return;
        };
        let Some(dialog) = self.diagram_dialog.take() else {
            return;
        };
        if let DiagramDialogAction::Open {
            tables,
            growth,
            name,
        } = action
        {
            let schema = dialog.schema().to_owned();
            let tables = tables
                .into_iter()
                .map(|name| TableName {
                    schema: schema.clone(),
                    name,
                })
                .collect();
            let name = DiagramName::from_text(&name);
            self.open_diagram(dialog.data_source, schema, tables, growth, &name);
        }
    }

    /// Opens a diagram of `tables` in a tab of its own, named `name` unless another open
    /// diagram of its folder is, and starts describing them.
    fn open_diagram(
        &mut self,
        id: DataSourceId,
        schema: String,
        tables: Vec<TableName>,
        growth: Option<Growth>,
        name: &DiagramName,
    ) {
        let Some(entry) = self.state.data_source(id) else {
            return;
        };
        let project = entry
            .data_source
            .project
            .and_then(|id| self.state.projects.get(id));
        let folder = DiagramFolder::of(project.map(|project| project.slug.clone()));
        let name = self.diagrams.unused_name(&folder, name);
        let key = DiagramKey { folder, name };
        let diagram = Diagram::new(id, Some(schema), tables, growth);
        let first = self.diagrams.open(key.clone(), diagram);
        workspace::open_diagram_tab(&mut self.dock, key);
        self.send_if(first);
    }

    /// The export dialog; once it has a format, asks where to save and starts the export.
    fn show_export_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.export_dialog else {
            return;
        };
        match dialog.show(ctx, &self.command_runs) {
            Some(ExportDialogAction::Export { spec, file, trust }) => {
                self.export_choices = dialog.choices().clone();
                let subject = dialog.subject().clone();
                let rows = dialog.rows();
                if let Some(trusted) = trust {
                    // Before the export: the engine checks the trust when it starts one.
                    self.command_runs.trust(trusted.clone());
                    self.send(Command::TrustCommand(trusted));
                }
                self.export_to_file(subject, rows, spec, &file);
            }
            Some(ExportDialogAction::Close) => self.export_dialog = None,
            None => {}
        }
    }

    /// Asks where to save, then exports `subject` there and closes the dialog: a console's
    /// rows and a statement in the console, which shows how it goes, and a table in the
    /// background, which the status bar shows.
    fn export_to_file(
        &mut self,
        subject: ExportSubject,
        rows: ExportedRows,
        spec: ExportSpec,
        file: &FileType,
    ) {
        let what = match &subject {
            ExportSubject::Table(target) => target.table.name.clone(),
            ExportSubject::Grid(_) | ExportSubject::Statement { .. } => "rows".to_owned(),
        };
        let Some(path) = (self.pick_export_path)(file, &what) else {
            return;
        };
        let command = match subject {
            ExportSubject::Grid(console) => {
                self.export_dialog = None;
                self.consoles.export(&console, rows, spec, path)
            }
            ExportSubject::Statement { console, mut run } => {
                self.export_dialog = None;
                run.destination = RunDestination::File { path, spec };
                self.consoles.run_to_file(&console, run)
            }
            ExportSubject::Table(target) => {
                self.export_dialog = None;
                let run = self.consoles.new_run_id();
                self.background_runs.table_export(
                    target.data_source,
                    run,
                    target.table.name.clone(),
                );
                Some(Command::ExportTable {
                    data_source: target.data_source,
                    export: dbrover_engine::TableExport {
                        run,
                        table: target.table,
                        path,
                        spec,
                    },
                })
            }
        };
        self.send_if(command);
    }

    fn show_export_sources_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.export_sources_dialog else {
            return;
        };
        let data_sources: Vec<_> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| entry.data_source.clone())
            .collect();
        match dialog.show(ctx, self.state.projects.projects(), &data_sources) {
            Some(ExportAction::ChooseFile) => {
                if let Some(path) = (self.pick_data_sources_export)() {
                    let command = dialog.command(path);
                    self.send(command);
                }
            }
            Some(ExportAction::Close) => self.export_sources_dialog = None,
            None => {}
        }
    }

    fn dump_programs(&self) -> ProgramPaths {
        ProgramPaths::from_settings(&self.settings.settings().dumps)
    }

    fn new_dump_run(&mut self) -> DumpRunId {
        self.next_dump_run += 1;
        DumpRunId(self.next_dump_run)
    }

    fn open_dump(&mut self, id: DataSourceId, path: &CatalogPath) {
        let Some(entry) = self.state.data_source(id) else {
            return;
        };
        let folder = self
            .dump_folders
            .get(&id)
            .cloned()
            .unwrap_or_else(|| dump_dialog::default_folder(&entry.data_source.name));
        if let Some((dialog, command)) =
            DumpDialog::open(entry, path, &folder, self.dump_programs())
        {
            self.dump_dialog = Some(dialog);
            self.send_if(command);
        }
    }

    fn show_dump_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.dump_dialog else {
            return;
        };
        match dialog.show(ctx) {
            Some(DumpAction::Browse) => {
                if let Some(path) = (self.pick_dump_file)(&dialog.file()) {
                    dialog.set_file(&path);
                }
            }
            Some(DumpAction::Start(request)) => {
                self.dump_dialog = None;
                let Some(entry) = self.state.data_source(request.data_source) else {
                    return;
                };
                let SessionState::Connected(server) = &entry.session else {
                    return;
                };
                let (server, name) = (server.clone(), entry.data_source.name.clone());
                if let Some(folder) = request.file.parent() {
                    self.dump_folders
                        .insert(request.data_source, folder.to_path_buf());
                }
                let run = self.new_dump_run();
                self.background_runs
                    .dump(run, format!("{} from {name}", request.database));
                let programs = self.dump_programs();
                self.send(Command::StartDump(Box::new(DumpRun {
                    run,
                    request,
                    server,
                    programs,
                })));
            }
            Some(DumpAction::Save(saved)) => {
                self.dump_dialog = None;
                self.send(Command::SaveDump(saved));
            }
            Some(DumpAction::Close) => self.dump_dialog = None,
            None => {}
        }
    }

    /// Asks for a dump file, then opens the dialog that restores it into `database`, or a new
    /// database.
    fn open_restore(&mut self, id: DataSourceId, database: Option<String>) {
        if let Some(file) = (self.pick_restore_file)() {
            self.open_restore_file(id, database, file);
        }
    }

    fn show_restore_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.restore_dialog else {
            return;
        };
        match dialog.show(ctx) {
            Some(RestoreAction::Browse) => {
                if let Some(file) = (self.pick_restore_file)() {
                    let (id, database) = (dialog.data_source(), dialog.chosen_database());
                    self.restore_dialog = None;
                    self.open_restore_file(id, database, file);
                }
            }
            Some(RestoreAction::Start(request)) => {
                self.restore_dialog = None;
                let Some(entry) = self.state.data_source(request.data_source) else {
                    return;
                };
                let SessionState::Connected(server) = &entry.session else {
                    return;
                };
                let (server, name) = (server.clone(), entry.data_source.name.clone());
                let file = request
                    .file
                    .file_name()
                    .map(|file| file.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let run = self.new_dump_run();
                self.restoring.insert(run, request.data_source);
                self.background_runs
                    .restore(run, format!("{file} into {name}"));
                let programs = self.dump_programs();
                self.send(Command::StartRestore(Box::new(RestoreRun {
                    run,
                    request,
                    server,
                    programs,
                })));
            }
            Some(RestoreAction::Close) => self.restore_dialog = None,
            None => {}
        }
    }

    fn open_restore_file(&mut self, id: DataSourceId, database: Option<String>, file: PathBuf) {
        let programs = self.dump_programs();
        let Some(entry) = self.state.data_source(id) else {
            return;
        };
        if let Some((dialog, command)) = RestoreDialog::open(entry, database, file, programs) {
            self.restore_dialog = Some(dialog);
            self.send(command);
        }
    }

    fn show_saved_dumps_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.saved_dumps_dialog else {
            return;
        };
        match dialog.show(ctx) {
            Some(SavedDumpsAction::Send(command)) => self.send(*command),
            Some(SavedDumpsAction::Close) => self.saved_dumps_dialog = None,
            None => {}
        }
    }

    /// A restore that worked made or changed a database: the explorer shows it.
    fn refresh_after_restore(&mut self, event: &Event) {
        let Event::RestoreEnded { run, result } = event else {
            return;
        };
        let Some(id) = self.restoring.remove(run) else {
            return;
        };
        if result.is_ok() {
            let root = CatalogPath::root();
            let needs_loading = self
                .state
                .catalog_mut(id)
                .is_some_and(|catalog| catalog.refresh(&root));
            self.load_children_if(needs_loading, id, root);
        }
    }

    /// Asks for a CSV file, then opens the dialog that imports it into the table at `path`.
    fn open_csv_import(&mut self, id: DataSourceId, path: &CatalogPath) {
        let Some(file) = (self.pick_csv_file)() else {
            return;
        };
        let opened = self
            .state
            .data_source(id)
            .and_then(|entry| CsvImportDialog::open(&entry.data_source, path, file));
        if let Some((dialog, describe)) = opened {
            self.csv_import = Some(dialog);
            self.send(describe);
        }
    }

    fn show_csv_import(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.csv_import else {
            return;
        };
        match dialog.show(ctx) {
            Some(CsvImportAction::ChooseFile) => {
                if let Some(file) = (self.pick_csv_file)() {
                    dialog.set_file(file);
                }
            }
            Some(CsvImportAction::Import {
                data_source,
                import,
                table,
            }) => {
                self.csv_import = None;
                self.background_runs.csv_import(data_source, table);
                self.send(Command::ImportRows {
                    data_source,
                    import,
                });
            }
            Some(CsvImportAction::Close) => self.csv_import = None,
            None => {}
        }
    }

    fn show_import_dialog(&mut self, ctx: &egui::Context) {
        match self
            .import_dialog
            .as_mut()
            .and_then(|dialog| dialog.show(ctx))
        {
            Some(ImportAction::Apply(plan)) => self.send(Command::ApplyImport(plan)),
            Some(ImportAction::Close) => self.import_dialog = None,
            None => {}
        }
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        if self.about_open && about_dialog::show(ctx) {
            self.about_open = false;
        }
    }

    fn show_folder_notice(&mut self, ctx: &egui::Context) {
        if self
            .folder_notice
            .as_ref()
            .is_some_and(|notice| notice.show(ctx))
        {
            self.folder_notice = None;
        }
    }

    fn show_update_dialog(&mut self, ctx: &egui::Context) {
        if !self.updates.dialog_open {
            return;
        }
        match update_dialog::show(ctx, &self.updates) {
            Some(UpdateAction::Close) => self.updates.dialog_open = false,
            Some(UpdateAction::Install) => {
                let install = self.updates.install();
                self.send_if(install);
            }
            // Quits the usual way, so open transactions are still confirmed first; `main`
            // starts the installed copy, or the Windows installer, once this one has stopped.
            Some(UpdateAction::Restart) if self.updates.request_restart() => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(UpdateAction::Restart) | None => {}
        }
    }

    /// The console in the dock's focused tab, if that is a console.
    fn focused_report(&mut self) -> Option<dbrover_store::ReportName> {
        match self.dock.find_active_focused() {
            Some((_, Tab::Report(name))) => Some(name.clone()),
            _ => None,
        }
    }

    fn focused_console(&mut self) -> Option<ConsoleKey> {
        match self.dock.find_active_focused() {
            Some((_, Tab::QueryConsole(key))) => Some(key.clone()),
            _ => None,
        }
    }

    fn handle_settings_action(&mut self, action: SettingsAction, ctx: &egui::Context) {
        match action {
            SettingsAction::SaveMcpDefaults(defaults) => {
                self.send(Command::SaveMcpDefaults(defaults));
            }
            SettingsAction::Save(settings) => {
                let trusted = newly_set_programs(&self.settings.settings().dumps, &settings.dumps);
                self.settings.set((*settings).clone());
                self.send(Command::SaveSettings(*settings));
                self.send_all(trusted.into_iter().map(Command::TrustCommand));
            }
            SettingsAction::Reload => self.send(Command::ReloadSettings),
            SettingsAction::KeepMine => {
                let commands = self.settings.keep_mine();
                self.send_all(commands);
            }
            SettingsAction::Theme(preference) => {
                self.run_command(AppCommand::Theme(preference), ctx)
            }
            SettingsAction::ReloadKeymap => self.send(Command::ReloadKeymap),
            SettingsAction::CreateKeymap => self.send(Command::CreateKeymap {
                text: keymap::template(),
            }),
            SettingsAction::ReloadCustomFiles => self.send(Command::ReloadCustomFiles),
            SettingsAction::CreateExports => self.send(Command::CreateCustomFile {
                kind: CustomFileKind::Exports,
                text: custom_exports::TEMPLATE.to_owned(),
            }),
            SettingsAction::CreateActions => self.send(Command::CreateCustomFile {
                kind: CustomFileKind::Actions,
                text: custom_actions::TEMPLATE.to_owned(),
            }),
            SettingsAction::SaveProject {
                id,
                mcp_enabled,
                overrides,
            } => self.send(Command::SaveProjectMcp {
                id,
                mcp_enabled,
                overrides,
            }),
            SettingsAction::CopyMcpConfiguration(id) => self.copy_mcp_configuration(id, ctx),
            SettingsAction::SettingsFolder(request) => self.ask_to_switch_folder(request),
        }
    }

    /// Opens the window that confirms switching to the folder picked, or the default one.
    fn ask_to_switch_folder(&mut self, request: FolderRequest) {
        let Some(in_use) = &mut self.folder_in_use else {
            return;
        };
        let folder = match request {
            FolderRequest::Choose => (self.pick_settings_folder)(&in_use.folders.settings),
            FolderRequest::UseDefault => Some(in_use.default_settings.clone()),
            FolderRequest::AddGitignore => {
                folder_switch::add_history_gitignore(&in_use.folders.settings);
                in_use.git = dbrover_store::GitStatus::of(&in_use.folders.settings);
                None
            }
        };
        if let Some(folder) = folder {
            self.folder_switch = Some(in_use.switch_to(folder));
        }
    }

    fn show_folder_switch(&mut self, ctx: &egui::Context) {
        let (Some(switch), Some(in_use)) = (&mut self.folder_switch, &self.folder_in_use) else {
            return;
        };
        match switch.show(ctx, &in_use.folders.settings) {
            Some(SwitchAction::Cancel) => self.folder_switch = None,
            // Quits the usual way, so unsaved consoles and open transactions are dealt with
            // first; `on_exit` saves the choice once everything is written.
            Some(SwitchAction::Restart(pending)) => {
                self.folder_switch = None;
                self.pending_switch = Some(pending);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    /// Saves a confirmed switch for the next start, and starts DbRover again to make it.
    fn save_pending_switch(&mut self) {
        let (Some(pending), Some(in_use)) = (self.pending_switch.take(), &self.folder_in_use)
        else {
            return;
        };
        match in_use.save(&pending) {
            Ok(()) => {
                tracing::info!(
                    "switching the settings folder to {}",
                    pending.folder.display()
                );
                // A folder about to receive a copy must stay empty for it; the next start
                // writes the file once the copy is in (`Session::add_gitignore_if_new`).
                if pending.copy_from.is_none() {
                    folder_switch::add_history_gitignore(&pending.folder);
                }
                relaunch::request(Restart::Relaunch);
            }
            Err(error) => tracing::error!(
                "could not switch the settings folder: {}",
                dbrover_core::describe_error(&error)
            ),
        }
    }

    /// Puts the entry an MCP client needs for the project on the clipboard, naming the
    /// settings folder when the client couldn't find it by itself.
    fn copy_mcp_configuration(&self, id: ProjectId, ctx: &egui::Context) {
        if let Some(project) = self.state.projects.get(id) {
            mcp_client_config::copy(ctx, &project.slug, self.mcp_config_dir.as_deref());
        }
    }

    /// Opens the Settings tab, or brings it to the front, on `page`.
    fn open_settings_page(&mut self, page: Page) {
        self.settings_tab.show_page(page);
        workspace::open_settings_tab(&mut self.dock);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let palette = &Palette::for_visuals(ui.visuals());
        ui.horizontal(|ui| {
            // The version goes in first, from the right, and the other items get what is left
            // and are clipped to it, so a narrow window cuts them off rather than the version.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if version_label(ui, palette).clicked() {
                    self.about_open = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.shrink_clip_rect(ui.max_rect());
                    self.status_items(ui, palette);
                });
            });
        });
    }

    fn status_items(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let dot = match self.state.engine_status {
            EngineStatus::Starting => palette.warning,
            EngineStatus::Running => palette.success,
            EngineStatus::Stopped => palette.error,
        };
        ui.label(RichText::new("●").small().color(dot));
        ui.label(
            RichText::new(format!(
                "Engine {} · {} connected",
                self.state.engine_status.label(),
                self.state.connected_count()
            ))
            .small()
            .color(palette.text_weak),
        );
        self.problem_links(ui, palette.warning);
        let stops = self.command_runs.status(ui, palette);
        self.send_all(stops);
        let cancels = self.background_runs.status(ui, palette);
        self.send_all(cancels);
        if let Some(problem) = &self.action_problem
            && ui
                .link(RichText::new(problem).small().color(palette.error))
                .on_hover_text("Dismiss")
                .clicked()
        {
            self.action_problem = None;
        }
        if let Some(notice) = &self.snapshot_notice {
            let (text, color) = match notice {
                Ok(path) => (
                    format!("Schema snapshot saved to {}", path.display()),
                    palette.primary,
                ),
                Err(error) => (
                    format!("The schema snapshot wasn't saved: {error}"),
                    palette.error,
                ),
            };
            if ui
                .link(RichText::new(text).small().color(color))
                .on_hover_text("Dismiss")
                .clicked()
            {
                self.snapshot_notice = None;
            }
        }
        if let Some(notice) = &self.ddl_notice {
            let (text, color) = match notice {
                Ok(text) => (text.clone(), palette.primary),
                Err(error) => (format!("The DDL wasn't saved: {error}"), palette.error),
            };
            if ui
                .link(RichText::new(text).small().color(color))
                .on_hover_text("Dismiss")
                .clicked()
            {
                self.ddl_notice = None;
            }
        }
        if let Some(notice) = self.updates.notice()
            && ui
                .link(RichText::new(notice).small().color(palette.primary))
                .clicked()
        {
            self.updates.dialog_open = true;
        }
    }

    /// A link per config file with problems, opening the Settings page that lists them.
    fn problem_links(&mut self, ui: &mut egui::Ui, color: egui::Color32) {
        let keymap = self.keymap.problems().len();
        if keymap > 0 && widgets::problems_link(ui, "keymap.toml", keymap, color).clicked() {
            self.open_settings_page(Page::Keymap);
        }
        for kind in CustomFileKind::ALL {
            let count = self.custom_files.problems(kind).len();
            if count > 0 && widgets::problems_link(ui, kind.file_name(), count, color).clicked() {
                self.open_settings_page(Page::of_file(kind));
            }
        }
    }
}

/// The running release, such as `v0.21.0`, in the status bar's corner; clicking it opens About.
fn version_label(ui: &mut egui::Ui, palette: &Palette) -> egui::Response {
    let text = RichText::new(format!("v{}", version::VERSION))
        .small()
        .color(palette.text_weak);
    ui.add(egui::Label::new(text).sense(Sense::click()))
        .on_hover_text("About DbRover")
}

impl eframe::App for DbRoverApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let chosen = self
            .native_menu
            .as_mut()
            .map(NativeMenu::drain)
            .unwrap_or_default();
        for chosen in chosen {
            match chosen {
                Chosen::Command(command) => self.run_command(command, ctx),
                Chosen::Input(events) => raw_input.events.extend(events),
            }
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_native_menu(ctx);
        if let Some(look) = &mut self.system_look {
            look.follow(ctx);
        }
        self.maximize_window_once(ctx);
        self.drain_engine_events();
        self.exchange_map_tiles(ctx);
        let report_settings = &self.settings.settings().reports;
        self.reports
            .use_work_folder(report_settings.work_folder.as_deref());
        let record = self.reports.poll(reports::runs_kept(report_settings));
        self.send_if(record);
        self.reports.poll_explain();
        if let Some(text) = self.copied_by_program.take() {
            ctx.copy_text(text);
        }
        self.filter_paged_levels(ctx);
        if std::mem::take(&mut self.theme_changed) {
            theme::install_palettes(ctx, self.custom_files.palettes());
        }
        self.log_console.drain();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.app_shortcuts(&ctx);
        self.show_quick_open(&ctx);
        self.custom_action_shortcuts(&ctx);
        self.custom_format_shortcuts(&ctx);
        self.program_shortcuts(&ctx);
        self.open_dropped_files(&ctx);
        // The base colour shows in the gaps between the dock's islands.
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        let bar = Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(Margin::symmetric(10, 2));
        self.top_strip(ui, bar);
        egui::Panel::bottom("status_bar")
            .frame(bar)
            .show(ui, |ui| self.status_bar(ui));

        let mut explorer_actions = Vec::new();
        let mut console_actions = Vec::new();
        let mut close_requests = Vec::new();
        let mut report_close_requests = Vec::new();
        let mut settings_actions = Vec::new();
        let mut diagram_actions = Vec::new();
        let mut report_actions = Vec::new();
        let mut history_actions = Vec::new();
        let mut definition_actions = Vec::new();
        let mut generate_actions = Vec::new();
        let mut compare_actions = Vec::new();
        let mut activity_actions = Vec::new();
        let mut search_actions = Vec::new();
        let console_titles = self.consoles.titles();
        let report_sources: Vec<dbrover_core::DataSource> = self
            .state
            .data_sources
            .entries()
            .iter()
            .map(|entry| entry.data_source.clone())
            .collect();
        let palette = &Palette::for_visuals(ui.visuals());
        let lint = self.settings.lint_options();
        let (open_consoles, saved_consoles, recent_completions) =
            self.consoles.open_and_saved_mut();
        DockArea::new(&mut self.dock)
            .style(theme::dock_style(ui.style()))
            // Calmer tab bars: tabs close one at a time, and panels don't fold away.
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_inside(
                ui,
                &mut Panels {
                    palette,
                    log_console: &mut self.log_console,
                    data_sources: &self.state.data_sources,
                    projects: self.state.projects.projects(),
                    saved_consoles,
                    explorer_options: &mut self.explorer_options,
                    custom_actions: self.custom_files.actions(),
                    custom_formats: self.custom_files.exports(),
                    snippets: self.custom_files.snippets(),
                    explorer_actions: &mut explorer_actions,
                    consoles: open_consoles,
                    keymap: &self.keymap,
                    keymap_path: self.keymap_path.as_deref(),
                    custom_files: &self.custom_files,
                    command_runs: &self.command_runs,
                    mcp_defaults_saved: &self.state.mcp_defaults,
                    mcp_held_back: &self.state.held_back.mcp,
                    lint: &lint,
                    recent_completions,
                    console_actions: &mut console_actions,
                    close_requests: &mut close_requests,
                    report_close_requests: &mut report_close_requests,
                    settings_tab: &mut self.settings_tab,
                    settings: &self.settings,
                    mcp_defaults: &mut self.mcp_defaults,
                    folder_in_use: self.folder_in_use.as_ref(),
                    settings_actions: &mut settings_actions,
                    diagrams: &mut self.diagrams,
                    diagram_actions: &mut diagram_actions,
                    reports: &mut self.reports,
                    query_folders: &self.query_folders,
                    report_sources: &report_sources,
                    report_actions: &mut report_actions,
                    history: &mut self.history,
                    history_actions: &mut history_actions,
                    definitions: &mut self.definitions,
                    definition_actions: &mut definition_actions,
                    generate: &mut self.generate,
                    generate_actions: &mut generate_actions,
                    compares: &mut self.compares,
                    compare_actions: &mut compare_actions,
                    activity: &mut self.activity,
                    activity_actions: &mut activity_actions,
                    search: &mut self.search,
                    search_actions: &mut search_actions,
                    console_titles: &console_titles,
                },
            );
        if let Some(text) = self.clipboard.take() {
            ctx.copy_text(text);
        }
        for action in explorer_actions {
            self.handle_explorer_action(action, &ctx);
        }
        for action in settings_actions {
            self.handle_settings_action(action, &ctx);
        }
        let saved_to_run = std::mem::take(&mut self.reports_to_run);
        for action in report_actions
            .into_iter()
            .chain(saved_to_run.into_iter().map(ReportAction::Run))
        {
            self.handle_report_action(action, &ctx);
        }
        for action in diagram_actions {
            self.handle_diagram_action(action);
        }
        for (data_source, action) in history_actions {
            self.handle_history_action(data_source, action);
        }
        for action in definition_actions {
            self.handle_definition_action(action);
        }
        for action in generate_actions {
            self.handle_generate_action(action);
        }
        for action in compare_actions {
            self.handle_compare_action(action);
        }
        for action in activity_actions {
            self.handle_activity_action(action, &ctx);
        }
        let closed = self.activity.take_closed();
        self.send_all(closed);
        for action in search_actions {
            self.handle_search_action(action, &ctx);
        }
        let closed = self.search.take_closed();
        self.send_all(closed);
        for (console, action) in console_actions {
            match action {
                ConsoleAction::ShowHistory => self.open_history(console),
                ConsoleAction::SearchData => {
                    self.open_search(console.data_source, CatalogPath::root());
                }
                ConsoleAction::OpenExportDialog => self.open_export_dialog(console),
                ConsoleAction::RunToFile => self.open_run_to_file(console),
                ConsoleAction::Copy(copy) => self.copy_cells(&console, copy, &ctx),
                ConsoleAction::OpenRows(rows) => self.open_rows(&console, &rows),
                ConsoleAction::ExportChart(format) => self.export_chart(&console, format),
                ConsoleAction::ReadValue(address) => {
                    let limit = self.settings.settings().grid.read_for_panel();
                    let command = self.consoles.read_value(&console, address, limit);
                    self.send_if(command);
                }
                ConsoleAction::SaveValue { file_name, bytes } => {
                    self.save_value(&console, &file_name, bytes);
                }
                ConsoleAction::LoadValue(at) => self.load_value(&console, at),
                ConsoleAction::Editor(request) => {
                    self.editor_request(UnsavedFile::Console(console), request, &ctx);
                }
                ConsoleAction::RunAction(action, cells) => {
                    self.run_action(&action, console.data_source, &Subject::Cells(cells));
                }
                ConsoleAction::LoadCatalog(paths) => self.load_catalog(console.data_source, paths),
                ConsoleAction::Format(scope) => {
                    self.consoles
                        .format(&console, scope, &self.settings.format_options());
                }
                action => {
                    let command = self.consoles.handle(&console, action);
                    self.send_if(command);
                }
            }
        }
        for console in close_requests {
            self.request_close(Closing::Console(console), &ctx);
        }
        for report in report_close_requests {
            self.request_close(Closing::Report(report), &ctx);
        }
        self.show_unsaved_confirmation(&ctx);
        self.close_once_saved_all(&ctx);
        self.confirm_quit(&ctx);
        self.show_rollback_confirmation(&ctx);

        self.save_consoles(&ctx);
        self.save_diagrams(&ctx);
        self.check_sql_files(&ctx);
        self.remember_focused_console();
        self.show_open_file_dialog(&ctx);
        self.show_new_query_dialog(&ctx);
        let given = self.consoles.show_parameters_dialog(&ctx);
        self.send_if(given);
        let confirmed = self.consoles.show_hazard_confirmation(&ctx);
        self.send_if(confirmed);
        self.show_data_source_dialog(&ctx);
        self.show_delete_confirmation(&ctx);
        self.show_project_dialog(&ctx);
        self.show_ddl_rules_dialog(&ctx);
        self.show_rename_report_dialog(&ctx);
        self.show_delete_project_confirmation(&ctx);
        self.show_object_dialog(&ctx);
        self.show_password_prompt(&ctx);
        self.show_host_key_prompt(&ctx);
        self.show_password_command_prompt(&ctx);
        self.show_settings_prompt(&ctx);
        self.show_export_sources_dialog(&ctx);
        self.show_export_dialog(&ctx);
        self.show_import_dialog(&ctx);
        self.show_csv_import(&ctx);
        self.show_dump_dialog(&ctx);
        self.show_restore_dialog(&ctx);
        self.show_saved_dumps_dialog(&ctx);
        self.show_diagram_dialog(&ctx);
        let commands = self.command_runs.show(&ctx);
        self.send_all(commands);
        self.show_about(&ctx);
        self.show_folder_notice(&ctx);
        self.show_folder_switch(&ctx);
        self.show_update_dialog(&ctx);

        // Entries logged on the UI thread don't wake the UI (see `UiWaker`), so collect any
        // logged during this frame and ask for one more frame to show them.
        if self.log_console.drain() {
            ctx.request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, LAYOUT_STORAGE_KEY, &self.dock);
        eframe::set_value(
            storage,
            sql_files::STORAGE_KEY,
            &self.sql_files.remembered(self.consoles.files()),
        );
        eframe::set_value(storage, export_dialog::STORAGE_KEY, &self.export_choices);
        eframe::set_value(
            storage,
            quick_open::STORAGE_KEY,
            self.quick_open.picked_lately(),
        );
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Sent before the engine stops: it handles every queued command before shutting down.
        let unsaved = self.consoles.unsaved();
        self.send_all(unsaved);
        let unsaved = self.diagrams.unsaved();
        self.send_all(unsaved);
        self.shut_down_engine();
        if let Some(restart) = self.updates.restart_after_quit() {
            relaunch::request(restart.clone());
        }
        self.save_pending_switch();
    }
}

/// Lets the engine wake egui without depending on it.
struct EguiRepaint(egui::Context);

impl Repaint for EguiRepaint {
    fn request_repaint(&self) {
        self.0.request_repaint();
    }
}

/// Asks where a dump goes, starting from the file suggested.
type PickDumpFile = dyn Fn(&Path) -> Option<PathBuf>;
/// The dump programs whose path was typed in **Settings › Dumps**, trusted to run as they are
/// saved: a path that arrived in a copied or synced `settings.toml` isn't, until set here.
fn newly_set_programs(
    before: &dbrover_store::DumpSettings,
    after: &dbrover_store::DumpSettings,
) -> Vec<dbrover_store::TrustedCommand> {
    after
        .programs
        .iter()
        .filter(|(key, path)| before.programs.get(*key) != Some(*path))
        .map(|(key, path)| dbrover_store::TrustedCommand::dump_program(key, path))
        .collect()
}

#[cfg(test)]
mod tests {
    mod actions;
    mod activity;
    mod charts;
    mod commands;
    mod comments;
    mod customisation;
    mod definitions;
    mod diagrams;
    mod dumps;
    mod editor_ergonomics;
    mod exports;
    mod files;
    mod find;
    mod generate_ddl;
    mod grid;
    mod held_back;
    mod history;
    mod menus;
    mod modify_table;
    mod outside_changes;
    mod panes;
    mod parameters;
    mod password_commands;
    mod plans;
    mod projects;
    mod query_folders;
    mod quick_open;
    mod reports;
    mod schema_compare;
    mod search;
    mod settings;
    mod settings_prompt;
    mod title_bar;
    mod vim;

    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use dbrover_core::{DataSourceId, Password};
    use dbrover_store::{
        AcceptedSettingsFile, ConsoleFiles, ConsoleName, CustomFiles, DataSourceFile, HistoryFile,
        KeymapFile, ProjectFile, Secret, SecretError, SecretStore, SettingsFile,
        TrustedCommandsFile,
    };
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;
    use crate::log_console;
    use crate::test_support::{FixedReleases, step_until, step_until_visible};

    const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

    /// The tests never need a password, and must not touch the real keychain.
    struct NoSecrets;

    impl SecretStore for NoSecrets {
        fn get(&self, _: DataSourceId, _: Secret) -> Result<Option<Password>, SecretError> {
            Ok(None)
        }

        fn set(&self, _: DataSourceId, _: Secret, _: &Password) -> Result<(), SecretError> {
            Ok(())
        }

        fn delete(&self, _: DataSourceId, _: Secret) -> Result<(), SecretError> {
            Ok(())
        }
    }

    fn engine_config(dir: &Path) -> EngineConfig {
        engine_config_with_releases(dir, FixedReleases::current())
    }

    fn engine_config_with_releases(dir: &Path, releases: FixedReleases) -> EngineConfig {
        EngineConfig {
            data_sources: DataSourceFile::new(dir.join("data_sources.toml")),
            projects: ProjectFile::new(dir.join("projects.toml")),
            secrets: Arc::new(NoSecrets),
            consoles: ConsoleFiles::new(dir.join("consoles")),
            diagrams: dbrover_store::DiagramFiles::new(dir.join("diagrams")),
            history: HistoryFile::new(dir.join("history.sqlite")),
            keymap: KeymapFile::new(dir.join("keymap.toml")),
            settings: SettingsFile::new(dir.join("settings.toml")),
            custom_files: CustomFiles::new(dir),
            trusted_commands: TrustedCommandsFile::new(dir.join("trusted_commands.toml")),
            accepted_settings: AcceptedSettingsFile::new(dir.join("accepted_settings.toml")),
            programs: Arc::new(crate::test_support::ScriptedPrograms),
            releases: Arc::new(releases),
            updater: Arc::new(crate::test_support::FakeInstaller::default()),
            tiles: Arc::new(crate::test_support::FakeTiles),
            known_hosts: dir.join("known_hosts"),
            idle_ping_after: dbrover_engine::IDLE_PING_AFTER,
        }
    }

    /// The app's own default window size, so tests see the layout a new user sees. At
    /// egui_kittest's 800x600 the console is too narrow for the results summary row.
    fn harness_at_default_size() -> egui_kittest::HarnessBuilder<DbRoverApp> {
        Harness::builder()
            .with_size(crate::DEFAULT_WINDOW_SIZE)
            .with_max_steps(crate::test_support::MAX_STEPS)
    }

    fn start_app(dir: &Path, log_feed: LogFeed) -> Harness<'static, DbRoverApp> {
        let config = engine_config(dir);
        let mut harness = harness_at_default_size()
            .build_eframe(|cc| DbRoverApp::new(cc, log_feed, config).unwrap());
        crate::test_support::wait_for_startup(&mut harness);
        harness
    }

    /// What `git checkout` in a terminal looks like to the app: the window loses the focus, and
    /// gets it back.
    fn switch_away_and_back(harness: &mut Harness<'_, DbRoverApp>) {
        for focused in [false, true] {
            harness
                .input_mut()
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(focused);
            harness.step();
        }
    }

    /// Saves one SQLite data source named `shop`, over a database with `schema`.
    fn save_shop(dir: &Path, schema: &str) -> dbrover_core::DataSource {
        let database = dir.join("shop.db");
        rusqlite::Connection::open(&database)
            .unwrap()
            .execute_batch(schema)
            .unwrap();
        let data_source = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "shop".to_owned(),
            color: None,
            safety: dbrover_core::SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: dbrover_core::ConnectionConfig::Sqlite(dbrover_core::SqliteConfig {
                path: database,
                read_only: false,
            }),
        };
        DataSourceFile::new(dir.join("data_sources.toml"))
            .save(std::slice::from_ref(&data_source))
            .unwrap();
        data_source
    }

    #[test]
    fn shows_every_panel_the_engine_status_and_log_entries() {
        let dir = tempfile::tempdir().unwrap();
        let (layer, feed) = log_console::pipeline();
        // Thread-local, so it only captures events logged on this (the UI) thread.
        let _subscriber =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
        tracing::info!("logged before the window opened");

        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Engine running");
        step_until_visible(&mut harness, "No data sources yet.");

        // egui_dock doesn't expose tab titles to accessibility, so check each panel's content.
        harness.get_by_label_contains("Welcome to DbRover");
        harness.get_by_label_contains("logged before the window opened");
    }

    /// The version sits in the status bar's right corner, stays there when the window is too
    /// narrow for every status item, and opens About when clicked.
    #[test]
    fn shows_the_version_in_the_status_bar_corner() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Engine running");
        let label = format!("v{}", version::VERSION);

        // At 230 points "Engine running · 0 connected" no longer fits beside the version.
        for width in [crate::DEFAULT_WINDOW_SIZE[0], 230.0] {
            harness.set_size(egui::vec2(width, crate::DEFAULT_WINDOW_SIZE[1]));
            harness.run_steps(2);
            let corner = harness.get_by_label(&label).rect();
            assert!(
                corner.right() <= width && corner.right() > width - 40.0,
                "at {width} wide, {corner:?} is not at the right edge"
            );
            assert!(corner.bottom() > crate::DEFAULT_WINDOW_SIZE[1] - 30.0);
        }

        harness.get_by_label(&label).click();
        step_until_visible(&mut harness, &format!("Version {}", version::VERSION));
    }

    #[test]
    fn adds_a_sqlite_data_source_through_the_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("chinook.db");
        rusqlite::Connection::open(&database).unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        // The explorer's toolbar and the Welcome tab both offer it; either opens the menu.
        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("SQLite").click();
        harness.run();
        // The native open and save dialogs can't be driven headlessly; check they're offered.
        harness.get_by_label("Browse…");
        harness.get_by_label("New…");
        let file_field = harness.get_by_role_and_label(Role::TextInput, "File");
        file_field.focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "File")
            .type_text(&database.display().to_string());
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand chinook.db");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "chinook.db");
    }

    /// A managed service from **New data source › Microsoft Azure** (C1f): its engine's dialog
    /// with the service's port, TLS mode and sign-in, the host typed naming the service.
    #[test]
    fn adds_a_cloud_service_data_source_from_its_preset() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label_contains("Microsoft Azure").hover();
        step_until_visible(&mut harness, "Microsoft Fabric");
        harness.get_by_label("Microsoft Fabric").click();
        harness.run();
        harness.get_by_label_contains("New SQL Server data source");
        harness.get_by_label_contains("Signs in only with Microsoft Entra ID");
        for (field, text) in [
            ("Host", "abc123.datawarehouse.fabric.microsoft.com"),
            ("Database", "sales"),
            ("User", "analyst@contoso.com"),
        ] {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .type_text(text);
            harness.run();
        }
        harness.get_by_label("Save").click();

        step_until_visible(
            &mut harness,
            "Expand sales@abc123.datawarehouse.fabric.microsoft.com",
        );
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::SqlServer(config) = &saved.config else {
            panic!("expected a SQL Server data source, got {saved:?}");
        };
        let server = &config.server;
        assert_eq!(server.port, 1433.into());
        assert_eq!(
            server.tls,
            dbrover_core::TlsMode::VerifyFull { ca_file: None }
        );
        assert!(matches!(
            server.cloud_sign_in,
            Some(dbrover_core::CloudSignIn::Entra { .. })
        ));
    }

    /// Amazon Athena from **New data source › Amazon Web Services** (C3): a profile, a region,
    /// the workgroup left at `primary`, and an output location for results.
    #[test]
    fn adds_an_athena_data_source_from_the_aws_menu() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label_contains("Amazon Web Services").hover();
        step_until_visible(&mut harness, "Amazon RDS");
        harness.get_by_label("Amazon Athena").click();
        harness.run();
        harness.get_by_label_contains("New Amazon Athena data source");
        for (field, text) in [
            ("Profile", "analytics"),
            ("Region", "eu-west-1"),
            ("Database", "sales"),
            ("Output location", "s3://dbrover-results/athena/"),
        ] {
            harness.get_by_label(field).focus();
            harness.run();
            harness.get_by_label(field).type_text(text);
            harness.run();
        }
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand primary@eu-west-1");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::Athena(dbrover_core::AthenaConfig {
                profile: "analytics".to_owned(),
                region: "eu-west-1".to_owned(),
                database: "sales".to_owned(),
                output_location: "s3://dbrover-results/athena/".to_owned(),
                ..dbrover_core::AthenaConfig::default()
            })
        );
    }

    /// BigQuery from **New data source › Google Cloud** (C4): a project, a dataset and a public
    /// project to show, signed in with Application Default Credentials, asking above 1 GB.
    #[test]
    fn adds_a_bigquery_data_source_from_the_google_cloud_menu() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label_contains("Google Cloud").hover();
        step_until_visible(&mut harness, "Cloud SQL for PostgreSQL");
        harness.get_by_label("BigQuery").click();
        harness.run();
        harness.get_by_label_contains("New BigQuery data source");
        harness.get_by_label_contains("Application Default Credentials");
        for (field, text) in [
            ("Project", "analytics"),
            ("Dataset", "sales"),
            ("Other projects", "bigquery-public-data"),
        ] {
            harness.get_by_label(field).focus();
            harness.run();
            harness.get_by_label(field).type_text(text);
            harness.run();
        }
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand analytics");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::BigQuery(dbrover_core::BigQueryConfig {
                project: "analytics".to_owned(),
                dataset: "sales".to_owned(),
                other_projects: vec!["bigquery-public-data".to_owned()],
                cost_guard: dbrover_core::CostGuard {
                    ask_above_bytes: Some(dbrover_core::ByteCount(1_000_000_000)),
                    ..dbrover_core::CostGuard::default()
                },
                ..dbrover_core::BigQueryConfig::default()
            })
        );
    }

    /// A Trino data source (C3): the catalog in the database's place, a schema, and Presto's
    /// headers chosen.
    #[test]
    fn adds_a_trino_data_source_with_a_catalog_schema_and_protocol() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("Trino / Presto").click();
        harness.run();
        harness.get_by_label_contains("New Trino / Presto data source");
        for (field, text) in [("Catalog", "hive"), ("Schema", "sales")] {
            harness.get_by_label(field).focus();
            harness.run();
            harness.get_by_label(field).type_text(text);
            harness.run();
        }
        harness.get_by_label("Presto").click();
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand hive@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Trino(config) = &saved.config else {
            panic!("expected a Trino data source, got {saved:?}");
        };
        assert_eq!(
            (
                config.server.port.clone(),
                config.server.database.as_str(),
                config.server.user.as_str(),
                config.schema.as_str(),
                config.protocol,
            ),
            (
                8080.into(),
                "hive",
                "trino",
                "sales",
                dbrover_core::TrinoProtocol::Presto
            )
        );
    }

    /// Snowflake from **New data source › Other cloud services** (C5): refused without its key
    /// file, then saved as typed, with the 10-minute limit a new one starts with.
    #[test]
    fn adds_a_snowflake_data_source_from_the_other_cloud_services_menu() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness
            .get_by_label_contains("Other cloud services")
            .hover();
        step_until_visible(&mut harness, "Snowflake");
        // The submenu opens below the window's edge and is moved up to fit on the next frame:
        // click it where it settles.
        harness.run();
        harness.get_by_label("Snowflake").click();
        harness.run();
        harness.get_by_label_contains("New Snowflake data source");
        for (field, text) in [
            ("Account", "myorg-analytics"),
            ("User", "JANE"),
            ("Warehouse", "ANALYTICS_WH"),
        ] {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .type_text(text);
            harness.run();
        }
        harness.get_by_label("Save").click();
        harness.run();
        step_until_visible(
            &mut harness,
            "Private key file is required to sign in with a key pair.",
        );
        harness
            .get_by_role_and_label(Role::TextInput, "Private key file")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Private key file")
            .type_text("/keys/rsa_key.p8");
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand myorg-analytics");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::Snowflake(dbrover_core::SnowflakeConfig {
                account: "myorg-analytics".to_owned(),
                user: "JANE".to_owned(),
                sign_in: dbrover_core::SnowflakeSignIn::KeyPair {
                    private_key_file: "/keys/rsa_key.p8".into(),
                },
                warehouse: "ANALYTICS_WH".to_owned(),
                cost_guard: dbrover_core::CostGuard {
                    stop_after: dbrover_core::TimeLimit::from_seconds(600),
                    ..dbrover_core::CostGuard::default()
                },
                ..dbrover_core::SnowflakeConfig::default()
            })
        );
    }

    /// Databricks from **New data source › Other cloud services** (C6): refused without its
    /// warehouse, then as a service principal without its client ID, then saved as typed, the
    /// warehouse's HTTP path as its id, with the 10-minute limit a new one starts with.
    #[test]
    fn adds_a_databricks_data_source_from_the_other_cloud_services_menu() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness
            .get_by_label_contains("Other cloud services")
            .hover();
        step_until_visible(&mut harness, "Databricks");
        // The submenu opens below the window's edge and is moved up to fit on the next frame:
        // click it where it settles.
        harness.run();
        harness.get_by_label("Databricks").click();
        harness.run();
        harness.get_by_label_contains("New Databricks data source");
        let type_into = |harness: &mut Harness<'_, DbRoverApp>, field: &str, text: &str| {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .type_text(text);
            harness.run();
        };
        type_into(
            &mut harness,
            "Host",
            "dbc-a1b2c3d4-e5f6.cloud.databricks.com",
        );
        harness.get_by_label("Save").click();
        harness.run();
        step_until_visible(
            &mut harness,
            "SQL warehouse is required: Databricks runs every statement on one.",
        );
        type_into(
            &mut harness,
            "SQL warehouse",
            "/sql/1.0/warehouses/abc123def456",
        );
        harness.get_by_label("Service principal").click();
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        step_until_visible(
            &mut harness,
            "Client ID is required to sign in as a service principal.",
        );
        type_into(&mut harness, "Client ID", "a1b2-client");
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand dbc-a1b2c3d4-e5f6");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::Databricks(dbrover_core::DatabricksConfig {
                host: "dbc-a1b2c3d4-e5f6.cloud.databricks.com".to_owned(),
                sign_in: dbrover_core::DatabricksSignIn::ServicePrincipal {
                    client_id: "a1b2-client".to_owned(),
                },
                warehouse: "abc123def456".to_owned(),
                cost_guard: dbrover_core::CostGuard {
                    stop_after: dbrover_core::TimeLimit::from_seconds(600),
                    ..dbrover_core::CostGuard::default()
                },
                ..dbrover_core::DatabricksConfig::default()
            })
        );
    }

    /// Opens **New data source › Amazon Web Services › Amazon Redshift**, types the host and
    /// user, and chooses AWS IAM (C7g).
    fn new_redshift_signed_in_with_aws(harness: &mut Harness<'_, DbRoverApp>, host: &str) {
        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label_contains("Amazon Web Services").hover();
        step_until_visible(harness, "Amazon Redshift");
        harness.get_by_label("Amazon Redshift").click();
        harness.run();
        harness.get_by_label_contains("New PostgreSQL data source");
        for (field, text) in [("Host", host), ("User", "analyst")] {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .type_text(text);
            harness.run();
        }
        harness.get_by_label("Sign in with").click();
        harness.run();
        harness.get_by_label("AWS IAM").click();
        harness.run();
    }

    fn saved_postgres(dir: &std::path::Path) -> dbrover_core::PostgresConfig {
        let saved = DataSourceFile::new(dir.join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Postgres(config) = &saved.config else {
            panic!("expected a PostgreSQL data source, got {saved:?}");
        };
        config.clone()
    }

    /// A Serverless workgroup signed in with AWS IAM through the Data API (C7g): its workgroup
    /// read from the host, so the sign-in writes only how it connects, and the ten minutes a
    /// new Serverless data source stops statements after.
    #[test]
    fn adds_a_serverless_redshift_data_source_through_the_data_api() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");
        let host = "default-workgroup.123456789012.us-east-1.redshift-serverless.amazonaws.com";
        new_redshift_signed_in_with_aws(&mut harness, host);
        assert!(harness.query_by_label("Sign in as").is_none());
        harness.get_by_label("The Data API").click();
        harness.run();
        assert!(harness.query_by_label("TLS").is_none());
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, &format!("Expand dev@{host}"));
        let config = saved_postgres(dir.path());
        assert_eq!(
            config.server.cloud_sign_in,
            Some(dbrover_core::CloudSignIn::Aws {
                profile: String::new(),
                region: String::new(),
                redshift: Some(dbrover_core::RedshiftSignIn {
                    through: dbrover_core::RedshiftRoute::DataApi,
                    ..dbrover_core::RedshiftSignIn::default()
                }),
            })
        );
        assert_eq!(
            (config.server.port.clone(), config.server.database.as_str()),
            (5439.into(), "dev")
        );
        assert_eq!(
            config.stop_after,
            dbrover_core::TimeLimit::from_seconds(600)
        );
    }

    /// A provisioned cluster signed in as a database user with its groups (C7g), over the
    /// network with no time limit, which a new provisioned data source starts with.
    #[test]
    fn adds_a_provisioned_redshift_data_source_as_a_database_user() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");
        let host = "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com";
        new_redshift_signed_in_with_aws(&mut harness, host);
        harness.get_by_label("Database user").click();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Groups")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Groups")
            .type_text("Readers, reporting");
        harness.run();
        harness.get_by_label("Create the user").click();
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, &format!("Expand dev@{host}"));
        let config = saved_postgres(dir.path());
        assert_eq!(config.server.user, "analyst");
        assert_eq!(
            config.server.cloud_sign_in,
            Some(dbrover_core::CloudSignIn::Aws {
                profile: String::new(),
                region: String::new(),
                redshift: Some(dbrover_core::RedshiftSignIn {
                    user: dbrover_core::RedshiftUser::DatabaseUser {
                        create: true,
                        groups: vec!["readers".to_owned(), "reporting".to_owned()],
                    },
                    ..dbrover_core::RedshiftSignIn::default()
                }),
            })
        );
        assert_eq!(config.stop_after, None);
    }

    /// Starburst Galaxy from **New data source › Other cloud services** (C3): Trino's dialog on
    /// HTTPS's port with `verify-full`, the host naming the service.
    #[test]
    fn adds_a_starburst_galaxy_data_source_from_its_preset() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness
            .get_by_label_contains("Other cloud services")
            .hover();
        step_until_visible(&mut harness, "Starburst Galaxy");
        // The submenu opens below the window's edge and is moved up to fit on the next frame:
        // click it where it settles.
        harness.run();
        harness.get_by_label("Starburst Galaxy").click();
        harness.run();
        harness.get_by_label_contains("New Trino / Presto data source");
        for (field, text) in [
            ("Host", "analytics.trino.galaxy.starburst.io"),
            ("User", "ada@example.com/accountadmin"),
        ] {
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, field)
                .type_text(text);
            harness.run();
        }
        harness.get_by_label_contains("The user is your email and a role");
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand analytics.trino.galaxy.starburst.io");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Trino(config) = &saved.config else {
            panic!("expected a Trino data source, got {saved:?}");
        };
        assert_eq!(config.server.port, 443.into());
        assert_eq!(
            config.server.tls,
            dbrover_core::TlsMode::VerifyFull { ca_file: None }
        );
        assert_eq!(config.server.user, "ada@example.com/accountadmin");
    }

    #[test]
    fn adds_a_mysql_data_source_with_the_servers_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("MySQL / MariaDB").click();
        harness.run();
        harness.get_by_label_contains("New MySQL / MariaDB data source");
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand mysql@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Mysql(config) = &saved.config else {
            panic!("expected a MySQL data source, got {saved:?}");
        };
        let server = &config.server;
        assert_eq!(
            (
                server.host.as_str(),
                server.port.clone(),
                server.database.as_str(),
                server.user.as_str()
            ),
            ("localhost", 3306.into(), "mysql", "root")
        );
    }

    #[test]
    fn adds_a_sql_server_data_source_with_the_servers_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("SQL Server").click();
        harness.run();
        harness.get_by_label_contains("New SQL Server data source");
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand master@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::SqlServer(config) = &saved.config else {
            panic!("expected a SQL Server data source, got {saved:?}");
        };
        let server = &config.server;
        assert_eq!(
            (
                server.host.as_str(),
                server.port.clone(),
                server.database.as_str(),
                server.user.as_str()
            ),
            ("localhost", 1433.into(), "master", "sa")
        );
    }

    #[test]
    fn adds_an_in_memory_duckdb_data_source() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("DuckDB").click();
        harness.run();
        harness.get_by_label_contains("New DuckDB data source");
        harness.get_by_label("In memory").click();
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand memory");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::DuckDb(dbrover_core::DuckDbConfig::new(
                dbrover_core::DuckDbDatabase::InMemory
            ))
        );
    }

    /// A DuckDB data source reading a bucket on an S3-compatible store with an access key (C2):
    /// the dialog's Bucket section offers the key's fields once Access key is chosen, and
    /// saving writes the bucket; the key's secret goes where a password goes.
    #[test]
    fn adds_a_duckdb_data_source_reading_a_bucket_with_an_access_key() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("DuckDB").click();
        harness.run();
        harness.get_by_label("In memory").click();
        harness.run();
        assert!(harness.query_by_label("Bucket name").is_none());
        harness.get_by_label("Read from a bucket").click();
        harness.run();
        type_into(&mut harness, Role::TextInput, "Bucket name", "dbrover");
        type_into(
            &mut harness,
            Role::TextInput,
            "Endpoint",
            "http://localhost:59000",
        );
        assert!(harness.query_by_label("Secret key").is_none());
        harness
            .get_by(|node| {
                node.role() == Role::ComboBox
                    && node.value().as_deref() == Some("AWS (default chain)")
            })
            .click();
        harness.run();
        harness.get_by_label("Access key").click();
        harness.run();
        type_into(&mut harness, Role::TextInput, "Access key", "dbrover");
        type_into(
            &mut harness,
            Role::PasswordInput,
            "Secret key",
            "dbrover-test",
        );
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand memory");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::DuckDb(dbrover_core::DuckDbConfig {
                database: dbrover_core::DuckDbDatabase::InMemory,
                storage: Some(dbrover_core::ObjectStorage::S3(dbrover_core::S3Bucket {
                    bucket: "dbrover".to_owned(),
                    region: String::new(),
                    endpoint: "http://localhost:59000".to_owned(),
                    sign_in: dbrover_core::S3SignIn::AccessKey {
                        key_id: "dbrover".to_owned(),
                    },
                })),
                cost_guard: dbrover_core::CostGuard::OFF,
            })
        );
    }

    /// A Redis data source starts on database 0 as the `default` user, and offers no `prefer`,
    /// since Redis serves TLS on a port of its own.
    #[test]
    fn adds_a_redis_data_source_on_database_0() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("Redis / Valkey").click();
        harness.run();
        harness.get_by_label_contains("New Redis / Valkey data source");
        harness.get_by_label("Database number");
        harness.get_by_label("TLS").click();
        harness.run();
        assert!(harness.query_by_label("prefer").is_none());
        harness.get_by_label("disable").click();
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand db0@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Redis(config) = &saved.config else {
            panic!("expected a Redis data source, got {saved:?}");
        };
        let server = &config.server;
        assert_eq!(
            (
                server.port.clone(),
                server.database.as_str(),
                server.user.as_str(),
                &server.tls
            ),
            (6379.into(), "0", "default", &dbrover_core::TlsMode::Disable)
        );
    }

    /// A MongoDB data source starts on the server form, in `test` with no user; pasting a
    /// connection string moves its password into the password field, out of the string.
    #[test]
    fn adds_a_mongodb_data_source_from_a_connection_string() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("MongoDB").click();
        harness.run();
        harness.get_by_label_contains("New MongoDB data source");
        harness.get_by_label("Auth database");
        harness.get_by_label("Connection string").click();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Connection string")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Connection string")
            .type_text("mongodb+srv://app:secret@cluster0.example.mongodb.net/shop");
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand shop@cluster0.example.mongodb.net");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Mongo(config) = &saved.config else {
            panic!("expected a MongoDB data source, got {saved:?}");
        };
        assert_eq!(
            (
                config.server.database.as_str(),
                config.server.user.as_str(),
                config.connection_string.as_deref(),
            ),
            (
                "shop",
                "app",
                Some("mongodb+srv://cluster0.example.mongodb.net/shop")
            )
        );
    }

    /// An Elasticsearch data source has no Database row; signing in with an API key hides the
    /// user and saves none, and the key goes where a password would.
    #[test]
    fn adds_an_elasticsearch_data_source_with_an_api_key() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("Elasticsearch / OpenSearch").click();
        harness.run();
        harness.get_by_label_contains("New Elasticsearch / OpenSearch data source");
        assert!(harness.query_by_label("Database").is_none());
        harness.get_by_label("User");
        harness.get_by_label("API key").click();
        harness.run();
        assert!(harness.query_by_label("User").is_none());
        harness
            .get_by_role_and_label(Role::PasswordInput, "API key")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::PasswordInput, "API key")
            .type_text("aWQ6a2V5");
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Elasticsearch(config) = &saved.config else {
            panic!("expected an Elasticsearch data source, got {saved:?}");
        };
        assert_eq!(
            (
                config.server.user.as_str(),
                config.server.database.as_str(),
                config.server.port.to_string(),
                config.auth,
            ),
            (
                "",
                "",
                "9200".to_owned(),
                dbrover_core::ElasticsearchAuth::ApiKey
            )
        );
    }

    /// A Cassandra data source names its keyspace in the database's place, which may be left
    /// empty, and saves its local datacenter and statement timeout.
    #[test]
    fn adds_a_cassandra_data_source_with_its_datacenter_and_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("Cassandra / ScyllaDB").click();
        harness.run();
        harness.get_by_label_contains("New Cassandra / ScyllaDB data source");
        assert!(harness.query_by_label("Database").is_none());
        for (label, text) in [
            ("Keyspace", "shop"),
            ("Local datacenter", "dc1"),
            ("Statement timeout", "30"),
        ] {
            harness
                .get_by_role_and_label(Role::TextInput, label)
                .focus();
            harness.run();
            harness
                .get_by_role_and_label(Role::TextInput, label)
                .type_text(text);
            harness.run();
        }
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand shop@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Cassandra(config) = &saved.config else {
            panic!("expected a Cassandra data source, got {saved:?}");
        };
        assert_eq!(
            (
                config.server.database.as_str(),
                config.server.port.to_string(),
                config.local_datacenter.as_str(),
                config.statement_timeout.map(std::num::NonZeroU32::get),
            ),
            ("shop", "9042".to_owned(), "dc1", Some(30))
        );
    }

    /// A DynamoDB data source names a profile, a region and an endpoint, nothing secret; a local
    /// emulator needs its endpoint, and its profile isn't kept.
    #[test]
    fn adds_a_dynamodb_data_source_for_a_local_emulator() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label_contains("Amazon Web Services").hover();
        step_until_visible(&mut harness, "DynamoDB");
        harness.get_by_label("DynamoDB").click();
        harness.run();
        harness.get_by_label_contains("New DynamoDB data source");
        assert!(harness.query_by_label("Password").is_none());
        harness.get_by_label("Profile").focus();
        harness.run();
        harness.get_by_label("Profile").type_text("analytics");
        harness.run();
        harness.get_by_label("Local emulator").click();
        harness.run();
        assert!(harness.query_by_label("Profile").is_none());
        harness.get_by_label("Save").click();
        harness.run();
        step_until_visible(
            &mut harness,
            "Endpoint is required to sign in as a local emulator.",
        );
        harness.get_by_label("Endpoint").focus();
        harness.run();
        harness
            .get_by_label("Endpoint")
            .type_text("http://localhost:58000");
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand http://localhost:58000");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        assert_eq!(
            saved.config,
            dbrover_core::ConnectionConfig::DynamoDb(dbrover_core::DynamoDbConfig {
                sign_in: dbrover_core::AwsSignInKind::LocalEmulator,
                profile: String::new(),
                region: String::new(),
                endpoint: "http://localhost:58000".to_owned(),
                cost_guard: dbrover_core::CostGuard::default(),
            })
        );
    }

    #[test]
    fn adds_a_clickhouse_data_source_whose_port_follows_its_tls_mode() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("ClickHouse").click();
        harness.run();
        harness.get_by_label_contains("New ClickHouse data source");
        harness.get_by_label("TLS").click();
        harness.run();
        assert!(harness.query_by_label("prefer").is_none());
        harness.get_by_label("require").click();
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand default@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::ClickHouse(config) = &saved.config else {
            panic!("expected a ClickHouse data source, got {saved:?}");
        };
        let server = &config.server;
        assert_eq!(
            (
                server.port.clone(),
                server.database.as_str(),
                server.user.as_str(),
                &server.tls
            ),
            (
                8443.into(),
                "default",
                "default",
                &dbrover_core::TlsMode::Require
            )
        );
    }

    #[test]
    fn chooses_a_tls_mode_and_ca_file_for_a_postgres_data_source() {
        let dir = tempfile::tempdir().unwrap();
        let ca_file = dir.path().join("internal-ca.pem");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("PostgreSQL").click();
        harness.run();
        // Only verify-full reads a CA file, so the row only shows for it.
        assert!(harness.query_by_label("CA file").is_none());
        harness
            .get_by(|node| {
                node.role() == Role::ComboBox && node.value().as_deref() == Some("prefer")
            })
            .click();
        harness.run();
        harness.get_by_label("verify-full").click();
        harness.run();
        harness.get_by_label("Browse…");
        harness
            .get_by_role_and_label(Role::TextInput, "CA file")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "CA file")
            .type_text(&ca_file.display().to_string());
        harness.run();
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand postgres@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Postgres(config) = &saved.config else {
            panic!("expected a PostgreSQL data source, got {saved:?}");
        };
        assert_eq!(
            config.server.tls,
            dbrover_core::TlsMode::VerifyFull {
                ca_file: Some(ca_file)
            }
        );
    }

    /// Types `text` into the empty field labelled `label`, whose role is `role`: a text or a
    /// password input.
    fn type_into(harness: &mut Harness<'_, DbRoverApp>, role: Role, label: &str, text: &str) {
        harness.get_by_role_and_label(role, label).focus();
        harness.run();
        harness.get_by_role_and_label(role, label).type_text(text);
        harness.run();
    }

    #[test]
    fn sets_an_ssh_server_with_a_key_file_for_a_postgres_data_source() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "No data sources yet.");

        harness
            .get_all_by_label("New data source")
            .next()
            .unwrap()
            .click();
        harness.run();
        harness.get_by_label("PostgreSQL").click();
        harness.run();
        assert!(harness.query_by_label("SSH host").is_none());
        harness
            .get_by_label("Connect through an SSH server")
            .click();
        harness.run();
        type_into(
            &mut harness,
            Role::TextInput,
            "SSH host",
            "bastion.example.com",
        );
        type_into(&mut harness, Role::TextInput, "SSH user", "deploy");
        // The agent is the default login, and it needs no secret.
        assert!(harness.query_by_label("Passphrase").is_none());
        harness
            .get_by(|node| {
                node.role() == Role::ComboBox && node.value().as_deref() == Some("SSH agent")
            })
            .click();
        harness.run();
        harness.get_by_label("Key file").click();
        harness.run();
        harness.get_by_label("Browse…");
        type_into(
            &mut harness,
            Role::TextInput,
            "Key file",
            "~/.ssh/id_ed25519",
        );
        type_into(
            &mut harness,
            Role::PasswordInput,
            "Passphrase",
            "unlocks the key",
        );
        harness.get_by_label("Save").click();

        step_until_visible(&mut harness, "Expand postgres@localhost");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        let [saved] = saved.as_slice() else {
            panic!("expected one data source, got {saved:?}");
        };
        let dbrover_core::ConnectionConfig::Postgres(config) = &saved.config else {
            panic!("expected a PostgreSQL data source, got {saved:?}");
        };
        assert_eq!(
            config.server.ssh,
            Some(dbrover_core::SshConfig {
                host: "bastion.example.com".to_owned(),
                port: 22.into(),
                user: "deploy".to_owned(),
                login: dbrover_core::SshLogin::KeyFile {
                    key_file: "~/.ssh/id_ed25519".into()
                },
            })
        );
    }

    /// Replaces the explorer filter's text, `old`, with `new`. The field is found by its
    /// placeholder while empty, and by its text otherwise.
    fn replace_filter(harness: &mut Harness<'_, DbRoverApp>, old: &str, new: &str) {
        let old = old.to_owned();
        let filter = move || {
            let old = old.clone();
            egui_kittest::kittest::By::new().predicate(move |node| {
                node.role() == Role::TextInput
                    && if old.is_empty() {
                        node.placeholder() == Some("Filter, or search the server")
                    } else {
                        node.value().as_deref() == Some(old.as_str())
                    }
            })
        };
        harness.get(filter()).focus();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.key_press(egui::Key::Backspace);
        harness.run();
        if !new.is_empty() {
            harness
                .get(
                    egui_kittest::kittest::By::new().predicate(|node| {
                        node.placeholder() == Some("Filter, or search the server")
                    }),
                )
                .type_text(new);
        }
        harness.run();
    }

    fn saved_project_of(dir: &Path, name: &str) -> Option<dbrover_core::ProjectId> {
        DataSourceFile::new(dir.join("data_sources.toml"))
            .load()
            .unwrap()
            .into_iter()
            .find(|data_source| data_source.name == name)
            .and_then(|data_source| data_source.project)
    }

    fn saved_project(dir: &Path) -> dbrover_store::Project {
        let projects = ProjectFile::new(dir.join("projects.toml")).load().unwrap();
        let [project] = projects.projects.as_slice() else {
            panic!("expected one project, got {projects:?}");
        };
        project.clone()
    }

    #[test]
    fn sets_a_projects_mcp_permissions_warning_about_shared_logins() {
        let dir = tempfile::tempdir().unwrap();
        let mut shop = save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let project = dbrover_store::Project::new(
            dbrover_core::ProjectId::generate(),
            "Analytics".to_owned(),
            dbrover_store::ProjectSlug::from_name("Analytics"),
        );
        ProjectFile::new(dir.path().join("projects.toml"))
            .save(&dbrover_store::Projects {
                projects: vec![project.clone()],
                ..dbrover_store::Projects::default()
            })
            .unwrap();
        shop.project = Some(project.id);
        let warehouse = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "warehouse".to_owned(),
            config: dbrover_core::ConnectionConfig::Postgres(dbrover_core::PostgresConfig {
                server: dbrover_core::ServerConfig {
                    host: "warehouse.invalid".to_owned(),
                    port: 5432.into(),
                    database: "warehouse".to_owned(),
                    user: "owner".to_owned(),
                    tls: dbrover_core::TlsMode::Prefer,
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
                stop_after: None,
            }),
            ..shop.clone()
        };
        // Opened read-only for MCP clients too, so it needs no MCP login of its own.
        let archive = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "archive".to_owned(),
            safety: dbrover_core::SafetyLevel::ReadOnly,
            ..warehouse.clone()
        };
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(&[shop, warehouse, archive])
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Collapse Analytics");

        harness.get_by_label("Analytics").click_secondary();
        harness.run();
        harness.get_by_label("Project settings…").click();
        harness.run();
        harness.get_by_label_contains("dbrover mcp --project analytics");
        harness
            .get_by_role_and_label(Role::CheckBox, "Allow MCP clients to use this project")
            .click();
        harness.run();
        assert!(
            harness.query_by_label_contains("No MCP login").is_none(),
            "reading needs no warning"
        );
        harness
            .get_by_role_and_label(Role::CheckBox, "Write")
            .click();
        harness.run();
        harness.get_by_label_contains("No MCP login on warehouse.");
        harness.get_by_label_contains(
            "MCP clients can't change data sources that are Read-only in DbRover, whatever this \
             project allows: archive.",
        );
        // Each change is saved as it is made, with no button to click. Waits for the app to
        // hear of the save, not just for the file, as a user would see it.
        step_until(&mut harness, "the project being saved", |harness| {
            harness
                .state()
                .state
                .projects
                .projects()
                .iter()
                .any(|project| project.mcp.write == Some(true))
        });
        let saved = saved_project(dir.path());
        assert!(saved.mcp_enabled);
        assert_eq!(saved.mcp.write, Some(true));
        assert_eq!(
            saved.mcp.schema, None,
            "untouched settings stay at the default"
        );

        harness.get_by_label("Reset Write").scroll_to_me();
        harness.run();
        harness.get_by_label("Reset Write").click();
        harness.run();
        step_until(&mut harness, "the reset being saved", |_| {
            saved_project(dir.path()).mcp.write.is_none()
        });
        assert!(
            harness.query_by_label("Reset Write").is_none(),
            "back at the default, so nothing to reset"
        );
    }

    #[test]
    fn saves_the_mcp_defaults_from_the_settings_tab() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand shop");

        harness.get_by_label("View").click();
        harness.run();
        harness.get_by_label_contains("Settings…").click();
        harness.run();
        harness.get_by_label("MCP").click();
        harness.run();
        harness
            .get_by_role_and_label(Role::CheckBox, "Schema")
            .click();
        harness.run();
        // Saved as soon as it is switched on.
        step_until(&mut harness, "the switch being saved", |_| {
            ProjectFile::new(dir.path().join("projects.toml"))
                .load()
                .is_ok_and(|projects| projects.mcp_defaults.schema)
        });
        // Below the permissions' rows, as a user would scroll to it.
        harness
            .get_by_role_and_label(Role::RadioButton, "Only")
            .scroll_to_me();
        harness.run();
        harness
            .get_by_role_and_label(Role::RadioButton, "Only")
            .click();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Allowed schemas")
            .focus();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Allowed schemas")
            .type_text("public, reports");
        harness.run();
        assert_eq!(
            ProjectFile::new(dir.path().join("projects.toml"))
                .load()
                .unwrap()
                .mcp_defaults
                .schemas,
            dbrover_store::SchemaScope::All,
            "a list is saved once typed, not at every key"
        );
        harness.key_press(egui::Key::Enter);
        harness.run();
        step_until(&mut harness, "the list being saved", |_| {
            ProjectFile::new(dir.path().join("projects.toml"))
                .load()
                .is_ok_and(|projects| {
                    projects.mcp_defaults.schemas != dbrover_store::SchemaScope::All
                })
        });
        let defaults = ProjectFile::new(dir.path().join("projects.toml"))
            .load()
            .unwrap()
            .mcp_defaults;
        assert_eq!(
            defaults.schemas,
            dbrover_store::SchemaScope::Only(vec!["public".to_owned(), "reports".to_owned()])
        );
        assert!(defaults.read && !defaults.write, "only what was changed");
    }

    #[test]
    fn switches_the_settings_folder_from_the_files_page_when_dbrover_quits() {
        use egui_kittest::kittest::NodeT;

        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        let data = dir.path().join("data");
        let in_use = FolderInUse {
            folders: dbrover_store::InstallFolders {
                settings: dir.path().to_owned(),
                data: data.clone(),
            },
            source: dbrover_store::SettingsFolder::Default,
            default_settings: dir.path().to_owned(),
            chosen_file: dbrover_store::ChosenFolderFile::new(data.join("settings_folder.toml")),
            git: dbrover_store::GitStatus::of(dir.path()),
        };
        let synced = tempfile::tempdir().unwrap();
        let picked = synced.path().to_owned();
        harness.state_mut().folder_in_use = Some(in_use);
        harness.state_mut().pick_settings_folder = Box::new(move |_| Some(picked.clone()));

        harness.get_by_label("View").click();
        harness.run_steps(2);
        harness.get_by_label_contains("Settings…").click();
        harness.run_steps(2);
        harness.get_by_label("Files").click();
        harness.run_steps(2);
        harness.get_by_label(&dir.path().display().to_string());
        harness.get_by_label("Not in a Git repository.");
        harness.get_by_label("Add a .gitignore").click();
        harness.run_steps(2);
        assert!(dir.path().join(".gitignore").is_file());
        assert!(harness.query_by_label("Add a .gitignore").is_none());
        assert!(
            harness
                .get_by_label("Use the default folder")
                .accesskit_node()
                .is_disabled(),
            "this is the default folder"
        );
        harness.get_by_label("Choose…").click();
        harness.run_steps(2);
        harness.get_by_label("Restart DbRover").click();
        harness.run_steps(2);

        assert_eq!(
            harness.state().pending_switch,
            Some(PendingSwitch {
                folder: synced.path().to_owned(),
                copy_from: Some(dir.path().to_owned()),
            })
        );
        assert!(harness.query_by_label("Restart DbRover").is_none());
    }

    #[test]
    fn copies_a_projects_mcp_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let mut shop = save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let project = dbrover_store::Project::new(
            dbrover_core::ProjectId::generate(),
            "Shop EU".to_owned(),
            dbrover_store::ProjectSlug::from_name("Shop EU"),
        );
        ProjectFile::new(dir.path().join("projects.toml"))
            .save(&dbrover_store::Projects {
                projects: vec![project.clone()],
                ..dbrover_store::Projects::default()
            })
            .unwrap();
        shop.project = Some(project.id);
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(&[shop])
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Collapse Shop EU");

        harness.get_by_label("Shop EU").click_secondary();
        harness.run();
        harness.get_by_label("Copy MCP configuration").click();
        harness.step();

        let copied = harness
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .expect("the configuration is copied");
        let parsed: serde_json::Value = serde_json::from_str(&copied).unwrap();
        let entry = &parsed["mcpServers"]["dbrover-shop-eu"];
        assert_eq!(
            entry["args"],
            serde_json::json!(["mcp", "--project", "shop-eu"])
        );
        let command = std::path::PathBuf::from(entry["command"].as_str().unwrap());
        assert!(command.is_absolute(), "{copied}");
    }

    #[test]
    fn groups_data_sources_into_projects_that_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let warehouse = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "warehouse".to_owned(),
            ..shop.clone()
        };
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(&[shop, warehouse])
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand warehouse");
        assert!(
            harness.query_by_label("No project").is_none(),
            "without projects there are no group headers"
        );

        // A new project from a data source's menu takes that data source with it.
        harness.get_by_label("shop").click_secondary();
        harness.run();
        harness.get_by_label("Move to project").hover();
        harness.run();
        harness.get_by_label("New project…").click();
        harness.run();
        harness
            .get_by_role_and_label(Role::TextInput, "Name")
            .type_text("Analytics");
        harness.run();
        harness.get_by_label("Create").click();
        step_until_visible(&mut harness, "Collapse Analytics");
        step_until(&mut harness, "shop moving into the project", |_| {
            saved_project_of(dir.path(), "shop").is_some()
        });
        harness.get_by_label("Collapse No project");
        assert_eq!(saved_project_of(dir.path(), "warehouse"), None);

        harness.get_by_label("Analytics").click_secondary();
        harness.run();
        harness.get_by_label("Rename…").click();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness
            .get_by_role_and_label(Role::TextInput, "Name")
            .type_text("Data");
        harness.key_press(egui::Key::Enter);
        step_until_visible(&mut harness, "Collapse Data");

        // The filter matches project names: a matching project shows all its data sources.
        replace_filter(&mut harness, "", "dat");
        step_until(&mut harness, "warehouse being filtered out", |harness| {
            harness.query_by_label("Expand warehouse").is_none()
        });
        harness.get_by_label("Expand shop");
        replace_filter(&mut harness, "dat", "ware");
        step_until(&mut harness, "the project being filtered out", |harness| {
            harness.query_by_label("Collapse Data").is_none()
        });
        harness.get_by_label("Expand warehouse");
        replace_filter(&mut harness, "ware", "");
        drop(harness);

        let projects = ProjectFile::new(dir.path().join("projects.toml"))
            .load()
            .unwrap();
        let [project] = projects.projects.as_slice() else {
            panic!("expected one project, got {projects:?}");
        };
        assert_eq!(
            (
                project.name.as_str(),
                project.slug.as_str(),
                project.mcp_enabled
            ),
            ("Data", "analytics", false)
        );
        assert_eq!(saved_project_of(dir.path(), "shop"), Some(project.id));

        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Collapse Data");
        harness.get_by_label("Data").click_secondary();
        harness.run();
        harness.get_by_label("Delete…").click();
        harness.run();
        harness.get_by_label_contains("Its data source moves to No project");
        harness.get_by_label("Delete").click();
        step_until(&mut harness, "the project going away", |harness| {
            harness.query_by_label("Collapse Data").is_none()
        });
        harness.get_by_label("Expand shop");
        step_until(&mut harness, "shop leaving the project", |_| {
            saved_project_of(dir.path(), "shop").is_none()
        });
    }

    /// A PostgreSQL data source behind the `ssh` compose service, signing in with the test
    /// key, and the database password; `None` unless the SSH test servers are set.
    fn postgres_behind_ssh() -> Option<(dbrover_core::DataSource, String)> {
        let ssh = std::env::var("DBROVER_TEST_SSH_URL").ok()?;
        let postgres = std::env::var("DBROVER_TEST_SSH_POSTGRES_URL").ok()?;
        let (ssh_host, ssh_port) = ssh.rsplit_once('@')?.1.split_once(':')?;
        let (login, rest) = postgres.strip_prefix("postgres://")?.split_once('@')?;
        let (user, password) = login.split_once(':')?;
        let (address, database) = rest.split_once('/')?;
        let (host, port) = address.split_once(':')?;
        let key_file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker/ssh/client_ed25519");
        let data_source = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "behind the bastion".to_owned(),
            color: None,
            safety: dbrover_core::SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: dbrover_core::ConnectionConfig::Postgres(dbrover_core::PostgresConfig {
                server: dbrover_core::ServerConfig {
                    host: host.to_owned(),
                    port: port.parse::<u16>().ok()?.into(),
                    database: database.to_owned(),
                    user: user.to_owned(),
                    tls: dbrover_core::TlsMode::Prefer,
                    ssh: Some(dbrover_core::SshConfig {
                        host: ssh_host.to_owned(),
                        port: ssh_port.parse::<u16>().ok()?.into(),
                        user: "dbrover".to_owned(),
                        login: dbrover_core::SshLogin::KeyFile { key_file },
                    }),
                    password_command: None,
                    cloud_sign_in: None,
                },
                stop_after: None,
            }),
        };
        Some((data_source, password.to_owned()))
    }

    #[test]
    fn asks_to_trust_an_unknown_ssh_server_then_connects_through_it() {
        let Some((data_source, password)) = postgres_behind_ssh() else {
            eprintln!("skipped: set DBROVER_TEST_SSH_URL and DBROVER_TEST_SSH_POSTGRES_URL");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&data_source))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);

        step_until_visible(&mut harness, "Expand behind the bastion");
        harness.get_by_label("Expand behind the bastion").click();
        step_until_visible(&mut harness, "Trust the SSH server");
        harness.get_by_label_contains("ssh-ed25519 host key");
        assert!(
            harness
                .query_all_by(|node| node
                    .value()
                    .is_some_and(|value| value.starts_with("SHA256:")))
                .next()
                .is_some(),
            "the fingerprint is shown"
        );
        // The modal is measured on its first frame and placed on the next, so a click aimed
        // at the first frame's button misses. A connection's spinner turns from here on, so
        // every wait is a fixed number of frames or a condition, never `run()`, which waits for
        // the UI to stop repainting and gives up while the spinner turns.
        harness.run_steps(2);
        harness.get_by_label("Trust and connect").click();
        harness.run_steps(2);

        // Trusted, it connects again, and then asks for the database's password.
        step_until_visible(&mut harness, "Connect to behind the bastion");
        harness.run_steps(2);
        harness
            .get_by_role_and_label(Role::PasswordInput, "Password")
            .type_text(&password);
        harness.run_steps(2);
        harness.get_by_label("Connect").click();
        step_until(&mut harness, "connecting through the tunnel", |harness| {
            harness
                .state()
                .state
                .data_source(data_source.id)
                .is_some_and(|entry| {
                    matches!(&entry.session, dbrover_engine::SessionState::Connected(_))
                })
        });
        let known_hosts = std::fs::read_to_string(dir.path().join("known_hosts")).unwrap();
        assert!(known_hosts.contains("ssh-ed25519"), "{known_hosts}");
    }

    #[test]
    fn asks_for_the_password_a_data_source_has_none_saved_for_then_connects() {
        let dir = tempfile::tempdir().unwrap();
        // A server that hangs up at once: the second attempt fails as soon as it is made. A
        // port nothing listens on can hang until the connect timeout on CI runners.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || listener.incoming().for_each(drop));
        let data_source = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "shared".to_owned(),
            color: None,
            safety: dbrover_core::SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: dbrover_core::ConnectionConfig::Postgres(dbrover_core::PostgresConfig {
                server: dbrover_core::ServerConfig {
                    host: "127.0.0.1".to_owned(),
                    port: port.into(),
                    database: "app".to_owned(),
                    user: "juan".to_owned(),
                    tls: dbrover_core::TlsMode::Disable,
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
                stop_after: None,
            }),
        };
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&data_source))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);

        step_until_visible(&mut harness, "Expand shared");
        harness.get_by_label("Expand shared").click();
        step_until_visible(&mut harness, "Connect to shared");
        harness.get_by_label_contains("Enter the password: none is saved.");
        let save = harness.get_by_label("Save to keychain");
        assert_eq!(
            egui_kittest::kittest::NodeT::accesskit_node(&save).toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        harness
            .get_by_role_and_label(Role::PasswordInput, "Password")
            .type_text("typed once");
        harness.run();
        harness.get_by_label("Connect").click();

        step_until(&mut harness, "the prompt closing", |harness| {
            harness
                .query_by_label_contains("Connect to shared")
                .is_none()
        });
        step_until(&mut harness, "connecting with the password", |harness| {
            harness
                .state()
                .state
                .data_source(data_source.id)
                .is_some_and(|entry| {
                    matches!(&entry.session, dbrover_engine::SessionState::Failed(error)
                        if error.starts_with("could not connect"))
                })
        });
    }

    #[test]
    fn exports_a_project_with_its_data_sources_and_no_password() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE t (id INTEGER)");
        let export_path = dir.path().join("team.toml");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        let picked = export_path.clone();
        harness.state_mut().pick_data_sources_export = Box::new(move || Some(picked.clone()));
        step_until_visible(&mut harness, "Expand shop");

        harness.get_by_label("File").click();
        harness.run();
        harness.get_by_label("Export data sources…").click();
        harness.run();
        harness
            .get_by_role_and_label(Role::CheckBox, "shop")
            .click();
        harness.run();
        harness.get_by_label_contains("1 data source chosen");
        harness.get_by_label("Export…").click();

        step_until_visible(&mut harness, "Exported 1 data source to");
        let text = std::fs::read_to_string(&export_path).unwrap();
        assert!(text.contains(&shop.id.to_string()), "{text}");
        assert!(text.contains(r#"path = "shop.db""#), "{text}");
    }

    #[test]
    fn previews_an_import_then_imports_what_was_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE t (id INTEGER)");
        let analytics = dbrover_store::Project::new(
            dbrover_core::ProjectId::generate(),
            "Analytics".to_owned(),
            dbrover_store::ProjectSlug::from_name("Analytics"),
        );
        let changed_shop = dbrover_core::DataSource {
            color: Some(dbrover_core::SourceColor::Green),
            ..shop.clone()
        };
        let warehouse = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "warehouse".to_owned(),
            project: Some(analytics.id),
            config: dbrover_core::ConnectionConfig::Sqlite(dbrover_core::SqliteConfig {
                path: dir.path().join("elsewhere/warehouse.db"),
                read_only: true,
            }),
            ..shop.clone()
        };
        let export_path = dir.path().join("team.toml");
        dbrover_store::write_export(
            &export_path,
            &[changed_shop, warehouse],
            std::slice::from_ref(&analytics),
            None,
        )
        .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        let picked = export_path.clone();
        harness.state_mut().pick_data_sources_import = Box::new(move || Some(picked.clone()));
        step_until_visible(&mut harness, "Expand shop");

        harness.get_by_label("File").click();
        harness.run();
        harness.get_by_label("Import data sources…").click();
        step_until_visible(&mut harness, "Imports 1 project and 2 data sources.");
        harness.get_by_label_contains("Colour: none → Green");
        harness.get_by_label_contains("not found on this machine");
        for (entry, choice) in [
            ("Analytics", "Import"),
            ("shop", "Update"),
            ("warehouse", "Import"),
        ] {
            let label = format!("Import choice for {entry}");
            let combo = harness.get_by_label(&label);
            assert_eq!(combo.value().as_deref(), Some(choice), "{entry}");
        }
        harness
            .get_by_label("Import choice for shop")
            .click_accesskit();
        harness.run();
        harness.get_by_label("Skip").click_accesskit();
        harness.run();
        harness.get_by_label_contains("Imports 1 project and 1 data source.");
        harness.get_by_label("Import").click();

        step_until_visible(&mut harness, "Imported 1 project and 1 data source.");
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        assert_eq!(saved.len(), 2, "{saved:#?}");
        assert_eq!(saved[0], shop);
        assert_eq!(saved[1].name, "warehouse");
        assert_eq!(saved[1].project, Some(analytics.id));
    }

    #[test]
    fn browses_a_sqlite_catalog_down_to_columns() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT NOT NULL)",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);

        for (expand, appears) in [
            ("Expand shop", "Expand main"),
            ("Expand main", "Expand tables"),
            ("Expand tables", "Expand orders"),
            ("Expand orders", "Expand columns"),
            ("Expand columns", "customer"),
        ] {
            step_until_visible(&mut harness, expand);
            harness.get_by_label(expand).click();
            step_until_visible(&mut harness, appears);
        }
        harness.get_by_label("text, not null");
        step_until_visible(&mut harness, "1 connected");
    }

    /// N0a's explorer that pages, on SQLite: a schema of more tables than a page shows the
    /// first page and **Load more…**, which loads the rest, and the explorer's filter is passed
    /// to the server for that level once typing pauses.
    #[test]
    fn pages_a_large_schema_and_filters_it_on_the_server() {
        let dir = tempfile::tempdir().unwrap();
        let tables: String = (1..=1_100)
            .map(|n| format!("CREATE TABLE t_{n:04} (id INTEGER);"))
            .collect();
        save_shop(dir.path(), &format!("BEGIN; {tables} COMMIT;"));
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        expand_shop_tables(&mut harness, "t_0001");
        harness.get_by_label("Expand t_1000");
        assert!(harness.query_by_label("Expand t_1001").is_none());
        harness.get_by_label("Load more…");

        // t_1050 isn't loaded yet, so only the server can find it.
        replace_filter(&mut harness, "", "T_105");
        step_until_visible(&mut harness, "Expand t_1050");
        let shown = harness.query_all_by_label_contains("Expand t_").count();
        assert_eq!(shown, 10, "t_1050 to t_1059");
        assert!(harness.query_by_label("Load more…").is_none());

        replace_filter(&mut harness, "T_105", "");
        step_until_visible(&mut harness, "Expand t_0001");
        harness.get_by_label("Load more…").scroll_to_me();
        harness.run();
        harness.get_by_label("Load more…").click();
        step_until_visible(&mut harness, "Expand t_1100");
        assert!(harness.query_by_label("Load more…").is_none());
    }

    /// C0g: a table in a schema the explorer never expanded is found by the server's search
    /// from the filter box, under **Found on the server**, and opened from there.
    #[test]
    fn finds_a_table_never_loaded_on_the_server_and_opens_it() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE customers (id INTEGER); CREATE TABLE orders (id INTEGER); \
             INSERT INTO orders VALUES (41), (42);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand shop");
        harness.get_by_label("Expand shop").click();
        step_until_visible(&mut harness, "Expand main");
        assert!(
            harness.query_by_label("orders").is_none(),
            "main isn't expanded"
        );

        replace_filter(&mut harness, "", "ORD");
        step_until_visible(&mut harness, "Found on the server");
        assert!(harness.query_by_label("customers").is_none());
        harness.get_by_label("orders").click_secondary();
        harness.run();
        harness.get_by_label("Open data").click();
        step_until_visible(&mut harness, "2 rows");
        step_until_runs_finish(&mut harness);
    }

    /// Expands the `shop` data source down to its tables folder, and waits until `table` shows.
    fn expand_shop_tables(harness: &mut Harness<'_, DbRoverApp>, table: &str) {
        for (expand, appears) in [
            ("Expand shop", "Expand main"),
            ("Expand main", "Expand tables"),
        ] {
            step_until_visible(harness, expand);
            harness.get_by_label(expand).click();
            step_until_visible(harness, appears);
        }
        harness.get_by_label("Expand tables").click();
        step_until_visible(harness, &format!("Expand {table}"));
    }

    fn sqlite_tables(dir: &Path) -> Vec<String> {
        let connection = rusqlite::Connection::open(dir.join("shop.db")).unwrap();
        let mut statement = connection
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn drops_a_table_from_the_explorer_and_refreshes_the_tree() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE customers (id INTEGER PRIMARY KEY);
             CREATE TABLE orders (id INTEGER PRIMARY KEY);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        expand_shop_tables(&mut harness, "orders");

        harness.get_by_label("orders").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("Drop…").click();
        harness.run_steps(2);
        harness.get_by_label(
            "Drops the table main.orders, with every row in it and its indexes, keys and \
             triggers.",
        );
        assert!(
            harness
                .query_all_by_value("DROP TABLE main.orders;\n")
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "orders leaving the tree", |harness| {
            harness.query_by_label("Expand orders").is_none()
                && harness.query_by_label("Expand customers").is_some()
        });
        assert_eq!(sqlite_tables(dir.path()), ["customers"]);
        assert!(
            harness.query_by_label("Execute").is_none(),
            "the dialog closed"
        );
    }

    /// Types into a text field found by its accessible label, waiting a frame for focus.
    fn fill(harness: &mut Harness<'_, DbRoverApp>, label: &str, text: &str) {
        harness
            .get_by_role_and_label(Role::TextInput, label)
            .focus();
        harness.run_steps(2);
        harness
            .get_by_role_and_label(Role::TextInput, label)
            .type_text(text);
        harness.run_steps(2);
    }

    /// Opens a menu button and ticks `item` in it. The button and its items may both wait on
    /// the catalog, which loads in the background (a referenced table's columns show
    /// "Loading its columns…" in the button's place), so both are waited for: clicking either
    /// at once lost that race when the app tests ran together. The item is found by role, so
    /// another label with the same text, such as a column of the same name, can't match it.
    fn pick(harness: &mut Harness<'_, DbRoverApp>, menu: &str, item: &str) {
        step_until(harness, &format!("the {menu:?} menu"), |harness| {
            harness.query_by_label(menu).is_some()
        });
        harness.get_by_label(menu).click();
        harness.run_steps(2);
        step_until(
            harness,
            &format!("{item:?} in the {menu:?} menu"),
            |harness| {
                harness
                    .query_by_role_and_label(Role::CheckBox, item)
                    .is_some()
            },
        );
        harness.get_by_role_and_label(Role::CheckBox, item).click();
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
    }

    #[test]
    fn creates_a_table_with_a_foreign_key_through_the_dialog() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE customers (id INTEGER PRIMARY KEY);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        expand_shop_tables(&mut harness, "customers");

        harness.get_by_label("tables").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("New").hover();
        harness.run_steps(2);
        harness.get_by_label("Table…").click();
        harness.run_steps(2);
        fill(&mut harness, "Name", "orders");
        harness.get_by_label("Add column").click();
        harness.run_steps(2);
        fill(&mut harness, "Column 2 name", "customer");
        fill(&mut harness, "Column 2 type", "integer");

        harness.get_by_label("Foreign keys").click();
        harness.run_steps(2);
        harness.get_by_label("Add foreign key").click();
        harness.run_steps(2);
        pick(&mut harness, "Foreign key 1 columns", "customer");
        harness.get_by_label("Foreign key 1 references").click();
        harness.run_steps(2);
        harness.get_by_label("main.customers").click();
        pick(&mut harness, "Foreign key 1 referenced columns", "id");

        let expected = "CREATE TABLE main.orders (
    id integer NOT NULL,
    customer integer,
    PRIMARY KEY (id),
    FOREIGN KEY (customer) REFERENCES customers (id)
);\n";
        assert!(
            harness.query_all_by_value(expected).next().is_some(),
            "the review panel shows the statement"
        );
        harness.get_by_label("Execute").click();
        step_until_visible(&mut harness, "Expand orders");
        assert!(
            harness.query_by_label("Execute").is_none(),
            "the dialog closed"
        );

        let connection = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
        let target: String = connection
            .query_row(
                "SELECT \"table\" FROM pragma_foreign_key_list('orders')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(target, "customers");
    }

    /// Right-clicks the tree node labelled `node` and picks `item` from its menu.
    fn node_menu(harness: &mut Harness<'_, DbRoverApp>, node: &str, item: &str) {
        harness.get_by_label(node).click_secondary();
        harness.run_steps(2);
        harness.get_by_label(item).click();
        harness.run_steps(2);
    }

    #[test]
    fn indexes_a_table_drops_the_index_and_renames_the_table() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        expand_shop_tables(&mut harness, "orders");

        node_menu(&mut harness, "orders", "New index…");
        pick(&mut harness, "Index columns", "customer");
        assert!(
            harness
                .query_all_by_value("CREATE INDEX main.orders_customer_idx ON orders (customer);\n")
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until_visible(&mut harness, "orders_customer_idx");

        node_menu(&mut harness, "orders_customer_idx", "Drop index…");
        harness.get_by_label_contains("Drops the index main.orders_customer_idx on main.orders.");
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the index leaving the tree", |harness| {
            harness.query_by_label("orders_customer_idx").is_none()
                && harness.query_by_label("Execute").is_none()
        });

        node_menu(&mut harness, "orders", "Rename…");
        harness
            .get_by_role_and_label(Role::TextInput, "New name")
            .focus();
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness
            .get_by_role_and_label(Role::TextInput, "New name")
            .type_text("old_orders");
        harness.run_steps(2);
        assert!(
            harness
                .query_all_by_value("ALTER TABLE main.orders RENAME TO old_orders;\n")
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until_visible(&mut harness, "Expand old_orders");
        assert_eq!(sqlite_tables(dir.path()), ["old_orders"]);
    }

    #[test]
    fn copies_a_tables_ddl() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        expand_shop_tables(&mut harness, "orders");

        harness.get_by_label("orders").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("Copy DDL").click();
        step_until(&mut harness, "the DDL being copied", |harness| {
            copied(harness).is_some()
        });
        assert_eq!(
            copied(&harness).as_deref(),
            Some("CREATE TABLE orders (id INTEGER PRIMARY KEY);")
        );
    }

    fn sqlite_view(dir: &Path, name: &str) -> Option<String> {
        let connection = rusqlite::Connection::open(dir.join("shop.db")).unwrap();
        connection
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'view' AND name = ?1",
                [name],
                |row| row.get(0),
            )
            .ok()
    }

    /// Replaces the text of the multi-line field labelled `label`.
    fn replace_text(harness: &mut Harness<'_, DbRoverApp>, label: &str, text: &str) {
        harness
            .get_by_role_and_label(Role::MultilineTextInput, label)
            .focus();
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness
            .get_by_role_and_label(Role::MultilineTextInput, label)
            .type_text(text);
        harness.run_steps(2);
    }

    #[test]
    fn creates_edits_and_drops_a_view_through_the_dialogs() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, total REAL);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        for (expand, appears) in [
            ("Expand shop", "Expand main"),
            ("Expand main", "Expand views"),
        ] {
            step_until_visible(&mut harness, expand);
            harness.get_by_label(expand).click();
            step_until_visible(&mut harness, appears);
        }

        harness.get_by_label("views").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("New").hover();
        harness.run_steps(2);
        harness.get_by_label("View…").click();
        harness.run_steps(2);
        fill(&mut harness, "Name", "big_orders");
        replace_text(
            &mut harness,
            "Query",
            "SELECT id FROM orders WHERE total > 100",
        );
        assert!(
            harness
                .query_all_by_value(
                    "CREATE VIEW main.big_orders AS\nSELECT id FROM orders WHERE total > 100;\n"
                )
                .next()
                .is_some(),
            "the review panel shows the statement"
        );
        harness.get_by_label("Execute").click();
        step_until_visible(&mut harness, "Expand big_orders");

        node_menu(&mut harness, "big_orders", "Edit…");
        step_until(&mut harness, "the view's query loading", |harness| {
            harness
                .query_all_by_value("SELECT id FROM orders WHERE total > 100")
                .next()
                .is_some()
        });
        replace_text(
            &mut harness,
            "Query",
            "SELECT id, total FROM orders WHERE total > 500",
        );
        harness.get_by_label_contains("Drops the view main.big_orders and creates it again");
        assert!(
            harness
                .query_all_by_value(
                    "DROP VIEW main.big_orders;\n\nCREATE VIEW main.big_orders AS\nSELECT id, \
                     total FROM orders WHERE total > 500;\n"
                )
                .next()
                .is_some(),
            "SQLite drops and creates the view"
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the edit applying", |harness| {
            harness.query_by_label("Execute").is_none()
        });
        assert!(
            sqlite_view(dir.path(), "big_orders").is_some_and(|sql| sql.contains("total > 500"))
        );
        // The views folder reloads after the edit.
        step_until_visible(&mut harness, "Expand big_orders");

        node_menu(&mut harness, "big_orders", "Drop…");
        harness.get_by_label_contains("Drops the view main.big_orders.");
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the view leaving the tree", |harness| {
            harness.query_by_label("Expand big_orders").is_none()
                && harness.query_by_label("Execute").is_none()
        });
        assert_eq!(sqlite_view(dir.path(), "big_orders"), None);
    }

    #[test]
    fn creates_and_drops_a_schema_through_the_dialogs() {
        let dir = tempfile::tempdir().unwrap();
        let warehouse = dbrover_core::DataSource {
            id: DataSourceId::generate(),
            name: "warehouse".to_owned(),
            color: None,
            safety: dbrover_core::SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: dbrover_core::ConnectionConfig::DuckDb(dbrover_core::DuckDbConfig::new(
                dbrover_core::DuckDbDatabase::InMemory,
            )),
        };
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&warehouse))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand warehouse");
        harness.get_by_label("Expand warehouse").click();
        step_until_visible(&mut harness, "Expand memory");

        harness.get_by_label("memory").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("New").hover();
        harness.run_steps(2);
        harness.get_by_label("Schema…").click();
        harness.run_steps(2);
        fill(&mut harness, "Name", "sales");
        assert!(
            harness
                .query_all_by_value("CREATE SCHEMA sales;\n")
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until_visible(&mut harness, "Expand sales");

        node_menu(&mut harness, "sales", "Drop schema…");
        harness
            .get_by_label("Also drop everything in it (CASCADE)")
            .click();
        harness.run_steps(2);
        harness.get_by_label("Drops the schema sales and everything in it.");
        assert!(
            harness
                .query_all_by_value("DROP SCHEMA sales CASCADE;\n")
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the schema leaving the tree", |harness| {
            harness.query_by_label("Expand sales").is_none()
                && harness.query_by_label("Execute").is_none()
        });
    }

    #[test]
    fn opens_table_data_in_a_console_and_loads_more_rows() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY);
             WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 600)
             INSERT INTO orders SELECT n FROM s;",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);

        open_orders(&mut harness, "500 rows, more available");
        harness.get_by_label("Load more rows").click();
        step_until_visible(&mut harness, "600 rows ·");
    }

    #[test]
    fn restores_console_tabs_from_their_files_and_saves_edits() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let files = ConsoleFiles::new(dir.path().join("consoles"));
        let saved = ConsoleKey {
            data_source: shop.id,
            name: ConsoleName::numbered(1),
        };
        let read = files.read(&saved).unwrap();
        files.write_over(&saved, &read, "select 41;").unwrap();
        let deleted = ConsoleKey {
            data_source: shop.id,
            name: ConsoleName::numbered(2),
        };
        let (_layer, feed) = log_console::pipeline();
        let config = engine_config(dir.path());
        // As if the saved layout held both tabs, though one file has since been deleted.
        let mut harness = harness_at_default_size().build_eframe(|cc| {
            let mut app = DbRoverApp::new(cc, feed, config).unwrap();
            workspace::open_console_tab(&mut app.dock, saved.clone());
            workspace::open_console_tab(&mut app.dock, deleted.clone());
            app
        });

        let editor = || {
            |node: &egui_kittest::kittest::AccessKitNode<'_>| {
                node.role() == Role::MultilineTextInput
                    && node
                        .value()
                        .is_some_and(|text| text.starts_with("select 41;"))
            }
        };
        step_until(&mut harness, "the console reopening", |harness| {
            harness.query_by(editor()).is_some()
        });
        assert_eq!(
            workspace::console_tabs(&harness.state().dock),
            std::slice::from_ref(&saved)
        );

        harness.get_by(editor()).focus();
        harness.run();
        harness.get_by(editor()).type_text(" select 42;");
        step_until(&mut harness, "the edit being saved", |_| {
            std::fs::read_to_string(files.path(&saved))
                .unwrap()
                .contains("select 42;")
        });
    }

    #[test]
    fn inserts_a_statement_from_the_history_into_the_console() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_orders(&mut harness, "0 rows");

        harness.get_by_label("History").click();
        step_until(&mut harness, "the history loading", |harness| {
            harness.query_by_label("Insert").is_some()
        });
        harness.get_by_label("Insert").click();
        harness.run();

        let query = "SELECT * FROM main.orders;\n";
        harness.get_by_value(&query.repeat(2));
    }

    #[test]
    fn marks_and_filters_statements_from_mcp_clients() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let from_assistant = "SELECT 'from an assistant'";
        dbrover_store::HistoryFile::new(dir.path().join("history.sqlite"))
            .open()
            .unwrap()
            .record(&dbrover_store::HistoryEntry {
                data_source: shop.id,
                executed_at: jiff::Timestamp::UNIX_EPOCH,
                sql: from_assistant.to_owned(),
                duration: None,
                rows: Some(1),
                outcome: dbrover_store::HistoryOutcome::Ok,
                source: dbrover_store::HistorySource::Mcp {
                    client: Some("claude-ai".to_owned()),
                },
            })
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_orders(&mut harness, "0 rows");

        harness.get_by_label("History").click();
        step_until(&mut harness, "the history loading", |harness| {
            harness.query_all_by_label("Insert").count() == 2
        });
        harness.get_by_label("MCP");
        harness
            .get_by(|node| {
                node.role() == Role::ComboBox && node.value().as_deref() == Some("All sources")
            })
            .click();
        harness.run();
        harness.get_by_label("MCP clients").click();
        step_until(&mut harness, "the MCP statements alone", |harness| {
            harness.query_all_by_label("Insert").count() == 1
        });
        harness.get_by_label(from_assistant);
    }

    fn count_orders(dir: &Path) -> i64 {
        rusqlite::Connection::open(dir.join("shop.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM orders", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn manual_commit_mode_holds_changes_until_rolled_back_and_warns_before_closing() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand shop");
        harness.get_by_label("shop").click_secondary();
        harness.run();
        // The Welcome tab has a card of the same name; the context menu comes first.
        harness
            .get_all_by_label("New query console")
            .next()
            .unwrap()
            .click();
        step_until_editor(&mut harness);
        harness
            .get_by(|node| {
                node.role() == Role::ComboBox && node.value().as_deref() == Some("Auto-commit")
            })
            .click();
        harness.run();
        harness.get_by_label("Manual commit").click();
        harness.run();
        let editor = harness.get_by_role(Role::MultilineTextInput);
        editor.focus();
        harness.run();
        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("INSERT INTO orders VALUES (1)");
        harness.run();

        let run_and_wait_for_transaction = |harness: &mut Harness<'_, DbRoverApp>| {
            harness.get_by_label("Run").click();
            step_until_visible(harness, "Transaction open");
        };
        run_and_wait_for_transaction(&mut harness);
        harness.get_by_label("Rollback").click();
        step_until_visible(&mut harness, "Rolled back");
        assert_eq!(count_orders(dir.path()), 0);

        run_and_wait_for_transaction(&mut harness);
        let key = workspace::console_tabs(&harness.state().dock)[0].clone();
        let ctx = harness.ctx.clone();
        harness
            .state_mut()
            .close_connections(Closing::Console(key), &ctx);
        step_until_visible(&mut harness, "Roll back open transactions?");
        // The modal is measured on its first frame and placed on the next; a click aimed at
        // the first frame's button lands outside it and dismisses the modal. Exactly two
        // frames, not `run()`: a spinner still turning elsewhere (the slower Windows runner
        // got there first) keeps the UI repainting, and `run()` would give up waiting for it
        // to settle.
        harness.run_steps(2);
        assert_eq!(workspace::console_tabs(&harness.state().dock).len(), 1);
        harness.get_by_label("Roll back and close").click();

        step_until(&mut harness, "the console tab closing", |harness| {
            workspace::console_tabs(&harness.state().dock).is_empty()
        });
        step_until(&mut harness, "the connection closing", |_| {
            count_orders(dir.path()) == 0
        });
    }

    /// Opens the `orders` table of a saved `shop` data source in a console, which runs
    /// `SELECT * FROM main.orders`, and waits for its rows.
    /// Frames for a modal to be sized, placed and faded in.
    const MODAL_STEPS: usize = 8;

    /// Opens the grid's export dialog, picks `rows` ("Loaded rows" or "All rows") and, when
    /// given, `format` from the format list, and leaves the dialog open for the options.
    fn open_export_dialog(harness: &mut Harness<'_, DbRoverApp>, rows: &str, format: Option<&str>) {
        harness.get_by_label("Export…").click();
        // The modal sizes and fades in over its first frames. A fixed number of them rather
        // than `run`: a console still loading rows keeps repainting, more frames than `run`
        // allows on a slow machine.
        harness.run_steps(MODAL_STEPS);
        harness.get_by_label_contains(rows).click();
        harness.run_steps(2);
        if let Some(format) = format {
            harness.get_by_label(format).click();
            harness.run_steps(2);
        }
    }

    /// Closes the Settings tab, as its × does, so the console beside it is in front again.
    /// egui_dock's close buttons have no accessible name to click them by.
    fn close_settings_tab(harness: &mut Harness<'_, DbRoverApp>) {
        let dock = &mut harness.state_mut().dock;
        let path = dock.find_tab(&Tab::Settings).expect("the Settings tab");
        dock.remove_tab(path);
        harness.run_steps(2);
    }

    /// Whether the export dialog's choice (a format tile, a separator) named `label` is the one
    /// chosen.
    fn is_chosen(harness: &Harness<'_, DbRoverApp>, label: &str) -> bool {
        use egui_kittest::kittest::NodeT;

        harness.get_by_label(label).accesskit_node().toggled()
            == Some(egui::accesskit::Toggled::True)
    }

    /// Clicks the export dialog's Export…, the last on screen: the toolbar has one too. One
    /// step, not `run`: an export of every row keeps the app repainting with its progress, more
    /// frames than `run` allows on a slow machine; callers wait for its outcome.
    fn confirm_export(harness: &mut Harness<'_, DbRoverApp>) {
        harness
            .get_all_by_label("Export…")
            .last()
            .expect("the dialog's Export…")
            .click();
        harness.step();
    }

    fn open_orders(harness: &mut Harness<'_, DbRoverApp>, rows_shown: &str) {
        for expand in ["Expand shop", "Expand main", "Expand tables"] {
            step_until_visible(harness, expand);
            harness.get_by_label(expand).click();
        }
        step_until_visible(harness, "Expand orders");
        harness.get_by_label("orders").click_secondary();
        harness.run();
        harness.get_by_label("Open data").click();
        step_until_visible(harness, rows_shown);
        step_until_runs_finish(harness);
    }

    /// Waits for every console's run to end. A statement's rows show before its run does, and
    /// until then the toolbar's Run and Explain are disabled, so a click on them does nothing.
    fn step_until_runs_finish(harness: &mut Harness<'_, DbRoverApp>) {
        step_until(harness, "the console's run finishing", |harness| {
            harness
                .state()
                .open_consoles()
                .all(|console| !console.is_running())
        });
    }

    #[test]
    fn explains_the_statement_at_the_cursor() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_orders(&mut harness, "0 rows");

        harness.get_by_label("Explain").click();

        // SQLite's query plan for a full table scan, which is no table's rows to edit.
        step_until_visible(&mut harness, "SCAN main.orders");
        harness.get_by_label("Read-only");
    }

    #[test]
    fn sorts_views_and_exports_the_loaded_rows() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, note TEXT);
               INSERT INTO orders VALUES (1, 'plain'), (2, '{"gift":true}'), (3, NULL);"#,
        );
        let export_path = dir.path().join("orders.csv");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        let picked = export_path.clone();
        harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
        open_orders(&mut harness, "3 rows");

        harness.get_by_label("id").click();
        harness.run();
        harness.get_by_label("id ▲").click();
        harness.run();
        harness.get_by_label("id ▼");
        harness.get_by_label_contains("Sorted and filtered here, not by the database: 3 of 3");

        harness.get_by_label(r#"{"gift":true}"#).click();
        harness.run();
        harness.key_press(egui::Key::Space);
        harness.run();
        harness.get_by_label("Value of note");
        harness.get_by_label("gift");
        show_as(&harness, "Tree").click();
        harness.run();
        harness.get_by_label("Text").click();
        harness.run();
        harness.get_by_value("{\n  \"gift\": true\n}");

        open_export_dialog(&mut harness, "Loaded rows", None);
        confirm_export(&mut harness);
        step_until_visible(&mut harness, "Exported 3 rows");
        assert_eq!(
            std::fs::read_to_string(&export_path).unwrap(),
            "id,note\r\n3,\r\n2,\"{\"\"gift\"\":true}\"\r\n1,plain\r\n"
        );
    }

    #[test]
    fn runs_with_the_shortcut_keymap_toml_binds_and_reports_its_problems() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        std::fs::write(
            dir.path().join("keymap.toml"),
            "[bindings]\n\"console.run\" = \"f5\"\n\"console.walk\" = \"f6\"\n",
        )
        .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "keymap.toml: 1 problem");
        open_console(&mut harness);
        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("SELECT 42 AS answer");
        // F5 runs what the console holds, so wait until the typed text has reached it: one frame
        // wasn't always enough on a busy CI runner, and F5 then ran an empty console.
        step_until(&mut harness, "the query to be typed", |harness| {
            editor_text(harness) == "SELECT 42 AS answer"
        });

        harness.key_press(egui::Key::F5);

        step_until_visible(&mut harness, "1 rows");
        harness.get_by_label("keymap.toml: 1 problem").click();
        harness.run();
        harness.get_by_label_contains("\"console.walk\" is not an action");
    }

    #[test]
    fn completes_a_column_from_the_catalog_it_loads_in_the_background() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT)",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_console(&mut harness);

        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("SELECT * FROM orders WHERE cus");
        step_until(&mut harness, "the column to be suggested", |harness| {
            harness.query_by_label("customer").is_some()
        });
        harness.key_press(egui::Key::Enter);
        harness.run();

        harness.get_by(|node| {
            node.role() == Role::MultilineTextInput
                && node.value().as_deref() == Some("SELECT * FROM orders WHERE customer")
        });
        assert!(
            !harness.state().state.data_sources.entries()[0]
                .catalog
                .is_expanded(&dbrover_core::CatalogPath::root()),
            "completion loads the catalog without expanding the explorer"
        );
    }

    /// The PostgreSQL test server `DBROVER_TEST_POSTGRES_URL` names, as data sources on it.
    struct PostgresTestServer {
        host: String,
        port: u16,
        user: String,
        password: String,
        /// The database the URL names.
        database: String,
    }

    impl PostgresTestServer {
        /// `None`, with a note, when the variable is unset, so the test skips.
        fn from_env() -> Option<Self> {
            let Ok(url) = std::env::var("DBROVER_TEST_POSTGRES_URL") else {
                eprintln!("skipped: DBROVER_TEST_POSTGRES_URL is not set");
                return None;
            };
            let (login, rest) = url.strip_prefix("postgres://")?.split_once('@')?;
            let (user, password) = login.split_once(':')?;
            let (address, database) = rest.split_once('/')?;
            let (host, port) = address.split_once(':')?;
            Some(Self {
                host: host.to_owned(),
                port: port.parse().ok()?,
                user: user.to_owned(),
                password: password.to_owned(),
                database: database.to_owned(),
            })
        }

        fn data_source(&self, database: &str, name: &str) -> dbrover_core::DataSource {
            dbrover_core::DataSource {
                id: DataSourceId::generate(),
                name: name.to_owned(),
                color: None,
                safety: dbrover_core::SafetyLevel::Normal,
                project: None,
                mcp_login: None,
                ddl: Default::default(),
                config: dbrover_core::ConnectionConfig::Postgres(dbrover_core::PostgresConfig {
                    server: dbrover_core::ServerConfig {
                        host: self.host.clone(),
                        port: self.port.into(),
                        database: database.to_owned(),
                        user: self.user.clone(),
                        tls: dbrover_core::TlsMode::Disable,
                        ssh: None,
                        password_command: None,
                        cloud_sign_in: None,
                    },
                    stop_after: None,
                }),
            }
        }

        /// The password, kept for `data_source`, as the app's secret store would.
        fn secrets(
            &self,
            data_source: &dbrover_core::DataSource,
        ) -> crate::test_support::MemorySecrets {
            crate::test_support::MemorySecrets::with_password(
                data_source.id,
                Password::new(self.password.as_str()),
            )
        }

        /// A connection of the test's own to `database`, to set up and clean up behind the
        /// app's back.
        fn open(
            &self,
            runtime: &tokio::runtime::Runtime,
            database: &str,
        ) -> Box<dyn dbrover_core::Connection> {
            let admin = self.data_source(database, "admin");
            let secrets: Arc<dyn SecretStore> = Arc::new(self.secrets(&admin));
            let tunnels = dbrover_engine::Tunnels::new("known_hosts".into());
            let commands = dbrover_engine::PasswordCommands::new(
                dbrover_store::TrustedCommands::default(),
                Arc::new(dbrover_engine::ProcessRunner),
            );
            runtime
                .block_on(dbrover_engine::open_data_source(
                    &admin,
                    dbrover_engine::SourceAccess {
                        secrets: &secrets,
                        tunnels: &tunnels,
                        commands: &commands,
                        settings: &dbrover_engine::SettingsCheck::as_they_are(),
                    },
                ))
                .unwrap()
        }
    }

    /// The first value of `sql`'s first row, on `connection`.
    fn first_value(
        runtime: &tokio::runtime::Runtime,
        connection: &mut Box<dyn dbrover_core::Connection>,
        sql: &str,
    ) -> Option<String> {
        runtime.block_on(async {
            let mut cursor = connection.execute(sql).await.unwrap();
            let rows = cursor.next_page(1).await.unwrap();
            cursor.finish().await.unwrap();
            rows.into_iter()
                .next()
                .and_then(|row| row.into_iter().next().flatten())
        })
    }

    /// The text the app last put on the clipboard, if any.
    /// The value panel's **Show as** box, showing `viewer`.
    fn show_as<'a>(harness: &'a Harness<'_, DbRoverApp>, viewer: &str) -> egui_kittest::Node<'a> {
        let value = format!("Show as {viewer}");
        harness.get_by(move |node| {
            node.role() == Role::ComboBox && node.value().as_deref() == Some(value.as_str())
        })
    }

    fn copied(harness: &Harness<'_, DbRoverApp>) -> Option<String> {
        harness
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
    }

    /// A PostgreSQL data source starts with the server's roles, each saying what it may do,
    /// with PostgreSQL's own `pg_` roles among the system objects; Copy DDL on one copies its
    /// `CREATE ROLE`.
    #[test]
    fn lists_postgres_roles_and_copies_one_as_ddl() {
        let Some(server) = PostgresTestServer::from_env() else {
            return;
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut admin = server.open(&runtime, "postgres");
        let role = format!("dbrover_e3_tree_{}", std::process::id());
        first_value(&runtime, &mut admin, &format!("DROP ROLE IF EXISTS {role}"));
        first_value(
            &runtime,
            &mut admin,
            &format!("CREATE ROLE {role} LOGIN CONNECTION LIMIT 2"),
        );
        let source = server.data_source(&server.database, "pg");
        let dir = tempfile::tempdir().unwrap();
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&source))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = crate::test_support::start_app(
            harness_at_default_size(),
            dir.path(),
            feed,
            server.secrets(&source),
        );
        step_until_visible(&mut harness, "Expand pg");
        harness.get_by_label("Expand pg").click();
        step_until_visible(&mut harness, "Expand roles");
        harness.get_by_label("Expand roles").click();
        step_until_visible(&mut harness, &role);
        assert!(
            harness
                .query_all_by_label("login, superuser")
                .next()
                .is_some(),
            "the test server's own role says what it may do"
        );
        assert!(
            harness.query_by_label("pg_monitor").is_none(),
            "PostgreSQL's own roles are hidden with the other system objects"
        );

        harness.get_by_label(&role).click_secondary();
        harness.run_steps(2);
        harness.get_by_label("Copy DDL").click();
        step_until(&mut harness, "the DDL being copied", |harness| {
            copied(harness).is_some()
        });
        assert_eq!(
            copied(&harness),
            Some(format!(
                "CREATE ROLE {role} WITH LOGIN CONNECTION LIMIT 2;\n"
            ))
        );

        drop(harness);
        first_value(&runtime, &mut admin, &format!("DROP ROLE {role}"));
    }

    /// Every byte of the history store, its write-ahead log included.
    fn history_bytes(dir: &Path) -> Vec<u8> {
        let mut bytes = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let is_history = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("history.sqlite"));
            if is_history && let Ok(contents) = std::fs::read(&path) {
                bytes.extend(contents);
            }
        }
        bytes
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// E3's exit through the dialogs: New user with a password and a membership, Edit, Rename,
    /// and Drop with the table it owns; the password is redacted in the review panel and
    /// appears nowhere in the history store.
    #[test]
    fn creates_edits_renames_and_drops_a_postgres_user_through_the_dialogs() {
        let Some(server) = PostgresTestServer::from_env() else {
            return;
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        // In the data source's own database, where the user's table is counted.
        let mut admin = server.open(&runtime, &server.database);
        let group = format!("dbrover_e3_ui_readers_{}", std::process::id());
        let user = format!("dbrover_e3_ui_user_{}", std::process::id());
        let renamed = format!("{user}_renamed");
        let table = format!("dbrover_e3_ui_owned_{}", std::process::id());
        let password = format!("correct-horse-{}", std::process::id());
        first_value(
            &runtime,
            &mut admin,
            &format!("DROP TABLE IF EXISTS {table}"),
        );
        for role in [&user, &renamed, &group] {
            first_value(&runtime, &mut admin, &format!("DROP ROLE IF EXISTS {role}"));
        }
        first_value(&runtime, &mut admin, &format!("CREATE ROLE {group}"));
        let source = server.data_source(&server.database, "pg");
        let dir = tempfile::tempdir().unwrap();
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&source))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = crate::test_support::start_app(
            harness_at_default_size(),
            dir.path(),
            feed,
            server.secrets(&source),
        );
        step_until_visible(&mut harness, "Expand pg");
        harness.get_by_label("Expand pg").click();
        step_until_visible(&mut harness, "Expand roles");
        harness.get_by_label("Expand roles").click();
        step_until_visible(&mut harness, &group);

        harness.get_by_label("pg").click_secondary();
        harness.run_steps(2);
        harness.get_by_label("New").hover();
        harness.run_steps(2);
        harness.get_by_label("User…").click();
        harness.run_steps(2);
        fill(&mut harness, "Name", &user);
        for label in ["Password", "Confirm password"] {
            harness
                .get_by_role_and_label(Role::PasswordInput, label)
                .focus();
            harness.run_steps(2);
            harness
                .get_by_role_and_label(Role::PasswordInput, label)
                .type_text(&password);
            harness.run_steps(2);
        }
        // The group is in the tree too, so its tick box is told apart by its role.
        harness.get_by_label("Roles it belongs to").click();
        harness.run_steps(2);
        harness
            .get_by_role_and_label(Role::CheckBox, &group)
            .click();
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        let redacted =
            format!("CREATE ROLE {user} WITH LOGIN IN ROLE {group} PASSWORD '<redacted>';\n");
        assert!(
            harness.query_all_by_value(&redacted).next().is_some(),
            "the review panel redacts the password"
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the user in the tree", |harness| {
            harness.query_by_label("Execute").is_none() && harness.query_by_label(&user).is_some()
        });

        node_menu(&mut harness, &user, "Edit…");
        step_until_visible(&mut harness, "Create databases");
        harness.get_by_label("Create databases").click();
        harness.run_steps(2);
        assert!(
            harness
                .query_all_by_value(&format!("ALTER ROLE {user} WITH CREATEDB;\n"))
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the edit applying", |harness| {
            harness.query_by_label("Execute").is_none()
        });
        let described = first_value(
            &runtime,
            &mut admin,
            &format!(
                "SELECT r.rolcanlogin::text || r.rolcreatedb::text || count(m.roleid)::text \
                 FROM pg_roles r LEFT JOIN pg_auth_members m ON m.member = r.oid \
                 WHERE r.rolname = '{user}' GROUP BY r.rolcanlogin, r.rolcreatedb"
            ),
        );
        assert_eq!(described.as_deref(), Some("truetrue1"));

        // The roles folder reloads after the edit.
        step_until(&mut harness, "the user back in the tree", |harness| {
            harness.query_by_label(&user).is_some()
        });
        node_menu(&mut harness, &user, "Rename…");
        harness
            .get_by_role_and_label(Role::TextInput, "New name")
            .focus();
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness
            .get_by_role_and_label(Role::TextInput, "New name")
            .type_text(&renamed);
        harness.run_steps(2);
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the renamed user in the tree", |harness| {
            harness.query_by_label("Execute").is_none()
                && harness.query_by_label(&renamed).is_some()
        });

        for sql in [
            format!("CREATE TABLE {table} (id integer)"),
            format!("ALTER TABLE {table} OWNER TO {renamed}"),
        ] {
            first_value(&runtime, &mut admin, &sql);
        }
        node_menu(&mut harness, &renamed, "Drop…");
        // Owning something, it starts out giving it away.
        step_until_visible(
            &mut harness,
            "REASSIGN OWNED gives the 1 object it owns in this database",
        );
        harness.get_by_label("Drop it").click();
        harness.run_steps(2);
        harness.get_by_label(
            "DROP OWNED drops the 1 object it owns in this database, with their data.",
        );
        assert!(
            harness
                .query_all_by_value(&format!(
                    "DROP OWNED BY {renamed};\n\nDROP ROLE {renamed};\n"
                ))
                .next()
                .is_some()
        );
        harness.get_by_label("Execute").click();
        step_until(&mut harness, "the user leaving the tree", |harness| {
            harness.query_by_label("Execute").is_none()
                && harness.query_by_label(&renamed).is_none()
        });
        let left = first_value(
            &runtime,
            &mut admin,
            &format!(
                "SELECT count(*)::text FROM pg_class WHERE relname = '{table}' \
                 UNION ALL SELECT count(*)::text FROM pg_roles WHERE rolname = '{renamed}'"
            ),
        );
        assert_eq!(left.as_deref(), Some("0"), "the table went with the user");

        drop(harness);
        let history = history_bytes(dir.path());
        assert!(
            contains(&history, &format!("ALTER ROLE {user} WITH CREATEDB")),
            "the history was written"
        );
        assert!(
            !contains(&history, &password),
            "the password is in the history"
        );
        assert!(
            !contains(&history, "SCRAM-SHA-256"),
            "a verifier is in the history"
        );
        first_value(
            &runtime,
            &mut admin,
            &format!("DROP TABLE IF EXISTS {table}"),
        );
        for role in [&user, &renamed, &group] {
            first_value(&runtime, &mut admin, &format!("DROP ROLE IF EXISTS {role}"));
        }
    }

    /// Ends a console's session server-side, as a restart would, then reconnects it from its
    /// toolbar. Works in a database of its own, so ending its sessions touches no other test.
    #[test]
    fn a_console_whose_connection_was_lost_says_so_and_reconnects_when_asked() {
        let Some(server) = PostgresTestServer::from_env() else {
            return;
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut admin = server.open(&runtime, "postgres");
        let database = format!("dbrover_reconnect_{}", std::process::id());
        first_value(
            &runtime,
            &mut admin,
            &format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"),
        );
        first_value(&runtime, &mut admin, &format!("CREATE DATABASE {database}"));
        let scratch = server.data_source(&database, "scratch");
        let dir = tempfile::tempdir().unwrap();
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(std::slice::from_ref(&scratch))
            .unwrap();
        let (_layer, feed) = log_console::pipeline();
        let mut harness = crate::test_support::start_app(
            harness_at_default_size(),
            dir.path(),
            feed,
            server.secrets(&scratch),
        );
        step_until_visible(&mut harness, "Expand scratch");
        // Opening a console loads the catalog for completion, so a connection's spinner may
        // be turning: frames, not `run()`, which gives up while the UI keeps repainting.
        harness.get_by_label("scratch").click_secondary();
        harness.run_steps(2);
        harness
            .get_all_by_label("New query console")
            .next()
            .unwrap()
            .click();
        step_until_editor(&mut harness);
        harness.get_by_role(Role::MultilineTextInput).focus();
        harness.run_steps(2);
        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("SELECT 1");
        harness.run_steps(2);
        harness.get_by_label("Run").click();
        step_until_visible(&mut harness, "Done in");

        first_value(
            &runtime,
            &mut admin,
            &format!(
                "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
                 WHERE datname = '{database}'"
            ),
        );
        let remaining =
            format!("SELECT count(*) FROM pg_stat_activity WHERE datname = '{database}'");
        let deadline = std::time::Instant::now() + WAIT_TIMEOUT;
        while first_value(&runtime, &mut admin, &remaining).as_deref() != Some("0") {
            assert!(
                std::time::Instant::now() < deadline,
                "the session never ended"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        harness.get_by_label("Run").click();
        step_until_visible(&mut harness, "session settings are gone");
        harness.get_by_label("Reconnect").click();
        step_until(&mut harness, "the console reconnecting", |harness| {
            harness
                .query_by_label_contains("session settings are gone")
                .is_none()
                && harness.state().open_consoles().any(|console| {
                    matches!(
                        console.session(),
                        dbrover_engine::SessionState::Connected(_)
                    )
                })
        });
        harness.get_by_label("Run").click();
        step_until(&mut harness, "the query running again", |harness| {
            harness
                .state()
                .open_consoles()
                .any(|console| console.last_run_completed())
        });

        drop(harness);
        first_value(
            &runtime,
            &mut admin,
            &format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"),
        );
    }

    /// Opens a console on the shop's data source and focuses its editor.
    fn open_console(harness: &mut Harness<'_, DbRoverApp>) {
        step_until_visible(harness, "Expand shop");
        harness.get_by_label("shop").click_secondary();
        harness.run();
        // The Welcome tab has a card of the same name; the context menu comes first.
        harness
            .get_all_by_label("New query console")
            .next()
            .unwrap()
            .click();
        step_until_editor(harness);
        harness.get_by_role(Role::MultilineTextInput).focus();
        harness.run();
    }

    /// Waits for the editor of a console just opened: one frame wasn't always enough on a busy
    /// macOS runner, and the editor wasn't there yet to focus.
    fn step_until_editor(harness: &mut Harness<'_, DbRoverApp>) {
        step_until(harness, "the console's editor appearing", |harness| {
            harness.query_by_role(Role::MultilineTextInput).is_some()
        });
    }

    fn editor_text(harness: &Harness<'_, DbRoverApp>) -> String {
        harness
            .get_by_role(Role::MultilineTextInput)
            .value()
            .unwrap_or_default()
    }

    #[test]
    fn formats_a_statement_undoes_it_in_one_step_and_follows_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_console(&mut harness);
        let typed = "select id,customer from orders where id=1";
        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text(typed);
        // Every wait below is on a condition or a fixed two frames, never `run()`: the console's
        // connection spinner can keep the app repainting, and `run()` then fails on its frame
        // limit (it did on a busy CI runner).
        step_until(&mut harness, "the query to be typed", |harness| {
            editor_text(harness) == typed
        });

        harness.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            egui::Key::L,
        );
        step_until(&mut harness, "the statement to be formatted", |harness| {
            editor_text(harness) == "SELECT\n    id,\n    customer\nFROM orders\nWHERE id = 1"
        });
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        step_until(
            &mut harness,
            "one undo to restore the typed text",
            |harness| editor_text(harness) == typed,
        );

        harness.get_by_label("View").click();
        harness.run_steps(2);
        harness.get_by_label_contains("Settings…").click();
        harness.run_steps(2);
        harness.get_by_label("Editor").click();
        harness.run_steps(2);
        harness.get_by_label("lower").click();
        harness.run_steps(2);
        close_settings_tab(&mut harness);
        harness.get_by_label("Code").click();
        harness.run_steps(2);
        harness.get_by_label_contains("Format all").click();
        step_until(
            &mut harness,
            "the console to be formatted in lower case",
            |harness| {
                editor_text(harness) == "select\n    id,\n    customer\nfrom orders\nwhere id = 1"
            },
        );
        step_until(&mut harness, "the settings file", |_| {
            std::fs::read_to_string(dir.path().join("settings.toml"))
                .is_ok_and(|text| text.contains("keyword_case = \"lower\""))
        });
    }

    #[test]
    fn underlines_problems_while_typing_and_explains_them_on_hover() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_console(&mut harness);

        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("select * from orders where id = null;\nselect id from orders where");
        // Checked once typing pauses.
        step_until_visible(&mut harness, "1 error, 1 warning");
        let squiggles: Vec<egui::Rect> = harness
            .state()
            .consoles
            .open_consoles()
            .flat_map(|console| console.squiggle_rects().collect::<Vec<_>>())
            .collect();
        assert_eq!(squiggles.len(), 2, "one squiggle per problem");

        harness.hover_at(squiggles[0].center());
        step_until_visible(&mut harness, "= NULL is never true; use IS NULL");
        harness.get_by_label_contains("null-comparison");
        harness.hover_at(squiggles[1].center());
        step_until_visible(&mut harness, "Syntax error: expected an expression");
    }

    #[test]
    fn completes_tables_after_from_and_an_aliases_columns_after_its_dot() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
             CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT);",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_console(&mut harness);
        let editor_is = |harness: &Harness<'_, DbRoverApp>, text: &str| {
            harness
                .query_by(|node| {
                    node.role() == Role::MultilineTextInput && node.value().as_deref() == Some(text)
                })
                .is_some()
        };

        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("SELECT * FROM cus");
        step_until(&mut harness, "the table to be suggested", |harness| {
            harness.query_by_label("customers").is_some()
        });
        assert!(
            harness.query_by_label("customer").is_none(),
            "after FROM, tables are offered, not columns"
        );
        harness.key_press(egui::Key::Enter);
        harness.run();
        assert!(editor_is(&harness, "SELECT * FROM customers"));

        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text(" c WHERE c.na");
        step_until(
            &mut harness,
            "the alias's column to be suggested",
            |harness| harness.query_by_label("name").is_some(),
        );
        harness.key_press(egui::Key::Enter);
        harness.run();
        assert!(editor_is(
            &harness,
            "SELECT * FROM customers c WHERE c.name"
        ));
    }

    #[test]
    fn tells_when_a_newer_release_is_out_and_when_it_is_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let (_layer, feed) = log_console::pipeline();
        let config = engine_config_with_releases(dir.path(), FixedReleases::tagged("v99.0.0"));
        let mut harness =
            harness_at_default_size().build_eframe(|cc| DbRoverApp::new(cc, feed, config).unwrap());

        // Checked at start-up: the status bar says so, and its link opens the dialog.
        step_until_visible(&mut harness, "DbRover 99.0.0 is available");
        harness.get_by_label("DbRover 99.0.0 is available").click();
        step_until_visible(&mut harness, "DbRover 99.0.0 is available (you have");
        harness.get_by_label("Open release page");

        // The fake installer "installs" at once; the dialog and the status bar then ask for a
        // restart, which this test doesn't take, since it would close the harness's window.
        // A modal that has just opened is laid out again on its next frame; a click before then
        // can land outside it, which closes it.
        harness.run_steps(2);
        harness.get_by_label("Install and restart").click();
        step_until_visible(&mut harness, "DbRover 99.0.0 is installed.");
        harness.get_by_label("Restart now");
        harness.get_by_label("Restart to finish updating");
        drop(harness);

        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Engine running");
        harness.get_by_label("Help").click();
        harness.run_steps(2);
        harness.get_by_label("Check for updates…").click();
        step_until_visible(&mut harness, "You're up to date");
        assert!(harness.query_by_label_contains("is available").is_none());
    }

    /// Edits the `ada` cell of the open orders to `Ada Lovelace`, leaving it to be submitted.
    fn rename_ada(harness: &mut Harness<'_, DbRoverApp>) {
        let cell_editor = |harness: &Harness<'_, DbRoverApp>| {
            harness
                .query_by(|node| {
                    node.role() == Role::TextInput && node.value().as_deref() == Some("ada")
                })
                .is_some()
        };

        harness.get_by_label("ada").click();
        // One frame lands the click. The engine is still describing the table, and each of its
        // answers wakes the app, so `run` here could exceed its steps; the loop below waits.
        harness.step();
        // F2 edits once the table has been described; until then it does nothing.
        let deadline = std::time::Instant::now() + WAIT_TIMEOUT;
        while !cell_editor(harness) {
            assert!(
                std::time::Instant::now() < deadline,
                "the cell editor never opened"
            );
            harness.key_press(egui::Key::F2);
            harness.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness
            .get_by(|node| node.role() == Role::TextInput && node.value().as_deref() == Some("ada"))
            .type_text("Ada Lovelace");
        harness.key_press(egui::Key::Enter);
        harness.run();
        harness.get_by_label("1 changed cell");
        assert!(
            harness
                .query_by(|node| {
                    node.role() == Role::TextInput
                        && node.value().as_deref() == Some("Ada Lovelace")
                })
                .is_none(),
            "Enter closes the editor and keeps it closed"
        );
    }

    /// Saves `shop` over a database of two orders, at `safety`.
    fn save_orders_at(dir: &Path, safety: dbrover_core::SafetyLevel) {
        let shop = save_shop(
            dir,
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
             INSERT INTO orders VALUES (1, 'ada'), (2, 'bob');",
        );
        DataSourceFile::new(dir.join("data_sources.toml"))
            .save(&[dbrover_core::DataSource { safety, ..shop }])
            .unwrap();
    }

    fn customer_of_order_1(dir: &Path) -> String {
        rusqlite::Connection::open(dir.join("shop.db"))
            .unwrap()
            .query_row("SELECT customer FROM orders WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[test]
    fn a_careful_data_source_asks_before_a_grid_edit_naming_itself() {
        let dir = tempfile::tempdir().unwrap();
        save_orders_at(dir.path(), dbrover_core::SafetyLevel::Careful);
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_orders(&mut harness, "2 rows");
        harness.get_by_label_contains("Careful");
        harness.get_by(|node| {
            node.role() == Role::ComboBox && node.value().as_deref() == Some("Manual commit")
        });

        rename_ada(&mut harness);
        harness.get_by_label("Submit").click();
        step_until_visible(&mut harness, "Apply edits to \u{201c}shop\u{201d}?");
        harness
            .get_by_label_contains("\u{201c}shop\u{201d} is careful: this updates 1 edited row.");
        assert_eq!(
            customer_of_order_1(dir.path()),
            "ada",
            "nothing runs before the answer"
        );
        // The dialog settles where it is centred before a pointer can find its buttons.
        harness.run();
        harness.get_by_label("Apply").click();

        step_until(&mut harness, "the edit being saved", |harness| {
            harness.query_by_label("1 changed cell").is_none()
                && harness.query_by_label("Saving…").is_none()
        });
        // Manual commit mode opened a transaction with the first statement, so the edit waits
        // in it for Commit.
        harness.get_by_label("● Transaction open");
        assert_eq!(customer_of_order_1(dir.path()), "ada");
        harness.get_by_label("Commit").click();
        step_until_visible(&mut harness, "Committed");
        assert_eq!(customer_of_order_1(dir.path()), "Ada Lovelace");
    }

    #[test]
    fn a_read_only_data_source_says_why_it_refused_a_statement() {
        let dir = tempfile::tempdir().unwrap();
        save_orders_at(dir.path(), dbrover_core::SafetyLevel::ReadOnly);
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_console(&mut harness);
        harness.get_by_label_contains("Read-only");

        harness
            .get_by_role(Role::MultilineTextInput)
            .type_text("UPDATE orders SET customer = 'x' WHERE id = 1");
        harness.run();
        harness.get_by_label("Run all").click();

        step_until_visible(
            &mut harness,
            "Refused: this statement changes data, and \u{201c}shop\u{201d} is read-only.",
        );
        assert_eq!(customer_of_order_1(dir.path()), "ada");
    }

    #[test]
    fn red_suggests_careful_in_the_data_source_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let shop = save_shop(dir.path(), "CREATE TABLE t (id INTEGER)");
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        step_until_visible(&mut harness, "Expand shop");
        harness.get_by_label("shop").click_secondary();
        harness.run();
        harness.get_by_label("Edit…").click();
        harness.run();

        harness.get_by_label("Red").click();
        harness.run();
        harness.get_by_label("Red usually marks production.");
        harness.get_by_label("Make it careful").click();
        harness.run();
        assert!(
            harness
                .query_by_label("Red usually marks production.")
                .is_none()
        );
        harness.get_by_label("Save").click();

        step_until(&mut harness, "the data source being saved", |_| {
            DataSourceFile::new(dir.path().join("data_sources.toml"))
                .load()
                .is_ok_and(|saved| {
                    saved.first().map(|ds| ds.safety) == Some(dbrover_core::SafetyLevel::Careful)
                })
        });
        let saved = DataSourceFile::new(dir.path().join("data_sources.toml"))
            .load()
            .unwrap();
        assert_eq!(saved[0].id, shop.id);
        assert_eq!(saved[0].color, Some(dbrover_core::SourceColor::Red));
    }

    #[test]
    fn edits_a_cell_and_submits_it_as_an_update() {
        let dir = tempfile::tempdir().unwrap();
        save_shop(
            dir.path(),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
             INSERT INTO orders VALUES (1, 'ada'), (2, 'bob');",
        );
        let (_layer, feed) = log_console::pipeline();
        let mut harness = start_app(dir.path(), feed);
        open_orders(&mut harness, "2 rows");
        rename_ada(&mut harness);
        harness.get_by_label("Submit").click();

        // Submit swaps "1 changed cell" for "Saving…" at once; only when that goes too has the
        // engine written the UPDATE. Waiting on the first label alone raced the database read
        // below, and lost on the slower Linux and Windows CI runners.
        step_until(&mut harness, "the edit being saved", |harness| {
            harness.query_by_label("1 changed cell").is_none()
                && harness.query_by_label("Saving…").is_none()
        });
        harness.get_by_label("Ada Lovelace");
        let saved: String = rusqlite::Connection::open(dir.path().join("shop.db"))
            .unwrap()
            .query_row("SELECT customer FROM orders WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(saved, "Ada Lovelace");
    }
}
