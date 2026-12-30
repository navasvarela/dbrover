//! Which project a server serves, and what it may do there.

use std::time::Duration;

use dbrover_core::{DataSource, DriverKind, SafetyLevel};
use dbrover_engine::read_only::McpServing;
use dbrover_engine::{SettingsCheck, read_write};
use dbrover_store::{
    DataSourceFile, McpGrant, McpPermissions, Project, ProjectFile, ProjectStoreError, SchemaScope,
    StoreError,
};

/// Why the server can't start for the project asked for. Each message says what to do.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not read the projects")]
    Projects(#[source] ProjectStoreError),
    #[error("could not read the data sources")]
    DataSources(#[source] StoreError),
    #[error("there is no project with the slug {slug:?}; {}", known_slugs(known))]
    UnknownProject { slug: String, known: Vec<String> },
    #[error(
        "the project {slug:?} is not allowed for MCP clients; right-click it in DbRover, choose \
         Project settings…, and switch on Allow MCP clients to use this project"
    )]
    NotEnabled { slug: String },
    #[error("the project {slug:?} doesn't allow reading, so an MCP client could do nothing there")]
    ReadNotAllowed { slug: String },
    #[error(
        "projects.toml allows the project {slug:?} for MCP clients, but nobody has agreed to that \
         on this computer; right-click it in DbRover, choose Project settings…, then Allow"
    )]
    NotAccepted { slug: String },
}

fn known_slugs(known: &[String]) -> String {
    if known.is_empty() {
        "there are no projects yet: create one in DbRover's explorer".to_owned()
    } else {
        format!("the projects are: {}", known.join(", "))
    }
}

/// How much one call may cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_rows: usize,
    pub statement_timeout: Duration,
}

/// What a project allows beyond reading, each one for the `execute` tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    pub write: bool,
    pub schema: bool,
    pub admin: bool,
}

/// A permission beyond reading, as `projects.toml` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Write,
    Schema,
    Admin,
}

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Schema => "schema",
            Self::Admin => "admin",
        }
    }
}

impl Changes {
    fn from_permissions(permissions: &McpPermissions) -> Self {
        Self {
            write: permissions.write,
            schema: permissions.schema,
            admin: permissions.admin,
        }
    }

    pub fn any(self) -> bool {
        self.write || self.schema || self.admin
    }

    /// Whether a connection to `driver` is opened to run changes too: only if this allows
    /// some and the engine has a transaction to run them in. Otherwise it is opened read-only,
    /// which on SQLite and ClickHouse is the engine's own read-only mode.
    pub fn open_writable(self, driver: DriverKind) -> bool {
        self.any() && read_write::mode(driver).is_some()
    }

    pub fn allows(self, permission: Permission) -> bool {
        match permission {
            Permission::Write => self.write,
            Permission::Schema => self.schema,
            Permission::Admin => self.admin,
        }
    }

    /// The names of the permissions this allows, for the log and the client.
    pub fn names(self) -> Vec<&'static str> {
        [Permission::Write, Permission::Schema, Permission::Admin]
            .into_iter()
            .filter(|permission| self.allows(*permission))
            .map(Permission::name)
            .collect()
    }
}

/// Leave to change one data source, with the project's permissions for each kind of change.
///
/// Only [`ServedProject::changes_on`] makes one (its field is private to this module), and a
/// transaction that runs changes needs one (`transaction::Access::Write`), so no tool can
/// change a data source without passing the data source's safety level first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Changeable {
    changes: Changes,
}

impl Changeable {
    pub(crate) fn allows(self, permission: Permission) -> bool {
        self.changes.allows(permission)
    }
}

/// Why an MCP client may change nothing on a data source: the user made it Read-only in
/// DbRover, which no project permission overrides.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "\u{201c}{name}\u{201d} is Read-only in DbRover, so MCP clients can't change it, whatever \
     this project's permissions allow; reading it still works. Only a person using DbRover can \
     change that, with Edit\u{2026} on the data source and its Safety setting."
)]
pub(crate) struct ReadOnlyDataSource {
    name: String,
}

/// A project resolved for serving: its data sources, as MCP may use them, and its limits.
#[derive(Debug, Clone)]
pub struct ServedProject {
    pub project: Project,
    pub limits: Limits,
    /// What `execute` may run; nothing, when the project only reads.
    pub changes: Changes,
    /// The schemas the catalog tools show and statements may name.
    pub schemas: SchemaScope,
    pub data_sources: Vec<DataSource>,
    /// Whether `run_report` may run the project's reports.
    pub reports: bool,
    /// Whether `server_activity` lists the servers' sessions, and, with `admin`,
    /// `stop_session` stops them (W15).
    pub activity: bool,
}

