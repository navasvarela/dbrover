use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use dbrover_core::{
    CatalogMatches, CatalogPath, CatalogSearch, ChildrenPage, ChildrenQuery, ColumnInfo,
    ConnectionConfig, CostEstimate, DataSource, DataSourceId, DdlRules, DriverKind, JobProgress,
    Password, PasswordCommand, PrincipalDescription, ProjectId, ReadPace, Rejection, RelationName,
    ResultShape, RoleDescription, Row, SearchableTable, ServerActivity, ServerInfo, SessionId,
    StopKind, StopOutcome, TableDescription, TableName, TablesToSearch, TransactionStatus,
    UserManagement, ValueAddress,
};
use dbrover_export::{ExportSpec, SqlTable};

use crate::data_search::{SearchEnd, SearchPlan, SearchRequest, TableSearched};
use dbrover_schema::Schema;
use dbrover_sql::generate::Scope;
use dbrover_sql::{ExistingTable, ParameterValues};
use dbrover_store::{
    ActionId, ConsoleKey, CustomFile, CustomFileKind, DiagramFile, DiagramKey, HistoryEntry,
    HistoryQuery, ImportPlan, ImportPreview, KeymapBindings, McpOverrides, McpPermissions, Project,
    Projects, QueryTree, ReportFiles, ReportName, ReportRun, RowChange, SavedConsole, SavedDiagram,
    SavedDump, ScheduleState, Secret, Separator, Settings, SqlFileContents, TrustedCommand,
    TrustedCommands,
};

use crate::{
    DumpDone, DumpFailure, DumpFileFound, DumpProgress, DumpRun, DumpRunId, DumpStart, Export,
    ExportAll, ExportProgramRequest, HeldBack, HostKey, InstalledUpdate, Noticed, PasswordNeeded,
    ProgramFailure, ProgramId, ProgramLine, ProgramOutput, ProgramPaths, ProgramQuery,
    ProgramRequest, Release, RestoreDone, RestoreRun, SettingsToReview, WatchedFile,
};

/// A file in the settings folder that the app shows as one document, which the engine
/// rewrites only over the version the app last saw (VC1b in `docs/version-control.md`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Document {
    Settings,
    Console(ConsoleKey),
    Diagram(DiagramKey),
}

/// Identifies a query console. Chosen by the UI, unique for the app's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConsoleId(pub u64);

/// Identifies one execution in a console, so events from an older run can be told apart.
/// Chosen by the UI, unique for the app's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId(pub u64);

