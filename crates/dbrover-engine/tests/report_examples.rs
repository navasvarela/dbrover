//! The example reports in `examples/reports/`, the first iteration's four reports
//! (`docs/reporting.md`, RP3f), run on the data their scripts make: the SQLite shop of
//! `shop.sql` and, on the test servers, the MongoDB customers of `shop-customers.js`, the
//! PostgreSQL energy flows of `energy-postgres.sql`, the DynamoDB batteries of
//! `energy-batteries.partiql` and the DuckDB prices of `energy-prices.sql`. Their CSV files, and
//! the sales-by-category chart's SVG, are compared with the ones checked in beside them,
//! so the manual's examples keep working. Set `DBROVER_UPDATE_EXPECTED=1` to write the
//! checked-in files from this run instead, after a change that is meant to change them.
//!
//! The cookbook's checks are here too (`docs/cookbook.md`, D10): its PostgreSQL shop gives the
//! SQLite shop's report, its files load, and every include on its pages names a file and anchor
//! that exist.

// Helpers panic on failure like assertions do; clippy's test exemption covers only `#[test]`
// functions themselves.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calamine::Reader;

use common::{
    MemorySecrets, dynamodb_test_config, mongo_test_server, postgres_test_server,
    sqlite_data_source,
};
use dbrover_core::{
    Connection, ConnectionConfig, DataSource, DataSourceId, DuckDbConfig, DuckDbDatabase,
    DynamoDbConfig, Password, PostgresConfig, Route, SafetyLevel,
};
use dbrover_engine::{PasswordCommands, ProcessRunner, SettingsCheck, SourceAccess, Tunnels};
use dbrover_language::QueryLanguage;
use dbrover_report::{LimitDefaults, Plan, RunFolders, read_report, run};
use dbrover_sql::Dialect;
use dbrover_store::{Secret, SecretStore, TrustedCommands};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/reports")
}

fn data_source(name: &str, config: ConnectionConfig) -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: name.to_owned(),
        color: None,
        safety: SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config,
    }
}

/// The data source `shop`, a SQLite file in `folder` made by `shop.sql`.
fn shop(folder: &Path) -> DataSource {
    let path = folder.join("shop.db");
    let script = std::fs::read_to_string(examples().join("shop.sql")).unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&script)
        .unwrap();
    DataSource {
        name: "shop".to_owned(),
        ..sqlite_data_source(path)
    }
}

/// Runs every command of the example script `name` on `connection`, split as `language`
/// splits a console's script.
async fn run_script(connection: &mut dyn Connection, name: &str, language: QueryLanguage) {
    run_script_file(connection, &examples().join(name), language).await;
}

/// Runs every command of the script at `path` on `connection`, as [`run_script`] does.
async fn run_script_file(connection: &mut dyn Connection, path: &Path, language: QueryLanguage) {
    let script = std::fs::read_to_string(path).unwrap();
    for range in language.split(&script) {
        let command = script[range].trim();
        if command.is_empty() {
            continue;
        }
        connection
            .execute(command)
            .await
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .finish()
            .await
            .unwrap();
    }
}

/// The example `name`'s plan and values from `since` up to `until`, run on `data_sources`
/// into `out`.
async fn run_example(
    name: &str,
    period: (&str, &str),
    data_sources: &[DataSource],
    secrets: Arc<dyn SecretStore>,
    out: &Path,
) {
    let values = [("since", period.0), ("until", period.1)];
    let report = examples().join(format!("{name}.toml"));
    run_report_file(&report, &values, data_sources, secrets, out).await;
}

/// The report at `path`, run with `values` on `data_sources` into `out`.
async fn run_report_file(
    path: &Path,
    values: &[(&str, &str)],
    data_sources: &[DataSource],
    secrets: Arc<dyn SecretStore>,
    out: &Path,
) {
    let name = path.display();
    let text = std::fs::read_to_string(path).unwrap();
    let plan = Plan::new(
        read_report(&text).unwrap(),
        data_sources,
        &[],
        &[],
        &LimitDefaults::default(),
    )
    .unwrap();
    let values = plan
        .values(
            &values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
        .unwrap();
    let tunnels = Tunnels::new(out.join("known_hosts"));
    let commands = PasswordCommands::new(TrustedCommands::default(), Arc::new(ProcessRunner));
    let access = SourceAccess {
        secrets: &secrets,
        tunnels: &tunnels,
        commands: &commands,
        settings: &SettingsCheck::as_they_are(),
    };
    let staging = out.join(".run");
    let work = staging.with_extension("work");
    let folders = RunFolders {
        cache: None,
        folder: out,
        staging: &staging,
        work: &work,
    };
    run(&plan, &values, &access, folders, &mut |_| {})
        .await
        .unwrap_or_else(|failure| panic!("{name}: {failure}"));
}

const OCTOBER: (&str, &str) = ("2026-10-01", "2026-11-01");
const OCTOBER_TIMES: (&str, &str) = ("2026-10-01 00:00", "2026-11-01 00:00");

/// Whether `file` in `out` is the one checked in under the example reports' `expected/`.
fn compare(out: &Path, file: &str) {
    compare_with(&examples().join("expected"), out, file);
}

/// Whether `file` in `out` is the one checked in under `expected`.
fn compare_with(expected: &Path, out: &Path, file: &str) {
    let written = std::fs::read_to_string(out.join(file)).unwrap();
    let expected_path = expected.join(file);
    if std::env::var_os("DBROVER_UPDATE_EXPECTED").is_some() {
        std::fs::write(&expected_path, &written).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&expected_path).unwrap();
    // Git may have checked the file out with the platform's line endings; the writer's are
    // CSV's own, CRLF.
    let expected = expected.replace("\r\n", "\n").replace('\n', "\r\n");
    assert!(
        written == expected,
        "{file} differs from {}; run with DBROVER_UPDATE_EXPECTED=1 if that is meant",
        expected_path.display()
    );
}

/// Whether the chart `file` in `out` is, byte for byte, the SVG checked in under `expected/`:
/// the same rows make the same picture on every platform (`docs/charts-as-code.md`, CH3).
fn compare_chart(out: &Path, file: &str) {
    let written = std::fs::read_to_string(out.join(file)).unwrap();
    let expected_path = examples().join("expected").join(file);
    if std::env::var_os("DBROVER_UPDATE_EXPECTED").is_some() {
        std::fs::write(&expected_path, &written).unwrap();
        return;
    }
    // Git may have checked the file out with the platform's line endings; the chart's are LF.
    let expected = std::fs::read_to_string(&expected_path)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        written == expected,
        "{file} differs from {}; run with DBROVER_UPDATE_EXPECTED=1 if that is meant",
        expected_path.display()
    );
}

