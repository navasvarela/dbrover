use dbrover_core::conformance::{self, Spelling, UnquotedNames};
use dbrover_core::{FolderKind, NodeKind};

use super::*;

/// Runs far longer than the conformance check allows: a trillion-row cross join.
const LONG_RUNNING: &str = "SELECT sum(a.range * b.range) FROM range(1000000) a, range(1000000) b";

pub(crate) fn in_memory() -> DuckDbConfig {
    DuckDbConfig::new(DuckDbDatabase::InMemory)
}

fn file(path: &Path, read_only: bool) -> DuckDbConfig {
    DuckDbConfig::new(DuckDbDatabase::File {
        path: path.to_owned(),
        read_only,
    })
}

async fn run(connection: &mut DuckDbConnection, sql: &str) -> Option<u64> {
    let mut cursor = connection
        .execute(sql)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {}", dbrover_core::describe_error(&error)));
    while !cursor.is_exhausted() {
        cursor.next_page(500).await.unwrap();
    }
    cursor.finish().await.unwrap()
}

pub(crate) async fn rows(connection: &mut DuckDbConnection, sql: &str) -> Vec<Vec<Option<String>>> {
    let mut cursor = connection.execute(sql).await.unwrap();
    let rows = cursor.next_page(1000).await.unwrap();
    cursor.finish().await.unwrap();
    rows
}

pub(crate) fn text(values: &[Option<&str>]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn conforms_to_the_connection_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lifecycle.duckdb");
    create_database(&path).await.unwrap();
    for config in [in_memory(), file(&path, false), file(&path, true)] {
        let connection = connect(&config).await.unwrap();

        assert_eq!(connection.server_info().product, PRODUCT);
        assert!(
            connection.server_info().version.starts_with("1.5."),
            "{}",
            connection.server_info()
        );
        conformance::check_lifecycle(Box::new(connection)).await;
    }
}

#[tokio::test]
async fn creates_an_empty_database_but_never_overwrites_one_or_opens_a_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.duckdb");

    conformance::check_connect_failure(connect(&file(&path, false)).await);
    assert!(!path.exists(), "connecting created the file");

    create_database(&path).await.unwrap();
    let contents = std::fs::read(&path).unwrap();
    assert!(!contents.is_empty());
    conformance::check_lifecycle(Box::new(connect(&file(&path, false)).await.unwrap())).await;

    conformance::check_connect_failure(create_database(&path).await.map(|()| "created"));
    assert_eq!(std::fs::read(&path).unwrap(), contents);

    let not_duckdb = dir.path().join("notes.txt");
    std::fs::write(&not_duckdb, "not a database, just some text").unwrap();
    conformance::check_connect_failure(connect(&file(&not_duckdb, false)).await);
}

#[tokio::test]
async fn runs_pages_cancels_and_reports_error_positions() {
    let mut connection = connect(&in_memory()).await.unwrap();

    conformance::check_execution(&mut connection, Spelling::STANDARD).await;
    conformance::check_transactions(&mut connection, Spelling::STANDARD).await;
    conformance::check_describe_table(
        &mut connection,
        UnquotedNames::IgnoreCase,
        Spelling::STANDARD,
    )
    .await;
    conformance::check_validate(&mut connection, Spelling::STANDARD).await;
    conformance::check_cancel(&mut connection, LONG_RUNNING).await;

    Box::new(connection).close().await.unwrap();
}

/// A cancel with nothing running doesn't stop the next statement.
#[tokio::test]
async fn a_cancel_while_idle_is_forgotten() {
    let mut connection = connect(&in_memory()).await.unwrap();
    connection.cancel_handle().cancel().await.unwrap();

    assert_eq!(
        rows(&mut connection, "SELECT 42").await,
        [text(&[Some("42")])]
    );
}