/// A request from the UI to the engine.
///
/// Shutting the [`EngineHandle`](crate::EngineHandle) down closes the command channel, which is
/// how the UI asks the engine to stop.
#[derive(Debug)]
pub enum Command {
    /// Creates or updates (matched by id) a data source, storing its password and its SSH
    /// login's secret if they are set. Answered by [`Event::DataSourceSaved`] or
    /// [`Event::DataSourceSaveFailed`].
    SaveDataSource {
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
    },
    /// Replaces a data source's DDL rules, leaving the rest of its settings as they are.
    /// Answered by [`Event::DataSourceSaved`] or [`Event::DataSourceSaveFailed`].
    SaveDdlRules {
        data_source: DataSourceId,
        rules: Box<DdlRules>,
    },
    /// Disconnects, forgets the data source and removes its saved password.
    DeleteDataSource(DataSourceId),
    /// Adds a project, invisible to MCP, with a slug made from its name. The UI picks the id,
    /// so it can move a data source into the new project right after. Answered by
    /// [`Event::ProjectSaved`] or [`Event::ProjectSaveFailed`].
    CreateProject {
        id: ProjectId,
        name: String,
    },
    /// Changes a project's name, keeping its slug. Answered by [`Event::ProjectSaved`] or
    /// [`Event::ProjectSaveFailed`].
    RenameProject {
        id: ProjectId,
        name: String,
    },
    /// Sets whether MCP clients may use the project, and what it sets differently from the
    /// MCP defaults. Answered by [`Event::ProjectSaved`] or [`Event::ProjectSaveFailed`].
    SaveProjectMcp {
        id: ProjectId,
        mcp_enabled: bool,
        overrides: McpOverrides,
    },
    /// Replaces what projects allow MCP clients when they don't say otherwise. Answered by
    /// [`Event::McpDefaultsSaved`] or [`Event::McpDefaultsSaveFailed`].
    SaveMcpDefaults(McpPermissions),
    /// Saves the password of the data source's MCP login, or removes it with `None`. Only
    /// failures are answered, by [`Event::DataSourceSaveFailed`].
    SaveMcpPassword {
        id: DataSourceId,
        password: Option<Password>,
    },
    /// Moves the project's data sources to no project, then forgets the project. Never
    /// deletes a data source. Answered by an [`Event::DataSourceSaved`] per data source moved,
    /// then [`Event::ProjectDeleted`], or by [`Event::ProjectSaveFailed`].
    DeleteProject(ProjectId),
    /// Puts a data source in a project, or in no project. Answered by
    /// [`Event::DataSourceSaved`] or [`Event::DataSourceSaveFailed`].
    MoveToProject {
        data_source: DataSourceId,
        project: Option<ProjectId>,
    },
    /// Writes the data sources, the projects, and every project those data sources are in,
    /// to a file another machine can import. Never a password. Answered by
    /// [`Event::DataSourcesExported`].
    ExportDataSources {
        path: PathBuf,
        data_sources: Vec<DataSourceId>,
        projects: Vec<ProjectId>,
    },
    /// Reads an exported file and compares it with the data sources and projects here,
    /// changing nothing. Answered by [`Event::ImportPreviewed`].
    PreviewImport(PathBuf),
    /// Saves what the user chose to import: the projects first, then the data sources, each
    /// added or replacing the one with its id. Answered by an [`Event::ProjectSaved`] and
    /// [`Event::DataSourceSaved`] for each, then [`Event::ImportApplied`].
    ApplyImport(ImportPlan),
    /// Connects with these settings, and the secrets typed with them, without saving them,
    /// then disconnects. Answered by [`Event::ConnectionTested`].
    TestConnection {
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
    },
    Connect(DataSourceId),
    /// The password the user typed at the prompt that [`Event::PasswordNeeded`] opened, for
    /// the secret it asked for. Kept in memory until DbRover quits, and also saved to the
    /// keychain if `save` is set. The UI connects again afterwards. Answered by
    /// [`Event::PasswordProvided`].
    ProvidePassword {
        data_source: DataSourceId,
        /// The settings the prompt named, which typing a password for them accepts if the data
        /// source is new to this computer.
        shown: Box<ConnectionConfig>,
        secret: Secret,
        password: Password,
        save: bool,
    },
    /// Trusts the SSH server's host key that [`Event::HostKeyUnknown`] showed, by adding it
    /// to `known_hosts`. The UI connects again afterwards. Answered by
    /// [`Event::HostKeyTrusted`].
    TrustHostKey {
        data_source: DataSourceId,
        key: HostKey,
    },
    /// Trusts the data source's password command that [`Event::PasswordCommandUntrusted`]
    /// showed, as it was shown, by recording it in `trusted_commands.toml`. The UI connects
    /// again afterwards. Answered by [`Event::TrustedCommandsLoaded`].
    TrustPasswordCommand {
        data_source: DataSourceId,
        /// The settings the prompt named, accepted as [`Command::ProvidePassword`]'s are.
        shown: Box<ConnectionConfig>,
        command: PasswordCommand,
    },
    /// Accepts the settings that [`Event::SettingsNotAccepted`] showed, as they were shown, by
    /// recording them in `accepted_settings.toml`. The UI connects again afterwards. Answered
    /// by [`Event::SettingsAccepted`].
    AcceptSettings {
        data_source: DataSourceId,
        config: Box<ConnectionConfig>,
    },
    /// Disconnects the explorer's connection and every console's connection to the data
    /// source, rolling back their open transactions.
    Disconnect(DataSourceId),
    /// Lists the children of a catalog node, or the part of them `query` asks for,
    /// connecting first if needed. Answered by [`Event::ChildrenLoaded`].
    LoadChildren {
        id: DataSourceId,
        path: CatalogPath,
        query: ChildrenQuery,
    },
    /// Searches the data source's whole catalog by name on the server (C0g), on its open
    /// connection. Answered by [`Event::CatalogSearched`].
    SearchCatalog {
        id: DataSourceId,
        search: CatalogSearch,
    },
    /// Answered by [`Event::DefinitionLoaded`].
    LoadDefinition {
        id: DataSourceId,
        path: CatalogPath,
    },
    /// Creates a new, empty database file, refusing to overwrite an existing one. Answered by
    /// [`Event::DatabaseFileCreated`].
    CreateDatabaseFile(DatabaseFile),
    /// Runs statements in order on the console's own connection, connecting it to
    /// `data_source` first if needed, and stops at the first failure. Each statement's first
    /// page of rows is reported; the last statement's remaining rows stay available through
    /// [`Command::FetchMore`] until the next run.
    ///
    /// With `parameters`, each statement's `:name` parameters take their values: bound where
    /// the driver binds them, written as literals where it doesn't. A statement whose
    /// parameter has no value fails without being sent. With none, statements go as typed.
    /// The history records each statement as typed, followed by a comment naming its values.
    ///
    /// On a data source with a cost guard, a statement the guard holds (one that would read a
    /// whole table, or scan more than its limit) isn't run unless `cost` allows it:
    /// [`Event::CostHeld`] says which, and the run stops there.
    Execute {
        console: ConsoleId,
        data_source: DataSourceId,
        run: RunId,
        statements: Vec<String>,
        parameters: ParameterValues,
        transactions: TransactionMode,
        purpose: RunPurpose,
        origin: RunOrigin,
        cost: CostApproval,
    },
    /// Commits or rolls back the console's open transaction. Answered by
    /// [`Event::TransactionEnded`].
    EndTransaction {
        console: ConsoleId,
        end: TransactionEnd,
    },
    /// Reads the next page of the run's last statement.
    FetchMore {
        console: ConsoleId,
        run: RunId,
    },
    /// Stops the run's current statement, or discards its unread rows.
    Cancel {
        console: ConsoleId,
        run: RunId,
    },
    /// Connects a console whose connection was lost again, to the same data source, as a new
    /// session: whatever the old one had open is gone. A console that lost its connection
    /// refuses to run anything until then. Answered by [`Event::ConsoleSessionChanged`].
    ReconnectConsole(ConsoleId),
    /// Disconnects the console's connection, which rolls back its open transaction.
    CloseConsole(ConsoleId),
    /// Writes a console's text to its file. Saves are applied in the order sent. A failure is
    /// reported as [`Event::ConsoleSaveFailed`], and a file another program changed since the
    /// app last saw it isn't written but reported as [`Event::ConsoleChangedOnDisk`].
    SaveConsole {
        key: ConsoleKey,
        text: String,
    },
    /// Removes a console's file, if it exists.
    DeleteConsoleFile(ConsoleKey),
    /// Writes a diagram's file. Saves are applied in the order sent. A failure is reported as
    /// [`Event::DiagramSaveFailed`], and a file another program changed since the app last
    /// saw it isn't written but reported as [`Event::DiagramChangedOnDisk`].
    SaveDiagram {
        key: DiagramKey,
        file: DiagramFile,
    },
    /// Removes a diagram's file, if it exists.
    DeleteDiagram(DiagramKey),
    /// Writes a picture, such as a diagram's, to a file, replacing it once whole. Answered by
    /// [`Event::PictureExported`].
    ExportPicture {
        path: PathBuf,
        picture: Picture,
    },
    /// Reads a `.sql` file from anywhere on disk, to show in a console. Answered by
    /// [`Event::SqlFileRead`]. Reads, saves and checks of `.sql` files happen, and are
    /// answered, in the order sent.
    OpenSqlFile(PathBuf),
    /// Writes a console's text to a `.sql` file, replacing it in one step. Saves are applied in
    /// the order sent. Answered by [`Event::SqlFileSaved`].
    SaveSqlFile {
        console: ConsoleKey,
        path: PathBuf,
        text: String,
    },
    /// Writes generated DDL to a `.sql` file, replacing it in one step (W20). Answered by
    /// [`Event::DdlFileSaved`].
    SaveDdlFile {
        path: PathBuf,
        text: String,
    },
    /// Creates an empty `.sql` file, never over an existing one, for **New query here** (VC2).
    /// Answered by [`Event::SqlFileCreated`], in order with the other `.sql` file commands, so
    /// an [`Command::OpenSqlFile`] sent after it finds the file.
    CreateSqlFile(PathBuf),
    /// Looks at whether `.sql` files changed on disk since the times given. Answered by an
    /// [`Event::SqlFileChanged`] for each one that did, before anything sent after it is.
    CheckSqlFiles(Vec<WatchedFile>),
    /// Resolves and describes a table on the explorer's connection, connecting first if
    /// needed, so a console's open result isn't disturbed. Answered by
    /// [`Event::TableDescribed`].
    DescribeTable {
        data_source: DataSourceId,
        table: RelationName,
    },
    /// Reads a value the grid didn't keep whole, by its row's key, on the explorer's
    /// connection, so a console's unread rows and open transaction aren't disturbed (W19c).
    /// Answered by [`Event::ValueRead`] with `read`.
    ReadValue {
        data_source: DataSourceId,
        read: RunId,
        request: ValueRequest,
    },
    /// Writes a value's raw bytes to `path`, from the value panel's **Save…**. Answered by
    /// [`Event::ValueSaved`].
    SaveValue {
        path: PathBuf,
        bytes: Vec<u8>,
    },
    /// Fetches the map tile at `url` for the value panel's basemap, from the tile cache or the
    /// tile server. Answered by [`Event::TileFetched`]. Sent only while the user has chosen a
    /// map background (W19g).
    FetchTile(String),
    /// Stops the [`Command::ReadValue`] `read`, if it is still running.
    CancelReadValue {
        data_source: DataSourceId,
        read: RunId,
    },
    /// Describes each table, in order, on the explorer's connection, connecting first if
    /// needed, for a diagram. Answered by one [`Event::TablesDescribed`] once all are. The
    /// explorer's connection serves its requests in order, so a caller with many tables sends
    /// a few at a time, letting the explorer's own requests through in between.
    DescribeTables {
        data_source: DataSourceId,
        tables: Vec<RelationName>,
    },
    /// Describes the role at `path` (a node of the roles folder) on the explorer's
    /// connection, for editing or dropping it. Answered by [`Event::RoleDescribed`].
    DescribeRole {
        data_source: DataSourceId,
        path: CatalogPath,
    },
    /// Describes the account, login, user or role at `path` (a node of a users, logins or
    /// roles folder, W18) on the explorer's connection, for its dialogs. Answered by
    /// [`Event::PrincipalDescribed`].
    DescribePrincipal {
        data_source: DataSourceId,
        path: CatalogPath,
    },
    /// Reads what the server offers for managing its users and what this login may do there,
    /// on the explorer's connection, when a users folder first loads (W18). Answered by
    /// [`Event::UserManagementLoaded`].
    LoadUserManagement(DataSourceId),
    /// Reads what the data source's server is doing, for its Server activity tab (W15), on a
    /// connection of the tab's own, opened by the first read and kept until
    /// [`Command::CloseActivity`]. Reads are never recorded in the history. Answered by
    /// [`Event::ActivityRead`]; the connection's state by [`Event::ActivitySessionChanged`].
    ReadActivity(DataSourceId),
    /// Sends the statement the last [`Command::ReadActivity`] wrote to stop `session`, on the
    /// activity tab's connection. Refused on a read-only data source, for the tab's own
    /// session, and for a session or stop the last read didn't list. Recorded in the history.
    /// Answered by [`Event::SessionStopped`].
    StopSession {
        data_source: DataSourceId,
        session: SessionId,
        kind: StopKind,
    },
    /// Closes the activity tab's connection.
    CloseActivity(DataSourceId),
    /// Lists the tables a data search reads and writes each one's statement (W16), on a
    /// connection of the Search data tab's own, always opened read-only, kept until
    /// [`Command::CloseDataSearch`]. Answered by [`Event::DataSearchPlanned`], whose plan says
    /// whether to ask before running it; nothing is read from a table yet.
    PlanDataSearch {
        data_source: DataSourceId,
        run: RunId,
        request: SearchRequest,
    },
    /// Runs the plan [`Command::PlanDataSearch`] made for `run`, one table at a time, each in
    /// the engine's read-only mode under the request's time limit. Answered by
    /// [`Event::DataSearchTableStarted`] and [`Event::DataSearchTableSearched`] for each table,
    /// then [`Event::DataSearchEnded`]. Recorded in the history once, when it ends.
    RunDataSearch {
        data_source: DataSourceId,
        run: RunId,
    },
    /// Stops the table being read and the search with it; what was found stays found.
    CancelDataSearch {
        data_source: DataSourceId,
        run: RunId,
    },
    /// Lists the tables under a scope for the Search data tab's **Change…**, to tick some, on
    /// the tab's connection. Answered by [`Event::SearchTablesListed`].
    ListSearchTables {
        data_source: DataSourceId,
        tables: TablesToSearch,
    },
    /// Closes the Search data tab's connection.
    CloseDataSearch(DataSourceId),
    /// Runs statements that create or change database objects (the object helpers' DDL), in
    /// order, on the explorer's connection to the data source, connecting first if needed.
    /// Where the dialect's DDL is transactional they run in one transaction, so a failure
    /// undoes the ones before it; elsewhere each commits as it runs, and a failure stops at
    /// that statement. Refused on a read-only data source. Each statement sent is recorded in
    /// the history. Answered by [`Event::DdlApplied`].
    ApplyDdl {
        data_source: DataSourceId,
        statements: Vec<String>,
    },
    /// Loads the statement that creates the table, view or role at `path`, for Copy DDL, on
    /// the explorer's connection: the catalog's definition where the database keeps one, or
    /// for a table where it doesn't (PostgreSQL, SQL Server), one rebuilt from the table's
    /// description and its constraints. A role's is rebuilt from its description, without
    /// its password. A table's leaves out the columns `rules` say to, and whatever names
    /// them (W20): the data source's rules, as the app has them now. Answered by
    /// [`Event::DdlLoaded`].
    LoadDdl {
        data_source: DataSourceId,
        path: CatalogPath,
        rules: DdlRules,
    },
    /// Reads the table, schema or schema's tables folder at `path` as generated DDL's models
    /// (W20), on the explorer's connection: each table, and a schema's views, read once, so
    /// the Generate DDL tab writes them again as its options change without asking the server.
    /// Answered by [`Event::DdlScopeLoaded`].
    LoadDdlScope {
        data_source: DataSourceId,
        path: CatalogPath,
    },
    /// Loads the table at `path` as Modify table starts from it, on the explorer's
    /// connection: its description and its constraints by name. Answered by
    /// [`Event::TableLoaded`].
    LoadTable {
        data_source: DataSourceId,
        path: CatalogPath,
    },
    /// Reads every table, index and view of `schema` in the data source's configured database,
    /// for schema compare and snapshots, on the explorer's connection. Answered by
    /// [`Event::SchemaDescribed`].
    DescribeSchema {
        data_source: DataSourceId,
        schema: String,
    },
    /// Reads `schema` as [`Command::DescribeSchema`] does and writes its snapshot to `path`,
    /// beside it first and renamed into place once whole. Answered by
    /// [`Event::SchemaSnapshotSaved`].
    SaveSchemaSnapshot {
        data_source: DataSourceId,
        schema: String,
        path: PathBuf,
    },
    /// Reads the schema snapshot file at `path`, for a compare tab's side. Answered by
    /// [`Event::SchemaSnapshotRead`].
    ReadSchemaSnapshot {
        path: PathBuf,
    },
    /// Inserts the rows of a CSV file into a table, on the explorer's connection to the data
    /// source, all in one transaction: in batches of several rows per `INSERT`, and rolled back
    /// at the first failure, which names the line it was on. Refused on a read-only data
    /// source and where [`dbrover_sql::Dialect::import_refusal`] says. Reports
    /// [`Event::ImportProgress`] after each batch, then [`Event::RowsImported`].
    ImportRows {
        data_source: DataSourceId,
        import: RowsImport,
    },
    /// Runs the grid's generated `DELETE`s, `UPDATE`s and `INSERT`s on the console's
    /// connection, all or none: each must change exactly one row. Inside an open transaction
    /// they stay part of it (behind a savepoint); otherwise they commit together. Refused on a
    /// read-only data source. Each statement sent is recorded in the history, with its row's
    /// change. Answered by [`Event::EditsApplied`].
    ApplyEdits {
        console: ConsoleId,
        statements: Vec<RowEdit>,
    },
    /// Asks the console's own connection whether the database would accept each statement,
    /// without running any (see `Connection::validate`). Never connects: a console that
    /// isn't connected has every statement skipped. Answered by
    /// [`Event::StatementsValidated`].
    ValidateStatements {
        console: ConsoleId,
        statements: Vec<String>,
    },
    /// Reads `keymap.toml` again. Answered by [`Event::KeymapLoaded`].
    ReloadKeymap,
    /// Writes a new `keymap.toml` holding `text`, unless one exists, then reads it.
    /// Answered by [`Event::KeymapLoaded`].
    CreateKeymap {
        text: String,
    },
    /// Reads `settings.toml` again. Answered by [`Event::SettingsLoaded`].
    ReloadSettings,
    /// Replaces `settings.toml` with these settings. Answered by [`Event::SettingsLoaded`], or
    /// by [`Event::SettingsChangedOnDisk`] if another program changed the file since the app
    /// last saw it, which isn't written then.
    SaveSettings(Settings),
    /// Reads the files in the settings folder again that another program may have changed
    /// (a `git pull`), as the window comes back to the front. Changed data sources and
    /// projects are answered with the events their own changes send, and changed documents
    /// with [`Event::SettingsChangedOnDisk`], [`Event::ConsoleChangedOnDisk`] and
    /// [`Event::DiagramChangedOnDisk`].
    LookForOutsideChanges,
    /// The app has taken in what a document's file holds after a `…ChangedOnDisk` event, by
    /// showing it (**Reload**) or by keeping its own (**Keep mine**): saves of the document,
    /// held until now, may write over that version.
    SeenOnDisk(Document),
    /// Reads `actions.toml`, `snippets.toml` and `theme.toml` again. Answered by an
    /// [`Event::CustomFileLoaded`] for each.
    ReloadCustomFiles,
    /// Writes a new customisation file holding `text`, unless one exists, then reads it.
    /// Answered by [`Event::CustomFileLoaded`], with a problem if it couldn't be written.
    CreateCustomFile {
        kind: CustomFileKind,
        text: String,
    },
    /// Lists a query folder's `.sql` files (VC2). Answered by [`Event::QueryFolderRead`]. Not
    /// in order with other commands: a large folder doesn't hold them up.
    ReadQueryFolder(PathBuf),
    /// Lists the report files in `reports/`, with their text. Answered by
    /// [`Event::ReportsListed`].
    ListReports(ReportFiles),
    /// Writes `text` over the report `name`, unless its file changed since `read_at`, when it
    /// was read. Answered by [`Event::ReportSaved`].
    SaveReport {
        files: ReportFiles,
        name: ReportName,
        text: String,
        read_at: Option<SystemTime>,
    },
    /// Writes `text` as a new report named after `name`, or `name-2`, … if that is taken.
    /// Answered by [`Event::ReportCreated`].
    CreateReport {
        files: ReportFiles,
        name: ReportName,
        text: String,
    },
    /// Renames the report `from` to `to` in `files`, and moves its runs in the history with it.
    /// Answered by [`Event::ReportRenamed`], then, once renamed, by [`Event::ReportRunsFound`]
    /// for `to` with its newest `listed` runs.
    RenameReport {
        files: ReportFiles,
        from: ReportName,
        to: ReportName,
        listed: usize,
    },
    /// Runs a command action's program on the node or cells it was chosen on, if the user has
    /// trusted it, with what the request names filled in. It runs until it ends, its timeout
    /// passes or [`Command::StopProgram`] stops it. Answered by [`Event::ProgramFinished`].
    RunProgram(Box<ProgramRequest>),
    /// Runs a program from `exports.toml` on the selected cells, given as JSON Lines, for Copy
    /// as, if the user has trusted it. Stopped like a command action's, by its timeout or
    /// [`Command::StopProgram`]. Answered by [`Event::ProgramFinished`].
    RunExportProgram(Box<ExportProgramRequest>),
    /// Stops a running program, killing it. Answered by its [`Event::ProgramFinished`].
    StopProgram(ProgramId),
    /// Dumps a database with the engine's own program (W17), chosen for the server's version,
    /// as the data source connects. Answered by [`Event::DumpStarted`] once the program runs,
    /// [`Event::DumpProgress`] while it does, and [`Event::DumpEnded`]; recorded in the
    /// history once. A password or trust connecting lacks is asked for as a session asks, and
    /// the dump ends; the app sends it again once it has it.
    StartDump(Box<DumpRun>),
    /// Stops a dump's or a restore's program; a dump's file is removed. Answered by its
    /// [`Event::DumpEnded`] or [`Event::RestoreEnded`].
    CancelDump(DumpRunId),
    /// Reads what a dump file is, for the Restore dialog: its kind, and for a PostgreSQL
    /// archive what it holds and which `pg_dump` wrote it. Answered by
    /// [`Event::DumpFileInspected`].
    InspectDumpFile {
        file: PathBuf,
        programs: ProgramPaths,
    },
    /// Restores a dump into a database of a data source (W17), creating the database first
    /// when it is new; refused on a read-only data source. The app asks before sending it.
    /// Answered as a dump is, by [`Event::DumpStarted`] and [`Event::DumpProgress`], then
    /// [`Event::RestoreEnded`]; recorded in the history once.
    StartRestore(Box<RestoreRun>),
    /// The saved dumps and this machine's schedules, as read at start. Answered by
    /// [`Event::SavedDumpsLoaded`].
    LoadSavedDumps,
    /// Saves a dump's settings under its id in `dumps.toml`, replacing one with that id.
    /// Answered by [`Event::SavedDumpsLoaded`].
    SaveDump(Box<SavedDump>),
    /// Removes a saved dump and this machine's record of its schedule. Answered by
    /// [`Event::SavedDumpsLoaded`].
    DeleteSavedDump(String),
    /// Turns a saved dump's schedule on or off on this machine. Answered by
    /// [`Event::SavedDumpsLoaded`].
    SetDumpSchedule {
        id: String,
        on: bool,
    },
    /// Runs a saved dump now, by its id, as its schedule would. Answered by
    /// [`Event::SavedDumpStarted`], the dump's events, then [`Event::SavedDumpsLoaded`].
    RunSavedDump(String),
    /// Starts the saved dumps whose schedules are due; the engine sends itself this every
    /// minute.
    CheckDumpSchedules,
    /// The program a dump or restore would use, for its dialog to show before anything runs.
    /// Answered by [`Event::DumpProgramChosen`].
    ChooseDumpProgram(ProgramQuery),
    /// Lets the command run without asking from now on, in place of whatever its action ran
    /// before, and saves that. Answered by [`Event::TrustedCommandsLoaded`].
    TrustCommand(TrustedCommand),
    /// Writes rows a console shows to a file. Answered by [`Event::ExportFinished`].
    ExportRows {
        console: ConsoleId,
        export: Export,
    },
    /// Runs a statement again on the console's connection and writes every row it returns to
    /// a file, a page at a time, so they are never all in memory. Unread rows of the console's
    /// last run are discarded first, as for any statement. On a read-only data source it runs
    /// as statements do there: checked, and in the database's read-only mode. Cancelled like a
    /// run, by [`Command::Cancel`] with the export's run, which removes the partial file.
    /// Recorded in the history. Reports [`Event::ExportProgress`] after each page, then
    /// [`Event::ExportFinished`].
    ExportAllRows {
        console: ConsoleId,
        export: ExportAll,
    },
    /// Writes every row of a table or view to a file, as `SELECT *` on the explorer's
    /// connection to the data source, a page at a time, as [`Command::ExportAllRows`] does.
    /// Cancelled by [`Command::CancelTableExport`]. Recorded in the history. Reports
    /// [`Event::ExportProgress`] after each page, then [`Event::ExportFinished`].
    ExportTable {
        data_source: DataSourceId,
        export: TableExport,
    },
    /// Stops a [`Command::ExportTable`] and removes its partial file.
    CancelTableExport {
        data_source: DataSourceId,
        run: RunId,
    },
    /// Runs a statement from a console straight into a file, as [`Command::ExportAllRows`]
    /// does, starting the console's connection as [`Command::Execute`] does if it has none:
    /// Run to file, which may be the console's first statement.
    RunToFile {
        console: ConsoleId,
        data_source: DataSourceId,
        export: ExportAll,
    },
    /// Looks up past statements, newest first. Answered by [`Event::HistoryFound`].
    SearchHistory(HistoryQuery),
    /// Writes every statement a search finds, without its usual limit, to a file, naming data
    /// sources by `names`. Answered by [`Event::HistoryExported`].
    ExportHistory {
        query: HistoryQuery,
        path: PathBuf,
        spec: ExportSpec,
        names: HashMap<DataSourceId, String>,
    },
    /// Keeps a report's run in the history, with the newest `kept` runs of its report.
    /// Answered by [`Event::ReportRunsFound`] with the report's newest runs, this one first.
    RecordReportRun {
        run: Box<ReportRun>,
        kept: NonZeroU32,
        /// How many runs the answer lists.
        listed: usize,
    },
    /// Looks up a report's newest runs. Answered by [`Event::ReportRunsFound`].
    ListReportRuns {
        report: ReportName,
        listed: usize,
    },
    /// Deletes every run of a report. Answered by [`Event::ReportRunsFound`], with none.
    ClearReportRuns(ReportName),
    /// Asks the release feed for the newest published release. Answered by
    /// [`Event::LatestRelease`].
    CheckForUpdates,
    /// Downloads the newest release and installs it over this copy, to start at the next
    /// launch. Reports [`Event::UpdateProgress`] while downloading, then
    /// [`Event::UpdateInstalled`].
    InstallUpdate,
}

