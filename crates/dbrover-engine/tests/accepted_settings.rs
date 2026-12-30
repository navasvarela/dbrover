//! Data sources whose settings lead somewhere the user hasn't accepted on this computer: a file
//! another program changed, an import, a new entry. A server that writes down what it is sent
//! stands in for the address they lead to.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{MemorySecrets, TestEngine};
use dbrover_core::{
    BigQueryConfig, ConnectionConfig, DataSource, DataSourceId, DdlRules, DuckDbConfig,
    DuckDbDatabase, GcsBucket, GoogleCloudSignIn, ObjectStorage, Password, PasswordCommand,
    PostgresConfig, RedisConfig, SafetyLevel, ServerConfig, TlsMode, describe_error,
};
use dbrover_engine::{
    Command, Event, PasswordCommands, PasswordKept, PasswordNeeded, PasswordUpdate, ProcessRunner,
    SessionState, SettingsCheck, SettingsToReview, SourceAccess, Tunnels, open_data_source,
    open_data_source_for_mcp,
};
use dbrover_report::{SourceExplainer, SourceOpener};
use dbrover_store::{
    AcceptedSettings, AcceptedSettingsFile, DataSourceFile, ImportPlan, Secret, SecretStore,
    TrustedCommand, TrustedCommands, TrustedCommandsFile,
};

const SAVED: &str = "the-saved-password";

/// Long enough for a client on this machine to send its first message, on a busy CI runner too.
const FIRST_MESSAGE: Duration = Duration::from_secs(5);

/// A server that keeps the first message of each connection, then hangs up.
struct StandIn {
    port: u16,
    received: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&received);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                stream.set_read_timeout(Some(FIRST_MESSAGE)).unwrap();
                let mut message = vec![0; 16 * 1024];
                let length = stream.read(&mut message).unwrap_or(0);
                let text = String::from_utf8_lossy(&message[..length]).into_owned();
                kept.lock().unwrap().push(text);
            }
        });
        Self { port, received }
    }

    fn was_sent(&self, text: &str) -> bool {
        self.received
            .lock()
            .unwrap()
            .iter()
            .any(|message| message.contains(text))
    }

    fn was_reached(&self) -> bool {
        !self.received.lock().unwrap().is_empty()
    }
}

fn server(port: u16, user: &str) -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_owned(),
        port: port.into(),
        database: "0".to_owned(),
        user: user.to_owned(),
        tls: TlsMode::Disable,
        ssh: None,
        password_command: None,
        cloud_sign_in: None,
    }
}

/// Redis, whose client sends the password first, before the server has said anything.
fn redis(server: ServerConfig) -> ConnectionConfig {
    ConnectionConfig::Redis(RedisConfig {
        server,
        separator: ":".to_owned(),
    })
}

fn data_source(config: ConnectionConfig) -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: "cache".to_owned(),
        color: None,
        safety: SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config,
    }
}

fn leading_to(data_source: &DataSource, port: u16) -> DataSource {
    DataSource {
        config: redis(server(port, "ada")),
        ..data_source.clone()
    }
}

/// A data source on a port nothing listens on.
fn elsewhere() -> DataSource {
    data_source(redis(server(1, "ada")))
}

fn secrets_for(id: DataSourceId) -> Arc<MemorySecrets> {
    let secrets = Arc::new(MemorySecrets::default());
    secrets
        .set(id, Secret::Database, &Password::new(SAVED))
        .unwrap();
    secrets
}

fn settings_file(dir: &Path) -> DataSourceFile {
    DataSourceFile::new(dir.join("data_sources.toml"))
}

/// An engine that has these data sources and has started its record with them.
fn start(dir: &Path, data_sources: &[DataSource], secrets: Arc<MemorySecrets>) -> TestEngine {
    settings_file(dir).save(data_sources).unwrap();
    let mut engine = TestEngine::start(&dir.join("data_sources.toml"), secrets);
    engine.expect_started(data_sources.to_vec());
    engine
}

