//! Whether a data source's settings may be used as they stand. `data_sources.toml` can change
//! outside DbRover (a `git pull`, a synced folder, an import), and a saved password follows its
//! data source's id, so settings that lead somewhere the user hasn't agreed to stop a connection
//! before anything is sent. What was agreed to is in `accepted_settings.toml`, on this computer
//! alone. See `docs/persistence.md`.

use std::fmt;

use dbrover_core::{ConnectionConfig, DataSource, DataSourceId, describe_error};
use dbrover_store::{AcceptedSettings, AcceptedSettingsFile};
use tokio::sync::watch;

use crate::open::OpenError;

/// Settings the user has to see before DbRover connects with them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsToReview {
    /// The data source's settings now, which saying yes accepts.
    pub config: ConnectionConfig,
    /// The settings accepted before; `None` for a data source new to this computer.
    pub accepted: Option<ConnectionConfig>,
}

impl std::error::Error for SettingsToReview {}

/// The app asks when it sees this; `dbrover mcp`, `dbrover report run` and the other front ends
/// that can't say where to.
impl fmt::Display for SettingsToReview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.accepted {
            Some(_) => {
                "the data source's settings changed since you last accepted them on this \
                 computer; connecting to it in the DbRover app shows what changed"
            }
            None => {
                "the data source is new on this computer, and connecting would send it a saved \
                 password, a cloud account's token or an environment variable's value; \
                 connecting to it in the DbRover app asks"
            }
        })
    }
}

/// Which settings may be used to connect. Watched rather than copied, since sessions connect
/// from their own tasks and what is accepted grows while DbRover runs.
#[derive(Clone)]
pub struct SettingsCheck(watch::Receiver<Option<AcceptedSettings>>);

impl SettingsCheck {
    /// The record in `file`, as it is now, for front ends that don't ask the user themselves.
    ///
    /// Without a file every data source's settings are used as they are: the app starts the
    /// record with what it finds, and a machine that has only ever run `dbrover report run`,
    /// such as a CI runner, has nobody to ask.
    pub async fn load(file: &AcceptedSettingsFile) -> Self {
        let (_, record) = watch::channel(load(file).await);
        Self(record)
    }

    /// Uses any settings as they are: for the data source dialog's connection test, which uses
    /// the settings the dialog shows.
    pub fn as_they_are() -> Self {
        let (_, record) = watch::channel(None);
        Self(record)
    }

    /// What `data_source`'s settings may be used for.
    ///
    /// # Errors
    ///
    /// [`SettingsToReview`] when they lead somewhere else than what was accepted, or when the
    /// data source is new here and sends an environment variable's value, or a cloud account's
    /// token to a server that isn't its provider's.
    pub(crate) fn standing<'a>(
        &self,
        data_source: &'a DataSource,
    ) -> Result<Standing<'a>, OpenError> {
        let config = &data_source.config;
        let record = self.0.borrow();
        let (Some(record), Some(destination)) = (record.as_ref(), config.destination()) else {
            return Ok(Standing::Accepted);
        };
        match record.get(data_source.id) {
            Some(accepted) => {
                let before = accepted.destination();
                if destination.changes_since(before.as_ref()).is_empty() {
                    return Ok(Standing::Accepted);
                }
                Err(needs_review(config, Some(accepted)))
            }
            None if destination.variables().is_empty() && !config.sends_token_elsewhere() => {
                Ok(Standing::New(config))
            }
            None => Err(needs_review(config, None)),
        }
    }
}

/// How far a data source's settings may be used.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Standing<'a> {
    /// The user accepted them.
    Accepted,
    /// Nobody has accepted these settings, since the data source is new to this computer. They
    /// may be connected with, but not sent a secret DbRover already holds.
    New(&'a ConnectionConfig),
}

impl Standing<'_> {
    /// Whether a secret the user hasn't just typed for this data source may be sent.
    ///
    /// # Errors
    ///
    /// [`SettingsToReview`] when the settings are new to this computer.
    pub(crate) fn may_send_secret(self) -> Result<(), OpenError> {
        match self {
            Self::Accepted => Ok(()),
            Self::New(config) => Err(needs_review(config, None)),
        }
    }
}

fn needs_review(config: &ConnectionConfig, accepted: Option<&ConnectionConfig>) -> OpenError {
    OpenError::SettingsNotAccepted(Box::new(SettingsToReview {
        config: config.clone(),
        accepted: accepted.cloned(),
    }))
}

