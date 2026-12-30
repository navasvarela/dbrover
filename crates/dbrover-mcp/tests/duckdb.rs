//! DuckDB served to an MCP client from a file opened read-only, driven as a client would. No
//! test server: the file is made here, so this runs on every OS.
//!
//! Checks W11 for MCP (`docs/well-rounded.md`): a DuckDB file is served, even in a project that
//! allows changes, and reads; DuckDB itself refuses a write hidden in a function, which
//! DbRover's check reads as a `SELECT`; `execute` is refused, and so is a text DuckDB would read
//! as other statements than the check does; the server holds the file only while a call runs, so
//! another program can write it between calls, and a call fails while one does; and a database in
//! memory, which DuckDB can't open read-only, isn't served. And `generate_ddl` (W20h) writes a
//! table without the columns the data source's rules leave out. And a project limited to some
//! schemas refuses the ways DuckDB has of reading another one without naming it plainly.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::collections::HashMap;
use std::path::Path;

use dbrover_core::{
    Connection, ConnectionConfig, DdlRules, DuckDbConfig, DuckDbDatabase, ProjectId,
};
use dbrover_driver_duckdb::DuckDbConnection;
use dbrover_store::{McpOverrides, Project, ProjectSlug, Projects, SchemaScope};
use serde_json::{Value, json};
use support::{Client, SLUG, Server, data_source, failure, ok};

fn main() {
    support::run("duckdb", || async {
        reads_a_duckdb_file_read_only().await;
        keeps_to_the_allowed_schemas().await;
    });
}

/// A connection of the test's own, outside the server, as another program's would be.
async fn open_for_writing(path: &Path) -> DuckDbConnection {
    let config = DuckDbConfig::new(DuckDbDatabase::File {
        path: path.to_owned(),
        read_only: false,
    });
    dbrover_driver_duckdb::connect(&config).await.unwrap()
}

/// Follows `list_objects` down to the `items` table, through whatever levels the file's
/// catalog has, as an assistant would.
async fn find_items(client: &Client) -> Value {
    let mut path = json!([]);
    for _ in 0..4 {
        let listed = ok(
            client,
            "list_objects",
            json!({ "data_source": "lake", "path": path }),
        )
        .await;
        let objects = listed["objects"].as_array().unwrap();
        if let Some(table) = objects
            .iter()
            .find(|object| object["kind"] == "table" && object["name"] == "items")
        {
            return table["path"].clone();
        }
        let next = objects.iter().find(|object| match object["kind"].as_str() {
            Some("database") => true,
            Some("schema") => object["name"] == "main",
            Some("folder") => object["name"] == "tables",
            _ => false,
        });
        path =
            next.unwrap_or_else(|| panic!("no way down from {path} in {listed}"))["path"].clone();
    }
    panic!("items not found");
}

async fn run(connection: &mut DuckDbConnection, sql: &str) {
    let cursor = connection
        .execute(sql)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error:?}"));
    cursor.finish().await.unwrap();
}

