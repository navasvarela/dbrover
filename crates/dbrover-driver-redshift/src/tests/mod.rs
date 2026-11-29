//! The Data API path against exchanges written from its reference and replayed on this machine,
//! and against a stand-in that runs each statement on the PostgreSQL test server's stand-in
//! views (`docs/cloud-data.md`, Testing C7 without an account). No AWS account is used, and no
//! AWS file of the machine's is read: the sign-in's keys are made up. The stand-in's test skips
//! unless `DBROVER_TEST_POSTGRES_URL` is set.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dbrover_cloud::replay::Replay;
use dbrover_core::{
    AwsSignInKind, CatalogPath, CloudSignIn, Connection, DriverError, FolderKind, NodeKind,
    PostgresConfig, RedshiftRoute, RedshiftSignIn, Row, ServerConfig, TimeLimit, TlsMode,
    TransactionStatus,
};

use crate::stand_in::DataApiOnPostgres;
use crate::{RedshiftDataConnection, connect};

const CLUSTER_HOST: &str = "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com";
const WORKGROUP_HOST: &str =
    "default-workgroup.123456789012.eu-west-1.redshift-serverless.amazonaws.com";

/// A data source on `host` through the Data API at `endpoint`, signed in with made-up keys.
fn config(host: &str, endpoint: &str, database: &str) -> PostgresConfig {
    PostgresConfig {
        server: ServerConfig {
            host: host.to_owned(),
            port: 5439.into(),
            database: database.to_owned(),
            user: "analyst".to_owned(),
            tls: TlsMode::default(),
            ssh: None,
            password_command: None,
            cloud_sign_in: Some(CloudSignIn::Aws {
                profile: String::new(),
                region: String::new(),
                redshift: Some(RedshiftSignIn {
                    endpoint: endpoint.to_owned(),
                    credentials: AwsSignInKind::LocalEmulator,
                    through: RedshiftRoute::DataApi,
                    ..RedshiftSignIn::default()
                }),
            }),
        },
        stop_after: None,
    }
}

async fn replayed(file: &str) -> (RedshiftDataConnection, Replay) {
    let replay = Replay::start(file).await;
    let connection = connect(&config(CLUSTER_HOST, &replay.endpoint, "dev"))
        .await
        .unwrap();
    (connection, replay)
}

async fn all_rows(connection: &mut RedshiftDataConnection, sql: &str) -> Vec<Row> {
    let mut cursor = connection.execute(sql).await.unwrap();
    let mut rows = Vec::new();
    while !cursor.is_exhausted() {
        rows.extend(cursor.next_page(1).await.unwrap());
    }
    cursor.finish().await.unwrap();
    rows
}