#[tokio::test]
async fn the_sales_by_category_example_matches_its_checked_in_file() {
    let folder = tempfile::tempdir().unwrap();
    let shop = shop(folder.path());
    run_example(
        "sales-by-category",
        OCTOBER,
        &[shop],
        Arc::new(MemorySecrets::default()),
        folder.path(),
    )
    .await;
    compare(folder.path(), "sales-by-category-2026-10.csv");
    compare_chart(folder.path(), "sales-by-category-2026-10.svg");
    assert!(
        folder
            .path()
            .join("sales-by-category-2026-10.xlsx")
            .is_file()
    );
}

/// The data source `crm`, on the MongoDB test server, with the customers of
/// `shop-customers.js`, and its password saved in `secrets`.
async fn crm(secrets: &MemorySecrets) -> Option<DataSource> {
    let (config, password) = mongo_test_server("dbrover_report_examples")?;
    let mut mongo = dbrover_driver_mongodb::connect(&config, Some(&password), Route::Direct)
        .await
        .unwrap();
    run_script(&mut mongo, "shop-customers.js", QueryLanguage::Mongo).await;
    let crm = data_source("crm", ConnectionConfig::Mongo(config));
    secrets.set(crm.id, Secret::Database, &password).unwrap();
    Some(crm)
}

/// Needs the MongoDB test server, where it replaces the collection `customers`.
#[tokio::test]
async fn the_order_history_example_matches_its_checked_in_file() {
    let secrets = Arc::new(MemorySecrets::default());
    let Some(crm) = crm(&secrets).await else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let shop = shop(folder.path());
    run_example(
        "order-history",
        OCTOBER,
        &[shop, crm],
        secrets,
        folder.path(),
    )
    .await;
    compare(folder.path(), "order-history-2026-10.csv");
    assert!(folder.path().join("order-history-2026-10.xlsx").is_file());
}

/// The data source `prices-duckdb`: a DuckDB file in `folder` made by `energy-prices.sql`,
/// read-only, as the example says to set it.
async fn prices(folder: &Path) -> DataSource {
    let path = folder.join("prices.duckdb");
    dbrover_driver_duckdb::create_database(&path).await.unwrap();
    let mut file = dbrover_driver_duckdb::connect(&DuckDbConfig::new(DuckDbDatabase::File {
        path: path.clone(),
        read_only: false,
    }))
    .await
    .unwrap();
    run_script(
        &mut file,
        "energy-prices.sql",
        QueryLanguage::Sql(Dialect::DuckDb),
    )
    .await;
    Box::new(file).close().await.unwrap();
    data_source(
        "prices-duckdb",
        ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::File {
            path,
            read_only: true,
        })),
    )
}

/// The table `energy_batteries` on DynamoDB Local, made afresh as `energy-batteries.partiql`
/// says, with its items.
async fn batteries(config: DynamoDbConfig) -> DataSource {
    use aws_sdk_dynamodb::types::{
        AttributeDefinition, BillingMode, KeySchemaElement, KeyType, ScalarAttributeType,
    };
    let sign_in = dbrover_cloud::aws::AwsSignIn {
        credentials: dbrover_cloud::aws::AwsCredentials::LocalEmulator,
        region: None,
        endpoint: Some(config.endpoint.clone()),
    };
    let client = aws_sdk_dynamodb::Client::new(&sign_in.sdk_config().await.unwrap());
    // Left by an earlier run, or absent: either way it is made again below.
    let _ = client
        .delete_table()
        .table_name("energy_batteries")
        .send()
        .await;
    client
        .create_table()
        .table_name("energy_batteries")
        .billing_mode(BillingMode::PayPerRequest)
        .key_schema(
            KeySchemaElement::builder()
                .attribute_name("battery_id")
                .key_type(KeyType::Hash)
                .build()
                .unwrap(),
        )
        .attribute_definitions(
            AttributeDefinition::builder()
                .attribute_name("battery_id")
                .attribute_type(ScalarAttributeType::S)
                .build()
                .unwrap(),
        )
        .send()
        .await
        .unwrap();
    let mut dynamo = dbrover_driver_dynamodb::connect(&config).await.unwrap();
    run_script(
        &mut dynamo,
        "energy-batteries.partiql",
        QueryLanguage::PartiQl,
    )
    .await;
    data_source("batteries-dynamodb", ConnectionConfig::DynamoDb(config))
}