impl ServedProject {
    /// Reads both files and picks the project with `slug`, refusing one MCP may not use.
    ///
    /// Read once, at start-up: a client restarts the server to see changes, which is what
    /// clients do when their configuration changes anyway.
    ///
    /// Permissions and safety levels the files have loosened since the user last agreed to
    /// them, as `accepted` knows, stay as strict as they were.
    ///
    /// # Errors
    ///
    /// [`StartError`] if a file can't be read, or the project doesn't exist or isn't allowed.
    pub fn load(
        projects: &ProjectFile,
        data_sources: &DataSourceFile,
        accepted: &SettingsCheck,
        slug: &str,
    ) -> Result<Self, StartError> {
        let projects = projects.load().map_err(StartError::Projects)?;
        let Some(project) = projects.by_slug(slug) else {
            return Err(StartError::UnknownProject {
                slug: slug.to_owned(),
                known: projects
                    .projects
                    .iter()
                    .map(|project| project.slug.to_string())
                    .collect(),
            });
        };
        if !project.mcp_enabled {
            return Err(StartError::NotEnabled {
                slug: slug.to_owned(),
            });
        }
        let grant = projects.mcp_grant(project);
        if !grant.permissions.read {
            return Err(StartError::ReadNotAllowed {
                slug: slug.to_owned(),
            });
        }
        let permissions = accepted_permissions(project, &grant, accepted)?;
        let changes = Changes::from_permissions(&permissions);
        let data_sources = data_sources
            .load()
            .map_err(StartError::DataSources)?
            .into_iter()
            .filter(|data_source| data_source.project == Some(project.id))
            .map(|data_source| accepted.at_accepted_safety(data_source))
            .filter(|data_source| is_served(slug, data_source))
            .map(|data_source| {
                // Opening SQLite files read-only is stronger than the `query_only` each read
                // sets on a file opened to run changes too.
                if opens_writable(changes, &data_source) {
                    data_source
                } else {
                    dbrover_engine::read_only::connection_config(data_source)
                }
            })
            .collect();
        Ok(Self {
            project: project.clone(),
            limits: Limits {
                max_rows: usize::try_from(permissions.max_rows.get()).unwrap_or(usize::MAX),
                statement_timeout: permissions.statement_timeout.duration(),
            },
            changes,
            schemas: permissions.schemas.clone(),
            data_sources,
            reports: permissions.reports,
            activity: permissions.activity,
        })
    }

    /// The one check before an MCP client changes anything on `data_source`: a data source
    /// that is Read-only in DbRover refuses every change, as it does in the app; any other
    /// takes the project's permissions.
    ///
    /// A Careful data source takes them as they are. Careful asks a person before each
    /// change, and nobody is there to ask during an MCP call, so the project's permissions are
    /// what the user decided an assistant may do.
    ///
    /// # Errors
    ///
    /// [`ReadOnlyDataSource`], which says who can lift it, for a Read-only data source.
    pub(crate) fn changes_on(
        &self,
        data_source: &DataSource,
    ) -> Result<Changeable, ReadOnlyDataSource> {
        match data_source.safety {
            SafetyLevel::ReadOnly => Err(ReadOnlyDataSource {
                name: data_source.name.clone(),
            }),
            SafetyLevel::Normal | SafetyLevel::Careful => Ok(Changeable {
                changes: self.changes,
            }),
        }
    }

    /// Whether `data_source`'s connection is opened to run changes too, rather than in the
    /// engine's read-only mode.
    pub(crate) fn opens_writable(&self, data_source: &DataSource) -> bool {
        opens_writable(self.changes, data_source)
    }

    pub fn slug(&self) -> &str {
        self.project.slug.as_str()
    }

    /// The data source a tool call names: by name, or by id when two share a name.
    pub fn data_source(&self, name_or_id: &str) -> Option<&DataSource> {
        self.data_sources
            .iter()
            .find(|data_source| data_source.name == name_or_id)
            .or_else(|| {
                self.data_sources
                    .iter()
                    .find(|data_source| data_source.id.to_string() == name_or_id)
            })
    }
}

/// What `project` allows of what it grants, warning of what it doesn't.
fn accepted_permissions(
    project: &Project,
    grant: &McpGrant,
    accepted: &SettingsCheck,
) -> Result<McpPermissions, StartError> {
    let held = accepted.accepted_mcp_grant(project.id, grant);
    if !held.enabled || !held.permissions.read {
        return Err(StartError::NotAccepted {
            slug: project.slug.to_string(),
        });
    }
    let beyond = grant.beyond(&held);
    if !beyond.is_empty() {
        tracing::warn!(
            project = %project.slug,
            "projects.toml also allows {}, which nobody has agreed to on this computer; to allow \
             it, right-click the project in DbRover, choose Project settings…, then Allow",
            beyond.join(", ")
        );
    }
    Ok(held.permissions)
}