fn row(values: &[Option<&str>]) -> Row {
    values
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

/// C7f's exit, replayed: a statement is submitted with a `ClientToken`, its cluster, database
/// and a session, polled to `FINISHED`, and paged over three pages with `NULL` and empty text
/// apart; the console's next statement names the first's session and no cluster.
#[tokio::test]
async fn a_statement_is_paged_and_the_next_runs_in_the_same_session() {
    let (mut connection, replay) = replayed(include_str!("exchanges/select.json")).await;

    let rows = all_rows(&mut connection, "SELECT id, note FROM sales.orders").await;
    assert_eq!(
        rows,
        [
            row(&[Some("1"), Some("first")]),
            row(&[Some("2"), None]),
            row(&[Some("3"), Some("")]),
            row(&[Some("4"), Some("fourth")]),
            row(&[Some("5"), Some("last")]),
        ]
    );

    let cursor = connection
        .execute("DELETE FROM sales.orders WHERE id > 3")
        .await
        .unwrap();
    assert!(cursor.columns().is_empty());
    assert_eq!(cursor.finish().await.unwrap(), Some(2));
    replay.finish();
}

#[tokio::test]
async fn a_failures_message_reaches_the_console() {
    let (mut connection, replay) = replayed(include_str!("exchanges/failure.json")).await;
    let Err(error) = connection.execute("SELECT * FROM nowhere").await else {
        panic!("a failed statement answered rows");
    };
    let said = dbrover_core::describe_error(&error);
    assert!(
        said.contains("relation \"nowhere\" does not exist"),
        "{said}"
    );
    assert!(matches!(error, DriverError::Statement { .. }));
    replay.finish();
}

/// Cancel stops the running statement by its id, and the console says it was cancelled.
#[tokio::test]
async fn cancel_stops_the_running_statement_by_its_id() {
    let (mut connection, replay) = replayed(include_str!("exchanges/cancel.json")).await;
    let cancel = connection.cancel_handle();
    let running = tokio::spawn(async move {
        let result = connection
            .execute("SELECT count(*) FROM sales.events")
            .await
            .map(drop);
        (result, connection)
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    cancel.cancel().await.unwrap();
    let (result, _) = running.await.unwrap();
    let said = dbrover_core::describe_error(&result.unwrap_err());
    assert!(said.contains("cancelled on user's request"), "{said}");
    assert!(!said.contains("this data source's limit"), "{said}");
    replay.finish();
}

/// A data source with a time limit opens its session with `SET statement_timeout`, and a
/// statement Redshift stops past it says which limit stopped it, on Serverless too.
#[tokio::test]
async fn the_session_keeps_the_time_limit_and_says_when_it_stopped_a_statement() {
    let replay = Replay::start(include_str!("exchanges/limit.json")).await;
    let limited = PostgresConfig {
        stop_after: TimeLimit::from_seconds(1),
        ..config(WORKGROUP_HOST, &replay.endpoint, "dev")
    };
    let mut connection = connect(&limited).await.unwrap();
    let Err(error) = connection
        .execute("SELECT count(*) FROM sales.events")
        .await
    else {
        panic!("a statement past the limit answered rows");
    };
    let said = dbrover_core::describe_error(&error);
    assert!(
        said.contains("Redshift stopped it after 1 s, this data source's limit"),
        "{said}"
    );
    replay.finish();
}

#[tokio::test]
async fn a_data_source_that_names_no_cluster_says_so_before_anything_is_sent() {
    let replay = Replay::start(r#"{"exchanges": []}"#).await;
    let Err(error) = connect(&config("127.0.0.1", &replay.endpoint, "dev")).await else {
        panic!("connected without a cluster");
    };
    let said = dbrover_core::describe_error(&error);
    assert!(said.contains("name the cluster"), "{said}");
    replay.finish();
}

fn folder(parent: &CatalogPath, kind: FolderKind) -> CatalogPath {
    parent.child(NodeKind::Folder(kind), kind.label())
}

async fn labels(connection: &mut RedshiftDataConnection, path: &CatalogPath) -> Vec<String> {
    let nodes = connection.children(path).await.unwrap();
    nodes.into_iter().map(|node| node.label).collect()
}

/// The stand-in views, made on the PostgreSQL test server, and the Data API stand-in in
/// front of it.
async fn stand_in() -> Option<(DataApiOnPostgres, String, tokio_postgres::Client)> {
    let Ok(url) = std::env::var("DBROVER_TEST_POSTGRES_URL") else {
        eprintln!("skipping: DBROVER_TEST_POSTGRES_URL is not set");
        return None;
    };
    let (client, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(dbrover_driver_postgres::redshift::STAND_IN_SQL)
        .await
        .unwrap();
    let database = url.rsplit('/').next().unwrap().to_owned();
    Some((DataApiOnPostgres::start(&url).await, database, client))
}

/// C7f's exit against the stand-in: the catalog the network path lists, through the Data
/// API, by the same queries with named parameters; and a console's session, in which what one
/// statement makes lasts to the next and a transaction is followed.
#[tokio::test]
async fn walks_the_catalog_and_keeps_a_session_through_the_data_api() {
    let Some((stand_in, database, admin)) = stand_in().await else {
        return;
    };
    let mut connection = connect(&config(CLUSTER_HOST, &stand_in.endpoint, &database))
        .await
        .unwrap();

    let root = CatalogPath::root();
    assert!(labels(&mut connection, &root).await.contains(&database));
    let schema = root
        .child(NodeKind::Database, database.clone())
        .child(NodeKind::Schema, "dbrover_redshift_sales");
    assert_eq!(
        labels(&mut connection, &schema).await,
        [
            "tables",
            "views",
            "materialized views",
            "functions",
            "procedures"
        ]
    );
    let tables = folder(&schema, FolderKind::Tables);
    let orders = connection.children(&tables).await.unwrap();
    assert_eq!(
        orders
            .iter()
            .map(|node| node.detail.clone())
            .collect::<Vec<_>>(),
        [Some(
            "distribution KEY(customer_id), sort key (created_at, id), 1234 rows, 12 MB".to_owned()
        )]
    );
    let columns = folder(
        &tables.child(NodeKind::Table, "orders"),
        FolderKind::Columns,
    );
    assert_eq!(
        labels(&mut connection, &columns).await,
        ["id", "customer_id", "created_at", "total"]
    );
    assert_eq!(
        labels(
            &mut connection,
            &folder(&schema, FolderKind::MaterializedViews)
        )
        .await,
        ["daily_orders", "order_totals"]
    );
    assert_eq!(
        labels(&mut connection, &folder(&schema, FolderKind::Procedures)).await,
        ["refresh_totals(integer, character varying)"]
    );
    let found = connection
        .search_catalog(&dbrover_core::CatalogSearch::new("order_tot"))
        .await
        .unwrap()
        .unwrap();
    assert!(
        found
            .nodes
            .iter()
            .any(|node| node.kind() == Some(NodeKind::MaterializedView)),
        "{:?}",
        found.nodes
    );

    all_rows(&mut connection, "BEGIN").await;
    assert_eq!(
        connection.transaction_status().await.unwrap(),
        TransactionStatus::InTransaction
    );
    all_rows(
        &mut connection,
        "CREATE TEMPORARY TABLE dbrover_session_check AS SELECT 7 AS kept",
    )
    .await;
    assert_eq!(
        all_rows(&mut connection, "SELECT kept FROM dbrover_session_check").await,
        [row(&[Some("7")])]
    );
    all_rows(&mut connection, "ROLLBACK").await;
    assert_eq!(
        connection.transaction_status().await.unwrap(),
        TransactionStatus::Idle
    );

    admin
        .batch_execute(
            "DROP SCHEMA dbrover_redshift_stand_in CASCADE; \
             DROP SCHEMA dbrover_redshift_sales CASCADE",
        )
        .await
        .unwrap();
}