/// Needs the PostgreSQL test server, where it replaces the schema `energy`, and DynamoDB
/// Local, where it replaces the table `energy_batteries`, as the examples' scripts do. The
/// battery flows and cycles share them, so they run in one test, one after the other.
#[tokio::test]
async fn the_battery_flows_and_cycles_examples_match_their_checked_in_files() {
    let (Some(server), Some(dynamodb)) = (postgres_test_server(), dynamodb_test_config()) else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let mut admin =
        dbrover_driver_postgres::connect(&server.config, Some(&server.password), Route::Direct)
            .await
            .unwrap();
    run_script(
        &mut admin,
        "energy-postgres.sql",
        QueryLanguage::Sql(Dialect::Postgres),
    )
    .await;
    let energy = data_source(
        "energy-postgres",
        ConnectionConfig::Postgres(server.config.clone()),
    );
    let secrets = Arc::new(MemorySecrets::default());
    secrets
        .set(energy.id, Secret::Database, &server.password)
        .unwrap();
    let data_sources = [
        energy,
        batteries(dynamodb).await,
        prices(folder.path()).await,
    ];

    run_example(
        "battery-flows",
        OCTOBER_TIMES,
        &data_sources,
        secrets.clone(),
        folder.path(),
    )
    .await;
    compare(folder.path(), "battery-flows-2026-10.csv");
    assert!(folder.path().join("battery-flows-2026-10.xlsx").is_file());

    run_example(
        "battery-cycles",
        OCTOBER_TIMES,
        &data_sources,
        secrets.clone(),
        folder.path(),
    )
    .await;
    compare(folder.path(), "battery-cycles-2026-10.csv");
    assert!(folder.path().join("battery-cycles-2026-10.xlsx").is_file());

    // Every flow priced, from the first: what FIFO is worked out from, by hand.
    let history = folder.path().join("history");
    std::fs::create_dir(&history).unwrap();
    run_example(
        "battery-flows",
        ("2026-09-01 00:00", "2026-12-01 00:00"),
        &data_sources,
        secrets,
        &history,
    )
    .await;
    let flows = std::fs::read_to_string(history.join("battery-flows-2026-09.csv")).unwrap();
    let report = std::fs::read_to_string(folder.path().join("battery-cycles-2026-10.csv")).unwrap();
    assert_eq!(
        cycle_rows(&report),
        fifo(&flows, OCTOBER_TIMES),
        "the battery cycles report differs from FIFO worked out row by row"
    );
}

/// Places an energy is kept to, a price, and their product.
const QUANTITY_SCALE: u32 = 18;
const PRICE_SCALE: u32 = 8;
const PRODUCT_SCALE: u32 = QUANTITY_SCALE + PRICE_SCALE;

/// A decimal's digits as a whole number of `10^-scale`, exactly: `"-1.5"` at scale 2 is
/// `-150`. Panics on more places than `scale`, which no column here has.
fn fixed(text: &str, scale: u32) -> i128 {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    assert!(fraction.len() <= scale as usize, "{text} at scale {scale}");
    let padded = format!("{whole}{fraction:0<width$}", width = scale as usize);
    let value: i128 = padded.parse().unwrap();
    if negative { -value } else { value }
}

/// A discharge's draw on one charge: when, which battery, the charge's time, the energy and both
/// prices in their scales, and the charge cost, discharge value and difference at the product's.
type Match = (String, String, String, i128, i128, i128, i128, i128, i128);

/// The battery cycles CSV's rows, as numbers in their scales.
fn cycle_rows(csv: &str) -> Vec<Match> {
    csv.lines()
        .skip(1)
        .map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            (
                cells[0].to_owned(),
                cells[1].to_owned(),
                cells[2].to_owned(),
                fixed(cells[3], QUANTITY_SCALE),
                fixed(cells[4], PRICE_SCALE),
                fixed(cells[5], PRICE_SCALE),
                fixed(cells[6], PRODUCT_SCALE),
                fixed(cells[7], PRODUCT_SCALE),
                fixed(cells[8], PRODUCT_SCALE),
            )
        })
        .collect()
}

