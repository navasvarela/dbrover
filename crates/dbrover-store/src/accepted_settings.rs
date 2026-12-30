//! `accepted_settings.toml`: each data source's settings as this computer's user last accepted
//! them, by saving them in DbRover or by saying yes when connecting. Settings that differ, since
//! `data_sources.toml` came from someone else's change, ask before anything is sent. See
//! `docs/persistence.md`.
//!
//! It also holds how strict the user left each safety level and each project's MCP permissions.
//! The files can make those stricter by themselves, and looser only once the user agrees.
//!
//! It lives in the data folder, beside `trusted_commands.toml` and for the same reason: a
//! settings folder synced or copied from elsewhere must not bring its own acceptance along.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use dbrover_core::{ConnectionConfig, DataSource, DataSourceId, ProjectId, SafetyLevel};
use serde::{Deserialize, Serialize};

use crate::atomic::write_atomically;
use crate::mcp_grant::McpGrant;
use crate::projects::{McpPermissions, Projects};

const HEADER: &str = "\
# Each data source's settings as you last accepted them on this computer. DbRover asks before
# connecting when data_sources.toml leads somewhere else, and keeps the safety levels and MCP
# permissions here when data_sources.toml or projects.toml has looser ones.
# DbRover writes this file; remove a data source's entry to be asked again.

";

/// The accepted settings are kept whole, in `data_sources.toml`'s own format, rather than as the
/// parts that are compared: comparing another part in a later version then doesn't ask about
/// every data source again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Accepted {
    id: DataSourceId,
    #[serde(flatten)]
    config: ConnectionConfig,
}

/// The settings accepted on this computer, by data source and by project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedSettings {
    #[serde(default, rename = "data_source")]
    data_sources: Vec<Accepted>,
    /// The strictest level each data source has had since the user last chose one. A data source
    /// that isn't here has only been Normal, the least strict.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    safety: BTreeMap<DataSourceId, SafetyLevel>,
    /// What the user lets MCP clients do. `None` until it is started with the projects as they
    /// are; from then on a project that isn't here is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mcp: Option<BTreeMap<ProjectId, McpGrant>>,
}

impl AcceptedSettings {
    /// Nothing accepted, not even the projects as they are.
    pub fn nothing() -> Self {
        Self {
            mcp: Some(BTreeMap::new()),
            ..Self::default()
        }
    }

    /// Every one of `data_sources` as it stands.
    pub fn of(data_sources: &[DataSource]) -> Self {
        let mut settings = Self {
            data_sources: data_sources
                .iter()
                .map(|data_source| Accepted {
                    id: data_source.id,
                    config: data_source.config.clone(),
                })
                .collect(),
            ..Self::default()
        };
        settings.tighten_safety(data_sources);
        settings
    }

    pub fn get(&self, id: DataSourceId) -> Option<&ConnectionConfig> {
        self.data_sources
            .iter()
            .find(|accepted| accepted.id == id)
            .map(|accepted| &accepted.config)
    }

    /// Accepts `config` for the data source, in place of what was accepted before.
    pub fn accept(&mut self, id: DataSourceId, config: ConnectionConfig) {
        self.data_sources.retain(|accepted| accepted.id != id);
        self.data_sources.push(Accepted { id, config });
    }

    pub fn forget(&mut self, id: DataSourceId) {
        self.data_sources.retain(|accepted| accepted.id != id);
        self.safety.remove(&id);
    }

    /// The level to use for a data source whose settings say `level`: the stricter of that and
    /// the one the user left it at.
    pub fn safety(&self, id: DataSourceId, level: SafetyLevel) -> SafetyLevel {
        self.safety.get(&id).copied().unwrap_or_default().max(level)
    }

    /// The user chose `level` for the data source, stricter or looser than before.
    pub fn choose_safety(&mut self, id: DataSourceId, level: SafetyLevel) {
        if level.is_normal() {
            self.safety.remove(&id);
        } else {
            self.safety.insert(id, level);
        }
    }

    /// Takes in the levels that are stricter than before, which need nobody's agreement.
    pub fn tighten_safety(&mut self, data_sources: &[DataSource]) {
        for data_source in data_sources {
            let level = self.safety(data_source.id, data_source.safety);
            self.choose_safety(data_source.id, level);
        }
    }

    /// What MCP clients may do in a project whose settings grant them `grant`: no more than the
    /// user let them.
    pub fn mcp_grant(&self, id: ProjectId, grant: &McpGrant) -> McpGrant {
        match &self.mcp {
            Some(accepted) => match accepted.get(&id) {
                Some(accepted) => grant.strictest(accepted),
                None => grant.strictest(&McpGrant::default()),
            },
            None => grant.clone(),
        }
    }

    /// The user let MCP clients do `grant` in the project, whatever they let them before.
    pub fn accept_mcp(&mut self, id: ProjectId, grant: McpGrant) {
        if let Some(accepted) = &mut self.mcp {
            accepted.insert(id, grant);
        }
    }