/// One table [`Command::DescribeTables`] asked for, as it names it, and its description:
/// `None` if there is no such plain table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribedTable {
    pub table: RelationName,
    pub result: Result<Option<TableDescription>, String>,
}

/// A picture, such as a diagram's, as [`Command::ExportPicture`] writes it.
#[derive(Debug, Clone)]
pub enum Picture {
    /// The SVG, as it is.
    Svg(String),
    /// The SVG drawn at `scale` times its size in points, with these fonts.
    Png {
        svg: String,
        scale: f32,
        fonts: dbrover_picture::Fonts,
    },
}

/// How a console's statements are committed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransactionMode {
    /// Each statement commits on its own, unless the user opens a transaction with `BEGIN`.
    #[default]
    Auto,
    /// A transaction is started before the first statement that changes anything, and stays
    /// open until committed or rolled back.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionEnd {
    Commit,
    Rollback,
}

/// Where a password given at the prompt was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordKept {
    /// In the keychain, for this and later sessions.
    Saved,
    /// In memory only, as asked.
    ForThisSession,
    /// In memory only, because the keychain refused it.
    SaveFailed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PasswordUpdate {
    /// Use whatever password is saved, if any.
    #[default]
    Keep,
    Set(Password),
}

/// Something the engine reports to the UI.
///
/// Errors arrive as display strings: the UI only shows them, and the full error has already
/// been logged by the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The engine's command loop is running and accepting commands.
    Started,
    DataSourcesLoaded(Vec<DataSource>),
    /// `data_sources.toml` exists but can't be read. Saving is refused until it is fixed, so
    /// a broken file is never overwritten with an empty list.
    DataSourcesUnavailable {
        error: String,
    },
    DataSourceSaved(DataSource),
    DataSourceSaveFailed {
        id: DataSourceId,
        error: String,
    },
    DataSourceDeleted(DataSourceId),
    /// What `projects.toml` holds, read at start-up, right before the data sources. No
    /// projects if there is no file.
    ProjectsLoaded(Projects),
    /// `projects.toml` exists but can't be read. Changing projects is refused until it is
    /// fixed, so a broken file is never overwritten.
    ProjectsUnavailable {
        error: String,
    },
    /// A project was created or renamed.
    ProjectSaved(Project),
    ProjectSaveFailed {
        id: ProjectId,
        error: String,
    },
    /// The project is gone; its data sources were moved to no project first.
    ProjectDeleted(ProjectId),
    McpDefaultsSaved(McpPermissions),
    McpDefaultsSaveFailed {
        error: String,
    },
    /// Every saved console file, read once at start-up, right after the data sources.
    ConsolesLoaded(Vec<SavedConsole>),
    /// Every saved diagram file, read once at start-up, right after the consoles.
    DiagramsLoaded(Vec<SavedDiagram>),
    DiagramSaveFailed {
        key: DiagramKey,
        error: String,
    },
    /// The answer to [`Command::ExportPicture`].
    PictureExported {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The bindings `keymap.toml` sets, read at start-up (before the data sources) and on
    /// request. Empty if there is no file.
    KeymapLoaded {
        path: PathBuf,
        result: Result<KeymapBindings, String>,
    },
    /// What `settings.toml` holds, read at start-up (after the keymap, before the data
    /// sources), after a save and on request. The defaults if there is no file.
    SettingsLoaded {
        path: PathBuf,
        result: Result<Settings, String>,
    },
    /// One of `actions.toml`, `snippets.toml` and `theme.toml`, read at start-up (after the
    /// settings, before the data sources) and on request: what it holds that can be used, and
    /// its problems. Empty if there is no file.
    CustomFileLoaded {
        path: PathBuf,
        file: CustomFile,
    },
    /// The answer to [`Command::ReadQueryFolder`].
    QueryFolderRead {
        path: PathBuf,
        result: Result<QueryTree, QueryFolderProblem>,
    },
    /// The report files [`Command::ListReports`] found, or why the folder couldn't be read.
    ReportsListed(Result<Vec<ReportText>, String>),
    /// The answer to [`Command::SaveReport`]: the file's new modification time.
    ReportSaved {
        name: ReportName,
        result: Result<Option<SystemTime>, ReportSaveFailure>,
    },
    /// The name [`Command::CreateReport`] wrote the new report under, or why it couldn't.
    ReportCreated(Result<ReportName, String>),
    /// What [`Command::RenameReport`] renamed, or why it couldn't.
    ReportRenamed {
        from: ReportName,
        result: Result<ReportName, String>,
    },
    /// The command actions the user trusted to run, read at start-up right after the
    /// customisation files, and again after each [`Command::TrustCommand`].
    TrustedCommandsLoaded(TrustedCommands),
    /// A program from [`Command::RunProgram`] ended: what it wrote, or why there is nothing to
    /// use.
    DumpStarted {
        run: DumpRunId,
        start: DumpStart,
    },
    DumpProgress {
        run: DumpRunId,
        progress: DumpProgress,
    },
    DumpEnded {
        run: DumpRunId,
        result: Result<DumpDone, DumpFailure>,
    },
    /// The saved dumps, and this machine's record of their schedules and runs.
    SavedDumpsLoaded {
        dumps: Vec<SavedDump>,
        states: Vec<ScheduleState>,
    },
    /// A saved dump the engine started, by hand or on its schedule, so the app shows it running.
    SavedDumpStarted {
        run: DumpRunId,
        name: String,
    },
    DumpProgramChosen {
        query: ProgramQuery,
        result: Result<ProgramLine, String>,
    },
    DumpFileInspected {
        file: PathBuf,
        result: Result<DumpFileFound, String>,
    },
    RestoreEnded {
        run: DumpRunId,
        result: Result<RestoreDone, DumpFailure>,
    },
    ProgramFinished {
        program: ProgramId,
        result: Result<ProgramOutput, ProgramFailure>,
    },
    /// The answer to [`Command::CheckForUpdates`]: the newest published release, or why it
    /// couldn't be found out.
    LatestRelease(Result<Release, String>),
    /// How much of an update has downloaded: bytes so far, and the total when known.
    UpdateProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    /// The answer to [`Command::InstallUpdate`]: the update now in place, and what restarting
    /// DbRover does to finish it, or why it couldn't be installed.
    UpdateInstalled(Result<InstalledUpdate, String>),
    ConsoleSaveFailed {
        key: ConsoleKey,
        error: String,
    },
    /// Another program changed a console's file since the app last saw it: what it holds now.
    /// Saves of the console wait until [`Command::SeenOnDisk`].
    ConsoleChangedOnDisk {
        key: ConsoleKey,
        text: String,
        noticed: Noticed,
    },
    /// Another program changed a diagram's file since the app last saw it: what it holds now.
    /// Saves of the diagram wait until [`Command::SeenOnDisk`].
    DiagramChangedOnDisk {
        key: DiagramKey,
        file: DiagramFile,
        noticed: Noticed,
    },
    /// Another program changed `settings.toml` since the app last saw it: what it holds now.
    /// Saves of the settings wait until [`Command::SeenOnDisk`].
    SettingsChangedOnDisk {
        settings: Settings,
        noticed: Noticed,
    },
    /// The answer to [`Command::OpenSqlFile`].
    SqlFileRead {
        path: PathBuf,
        result: Result<SqlFileContents, String>,
    },
    /// The answer to [`Command::SaveSqlFile`]: the file's new modification time.
    SqlFileSaved {
        console: ConsoleKey,
        path: PathBuf,
        result: Result<Option<SystemTime>, String>,
    },
    /// The answer to [`Command::SaveDdlFile`].
    DdlFileSaved {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The answer to [`Command::CreateSqlFile`].
    SqlFileCreated {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// A file [`Command::CheckSqlFiles`] looked at changed on disk: what it holds now, or
    /// `None` if it is gone.
    SqlFileChanged {
        path: PathBuf,
        contents: Option<SqlFileContents>,
    },
    /// The answer to [`Command::DescribeTable`]: `None` if there is no such plain table.
    TableDescribed {
        data_source: DataSourceId,
        table: RelationName,
        result: Result<Option<TableDescription>, String>,
    },
    /// The answer to [`Command::ReadValue`] `read`: the value's first bytes, up to what was
    /// asked for, and its whole length.
    ValueRead {
        read: RunId,
        result: Result<ValueBytes, String>,
    },
    /// The answer to [`Command::FetchTile`]: the tile's bytes, or why there are none.
    TileFetched {
        url: String,
        result: Result<Vec<u8>, String>,
    },
    /// The answer to [`Command::SaveValue`].
    ValueSaved {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The answer to [`Command::DescribeTables`]: each table asked for, in order.
    TablesDescribed {
        data_source: DataSourceId,
        tables: Vec<DescribedTable>,
    },
    /// The answer to [`Command::DescribeRole`].
    RoleDescribed {
        data_source: DataSourceId,
        path: CatalogPath,
        result: Result<RoleDescription, String>,
    },
    /// The answer to [`Command::DescribePrincipal`].
    PrincipalDescribed {
        data_source: DataSourceId,
        path: CatalogPath,
        result: Result<PrincipalDescription, String>,
    },
    /// The answer to [`Command::LoadUserManagement`].
    UserManagementLoaded {
        data_source: DataSourceId,
        result: Result<UserManagement, String>,
    },
    /// The answer to [`Command::ReadActivity`].
    ActivityRead {
        data_source: DataSourceId,
        result: Result<Activity, String>,
    },
    /// The answer to [`Command::StopSession`].
    SessionStopped {
        data_source: DataSourceId,
        session: SessionId,
        kind: StopKind,
        result: Result<StopOutcome, String>,
    },
    /// The state of a Server activity tab's own connection, as [`Event::SessionChanged`] is
    /// the explorer's.
    ActivitySessionChanged {
        data_source: DataSourceId,
        state: SessionState,
    },
    /// The answer to [`Command::PlanDataSearch`].
    DataSearchPlanned {
        data_source: DataSourceId,
        run: RunId,
        result: Result<SearchPlan, String>,
    },
    /// A data search started reading the table at `index` of its plan.
    DataSearchTableStarted {
        data_source: DataSourceId,
        run: RunId,
        index: usize,
    },
    /// A data search finished with a table.
    DataSearchTableSearched {
        data_source: DataSourceId,
        run: RunId,
        searched: TableSearched,
    },
    /// A data search ended; no more of its tables will be read.
    DataSearchEnded {
        data_source: DataSourceId,
        run: RunId,
        end: SearchEnd,
    },
    /// The answer to [`Command::ListSearchTables`].
    SearchTablesListed {
        data_source: DataSourceId,
        result: Result<Vec<SearchableTable>, String>,
    },
    /// The state of a Search data tab's own connection.
    DataSearchSessionChanged {
        data_source: DataSourceId,
        state: SessionState,
    },
    /// The answer to [`Command::ApplyDdl`].
    DdlApplied {
        data_source: DataSourceId,
        result: Result<(), DdlFailure>,
    },
    /// The answer to [`Command::LoadDdl`].
    DdlLoaded {
        data_source: DataSourceId,
        path: CatalogPath,
        result: Result<String, String>,
        /// What the rules left out, for the status bar: *without 2 columns (shop's rules) and
        /// 1 more that names them*. `None` when they left out nothing.
        left_out: Option<String>,
    },
    /// The answer to [`Command::LoadDdlScope`].
    DdlScopeLoaded {
        data_source: DataSourceId,
        path: CatalogPath,
        result: Result<Scope, String>,
    },
    /// The answer to [`Command::LoadTable`].
    TableLoaded {
        data_source: DataSourceId,
        path: CatalogPath,
        result: Result<ExistingTable, String>,
    },
    /// The answer to [`Command::DescribeSchema`]: the schema normalised for comparing, or why
    /// it couldn't be read (including that it doesn't exist).
    SchemaDescribed {
        data_source: DataSourceId,
        schema: String,
        result: Result<Schema, String>,
    },
    /// The answer to [`Command::SaveSchemaSnapshot`].
    SchemaSnapshotSaved {
        data_source: DataSourceId,
        schema: String,
        path: PathBuf,
        result: Result<(), String>,
    },
    /// The answer to [`Command::ReadSchemaSnapshot`]: the file's schema, or why it isn't one.
    SchemaSnapshotRead {
        path: PathBuf,
        result: Result<Schema, String>,
    },
    /// The answer to [`Command::ApplyEdits`].
    EditsApplied {
        console: ConsoleId,
        result: Result<(), EditFailure>,
    },
    /// The answer to [`Command::ValidateStatements`]: each statement, as sent, and what the
    /// database said.
    StatementsValidated {
        console: ConsoleId,
        results: Vec<(String, StatementCheck)>,
    },
    /// How many rows [`Command::ImportRows`] has inserted so far, uncommitted until it ends.
    ImportProgress {
        data_source: DataSourceId,
        rows: u64,
    },
    /// The answer to [`Command::ImportRows`]: how many rows were imported, or why none were.
    RowsImported {
        data_source: DataSourceId,
        result: Result<u64, ImportFailure>,
    },
    /// How many rows [`Command::ExportAllRows`] or [`Command::ExportTable`] has written so far.
    ExportProgress {
        exporter: Exporter,
        rows: usize,
    },
    /// The answer to [`Command::ExportRows`], [`Command::ExportAllRows`] and
    /// [`Command::ExportTable`]: how many rows were written, or why the file wasn't.
    ExportFinished {
        exporter: Exporter,
        path: PathBuf,
        result: Result<usize, String>,
    },
    /// The answer to [`Command::SearchHistory`], echoing what was searched for so the UI can
    /// drop answers to searches it has moved on from.
    HistoryFound {
        query: HistoryQuery,
        result: Result<Vec<HistoryEntry>, String>,
    },
    /// The answer to [`Command::ExportHistory`]: how many statements were written.
    HistoryExported {
        path: PathBuf,
        result: Result<usize, String>,
    },
    /// A report's newest runs, newest first, after [`Command::RecordReportRun`],
    /// [`Command::ListReportRuns`] or [`Command::ClearReportRuns`].
    ReportRunsFound {
        report: ReportName,
        result: Result<Vec<ReportRun>, String>,
    },
    SessionChanged {
        id: DataSourceId,
        state: SessionState,
    },
    ConnectionTested {
        id: DataSourceId,
        result: Result<ServerInfo, String>,
    },
    /// A connection to the data source was not attempted for want of a secret, its database
    /// password or what its SSH login needs: none is saved, or the keychain couldn't be read.
    /// The session that wanted it reports [`SessionState::Failed`] too; the UI asks for it
    /// and answers with [`Command::ProvidePassword`].
    PasswordNeeded {
        data_source: DataSourceId,
        secret: Secret,
        reason: PasswordNeeded,
    },
    /// A connection to the data source stopped at its SSH server, whose host key isn't in
    /// `known_hosts` yet. The session reports [`SessionState::Failed`] too; the UI shows the
    /// key's fingerprint and, if the user trusts it, answers with [`Command::TrustHostKey`].
    HostKeyUnknown {
        data_source: DataSourceId,
        key: HostKey,
    },
    /// A connection to the data source was not attempted because its password command hasn't
    /// been trusted to run. The session reports [`SessionState::Failed`] too; the UI shows the
    /// command in full and, if the user trusts it, answers with
    /// [`Command::TrustPasswordCommand`].
    PasswordCommandUntrusted {
        data_source: DataSourceId,
        command: PasswordCommand,
    },
    /// A connection to the data source was not attempted because its settings lead somewhere
    /// the user hasn't accepted on this computer. The session reports
    /// [`SessionState::Failed`] too; the UI shows what changed and, if the user agrees, answers
    /// with [`Command::AcceptSettings`].
    SettingsNotAccepted {
        data_source: DataSourceId,
        review: Box<SettingsToReview>,
    },
    /// The answer to [`Command::AcceptSettings`]: connecting uses the settings from now on.
    SettingsAccepted(DataSourceId),
    /// `data_sources.toml` or `projects.toml`, changed outside DbRover, now allows more than the
    /// user agreed to, or no longer does. Replaces the last one sent; nothing is held back until
    /// the first. Saving a data source in its dialog, or a project's MCP settings, agrees.
    HeldBack(HeldBack),
    /// The answer to [`Command::TrustHostKey`]: whether `known_hosts` now holds the key.
    HostKeyTrusted {
        data_source: DataSourceId,
        result: Result<(), String>,
    },
    /// The answer to [`Command::ExportDataSources`]: how many data sources were written.
    DataSourcesExported {
        path: PathBuf,
        result: Result<usize, String>,
    },
    /// The answer to [`Command::PreviewImport`]. Boxed, since a preview is large next to
    /// every other event.
    ImportPreviewed {
        path: PathBuf,
        result: Result<Box<ImportPreview>, String>,
    },
    /// The answer to [`Command::ApplyImport`], once everything chosen is saved, or once
    /// saving failed. Projects saved before a data source failed stay saved.
    ImportApplied(Result<(), String>),
    /// The answer to [`Command::ProvidePassword`].
    PasswordProvided {
        data_source: DataSourceId,
        secret: Secret,
        kept: PasswordKept,
    },
    ChildrenLoaded {
        id: DataSourceId,
        path: CatalogPath,
        /// What was asked for, so the answer to a query since replaced can be told apart.
        query: ChildrenQuery,
        result: Result<ChildrenPage, String>,
    },
    /// `None` when the driver can't search, and the explorer filters what it has loaded.
    CatalogSearched {
        id: DataSourceId,
        search: CatalogSearch,
        result: Result<Option<CatalogMatches>, String>,
    },
    DefinitionLoaded {
        id: DataSourceId,
        path: CatalogPath,
        result: Result<String, String>,
    },
    DatabaseFileCreated {
        file: DatabaseFile,
        result: Result<(), String>,
    },
    ConsoleSessionChanged {
        console: ConsoleId,
        state: SessionState,
    },
    /// The console's connection entered or left a transaction, by any statement or by
    /// [`Command::EndTransaction`]. A new connection starts outside one, and closing one ends
    /// its transaction, so neither is reported.
    TransactionChanged {
        console: ConsoleId,
        status: TransactionStatus,
    },
    /// The answer to [`Command::EndTransaction`]: what actually happened, which is a rollback
    /// when committing a transaction that had failed.
    TransactionEnded {
        console: ConsoleId,
        result: Result<TransactionEnd, String>,
    },
    /// A statement that returns rows has started; its rows follow as [`Event::RowsFetched`].
    StatementStarted {
        run: RunId,
        statement: usize,
        columns: Vec<ColumnInfo>,
        /// Whether its rows are rows or documents, one a row (ADR 0006).
        shape: ResultShape,
    },
    /// What a statement that is still running has done so far, about once a second, on
    /// engines that can say (C0f): sent between its start and its first rows or its end.
    StatementProgress {
        run: RunId,
        statement: usize,
        progress: JobProgress,
        /// Since the statement was sent.
        elapsed: Duration,
    },
    RowsFetched {
        run: RunId,
        statement: usize,
        rows: Vec<Row>,
        /// Whether [`Command::FetchMore`] can read more.
        more: bool,
    },
    StatementFinished {
        run: RunId,
        statement: usize,
        result: Result<StatementSummary, StatementFailure>,
    },
    /// The run's statement wasn't run because the data source's cost guard holds what it would
    /// cost: a whole table read, or more bytes than its limit. Sent just before that statement's
    /// [`Event::StatementFinished`], a failure that says why; the run stops there. Running the
    /// statements again from this one with [`CostApproval::AllowFirst`] runs it.
    CostHeld {
        run: RunId,
        statement: usize,
        estimate: CostEstimate,
    },
    /// Every statement has run, or one failed. Rows of the last statement may still be
    /// fetched afterwards.
    RunFinished {
        run: RunId,
        outcome: RunOutcome,
        elapsed: Duration,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementSummary {
    /// Rows changed (or returned), as the database reports it.
    pub rows_changed: Option<u64>,
    /// Time until the statement completed, or until its first page for row results.
    pub elapsed: Duration,
    /// Whether rows were left unread.
    pub truncated: bool,
    /// What the statement did, as its engine reported it once it ended: the bytes an Athena
    /// query scanned, which it is billed for (C3). `None` where the engine doesn't say.
    pub progress: Option<JobProgress>,
}

/// What the database said about a statement it was asked to prepare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatementCheck {
    /// The database would run it, and, on an engine that estimates what a statement scans
    /// before it runs (BigQuery's dry run, C4), what it would scan.
    Accepted {
        estimate: Option<CostEstimate>,
    },
    Rejected(Rejection),
    /// Not asked: the console isn't connected, holds unread rows or an open transaction, the
    /// statement isn't a data query or change, or the database couldn't be asked.
    Skipped,
}

/// A value to read again by its row's key, and how much of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueRequest {
    pub address: ValueAddress,
    /// The most bytes read: the panel's limit (**Settings › Grid**).
    pub max_bytes: usize,
}

/// A value read by [`Command::ReadValue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueBytes {
    /// Up to the bytes asked for.
    pub bytes: Vec<u8>,
    /// The whole value's length, which is more than `bytes` holds when it was cut.
    pub length: u64,
}

/// One statement of the grid's Submit, and what it does to its row, for the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowEdit {
    pub sql: String,
    /// `None` only where nobody knows the row as it was, as in tests of the SQL alone.
    pub change: Option<RowChange>,
}

/// Why the grid's changes weren't applied. In a transaction, none were: they were rolled back.
/// One command at a time (Redis), those before `statement` were applied, and stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFailure {
    /// The index of the statement that failed, if one did (rather than starting or ending
    /// the transaction around them).
    pub statement: Option<usize>,
    pub message: String,
}