/// FIFO worked out one flow at a time from the battery flows' rows (time, battery, site, energy,
/// price, value), keeping the matches of discharges in `period`: each battery's charges in a
/// queue, and each discharge drawing from the front until it is used up.
fn fifo(flows: &str, period: (&str, &str)) -> Vec<Match> {
    struct Charge {
        charged_at: String,
        left: i128,
        price: i128,
    }
    let mut charges: BTreeMap<String, VecDeque<Charge>> = BTreeMap::new();
    let mut matches = Vec::new();
    for line in flows.lines().skip(1) {
        let cells: Vec<&str> = line.split(',').collect();
        let (at, battery) = (cells[0].to_owned(), cells[1].to_owned());
        let energy = fixed(cells[3], QUANTITY_SCALE);
        let price = fixed(cells[4], PRICE_SCALE);
        let queue = charges.entry(battery.clone()).or_default();
        if energy > 0 {
            queue.push_back(Charge {
                charged_at: at,
                left: energy,
                price,
            });
            continue;
        }
        let mut to_draw = -energy;
        while to_draw > 0 {
            let charge = queue
                .front_mut()
                .expect("a discharge never exceeds the battery's charge");
            let drawn = charge.left.min(to_draw);
            charge.left -= drawn;
            to_draw -= drawn;
            let in_period = at.as_str() >= period.0 && at.as_str() < period.1;
            if in_period {
                let (cost, value) = (drawn * charge.price, drawn * price);
                matches.push((
                    at.clone(),
                    battery.clone(),
                    charge.charged_at.clone(),
                    drawn,
                    charge.price,
                    price,
                    cost,
                    value,
                    value - cost,
                ));
            }
            if charge.left == 0 {
                queue.pop_front();
            }
        }
    }
    matches
}

/// The order history past an Excel sheet: 1,100,000 order lines in October, every one written
/// to CSV, the workbook going on to a second sheet, and each customer's last running total
/// their sum. Needs the MongoDB test server for the customers. Slow: a debug build takes
/// minutes, so it is run by hand before a release.
#[tokio::test]
#[ignore = "slow: writes 1,100,000 rows to CSV and Excel; run with --ignored"]
async fn the_order_history_writes_past_a_million_rows() {
    const LINES: i64 = 1_100_000;
    let secrets = Arc::new(MemorySecrets::default());
    let Some(crm) = crm(&secrets).await else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let shop = shop(folder.path());
    let ConnectionConfig::Sqlite(config) = &shop.config else {
        unreachable!("shop() makes a SQLite data source");
    };
    let database = rusqlite::Connection::open(&config.path).unwrap();
    let october_lines = || -> i64 {
        database
            .query_row(
                "SELECT count(*) FROM order_lines WHERE ordered_on >= '2026-10-01' \
                 AND ordered_on < '2026-11-01'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    // Lines on the October days, each in whole cents, so SQLite sums them exactly.
    database
        .execute_batch(&format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {})
             INSERT INTO order_lines (order_no, product_id, ordered_on, customer_id, quantity,
                                      amount)
             SELECT 100000 + i / 2, i % 7 + 1,
                    date('2026-10-01', '+' || (i % 31) || ' days'), printf('cust-%02d', i % 12 + 1),
                    1, (i % 9973) / 100.0
             FROM n",
            LINES - october_lines()
        ))
        .unwrap();
    let in_october = u64::try_from(october_lines()).unwrap();
    assert!(in_october > 1_048_576, "{in_october}");
    let mut sums = database
        .prepare(
            "SELECT customer_id, SUM(CAST(round(amount * 100) AS INTEGER)) \
             FROM order_lines \
             WHERE ordered_on >= '2026-10-01' AND ordered_on < '2026-11-01' \
             GROUP BY customer_id",
        )
        .unwrap();
    let expected: BTreeMap<String, i128> = sums
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?)))
        .unwrap()
        .map(|row| {
            let (customer, cents) = row.unwrap();
            (customer, i128::from(cents))
        })
        .collect();

    run_example(
        "order-history",
        OCTOBER,
        &[shop, crm],
        secrets,
        folder.path(),
    )
    .await;
    let csv = std::fs::read_to_string(folder.path().join("order-history-2026-10.csv")).unwrap();
    let mut last: BTreeMap<String, i128> = BTreeMap::new();
    let mut rows = 0_u64;
    for line in csv.lines().skip(1) {
        rows += 1;
        let cells: Vec<&str> = line.split(',').collect();
        let total = cells.last().unwrap();
        last.insert(cells[2].to_owned(), fixed(total, 2));
    }
    assert_eq!(rows, in_october);
    assert_eq!(last, expected);
    let book: calamine::Xlsx<_> =
        calamine::open_workbook(folder.path().join("order-history-2026-10.xlsx")).unwrap();
    assert_eq!(book.sheet_names(), ["Order history", "Order history 2"]);
}

// The cookbook in the manual (`docs/cookbook.md`, D10): its sample shop on PostgreSQL, the
// files its recipes copy from `examples/cookbook/`, and the includes that put those files on
// its pages.

fn cookbook() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cookbook")
}

/// The cookbook's PostgreSQL shop, on a database of the test server of its own.
struct CookbookShop {
    /// The data source `shop`, with its password in the secrets it was made with.
    data_source: DataSource,
    /// The database's settings, to connect as another user.
    config: PostgresConfig,
    password: Password,
}

