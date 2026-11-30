//! Generated DDL (W20) through the engine, on the PostgreSQL test server: a schema read as its
//! models, written without the columns the rules leave out, and run into a new schema that
//! then holds the same tables apart from what was left out; and Copy DDL writing a generated
//! column as one.

use dbrover_core::{ColumnKind, DdlRules};
use dbrover_schema::Schema;
use dbrover_sql::generate::{
    GenerateOptions, Generation, LeftOut, Naming, Scope, TableModel, generate,
};

use super::*;

fn load_scope(engine: &mut TestEngine, data_source: DataSourceId, path: CatalogPath) -> Scope {
    engine.send(Command::LoadDdlScope {
        data_source,
        path: path.clone(),
    });
    loop {
        match engine.next_event() {
            Event::DdlScopeLoaded {
                path: loaded,
                result,
                ..
            } if loaded == path => return result.expect("the scope's models"),
            Event::SessionChanged { .. } => {}
            other => panic!("expected DdlScopeLoaded, got {other:?}"),
        }
    }
}

fn read_schema(engine: &mut TestEngine, data_source: DataSourceId, schema: &str) -> Schema {
    engine.send(Command::DescribeSchema {
        data_source,
        schema: schema.to_owned(),
    });
    loop {
        match engine.next_event() {
            Event::SchemaDescribed {
                schema: described,
                result,
                ..
            } if described == schema => return result.expect("the schema"),
            Event::SessionChanged { .. } => {}
            other => panic!("expected SchemaDescribed, got {other:?}"),
        }
    }
}

fn columns(schema: &Schema, table: &str) -> Vec<String> {
    schema.tables[table]
        .spec
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect()
}