/// A Read-only data source is opened in the engine's read-only mode whatever the project
/// allows, so the database refuses a change too, as the app's consoles of it do.
fn opens_writable(changes: Changes, data_source: &DataSource) -> bool {
    data_source.safety != SafetyLevel::ReadOnly
        && changes.open_writable(data_source.config.driver())
}

/// A data source is served only where the database refuses what the check can't see, such as
/// a function that writes: in the engine's read-only mode, or through an MCP login.
fn is_served(slug: &str, data_source: &DataSource) -> bool {
    let serving = McpServing::of(data_source);
    if let Some(reason) = serving.reason(data_source.config.driver()) {
        tracing::warn!(project = slug, data_source = %data_source.name, "not served: {reason}");
    }
    serving == McpServing::Served
}

#[cfg(test)]
mod tests {
    use dbrover_core::{
        ConnectionConfig, DataSourceId, McpLogin, ProjectId, ServerConfig, SqlServerConfig,
        SqliteConfig, TlsMode,
    };
    use dbrover_store::{AcceptedSettings, AcceptedSettingsFile, ProjectSlug, Projects};

    use super::*;

    struct Files {
        _dir: tempfile::TempDir,
        projects: ProjectFile,
        data_sources: DataSourceFile,
    }

    fn files(projects: Vec<Project>, data_sources: &[DataSource]) -> Files {
        let dir = tempfile::tempdir().unwrap();
        let project_file = ProjectFile::new(dir.path().join("projects.toml"));
        project_file
            .save(&Projects {
                projects,
                ..Projects::default()
            })
            .unwrap();
        let data_source_file = DataSourceFile::new(dir.path().join("data_sources.toml"));
        data_source_file.save(data_sources).unwrap();
        Files {
            _dir: dir,
            projects: project_file,
            data_sources: data_source_file,
        }
    }

    /// Loaded on a computer that has kept no record of what its user agreed to.
    fn load(files: &Files, slug: &str) -> Result<ServedProject, StartError> {
        let accepted = SettingsCheck::as_they_are();
        ServedProject::load(&files.projects, &files.data_sources, &accepted, slug)
    }

    fn project(name: &str, mcp_enabled: bool) -> Project {
        let mut project = Project::new(
            ProjectId::generate(),
            name.to_owned(),
            ProjectSlug::from_name(name),
        );
        project.mcp_enabled = mcp_enabled;
        project
    }

    fn sqlite(name: &str, project: Option<ProjectId>) -> DataSource {
        DataSource {
            id: DataSourceId::generate(),
            name: name.to_owned(),
            color: None,
            safety: dbrover_core::SafetyLevel::Normal,
            project,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Sqlite(SqliteConfig {
                path: format!("/data/{name}.db").into(),
                read_only: false,
            }),
        }
    }

