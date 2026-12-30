use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dbrover_core::{
    DataSource, DataSourceId, KeptInGrid, Password, ProjectId, SafetyLevel, describe_error,
};
use dbrover_export::ExportSpec;
use dbrover_store::{
    ConsoleFiles, CustomFiles, DiagramFiles, ImportPlan, KeymapFile, McpGrant, McpOverrides,
    McpPermissions, Project, Secret, SecretError, SecretStore, SettingsFile, TrustedCommand,
    TrustedCommands, TrustedCommandsFile,
};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::{oneshot, watch};
use tokio::task::{JoinError, JoinSet};

use crate::accepted_settings::{AcceptedRecord, HeldBack};
use crate::config_files;
use crate::console_files;
use crate::diagram_files;
use crate::dump_programs::{ProgramPaths, ProgramVersions};
use crate::dumps::{self, DumpFailure, DumpRun, DumpRunId};
use crate::events::EventSink;
use crate::export;
use crate::export_programs::{self, ExportProgramRequest};
use crate::history::{HistoryExport, HistoryLog};
use crate::keymap;
use crate::open::{TestServices, TypedSecrets, create_database_file, test_connection};
use crate::outside_changes::{DocumentVersions, Noticed};
use crate::password_commands::PasswordCommands;
use crate::passwords::SessionPasswords;
use crate::pictures;
use crate::program_run::{self, ProgramServices};
use crate::programs::{self, ProgramFailure, ProgramId, ProgramRequest, ProgramRunner};
use crate::projects::{OutsideChanges as ProjectChanges, ProjectError, ProjectRegistry};
use crate::query_folders;
use crate::registry::{OutsideChanges as DataSourceChanges, Registry, RegistryError};
use crate::releases::{self, ReleaseFeed};
use crate::report_files;
use crate::restores::{self, RestoreRun};
use crate::saved_dump_runs::{self, SCHEDULE_CHECK, SavedDumps, SharedSavedDumps};

/// Where the ids of the dumps the engine starts itself begin: far past any the app chooses,
/// counting from 1, so the two never meet.
const ENGINE_RUNS: u64 = 1 << 62;
use crate::session::{OwnSessions, Script, Services, Session, SessionOwner, SessionRequest};
use crate::settings;
use crate::sql_files;
use crate::tiles;
use crate::transfer;
use crate::tunnels::Tunnels;
use crate::updater::{self, UpdateInstaller};
use crate::value_files;

/// The data folder's folder of map tiles, beside the run files' folder.
const TILE_FOLDER: &str = "map-tiles";
use crate::{
    Command, ConsoleId, Document, EditFailure, EngineConfig, Event, ExportAll, Exporter, HostKey,
    PasswordKept, PasswordUpdate, ProcessEnvironment, RunOutcome, SearchEnd, StatementCheck,
};

#[derive(Debug, thiserror::Error)]
enum SaveError {
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("could not store the password")]
    Password(#[source] SecretError),
    #[error("a background task failed")]
    Task(#[source] JoinError),
}

/// Handles commands until the UI closes the command channel, then disconnects everything.
pub(crate) async fn run(
    config: EngineConfig,
    mut commands: UnboundedReceiver<Command>,
    events: EventSink,
) {
    tracing::info!("engine started");
    events.send(Event::Started);
    events.send(keymap::load(&config.keymap).await);
    let mut documents = DocumentVersions::default();
    let settings = settings::load(&config.settings, &mut documents).await;
    let retention = settings::history_retention(&settings);
    let dump_programs = settings::dump_programs(&settings).unwrap_or_default();
    let kept_in_grid = settings::kept_in_grid(&settings).unwrap_or_default();
    events.send(settings);
    for event in config_files::load_custom(&config.custom_files).await {
        events.send(event);
    }
    let dump_files = program_run::run_files_folder(&config.trusted_commands);
    let tile_folder = dump_files.with_file_name(TILE_FOLDER);
    let saved_dumps = {
        let settings_folder = config.settings.path().parent().unwrap_or(Path::new("."));
        let data_folder = config
            .trusted_commands
            .path()
            .parent()
            .unwrap_or(Path::new("."));
        Arc::new(Mutex::new(SavedDumps::load(settings_folder, data_folder)))
    };
    let leftovers = dump_files.clone();
    if let Err(error) =
        tokio::task::spawn_blocking(move || program_run::remove_leftovers(&leftovers)).await
    {
        tracing::warn!("could not look for a dump's leftover files: {error}");
    }
    let trusted = programs::load_trusted(&config.trusted_commands).await;
    events.send(Event::TrustedCommandsLoaded(trusted.clone()));
    let (trusted, _) = watch::channel(trusted);
    let projects = ProjectRegistry::load(config.projects).await;
    events.send(projects.loaded_event());
    let accepted = AcceptedRecord::load(config.accepted_settings).await;
    let registry = Registry::load(config.data_sources, accepted.check()).await;
    if let Ok(data_sources) = registry.as_in_file() {
        accepted.start(data_sources).await;
    }
    events.send(registry.loaded_event());
    events.send(console_files::load(&config.consoles, &mut documents).await);
    events.send(diagram_files::load(&config.diagrams, &mut documents).await);
    let (history, history_task) = HistoryLog::start(config.history, events.clone());
    if let Some(retention) = retention {
        history.prune(retention);
    }

    let mut engine = Engine {
        history,
        registry,
        projects,
        documents,
        secrets: config.secrets,
        passwords: SessionPasswords::default(),
        tunnels: Tunnels::new(config.known_hosts),
        idle_ping_after: config.idle_ping_after,
        console_files: config.consoles,
        diagram_files: config.diagrams,
        keymap_file: config.keymap,
        settings_file: config.settings,
        custom_files: config.custom_files,
        trusted_file: config.trusted_commands,
        trusted,
        accepted,
        held_back: HeldBack::default(),
        program_runner: config.programs,
        programs: HashMap::new(),
        dumps: HashMap::new(),
        program_versions: ProgramVersions::default(),
        dump_files,
        dump_programs,
        kept_in_grid,
        saved_dumps,
        next_engine_run: ENGINE_RUNS,
        releases: config.releases,
        tiles: tiles::Tiles::new(config.tiles, tile_folder),
        updater: config.updater,
        events,
        sessions: HashMap::new(),
        consoles: HashMap::new(),
        activities: HashMap::new(),
        searches: HashMap::new(),
        own_sessions: OwnSessions::default(),
        closing: JoinSet::new(),
    };
    engine.hold_back_looser_settings().await;
    let mut schedules =
        tokio::time::interval_at(tokio::time::Instant::now() + SCHEDULE_CHECK, SCHEDULE_CHECK);
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => engine.handle(command).await,
                None => break,
            },
            _ = schedules.tick() => engine.run_due_dumps(),
        }
    }
    // Sessions hold history handles too, so the history thread ends only once they have
    // stopped and their last statements are recorded.
    engine.shut_down().await;
    if let Err(error) = history_task.await {
        tracing::error!("the history thread failed: {error}");
    }
    tracing::info!("engine stopped");
}

struct ConsoleSession {
    data_source: DataSourceId,
    session: Session,
}

