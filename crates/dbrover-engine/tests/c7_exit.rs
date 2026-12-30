//! C7's exit (`docs/cloud-data.md`, C7 — Amazon Redshift, signed in with AWS): one test that
//! goes through the whole of C7 without an AWS account. A Redshift data source signs in with
//! AWS IAM and no password (C7b), describes a table with its sort key (C7c), lists a
//! materialized view and a procedure (C7d), has a statement past its time limit stopped (C7e),
//! and a second one runs a console through the Data API (C7f).
//!
//! Redshift's credentials API is `dbrover-cloud`'s replay server, which hands out the password
//! of a user named as Redshift names them (`IAM:…`) on the PostgreSQL test server. That user's
//! search path puts views imitating Redshift's system views first, `version()` among them, so
//! the network path takes the server for Redshift. The Data API is the stand-in of
//! `dbrover-driver-redshift`, which runs each statement on the same views. Runs where
//! `DBROVER_TEST_POSTGRES_URL` is set, and skips otherwise.
//!
//! `live_redshift`, ignored, tries the same against Redshift itself when
//! `DBROVER_TEST_REDSHIFT_LIVE` names a sign-in (see its comment); CI never sets it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use common::{MemorySecrets, postgres_test_server};
use dbrover_cloud::replay::Replay;
use dbrover_core::{
    AwsSignInKind, CatalogPath, CloudSignIn, Connection, ConnectionConfig, DataSource,
    DataSourceId, FolderKind, ManagedService, NodeKind, PostgresConfig, RedshiftRoute,
    RedshiftSignIn, RedshiftTarget, SafetyLevel, ServerConfig, TimeLimit, TlsMode, describe_error,
};
use dbrover_driver_redshift::stand_in::DataApiOnPostgres;
use dbrover_engine::{
    PasswordCommands, ProcessRunner, SettingsCheck, SourceAccess, Tunnels, open_data_source,
};
use dbrover_store::{SecretStore, TrustedCommands};

const IAM_USER: &str = "IAM:dbrover_c7_exit";
const PASSWORD: &str = "C7-exit-handed-out-1";
const SALES: &str = "dbrover_redshift_sales";

fn data_source(config: PostgresConfig) -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: "redshift".to_owned(),
        color: None,
        safety: SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config: ConnectionConfig::Postgres(config),
    }
}

async fn open(data_source: &DataSource) -> Box<dyn Connection> {
    let folder = tempfile::tempdir().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecrets::default());
    open_data_source(
        data_source,
        SourceAccess {
            secrets: &secrets,
            tunnels: &Tunnels::new(folder.path().join("known_hosts")),
            commands: &PasswordCommands::new(TrustedCommands::default(), Arc::new(ProcessRunner)),
            settings: &SettingsCheck::as_they_are(),
        },
    )
    .await
    .unwrap_or_else(|error| panic!("{}", describe_error(&error)))
}