#[test]
fn generates_a_postgres_schema_without_ruled_out_columns_that_runs() {
    let Some(server) = postgres_test_server() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let postgres = data_source("postgres", ConnectionConfig::Postgres(server.config));
    save(&mut engine, &postgres, Some(server.password));
    let source = unique("dbrover_w20", &postgres);
    let copy = format!("{source}_copy");
    let created = apply(
        &mut engine,
        postgres.id,
        vec![
            format!("CREATE SCHEMA {source}"),
            format!("CREATE SCHEMA {copy}"),
            format!(
                "CREATE TABLE {source}.customers (tenant_id integer NOT NULL, id integer NOT NULL, \
                 name text, _loaded_at timestamptz DEFAULT now(), PRIMARY KEY (tenant_id, id))"
            ),
            format!(
                "CREATE TABLE {source}.orders (tenant_id integer NOT NULL, id integer NOT NULL, \
                 customer_id integer NOT NULL, n serial, subtotal numeric(12, 2) NOT NULL, \
                 total numeric(12, 2) GENERATED ALWAYS AS (subtotal * 1.2) STORED, \
                 _loaded_at timestamptz, PRIMARY KEY (tenant_id, id), \
                 CONSTRAINT orders_customer_fk FOREIGN KEY (tenant_id, customer_id) \
                   REFERENCES {source}.customers (tenant_id, id), \
                 CONSTRAINT orders_subtotal_check CHECK (subtotal >= 0))"
            ),
            format!("CREATE INDEX orders_customer_idx ON {source}.orders (customer_id)"),
            format!("CREATE INDEX orders_tenant_idx ON {source}.orders (tenant_id)"),
            format!("COMMENT ON TABLE {source}.orders IS 'Customers'' orders'"),
            format!("COMMENT ON COLUMN {source}.orders.total IS 'with tax'"),
            format!(
                "CREATE VIEW {source}.by_tenant AS SELECT tenant_id, count(*) AS orders \
                 FROM {source}.orders GROUP BY tenant_id"
            ),
            format!("CREATE VIEW {source}.totals AS SELECT id, total FROM {source}.orders"),
        ],
    );
    assert_eq!(created, Ok(()));
    let schema_path = default_schema(&postgres)
        .parent()
        .unwrap()
        .child(NodeKind::Schema, source.clone());

    let orders = schema_path
        .child(NodeKind::Folder(FolderKind::Tables), "tables")
        .child(NodeKind::Table, "orders");
    let copied = load_ddl(&mut engine, postgres.id, orders);
    assert!(
        copied.contains("total numeric(12,2) GENERATED ALWAYS AS ((subtotal * 1.2)) STORED")
            || copied.contains("total numeric(12,2) GENERATED ALWAYS AS (subtotal * 1.2) STORED"),
        "{copied}"
    );
    assert!(!copied.contains("DEFAULT (subtotal"), "{copied}");

    let scope = load_scope(&mut engine, postgres.id, schema_path);
    let names: Vec<&str> = scope
        .tables
        .iter()
        .map(|table| table.name().name.as_str())
        .collect();
    assert_eq!(names, ["customers", "orders"], "customers comes first");
    assert_eq!(scope.views.len(), 2);
    let TableModel::Catalog(orders) = &scope.tables[1] else {
        panic!("PostgreSQL's tables are written from the catalog");
    };
    assert_eq!(orders.sequences.len(), 1);
    assert_eq!(orders.indexes.len(), 2);
    assert!(
        orders.details.iter().any(|detail| {
            detail.name == "total" && detail.kinds.contains(&ColumnKind::Computed)
        })
    );

    let rules = DdlRules {
        leave_out: vec!["_*".into(), "tenant_id".into()],
        ..DdlRules::default()
    };
    let choices = BTreeMap::new();
    let generated = generate(
        &Generation {
            tables: &scope.tables,
            views: &scope.views,
            rules: &rules,
            choices: &choices,
            options: GenerateOptions {
                naming: Naming::Bare,
                ..GenerateOptions::TAB
            },
        },
        Dialect::Postgres,
    );
    let listed: Vec<String> = generated.left_out.iter().map(ToString::to_string).collect();
    for expected in [
        "customers: written without its primary key, which names tenant_id",
        "orders: written without its primary key, which names tenant_id",
        "orders: foreign key orders_customer_fk, which names tenant_id",
        "orders: index orders_tenant_idx, which names tenant_id",
        "view by_tenant reads orders.tenant_id; written as the server keeps it",
    ] {
        assert!(
            listed.iter().any(|item| item == expected),
            "{expected} in {listed:?}"
        );
    }
    assert!(
        !listed.iter().any(|item| item.starts_with("view totals")),
        "{listed:?}"
    );

    // The flagged view still names `tenant_id`, so the copy is run without it.
    let mut statements = vec![format!("SET LOCAL search_path TO {copy}")];
    statements.extend(
        split_statements(&generated.text, Dialect::Postgres)
            .into_iter()
            .map(|range| generated.text[range].to_owned())
            .filter(|statement| !statement.contains("VIEW by_tenant")),
    );
    let ran = apply(&mut engine, postgres.id, statements);
    let source_schema = read_schema(&mut engine, postgres.id, &source);
    let copy_schema = read_schema(&mut engine, postgres.id, &copy);
    let cleaned = apply(
        &mut engine,
        postgres.id,
        vec![
            format!("DROP SCHEMA {copy} CASCADE"),
            format!("DROP SCHEMA {source} CASCADE"),
        ],
    );
    assert_eq!(ran, Ok(()), "{}", generated.text);
    assert_eq!(cleaned, Ok(()));
    let without = |schema: &Schema, table: &str| -> Vec<String> {
        columns(schema, table)
            .into_iter()
            .filter(|column| column != "tenant_id" && !column.starts_with('_'))
            .collect()
    };
    for table in ["customers", "orders"] {
        assert_eq!(
            columns(&copy_schema, table),
            without(&source_schema, table),
            "{table}"
        );
    }
    assert_eq!(
        copy_schema.indexes.keys().collect::<Vec<_>>(),
        ["orders_customer_idx"]
    );
    assert!(copy_schema.views.contains_key("totals"));
    assert!(generated.left_out.iter().any(LeftOut::is_warning));
    engine.shut_down();
}

#[test]
fn copy_ddl_follows_the_rules_and_says_what_they_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let database = dir.path().join("shop.db");
    let stored = "CREATE TABLE orders (\n  id INTEGER PRIMARY KEY,\n  _batch TEXT,\n  total REAL,\n  UNIQUE (_batch, id)\n)";
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch(stored)
        .unwrap();
    let shop = sqlite_data_source(database);
    save(&mut engine, &shop, None);
    let path = CatalogPath::root()
        .child(NodeKind::Schema, "main")
        .child(NodeKind::Folder(FolderKind::Tables), "tables")
        .child(NodeKind::Table, "orders");
    let copy = |engine: &mut TestEngine, rules: DdlRules| {
        engine.send(Command::LoadDdl {
            data_source: shop.id,
            path: path.clone(),
            rules,
        });
        loop {
            match engine.next_event() {
                Event::DdlLoaded {
                    result, left_out, ..
                } => return (result.unwrap(), left_out),
                Event::SessionChanged { .. } => {}
                other => panic!("expected DdlLoaded, got {other:?}"),
            }
        }
    };
    // SQLite's definition, as Copy DDL has always copied it.
    assert_eq!(
        copy(&mut engine, DdlRules::default()),
        (format!("{stored};"), None)
    );
    let rules = DdlRules {
        leave_out: vec!["_*".into()],
        ..DdlRules::default()
    };
    assert_eq!(
        copy(&mut engine, rules),
        (
            "CREATE TABLE orders (\n  id INTEGER PRIMARY KEY,\n  total REAL\n);\n".to_owned(),
            Some("without 1 column (app's rules) and 1 more that names them".to_owned())
        )
    );
    engine.shut_down();
}