/// Who an export reports to: a console, for its rows, or a data source, for a table's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exporter {
    Console(ConsoleId),
    DataSource(DataSourceId),
}

/// Every row of a table or view to write to a file.
#[derive(Debug, Clone)]
pub struct TableExport {
    /// Identifies the export for [`Command::CancelTableExport`]; chosen by the UI.
    pub run: RunId,
    pub table: SqlTable,
    pub path: PathBuf,
    pub spec: ExportSpec,
}

/// A CSV file to insert into a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowsImport {
    pub table: TableName,
    pub file: PathBuf,
    pub separator: Separator,
    /// Whether the first record names the columns rather than holding a row.
    pub header: bool,
    /// Each table column given a value, and the field of the file that holds it, counting from
    /// 0. An empty field is `NULL`. The columns not listed get their defaults.
    pub mapping: Vec<(String, usize)>,
}

/// Why an import stopped. None of it stays: the rows were rolled back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFailure {
    /// The lines of the file the failure is on: one line, or the lines of a batch where the
    /// database couldn't say which row it was. `None` when no row was to blame (the file or the
    /// transaction).
    pub lines: Option<(usize, usize)>,
    pub message: String,
}

/// Why DDL stopped, and what of it stays applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DdlFailure {
    /// The index of the statement that failed, or `None` if none was sent: the data source is
    /// read-only, or the transaction around them couldn't be started or ended.
    pub statement: Option<usize>,
    pub message: String,
    /// How many statements stay applied: none when they ran in one transaction, otherwise the
    /// ones before the failure, which committed as they ran.
    pub applied: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementFailure {
    pub message: String,
    /// Byte offset into the statement's text, when the database reports one.
    pub position: Option<usize>,
}