/// The stand-in views, a `version()` that says Redshift beside them, and [`IAM_USER`], whose
/// search path finds them first.
async fn make_the_stand_in(url: &str) -> tokio_postgres::Client {
    let (client, connection) = tokio_postgres::connect(url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(dbrover_driver_postgres::redshift::STAND_IN_SQL)
        .await
        .unwrap();
    client
        .batch_execute(&format!(
            "CREATE FUNCTION dbrover_redshift_stand_in.version() RETURNS text LANGUAGE sql AS \
                 $$SELECT 'PostgreSQL 8.0.2 on i686-pc-linux-gnu, compiled by GCC gcc (GCC) \
                 3.4.2 20041017 (Red Hat 3.4.2-6.fc3), Redshift 1.0.77467'::text$$; \
             DROP ROLE IF EXISTS \"{IAM_USER}\"; \
             CREATE ROLE \"{IAM_USER}\" LOGIN PASSWORD '{PASSWORD}'; \
             GRANT USAGE ON SCHEMA dbrover_redshift_stand_in, {SALES} TO \"{IAM_USER}\"; \
             GRANT SELECT ON ALL TABLES IN SCHEMA dbrover_redshift_stand_in, {SALES} \
                 TO \"{IAM_USER}\"; \
             ALTER ROLE \"{IAM_USER}\" SET search_path \
                 TO dbrover_redshift_stand_in, pg_catalog, public"
        ))
        .await
        .unwrap();
    client
}

/// `GetClusterCredentialsWithIAM` for `examplecluster`, handing out [`IAM_USER`] once.
fn credentials_exchange() -> String {
    serde_json::json!({ "exchanges": [{
        "operation": "GetClusterCredentialsWithIAM",
        "request": { "ClusterIdentifier": "examplecluster" },
        "xml": format!(
            "<GetClusterCredentialsWithIAMResponse><GetClusterCredentialsWithIAMResult>\
             <DbUser>{IAM_USER}</DbUser><DbPassword>{PASSWORD}</DbPassword>\
             </GetClusterCredentialsWithIAMResult></GetClusterCredentialsWithIAMResponse>"
        ),
    }]})
    .to_string()
}

fn aws_sign_in(
    target: Option<RedshiftTarget>,
    endpoint: &str,
    through: RedshiftRoute,
) -> CloudSignIn {
    CloudSignIn::Aws {
        profile: String::new(),
        region: "eu-west-1".to_owned(),
        redshift: Some(RedshiftSignIn {
            target,
            endpoint: endpoint.to_owned(),
            credentials: AwsSignInKind::LocalEmulator,
            through,
            ..RedshiftSignIn::default()
        }),
    }
}

fn folder(parent: &CatalogPath, kind: FolderKind) -> CatalogPath {
    parent.child(NodeKind::Folder(kind), kind.label())
}

#[tokio::test(flavor = "multi_thread")]
async fn c7_exit() {
    let Some(server) = postgres_test_server() else {
        return;
    };
    let url = std::env::var("DBROVER_TEST_POSTGRES_URL").unwrap();
    let admin = make_the_stand_in(&url).await;

    // Signed in with AWS IAM and no password, over the network, with a one-second limit.
    let replay = Replay::start(&credentials_exchange()).await;
    let cluster = RedshiftTarget::Cluster("examplecluster".to_owned());
    let network = data_source(PostgresConfig {
        server: ServerConfig {
            user: "not-a-user-here".to_owned(),
            tls: TlsMode::Disable,
            cloud_sign_in: Some(aws_sign_in(
                Some(cluster),
                &replay.endpoint,
                RedshiftRoute::Network,
            )),
            ..server.config.server.clone()
        },
        stop_after: TimeLimit::from_seconds(1),
    });
    let mut connection = open(&network).await;
    replay.finish();
    assert_eq!(
        connection.server_info().service,
        Some(ManagedService::Redshift)
    );

    // Its table described with its sort key, and a materialized view and a procedure listed.
    let schema = CatalogPath::root()
        .child(NodeKind::Database, server.config.server.database.clone())
        .child(NodeKind::Schema, SALES);
    let tables = connection
        .children(&folder(&schema, FolderKind::Tables))
        .await
        .unwrap();
    let orders = tables.iter().find(|node| node.label == "orders").unwrap();
    assert!(
        orders
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("sort key (created_at, id)")),
        "{orders:?}"
    );
    let labels = |nodes: Vec<dbrover_core::CatalogNode>| {
        nodes.into_iter().map(|node| node.label).collect::<Vec<_>>()
    };
    let materialized = connection
        .children(&folder(&schema, FolderKind::MaterializedViews))
        .await
        .unwrap();
    assert!(labels(materialized).contains(&"order_totals".to_owned()));
    let procedures = connection
        .children(&folder(&schema, FolderKind::Procedures))
        .await
        .unwrap();
    assert_eq!(
        labels(procedures),
        ["refresh_totals(integer, character varying)"]
    );

    // A statement past the limit is stopped by the server, which says which limit it was.
    let error = match connection.execute("SELECT pg_sleep(2)").await {
        Ok(mut cursor) => cursor.next_page(1).await.unwrap_err(),
        Err(error) => error,
    };
    let said = describe_error(&error);
    assert!(
        said.contains("Redshift stopped it after 1 s, this data source's limit"),
        "{said}"
    );
    connection.close().await.unwrap();

    // A console through the Data API, on the cluster its host names.
    let stand_in = DataApiOnPostgres::start(&url).await;
    let through_data_api = data_source(PostgresConfig {
        server: ServerConfig {
            host: "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com".to_owned(),
            port: 5439.into(),
            cloud_sign_in: Some(aws_sign_in(
                None,
                &stand_in.endpoint,
                RedshiftRoute::DataApi,
            )),
            ..server.config.server.clone()
        },
        stop_after: None,
    });
    let mut console = open(&through_data_api).await;
    let mut cursor = console
        .execute(&format!("SELECT count(*) FROM {SALES}.orders"))
        .await
        .unwrap();
    assert_eq!(
        cursor.next_page(10).await.unwrap(),
        [vec![Some("0".to_owned())]]
    );
    cursor.finish().await.unwrap();
    let procedures = console
        .children(&folder(&schema, FolderKind::Procedures))
        .await
        .unwrap();
    assert_eq!(procedures.len(), 1);
    console.close().await.unwrap();

    admin
        .batch_execute(&format!(
            "DROP SCHEMA dbrover_redshift_stand_in CASCADE; DROP SCHEMA {SALES} CASCADE; \
             DROP ROLE \"{IAM_USER}\""
        ))
        .await
        .unwrap();
}