/// The exit criterion of DB3: query a Parquet file from an in-memory database.
/// Whichever way DuckDB got into the build (compiled, or DuckDB's prebuilt library; see
/// docs/duckdb-prebuilt.md), it is the release libduckdb-sys's bindings were generated for,
/// with Parquet and JSON inside. A library from another release, or one without an extension,
/// would mostly still work: the extension would be downloaded from DuckDB's extension
/// repository the first time a query needs it. Update the version here with the `duckdb` crate.
#[tokio::test]
async fn links_duckdb_1_5_6_with_parquet_and_json() {
    let mut connection = connect(&in_memory()).await.unwrap();

    let version = rows(
        &mut connection,
        "SELECT library_version FROM pragma_version()",
    )
    .await;
    let linked = rows(
        &mut connection,
        "SELECT extension_name FROM duckdb_extensions() \
         WHERE install_mode = 'STATICALLY_LINKED' ORDER BY 1",
    )
    .await;
    let json = rows(
        &mut connection,
        r#"SELECT json_extract('{"a": [1, 2]}', '$.a[1]')"#,
    )
    .await;

    assert_eq!(version, [text(&[Some("v1.5.6")])]);
    for extension in ["json", "parquet"] {
        assert!(linked.contains(&text(&[Some(extension)])), "{linked:?}");
    }
    assert_eq!(json, [text(&[Some("2")])]);
}

#[tokio::test]
async fn queries_a_parquet_file_from_memory() {
    let dir = tempfile::tempdir().unwrap();
    let parquet = dir.path().join("orders.parquet");
    let mut connection = connect(&in_memory()).await.unwrap();
    run(
        &mut connection,
        &format!(
            "COPY (SELECT range AS id, 'order ' || range AS name FROM range(3)) \
             TO '{}' (FORMAT parquet)",
            parquet.display()
        ),
    )
    .await;

    let read = rows(
        &mut connection,
        &format!(
            "SELECT id, name FROM read_parquet('{}') ORDER BY id",
            parquet.display()
        ),
    )
    .await;

    assert_eq!(
        read,
        [
            text(&[Some("0"), Some("order 0")]),
            text(&[Some("1"), Some("order 1")]),
            text(&[Some("2"), Some("order 2")]),
        ]
    );
}

#[tokio::test]
async fn counts_changed_rows_but_shows_returned_ones() {
    let mut connection = connect(&in_memory()).await.unwrap();
    run(&mut connection, "CREATE TABLE t (n integer)").await;

    assert_eq!(
        run(&mut connection, "INSERT INTO t VALUES (1), (2), (3)").await,
        Some(3)
    );
    assert_eq!(
        run(&mut connection, "UPDATE t SET n = n + 1 WHERE n > 1").await,
        Some(2)
    );
    let returned = rows(&mut connection, "DELETE FROM t WHERE n = 1 RETURNING n").await;
    assert_eq!(returned, [text(&[Some("1")])]);
    // Shaped like a status, but a query: its row is shown.
    let counted = rows(&mut connection, "SELECT count(*) AS \"Count\" FROM t").await;
    assert_eq!(counted, [text(&[Some("2")])]);
    for status in [
        "BEGIN",
        "SET threads = 2",
        "ROLLBACK",
        "CREATE VIEW v AS SELECT 1",
    ] {
        let cursor = connection.execute(status).await.unwrap();
        assert!(cursor.columns().is_empty(), "{status}");
        assert_eq!(cursor.finish().await.unwrap(), None, "{status}");
    }
}

/// W19c: the value panel reads part of a long blob, and its length, with the functions
/// `RowSql::read_value` writes for DuckDB.
#[tokio::test]
async fn reads_part_of_a_blob_and_its_length() {
    let mut connection = connect(&in_memory()).await.unwrap();
    let values = rows(
        &mut connection,
        "SELECT unhex(substring(hex(b), 1, 4)), octet_length(b) \
         FROM (SELECT '\\xDE\\xAD\\xBE\\xEF'::BLOB AS b)",
    )
    .await;
    assert_eq!(values, [text(&[Some("\\xDE\\xAD"), Some("4")])]);
}