/// A database file to create, for the engines whose databases are files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatabaseFile {
    Sqlite(PathBuf),
    DuckDb(PathBuf),
}

impl DatabaseFile {
    pub fn path(&self) -> &Path {
        match self {
            Self::Sqlite(path) | Self::DuckDb(path) => path,
        }
    }

    pub fn driver(&self) -> DriverKind {
        match self {
            Self::Sqlite(_) => DriverKind::Sqlite,
            Self::DuckDb(_) => DriverKind::DuckDb,
        }
    }
}

/// What a run is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunPurpose {
    /// Running the statements.
    #[default]
    Run,
    /// Having the database describe how it would run them. Where the dialect has an `EXPLAIN`
    /// prefix, the console has put it in front already; where it explains through a session
    /// setting instead (SQL Server's `SHOWPLAN_XML`), the engine switches that on before the
    /// statements and off after them, whatever happens.
    Explain,
    /// Having the database run them and describe how it did (`EXPLAIN ANALYZE`), the console
    /// having put the prefix in front. They run as [`RunPurpose::Run`]'s do: in the console's
    /// transaction mode and, on a read-only data source, checked and inside the read-only
    /// transaction. Like [`RunPurpose::Explain`], their parameters are written in as literals.
    ExplainAnalyse,
}

/// What a run may cost on a data source with a cost guard (`dbrover_core::CostGuard`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CostApproval {
    /// A statement the guard holds is held back, and the user asked.
    #[default]
    Ask,
    /// The run's first statement runs whatever it costs, since the user said yes to it; the
    /// ones after it are asked about as ever.
    AllowFirst,
    /// The run reads a page at a time by design, as **Open data** does: a whole-table read
    /// runs, since each page reads only so much, but a byte estimate over the limit is still
    /// asked about, since the statement scans it whatever is paged.
    PageAtATime,
}

