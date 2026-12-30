//! Where DbRover keeps its files and secrets. See `docs/persistence.md` for the full layout.
//!
//! Everything here blocks (file system, OS keychain). The engine calls it from tokio's
//! blocking pool, never from an async worker or the UI thread.

mod accepted_settings;
mod atomic;
mod config_text;
mod consoles;
mod csv;
mod custom;
mod data_sources;
mod diagrams;
mod file_version;
mod gitignore;
mod history;
mod in_place;
mod keymap;
mod mcp_grant;
mod paths;
mod portable;
mod previous_install;
mod projects;
mod query_folders;
mod reports;
mod saved_dumps;
mod secrets;
mod settings;
mod settings_folder;
mod sql_files;

pub use accepted_settings::{AcceptedSettings, AcceptedSettingsError, AcceptedSettingsFile};
pub use consoles::{
    ConsoleFiles, ConsoleKey, ConsoleName, ConsoleStoreError, InvalidConsoleName, ReadConsole,
    SavedConsole,
};
pub use csv::{CsvError, CsvReader, CsvRecord, Separator};
pub use custom::{
    ActionBody, ActionId, ActionTarget, Checked, CommandAction, CommandOutput, CustomAction,
    CustomFile, CustomFileKind, CustomFiles, DEFAULT_COMMAND_TIMEOUT, Rgb, Snippet, SnippetBody,
    StdinFormat, ThemeOverrides, ThemeToken, TrustError, TrustedCommand, TrustedCommands,
    TrustedCommandsFile, driver_id, parse_actions, parse_exports, parse_snippets, parse_theme,
};
pub use data_sources::{DataSourceFile, StoreError};
pub use dbrover_core::BlobId;
pub use diagrams::{
    DiagramFile, DiagramFiles, DiagramFolder, DiagramKey, DiagramName, DiagramStoreError,
    InvalidDiagramName, PlacedTable, ReadDiagram, SavedDiagram,
};
pub use file_version::{FileVersion, Snapshot};
pub use gitignore::{GITIGNORE, GitStatus, GitignoreAdded, add_gitignore};
pub use history::{
    CombineCaps, CombineMetrics, DEFAULT_RUNS_KEPT, HandoffMetrics, History, HistoryEntry,
    HistoryError, HistoryExportError, HistoryFile, HistoryOutcome, HistoryQuery, HistorySource,
    HistorySourceKind, KeptColumn, LakeMetrics, NamedCell, OutputMetrics, PartMetrics,
    ReplacedCell, ReportRun, RowChange, RowChangeKind, RunError, RunId, RunOrigin, RunOutcome,
    RunProfile, SourceCaps, SourceMetrics, SourcePhases, StepMetrics, UsedReport, redact_secrets,
};
pub use in_place::InPlaceError;
pub use keymap::{KeymapBindings, KeymapError, KeymapFile};
pub use mcp_grant::McpGrant;
pub use paths::{APP_NAME, AppPaths};
pub use portable::{
    DataSourceImport, Difference, EntryStatus, ImportChoice, ImportChoices, ImportPlan,
    ImportPreview, Incoming, MissingPath, PortableError, ProjectImport, read_export, write_export,
};
pub use previous_install::{
    Adoption, AdoptionError, CopiedInstall, InstallFolders, adopt_previous_install,
    find_previous_install,
};
pub use projects::{
    InvalidSchemaScope, InvalidSlug, InvalidTimeout, McpOverrides, McpPermissions, Project,
    ProjectFile, ProjectSlug, ProjectStoreError, Projects, SchemaScope, StatementTimeout,
};
pub use query_folders::{
    QueryFile, QueryFolderError, QueryFolderListing, QuerySubfolder, QueryTree, expand_home,
    home_relative, read_query_folder,
};
pub use reports::{ReportFiles, ReportName, ReportSaveError};
pub use saved_dumps::{
    DEFAULT_KEEP, DUMP_SCHEDULES_FILE_NAME, Day, SAVED_DUMPS_FILE_NAME, SavedDump, SavedDumpsError,
    SavedDumpsFile, Schedule, ScheduleState, ScheduleStatesFile, TimeOfDay, dump_file_name,
};
pub use secrets::{Secret, SecretError, SecretStore, os_keychain};
pub use settings::{
    ActivitySettings, DataSearchSettings, DumpSettings, EditorSettings, ExplorerSettings,
    FormatSettings, GridSettings, HistorySettings, KeywordCase, LintSettings, MapBackground,
    ReportSettings, Settings, SettingsError, SettingsFile, UpdateSettings, ValuePanelSettings,
};
pub use settings_folder::{
    CONFIG_DIR_FLAG, CONFIG_DIR_VARIABLE, ChosenFolder, ChosenFolderError, ChosenFolderFile,
    FolderCheck, FolderOverrides, FolderRefusal, RelativeFolder, SettingsFolder, check_folder,
    settings_folder,
};
pub use sql_files::{
    SqlFileContents, SqlFileError, create_sql_file, modified, read_sql_file, write_sql_file,
};