struct Engine {
    registry: Registry,
    projects: ProjectRegistry,
    /// The versions of the settings, consoles and diagrams the app last saw.
    documents: DocumentVersions,
    history: HistoryLog,
    secrets: Arc<dyn SecretStore>,
    /// Passwords given at the prompt, shared with every session.
    passwords: SessionPasswords,
    /// SSH tunnels, shared with every session so a data source's sessions share one.
    tunnels: Tunnels,
    idle_ping_after: Duration,
    console_files: ConsoleFiles,
    diagram_files: DiagramFiles,
    keymap_file: KeymapFile,
    settings_file: SettingsFile,
    custom_files: CustomFiles,
    trusted_file: TrustedCommandsFile,
    /// The commands the user trusted, actions' and password commands'; the engine runs no
    /// others. Sessions watch it, since they run password commands from their own tasks.
    trusted: watch::Sender<TrustedCommands>,
    /// The settings the user accepted on this computer.
    accepted: AcceptedRecord,
    /// What the app was last told the settings files allow beyond those.
    held_back: HeldBack,
    program_runner: Arc<dyn ProgramRunner>,
    /// How to stop each program that may still be running. Dropping one stops its program,
    /// which is how shutting down stops them all.
    programs: HashMap<ProgramId, oneshot::Sender<()>>,
    /// How to cancel each dump that may still be running; dropping one cancels its dump.
    dumps: HashMap<DumpRunId, oneshot::Sender<()>>,
    /// The dump programs' versions, read once per copy (W17).
    program_versions: ProgramVersions,
    /// The data folder's folder for dumps' password files.
    dump_files: PathBuf,
    /// The dump programs' paths set in Settings, for the runs the engine starts itself.
    dump_programs: ProgramPaths,
    /// How much of each binary value a console's results keep, as Settings says (W19).
    kept_in_grid: KeptInGrid,
    /// `dumps.toml` and this machine's schedules (W17h).
    saved_dumps: SharedSavedDumps,
    /// The id the next dump the engine starts itself runs under, apart from the app's.
    next_engine_run: u64,
    releases: Arc<dyn ReleaseFeed>,
    updater: Arc<dyn UpdateInstaller>,
    /// The value panel's map tiles and their cache (W19g).
    tiles: tiles::Tiles,
    events: EventSink,
    /// The explorer's sessions, one per data source.
    sessions: HashMap<DataSourceId, Session>,
    /// Each query console's own session.
    consoles: HashMap<ConsoleId, ConsoleSession>,
    /// Each Server activity tab's own session, one per data source (W15).
    activities: HashMap<DataSourceId, Session>,
    /// Each Search data tab's own session, one per data source, opened read-only (W16).
    searches: HashMap<DataSourceId, Session>,
    /// The ids the servers gave DbRover's connections, for the activity tabs to name them.
    own_sessions: OwnSessions,
    /// Sessions that were asked to disconnect and are still closing their connection.
    closing: JoinSet<()>,
}

impl Engine {
    /// Saves and deletes (of data sources and console files) are awaited here, so they apply
    /// in the order the UI sent them.
    /// Anything that waits on a network (connecting, testing) runs in its own task.
    async fn handle(&mut self, command: Command) {
        self.handle_command(command).await;
        self.follow_outside_changes().await;
        self.hold_back_looser_settings().await;
    }

    /// Takes in what the settings files made stricter, and tells the app when what they made
    /// looser, which waits for the user, isn't what it was.
    async fn hold_back_looser_settings(&mut self) {
        let projects = self.projects.projects().ok();
        self.accepted
            .tighten(self.registry.as_in_file().unwrap_or_default(), projects)
            .await;
        let held_back = HeldBack {
            safety: self.registry.looser_levels(),
            mcp: projects.map_or_else(BTreeMap::new, |projects| self.accepted.looser_mcp(projects)),
        };
        if held_back != self.held_back {
            tracing::info!(
                data_sources = held_back.safety.len(),
                projects = held_back.mcp.len(),
                "what the settings files allow beyond what was accepted on this computer changed"
            );
            self.held_back = held_back.clone();
            self.events.send(Event::HeldBack(held_back));
        }
    }

    /// Reads again what other programs may have changed in the settings folder.
    async fn look_for_outside_changes(&mut self) {
        self.registry.look_again().await;
        self.projects.look_again().await;
        let settings = settings::look_again(&self.settings_file, &mut self.documents).await;
        if let Some(settings) = settings {
            self.events.send(settings);
        }
        for document in self.documents.documents() {
            let event = match document {
                Document::Settings => None,
                Document::Console(key) => {
                    console_files::look_again(&self.console_files, &mut self.documents, key).await
                }
                Document::Diagram(key) => {
                    diagram_files::look_again(&self.diagram_files, &mut self.documents, key).await
                }
            };
            if let Some(event) = event {
                self.events.send(event);
            }
        }
    }

    /// Tells the app what other programs changed in `data_sources.toml` and `projects.toml`,
    /// found by the last command, as the events of the same changes made in the app.
    async fn follow_outside_changes(&mut self) {
        match self.projects.take_outside_changes() {
            Some(ProjectChanges::Entries {
                projects,
                mcp_defaults,
                noticed,
            }) => {
                tracing::info!("{}", reloaded_message("projects.toml", noticed));
                for id in projects.removed {
                    self.events.send(Event::ProjectDeleted(id));
                }
                for project in projects.saved {
                    self.events.send(Event::ProjectSaved(project));
                }
                if let Some(defaults) = mcp_defaults {
                    self.events.send(Event::McpDefaultsSaved(defaults));
                }
            }
            Some(ProjectChanges::Readable) => self.events.send(self.projects.loaded_event()),
            None => {}
        }
        match self.registry.take_outside_changes() {
            Some(DataSourceChanges::Entries { changes, noticed }) => {
                tracing::info!("{}", reloaded_message("data_sources.toml", noticed));
                for id in changes.removed {
                    self.disconnect(id);
                    self.events.send(Event::DataSourceDeleted(id));
                }
                for data_source in changes.saved {
                    self.events.send(Event::DataSourceSaved(data_source));
                }
            }
            Some(DataSourceChanges::Readable) => {
                if let Ok(data_sources) = self.registry.as_in_file() {
                    self.accepted.start(data_sources).await;
                }
                self.events.send(self.registry.loaded_event());
            }
            None => {}
        }
    }