/// The settings the user accepted, which the engine adds to and every session watches.
pub(crate) struct AcceptedRecord {
    file: AcceptedSettingsFile,
    /// `None` until the record is started, on a computer that has none.
    settings: watch::Sender<Option<AcceptedSettings>>,
}

impl AcceptedRecord {
    pub(crate) async fn load(file: AcceptedSettingsFile) -> Self {
        let (settings, _) = watch::channel(load(&file).await);
        Self { file, settings }
    }

    pub(crate) fn check(&self) -> SettingsCheck {
        SettingsCheck(self.settings.subscribe())
    }

    /// Starts the record with `data_sources` as they stand, if this computer has none yet: the
    /// user has been connecting with them, so upgrading asks about nothing.
    pub(crate) async fn start(&self, data_sources: &[DataSource]) {
        if self.settings.borrow().is_some() {
            return;
        }
        tracing::info!(
            "keeping the settings of {} data sources as accepted on this computer",
            data_sources.len()
        );
        self.settings
            .send_replace(Some(AcceptedSettings::of(data_sources)));
        self.save().await;
    }

    /// Accepts `config` for the data source: the user saved it, or said yes to it.
    pub(crate) async fn accept(&self, id: DataSourceId, config: ConnectionConfig) {
        self.change(|settings| {
            if settings.get(id) == Some(&config) {
                return false;
            }
            settings.accept(id, config);
            true
        })
        .await;
    }

    /// Accepts `config` for a data source new to this computer, whose prompt showed where it
    /// leads and got a password, or a yes to its password command, in answer. Settings accepted
    /// before are left alone: that prompt doesn't show how they changed.
    pub(crate) async fn accept_if_new(&self, id: DataSourceId, config: ConnectionConfig) {
        self.change(|settings| {
            let new = settings.get(id).is_none();
            if new {
                settings.accept(id, config);
            }
            new
        })
        .await;
    }

    /// Forgets a data source the user deleted, whose secrets go with it.
    pub(crate) async fn forget(&self, id: DataSourceId) {
        self.change(|settings| {
            let known = settings.get(id).is_some();
            settings.forget(id);
            known
        })
        .await;
    }

    /// Applies `change`, which says whether it changed anything, and saves the record if so.
    async fn change(&self, change: impl FnOnce(&mut AcceptedSettings) -> bool) {
        let changed = self
            .settings
            .send_if_modified(|settings| settings.as_mut().is_some_and(change));
        if changed {
            self.save().await;
        }
    }

    /// What can't be saved is still accepted until DbRover quits.
    async fn save(&self) {
        let Some(settings) = self.settings.borrow().clone() else {
            return;
        };
        let file = self.file.clone();
        match tokio::task::spawn_blocking(move || file.save(&settings)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::error!("{}", describe_error(&error)),
            Err(error) => tracing::error!("could not save the accepted settings: {error}"),
        }
    }
}

/// A file that can't be read accepts nothing, so every data source that sends a secret asks.
async fn load(file: &AcceptedSettingsFile) -> Option<AcceptedSettings> {
    let task_file = file.clone();
    let error = match tokio::task::spawn_blocking(move || task_file.load()).await {
        Ok(Ok(settings)) => return settings,
        Ok(Err(error)) => describe_error(&error),
        Err(error) => describe_error(&error),
    };
    tracing::error!("{error}; data sources ask before they are sent a password");
    Some(AcceptedSettings::default())
}

#[cfg(test)]
mod tests {
    use dbrover_core::{PostgresConfig, SafetyLevel, ServerConfig, SqliteConfig, TlsMode};

    use super::*;

    fn data_source(config: ConnectionConfig) -> DataSource {
        DataSource {
            id: DataSourceId::generate(),
            name: "shop".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config,
        }
    }