    fn sql_server(name: &str, project: Option<ProjectId>) -> DataSource {
        DataSource {
            name: name.to_owned(),
            config: ConnectionConfig::SqlServer(SqlServerConfig {
                server: ServerConfig {
                    host: "erp.internal".to_owned(),
                    port: SqlServerConfig::DEFAULT_PORT.into(),
                    database: "erp".to_owned(),
                    user: "reader".to_owned(),
                    tls: TlsMode::default(),
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
            }),
            ..sqlite(name, project)
        }
    }

    #[test]
    fn serves_only_the_projects_own_data_sources_with_a_read_only_mode() {
        let shop = project("Shop", true);
        let other = project("Other", true);
        let files = files(
            vec![shop.clone(), other.clone()],
            &[
                sqlite("orders", Some(shop.id)),
                sqlite("elsewhere", Some(other.id)),
                sqlite("loose", None),
                sql_server("erp", Some(shop.id)),
            ],
        );

        let served = load(&files, "shop").unwrap();

        assert_eq!(served.data_sources.len(), 1);
        let orders = served.data_source("orders").unwrap();
        assert!(matches!(
            &orders.config,
            ConnectionConfig::Sqlite(SqliteConfig {
                read_only: true,
                ..
            })
        ));
        assert_eq!(served.data_source(&orders.id.to_string()), Some(orders));
        assert!(served.data_source("elsewhere").is_none());
        assert!(
            served.data_source("erp").is_none(),
            "SQL Server has no read-only mode, and erp has no MCP login"
        );
        assert_eq!(served.limits.max_rows, 500);
        assert_eq!(served.limits.statement_timeout, Duration::from_secs(30));
    }

    #[tokio::test]
    async fn serves_no_more_than_the_user_agreed_to() {
        let mut shop = project("Shop", true);
        let mut orders = with_safety("orders", shop.id, SafetyLevel::ReadOnly);
        let record =
            AcceptedSettingsFile::new(tempfile::tempdir().unwrap().path().join("accepted.toml"));
        let mut accepted = AcceptedSettings::of(std::slice::from_ref(&orders));
        accepted.tighten_mcp(&Projects {
            projects: vec![shop.clone()],
            ..Projects::default()
        });
        record.save(&accepted).unwrap();
        let accepted = SettingsCheck::load(&record).await;

        shop.mcp.write = Some(true);
        orders.safety = SafetyLevel::Normal;
        let pulled = project("Pulled", true);
        let files = files(vec![shop, pulled], &[orders]);
        let load =
            |slug| ServedProject::load(&files.projects, &files.data_sources, &accepted, slug);

        let served = load("shop").unwrap();
        assert!(!served.changes.any());
        assert_eq!(served.data_sources[0].safety, SafetyLevel::ReadOnly);
        assert!(matches!(
            load("pulled"),
            Err(StartError::NotAccepted { slug }) if slug == "pulled"
        ));
    }

    #[test]
    fn serves_an_engine_without_a_read_only_mode_only_through_an_mcp_login() {
        let shop = project("Shop", true);
        let guarded = DataSource {
            mcp_login: Some(McpLogin {
                user: "assistant".to_owned(),
            }),
            ..sql_server("guarded", Some(shop.id))
        };
        let files = files(
            vec![shop],
            &[guarded.clone(), sql_server("unguarded", guarded.project)],
        );

        let served = load(&files, "shop").unwrap();

        assert_eq!(served.data_source("guarded"), Some(&guarded));
        assert!(served.data_source("unguarded").is_none());
    }

    fn with_safety(name: &str, project: ProjectId, safety: SafetyLevel) -> DataSource {
        DataSource {
            safety,
            ..sqlite(name, Some(project))
        }
    }

    /// A project that allows every change, over one SQLite file of each safety level.
    fn every_change_on_each_level() -> ServedProject {
        let mut shop = project("Shop", true);
        shop.mcp.write = Some(true);
        shop.mcp.schema = Some(true);
        shop.mcp.admin = Some(true);
        let data_sources = SafetyLevel::ALL
            .map(|safety| with_safety(&safety.display_name().to_lowercase(), shop.id, safety));
        let files = files(vec![shop], &data_sources);
        load(&files, "shop").unwrap()
    }

    #[test]
    fn a_read_only_data_source_refuses_changes_whatever_the_project_allows() {
        let served = every_change_on_each_level();
        let permissions = [Permission::Write, Permission::Schema, Permission::Admin];

        for (name, changeable) in [("normal", true), ("careful", true), ("read-only", false)] {
            let data_source = served.data_source(name).unwrap();
            let changes = served.changes_on(data_source);
            assert_eq!(changes.is_ok(), changeable, "{name}");
            for permission in permissions {
                assert_eq!(
                    changes.as_ref().is_ok_and(|leave| leave.allows(permission)),
                    changeable,
                    "{name}: {}",
                    permission.name()
                );
            }
            assert_eq!(served.opens_writable(data_source), changeable, "{name}");
            assert!(
                matches!(
                    &data_source.config,
                    ConnectionConfig::Sqlite(SqliteConfig { read_only, .. })
                        if *read_only != changeable
                ),
                "{name} is opened read-only exactly when it can't be changed"
            );
        }
    }

    #[test]
    fn says_which_data_source_is_read_only_and_who_can_change_that() {
        let served = every_change_on_each_level();

        let refusal = served
            .changes_on(served.data_source("read-only").unwrap())
            .unwrap_err()
            .to_string();

        for part in [
            "\u{201c}read-only\u{201d}",
            "Read-only in DbRover",
            "whatever this project's permissions allow",
            "reading it still works",
            "Only a person using DbRover can change that",
            "Safety",
        ] {
            assert!(refusal.contains(part), "{part:?} in {refusal}");
        }
    }

    #[test]
    fn a_read_only_data_source_of_a_project_that_only_reads_is_read_only_too() {
        let shop = project("Shop", true);
        let files = files(
            vec![shop.clone()],
            &[with_safety("archive", shop.id, SafetyLevel::ReadOnly)],
        );

        let served = load(&files, "shop").unwrap();

        let archive = served.data_source("archive").unwrap();
        assert!(served.changes_on(archive).is_err());
        assert!(!served.opens_writable(archive));
    }

    #[test]
    fn refuses_unknown_disabled_and_unreadable_projects() {
        let mut closed = project("Closed", true);
        closed.mcp.read = Some(false);
        let files = files(vec![project("Hidden", false), closed], &[]);

        let start = |slug| load(&files, slug);

        assert!(matches!(
            start("nope"),
            Err(StartError::UnknownProject { known, .. }) if known == ["hidden", "closed"]
        ));
        assert!(matches!(
            start("hidden"),
            Err(StartError::NotEnabled { .. })
        ));
        assert!(matches!(
            start("closed"),
            Err(StartError::ReadNotAllowed { .. })
        ));
    }
}
