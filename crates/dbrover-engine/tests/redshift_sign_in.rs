//! Redshift signed in with AWS IAM (C7b, `docs/cloud-data.md`): Redshift's credentials API is
//! the replay server of `dbrover-cloud`, which hands out a user named as Redshift names them
//! (`IAM:…`) and that user's password on the PostgreSQL test server. No AWS account is used,
//! and no AWS file of the machine's is read: the sign-in's keys are made up. The PostgreSQL
//! test skips unless `DBROVER_TEST_POSTGRES_URL` is set.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{MemorySecrets, TestEngine, closing_server, postgres_test_server};
use dbrover_cloud::replay::Replay;
use dbrover_core::{
    AwsSignInKind, CloudSignIn, ConnectionConfig, DataSource, DataSourceId, PostgresConfig,
    RedshiftSignIn, RedshiftTarget, ServerConfig, TlsMode,
};
use dbrover_engine::{Command, Event, PasswordUpdate, SessionState};

/// The user Redshift's answer names, created on the test server with [`PASSWORD`].
const IAM_USER: &str = "IAM:dbrover_redshift";
const PASSWORD: &str = "Redshift-handed-out-1";

fn data_source(server: ServerConfig) -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: "redshift".to_owned(),
        color: None,
        safety: dbrover_core::SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config: ConnectionConfig::Postgres(PostgresConfig {
            server,
            stop_after: None,
        }),
    }
}

/// An AWS IAM sign-in asking `target` on the replay server, with made-up keys.
fn sign_in(replay: &Replay, target: Option<RedshiftTarget>) -> CloudSignIn {
    CloudSignIn::Aws {
        profile: String::new(),
        region: "eu-west-1".to_owned(),
        redshift: Some(RedshiftSignIn {
            target,
            endpoint: replay.endpoint.clone(),
            credentials: AwsSignInKind::LocalEmulator,
            ..RedshiftSignIn::default()
        }),
    }
}

/// `GetClusterCredentialsWithIAM` for the cluster `examplecluster`, answered `times` times.
fn exchanges(times: usize) -> String {
    let exchange = serde_json::json!({
        "operation": "GetClusterCredentialsWithIAM",
        "request": { "ClusterIdentifier": "examplecluster", "DbName": "dbrover" },
        "xml": format!(
            "<GetClusterCredentialsWithIAMResponse xmlns=\"http://redshift.amazonaws.com/doc/2012-12-01/\">\
             <GetClusterCredentialsWithIAMResult><DbUser>{IAM_USER}</DbUser>\
             <DbPassword>{PASSWORD}</DbPassword><Expiration>2026-11-29T12:15:00Z</Expiration>\
             </GetClusterCredentialsWithIAMResult></GetClusterCredentialsWithIAMResponse>"
        ),
    });
    serde_json::json!({ "exchanges": vec![exchange; times] }).to_string()
}

fn start(dir: &Path, data_source: &DataSource) -> TestEngine {
    let mut engine = TestEngine::start(
        &dir.join("data_sources.toml"),
        Arc::new(MemorySecrets::default()),
    );
    engine.expect_started(vec![]);
    engine.send(Command::SaveDataSource {
        data_source: data_source.clone(),
        password: PasswordUpdate::Keep,
        ssh_secret: PasswordUpdate::Keep,
    });
    engine.expect(Event::DataSourceSaved(data_source.clone()));
    engine
}

fn connect(engine: &mut TestEngine, id: DataSourceId) -> SessionState {
    engine.send(Command::Connect(id));
    assert_eq!(engine.expect_session(id), SessionState::Connecting);
    engine.expect_session(id)
}

/// Creates [`IAM_USER`] on the test server, as Redshift has it for an IAM identity.
fn create_iam_user(runtime: &tokio::runtime::Runtime) {
    let url = std::env::var("DBROVER_TEST_POSTGRES_URL").unwrap();
    runtime.block_on(async {
        let (client, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        client
            .batch_execute(&format!(
                "DROP ROLE IF EXISTS \"{IAM_USER}\"; \
                 CREATE ROLE \"{IAM_USER}\" LOGIN PASSWORD '{PASSWORD}'"
            ))
            .await
            .unwrap();
    });
}

/// C7b's exit: a data source naming its cluster signs in with the user and password Redshift
/// hands out, never its own user, and asks again on its next connection. Nothing is asked of
/// the keychain.
#[test]
fn signs_in_as_the_user_redshift_names_and_asks_on_every_connection() {
    let Some(server) = postgres_test_server() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    create_iam_user(&runtime);
    let replay = runtime.block_on(Replay::start(&exchanges(2)));
    let dir = tempfile::tempdir().unwrap();
    let cluster = RedshiftTarget::Cluster("examplecluster".to_owned());
    let data_source = data_source(ServerConfig {
        user: "not-a-user-here".to_owned(),
        cloud_sign_in: Some(sign_in(&replay, Some(cluster))),
        ..server.config.server
    });
    let id = data_source.id;
    let mut engine = start(dir.path(), &data_source);

    for connection in 1..=2 {
        let state = connect(&mut engine, id);
        assert!(
            matches!(state, SessionState::Connected(_)),
            "connection {connection}: {state:?}"
        );
        engine.send(Command::Disconnect(id));
        assert_eq!(engine.expect_session(id), SessionState::Disconnected);
    }
    replay.finish();
    engine.shut_down();
}

#[test]
fn a_host_that_names_no_cluster_says_to_name_one() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let replay = runtime.block_on(Replay::start(r#"{"exchanges": []}"#));
    let dir = tempfile::tempdir().unwrap();
    let data_source = data_source(ServerConfig {
        host: "127.0.0.1".to_owned(),
        port: closing_server().into(),
        database: "dev".to_owned(),
        user: "analyst".to_owned(),
        tls: TlsMode::Disable,
        ssh: None,
        password_command: None,
        cloud_sign_in: Some(sign_in(&replay, None)),
    });
    let mut engine = start(dir.path(), &data_source);

    let message = match connect(&mut engine, data_source.id) {
        SessionState::Failed(message) => message,
        other => panic!("expected a failure, got {other:?}"),
    };
    assert!(
        message.contains("doesn't name a Redshift cluster or workgroup")
            && message.contains("name the cluster"),
        "{message}"
    );
    replay.finish();
    engine.shut_down();
}