#[tokio::test]
async fn shows_values_as_duckdb_does() {
    let mut connection = connect(&in_memory()).await.unwrap();

    let values = rows(
        &mut connection,
        "SELECT true, 12.50::decimal(10, 2), 'it''s', '\\xDE\\xAD'::blob, \
         DATE '2026-10-24', TIMESTAMP '2026-10-24 07:28:23.93', [1, 2, 3], \
         {'a': 1, 'b': 'x'}, 12345678901234567890123456789012345678::hugeint, \
         TIMESTAMPTZ '2026-10-24 07:28:23+02', NULL",
    )
    .await;

    assert_eq!(
        values,
        [text(&[
            Some("true"),
            Some("12.50"),
            Some("it's"),
            Some("\\xDE\\xAD"),
            Some("2026-10-24"),
            Some("2026-10-24 07:28:23.930"),
            Some("[1, 2, 3]"),
            Some("{a: 1, b: x}"),
            Some("12345678901234567890123456789012345678"),
            Some("2026-10-24 05:28:23+00:00"),
            None,
        ])]
    );
}

/// One object of every kind the explorer shows.
const FIXTURE: &[&str] = &[
    "CREATE TABLE orders (
        id INTEGER PRIMARY KEY,
        customer VARCHAR NOT NULL,
        total DECIMAL(10, 2) CHECK (total >= 0)
    )",
    "CREATE INDEX orders_customer ON orders (customer)",
    "CREATE VIEW big_orders AS SELECT id, total FROM orders WHERE total > 100",
    "CREATE MACRO add_one(a) AS a + 1",
    "CREATE MACRO recent(n) AS TABLE SELECT * FROM orders ORDER BY id DESC LIMIT n",
    "CREATE SEQUENCE order_numbers START 1",
];

fn labels_under<'a>(nodes: &'a [CatalogNode], parent: &CatalogPath) -> Vec<&'a str> {
    nodes
        .iter()
        .filter(|node| node.path.parent().as_ref() == Some(parent))
        .map(|node| node.label.as_str())
        .collect()
}

fn folder(parent: &CatalogPath, folder: FolderKind) -> CatalogPath {
    parent.child(NodeKind::Folder(folder), folder.label())
}

#[tokio::test]
async fn walks_the_catalog_and_shows_definitions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shop.duckdb");
    create_database(&path).await.unwrap();
    let mut connection = connect(&file(&path, false)).await.unwrap();
    for statement in FIXTURE {
        run(&mut connection, statement).await;
    }

    let nodes = conformance::walk_catalog(&mut connection, 6).await;
    conformance::check_invalid_path(&mut connection).await;

    let database = CatalogPath::root().child(NodeKind::Database, "shop");
    assert!(labels_under(&nodes, &CatalogPath::root()).contains(&"shop"));
    let schema = database.child(NodeKind::Schema, "main");
    let orders = folder(&schema, FolderKind::Tables).child(NodeKind::Table, "orders");
    let exactly: [(CatalogPath, &[&str]); 7] = [
        (folder(&schema, FolderKind::Tables), &["orders"]),
        (folder(&schema, FolderKind::Views), &["big_orders"]),
        (
            folder(&schema, FolderKind::Functions),
            &["add_one", "recent"],
        ),
        (folder(&schema, FolderKind::Sequences), &["order_numbers"]),
        (
            folder(&orders, FolderKind::Columns),
            &["id", "customer", "total"],
        ),
        (folder(&orders, FolderKind::Indexes), &["orders_customer"]),
        (folder(&database, FolderKind::Tables), &[]),
    ];
    for (parent, labels) in exactly {
        assert_eq!(labels_under(&nodes, &parent), labels, "under {parent}");
    }
    let constraints = labels_under(&nodes, &folder(&orders, FolderKind::Constraints));
    assert_eq!(constraints.len(), 2, "{constraints:?}");

    let definitions = [
        (orders.clone(), "CREATE TABLE orders"),
        (
            folder(&schema, FolderKind::Views).child(NodeKind::View, "big_orders"),
            "CREATE VIEW big_orders",
        ),
        (
            folder(&schema, FolderKind::Functions).child(NodeKind::Function, "recent"),
            "CREATE MACRO main.recent(n) AS TABLE",
        ),
        (
            folder(&schema, FolderKind::Sequences).child(NodeKind::Sequence, "order_numbers"),
            "CREATE SEQUENCE order_numbers",
        ),
        (
            folder(&orders, FolderKind::Indexes).child(NodeKind::Index, "orders_customer"),
            "CREATE INDEX orders_customer",
        ),
    ];
    for (path, expected) in definitions {
        let definition = connection.definition(&path).await.unwrap();
        assert!(definition.contains(expected), "{path}: {definition}");
    }

    Box::new(connection).close().await.unwrap();
}