/// The cookbook's PostgreSQL shop, made afresh by `shop-postgres.sql` in the test server's
/// database `database`, whose search path starts at the schema `shop`, so the example
/// reports' unqualified `products` and `order_lines` read it. Each test names a database of
/// its own, so tests running at once don't drop each other's, and the schema `shop` that
/// `just shop` loads into the `dbrover` database is never touched. The database is dropped
/// first, in case an earlier run stopped halfway.
async fn cookbook_shop(secrets: &MemorySecrets, database: &str) -> Option<CookbookShop> {
    let server = postgres_test_server()?;
    let mut admin =
        dbrover_driver_postgres::connect(&server.config, Some(&server.password), Route::Direct)
            .await
            .unwrap();
    for statement in [
        format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"),
        format!("CREATE DATABASE {database}"),
        format!("ALTER DATABASE {database} SET search_path = shop, public"),
    ] {
        execute(&mut admin, &statement).await;
    }
    let mut config = server.config.clone();
    database.clone_into(&mut config.server.database);
    let mut shop = dbrover_driver_postgres::connect(&config, Some(&server.password), Route::Direct)
        .await
        .unwrap();
    run_script_file(
        &mut shop,
        &cookbook().join("shop-postgres.sql"),
        QueryLanguage::Sql(Dialect::Postgres),
    )
    .await;
    let data_source = data_source("shop", ConnectionConfig::Postgres(config.clone()));
    secrets
        .set(data_source.id, Secret::Database, &server.password)
        .unwrap();
    Some(CookbookShop {
        data_source,
        config,
        password: server.password,
    })
}

/// Runs `statement` on `connection` to its end, panicking on an error.
async fn execute(connection: &mut dyn Connection, statement: &str) {
    connection
        .execute(statement)
        .await
        .unwrap_or_else(|error| panic!("{statement}: {error}"))
        .finish()
        .await
        .unwrap_or_else(|error| panic!("{statement}: {error}"));
}

/// Needs the PostgreSQL test server. The cookbook's PostgreSQL shop holds the SQLite shop's
/// rows, so a report gives the same file on either.
#[tokio::test]
async fn the_cookbook_postgres_shop_gives_the_sqlite_shops_sales() {
    let secrets = Arc::new(MemorySecrets::default());
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_sales").await else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    run_example(
        "sales-by-category",
        OCTOBER,
        &[shop.data_source],
        secrets,
        folder.path(),
    )
    .await;
    compare(folder.path(), "sales-by-category-2026-10.csv");
}

/// The CI recipe's data sources load, with the fixture's path a placeholder.
#[test]
fn the_cookbook_ci_data_sources_load() {
    let data_sources = dbrover_store::DataSourceFile::new(
        cookbook().join("test-a-report").join("data_sources.toml"),
    )
    .load()
    .unwrap();
    let [shop] = data_sources.as_slice() else {
        panic!("not one data source: {data_sources:?}");
    };
    assert_eq!(shop.name, "shop");
    assert_eq!(shop.config.to_string(), "${SHOP_DB} (read-only)");
}

#[test]
fn the_cookbook_data_sources_load() {
    let data_sources = dbrover_store::DataSourceFile::new(cookbook().join("data_sources.toml"))
        .load()
        .unwrap();
    let names: Vec<&str> = data_sources
        .iter()
        .map(|source| source.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["shop", "shop-postgres", "shop-via-ssh", "crm", "lake"]
    );
}

/// An include on one of the cookbook's pages: `{{#include path}}` or
/// `{{#include path:anchor}}`, with `path` relative to the page.
struct Include {
    page: PathBuf,
    path: PathBuf,
    anchor: Option<String>,
}

/// The `{{#include …}}`s on `page`, each of which must start its line. A line range (`:3:7`)
/// isn't an anchor; the cookbook uses anchors only, so a range is read as one and fails, which
/// is meant.
fn includes(page: &Path) -> Vec<Include> {
    const OPEN: &str = "{{#include ";
    let text = std::fs::read_to_string(page).unwrap();
    let folder = page.parent().unwrap();
    let mut found = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find(OPEN) {
        let after = &rest[start + OPEN.len()..];
        let end = after
            .find("}}")
            .unwrap_or_else(|| panic!("{}: an include isn't closed", page.display()));
        let line_start = text[..text.len() - rest.len() + start]
            .rfind('\n')
            .map_or(0, |newline| newline + 1);
        // mdBook pastes the file's lines as they are, so an include indented under a list
        // item leaves every line after the first outside the item's code block.
        assert_eq!(
            line_start,
            text.len() - rest.len() + start,
            "{}: an include is indented; start it at the line's beginning",
            page.display()
        );
        let target = after[..end].trim();
        let (path, anchor) = match target.split_once(':') {
            Some((path, anchor)) => (path, Some(anchor.to_owned())),
            None => (target, None),
        };
        found.push(Include {
            page: page.to_owned(),
            path: folder.join(path),
            anchor,
        });
        rest = &after[end..];
    }
    found
}

/// Every Markdown page under `folder`, however deep.
fn pages(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = VecDeque::from([folder.to_owned()]);
    while let Some(folder) = folders.pop_front() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push_back(path);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                found.push(path);
            }
        }
    }
    found
}

