//! What importing a file would change, entry by entry, and the changes the user's choices
//! make of it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use dbrover_core::{
    ConnectionConfig, DataSource, DataSourceId, DuckDbDatabase, GcsBucket, GoogleCloudSignIn,
    ObjectStorage, ProjectId, SnowflakeSignIn, SshLogin, TlsMode, Variables, expand_path,
};

use super::Incoming;
use super::settings::{self, ImportedSetting, Settings};
use crate::projects::{Project, Projects};

/// How an entry in the file compares with what this machine has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryStatus {
    New,
    Unchanged,
    Differs(Vec<Difference>),
}

impl EntryStatus {
    /// Importing again changes nothing; anything new or changed is imported.
    pub fn default_choice(&self) -> ImportChoice {
        match self {
            Self::New | Self::Differs(_) => ImportChoice::Import,
            Self::Unchanged => ImportChoice::Skip,
        }
    }

    /// What the user may choose. A copy of a new entry would be the entry itself.
    pub fn choices(&self) -> &'static [ImportChoice] {
        match self {
            Self::New => &[ImportChoice::Import, ImportChoice::Skip],
            Self::Unchanged | Self::Differs(_) => {
                &[ImportChoice::Import, ImportChoice::Skip, ImportChoice::Copy]
            }
        }
    }
}

/// A setting whose value in the file isn't this machine's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub setting: &'static str,
    pub current: String,
    pub incoming: String,
}

/// What to do with one entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportChoice {
    /// Add it, or update this machine's entry with the same id to match the file.
    Import,
    Skip,
    /// Add it under a new id, leaving this machine's entry as it is.
    Copy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectImport {
    pub incoming: Project,
    /// This machine's project with the same id, or else the same slug.
    pub local: Option<Project>,
    pub status: EntryStatus,
    /// Everything the file says of it.
    pub settings: Vec<ImportedSetting>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSourceImport {
    /// As it would be imported: in this machine's project when the file's project matches
    /// one.
    pub incoming: DataSource,
    /// This machine's data source with the same id.
    pub local: Option<DataSource>,
    pub status: EntryStatus,
    /// Everything the file says of it.
    pub settings: Vec<ImportedSetting>,
    /// Files it names that this machine doesn't have.
    pub missing: Vec<MissingPath>,
    /// The project id the file gives, to follow the user's choice for that project.
    project_in_file: Option<ProjectId>,
}

/// A file a data source names that can't be found here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingPath {
    pub setting: &'static str,
    pub path: PathBuf,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    pub file: PathBuf,
    pub projects: Vec<ProjectImport>,
    pub data_sources: Vec<DataSourceImport>,
    /// This machine's projects when the preview was made, so copies get unused slugs.
    local_projects: Projects,
}

/// One choice per entry, in the preview's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportChoices {
    pub projects: Vec<ImportChoice>,
    pub data_sources: Vec<ImportChoice>,
}

/// What to write: projects and data sources to add, or to replace those with the same id.
/// Projects go first, so every data source's project exists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportPlan {
    pub projects: Vec<Project>,
    pub data_sources: Vec<DataSource>,
}

impl ImportPlan {
    pub fn is_empty(&self) -> bool {
        self.projects.is_empty() && self.data_sources.is_empty()
    }
}

impl ImportPreview {
    /// Compares `incoming` with this machine's data sources and projects. Paths are checked
    /// on disk, after resolving their placeholders from `variables`.
    pub fn new(
        incoming: Incoming,
        local_data_sources: &[DataSource],
        local_projects: &Projects,
        variables: &dyn Variables,
    ) -> Self {
        let projects: Vec<ProjectImport> = incoming
            .projects
            .into_iter()
            .map(|project| ProjectImport::new(project, local_projects))
            .collect();
        let names = ProjectNames::new(local_projects, &projects);
        let data_sources = incoming
            .data_sources
            .into_iter()
            .map(|data_source| {
                let project = default_project(data_source.project, &projects, local_projects);
                DataSourceImport::new(data_source, project, local_data_sources, &names, variables)
            })
            .collect();
        Self {
            file: incoming.file,
            projects,
            data_sources,
            local_projects: local_projects.clone(),
        }
    }

    pub fn default_choices(&self) -> ImportChoices {
        ImportChoices {
            projects: self
                .projects
                .iter()
                .map(|entry| entry.status.default_choice())
                .collect(),
            data_sources: self
                .data_sources
                .iter()
                .map(|entry| entry.status.default_choice())
                .collect(),
        }
    }