    async fn handle_command(&mut self, command: Command) {
        match command {
            Command::SaveDataSource {
                data_source,
                password,
                ssh_secret,
            } => self.save(data_source, password, ssh_secret).await,
            Command::SaveDdlRules { data_source, rules } => {
                let result = self.registry.set_ddl_rules(data_source, rules).await;
                self.report_data_source(data_source, result);
            }
            Command::DeleteDataSource(id) => self.delete(id).await,
            Command::CreateProject { id, name } => {
                let result = self.projects.create(id, &name).await;
                self.report_project(id, result);
            }
            Command::RenameProject { id, name } => {
                let result = self.projects.rename(id, &name).await;
                self.report_project(id, result);
            }
            Command::SaveProjectMcp {
                id,
                mcp_enabled,
                overrides,
            } => {
                let result = self.save_project_mcp(id, mcp_enabled, overrides).await;
                self.report_project(id, result);
            }
            Command::SaveMcpDefaults(defaults) => {
                let event = match self.save_mcp_defaults(defaults).await {
                    Ok(defaults) => {
                        tracing::info!("saved the MCP defaults");
                        Event::McpDefaultsSaved(defaults)
                    }
                    Err(error) => {
                        let error = describe_error(&error);
                        tracing::error!("could not save the MCP defaults: {error}");
                        Event::McpDefaultsSaveFailed { error }
                    }
                };
                self.events.send(event);
            }
            Command::SaveMcpPassword { id, password } => self.save_mcp_password(id, password).await,
            Command::DeleteProject(id) => self.delete_project(id).await,
            Command::MoveToProject {
                data_source,
                project,
            } => self.move_to_project(data_source, project).await,
            Command::ExportDataSources {
                path,
                data_sources,
                projects,
            } => self.export(path, &data_sources, &projects),
            Command::PreviewImport(path) => self.preview_import(path),
            Command::ApplyImport(plan) => self.apply_import(plan).await,
            Command::TestConnection {
                data_source,
                password,
                ssh_secret,
            } => {
                tokio::spawn(test_connection(
                    data_source,
                    TypedSecrets {
                        password,
                        ssh: ssh_secret,
                    },
                    TestServices {
                        secrets: Arc::clone(&self.secrets),
                        tunnels: self.tunnels.clone(),
                        commands: self.password_commands().shown(),
                        events: self.events.clone(),
                    },
                ));
            }
            Command::Connect(id) => self.connect(id),
            Command::ProvidePassword {
                data_source,
                shown,
                secret,
                password,
                save,
            } => {
                self.accepted.accept_if_new(data_source, *shown).await;
                self.provide_password(data_source, secret, password, save)
                    .await
            }
            Command::TrustHostKey { data_source, key } => {
                self.trust_host_key(data_source, key).await;
            }
            Command::AcceptSettings {
                data_source,
                config,
            } => {
                self.let_go_of_failed_session(data_source);
                self.accepted.accept(data_source, *config).await;
                tracing::info!(%data_source, "accepted the data source's settings");
                self.events.send(Event::SettingsAccepted(data_source));
            }
            Command::TrustPasswordCommand {
                data_source,
                shown,
                command,
            } => {
                self.let_go_of_failed_session(data_source);
                self.accepted.accept_if_new(data_source, *shown).await;
                self.trust_command(TrustedCommand::password(data_source, &command))
                    .await;
            }
            Command::Disconnect(id) => self.disconnect(id),
            Command::LoadChildren { id, path, query } => {
                self.request(id, SessionRequest::Children(path, query));
            }
            Command::SearchCatalog { id, search } => {
                self.request(id, SessionRequest::Search(search));
            }
            Command::LoadDefinition { id, path } => {
                self.request(id, SessionRequest::Definition(path));
            }
            Command::CreateDatabaseFile(file) => {
                tokio::spawn(create_database_file(file, self.events.clone()));
            }
            Command::Execute {
                console,
                data_source,
                run,
                statements,
                parameters,
                transactions,
                purpose,
                origin,
                cost,
            } => self.execute(
                console,
                data_source,
                Script {
                    run,
                    statements,
                    parameters,
                    transactions,
                    purpose,
                    origin,
                    cost,
                    kept: self.kept_in_grid,
                },
            ),
            Command::EndTransaction { console, end } => {
                if let Some(console) = self.consoles.get(&console) {
                    console.session.request(SessionRequest::EndTransaction(end));
                }
            }
            Command::FetchMore { console, run } => {
                if let Some(console) = self.consoles.get(&console) {
                    console.session.request(SessionRequest::FetchMore(run));
                }
            }
            Command::Cancel { console, run } => {
                if let Some(console) = self.consoles.get(&console) {
                    console.session.cancel(run);
                }
            }
            Command::ReadActivity(data_source) => {
                if let Some(session) = self.activity_session(data_source) {
                    session.request(SessionRequest::ReadActivity);
                }
            }
            Command::StopSession {
                data_source,
                session,
                kind,
            } => match self.activities.get(&data_source) {
                Some(activity) => activity.request(SessionRequest::StopSession(session, kind)),
                None => self.events.send(Event::SessionStopped {
                    data_source,
                    session,
                    kind,
                    result: Err("The Server activity tab isn't connected.".to_owned()),
                }),
            },
            Command::CloseActivity(data_source) => self.close_activity(data_source),
            Command::PlanDataSearch {
                data_source,
                run,
                request,
            } => match self.search_session(data_source) {
                Some((session, safety)) => session.request(SessionRequest::PlanSearch {
                    run,
                    request: Box::new(request),
                    safety,
                }),
                None => self.events.send(Event::DataSearchPlanned {
                    data_source,
                    run,
                    result: Err("The data source isn't saved.".to_owned()),
                }),
            },
            Command::RunDataSearch { data_source, run } => match self.searches.get(&data_source) {
                Some(session) => session.request(SessionRequest::RunSearch(run)),
                None => self.events.send(Event::DataSearchEnded {
                    data_source,
                    run,
                    end: SearchEnd::Failed("The search isn't connected.".to_owned()),
                }),
            },
            Command::CancelDataSearch { data_source, run } => {
                if let Some(session) = self.searches.get(&data_source) {
                    session.cancel(run);
                }
            }
            Command::ListSearchTables {
                data_source,
                tables,
            } => match self.search_session(data_source) {
                Some((session, _)) => session.request(SessionRequest::ListSearchTables(tables)),
                None => self.events.send(Event::SearchTablesListed {
                    data_source,
                    result: Err("The data source isn't saved.".to_owned()),
                }),
            },
            Command::CloseDataSearch(data_source) => self.close_search(data_source),
            Command::ReconnectConsole(console) => self.reconnect_console(console),
            Command::CloseConsole(console) => self.close_console(console),
            Command::SaveConsole { key, text } => {
                let saved =
                    console_files::save(&self.console_files, &mut self.documents, key, text).await;
                if let Some(failed) = saved {
                    self.events.send(failed);
                }
            }
            Command::DeleteConsoleFile(key) => {
                console_files::delete(&self.console_files, &mut self.documents, key).await;
            }
            Command::SaveDiagram { key, file } => {
                let saved =
                    diagram_files::save(&self.diagram_files, &mut self.documents, key, file).await;
                if let Some(failed) = saved {
                    self.events.send(failed);
                }
            }
            Command::DeleteDiagram(key) => {
                diagram_files::delete(&self.diagram_files, &mut self.documents, key).await;
            }
            Command::ReadSchemaSnapshot { path } => {
                let events = self.events.clone();
                tokio::spawn(
                    async move { events.send(crate::schema_snapshot::read_file(path).await) },
                );
            }
            Command::ExportPicture { path, picture } => {
                let events = self.events.clone();
                tokio::spawn(async move { events.send(pictures::export(path, picture).await) });
            }
            // Reads, saves and checks of `.sql` files are awaited rather than spawned, so they
            // happen, and are answered, in the order sent. A check spawned before a save could
            // otherwise read the file's old text and be answered after the save: the console,
            // seeing nothing unsaved, would then go back to the old text. Each is a read, a
            // write or a `stat` per file, which keeps the other commands waiting no longer
            // than a console save does.
            Command::OpenSqlFile(path) => sql_files::read(path, &self.events).await,
            Command::SaveSqlFile {
                console,
                path,
                text,
            } => self.events.send(sql_files::save(console, path, text).await),
            Command::CheckSqlFiles(files) => sql_files::check(files, &self.events).await,
            Command::CreateSqlFile(path) => self.events.send(sql_files::create(path).await),
            Command::SaveDdlFile { path, text } => {
                self.events.send(sql_files::save_ddl(path, text).await);
            }
            Command::DescribeTable { data_source, table } => {
                self.request(data_source, SessionRequest::DescribeTable(table));
            }
            Command::DescribeTables {
                data_source,
                tables,
            } => self.request(data_source, SessionRequest::DescribeTables(tables)),
            Command::ReadValue {
                data_source,
                read,
                request,
            } => self.request(data_source, SessionRequest::ReadValue(read, request)),
            Command::FetchTile(url) => {
                tokio::spawn(self.tiles.clone().fetch(url, self.events.clone()));
            }
            Command::SaveValue { path, bytes } => {
                let events = self.events.clone();
                tokio::spawn(async move { events.send(value_files::save(path, bytes).await) });
            }
            Command::CancelReadValue { data_source, read } => {
                if let Some(session) = self.sessions.get(&data_source) {
                    session.cancel(read);
                }
            }
            Command::DescribeRole { data_source, path } => {
                self.request(data_source, SessionRequest::DescribeRole(path));
            }
            Command::DescribePrincipal { data_source, path } => {
                self.request(data_source, SessionRequest::DescribePrincipal(path));
            }
            Command::LoadUserManagement(data_source) => {
                self.request(data_source, SessionRequest::LoadUserManagement);
            }
            Command::ApplyDdl {
                data_source,
                statements,
            } => self.request(data_source, SessionRequest::ApplyDdl(statements)),
            Command::LoadDdl {
                data_source,
                path,
                rules,
            } => {
                self.request(data_source, SessionRequest::Ddl(path, rules));
            }
            Command::DescribeSchema {
                data_source,
                schema,
            } => {
                self.request(data_source, SessionRequest::DescribeSchema(schema));
            }
            Command::SaveSchemaSnapshot {
                data_source,
                schema,
                path,
            } => {
                self.request(
                    data_source,
                    SessionRequest::SaveSchemaSnapshot { schema, path },
                );
            }
            Command::LoadTable { data_source, path } => {
                self.request(data_source, SessionRequest::LoadTable(path));
            }
            Command::LoadDdlScope { data_source, path } => {
                self.request(data_source, SessionRequest::LoadDdlScope(path));
            }
            Command::RunProgram(request) => self.run_program(*request),
            Command::StopProgram(program) => {
                if let Some(stop) = self.programs.remove(&program) {
                    // The program may have ended already, taking its receiver with it.
                    let _ = stop.send(());
                }
            }
            Command::StartDump(run) => self.start_dump(*run),
            Command::StartRestore(run) => self.start_restore(*run),
            Command::SaveDump(dump) => {
                let saved = self.saved_dumps().save(*dump, jiff::Timestamp::now());
                self.saved_dumps_changed(saved);
            }
            Command::DeleteSavedDump(id) => {
                let deleted = self.saved_dumps().delete(&id);
                self.saved_dumps_changed(deleted);
            }
            Command::SetDumpSchedule { id, on } => {
                let now = jiff::Timestamp::now();
                let set = if on {
                    self.saved_dumps().turn_on(&id, now)
                } else {
                    self.saved_dumps().turn_off(&id, now)
                };
                self.saved_dumps_changed(set);
            }
            Command::RunSavedDump(id) => self.run_saved_dump(&id),
            Command::LoadSavedDumps => self.saved_dumps_changed(Ok(())),
            Command::CheckDumpSchedules => self.run_due_dumps(),
            Command::ChooseDumpProgram(query) => {
                let services = self.program_services();
                tokio::spawn(async move {
                    let result = dumps::chosen_line(&services, &query).await;
                    services
                        .events
                        .send(Event::DumpProgramChosen { query, result });
                });
            }
            Command::InspectDumpFile { file, programs } => {
                let services = self.program_services();
                tokio::spawn(async move {
                    let result = restores::inspect(&file, &services, &programs).await;
                    services
                        .events
                        .send(Event::DumpFileInspected { file, result });
                });
            }
            Command::CancelDump(run) => {
                if let Some(cancel) = self.dumps.remove(&run) {
                    // The dump may have ended already, taking its receiver with it.
                    let _ = cancel.send(());
                }
            }
            Command::TrustCommand(command) => self.trust_command(command).await,
            Command::ImportRows {
                data_source,
                import,
            } => self.request(data_source, SessionRequest::ImportRows(import)),
            Command::ApplyEdits {
                console,
                statements,
            } => match self.consoles.get(&console) {
                Some(session) => session
                    .session
                    .request(SessionRequest::ApplyEdits(statements)),
                None => self.events.send(Event::EditsApplied {
                    console,
                    result: Err(EditFailure {
                        statement: None,
                        message: "the console isn't connected; run its query again".to_owned(),
                    }),
                }),
            },
            Command::ValidateStatements {
                console,
                statements,
            } => match self.consoles.get(&console) {
                Some(session) if !session.session.is_finished() => session
                    .session
                    .request(SessionRequest::Validate(statements)),
                _ => self.events.send(Event::StatementsValidated {
                    console,
                    results: statements
                        .into_iter()
                        .map(|sql| (sql, StatementCheck::Skipped))
                        .collect(),
                }),
            },
            Command::ReloadKeymap => self.events.send(keymap::load(&self.keymap_file).await),
            Command::CreateKeymap { text } => {
                self.events
                    .send(keymap::create(&self.keymap_file, text).await);
            }
            Command::CreateCustomFile { kind, text } => {
                self.events
                    .send(config_files::create_custom(&self.custom_files, kind, text).await);
            }
            Command::ReadQueryFolder(path) => {
                let events = self.events.clone();
                tokio::spawn(async move { events.send(query_folders::read(path).await) });
            }
            Command::ListReports(files) => self.events.send(report_files::list(files).await),
            Command::SaveReport {
                files,
                name,
                text,
                read_at,
            } => {
                self.events
                    .send(report_files::save(files, name, text, read_at).await);
            }
            Command::CreateReport { files, name, text } => {
                self.events
                    .send(report_files::create(files, name, text).await);
            }
            Command::RenameReport {
                files,
                from,
                to,
                listed,
            } => {
                let renamed = report_files::rename(files, &from, &to).await;
                if matches!(renamed, Event::ReportRenamed { result: Ok(_), .. }) {
                    self.history.rename_runs(from, to, listed);
                }
                self.events.send(renamed);
            }
            Command::ReloadCustomFiles => {
                for event in config_files::load_custom(&self.custom_files).await {
                    self.events.send(event);
                }
            }
            Command::ReloadSettings => {
                let loaded = settings::load(&self.settings_file, &mut self.documents).await;
                if let Some(kept) = settings::kept_in_grid(&loaded) {
                    self.kept_in_grid = kept;
                }
                self.events.send(loaded);
            }
            Command::SaveSettings(new) => {
                let saved = settings::save(&self.settings_file, &mut self.documents, new).await;
                if let Some(saved) = saved {
                    if let Some(programs) = settings::dump_programs(&saved) {
                        self.dump_programs = programs;
                    }
                    if let Some(kept) = settings::kept_in_grid(&saved) {
                        self.kept_in_grid = kept;
                    }
                    if let Some(retention) = settings::history_retention(&saved) {
                        self.history.prune(retention);
                    }
                    self.events.send(saved);
                }
            }
            Command::LookForOutsideChanges => self.look_for_outside_changes().await,
            Command::SeenOnDisk(document) => self.documents.seen(&document),
            Command::ExportRows {
                console,
                mut export,
            } => {
                let data_source = self.consoles.get(&console).map(|entry| entry.data_source);
                match self.prepare_export(&mut export.spec, data_source) {
                    Ok(()) => {
                        tokio::spawn(export::run(console, export, self.events.clone()));
                    }
                    Err(error) => {
                        self.export_refused(Exporter::Console(console), export.path, error)
                    }
                }
            }
            Command::ExportTable {
                data_source,
                mut export,
            } => match self.prepare_export(&mut export.spec, Some(data_source)) {
                Ok(()) => self.request(data_source, SessionRequest::ExportTable(export)),
                Err(error) => {
                    self.export_refused(Exporter::DataSource(data_source), export.path, error);
                }
            },
            Command::RunToFile {
                console,
                data_source,
                mut export,
            } => match self.prepare_export(&mut export.spec, Some(data_source)) {
                Ok(()) => self.run_to_file(console, data_source, export),
                Err(error) => self.export_refused(Exporter::Console(console), export.path, error),
            },
            Command::RunExportProgram(request) => self.run_export_program(*request),
            Command::CancelTableExport { data_source, run } => {
                if let Some(session) = self.sessions.get(&data_source) {
                    session.cancel(run);
                }
            }
            Command::ExportAllRows {
                console,
                mut export,
            } => {
                let data_source = self.consoles.get(&console).map(|entry| entry.data_source);
                let prepared = self.prepare_export(&mut export.spec, data_source);
                match (self.consoles.get(&console), prepared) {
                    (Some(session), Ok(())) => {
                        session.session.request(SessionRequest::ExportAll(export));
                    }
                    (_, Err(error)) => {
                        self.export_refused(Exporter::Console(console), export.path, error);
                    }
                    (None, Ok(())) => self.export_refused(
                        Exporter::Console(console),
                        export.path,
                        "the console isn't connected; run its query again".to_owned(),
                    ),
                }
            }
            Command::SearchHistory(query) => self.history.search(query),
            Command::RecordReportRun { run, kept, listed } => {
                self.history.record_run(*run, kept, listed);
            }
            Command::ListReportRuns { report, listed } => self.history.list_runs(report, listed),
            Command::ClearReportRuns(report) => self.history.clear_runs(report),
            Command::ExportHistory {
                query,
                path,
                spec,
                names,
            } => self.history.export(HistoryExport {
                query,
                path,
                spec,
                names,
            }),
            Command::CheckForUpdates => {
                tokio::spawn(releases::check(
                    Arc::clone(&self.releases),
                    self.events.clone(),
                ));
            }
            Command::InstallUpdate => {
                tokio::spawn(updater::install(
                    Arc::clone(&self.updater),
                    self.events.clone(),
                ));
            }
        }
    }