/// What the table holds, read back as the server stores it.
fn stored_columns(scope: &Scope) -> Vec<String> {
    scope.tables[0].columns(scope.dialect)
}

/// On MySQL and MariaDB, whose test login may use only its own database: tables with invisible,
/// generated, loader and (on MariaDB) period columns, and on MySQL a generated invisible
/// primary key, each generated without the hidden and system columns and the loader's, then
/// dropped and created again from what was generated, which then holds the same table without
/// them, the rest of its statement as the server wrote it.
fn check_mysql_generation(engine: &mut TestEngine, data_source: &DataSource, password: Password) {
    save(engine, data_source, Some(password));
    let prefix = unique("w20", data_source);
    let mariadb = data_source.name == "mariadb";
    let customers = format!("{prefix}_customers");
    let orders = format!("{prefix}_orders");
    let versioned = format!("{prefix}_versioned");
    let mut statements = vec![
        format!("CREATE TABLE {customers} (id int NOT NULL PRIMARY KEY, name varchar(40))"),
        format!(
            "CREATE TABLE {orders} (id int NOT NULL, customer_id int, \
             note varchar(20) INVISIBLE, subtotal int NOT NULL, \
             total int GENERATED ALWAYS AS (subtotal * 2) STORED, \
             _loaded_at datetime DEFAULT CURRENT_TIMESTAMP, \
             PRIMARY KEY (id), KEY {prefix}_loaded (_loaded_at), \
             CONSTRAINT {prefix}_customer_fk FOREIGN KEY (customer_id) \
               REFERENCES {customers} (id)) COMMENT = 'orders'"
        ),
    ];
    if mariadb {
        statements.push(format!(
            "CREATE TABLE {versioned} (id int NOT NULL PRIMARY KEY, amount int, \
             row_start TIMESTAMP(6) GENERATED ALWAYS AS ROW START, \
             row_end TIMESTAMP(6) GENERATED ALWAYS AS ROW END, \
             PERIOD FOR SYSTEM_TIME (row_start, row_end)) WITH SYSTEM VERSIONING"
        ));
    } else {
        // What `sql_generate_invisible_primary_key` adds, which the test login may not turn on
        // (it needs SESSION_VARIABLES_ADMIN): the catalog describes the two alike.
        statements.push(format!(
            "CREATE TABLE {versioned} (my_row_id bigint unsigned NOT NULL AUTO_INCREMENT \
             INVISIBLE PRIMARY KEY, at datetime, kind varchar(10))"
        ));
    }
    assert_eq!(
        apply(engine, data_source.id, statements),
        Ok(()),
        "{}",
        data_source.name
    );
    let table_path = |name: &str| {
        default_schema(data_source)
            .child(NodeKind::Folder(FolderKind::Tables), "tables")
            .child(NodeKind::Table, name)
    };
    let rules = DdlRules {
        leave_out: vec!["_*".into()],
        leave_out_kinds: [ColumnKind::Hidden, ColumnKind::System]
            .into_iter()
            .collect(),
        ..DdlRules::default()
    };
    let choices = BTreeMap::new();
    let mut results = Vec::new();
    for table in [&orders, &versioned] {
        let scope = load_scope(engine, data_source.id, table_path(table));
        let generated = generate(
            &Generation {
                tables: &scope.tables,
                views: &[],
                rules: &rules,
                choices: &choices,
                options: GenerateOptions {
                    naming: Naming::Bare,
                    ..GenerateOptions::TAB
                },
            },
            Dialect::Mysql,
        );
        let mut run = vec![format!("DROP TABLE {table}")];
        run.extend(
            split_statements(&generated.text, Dialect::Mysql)
                .into_iter()
                .map(|range| generated.text[range].to_owned()),
        );
        let ran = apply(engine, data_source.id, run);
        let again = load_scope(engine, data_source.id, table_path(table));
        results.push((generated, ran, stored_columns(&again)));
    }
    let cleaned = apply(
        engine,
        data_source.id,
        vec![
            format!("DROP TABLE {orders}"),
            format!("DROP TABLE {versioned}"),
            format!("DROP TABLE {customers}"),
        ],
    );
    let name = &data_source.name;
    let (orders_ddl, ran, columns) = &results[0];
    assert_eq!(*ran, Ok(()), "{name}: {}", orders_ddl.text);
    assert_eq!(
        columns,
        &["id", "customer_id", "subtotal", "total"],
        "{name}"
    );
    for part in [
        "GENERATED ALWAYS AS",
        "COMMENT='orders'",
        "FOREIGN KEY (`customer_id`)",
    ] {
        assert!(
            orders_ddl.text.contains(part),
            "{name}: {part} in {}",
            orders_ddl.text
        );
    }
    assert!(
        !orders_ddl.text.contains("ENGINE=InnoDB"),
        "{name}: {}",
        orders_ddl.text
    );
    let listed: Vec<String> = orders_ddl
        .left_out
        .iter()
        .map(ToString::to_string)
        .collect();
    let index = format!("{orders}: index {prefix}_loaded, which names _loaded_at");
    assert!(listed.contains(&index), "{name}: {listed:?}");
    let (versioned_ddl, ran, columns) = &results[1];
    assert_eq!(*ran, Ok(()), "{name}: {}", versioned_ddl.text);
    if mariadb {
        assert_eq!(columns, &["id", "amount"]);
        assert!(
            versioned_ddl.text.contains("PRIMARY KEY (`id`)"),
            "{}",
            versioned_ddl.text
        );
        assert!(
            !versioned_ddl.text.contains("SYSTEM"),
            "{}",
            versioned_ddl.text
        );
    } else {
        assert_eq!(columns, &["at", "kind"]);
    }
    assert_eq!(cleaned, Ok(()));
}

