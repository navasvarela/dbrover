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