/// The explorer and a console connect to one file: each sees what the other commits, and the
/// file lets go once both have closed.
#[tokio::test]
async fn connections_to_one_file_share_its_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.duckdb");
    create_database(&path).await.unwrap();
    let mut explorer = connect(&file(&path, false)).await.unwrap();
    let mut console = connect(&file(&path, false)).await.unwrap();

    run(&mut explorer, "CREATE TABLE t (n integer)").await;
    run(&mut explorer, "INSERT INTO t VALUES (1)").await;
    assert_eq!(
        rows(&mut console, "SELECT n FROM t").await,
        [text(&[Some("1")])]
    );
    Box::new(explorer).close().await.unwrap();
    run(&mut console, "INSERT INTO t VALUES (2)").await;
    Box::new(console).close().await.unwrap();

    let mut reopened = connect(&file(&path, true)).await.unwrap();
    assert_eq!(
        rows(&mut reopened, "SELECT count(*) FROM t").await,
        [text(&[Some("2")])]
    );
}

/// What running `sql` fails with, whether starting it or reading it to its end fails.
pub(crate) async fn failure(connection: &mut DuckDbConnection, sql: &str) -> String {
    let error = match connection.execute(sql).await {
        Ok(cursor) => cursor.finish().await.err(),
        Err(error) => Some(error),
    };
    let error = error.unwrap_or_else(|| panic!("{sql} succeeded"));
    dbrover_core::describe_error(&error)
}

/// A file opened read-only, as a read-only data source's sessions open it: DuckDB itself
/// refuses a change, a write hidden in a function included, while reading works.
#[tokio::test]
async fn a_read_only_file_refuses_changes_with_duckdbs_own_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("orders.duckdb");
    create_database(&path).await.unwrap();
    let mut writer = connect(&file(&path, false)).await.unwrap();
    run(&mut writer, "CREATE TABLE orders (id integer)").await;
    run(&mut writer, "CREATE SEQUENCE orders_id").await;
    Box::new(writer).close().await.unwrap();

    let mut reader = connect(&file(&path, true)).await.unwrap();
    assert_eq!(
        rows(&mut reader, "SELECT count(*) FROM orders").await,
        [text(&[Some("0")])]
    );
    for sql in [
        "INSERT INTO orders VALUES (1)",
        // Reads as a SELECT, but advances the sequence.
        "SELECT nextval('orders_id')",
    ] {
        let error = failure(&mut reader, sql).await;
        assert!(error.contains("read-only mode"), "{sql}: {error}");
    }
    Box::new(reader).close().await.unwrap();
}