    /// The changes `choices` make. An entry without a choice is skipped.
    pub fn plan(&self, choices: &ImportChoices) -> ImportPlan {
        let mut plan = ImportPlan::default();
        let projects = self.plan_projects(&choices.projects, &mut plan);
        for (entry, choice) in self.data_sources.iter().zip(&choices.data_sources) {
            let project = entry.project_in_file.and_then(|id| {
                projects
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| self.local_projects.get(id).map(|local| local.id))
            });
            match choice {
                ImportChoice::Skip => {}
                ImportChoice::Import => {
                    let data_source = DataSource {
                        project,
                        ..entry.incoming.clone()
                    };
                    if entry.local.as_ref() != Some(&data_source) {
                        plan.data_sources.push(data_source);
                    }
                }
                ImportChoice::Copy => plan.data_sources.push(DataSource {
                    id: DataSourceId::generate(),
                    name: format!("{} (copy)", entry.incoming.name),
                    project,
                    ..entry.incoming.clone()
                }),
            }
        }
        plan
    }

    /// Adds the projects `choices` import to `plan`, and returns where each project of the
    /// file ends up: this machine's id for it, or `None` when it isn't imported at all.
    ///
    /// Copies are made last, so their slugs avoid the slugs of new projects imported as they
    /// are, wherever those come in the file.
    fn plan_projects(
        &self,
        choices: &[ImportChoice],
        plan: &mut ImportPlan,
    ) -> HashMap<ProjectId, Option<ProjectId>> {
        let mut taken = self.local_projects.clone();
        let mut targets = HashMap::new();
        let entries: Vec<_> = self.projects.iter().zip(choices.iter().copied()).collect();
        for (entry, choice) in &entries {
            let target = match (choice, &entry.local) {
                (ImportChoice::Copy, _) => continue,
                (ImportChoice::Skip, local) => local.as_ref().map(|local| local.id),
                (ImportChoice::Import, Some(local)) => {
                    let updated = Project {
                        id: local.id,
                        slug: local.slug.clone(),
                        ..entry.incoming.clone()
                    };
                    if &updated != local {
                        plan.projects.push(updated);
                    }
                    Some(local.id)
                }
                (ImportChoice::Import, None) => {
                    taken.projects.push(entry.incoming.clone());
                    plan.projects.push(entry.incoming.clone());
                    Some(entry.incoming.id)
                }
            };
            targets.insert(entry.incoming.id, target);
        }
        for (entry, _) in entries
            .iter()
            .filter(|(_, choice)| *choice == ImportChoice::Copy)
        {
            let copy = Project {
                id: ProjectId::generate(),
                slug: taken.unused_slug(&entry.incoming.name),
                ..entry.incoming.clone()
            };
            taken.projects.push(copy.clone());
            plan.projects.push(copy.clone());
            targets.insert(entry.incoming.id, Some(copy.id));
        }
        targets
    }
}

impl ProjectImport {
    fn new(incoming: Project, local_projects: &Projects) -> Self {
        let local = local_projects
            .get(incoming.id)
            .or_else(|| local_projects.by_slug(incoming.slug.as_str()))
            .cloned();
        let settings = settings::of_project(&incoming);
        let differences = local
            .as_ref()
            .map(|local| compare(&settings::of_project(local), &settings));
        let status = match differences {
            None => EntryStatus::New,
            Some(differences) if differences.is_empty() => EntryStatus::Unchanged,
            Some(differences) => EntryStatus::Differs(differences),
        };
        Self {
            incoming,
            local,
            status,
            settings: settings.into_vec(),
        }
    }
}

impl DataSourceImport {
    fn new(
        data_source: DataSource,
        project: Option<ProjectId>,
        local_data_sources: &[DataSource],
        names: &ProjectNames,
        variables: &dyn Variables,
    ) -> Self {
        let project_in_file = data_source.project;
        let incoming = DataSource {
            project,
            ..data_source
        };
        let local = local_data_sources
            .iter()
            .find(|local| local.id == incoming.id)
            .cloned();
        let settings = names.settings_of(&incoming);
        let status = match &local {
            None => EntryStatus::New,
            Some(local) if *local == incoming => EntryStatus::Unchanged,
            Some(local) => EntryStatus::Differs(differences(&names.settings_of(local), &settings)),
        };
        let missing = missing_paths(&incoming.config, variables);
        Self {
            incoming,
            local,
            status,
            settings: settings.into_vec(),
            missing,
            project_in_file,
        }
    }
}

/// Where a data source's project goes if every project gets its default choice: into this
/// machine's matching project, or in as it is.
fn default_project(
    project: Option<ProjectId>,
    projects: &[ProjectImport],
    local_projects: &Projects,
) -> Option<ProjectId> {
    let id = project?;
    match projects.iter().find(|entry| entry.incoming.id == id) {
        Some(entry) => Some(entry.local.as_ref().map_or(id, |local| local.id)),
        None => local_projects.get(id).map(|local| local.id),
    }
}

/// Project names by id, from this machine and the file, to show which project a data source
/// is in.
struct ProjectNames(HashMap<ProjectId, String>);