    async fn save(
        &mut self,
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
    ) {
        let id = data_source.id;
        match self
            .try_save(data_source.clone(), password, ssh_secret)
            .await
        {
            Ok(()) => {
                tracing::info!(data_source = %data_source.name, "saved data source");
                self.events.send(Event::DataSourceSaved(data_source));
            }
            Err(error) => {
                let error = describe_error(&error);
                tracing::error!(data_source = %data_source.name, "could not save data source: {error}");
                self.events.send(Event::DataSourceSaveFailed { id, error });
            }
        }
    }

    async fn try_save(
        &mut self,
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
    ) -> Result<(), SaveError> {
        self.registry.ensure_available()?;
        let updates = [(Secret::Database, password), (Secret::Ssh, ssh_secret)];
        for (secret, update) in updates {
            if let PasswordUpdate::Set(value) = update {
                self.save_secret(data_source.id, secret, value).await?;
            }
        }
        self.registry.upsert(data_source.clone()).await?;
        self.accepted.accept_saved(data_source).await;
        Ok(())
    }

    /// Saves a secret typed in the dialog, replacing any given at the prompt for this session.
    async fn save_secret(
        &mut self,
        id: DataSourceId,
        secret: Secret,
        value: Password,
    ) -> Result<(), SaveError> {
        self.passwords.remove(id, secret);
        let secrets = Arc::clone(&self.secrets);
        tokio::task::spawn_blocking(move || secrets.set(id, secret, &value))
            .await
            .map_err(SaveError::Task)?
            .map_err(SaveError::Password)
    }