/// A file is open one way at a time in this process, as DuckDB's lock makes it between
/// processes: neither read-only beside a writer, nor for writing beside a reader.
#[tokio::test]
async fn opens_a_file_one_way_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lake.duckdb");
    create_database(&path).await.unwrap();

    let writer = connect(&file(&path, false)).await.unwrap();
    let refused = connect(&file(&path, true)).await.err().unwrap();
    let message = dbrover_core::describe_error(&refused);
    assert!(
        message.contains("is already open for writing in DbRover"),
        "{message}"
    );
    Box::new(writer).close().await.unwrap();

    let reader = connect(&file(&path, true)).await.unwrap();
    let second_reader = connect(&file(&path, true)).await.unwrap();
    let refused = connect(&file(&path, false)).await.err().unwrap();
    let message = dbrover_core::describe_error(&refused);
    assert!(message.contains("is already open read-only"), "{message}");
    Box::new(second_reader).close().await.unwrap();
    Box::new(reader).close().await.unwrap();

    connect(&file(&path, false)).await.unwrap();
}

/// Needs no network: without a token nothing is opened, so MotherDuck is never asked.
#[tokio::test]
async fn a_motherduck_database_without_a_token_says_where_to_set_it() {
    let config = DuckDbConfig::new(DuckDbDatabase::MotherDuck {
        name: "analytics".to_owned(),
    });

    let error = connect_with_secret(&config, None).await.err().unwrap();

    let message = dbrover_core::describe_error(&error);
    assert!(
        message.contains("a MotherDuck database signs in with a token"),
        "{message}"
    );
}

/// Every type a batch carries as it is, and some it carries as their text.
const EVERY_KIND: &str = "SELECT 1::INTEGER AS i, 18446744073709551615::UBIGINT AS u, \
     12.50::DECIMAL(18,2) AS d, 0.5::DOUBLE AS f, true AS b, 'x' AS s, DATE '2024-01-01' AS day, \
     TIMESTAMP '2024-01-01 00:00:01.5' AS at, NULL::INTEGER AS nothing, [1, 2] AS list, \
     {'a': 1} AS struct, INTERVAL 1 DAY AS span, '\\xAA'::BLOB AS bytes, \
     170141183460469231731687303715884105727::HUGEINT AS huge, TIME '12:00:00' AS clock, \
     '00000000-0000-0000-0000-000000000001'::UUID AS id";

#[tokio::test]
async fn hands_out_batches_of_bulk_types_and_the_rest_as_their_text() {
    use duckdb::arrow::array::{Array, AsArray};
    use duckdb::arrow::datatypes::DataType;

    let mut connection = connect(&in_memory()).await.unwrap();
    let text_rows = rows(&mut connection, EVERY_KIND).await;

    let mut cursor = connection
        .execute_for_batches(EVERY_KIND, &[])
        .await
        .unwrap();
    let batches = cursor.batches().expect("DuckDB gives batches");
    let schema = batches.schema();
    let batch = batches.next_batch(100).await.unwrap().unwrap();
    assert!(batches.next_batch(100).await.unwrap().is_none());
    cursor.finish().await.unwrap();

    let types: Vec<String> = schema
        .fields()
        .iter()
        .map(|field| field.data_type().to_string())
        .collect();
    assert_eq!(
        types,
        [
            "Int32",
            "UInt64",
            "Decimal128(18, 2)",
            "Float64",
            "Boolean",
            "Utf8",
            "Date32",
            "Timestamp(µs)",
            "Int32",
            "Utf8",
            "Utf8",
            "Utf8",
            "Utf8",
            "Decimal128(38, 0)",
            "Utf8",
            "Utf8",
        ]
    );
    assert_eq!(batch.schema(), schema);
    // Every column sent as text holds what a page shows.
    for (index, field) in schema.fields().iter().enumerate() {
        if field.data_type() == &DataType::Utf8 {
            let column = batch.column(index).as_string::<i32>();
            let value = (!column.is_null(0)).then(|| column.value(0).to_owned());
            assert_eq!(value, text_rows[0][index], "{}", field.name());
        }
    }
}