#[test]
fn generates_mysql_and_mariadb_tables_without_hidden_and_loader_columns() {
    let servers = mysql_test_servers();
    if servers.is_empty() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    // The MariaDB server is the one `DBROVER_TEST_MARIADB_URL` names, by its port.
    let mariadb_port = std::env::var("DBROVER_TEST_MARIADB_URL")
        .ok()
        .and_then(|url| {
            url.rsplit(':')
                .next()
                .and_then(|rest| rest.split('/').next())
                .and_then(|port| port.parse::<u16>().ok())
        });
    for (config, password) in servers {
        let name = if config.server.port.number() == mariadb_port {
            "mariadb"
        } else {
            "mysql"
        };
        let data_source = data_source(name, ConnectionConfig::Mysql(config));
        check_mysql_generation(&mut engine, &data_source, password);
    }
    engine.shut_down();
}

/// On SQL Server: a system-versioned table with hidden period columns, a computed column, a
/// comment and an index. Copy DDL writes each as what it is and recreates the table, history
/// and all; generated without the hidden and `_*` columns, it is a plain table that runs.
#[test]
fn generates_a_sql_server_table_with_and_without_its_period() {
    let Some((config, password)) = sqlserver_test_server() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let sqlserver = data_source("sqlserver", ConnectionConfig::SqlServer(config));
    save(&mut engine, &sqlserver, Some(password));
    let prefix = unique("w20", &sqlserver);
    let accounts = format!("{prefix}_accounts");
    let history = format!("{prefix}_history");
    let created = apply(
        &mut engine,
        sqlserver.id,
        vec![
            format!(
                "CREATE TABLE dbo.{accounts} (id int NOT NULL PRIMARY KEY, \
                 balance decimal(12, 2) NOT NULL, doubled AS (balance * 2) PERSISTED, \
                 _loaded_at datetime2 NULL, \
                 valid_from datetime2 GENERATED ALWAYS AS ROW START HIDDEN NOT NULL, \
                 valid_to datetime2 GENERATED ALWAYS AS ROW END HIDDEN NOT NULL, \
                 PERIOD FOR SYSTEM_TIME (valid_from, valid_to)) \
                 WITH (SYSTEM_VERSIONING = ON (HISTORY_TABLE = dbo.{history}))"
            ),
            format!(
                "CREATE INDEX {prefix}_balance ON dbo.{accounts} (balance) INCLUDE (_loaded_at)"
            ),
            format!(
                "EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'twice', \
                 @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', \
                 @level1name = N'{accounts}', @level2type = N'COLUMN', @level2name = N'doubled'"
            ),
        ],
    );
    assert_eq!(created, Ok(()));
    let path = default_schema(&sqlserver)
        .child(NodeKind::Folder(FolderKind::Tables), "tables")
        .child(NodeKind::Table, accounts.clone());
    let unversion = format!("ALTER TABLE dbo.{accounts} SET (SYSTEM_VERSIONING = OFF)");
    let drop = format!("DROP TABLE dbo.{accounts}");

    // Read before Copy DDL's copy replaces the table: Copy DDL writes no comments.
    let scope = load_scope(&mut engine, sqlserver.id, path.clone());
    let rules = DdlRules {
        leave_out: vec!["_*".into()],
        leave_out_kinds: [ColumnKind::Hidden].into_iter().collect(),
        ..DdlRules::default()
    };
    let choices = BTreeMap::new();
    let generated = generate(
        &Generation {
            tables: &scope.tables,
            views: &[],
            rules: &rules,
            choices: &choices,
            options: GenerateOptions::TAB,
        },
        Dialect::SqlServer,
    );
    let copied = load_ddl(&mut engine, sqlserver.id, path.clone());
    let mut again = vec![unversion.clone(), drop.clone()];
    again.extend(
        split_statements(&copied, Dialect::SqlServer)
            .into_iter()
            .map(|range| copied[range].to_owned()),
    );
    let recopied = apply(&mut engine, sqlserver.id, again);

    let mut plain = vec![unversion, drop.clone()];
    plain.extend(
        split_statements(&generated.text, Dialect::SqlServer)
            .into_iter()
            .map(|range| generated.text[range].to_owned()),
    );
    let ran = apply(&mut engine, sqlserver.id, plain);
    let read = load_scope(&mut engine, sqlserver.id, path);
    let cleaned = apply(
        &mut engine,
        sqlserver.id,
        vec![drop, format!("DROP TABLE dbo.{history}")],
    );

    for part in [
        "doubled AS ([balance]*(2)) PERSISTED",
        "valid_from datetime2 GENERATED ALWAYS AS ROW START HIDDEN NOT NULL",
        "PERIOD FOR SYSTEM_TIME (valid_from, valid_to)",
        "SYSTEM_VERSIONING = ON (HISTORY_TABLE = dbo.",
    ] {
        assert!(copied.contains(part), "{part} in {copied}");
    }
    assert_eq!(recopied, Ok(()), "{copied}");
    assert_eq!(ran, Ok(()), "{}", generated.text);
    assert_eq!(
        read.tables[0].columns(Dialect::SqlServer),
        ["id", "balance", "doubled"]
    );
    assert!(
        generated.text.contains("@level2name = N'doubled'"),
        "{}",
        generated.text
    );
    let listed: Vec<String> = generated.left_out.iter().map(ToString::to_string).collect();
    assert!(
        listed.contains(&format!(
            "{accounts}: index {prefix}_balance, which names _loaded_at"
        )),
        "{listed:?}"
    );
    assert!(
        listed.contains(&format!(
            "{accounts}: system versioning, which names valid_from"
        )),
        "{listed:?}"
    );
    assert_eq!(cleaned, Ok(()));
    engine.shut_down();
}