/// mdBook 0.5 builds a page whose include names a missing file, logging an error, and includes
/// nothing for an anchor the file doesn't have, silently; this test fails instead.
#[test]
fn every_include_in_the_cookbook_resolves() {
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../book/src/cookbook");
    for include in pages(&book).iter().flat_map(|page| includes(page)) {
        let page = include.page.display();
        let text = std::fs::read_to_string(&include.path)
            .unwrap_or_else(|error| panic!("{page}: {}: {error}", include.path.display()));
        let Some(anchor) = include.anchor else {
            continue;
        };
        let begin = format!("ANCHOR: {anchor}");
        let end = format!("ANCHOR_END: {anchor}");
        let inside = text
            .split_once(&begin)
            .and_then(|(_, after)| after.split_once(&end))
            .map(|(inside, _)| inside)
            .unwrap_or_else(|| panic!("{page}: no anchor {anchor} in {}", include.path.display()));
        // `inside` starts with the rest of the ANCHOR line and ends with the comment marker
        // before ANCHOR_END; what mdBook includes is the whole lines between.
        let lines: Vec<&str> = inside.lines().collect();
        let included = lines
            .get(1..lines.len().saturating_sub(1))
            .unwrap_or_default();
        assert!(
            included.iter().any(|line| !line.trim().is_empty()),
            "{page}: the anchor {anchor} in {} is empty",
            include.path.display()
        );
    }
}

/// Every row `sql` returns on `connection`, as text.
async fn rows_of(connection: &mut dyn Connection, sql: &str) -> Vec<Vec<Option<String>>> {
    let mut cursor = connection
        .execute(sql)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
    let mut rows = Vec::new();
    while !cursor.is_exhausted() {
        rows.extend(cursor.next_page(100).await.unwrap());
    }
    cursor.finish().await.unwrap();
    rows
}

/// The configuration recipes' data sources load as the recipes say: a password command for
/// each password store, and production careful with a read-only twin for reports.
#[test]
fn the_cookbook_configuration_data_sources_load() {
    let data_sources = dbrover_store::DataSourceFile::new(cookbook().join("configuration.toml"))
        .load()
        .unwrap();
    let summary: Vec<(&str, SafetyLevel, bool)> = data_sources
        .iter()
        .map(|source| {
            (
                source.name.as_str(),
                source.safety,
                source.config.password_command().is_some(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("shop-postgres (keychain item)", SafetyLevel::Normal, true),
            ("shop-postgres (secret service)", SafetyLevel::Normal, true),
            ("shop-production", SafetyLevel::Careful, false),
            ("shop-production (reports)", SafetyLevel::ReadOnly, false),
        ]
    );
}

/// The dump recipe's saved dump loads, for the shop's schema of the cookbook's shop-postgres.
#[test]
fn the_cookbook_saved_dump_loads() {
    let dumps = dbrover_store::SavedDumpsFile::new(cookbook().join("dumps.toml"))
        .load()
        .unwrap();
    let [dump] = dumps.as_slice() else {
        panic!("not one saved dump: {dumps:?}");
    };
    let shop_postgres = dbrover_store::DataSourceFile::new(cookbook().join("data_sources.toml"))
        .load()
        .unwrap()
        .into_iter()
        .find(|source| source.name == "shop-postgres")
        .unwrap();
    assert_eq!(dump.data_source, shop_postgres.id);
    assert_eq!(dump.schemas, ["shop"]);
}

/// The cloud recipes' data sources load as the recipes describe them.
#[test]
fn the_cookbook_cloud_data_sources_load() {
    let data_sources = dbrover_store::DataSourceFile::new(cookbook().join("cloud.toml"))
        .load()
        .unwrap();
    let shown: Vec<String> = data_sources
        .iter()
        .map(|source| format!("{}: {}", source.name, source.config))
        .collect();
    assert_eq!(
        shown,
        [
            "shop on RDS: reader@shop.cluster-ro-c1a2b3c4d5e6.eu-west-1.rds.amazonaws.com:5432/shop",
            "shop on BigQuery: BigQuery project shop-analytics, dataset shop, in EU",
            "bigquery-emulator: BigQuery project dbrover, dataset shop at http://localhost:59050 (emulator)",
            "shop on Snowflake: Snowflake myorg-shop as REPORTS, warehouse REPORTS_XS",
            "shop on Databricks: Databricks dbc-a1b2c3d4-e5f6.cloud.databricks.com, warehouse abc123def456",
        ]
    );
    for source in &data_sources[1..] {
        assert!(source.config.cost_guard().is_some(), "{}", source.name);
    }
}

/// The export a teammate imports keeps its placeholders, and its data sources are in the
/// project it brings.
#[test]
fn the_cookbook_team_export_imports() {
    let incoming =
        dbrover_store::read_export(&cookbook().join("team-data-sources.toml"), None).unwrap();
    let [project] = incoming.projects.as_slice() else {
        panic!("not one project: {:?}", incoming.projects);
    };
    assert_eq!(incoming.data_sources.len(), 2);
    for source in &incoming.data_sources {
        assert_eq!(source.project, Some(project.id), "{}", source.name);
        let server = source.config.server().unwrap();
        assert_eq!(server.host, "${SHOP_HOST}", "{}", source.name);
    }
}

/// Needs the PostgreSQL test server, where it makes the login `shop_reader` with the
/// recipe's script. The login reads the shop and may change none of it.
#[tokio::test]
async fn the_cookbook_read_only_login_reads_and_changes_nothing() {
    let secrets = MemorySecrets::default();
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_login").await else {
        return;
    };
    let mut admin =
        dbrover_driver_postgres::connect(&shop.config, Some(&shop.password), Route::Direct)
            .await
            .unwrap();
    // The login is the server's, not the database's: one from an earlier run goes first. A
    // login that still holds privileges in another database (from walking the recipe through
    // on `just shop`'s data) can't be dropped, and this says so.
    execute(&mut admin, "DROP ROLE IF EXISTS shop_reader").await;
    run_script_file(
        &mut admin,
        &cookbook().join("read-only-login.sql"),
        QueryLanguage::Sql(Dialect::Postgres),
    )
    .await;

    let mut config = shop.config.clone();
    "shop_reader".clone_into(&mut config.server.user);
    let mut reader = dbrover_driver_postgres::connect(
        &config,
        Some(&Password::new("shop-reader")),
        Route::Direct,
    )
    .await
    .unwrap();
    assert_eq!(
        rows_of(&mut reader, "SELECT count(*) FROM shop.order_lines").await,
        [[Some("720".to_owned())]]
    );
    let refused = match reader.execute("UPDATE shop.products SET price = 0").await {
        Err(error) => Some(dbrover_core::describe_error(&error)),
        Ok(cursor) => cursor
            .finish()
            .await
            .err()
            .map(|error| dbrover_core::describe_error(&error)),
    };
    assert!(
        refused
            .as_deref()
            .is_some_and(|error| error.contains("permission denied")),
        "{refused:?}"
    );
    drop(reader);
    execute(&mut admin, "DROP OWNED BY shop_reader").await;
    execute(&mut admin, "DROP ROLE shop_reader").await;
}

/// The part of `text` between `ANCHOR: name` and `ANCHOR_END: name`, as mdBook includes it:
/// the whole lines between the two marker lines. `None` without both markers.
fn anchored(text: &str, name: &str) -> Option<String> {
    let begin = format!("ANCHOR: {name}");
    let end = format!("ANCHOR_END: {name}");
    let (_, after) = text.split_once(&begin)?;
    let (inside, _) = after.split_once(&end)?;
    let lines: Vec<&str> = inside.lines().collect();
    let included = lines.get(1..lines.len().saturating_sub(1))?;
    Some(included.join("\n"))
}

/// The SQL a recipe shows under `anchor` in `file`, with each `:name` of `values` written in as
/// a quoted string, as DbRover's PostgreSQL consoles send a parameter's value.
fn recipe_sql(file: &str, anchor: &str, values: &[(&str, &str)]) -> String {
    let text = std::fs::read_to_string(cookbook().join(file)).unwrap();
    let mut sql = anchored(&text, anchor).unwrap_or_else(|| panic!("no {anchor} in {file}"));
    for (name, value) in values {
        sql = sql.replace(&format!(":{name}"), &format!("'{value}'"));
    }
    sql.trim().trim_end_matches(';').to_owned()
}

/// Whether `rows` are, as CSV, `expected/<name>.csv` beside the cookbook's files: the rows the
/// recipe's "What you should see" shows. `DBROVER_UPDATE_EXPECTED=1` writes the file instead.
fn compare_rows(rows: &[Vec<Option<String>>], name: &str) {
    let written: String = rows
        .iter()
        .map(|row| {
            let cells: Vec<&str> = row
                .iter()
                .map(|cell| cell.as_deref().unwrap_or(""))
                .collect();
            format!("{}\n", cells.join(","))
        })
        .collect();
    let path = cookbook().join("expected").join(format!("{name}.csv"));
    if std::env::var_os("DBROVER_UPDATE_EXPECTED").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &written).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        written == expected,
        "{name}'s rows differ from {}; run with DBROVER_UPDATE_EXPECTED=1 if that is meant:\n{written}",
        path.display()
    );
}