#[tokio::test]
async fn cuts_batches_at_its_chunks_and_at_the_rows_asked_for() {
    let mut connection = connect(&in_memory()).await.unwrap();
    let sql = "SELECT range AS n FROM range(5000)";
    let mut cursor = connection.execute_for_batches(sql, &[]).await.unwrap();
    let batches = cursor.batches().unwrap();
    let mut sizes = Vec::new();
    while let Some(batch) = batches.next_batch(1500).await.unwrap() {
        sizes.push(batch.num_rows());
    }
    cursor.finish().await.unwrap();
    assert_eq!(sizes.iter().sum::<usize>(), 5000);
    assert!(
        sizes.iter().all(|size| (1..=1500).contains(size)),
        "{sizes:?}"
    );
}

#[tokio::test]
async fn a_cancel_stops_a_result_read_as_batches() {
    let mut connection = connect(&in_memory()).await.unwrap();
    let cancel = connection.cancel_handle();
    let mut cursor = connection
        .execute_for_batches("SELECT range AS n FROM range(100000000)", &[])
        .await
        .unwrap();
    let batches = cursor.batches().unwrap();
    assert!(batches.next_batch(10).await.unwrap().is_some());
    cancel.cancel().await.unwrap();
    let error = loop {
        match batches.next_batch(10).await {
            Ok(Some(_)) => {}
            Ok(None) => panic!("the result ended without its cancel"),
            Err(error) => break error,
        }
    };
    assert!(
        dbrover_core::describe_error(&error).contains("nterrupt"),
        "{}",
        dbrover_core::describe_error(&error)
    );
    drop(cursor.finish().await);
}

/// W16's data search, in a schema of its own of an in-memory database, which DuckDB names
/// `memory`.
#[tokio::test]
async fn finds_a_value_across_tables() {
    let mut connection = connect(&in_memory()).await.unwrap();
    let write = |table: &dbrover_core::SearchableTable, search: &dbrover_core::DataSearch| {
        dbrover_sql::search_statement(
            dbrover_sql::Dialect::DuckDb,
            table,
            search,
            dbrover_core::RowsPerTable::DEFAULT,
        )
        .map(|statement| statement.sql)
    };
    conformance::check_data_search(
        &mut connection,
        &conformance::SearchFixture {
            setup: &[
                "CREATE SCHEMA w16_search",
                "CREATE TABLE w16_search.dbrover_search_customers (id integer PRIMARY KEY, \
                 name varchar(80), email varchar, phone varchar(40), notes varchar)",
                "INSERT INTO w16_search.dbrover_search_customers VALUES \
                 (1, 'Kate O''Brien', 'kate.obrien@example.com', '+44 20 1042 7731', 'VIP'), \
                 (2, 'Liam Hale', 'liam@example.org', NULL, 'asked for 50%_off [today]'), \
                 (3, 'Ana Ruiz', 'ana@example.com', NULL, '50 offers')",
                "CREATE TABLE w16_search.dbrover_search_orders (id integer PRIMARY KEY, \
                 ref uuid, amount decimal(10, 2), placed date)",
                "INSERT INTO w16_search.dbrover_search_orders VALUES \
                 (1042, '3f2c8e1a-9b7d-4c3e-8a1f-0d2b4c6e8f10', 42.50, '2026-11-25'), \
                 (7, '0d2b4c6e-8f10-4c3e-8a1f-3f2c8e1a9b7d', 9.99, '2026-01-02')",
                "CREATE TABLE w16_search.dbrover_search_numbers (id integer PRIMARY KEY, n integer)",
                "INSERT INTO w16_search.dbrover_search_numbers VALUES (1, 21042)",
            ],
            teardown: &["DROP SCHEMA IF EXISTS w16_search CASCADE"],
            scope: CatalogPath::root()
                .child(NodeKind::Database, "memory")
                .child(NodeKind::Schema, "w16_search"),
            keyed: true,
        },
        &write,
    )
    .await;
}
