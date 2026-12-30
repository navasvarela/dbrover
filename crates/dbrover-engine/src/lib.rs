//! The DbRover engine: owns every piece of I/O on its own tokio runtime and talks to the UI
//! only through [`Command`]s and [`Event`]s.
//!
//! The UI thread must never wait on a database, so it never calls into a driver directly.
//! It sends commands with [`EngineHandle::send`] and drains events with
//! [`EngineHandle::try_recv`] once per frame. See `docs/adr/0003-ui-engine-message-passing.md`.

mod accepted_settings;
mod cloud_sign_in;
mod command_loop;
mod config_files;
mod console_files;
mod data_search;
mod diagram_files;
mod dump_programs;
mod dumps;
mod environment;
mod events;
mod export;
mod export_file;
mod export_programs;
mod handle;
mod history;
mod keep_awake;
mod kept_runs;
mod keymap;
mod open;
mod outside_changes;
mod password_commands;
mod passwords;
mod pictures;
mod program_run;
mod programs;
mod projects;
mod protocol;
mod query_folders;
pub mod read_only;
pub mod read_write;
mod registry;
mod releases;
mod repaint;
mod report_activity;
mod report_disk;
mod report_explain;
mod report_files;
mod report_source;
mod report_worker;
#[cfg(test)]
mod repository_rename_tests;
mod restores;
mod saved_dump_runs;
mod schema_snapshot;
mod self_dumps;
mod session;
mod settings;
mod sql_files;
mod stop_signals;
mod tiles;
mod transfer;
mod tunnels;
mod updater;
mod value_files;

pub use accepted_settings::{HeldBack, SettingsCheck, SettingsToReview};
pub use data_search::{
    BilledCost, PlannedTable, SearchEnd, SearchLimits, SearchPlan, SearchQuestion, SearchRequest,
    TABLE_TIME_LIMIT, TableOutcome, TableSearched,
};
pub use dbrover_ssh::HostKey;
pub use dump_programs::{ProgramLine, ProgramPaths, ProgramQuery, UntrustedProgram};
pub use dumps::{DumpDone, DumpFailure, DumpProgress, DumpRun, DumpRunId, DumpStart};
pub use environment::ProcessEnvironment;
pub use export::{Export, ExportAll};
pub use export_programs::ExportProgramRequest;
pub use handle::{EngineConfig, EngineError, EngineHandle, IDLE_PING_AFTER};
pub use keep_awake::{KEEP_AWAKE_AFTER, KeepAwake};
pub use kept_runs::{
    DEFAULT_KEPT_RUNS_TOTAL, KEPT_FOR, KeptRun, clear_results, discard, discard_superseded,
    kept_runs, sweep, sweep_results,
};
pub use open::{OpenError, SourceAccess, open_data_source, open_data_source_for_mcp};
pub use outside_changes::Noticed;
pub use password_commands::{PASSWORD_COMMAND_TIMEOUT, PasswordCommandError, PasswordCommands};
pub use passwords::PasswordNeeded;
pub use programs::{
    Invocation, ProcessRunner, ProgramFailure, ProgramId, ProgramOutput, ProgramRequest,
    ProgramRunner,
};
pub use protocol::{
    Activity, Command, ConsoleId, CostApproval, DatabaseFile, DdlFailure, DescribedTable, Document,
    EditFailure, Event, Exporter, ImportFailure, OwnSession, PasswordKept, PasswordUpdate, Picture,
    QueryFolderProblem, ReportSaveFailure, ReportText, RowEdit, RowsImport, RunId, RunOrigin,
    RunOutcome, RunPurpose, SessionState, StatementCheck, StatementFailure, StatementSummary,
    TableExport, TransactionEnd, TransactionMode, ValueBytes, ValueRequest,
};
pub use releases::{GithubReleases, Release, ReleaseError, ReleaseFeed};
pub use repaint::Repaint;
pub use report_disk::disk_budget;
pub use report_source::ReportSource;
pub use report_worker::{RunStopper, RunWatch, WorkerRun};
pub use restores::{DumpFileFound, RestoreDone, RestoreRun};
pub use saved_dump_runs::{HeadlessDump, run_saved_dump};
pub use schema_snapshot::{read_schema, read_snapshot_file};
pub use session::generate::read_ddl_scope;
pub use sql_files::WatchedFile;
pub use stop_signals::StopSignals;
pub use tiles::{HttpTiles, TileSource};
pub use tunnels::Tunnels;
pub use updater::{
    InstallError, InstallSupport, InstalledUpdate, PackagerInstaller, Restart, StagedInstaller,
    UpdateInstaller,
};