/// Needs the PostgreSQL test server. The querying recipes' queries give the rows their pages
/// show.
#[tokio::test]
async fn the_cookbook_queries_give_the_rows_their_recipes_show() {
    let secrets = MemorySecrets::default();
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_queries").await else {
        return;
    };
    let mut connection =
        dbrover_driver_postgres::connect(&shop.config, Some(&shop.password), Route::Direct)
            .await
            .unwrap();
    let october = [
        ("customer", "cust-03"),
        ("since", "2026-10-01"),
        ("until", "2026-11-01"),
    ];
    for (file, values, expected) in [
        ("top-customers.sql", &[][..], "top-customers"),
        ("customer-orders.sql", &october[..], "customer-orders"),
        ("slow-query.sql", &[][..], "slow-query"),
    ] {
        let rows = rows_of(&mut connection, &recipe_sql(file, "query", values)).await;
        compare_rows(&rows, expected);
    }
}

/// Needs the PostgreSQL test server. The migration recipe's `shop-next.sql` makes the release's
/// schema beside the shop: its four tables, empty, and the index the release adds.
#[tokio::test]
async fn the_cookbook_next_schema_loads_beside_the_shop() {
    let secrets = MemorySecrets::default();
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_next").await else {
        return;
    };
    let mut connection =
        dbrover_driver_postgres::connect(&shop.config, Some(&shop.password), Route::Direct)
            .await
            .unwrap();
    run_script_file(
        &mut connection,
        &cookbook().join("shop-next.sql"),
        QueryLanguage::Sql(Dialect::Postgres),
    )
    .await;
    let rows = rows_of(
        &mut connection,
        "SELECT (SELECT count(*) FROM information_schema.tables \
                 WHERE table_schema = 'shop_next')::text, \
                (SELECT count(*) FROM pg_indexes \
                 WHERE schemaname = 'shop_next' AND indexname = 'visits_customer_id')::text",
    )
    .await;
    assert_eq!(rows, [[Some("4".to_owned()), Some("1".to_owned())]]);
}