async fn reads_a_duckdb_file_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lake.duckdb");
    dbrover_driver_duckdb::create_database(&path).await.unwrap();
    let mut writer = open_for_writing(&path).await;
    for sql in [
        "CREATE TABLE orders (id integer)",
        "INSERT INTO orders VALUES (1), (2)",
        "CREATE SEQUENCE orders_id",
        "CREATE TABLE items (id integer PRIMARY KEY, _batch varchar, price double)",
        "CREATE INDEX items_batch ON items (_batch)",
    ] {
        run(&mut writer, sql).await;
    }
    Box::new(writer).close().await.unwrap();

    let project_id = ProjectId::generate();
    let mut lake = data_source(
        "lake",
        project_id,
        ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::File {
            path: path.clone(),
            read_only: false,
        })),
    );
    lake.ddl = Box::new(DdlRules {
        leave_out: vec!["_*".to_owned()],
        ..DdlRules::default()
    });
    let scratch = data_source(
        "scratch",
        project_id,
        ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::InMemory)),
    );
    let mut project = Project::new(
        project_id,
        "Test".to_owned(),
        ProjectSlug::try_from(SLUG.to_owned()).unwrap(),
    );
    project.mcp_enabled = true;
    // Allowing changes would open other engines writable; DuckDB stays read-only.
    project.mcp = McpOverrides {
        write: Some(true),
        ..McpOverrides::default()
    };
    support::write_files(
        dir.path(),
        &[lake, scratch],
        Projects {
            projects: vec![project],
            ..Projects::default()
        },
        &HashMap::new(),
    );

    let server = Server::start(dir.path()).await;
    let client = &server.client;
    let listed = ok(client, "list_data_sources", json!({})).await;
    let names: Vec<&str> = listed["data_sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|data_source| data_source["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["lake"], "{listed}");

    let items = find_items(client).await;
    let generated = ok(
        client,
        "generate_ddl",
        json!({ "data_source": "lake", "path": items }),
    )
    .await;
    let ddl = generated["ddl"].as_str().unwrap();
    assert!(ddl.starts_with("CREATE TABLE main.items("), "{generated}");
    assert!(
        ddl.contains("price DOUBLE") && !ddl.contains("_batch"),
        "{generated}"
    );
    assert_eq!(
        generated["left_out"],
        json!([
            "items._batch (rule: name _*)",
            "items: index items_batch, which names _batch"
        ]),
        "{generated}"
    );
    let unknown = failure(
        client,
        "generate_ddl",
        json!({ "data_source": "lake", "path": items, "parts": ["grants"] }),
    )
    .await;
    assert_eq!(unknown["kind"], "invalid_arguments", "{unknown}");

    let count = json!({ "data_source": "lake", "sql": "SELECT count(*) FROM orders" });
    let read = ok(client, "query", count.clone()).await;
    assert_eq!(read["rows"], json!([["2"]]), "{read}");

    let hidden = failure(
        client,
        "query",
        json!({ "data_source": "lake", "sql": "SELECT nextval('orders_id')" }),
    )
    .await;
    assert_eq!(hidden["kind"], "database", "{hidden}");
    assert!(
        hidden["message"]
            .as_str()
            .is_some_and(|message| message.contains("read-only mode")),
        "{hidden}"
    );
    let refused = failure(
        client,
        "execute",
        json!({ "data_source": "lake", "sql": "INSERT INTO orders VALUES (3)" }),
    )
    .await;
    assert_eq!(refused["kind"], "refused", "{refused}");

    // What DuckDB would read otherwise than DbRover isn't sent, so nothing hidden in it runs.
    let written = dir.path().join("written.csv");
    let copy = format!("COPY (SELECT 1) TO $${}$$", written.display());
    for sql in [
        format!(r"SELECT E'\'' ; {copy} --'"),
        format!("SELECT 1 --\r; {copy}"),
        format!("/* /* */ SELECT 1 -- */ {copy}"),
    ] {
        let refused = failure(
            client,
            "query",
            json!({ "data_source": "lake", "sql": sql }),
        )
        .await;
        assert_eq!(refused["kind"], "refused", "{sql:?}: {refused}");
        assert!(!written.exists(), "{sql:?} ran");
    }

    // Between calls the server doesn't hold the file, so another program can write it; while
    // that one has it open, a call can't open it.
    let mut writer = open_for_writing(&path).await;
    run(&mut writer, "INSERT INTO orders VALUES (3)").await;
    let locked = failure(client, "query", count.clone()).await;
    assert_eq!(locked["kind"], "connection", "{locked}");
    Box::new(writer).close().await.unwrap();
    let read = ok(client, "query", count).await;
    assert_eq!(read["rows"], json!([["3"]]), "{read}");

    let log = server.stop().await;
    assert!(
        log.contains("scratch") && log.contains("can't open this database read-only"),
        "{log}"
    );
}

async fn keeps_to_the_allowed_schemas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shop.duckdb");
    dbrover_driver_duckdb::create_database(&path).await.unwrap();
    // Each reads `secret.users`: DuckDB runs them all below.
    let hidden = [
        "SELECT * FROM (TABLE secret.users) t",
        "SELECT * FROM query('SELECT * FROM secret.users')",
        "SELECT * FROM query_table('secret.users')",
    ];
    let mut writer = open_for_writing(&path).await;
    run(&mut writer, "CREATE TABLE orders (id integer)").await;
    run(&mut writer, "CREATE SCHEMA secret").await;
    run(&mut writer, "CREATE TABLE secret.users (id integer)").await;
    for sql in hidden {
        run(&mut writer, sql).await;
    }
    Box::new(writer).close().await.unwrap();

    let project_id = ProjectId::generate();
    let shop = data_source(
        "shop",
        project_id,
        ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::File {
            path,
            read_only: false,
        })),
    );
    let mut project = Project::new(
        project_id,
        "Test".to_owned(),
        ProjectSlug::try_from(SLUG.to_owned()).unwrap(),
    );
    project.mcp_enabled = true;
    project.mcp = McpOverrides {
        schemas: Some(SchemaScope::Only(vec!["main".to_owned()])),
        ..McpOverrides::default()
    };
    support::write_files(
        dir.path(),
        &[shop],
        Projects {
            projects: vec![project],
            ..Projects::default()
        },
        &HashMap::new(),
    );

    let server = Server::start(dir.path()).await;
    let query = |sql: &'static str| json!({ "data_source": "shop", "sql": sql });
    for sql in [
        "SELECT count(*) FROM orders",
        "SELECT count(*) FROM main.orders",
        "SELECT count(*) FROM shop.main.orders",
    ] {
        let read = ok(&server.client, "query", query(sql)).await;
        assert_eq!(read["rows"], json!([["0"]]), "{sql}: {read}");
    }
    for sql in hidden.into_iter().chain([
        "SELECT * FROM secret.users",
        "SELECT * FROM shop.secret.users",
        "SELECT * FROM system.main.duckdb_tables",
    ]) {
        let refused = failure(&server.client, "query", query(sql)).await;
        assert_eq!(refused["kind"], "refused", "{sql}: {refused}");
    }
    server.stop().await;
}