    fn postgres(host: &str, database: &str) -> ConnectionConfig {
        ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: host.to_owned(),
                port: 5432.into(),
                database: database.to_owned(),
                user: "ada".to_owned(),
                tls: TlsMode::Require,
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        })
    }

    /// What was accepted before, for settings that need the user; `Ok` with whether a saved
    /// secret may be sent for the others.
    fn outcome(
        check: &SettingsCheck,
        data_source: &DataSource,
    ) -> Result<bool, Box<Option<ConnectionConfig>>> {
        match check.standing(data_source) {
            Ok(standing) => Ok(standing.may_send_secret().is_ok()),
            Err(OpenError::SettingsNotAccepted(review)) => {
                assert_eq!(review.config, data_source.config);
                Err(Box::new(review.accepted))
            }
            Err(other) => panic!("{other:?}"),
        }
    }

    fn record(dir: &tempfile::TempDir) -> AcceptedSettingsFile {
        AcceptedSettingsFile::new(dir.path().join("accepted_settings.toml"))
    }

    #[tokio::test]
    async fn starts_with_the_settings_as_they_are_then_asks_about_what_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(&dir);
        let shop = data_source(postgres("db.example.com", "shop"));
        let accepted = AcceptedRecord::load(file.clone()).await;
        let check = accepted.check();
        accepted.start(std::slice::from_ref(&shop)).await;
        assert_eq!(outcome(&check, &shop), Ok(true));

        let moved = DataSource {
            config: postgres("other.example.com", "shop"),
            ..shop.clone()
        };
        assert_eq!(
            outcome(&check, &moved),
            Err(Box::new(Some(shop.config.clone())))
        );
        let other_database = DataSource {
            config: postgres("db.example.com", "archive"),
            ..shop.clone()
        };
        assert_eq!(outcome(&check, &other_database), Ok(true));

        accepted.start(std::slice::from_ref(&moved)).await;
        assert_eq!(
            outcome(&check, &moved),
            Err(Box::new(Some(shop.config.clone()))),
            "a record is started once"
        );
        accepted.accept(moved.id, moved.config.clone()).await;
        assert_eq!(outcome(&check, &moved), Ok(true));
        let reloaded = SettingsCheck::load(&file).await;
        assert_eq!(outcome(&reloaded, &moved), Ok(true));
        assert_eq!(
            outcome(&reloaded, &shop),
            Err(Box::new(Some(moved.config.clone())))
        );
    }

    #[tokio::test]
    async fn a_new_data_source_connects_but_is_sent_no_saved_secret_or_variable() {
        let dir = tempfile::tempdir().unwrap();
        let accepted = AcceptedRecord::load(record(&dir)).await;
        accepted.start(&[]).await;
        let check = accepted.check();
        let plain = data_source(postgres("db.example.com", "shop"));
        let with_variable = data_source(postgres("db.example.com", "${TOKEN}"));
        let file = data_source(ConnectionConfig::Sqlite(SqliteConfig {
            path: "${HOME}/shop.db".into(),
            read_only: false,
        }));

        assert_eq!(outcome(&check, &plain), Ok(false));
        assert_eq!(outcome(&check, &with_variable), Err(Box::new(None)));
        assert_eq!(outcome(&check, &file), Ok(true), "a file is sent nothing");
    }

    #[tokio::test]
    async fn an_answered_prompt_accepts_a_new_data_source_but_no_change_to_a_known_one() {
        let dir = tempfile::tempdir().unwrap();
        let accepted = AcceptedRecord::load(record(&dir)).await;
        accepted.start(&[]).await;
        let check = accepted.check();
        let shop = data_source(postgres("db.example.com", "shop"));
        accepted.accept_if_new(shop.id, shop.config.clone()).await;
        assert_eq!(outcome(&check, &shop), Ok(true));

        let moved = DataSource {
            config: postgres("other.example.com", "shop"),
            ..shop.clone()
        };
        accepted.accept_if_new(moved.id, moved.config.clone()).await;
        assert_eq!(
            outcome(&check, &moved),
            Err(Box::new(Some(shop.config.clone())))
        );

        accepted.forget(shop.id).await;
        assert_eq!(outcome(&check, &shop), Ok(false), "new again");
    }

    #[tokio::test]
    async fn without_a_record_settings_are_used_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let shop = data_source(postgres("db.example.com", "${TOKEN}"));
        let checks = [
            SettingsCheck::load(&record(&dir)).await,
            SettingsCheck::as_they_are(),
        ];
        for check in checks {
            assert_eq!(outcome(&check, &shop), Ok(true));
        }
    }

    #[tokio::test]
    async fn a_record_that_cant_be_read_accepts_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(&dir);
        std::fs::write(file.path(), "[[data_source]]\nid = 3\n").unwrap();
        let shop = data_source(postgres("db.example.com", "shop"));
        let accepted = AcceptedRecord::load(file).await;
        accepted.start(std::slice::from_ref(&shop)).await;
        assert_eq!(outcome(&accepted.check(), &shop), Ok(false));
    }
}