    async fn delete(&mut self, id: DataSourceId) {
        self.disconnect(id);
        match self.registry.remove(id).await {
            Ok(true) => {
                self.passwords.remove_all(id);
                self.delete_secrets(id).await;
                self.accepted.forget(id).await;
                tracing::info!(%id, "deleted data source");
                self.events.send(Event::DataSourceDeleted(id));
            }
            Ok(false) => tracing::warn!(%id, "delete requested for an unknown data source"),
            Err(error) => {
                tracing::error!(%id, "could not delete data source: {}", describe_error(&error));
            }
        }
    }

    /// Saving a project's MCP settings accepts them as the app showed them, so with the defaults
    /// it was last told of.
    async fn save_project_mcp(
        &mut self,
        id: ProjectId,
        mcp_enabled: bool,
        overrides: McpOverrides,
    ) -> Result<Project, ProjectError> {
        let grant = McpGrant {
            enabled: mcp_enabled,
            permissions: overrides.apply_to(&self.projects.projects()?.mcp_defaults),
        };
        let project = self.projects.save_mcp(id, mcp_enabled, overrides).await?;
        self.accepted.accept_mcp(id, grant).await;
        Ok(project)
    }

    async fn save_mcp_defaults(
        &mut self,
        defaults: McpPermissions,
    ) -> Result<McpPermissions, ProjectError> {
        let shown = self.projects.projects()?.clone();
        let saved = self.projects.save_mcp_defaults(defaults).await?;
        self.accepted.accept_mcp_defaults(&shown, &saved).await;
        Ok(saved)
    }

    fn report_project(&self, id: ProjectId, result: Result<Project, ProjectError>) {
        match result {
            Ok(project) => {
                tracing::info!(project = %project.name, slug = %project.slug, "saved project");
                self.events.send(Event::ProjectSaved(project));
            }
            Err(error) => {
                let error = describe_error(&error);
                tracing::error!(%id, "could not save project: {error}");
                self.events.send(Event::ProjectSaveFailed { id, error });
            }
        }
    }

    /// Moves the data sources out first: if that fails, the project stays and nothing has
    /// changed; if forgetting the project then fails, it is only left empty.
    async fn delete_project(&mut self, id: ProjectId) {
        if !self.projects.contains(id) {
            self.report_project_failure(id, &ProjectError::Unknown);
            return;
        }
        let moved = match self.registry.leave_project(id).await {
            Ok(moved) => moved,
            Err(error) => {
                self.report_project_failure(id, &error);
                return;
            }
        };
        for data_source in moved {
            self.events.send(Event::DataSourceSaved(data_source));
        }
        match self.projects.remove(id).await {
            Ok(()) => {
                self.accepted.forget_project(id).await;
                tracing::info!(%id, "deleted project");
                self.events.send(Event::ProjectDeleted(id));
            }
            Err(error) => self.report_project_failure(id, &error),
        }
    }