/// Another program, `git pull` say, leaves the file with only `pulled`.
fn pull(engine: &mut TestEngine, dir: &Path, pulled: &DataSource) {
    settings_file(dir)
        .save(std::slice::from_ref(pulled))
        .unwrap();
    engine.send(Command::LookForOutsideChanges);
    engine.expect(Event::DataSourceSaved(pulled.clone()));
}

fn connect(engine: &mut TestEngine, id: DataSourceId) -> String {
    engine.send(Command::Connect(id));
    assert_eq!(engine.expect_session(id), SessionState::Connecting);
    match engine.expect_session(id) {
        SessionState::Failed(error) => error,
        other => panic!("the stand-in never lets anyone in, got {other:?}"),
    }
}

/// Connects, and expects to be asked about `now`'s settings.
fn expect_review(engine: &mut TestEngine, now: &DataSource, accepted: Option<&DataSource>) {
    let error = connect(engine, now.id);
    let why = match accepted {
        Some(_) => "the data source's settings changed since you last accepted them",
        None => "the data source is new on this computer",
    };
    assert!(error.starts_with(why), "{error}");
    engine.expect(Event::SettingsNotAccepted {
        data_source: now.id,
        review: Box::new(SettingsToReview {
            config: now.config.clone(),
            accepted: accepted.map(|accepted| accepted.config.clone()),
        }),
    });
}

fn accept(engine: &mut TestEngine, data_source: &DataSource) {
    engine.send(Command::AcceptSettings {
        data_source: data_source.id,
        config: Box::new(data_source.config.clone()),
    });
    engine.expect(Event::SettingsAccepted(data_source.id));
}

#[test]
fn a_changed_address_gets_the_saved_password_only_once_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let before = elsewhere();
    let secrets = secrets_for(before.id);
    let mut engine = start(
        dir.path(),
        std::slice::from_ref(&before),
        Arc::clone(&secrets),
    );
    let stand_in = StandIn::start();
    let pulled = leading_to(&before, stand_in.port);
    pull(&mut engine, dir.path(), &pulled);

    expect_review(&mut engine, &pulled, Some(&before));
    assert!(!stand_in.was_reached());

    accept(&mut engine, &pulled);
    connect(&mut engine, pulled.id);
    assert!(stand_in.was_sent(SAVED));
    engine.shut_down();

    let mut restarted = TestEngine::start(&dir.path().join("data_sources.toml"), secrets);
    restarted.expect_started(vec![pulled.clone()]);
    let error = connect(&mut restarted, pulled.id);
    assert!(
        !error.contains("accepted"),
        "accepted for good, not until DbRover quits: {error}"
    );
    restarted.shut_down();
}

#[test]
fn a_change_made_while_dbrover_was_closed_is_noticed_too() {
    let dir = tempfile::tempdir().unwrap();
    let before = elsewhere();
    let secrets = secrets_for(before.id);
    start(
        dir.path(),
        std::slice::from_ref(&before),
        Arc::clone(&secrets),
    )
    .shut_down();
    let stand_in = StandIn::start();
    let pulled = leading_to(&before, stand_in.port);

    let mut engine = start(dir.path(), std::slice::from_ref(&pulled), secrets);

    expect_review(&mut engine, &pulled, Some(&before));
    assert!(!stand_in.was_reached());
    engine.shut_down();
}

#[test]
fn saving_in_the_dialog_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let before = elsewhere();
    let mut engine = start(
        dir.path(),
        std::slice::from_ref(&before),
        secrets_for(before.id),
    );
    let stand_in = StandIn::start();
    let edited = leading_to(&before, stand_in.port);
    engine.send(Command::SaveDataSource {
        data_source: edited.clone(),
        password: PasswordUpdate::Keep,
        ssh_secret: PasswordUpdate::Keep,
    });
    engine.expect(Event::DataSourceSaved(edited.clone()));

    connect(&mut engine, edited.id);

    assert!(stand_in.was_sent(SAVED));
    engine.shut_down();
}