    /// The user gave `projects` other defaults. What else was waiting for them still is.
    pub fn accept_mcp_defaults(&mut self, projects: &Projects, defaults: &McpPermissions) {
        let Some(accepted) = &mut self.mcp else {
            return;
        };
        for project in &projects.projects {
            if let Some(accepted) = accepted.get_mut(&project.id) {
                let now = McpGrant {
                    enabled: project.mcp_enabled,
                    permissions: project.mcp.apply_to(defaults),
                };
                *accepted = accepted.with_change(&projects.mcp_grant(project), &now);
            }
        }
    }

    /// Takes in what `projects` allow less of than before, or, the first time, all they allow.
    pub fn tighten_mcp(&mut self, projects: &Projects) {
        let grants = projects
            .projects
            .iter()
            .map(|project| (project.id, projects.mcp_grant(project)));
        let Some(accepted) = &mut self.mcp else {
            self.mcp = Some(grants.collect());
            return;
        };
        for (id, grant) in grants {
            if let Some(accepted) = accepted.get_mut(&id) {
                *accepted = accepted.strictest(&grant);
            }
        }
    }

    pub fn forget_project(&mut self, id: ProjectId) {
        if let Some(mcp) = &mut self.mcp {
            mcp.remove(&id);
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AcceptedSettingsError {
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not a list of accepted settings", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("could not serialize the accepted settings")]
    Serialize(#[source] toml::ser::Error),
    #[error("could not write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Where the accepted settings are kept.
#[derive(Debug, Clone)]
pub struct AcceptedSettingsFile {
    path: PathBuf,
}

impl AcceptedSettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `None` if there is no file yet: this computer has kept no record so far, which isn't the
    /// same as having accepted nothing.
    ///
    /// # Errors
    ///
    /// [`AcceptedSettingsError`] if the file exists but can't be read or isn't in this format.
    pub fn load(&self) -> Result<Option<AcceptedSettings>, AcceptedSettingsError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(AcceptedSettingsError::Read {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let settings = toml::from_str(&text).map_err(|source| AcceptedSettingsError::Parse {
            path: self.path.clone(),
            source,
        })?;
        Ok(Some(settings))
    }

    /// Replaces the file, atomically, creating its folder.
    ///
    /// # Errors
    ///
    /// [`AcceptedSettingsError`] if the file can't be written.
    pub fn save(&self, settings: &AcceptedSettings) -> Result<(), AcceptedSettingsError> {
        let text = toml::to_string(settings).map_err(AcceptedSettingsError::Serialize)?;
        let failed = |source| AcceptedSettingsError::Write {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(failed)?;
        }
        write_atomically(&self.path, &format!("{HEADER}{text}")).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use dbrover_core::{PostgresConfig, ServerConfig, SshConfig, SshLogin, TlsMode};

    use super::*;
    use crate::projects::{McpOverrides, Project, ProjectSlug};

    fn postgres(host: &str) -> ConnectionConfig {
        ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: host.to_owned(),
                port: 5432.into(),
                database: "shop".to_owned(),
                user: "${PGUSER}".to_owned(),
                tls: TlsMode::VerifyFull {
                    ca_file: Some("/etc/ca.pem".into()),
                },
                ssh: Some(SshConfig {
                    host: "jump.example.com".to_owned(),
                    port: 22.into(),
                    user: "ops".to_owned(),
                    login: SshLogin::Agent,
                }),
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        })
    }

    #[test]
    fn keeps_what_was_accepted_last_for_each_data_source() {
        let dir = tempfile::tempdir().unwrap();
        let file = AcceptedSettingsFile::new(dir.path().join("data").join("accepted.toml"));
        let (shop, archive) = (DataSourceId::generate(), DataSourceId::generate());
        let mut settings = AcceptedSettings::default();
        settings.accept(shop, postgres("old.example.com"));
        settings.accept(archive, postgres("archive.example.com"));
        settings.accept(shop, postgres("new.example.com"));
        file.save(&settings).unwrap();

        let mut loaded = file.load().unwrap().unwrap();
        assert_eq!(loaded, settings);
        assert_eq!(loaded.get(shop), Some(&postgres("new.example.com")));

        loaded.forget(shop);
        assert_eq!(loaded.get(shop), None);
        assert_eq!(loaded.get(archive), Some(&postgres("archive.example.com")));
    }

    fn data_source(safety: SafetyLevel) -> DataSource {
        DataSource {
            id: DataSourceId::generate(),
            name: "shop".to_owned(),
            color: None,
            safety,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: postgres("db.example.com"),
        }
    }

    #[test]
    fn a_safety_level_loosens_only_when_the_user_chooses() {
        use SafetyLevel::{Careful, Normal, ReadOnly};
        let mut shop = data_source(Careful);
        let mut settings = AcceptedSettings::of(std::slice::from_ref(&shop));
        assert_eq!(settings.safety(shop.id, Normal), Careful);
        assert_eq!(settings.safety(shop.id, ReadOnly), ReadOnly);

        shop.safety = ReadOnly;
        settings.tighten_safety(std::slice::from_ref(&shop));
        shop.safety = Careful;
        settings.tighten_safety(std::slice::from_ref(&shop));
        assert_eq!(settings.safety(shop.id, Careful), ReadOnly);

        settings.choose_safety(shop.id, Normal);
        assert_eq!(settings.safety(shop.id, Normal), Normal);
        let unknown = DataSourceId::generate();
        assert_eq!(settings.safety(unknown, Normal), Normal);
    }

    fn projects(grants: &[(ProjectId, McpGrant)]) -> Projects {
        let project = |(id, grant): &(ProjectId, McpGrant)| Project {
            mcp_enabled: grant.enabled,
            mcp: McpOverrides {
                read: Some(grant.permissions.read),
                write: Some(grant.permissions.write),
                ..McpOverrides::default()
            },
            ..Project::new(*id, "Shop".to_owned(), ProjectSlug::from_name("shop"))
        };
        Projects {
            projects: grants.iter().map(project).collect(),
            ..Projects::default()
        }
    }

    fn grant(enabled: bool, write: bool) -> McpGrant {
        McpGrant {
            enabled,
            permissions: McpPermissions {
                write,
                ..McpPermissions::default()
            },
        }
    }

    #[test]
    fn a_projects_grant_loosens_only_when_the_user_agrees() {
        let (reads, writes) = (grant(true, false), grant(true, true));
        let shop = ProjectId::generate();
        let mut settings = AcceptedSettings::default();
        assert_eq!(settings.mcp_grant(shop, &writes), writes, "not started yet");
        settings.tighten_mcp(&projects(&[(shop, writes.clone())]));
        assert_eq!(settings.mcp_grant(shop, &writes), writes);

        settings.tighten_mcp(&projects(&[(shop, reads.clone())]));
        settings.tighten_mcp(&projects(&[(shop, writes.clone())]));
        assert_eq!(settings.mcp_grant(shop, &writes), reads);
        settings.accept_mcp(shop, writes.clone());
        assert_eq!(settings.mcp_grant(shop, &writes), writes);

        let pulled = ProjectId::generate();
        settings.tighten_mcp(&projects(&[
            (shop, writes.clone()),
            (pulled, reads.clone()),
        ]));
        assert!(!settings.mcp_grant(pulled, &reads).enabled);
        settings.forget_project(shop);
        assert!(!settings.mcp_grant(shop, &reads).enabled);
        assert!(!AcceptedSettings::nothing().mcp_grant(shop, &reads).enabled);
    }

    #[test]
    fn new_defaults_are_accepted_without_what_was_pulled() {
        let shop = ProjectId::generate();
        let mut settings = AcceptedSettings::default();
        settings.tighten_mcp(&projects(&[(shop, grant(true, false))]));
        let pulled = projects(&[(shop, grant(true, true))]);
        let defaults = McpPermissions {
            reports: true,
            ..McpPermissions::default()
        };
        settings.accept_mcp_defaults(&pulled, &defaults);

        let everything = McpGrant {
            enabled: true,
            permissions: McpPermissions {
                write: true,
                ..defaults.clone()
            },
        };
        let held = settings.mcp_grant(shop, &everything);
        assert_eq!(everything.beyond(&held), ["write"]);
    }

    #[test]
    fn keeps_levels_and_grants_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = AcceptedSettingsFile::new(dir.path().join("accepted.toml"));
        let shop = data_source(SafetyLevel::ReadOnly);
        let project = ProjectId::generate();
        let mut settings = AcceptedSettings::of(std::slice::from_ref(&shop));
        settings.tighten_mcp(&projects(&[(project, grant(true, false))]));
        file.save(&settings).unwrap();

        let loaded = file.load().unwrap().unwrap();
        assert_eq!(loaded, settings);
        assert_eq!(
            loaded.safety(shop.id, SafetyLevel::Normal),
            SafetyLevel::ReadOnly
        );
        assert_eq!(
            loaded.mcp_grant(project, &grant(true, true)),
            grant(true, false)
        );
    }

    #[test]
    fn no_file_is_not_the_same_as_nothing_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let file = AcceptedSettingsFile::new(dir.path().join("accepted.toml"));
        assert_eq!(file.load().unwrap(), None);

        file.save(&AcceptedSettings::default()).unwrap();
        assert_eq!(file.load().unwrap(), Some(AcceptedSettings::default()));
    }

    #[test]
    fn says_which_file_it_cant_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accepted.toml");
        fs::write(&path, "[[data_source]]\nid = 3\n").unwrap();
        let error = AcceptedSettingsFile::new(&path).load().unwrap_err();
        assert!(
            error
                .to_string()
                .ends_with("is not a list of accepted settings"),
            "{error}"
        );
    }
}