impl CostApproval {
    /// How the statement at `index` of its run is judged: read at this pace, or, with
    /// `None`, not at all.
    pub fn pace(self, index: usize) -> Option<ReadPace> {
        match self {
            Self::Ask => Some(ReadPace::Whole),
            Self::AllowFirst if index == 0 => None,
            Self::AllowFirst => Some(ReadPace::Whole),
            Self::PageAtATime => Some(ReadPace::PageAtATime),
        }
    }
}

/// What started a run, which the history records with its statements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RunOrigin {
    /// Typed in the console, or run again from it.
    #[default]
    Console,
    /// A custom action from `actions.toml`, filled in and run at once.
    Action(ActionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Completed,
    Failed,
    Cancelled,
}

/// The state of a data source's connection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SessionState {
    #[default]
    Disconnected,
    Connecting,
    Connected(ServerInfo),
    Failed(String),
    /// The connection was lost after it was made, for this reason: the server closed or ended
    /// the session, restarted, or stopped answering. The explorer reconnects on its next
    /// request; a console only when asked, since its transaction, temporary tables and
    /// session settings went with the connection.
    Lost(String),
}

/// Why a query folder couldn't be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryFolderProblem {
    /// Not on this machine, as when a synced settings folder lists a clone made elsewhere.
    Missing,
    Failed(String),
}

/// A report file found in `reports/`, and its text or why it couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportText {
    pub name: ReportName,
    pub path: PathBuf,
    pub text: Result<String, String>,
    /// When the file was last modified, for a save to check it hasn't changed since.
    pub modified: Option<SystemTime>,
}

/// Why a report wasn't saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportSaveFailure {
    /// Another program changed the file since it was read.
    ChangedOnDisk,
    Failed(String),
}

/// What a data source's server was doing, with DbRover's own sessions named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub server: ServerActivity,
    /// The sessions DbRover itself has open on this data source, by the id the server gives
    /// them. Listed only where the driver can say a connection's id.
    pub own: Vec<(SessionId, OwnSession)>,
}

impl Activity {
    pub fn own(&self, session: &SessionId) -> Option<OwnSession> {
        self.own
            .iter()
            .find(|(id, _)| id == session)
            .map(|(_, own)| *own)
    }
}

/// Which of DbRover's connections a session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnSession {
    /// The activity tab's own connection, the one that read the list.
    ThisTab,
    Explorer,
    /// A Search data tab's connection (W16).
    DataSearch,
    Console(ConsoleId),
}