/// The same against Redshift itself, signed in with the machine's own AWS sign-in, which only
/// this test reads. `DBROVER_TEST_REDSHIFT_LIVE` is `profile,region,target,database[,host]`:
/// the target `cluster=<id>` or `workgroup=<name>`, and the host, for the network path, the
/// cluster's or workgroup's endpoint. Each path lists the databases and runs a statement, over
/// Redshift's sample data where `sample_data_dev` has it; the network path, with a host, also
/// has a statement stopped by a one-second limit. Never set in CI.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a Redshift cluster or workgroup and an AWS sign-in"]
async fn live_redshift() {
    let setting = std::env::var("DBROVER_TEST_REDSHIFT_LIVE")
        .expect("DBROVER_TEST_REDSHIFT_LIVE names profile,region,target,database[,host]");
    let parts: Vec<&str> = setting.split(',').map(str::trim).collect();
    let [profile, region, target, database, rest @ ..] = &parts[..] else {
        panic!("DBROVER_TEST_REDSHIFT_LIVE is profile,region,target,database[,host]");
    };
    let (profile, region, database) = (*profile, *region, *database);
    let target = match target.split_once('=') {
        Some(("cluster", id)) => RedshiftTarget::Cluster(id.to_owned()),
        Some(("workgroup", name)) => RedshiftTarget::Workgroup(name.to_owned()),
        _ => panic!("the target is cluster=<id> or workgroup=<name>"),
    };
    let sign_in = |through| CloudSignIn::Aws {
        profile: profile.to_owned(),
        region: region.to_owned(),
        redshift: Some(RedshiftSignIn {
            target: Some(target.clone()),
            through,
            ..RedshiftSignIn::default()
        }),
    };
    let server = |host: &str, through| ServerConfig {
        host: host.to_owned(),
        port: 5439.into(),
        database: database.to_owned(),
        user: String::new(),
        tls: TlsMode::Require,
        ssh: None,
        password_command: None,
        cloud_sign_in: Some(sign_in(through)),
    };
    let mut routes = vec![(
        server("data-api.invalid", RedshiftRoute::DataApi),
        "the Data API",
    )];
    if let [host] = rest {
        routes.push((server(host, RedshiftRoute::Network), "the network"));
    }
    for (server, route) in routes {
        let limited = route == "the network";
        let mut connection = open(&data_source(PostgresConfig {
            server,
            stop_after: limited.then(|| TimeLimit::from_seconds(1)).flatten(),
        }))
        .await;
        let databases = connection.children(&CatalogPath::root()).await.unwrap();
        eprintln!(
            "{route}: databases {:?}",
            databases.iter().map(|node| &node.label).collect::<Vec<_>>()
        );
        let mut cursor = connection
            .execute("SELECT current_user, now()::text, 12.50::decimal(10,2)")
            .await
            .unwrap();
        eprintln!("{route}: {:?}", cursor.next_page(1).await.unwrap());
        cursor.finish().await.unwrap();
        if limited {
            let error = match connection
                .execute("SELECT count(*) FROM stv_blocklist a, stv_blocklist b")
                .await
            {
                Ok(mut cursor) => cursor.next_page(1).await.err(),
                Err(error) => Some(error),
            };
            eprintln!(
                "{route}: past the limit: {:?}",
                error.as_ref().map(|error| describe_error(error))
            );
        }
        connection.close().await.unwrap();
    }
}
