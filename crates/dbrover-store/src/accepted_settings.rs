//! `accepted_settings.toml`: each data source's settings as this computer's user last accepted
//! them, by saving them in DbRover or by saying yes when connecting. Settings that differ, since
//! `data_sources.toml` came from someone else's change, ask before anything is sent. See
//! `docs/persistence.md`.
//!
//! It lives in the data folder, beside `trusted_commands.toml` and for the same reason: a
//! settings folder synced or copied from elsewhere must not bring its own acceptance along.

use std::path::{Path, PathBuf};
use std::{fs, io};

use dbrover_core::{ConnectionConfig, DataSource, DataSourceId};
use serde::{Deserialize, Serialize};

use crate::atomic::write_atomically;

const HEADER: &str = "\
# Each data source's settings as you last accepted them on this computer. DbRover asks before
# connecting when data_sources.toml leads somewhere else.
# DbRover writes this file; remove an entry to be asked again.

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

/// The settings accepted on this computer, by data source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcceptedSettings(Vec<Accepted>);

impl AcceptedSettings {
    /// Every one of `data_sources` as it stands.
    pub fn of(data_sources: &[DataSource]) -> Self {
        Self(
            data_sources
                .iter()
                .map(|data_source| Accepted {
                    id: data_source.id,
                    config: data_source.config.clone(),
                })
                .collect(),
        )
    }

    pub fn get(&self, id: DataSourceId) -> Option<&ConnectionConfig> {
        self.0
            .iter()
            .find(|accepted| accepted.id == id)
            .map(|accepted| &accepted.config)
    }

    /// Accepts `config` for the data source, in place of what was accepted before.
    pub fn accept(&mut self, id: DataSourceId, config: ConnectionConfig) {
        self.forget(id);
        self.0.push(Accepted { id, config });
    }

    pub fn forget(&mut self, id: DataSourceId) {
        self.0.retain(|accepted| accepted.id != id);
    }
}

#[derive(Serialize, Deserialize)]
struct FileContents {
    #[serde(default, rename = "data_source")]
    data_sources: Vec<Accepted>,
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
        let file: FileContents =
            toml::from_str(&text).map_err(|source| AcceptedSettingsError::Parse {
                path: self.path.clone(),
                source,
            })?;
        Ok(Some(AcceptedSettings(file.data_sources)))
    }

    /// Replaces the file, atomically, creating its folder.
    ///
    /// # Errors
    ///
    /// [`AcceptedSettingsError`] if the file can't be written.
    pub fn save(&self, settings: &AcceptedSettings) -> Result<(), AcceptedSettingsError> {
        let file = FileContents {
            data_sources: settings.0.clone(),
        };
        let text = toml::to_string(&file).map_err(AcceptedSettingsError::Serialize)?;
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