#[test]
fn saving_ddl_rules_accepts_nothing_else_and_keeps_what_was_pulled() {
    let dir = tempfile::tempdir().unwrap();
    let before = elsewhere();
    let mut engine = start(
        dir.path(),
        std::slice::from_ref(&before),
        secrets_for(before.id),
    );
    let stand_in = StandIn::start();
    let pulled = leading_to(&before, stand_in.port);
    pull(&mut engine, dir.path(), &pulled);

    engine.send(Command::SaveDdlRules {
        data_source: pulled.id,
        rules: Box::new(DdlRules::default()),
    });
    engine.expect(Event::DataSourceSaved(pulled.clone()));

    expect_review(&mut engine, &pulled, Some(&before));
    assert!(!stand_in.was_reached());
    engine.shut_down();
}

#[test]
fn an_environment_variables_value_is_sent_only_once_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path(), &[], Arc::default());
    let stand_in = StandIn::start();
    // PostgreSQL's client names its user before the server asks for anything. PATH stands for a
    // variable with a secret in it: every machine has one.
    let pulled = data_source(ConnectionConfig::Postgres(PostgresConfig {
        server: server(stand_in.port, "${PATH}"),
        stop_after: None,
    }));
    pull(&mut engine, dir.path(), &pulled);

    expect_review(&mut engine, &pulled, None);
    assert!(!stand_in.was_reached());

    accept(&mut engine, &pulled);
    let error = connect(&mut engine, pulled.id);
    assert!(error.starts_with("a password is needed"), "{error}");
    engine.expect(Event::PasswordNeeded {
        data_source: pulled.id,
        secret: Secret::Database,
        reason: PasswordNeeded::NoneSaved,
    });
    engine.shut_down();
}

#[test]
fn a_new_data_source_asks_only_if_a_password_is_already_saved_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let stand_in = StandIn::start();
    let with_password = leading_to(&elsewhere(), stand_in.port);
    let without = DataSource {
        id: DataSourceId::generate(),
        ..with_password.clone()
    };
    let mut engine = start(dir.path(), &[], secrets_for(with_password.id));
    engine.send(Command::ApplyImport(ImportPlan {
        projects: Vec::new(),
        data_sources: vec![with_password.clone(), without.clone()],
    }));
    engine.expect(Event::DataSourceSaved(with_password.clone()));
    engine.expect(Event::DataSourceSaved(without.clone()));
    engine.expect(Event::ImportApplied(Ok(())));

    expect_review(&mut engine, &with_password, None);
    let error = connect(&mut engine, without.id);
    assert!(error.starts_with("a password is needed"), "{error}");
    assert!(!stand_in.was_reached());
    engine.shut_down();
}

/// The credentials file isn't there, so a connection that gets as far as signing in stops at it,
/// before anything is sent.
#[test]
fn a_new_data_source_asks_before_a_cloud_accounts_token_leaves_its_provider() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("reader.json");
    let bigquery = |endpoint: &str| {
        data_source(ConnectionConfig::BigQuery(BigQueryConfig {
            project: "shop".to_owned(),
            endpoint: endpoint.to_owned(),
            sign_in: GoogleCloudSignIn::CredentialsFile {
                credentials_file: missing.clone(),
            },
            ..BigQueryConfig::default()
        }))
    };
    let googles = bigquery("https://bigquery.googleapis.com");
    let elsewhere = bigquery("https://bigquery.invalid");
    let mut engine = start(dir.path(), &[], Arc::default());
    engine.send(Command::ApplyImport(ImportPlan {
        projects: Vec::new(),
        data_sources: vec![googles.clone(), elsewhere.clone()],
    }));
    engine.expect(Event::DataSourceSaved(googles.clone()));
    engine.expect(Event::DataSourceSaved(elsewhere.clone()));
    engine.expect(Event::ImportApplied(Ok(())));

    let error = connect(&mut engine, googles.id);
    assert!(error.contains("reader.json"), "{error}");
    expect_review(&mut engine, &elsewhere, None);
    accept(&mut engine, &elsewhere);
    let error = connect(&mut engine, elsewhere.id);
    assert!(error.contains("reader.json"), "{error}");
    engine.shut_down();
}