/// Generates the one table at `path` with `rules` and the tab's options, drops it, runs what
/// was generated in its place, and reads it back: what was generated, how running it went, and
/// the table's columns after.
fn regenerate(
    engine: &mut TestEngine,
    data_source: &DataSource,
    path: CatalogPath,
    rules: &DdlRules,
) -> (
    dbrover_sql::generate::Generated,
    Result<(), DdlFailure>,
    Vec<String>,
) {
    let scope = load_scope(engine, data_source.id, path.clone());
    let choices = BTreeMap::new();
    let generated = generate(
        &Generation {
            tables: &scope.tables,
            views: &[],
            rules,
            choices: &choices,
            options: GenerateOptions {
                naming: Naming::Bare,
                ..GenerateOptions::TAB
            },
        },
        scope.dialect,
    );
    let name = path
        .last()
        .map(|segment| segment.name.clone())
        .unwrap_or_default();
    let mut run = vec![format!("DROP TABLE {name}")];
    run.extend(
        split_statements(&generated.text, scope.dialect)
            .into_iter()
            .map(|range| generated.text[range].to_owned()),
    );
    let ran = apply(engine, data_source.id, run);
    let again = load_scope(engine, data_source.id, path);
    let columns = again.tables[0].columns(again.dialect);
    (generated, ran, columns)
}