    fn report_project_failure(&self, id: ProjectId, error: &(dyn std::error::Error + 'static)) {
        let error = describe_error(error);
        tracing::error!(%id, "could not delete project: {error}");
        self.events.send(Event::ProjectSaveFailed { id, error });
    }

    async fn move_to_project(&mut self, id: DataSourceId, project: Option<ProjectId>) {
        if project.is_some_and(|project| !self.projects.contains(project)) {
            let error = describe_error(&ProjectError::Unknown);
            tracing::error!(%id, "could not move data source: {error}");
            self.events.send(Event::DataSourceSaveFailed { id, error });
            return;
        }
        let result = self.registry.move_to_project(id, project).await;
        self.report_data_source(id, result);
    }

    /// Tells the app how changing one setting of a saved data source went.
    fn report_data_source(&self, id: DataSourceId, result: Result<DataSource, RegistryError>) {
        match result {
            Ok(data_source) => {
                tracing::info!(data_source = %data_source.name, "saved data source");
                self.events.send(Event::DataSourceSaved(data_source));
            }
            Err(error) => {
                let error = describe_error(&error);
                tracing::error!(%id, "could not save data source: {error}");
                self.events.send(Event::DataSourceSaveFailed { id, error });
            }
        }
    }

    /// Remembers the password for the session first, so the next connection works even if
    /// the keychain refuses it.
    async fn provide_password(
        &mut self,
        data_source: DataSourceId,
        secret: Secret,
        password: Password,
        save: bool,
    ) {
        self.passwords.insert(data_source, secret, password.clone());
        self.let_go_of_failed_session(data_source);
        let kept = if save {
            let secrets = Arc::clone(&self.secrets);
            let result =
                tokio::task::spawn_blocking(move || secrets.set(data_source, secret, &password))
                    .await;
            match result {
                Ok(Ok(())) => PasswordKept::Saved,
                Ok(Err(error)) => PasswordKept::SaveFailed(describe_error(&error)),
                Err(error) => PasswordKept::SaveFailed(describe_error(&error)),
            }
        } else {
            PasswordKept::ForThisSession
        };
        match &kept {
            PasswordKept::SaveFailed(error) => {
                tracing::warn!(%data_source, "could not save the password, keeping it for this session: {error}");
            }
            PasswordKept::Saved | PasswordKept::ForThisSession => {
                tracing::info!(%data_source, "password given: {kept:?}");
            }
        }
        self.events.send(Event::PasswordProvided {
            data_source,
            secret,
            kept,
        });
    }

    /// The explorer's session that asked the UI something has reported its failure, but its
    /// task may not have ended yet; `connect` would then take it for one still connecting and
    /// ignore the Connect the UI sends once answered. A question only follows a failed
    /// attempt, so the session is let go here.
    fn let_go_of_failed_session(&mut self, id: DataSourceId) {
        if let Some(session) = self.sessions.remove(&id) {
            self.closing.spawn(session.stop());
        }
    }

    /// Adds the key to `known_hosts`, so the next tunnel to its server trusts it.
    async fn trust_host_key(&mut self, data_source: DataSourceId, key: HostKey) {
        self.let_go_of_failed_session(data_source);
        let known_hosts = self.tunnels.known_hosts().to_owned();
        let server = key.server();
        let fingerprint = key.fingerprint();
        let result = tokio::task::spawn_blocking(move || dbrover_ssh::trust(&known_hosts, &key))
            .await
            .map_err(|error| describe_error(&error))
            .and_then(|written| written.map_err(|error| describe_error(&error)));
        match &result {
            Ok(()) => {
                tracing::info!(%data_source, "trusted the host key of {server}: {fingerprint}")
            }
            Err(error) => {
                tracing::error!(%data_source, "could not trust the host key of {server}: {error}");
            }
        }
        self.events.send(Event::HostKeyTrusted {
            data_source,
            result,
        });
    }

    fn export(&self, path: PathBuf, data_sources: &[DataSourceId], projects: &[ProjectId]) {
        let gathered = self
            .registry
            .data_sources()
            .map_err(|e| describe_error(&e))
            .and_then(|all| {
                let projects_here = self.projects.projects().map_err(|e| describe_error(&e))?;
                Ok(transfer::DataSourceExport::gather(
                    path.clone(),
                    &all,
                    projects_here,
                    data_sources,
                    projects,
                ))
            });
        match gathered {
            Ok(export) => {
                tokio::spawn(transfer::export(export, self.events.clone()));
            }
            Err(error) => self.events.send(Event::DataSourcesExported {
                path,
                result: Err(error),
            }),
        }
    }

    fn preview_import(&self, path: PathBuf) {
        let snapshot = self
            .registry
            .data_sources()
            .map_err(|e| describe_error(&e))
            .and_then(|data_sources| {
                let projects = self.projects.projects().map_err(|e| describe_error(&e))?;
                Ok((data_sources, projects.clone()))
            });
        match snapshot {
            Ok((data_sources, projects)) => {
                tokio::spawn(transfer::preview(
                    path,
                    data_sources,
                    projects,
                    self.events.clone(),
                ));
            }
            Err(error) => self.events.send(Event::ImportPreviewed {
                path,
                result: Err(error),
            }),
        }
    }

    /// Saves the projects, then the data sources, each file once.
    async fn apply_import(&mut self, plan: ImportPlan) {
        let ImportPlan {
            projects,
            data_sources,
        } = plan;
        let result = self.import_projects(projects).await;
        let result = match result {
            Ok(()) => self.import_data_sources(data_sources).await,
            Err(error) => Err(error),
        };
        match &result {
            Ok(()) => tracing::info!("imported data sources"),
            Err(error) => tracing::error!("could not import data sources: {error}"),
        }
        self.events.send(Event::ImportApplied(result));
    }

    async fn import_projects(&mut self, projects: Vec<Project>) -> Result<(), String> {
        if projects.is_empty() {
            return Ok(());
        }
        self.projects
            .import(projects.clone())
            .await
            .map_err(|error| describe_error(&error))?;
        for project in projects {
            self.events.send(Event::ProjectSaved(project));
        }
        Ok(())
    }

    async fn import_data_sources(&mut self, data_sources: Vec<DataSource>) -> Result<(), String> {
        if data_sources.is_empty() {
            return Ok(());
        }
        let ids: Vec<DataSourceId> = data_sources.iter().map(|ds| ds.id).collect();
        self.registry
            .upsert_all(data_sources)
            .await
            .map_err(|error| describe_error(&error))?;
        for data_source in ids.into_iter().filter_map(|id| self.registry.get(id)) {
            self.events.send(Event::DataSourceSaved(data_source));
        }
        Ok(())
    }

    async fn save_mcp_password(&self, id: DataSourceId, password: Option<Password>) {
        let secrets = Arc::clone(&self.secrets);
        let result = tokio::task::spawn_blocking(move || match password {
            Some(password) => secrets.set(id, Secret::McpLogin, &password),
            None => secrets.delete(id, Secret::McpLogin),
        })
        .await;
        let error = match result {
            Ok(Ok(())) => {
                tracing::info!(%id, "saved the MCP login's password");
                return;
            }
            Ok(Err(error)) => describe_error(&error),
            Err(error) => describe_error(&error),
        };
        tracing::error!(%id, "could not save the MCP login's password: {error}");
        self.events.send(Event::DataSourceSaveFailed { id, error });
    }

    /// Removes every keychain entry the data source has. A leftover entry is harmless, so
    /// failing to remove one is only logged.
    async fn delete_secrets(&self, id: DataSourceId) {
        let secrets = Arc::clone(&self.secrets);
        let result = tokio::task::spawn_blocking(move || {
            Secret::ALL
                .into_iter()
                .map(|secret| secrets.delete(id, secret))
                .fold(Ok(()), Result::and)
        })
        .await;
        let error = match result {
            Ok(Ok(())) => return,
            Ok(Err(error)) => describe_error(&error),
            Err(error) => describe_error(&error),
        };
        tracing::warn!(%id, "could not remove the saved secrets: {error}");
    }

    fn connect(&mut self, id: DataSourceId) {
        if self
            .sessions
            .get(&id)
            .is_some_and(|session| !session.is_finished())
        {
            tracing::debug!(%id, "already connected or connecting");
            return;
        }
        let Some(data_source) = self.registry.get(id) else {
            tracing::warn!(%id, "connect requested for an unknown data source");
            return;
        };
        let session = Session::start(data_source, SessionOwner::Explorer(id), self.services());
        self.sessions.insert(id, session);
    }

    /// Queues a run on the console's session, (re)connecting it if it isn't connected to
    /// `data_source`.
    fn execute(&mut self, console: ConsoleId, data_source: DataSourceId, script: Script) {
        match self.console_session(console, data_source) {
            Some(session) => session.request(SessionRequest::Execute(script)),
            None => self.events.send(Event::RunFinished {
                run: script.run,
                outcome: RunOutcome::Failed,
                elapsed: std::time::Duration::ZERO,
            }),
        }
    }

    fn run_to_file(&mut self, console: ConsoleId, data_source: DataSourceId, export: ExportAll) {
        match self.console_session(console, data_source) {
            Some(session) => session.request(SessionRequest::ExportAll(export)),
            None => self.events.send(Event::ExportFinished {
                exporter: Exporter::Console(console),
                path: export.path,
                result: Err("the data source is gone".to_owned()),
            }),
        }
    }

    /// The console's session on `data_source`, started if it has none or has one on another
    /// data source. `None` for a data source that isn't saved.
    fn console_session(
        &mut self,
        console: ConsoleId,
        data_source: DataSourceId,
    ) -> Option<&Session> {
        let reusable = self.consoles.get(&console).is_some_and(|existing| {
            existing.data_source == data_source && !existing.session.is_finished()
        });
        if !reusable {
            self.close_console(console);
            let Some(config) = self.registry.get(data_source) else {
                tracing::warn!(%data_source, "run requested for an unknown data source");
                return None;
            };
            let session = Session::start(config, SessionOwner::Console(console), self.services());
            self.consoles.insert(
                console,
                ConsoleSession {
                    data_source,
                    session,
                },
            );
        }
        self.consoles.get(&console).map(|console| &console.session)
    }

    fn run_program(&mut self, request: ProgramRequest) {
        let program = request.program;
        let invocation = self.prepare_program(&request);
        let invocation = match invocation {
            Ok(invocation) => invocation,
            Err(failure) => {
                tracing::warn!("{}: {failure}", request.action);
                self.events.send(Event::ProgramFinished {
                    program,
                    result: Err(failure),
                });
                return;
            }
        };
        let (stop, stopped) = oneshot::channel();
        self.programs.retain(|_, stop| !stop.is_closed());
        self.programs.insert(program, stop);
        tokio::spawn(programs::run(
            program,
            invocation,
            request.command.timeout,
            stopped,
            Arc::clone(&self.program_runner),
            self.events.clone(),
        ));
    }

    /// Fills in the program an export writes through, once the user has trusted it, so the
    /// writer can start it; any other format is left as it is.
    fn prepare_export(
        &self,
        spec: &mut ExportSpec,
        data_source: Option<DataSourceId>,
    ) -> Result<(), String> {
        let ExportSpec::Program(program) = spec else {
            return Ok(());
        };
        let data_source = data_source
            .and_then(|id| self.registry.get(id))
            .ok_or_else(|| ProgramFailure::NoDataSource.to_string())?;
        let prepared = export_programs::prepare(
            program,
            &self.trusted.borrow(),
            &data_source,
            &ProcessEnvironment,
            Arc::clone(&self.program_runner),
        )
        .map_err(|failure| failure.to_string())?;
        program.prepared = Some(prepared);
        Ok(())
    }

    /// Reports an export that didn't start, and why.
    fn export_refused(&self, exporter: Exporter, path: PathBuf, error: String) {
        tracing::warn!("export refused: {error}");
        self.events.send(Event::ExportFinished {
            exporter,
            path,
            result: Err(error),
        });
    }

    /// Copies the selected cells through a program from `exports.toml`, as a command action's
    /// program runs: under its timeout and a stop, answered by [`Event::ProgramFinished`].
    fn run_export_program(&mut self, request: ExportProgramRequest) {
        let ExportProgramRequest {
            program,
            data_source,
            spec,
            stdin,
        } = request;
        let invocation = if export_programs::is_trusted(&self.trusted.borrow(), &spec) {
            self.registry
                .get(data_source)
                .ok_or(ProgramFailure::NoDataSource)
                .and_then(|data_source| {
                    export_programs::invocation(&spec, &data_source, &ProcessEnvironment, stdin)
                })
        } else {
            Err(ProgramFailure::NotTrusted)
        };
        let invocation = match invocation {
            Ok(invocation) => invocation,
            Err(failure) => {
                tracing::warn!("{}: {failure}", spec.id);
                self.events.send(Event::ProgramFinished {
                    program,
                    result: Err(failure),
                });
                return;
            }
        };
        let (stop, stopped) = oneshot::channel();
        self.programs.retain(|_, stop| !stop.is_closed());
        self.programs.insert(program, stop);
        tokio::spawn(programs::run(
            program,
            invocation,
            spec.program.timeout,
            stopped,
            Arc::clone(&self.program_runner),
            self.events.clone(),
        ));
    }

    fn prepare_program(
        &self,
        request: &ProgramRequest,
    ) -> Result<programs::Invocation, ProgramFailure> {
        if !programs::is_trusted(&self.trusted.borrow(), request) {
            return Err(ProgramFailure::NotTrusted);
        }
        let data_source = self
            .registry
            .get(request.data_source)
            .ok_or(ProgramFailure::NoDataSource)?;
        programs::invocation(request, &data_source, &ProcessEnvironment)
    }

    async fn trust_command(&mut self, command: TrustedCommand) {
        self.trusted.send_modify(|trusted| trusted.trust(command));
        let trusted = self.trusted.borrow().clone();
        programs::save_trusted(&self.trusted_file, &trusted).await;
        self.events.send(Event::TrustedCommandsLoaded(trusted));
    }

    fn start_dump(&mut self, run: DumpRun) {
        let id = run.run;
        let Some(data_source) = self.registry.get(run.request.data_source) else {
            self.events.send(Event::DumpEnded {
                run: id,
                result: Err(DumpFailure::NoDataSource),
            });
            return;
        };
        let cancelled = self.cancellable(id);
        tokio::spawn(dumps::run(
            run,
            data_source,
            self.program_services(),
            cancelled,
        ));
    }

    fn start_restore(&mut self, run: RestoreRun) {
        let id = run.run;
        let Some(data_source) = self.registry.get(run.request.data_source) else {
            self.events.send(Event::RestoreEnded {
                run: id,
                result: Err(DumpFailure::NoDataSource),
            });
            return;
        };
        let cancelled = self.cancellable(id);
        tokio::spawn(restores::run(
            run,
            data_source,
            self.program_services(),
            cancelled,
        ));
    }

    fn saved_dumps(&self) -> std::sync::MutexGuard<'_, SavedDumps> {
        self.saved_dumps
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tells the app what the saved dumps are now, and why a change wasn't saved.
    fn saved_dumps_changed(&self, result: Result<(), String>) {
        if let Err(error) = result {
            tracing::error!("{error}");
        }
        let event = self.saved_dumps().event();
        self.events.send(event);
    }

    /// Starts every saved dump whose schedule is due, and isn't already running.
    fn run_due_dumps(&mut self) {
        let due = self.saved_dumps().due(&jiff::Zoned::now());
        for dump in due {
            self.run_saved_dump(&dump.id);
        }
    }

    fn run_saved_dump(&mut self, id: &str) {
        let Some(dump) = self.saved_dumps().find(id).cloned() else {
            tracing::warn!("there is no saved dump {id}");
            return;
        };
        let Some(data_source) = self.registry.get(dump.data_source) else {
            tracing::warn!("{}'s data source no longer exists", dump.name);
            return;
        };
        self.next_engine_run += 1;
        let run = DumpRunId(self.next_engine_run);
        let cancelled = self.cancellable(run);
        tokio::spawn(saved_dump_runs::run(
            dump,
            data_source,
            run,
            self.dump_programs.clone(),
            self.program_services(),
            Arc::clone(&self.saved_dumps),
            cancelled,
        ));
    }

    /// What [`Command::CancelDump`] stops `run` by.
    fn cancellable(&mut self, run: DumpRunId) -> oneshot::Receiver<()> {
        let (cancel, cancelled) = oneshot::channel();
        self.dumps.retain(|_, cancel| !cancel.is_closed());
        self.dumps.insert(run, cancel);
        cancelled
    }

    fn program_services(&self) -> ProgramServices {
        ProgramServices {
            secrets: Arc::clone(&self.secrets),
            passwords: self.passwords.clone(),
            tunnels: self.tunnels.clone(),
            commands: self.password_commands(),
            settings: self.accepted.check(),
            events: self.events.clone(),
            history: self.history.clone(),
            versions: self.program_versions.clone(),
            trusted: self.trusted.subscribe(),
            run_files: self.dump_files.clone(),
        }
    }

    fn password_commands(&self) -> PasswordCommands {
        PasswordCommands::recorded(self.trusted.subscribe(), Arc::clone(&self.program_runner))
    }

    fn services(&self) -> Services {
        Services {
            idle_ping_after: self.idle_ping_after,
            secrets: Arc::clone(&self.secrets),
            passwords: self.passwords.clone(),
            tunnels: self.tunnels.clone(),
            commands: self.password_commands(),
            settings: self.accepted.check(),
            events: self.events.clone(),
            history: self.history.clone(),
            own_sessions: self.own_sessions.clone(),
        }
    }

    /// The activity tab's session on `data_source`, started if it has none, or if its last one
    /// ended. `None` for a data source that isn't saved.
    fn activity_session(&mut self, data_source: DataSourceId) -> Option<&Session> {
        let running = self
            .activities
            .get(&data_source)
            .is_some_and(|session| !session.is_finished());
        if !running {
            self.close_activity(data_source);
            let Some(config) = self.registry.get(data_source) else {
                tracing::warn!(%data_source, "activity requested for an unknown data source");
                return None;
            };
            let session =
                Session::start(config, SessionOwner::Activity(data_source), self.services());
            self.activities.insert(data_source, session);
        }
        self.activities.get(&data_source)
    }

    fn close_activity(&mut self, data_source: DataSourceId) {
        if let Some(session) = self.activities.remove(&data_source) {
            self.closing.spawn(session.stop());
        }
    }

    /// The search tab's session on `data_source`, started if it has none or its last one
    /// ended, with the data source's own safety level: the session itself always runs as a
    /// read-only data source's does, so a search never writes, whatever the data source's
    /// level. `None` for a data source that isn't saved.
    fn search_session(&mut self, data_source: DataSourceId) -> Option<(&Session, SafetyLevel)> {
        let config = self.registry.get(data_source)?;
        let safety = config.safety;
        let running = self
            .searches
            .get(&data_source)
            .is_some_and(|session| !session.is_finished());
        if !running {
            self.close_search(data_source);
            let session = Session::start(
                DataSource {
                    safety: SafetyLevel::ReadOnly,
                    ..config
                },
                SessionOwner::DataSearch(data_source),
                self.services(),
            );
            self.searches.insert(data_source, session);
        }
        self.searches
            .get(&data_source)
            .map(|session| (session, safety))
    }

    fn close_search(&mut self, data_source: DataSourceId) {
        if let Some(session) = self.searches.remove(&data_source) {
            self.closing.spawn(session.stop());
        }
    }

    /// Replaces the console's session with a new one to the same data source.
    fn reconnect_console(&mut self, console: ConsoleId) {
        let Some(data_source) = self
            .consoles
            .get(&console)
            .map(|existing| existing.data_source)
        else {
            return;
        };
        self.close_console(console);
        let Some(config) = self.registry.get(data_source) else {
            tracing::warn!(%data_source, "reconnect requested for an unknown data source");
            return;
        };
        tracing::info!(data_source = %config.name, "reconnecting a console");
        let session = Session::start(config, SessionOwner::Console(console), self.services());
        self.consoles.insert(
            console,
            ConsoleSession {
                data_source,
                session,
            },
        );
    }

    fn close_console(&mut self, console: ConsoleId) {
        if let Some(console) = self.consoles.remove(&console) {
            self.closing.spawn(console.session.stop());
        }
    }

    /// Queues work on the data source's session, starting one if it isn't connected, so
    /// expanding a disconnected data source in the explorer connects it.
    fn request(&mut self, id: DataSourceId, request: SessionRequest) {
        self.connect(id);
        if let Some(session) = self.sessions.get(&id) {
            session.request(request);
        }
    }

    fn disconnect(&mut self, id: DataSourceId) {
        if let Some(session) = self.sessions.remove(&id) {
            self.closing.spawn(session.stop());
        }
        let consoles: Vec<ConsoleId> = self
            .consoles
            .iter()
            .filter(|(_, console)| console.data_source == id)
            .map(|(console, _)| *console)
            .collect();
        for console in consoles {
            self.close_console(console);
        }
        self.close_activity(id);
        self.close_search(id);
    }

    async fn shut_down(mut self) {
        drop(self.history);
        for (_, session) in self.sessions.drain() {
            self.closing.spawn(session.stop());
        }
        for (_, console) in self.consoles.drain() {
            self.closing.spawn(console.session.stop());
        }
        for (_, activity) in self.activities.drain() {
            self.closing.spawn(activity.stop());
        }
        for (_, search) in self.searches.drain() {
            self.closing.spawn(search.stop());
        }
        while let Some(result) = self.closing.join_next().await {
            if let Err(error) = result {
                tracing::error!("session shutdown failed: {error}");
            }
        }
    }
}

/// What the log console says when a file of entries changed on disk was read again.
fn reloaded_message(file: &str, noticed: Noticed) -> String {
    match noticed {
        Noticed::Saving => format!("{file} changed on disk; reloaded before saving"),
        Noticed::Looking => format!("{file} changed on disk; reloaded"),
    }
}