#[test]
fn a_password_typed_for_a_new_data_source_accepts_where_it_leads() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path(), &[], Arc::default());
    let stand_in = StandIn::start();
    let new = leading_to(&elsewhere(), stand_in.port);
    pull(&mut engine, dir.path(), &new);
    connect(&mut engine, new.id);
    engine.expect(Event::PasswordNeeded {
        data_source: new.id,
        secret: Secret::Database,
        reason: PasswordNeeded::NoneSaved,
    });

    engine.send(Command::ProvidePassword {
        data_source: new.id,
        shown: Box::new(new.config.clone()),
        secret: Secret::Database,
        password: Password::new("typed"),
        save: false,
    });
    engine.expect(Event::PasswordProvided {
        data_source: new.id,
        secret: Secret::Database,
        kept: PasswordKept::ForThisSession,
    });
    connect(&mut engine, new.id);
    assert!(stand_in.was_sent("typed"));

    let other = StandIn::start();
    let pulled = leading_to(&new, other.port);
    pull(&mut engine, dir.path(), &pulled);
    expect_review(&mut engine, &pulled, Some(&new));
    assert!(!other.was_reached());
    engine.shut_down();
}

#[test]
fn trusting_a_new_data_sources_password_command_accepts_where_it_leads() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path(), &[], Arc::default());
    let command = PasswordCommand::parse(&["a-program-that-is-not-there".to_owned()]).unwrap();
    let new = data_source(redis(ServerConfig {
        password_command: Some(command.clone()),
        ..server(1, "ada")
    }));
    pull(&mut engine, dir.path(), &new);
    connect(&mut engine, new.id);
    engine.expect(Event::PasswordCommandUntrusted {
        data_source: new.id,
        command: command.clone(),
    });
    engine.send(Command::TrustPasswordCommand {
        data_source: new.id,
        shown: Box::new(new.config.clone()),
        command: command.clone(),
    });
    let Event::TrustedCommandsLoaded(_) = engine.next_event() else {
        panic!("expected the command to be trusted");
    };

    let stand_in = StandIn::start();
    let pulled = DataSource {
        config: redis(ServerConfig {
            password_command: Some(command),
            ..server(stand_in.port, "ada")
        }),
        ..new.clone()
    };
    pull(&mut engine, dir.path(), &pulled);
    expect_review(&mut engine, &pulled, Some(&new));
    assert!(!stand_in.was_reached());
    engine.shut_down();
}

/// What a front end without the app reads, once the app has accepted `data_sources`.
async fn recorded(dir: &Path, data_sources: &[DataSource]) -> SettingsCheck {
    let record = AcceptedSettingsFile::new(dir.join("accepted_settings.toml"));
    record.save(&AcceptedSettings::of(data_sources)).unwrap();
    SettingsCheck::load(&record).await
}

/// `dbrover mcp`, `dbrover report run` and `dbrover schema`, which connect without the app.
#[tokio::test]
async fn front_ends_that_cant_ask_refuse_and_say_where_to_go() {
    let dir = tempfile::tempdir().unwrap();
    let before = elsewhere();
    let secrets = secrets_for(before.id);
    secrets
        .set(before.id, Secret::McpLogin, &Password::new(SAVED))
        .unwrap();
    let secrets: Arc<dyn SecretStore> = secrets;
    let tunnels = Tunnels::new(dir.path().join("known_hosts"));
    let commands = PasswordCommands::new(TrustedCommands::default(), Arc::new(ProcessRunner));
    let settings = recorded(dir.path(), std::slice::from_ref(&before)).await;
    let access = SourceAccess {
        secrets: &secrets,
        tunnels: &tunnels,
        commands: &commands,
        settings: &settings,
    };
    let stand_in = StandIn::start();
    let pulled = leading_to(&before, stand_in.port);
    let as_mcp_login = DataSource {
        mcp_login: Some(dbrover_core::McpLogin {
            user: "assistant".to_owned(),
        }),
        ..pulled.clone()
    };
    let new_with_mcp_login = DataSource {
        id: DataSourceId::generate(),
        ..as_mcp_login.clone()
    };
    secrets
        .set(
            new_with_mcp_login.id,
            Secret::McpLogin,
            &Password::new(SAVED),
        )
        .unwrap();

    let refused = [
        open_data_source(&pulled, access).await.err(),
        open_data_source_for_mcp(&pulled, access).await.err(),
        open_data_source_for_mcp(&as_mcp_login, access).await.err(),
        open_data_source_for_mcp(&new_with_mcp_login, access)
            .await
            .err(),
    ];
    for error in refused {
        let error = describe_error(&error.unwrap());
        assert!(
            error.contains("connecting to it in the DbRover app"),
            "{error}"
        );
    }
    assert!(!stand_in.was_reached());

    let accepted = DataSource {
        mcp_login: as_mcp_login.mcp_login,
        ..before
    };
    let error = open_data_source_for_mcp(&accepted, access).await.err();
    let error = describe_error(&error.unwrap());
    assert!(
        error.contains("could not connect"),
        "the MCP login's name is no change to the data source: {error}"
    );
}