#[test]
fn generates_duckdb_tables_in_order_without_computed_and_loader_columns() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let duckdb = data_source(
        "duckdb",
        ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::InMemory)),
    );
    save(&mut engine, &duckdb, None);
    let created = apply(
        &mut engine,
        duckdb.id,
        vec![
            "CREATE TABLE w20_orders (id INTEGER PRIMARY KEY, customer_id INTEGER \
             REFERENCES w20_customers (id), price DOUBLE, _batch VARCHAR, \
             doubled DOUBLE GENERATED ALWAYS AS (price * 2) VIRTUAL)"
                .to_owned(),
        ],
    );
    assert!(created.is_err(), "DuckDB needs the target first");
    let created = apply(
        &mut engine,
        duckdb.id,
        vec![
            "CREATE TABLE w20_customers (id INTEGER PRIMARY KEY, name VARCHAR)".to_owned(),
            "CREATE TABLE w20_orders (id INTEGER PRIMARY KEY, customer_id INTEGER \
             REFERENCES w20_customers (id), price DOUBLE, _batch VARCHAR, \
             doubled DOUBLE GENERATED ALWAYS AS (price * 2) VIRTUAL)"
                .to_owned(),
            "CREATE INDEX w20_batch ON w20_orders (_batch)".to_owned(),
            "COMMENT ON COLUMN w20_orders.price IS 'in euros'".to_owned(),
        ],
    );
    assert_eq!(created, Ok(()));
    let schema = default_schema(&duckdb);
    let scope = load_scope(&mut engine, duckdb.id, schema.clone());
    let names: Vec<&str> = scope
        .tables
        .iter()
        .map(|table| table.name().name.as_str())
        .collect();
    assert_eq!(names, ["w20_customers", "w20_orders"], "the target first");
    let orders = scope.tables[1].details();
    assert!(
        orders
            .iter()
            .any(|detail| detail.name == "doubled" && detail.kinds.contains(&ColumnKind::Computed))
    );

    let rules = DdlRules {
        leave_out: vec!["_*".into()],
        leave_out_kinds: [ColumnKind::Computed].into_iter().collect(),
        ..DdlRules::default()
    };
    let (generated, ran, columns) = regenerate(
        &mut engine,
        &duckdb,
        schema
            .child(NodeKind::Folder(FolderKind::Tables), "tables")
            .child(NodeKind::Table, "w20_orders"),
        &rules,
    );
    assert_eq!(ran, Ok(()), "{}", generated.text);
    assert_eq!(columns, ["id", "customer_id", "price"]);
    assert!(
        generated.text.contains("COMMENT ON COLUMN"),
        "{}",
        generated.text
    );
    let listed: Vec<String> = generated.left_out.iter().map(ToString::to_string).collect();
    assert!(
        listed.contains(&"w20_orders: index w20_batch, which names _batch".to_owned()),
        "{listed:?}"
    );
    engine.shut_down();
}

#[test]
fn generates_a_clickhouse_table_keeping_its_key_columns() {
    let Some((config, password)) = clickhouse_test_server() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let clickhouse = data_source("clickhouse", ConnectionConfig::ClickHouse(config));
    save(&mut engine, &clickhouse, Some(password));
    let hits = unique("w20_hits", &clickhouse);
    let created = apply(
        &mut engine,
        clickhouse.id,
        vec![format!(
            "CREATE TABLE {hits} (id UInt64, tenant_id UInt32, url String COMMENT 'the page', \
             domain String MATERIALIZED domain(url), _loaded_at DateTime DEFAULT now(), \
             _batch String) ENGINE = MergeTree PARTITION BY toYYYYMM(_loaded_at) \
             ORDER BY (tenant_id, id) SETTINGS index_granularity = 8192 COMMENT 'page hits'"
        )],
    );
    assert_eq!(created, Ok(()));
    let rules = DdlRules {
        leave_out: vec!["_*".into(), "tenant_id".into()],
        leave_out_kinds: [ColumnKind::Hidden].into_iter().collect(),
        ..DdlRules::default()
    };
    let path = default_schema(&clickhouse)
        .child(NodeKind::Folder(FolderKind::Tables), "tables")
        .child(NodeKind::Table, hits.clone());
    let (generated, ran, columns) = regenerate(&mut engine, &clickhouse, path, &rules);
    let cleaned = apply(
        &mut engine,
        clickhouse.id,
        vec![format!("DROP TABLE {hits}")],
    );
    assert_eq!(ran, Ok(()), "{}", generated.text);
    assert_eq!(columns, ["id", "tenant_id", "url", "_loaded_at"]);
    let listed: Vec<String> = generated.left_out.iter().map(ToString::to_string).collect();
    for expected in [
        format!("{hits}.tenant_id kept: in the sorting key"),
        format!("{hits}._loaded_at kept: in the partition key"),
        format!("{hits}.domain (rule: hidden by the engine)"),
        format!("{hits}._batch (rule: name _*)"),
    ] {
        assert!(listed.contains(&expected), "{expected} in {listed:?}");
    }
    assert!(
        generated.text.contains("ORDER BY (tenant_id, id)"),
        "{}",
        generated.text
    );
    assert!(!generated.text.contains("SETTINGS"), "{}", generated.text);
    assert_eq!(cleaned, Ok(()));
    engine.shut_down();
}