impl ProjectNames {
    fn new(local: &Projects, incoming: &[ProjectImport]) -> Self {
        let incoming = incoming
            .iter()
            .map(|entry| (entry.incoming.id, entry.incoming.name.clone()));
        let local = local
            .projects
            .iter()
            .map(|project| (project.id, project.name.clone()));
        // Local names last, so they win for a project both have.
        Self(incoming.chain(local).collect())
    }

    fn settings_of(&self, data_source: &DataSource) -> Settings {
        let project = data_source
            .project
            .map(|id| self.0.get(&id).cloned().unwrap_or_else(|| id.to_string()));
        settings::of_data_source(data_source, project.as_deref())
    }
}

/// What differs between two data sources that aren't equal. Never nothing: importing would change
/// this computer's, so where the two read alike, such as in two projects of one name, that is
/// said.
fn differences(current: &Settings, incoming: &Settings) -> Vec<Difference> {
    let mut differences = compare(current, incoming);
    if differences.is_empty() {
        differences.push(Difference {
            setting: "Other settings",
            current: "this computer's".to_owned(),
            incoming: "the file's".to_owned(),
        });
    }
    differences
}

/// The settings of an entry here that the file has otherwise.
fn compare(current: &Settings, incoming: &Settings) -> Vec<Difference> {
    const NOT_THERE: &str = "—";
    let mut names: Vec<&'static str> = Vec::new();
    for name in incoming.names().chain(current.names()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
        .into_iter()
        .map(|setting| Difference {
            setting,
            current: current.value(setting).unwrap_or(NOT_THERE).to_owned(),
            incoming: incoming.value(setting).unwrap_or(NOT_THERE).to_owned(),
        })
        .filter(|difference| difference.current != difference.incoming)
        .collect()
}

/// The files a data source names, by setting.
fn paths(config: &ConnectionConfig) -> Vec<(&'static str, &Path)> {
    let server = match config {
        ConnectionConfig::Sqlite(config) => return vec![("File", &config.path)],
        ConnectionConfig::DynamoDb(_)
        | ConnectionConfig::Athena(_)
        | ConnectionConfig::Databricks(_) => return Vec::new(),
        ConnectionConfig::Snowflake(config) => {
            return match &config.sign_in {
                SnowflakeSignIn::KeyPair { private_key_file } => {
                    vec![("Private key file", private_key_file.as_path())]
                }
                SnowflakeSignIn::ProgrammaticAccessToken | SnowflakeSignIn::OAuth => Vec::new(),
            };
        }
        ConnectionConfig::BigQuery(config) => {
            return match &config.sign_in {
                GoogleCloudSignIn::CredentialsFile { credentials_file } => {
                    vec![("Credentials file", credentials_file.as_path())]
                }
                GoogleCloudSignIn::Google | GoogleCloudSignIn::Anonymous => Vec::new(),
            };
        }
        ConnectionConfig::DuckDb(config) => {
            let file = match &config.database {
                DuckDbDatabase::File { path, .. } => Some(("File", path.as_path())),
                DuckDbDatabase::InMemory | DuckDbDatabase::MotherDuck { .. } => None,
            };
            let key_file = match &config.storage {
                Some(ObjectStorage::Gcs(GcsBucket {
                    sign_in: GoogleCloudSignIn::CredentialsFile { credentials_file },
                    ..
                })) => Some(("Credentials file", credentials_file.as_path())),
                _ => None,
            };
            return file.into_iter().chain(key_file).collect();
        }
        ConnectionConfig::Postgres(config) => &config.server,
        ConnectionConfig::Mysql(config) => &config.server,
        ConnectionConfig::SqlServer(config) => &config.server,
        ConnectionConfig::ClickHouse(config) => &config.server,
        ConnectionConfig::Redis(config) => &config.server,
        ConnectionConfig::Mongo(config) => &config.server,
        ConnectionConfig::Elasticsearch(config) => &config.server,
        ConnectionConfig::Cassandra(config) => &config.server,
        ConnectionConfig::Trino(config) => &config.server,
    };
    let ca_file = match &server.tls {
        TlsMode::VerifyFull {
            ca_file: Some(ca_file),
        } => Some(("CA file", ca_file.as_path())),
        _ => None,
    };
    let key_file = match server.ssh.as_ref().map(|ssh| &ssh.login) {
        Some(SshLogin::KeyFile { key_file }) => Some(("SSH key file", key_file.as_path())),
        _ => None,
    };
    ca_file.into_iter().chain(key_file).collect()
}

fn missing_paths(config: &ConnectionConfig, variables: &dyn Variables) -> Vec<MissingPath> {
    paths(config)
        .into_iter()
        .filter_map(|(setting, path)| {
            let problem = match expand_path(path, variables) {
                Err(error) => error.to_string(),
                Ok(resolved) if !resolved.exists() => "not found on this machine".to_owned(),
                Ok(_) => return None,
            };
            Some(MissingPath {
                setting,
                path: path.to_owned(),
                problem,
            })
        })
        .collect()
}