/// A report reads a lake's bucket with DuckDB, without opening its data source.
#[tokio::test]
async fn a_reports_bucket_is_refused_whatever_it_signs_in_with() {
    let dir = tempfile::tempdir().unwrap();
    let bucket = |endpoint: &str| {
        ConnectionConfig::DuckDb(DuckDbConfig {
            storage: Some(ObjectStorage::Gcs(GcsBucket {
                bucket: "shop".to_owned(),
                endpoint: endpoint.to_owned(),
                sign_in: GoogleCloudSignIn::Google,
            })),
            ..DuckDbConfig::new(DuckDbDatabase::InMemory)
        })
    };
    let before = data_source(bucket(""));
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecrets::default());
    let tunnels = Tunnels::new(dir.path().join("known_hosts"));
    let commands = PasswordCommands::new(TrustedCommands::default(), Arc::new(ProcessRunner));
    let settings = recorded(dir.path(), std::slice::from_ref(&before)).await;
    let access = SourceAccess {
        secrets: &secrets,
        tunnels: &tunnels,
        commands: &commands,
        settings: &settings,
    };
    let pulled = DataSource {
        config: bucket("https://storage.invalid"),
        ..before.clone()
    };

    for refused in [
        SourceOpener::password(&access, &pulled).await,
        SourceExplainer::password(&access, &pulled).await,
    ] {
        let error = refused.unwrap_err().message;
        assert!(
            error.starts_with("the data source's settings changed"),
            "{error}"
        );
    }
    assert!(
        SourceOpener::password(&access, &before)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        SourceExplainer::password(&access, &before)
            .await
            .unwrap()
            .is_none()
    );
}

/// A command trusted by hand, as the manual says to on a machine without the app.
#[tokio::test]
async fn a_command_trusted_by_hand_doesnt_accept_a_new_data_source() {
    let dir = tempfile::tempdir().unwrap();
    let stand_in = StandIn::start();
    let command = PasswordCommand::parse(&["echo".to_owned(), SAVED.to_owned()]).unwrap();
    let new = data_source(redis(ServerConfig {
        password_command: Some(command.clone()),
        ..server(stand_in.port, "ada")
    }));
    let mut trusted = TrustedCommands::default();
    trusted.trust(TrustedCommand::password(new.id, &command));
    let trust = TrustedCommandsFile::new(dir.path().join("trusted_commands.toml"));
    trust.save(&trusted).unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecrets::default());
    let tunnels = Tunnels::new(dir.path().join("known_hosts"));
    let commands = PasswordCommands::load(&trust, Arc::new(ProcessRunner)).await;
    let settings = recorded(dir.path(), &[]).await;
    let access = SourceAccess {
        secrets: &secrets,
        tunnels: &tunnels,
        commands: &commands,
        settings: &settings,
    };

    let error = open_data_source(&new, access).await.err().unwrap();
    // Windows has no `echo` program, only a shell's; there the command fails first.
    if cfg!(unix) {
        let error = describe_error(&error);
        assert!(
            error.starts_with("the data source is new on this computer"),
            "{error}"
        );
    }
    assert!(!stand_in.was_reached());
}