/// The milestone's exit (`docs/ddl-generation.md`). On PostgreSQL, a schema whose tables have a
/// `_loaded_at` column and `tenant_id` in a composite key generates without them under the rules
/// `_*` and `tenant_id`, lists the keys it left out, runs into a new schema, and compares equal
/// to the source with the same rules applied; Copy DDL follows the rules. On MySQL, Copy DDL
/// leaves out an invisible column and otherwise copies `SHOW CREATE TABLE`. On SQL Server, a
/// system-versioned table generates without its hidden period columns as a plain table that
/// runs. With no rules, Copy DDL copies what it did before W20.
#[test]
fn w20_exit() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let rules = DdlRules {
        leave_out: vec!["_*".into(), "tenant_id".into()],
        ..DdlRules::default()
    };
    let choices = BTreeMap::new();

    if let Some(server) = postgres_test_server() {
        let postgres = data_source("postgres", ConnectionConfig::Postgres(server.config));
        save(&mut engine, &postgres, Some(server.password));
        let source = unique("w20x", &postgres);
        let copy = format!("{source}_copy");
        let created = apply(
            &mut engine,
            postgres.id,
            vec![
                format!("CREATE SCHEMA {source}"),
                format!("CREATE SCHEMA {copy}"),
                format!(
                    "CREATE TABLE {source}.tenants_customers (tenant_id integer NOT NULL, \
                     id integer NOT NULL, name text, _loaded_at timestamptz, \
                     PRIMARY KEY (tenant_id, id))"
                ),
                format!(
                    "CREATE TABLE {source}.orders (tenant_id integer NOT NULL, id integer NOT NULL, \
                     customer_id integer, total numeric(12, 2), _loaded_at timestamptz, \
                     PRIMARY KEY (tenant_id, id), FOREIGN KEY (tenant_id, customer_id) \
                     REFERENCES {source}.tenants_customers (tenant_id, id))"
                ),
                format!("CREATE INDEX orders_total ON {source}.orders (total)"),
            ],
        );
        assert_eq!(created, Ok(()));
        let schema = default_schema(&postgres)
            .parent()
            .unwrap()
            .child(NodeKind::Schema, source.clone());
        let scope = load_scope(&mut engine, postgres.id, schema.clone());
        let generated = generate(
            &Generation {
                tables: &scope.tables,
                views: &scope.views,
                rules: &rules,
                choices: &choices,
                options: GenerateOptions {
                    naming: Naming::Bare,
                    ..GenerateOptions::TAB
                },
            },
            Dialect::Postgres,
        );
        let warnings = generated
            .left_out
            .iter()
            .filter(|item| item.is_warning())
            .count();
        let mut run = vec![format!("SET LOCAL search_path TO {copy}")];
        run.extend(
            split_statements(&generated.text, Dialect::Postgres)
                .into_iter()
                .map(|range| generated.text[range].to_owned()),
        );
        let ran = apply(&mut engine, postgres.id, run);
        let source_schema = read_schema(&mut engine, postgres.id, &source);
        let copy_schema = read_schema(&mut engine, postgres.id, &copy);
        let copied = {
            engine.send(Command::LoadDdl {
                data_source: postgres.id,
                path: schema
                    .child(NodeKind::Folder(FolderKind::Tables), "tables")
                    .child(NodeKind::Table, "orders"),
                rules: rules.clone(),
            });
            loop {
                match engine.next_event() {
                    Event::DdlLoaded {
                        result, left_out, ..
                    } => break (result.unwrap(), left_out),
                    Event::SessionChanged { .. } => {}
                    other => panic!("expected DdlLoaded, got {other:?}"),
                }
            }
        };
        let cleaned = apply(
            &mut engine,
            postgres.id,
            vec![
                format!("DROP SCHEMA {copy} CASCADE"),
                format!("DROP SCHEMA {source} CASCADE"),
            ],
        );
        assert_eq!(ran, Ok(()), "{}", generated.text);
        assert_eq!(
            warnings, 2,
            "both primary keys named tenant_id: {:?}",
            generated.left_out
        );
        let mut expected = source_schema.without_ruled_out_columns(&rules);
        expected.name = copy_schema.name.clone();
        let comparison = dbrover_schema::compare(&expected, &copy_schema).unwrap();
        assert!(comparison.is_empty(), "{}", comparison.report());
        assert!(!copied.0.contains("tenant_id"), "{}", copied.0);
        assert_eq!(
            copied.1.as_deref(),
            Some("without 2 columns (postgres's rules) and 2 more that name them")
        );
        assert_eq!(cleaned, Ok(()));
    }

    for (config, password) in mysql_test_servers() {
        let mysql = data_source("mysql", ConnectionConfig::Mysql(config));
        save(&mut engine, &mysql, Some(password));
        let table = unique("w20x_items", &mysql);
        let created = apply(
            &mut engine,
            mysql.id,
            vec![format!(
                "CREATE TABLE {table} (id int NOT NULL PRIMARY KEY, note varchar(10) INVISIBLE, \
                 price int) COMMENT = 'items'"
            )],
        );
        assert_eq!(created, Ok(()));
        let path = default_schema(&mysql)
            .child(NodeKind::Folder(FolderKind::Tables), "tables")
            .child(NodeKind::Table, table.clone());
        let as_stored = load_ddl(&mut engine, mysql.id, path.clone());
        engine.send(Command::LoadDdl {
            data_source: mysql.id,
            path,
            rules: DdlRules {
                leave_out_kinds: [ColumnKind::Hidden].into_iter().collect(),
                ..DdlRules::default()
            },
        });
        let without = loop {
            match engine.next_event() {
                Event::DdlLoaded { result, .. } => break result.unwrap(),
                Event::SessionChanged { .. } => {}
                other => panic!("expected DdlLoaded, got {other:?}"),
            }
        };
        let cleaned = apply(&mut engine, mysql.id, vec![format!("DROP TABLE {table}")]);
        assert!(as_stored.contains("INVISIBLE"), "{as_stored}");
        let expected: String = as_stored
            .lines()
            .filter(|line| !line.contains("`note`"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            without.trim_end().trim_end_matches(';'),
            expected.trim_end_matches(';')
        );
        assert_eq!(cleaned, Ok(()));
    }

    if let Some((config, password)) = sqlserver_test_server() {
        let sqlserver = data_source("sqlserver", ConnectionConfig::SqlServer(config));
        save(&mut engine, &sqlserver, Some(password));
        let table = unique("w20x_prices", &sqlserver);
        let history = format!("{table}_history");
        let created = apply(
            &mut engine,
            sqlserver.id,
            vec![format!(
                "CREATE TABLE dbo.{table} (id int NOT NULL PRIMARY KEY, amount int, \
                 valid_from datetime2 GENERATED ALWAYS AS ROW START HIDDEN NOT NULL, \
                 valid_to datetime2 GENERATED ALWAYS AS ROW END HIDDEN NOT NULL, \
                 PERIOD FOR SYSTEM_TIME (valid_from, valid_to)) \
                 WITH (SYSTEM_VERSIONING = ON (HISTORY_TABLE = dbo.{history}))"
            )],
        );
        assert_eq!(created, Ok(()));
        let path = default_schema(&sqlserver)
            .child(NodeKind::Folder(FolderKind::Tables), "tables")
            .child(NodeKind::Table, table.clone());
        let scope = load_scope(&mut engine, sqlserver.id, path.clone());
        let generated = generate(
            &Generation {
                tables: &scope.tables,
                views: &[],
                rules: &DdlRules {
                    leave_out_kinds: [ColumnKind::Hidden].into_iter().collect(),
                    ..DdlRules::default()
                },
                choices: &choices,
                options: GenerateOptions::TAB,
            },
            Dialect::SqlServer,
        );
        let mut run = vec![
            format!("ALTER TABLE dbo.{table} SET (SYSTEM_VERSIONING = OFF)"),
            format!("DROP TABLE dbo.{table}"),
        ];
        run.extend(
            split_statements(&generated.text, Dialect::SqlServer)
                .into_iter()
                .map(|range| generated.text[range].to_owned()),
        );
        let ran = apply(&mut engine, sqlserver.id, run);
        let read = load_scope(&mut engine, sqlserver.id, path);
        let cleaned = apply(
            &mut engine,
            sqlserver.id,
            vec![
                format!("DROP TABLE dbo.{table}"),
                format!("DROP TABLE dbo.{history}"),
            ],
        );
        assert_eq!(ran, Ok(()), "{}", generated.text);
        assert_eq!(read.tables[0].columns(Dialect::SqlServer), ["id", "amount"]);
        assert!(
            !generated.text.contains("SYSTEM_VERSIONING"),
            "{}",
            generated.text
        );
        assert_eq!(cleaned, Ok(()));
    }

    // With no rules, a stored statement is copied as it always was.
    let database = dir.path().join("w20.db");
    let stored = "CREATE TABLE t (id INTEGER PRIMARY KEY, _batch TEXT)";
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch(stored)
        .unwrap();
    let sqlite = sqlite_data_source(database);
    save(&mut engine, &sqlite, None);
    let path = CatalogPath::root()
        .child(NodeKind::Schema, "main")
        .child(NodeKind::Folder(FolderKind::Tables), "tables")
        .child(NodeKind::Table, "t");
    assert_eq!(load_ddl(&mut engine, sqlite.id, path), format!("{stored};"));
    engine.shut_down();
}