/// The scans in `step` and the steps under it, as `operation target`: `Seq Scan on visits`.
fn scans(step: &dbrover_plan::Step) -> Vec<String> {
    let own = step.operation.contains("Scan").then(|| {
        format!(
            "{} {}",
            step.operation,
            step.target.as_deref().unwrap_or("")
        )
    });
    own.into_iter()
        .chain(step.children.iter().flat_map(scans))
        .collect()
}

/// Needs the PostgreSQL test server. The slow query reads every page view until the recipe's
/// index is made, and then reads the index.
#[tokio::test]
async fn the_cookbook_slow_query_reads_the_index_once_it_is_made() {
    let secrets = MemorySecrets::default();
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_plan").await else {
        return;
    };
    let mut connection =
        dbrover_driver_postgres::connect(&shop.config, Some(&shop.password), Route::Direct)
            .await
            .unwrap();
    let explain = format!(
        "EXPLAIN (FORMAT JSON) {}",
        recipe_sql("slow-query.sql", "query", &[])
    );
    let plan_scans = async |connection: &mut dyn Connection| {
        let rows = rows_of(connection, &explain).await;
        let json = rows[0][0].clone().unwrap();
        scans(
            &dbrover_plan::PlanFormat::PostgresJson
                .parse(&json)
                .unwrap()
                .root,
        )
    };
    let before = plan_scans(&mut connection).await;
    // `Parallel Seq Scan` where the server has workers to spare, which differs by machine.
    assert!(
        !before.is_empty()
            && before
                .iter()
                .all(|scan| scan.ends_with("Seq Scan on visits")),
        "{before:?}"
    );
    execute(&mut connection, &recipe_sql("slow-query.sql", "index", &[])).await;
    let after = plan_scans(&mut connection).await;
    assert!(
        after
            .iter()
            .any(|scan| scan.contains("visits_customer_time"))
            && after.iter().all(|scan| !scan.starts_with("Seq Scan")),
        "{after:?}"
    );
}

/// The cookbook's "lake" data source, with the MinIO test server's secret key in `secrets`;
/// `None`, with a note, when MinIO isn't there.
fn cookbook_lake(secrets: &MemorySecrets) -> Option<DataSource> {
    if std::env::var_os("DBROVER_TEST_S3_URL").is_none() {
        eprintln!("skipping: DBROVER_TEST_S3_URL is not set");
        return None;
    }
    let lake = dbrover_store::DataSourceFile::new(cookbook().join("data_sources.toml"))
        .load()
        .unwrap()
        .into_iter()
        .find(|source| source.name == "lake")
        .unwrap();
    secrets
        .set(lake.id, Secret::Database, &Password::new("dbrover-test"))
        .unwrap();
    Some(lake)
}

/// Needs MinIO. The S3 recipe's query, on the cookbook's own "lake" data source, gives the
/// rows the recipe shows.
#[tokio::test]
async fn the_cookbook_bucket_query_gives_the_rows_its_recipe_shows() {
    let secrets = Arc::new(MemorySecrets::default());
    let Some(lake) = cookbook_lake(&secrets) else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let secrets: Arc<dyn SecretStore> = secrets;
    let mut connection = dbrover_engine::open_data_source(
        &lake,
        SourceAccess {
            secrets: &secrets,
            tunnels: &Tunnels::new(folder.path().join("known_hosts")),
            commands: &PasswordCommands::new(TrustedCommands::default(), Arc::new(ProcessRunner)),
            settings: &SettingsCheck::as_they_are(),
        },
    )
    .await
    .unwrap();
    let rows = rows_of(
        connection.as_mut(),
        &recipe_sql("parquet-in-s3.sql", "query", &[]),
    )
    .await;
    compare_rows(&rows, "parquet-in-s3");
}

/// Needs the PostgreSQL test server and MinIO. The archive report reads January to August from
/// the bucket, with the cookbook's own "lake" data source, and September on from PostgreSQL.
#[tokio::test]
async fn the_cookbook_archive_report_matches_its_checked_in_file() {
    let secrets = Arc::new(MemorySecrets::default());
    let Some(lake) = cookbook_lake(&secrets) else {
        return;
    };
    let Some(shop) = cookbook_shop(&secrets, "dbrover_cookbook_archive").await else {
        return;
    };
    let shop_postgres = DataSource {
        name: "shop-postgres".to_owned(),
        ..shop.data_source
    };
    let folder = tempfile::tempdir().unwrap();
    run_report_file(
        &cookbook().join("reports").join("sales-this-year.toml"),
        &[],
        &[shop_postgres, lake],
        secrets,
        folder.path(),
    )
    .await;
    compare_with(
        &cookbook().join("expected"),
        folder.path(),
        "sales-this-year-2026.csv",
    );
}
