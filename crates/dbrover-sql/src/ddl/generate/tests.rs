use std::collections::{BTreeMap, BTreeSet};

use dbrover_core::{
    ColumnDetail, ColumnKind, ComputedColumn, DdlRules, PeriodColumn, RuleMatch, TableName,
    TableOptions,
};

use super::catalog::dependent;
use super::stored::{ItemKind, StoredStatement};
use super::*;
use crate::ColumnSpec;

fn column(name: &str, data_type: &str, nullable: bool) -> ColumnSpec {
    ColumnSpec {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
        nullable,
        default: None,
        identity: None,
    }
}

fn rules(names: &[&str], kinds: &[ColumnKind]) -> DdlRules {
    DdlRules {
        leave_out: names.iter().map(|name| (*name).to_owned()).collect(),
        keep: Vec::new(),
        leave_out_kinds: kinds.iter().copied().collect(),
    }
}

fn run(
    tables: &[TableModel],
    rules: &DdlRules,
    options: GenerateOptions,
    dialect: Dialect,
) -> Generated {
    let choices = BTreeMap::new();
    generate(
        &Generation {
            tables,
            views: &[],
            rules,
            choices: &choices,
            options,
        },
        dialect,
    )
}

fn detail(name: &str) -> ColumnDetail {
    ColumnDetail {
        name: name.to_owned(),
        ..ColumnDetail::default()
    }
}

/// `public.orders` on PostgreSQL: a composite key with `tenant_id`, a loader column, a
/// generated column, a unique key, a check, a foreign key and an index.
fn postgres_orders() -> CatalogTable {
    CatalogTable {
        spec: TableSpec {
            name: ObjectName::new(Some("public"), "orders"),
            columns: vec![
                column("tenant_id", "integer", false),
                column("id", "bigint", false),
                column("customer_id", "bigint", false),
                column("subtotal", "numeric(12,2)", false),
                column("total", "numeric(12,2)", true),
                column("_loaded_at", "timestamp with time zone", true),
            ],
            primary_key: vec!["tenant_id".into(), "id".into()],
            unique_keys: Vec::new(),
            foreign_keys: Vec::new(),
            checks: Vec::new(),
        },
        details: vec![ColumnDetail {
            name: "total".into(),
            kinds: [ColumnKind::Computed].into_iter().collect(),
            computed: Some(ComputedColumn {
                expression: "subtotal * 1.2".into(),
                stored: true,
            }),
            comment: Some("with tax".into()),
            ..ColumnDetail::default()
        }],
        options: TableOptions {
            comment: Some("Customers' orders".into()),
            partition_by: Some(("RANGE (id)".into(), vec!["id".into()])),
            storage: Some("WITH (fillfactor='70')".into()),
            ..TableOptions::default()
        },
        constraints: vec![
            Dependent {
                references: Some((
                    ObjectName::new(Some("public"), "customers"),
                    vec!["tenant_id".into(), "id".into()],
                )),
                ..dependent(
                    "orders_customer_fk",
                    "ALTER TABLE public.orders ADD CONSTRAINT orders_customer_fk FOREIGN KEY (tenant_id, customer_id) REFERENCES public.customers(tenant_id, id);",
                    &["tenant_id", "customer_id"],
                )
            },
            dependent(
                "orders_total_check",
                "ALTER TABLE public.orders ADD CONSTRAINT orders_total_check CHECK (subtotal >= 0);",
                &["subtotal"],
            ),
        ],
        indexes: vec![dependent(
            "orders_customer_idx",
            "CREATE INDEX orders_customer_idx ON public.orders USING btree (customer_id)",
            &["customer_id"],
        )],
        sequences: Vec::new(),
    }
}

#[test]
fn copy_ddl_from_the_catalog_is_what_it_was() {
    let mut table = postgres_orders();
    table.details.clear();
    let generated = run(
        &[TableModel::Catalog(table)],
        &DdlRules::default(),
        GenerateOptions::COPY_DDL_FROM_CATALOG,
        Dialect::Postgres,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE \"public\".orders (\n    tenant_id integer NOT NULL,\n    id bigint NOT NULL,\n    customer_id bigint NOT NULL,\n    subtotal numeric(12,2) NOT NULL,\n    total numeric(12,2),\n    _loaded_at timestamp with time zone,\n    PRIMARY KEY (tenant_id, id)\n);\n\nALTER TABLE public.orders ADD CONSTRAINT orders_customer_fk FOREIGN KEY (tenant_id, customer_id) REFERENCES public.customers(tenant_id, id);\n\nALTER TABLE public.orders ADD CONSTRAINT orders_total_check CHECK (subtotal >= 0);\n"
    );
    assert!(generated.left_out.is_empty());
}

#[test]
fn rules_leave_out_columns_and_what_names_them() {
    let generated = run(
        &[TableModel::Catalog(postgres_orders())],
        &rules(&["_*", "tenant_id"], &[]),
        GenerateOptions::TAB,
        Dialect::Postgres,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE \"public\".orders (\n    id bigint NOT NULL,\n    customer_id bigint NOT NULL,\n    subtotal numeric(12,2) NOT NULL,\n    total numeric(12,2) GENERATED ALWAYS AS (subtotal * 1.2) STORED\n);\n\nALTER TABLE public.orders ADD CONSTRAINT orders_total_check CHECK (subtotal >= 0);\n\nCREATE INDEX orders_customer_idx ON public.orders USING btree (customer_id);\n\nCOMMENT ON TABLE \"public\".orders IS 'Customers'' orders';\n\nCOMMENT ON COLUMN \"public\".orders.total IS 'with tax';\n"
    );
    assert_eq!(
        generated.left_out,
        vec![
            LeftOut::Column {
                table: "orders".into(),
                column: "tenant_id".into(),
                reason: ColumnReason::Rule(RuleMatch::Name("tenant_id".into())),
            },
            LeftOut::Column {
                table: "orders".into(),
                column: "_loaded_at".into(),
                reason: ColumnReason::Rule(RuleMatch::Name("_*".into())),
            },
            LeftOut::PrimaryKey {
                table: "orders".into(),
                column: "tenant_id".into(),
            },
            LeftOut::Dependent {
                table: "orders".into(),
                what: "foreign key",
                name: "orders_customer_fk".into(),
                column: "tenant_id".into(),
            },
        ]
    );
    assert!(generated.left_out[2].is_warning());
    assert_eq!(
        generated.left_out[2].to_string(),
        "orders: written without its primary key, which names tenant_id"
    );
    assert_eq!(generated.columns_left_out(), 2);
    assert_eq!(generated.others_left_out(), 2);
}

#[test]
fn a_computed_column_goes_with_what_it_is_computed_from() {
    let generated = run(
        &[TableModel::Catalog(postgres_orders())],
        &rules(&["subtotal"], &[]),
        GenerateOptions::TAB,
        Dialect::Postgres,
    );
    assert!(!generated.text.contains("total numeric"));
    assert!(generated.left_out.contains(&LeftOut::Column {
        table: "orders".into(),
        column: "total".into(),
        reason: ColumnReason::Computes("subtotal".into()),
    }));
    assert!(generated.left_out.contains(&LeftOut::Dependent {
        table: "orders".into(),
        what: "constraint",
        name: "orders_total_check".into(),
        column: "subtotal".into(),
    }));
}

#[test]
fn kinds_choices_and_keep() {
    let table = TableModel::Catalog(postgres_orders());
    let computed = run(
        std::slice::from_ref(&table),
        &rules(&[], &[ColumnKind::Computed]),
        GenerateOptions::TAB,
        Dialect::Postgres,
    );
    assert!(!computed.text.contains("GENERATED"));
    let mut keep = rules(&["_*"], &[]);
    keep.keep = vec!["orders._loaded_at".into()];
    assert!(
        run(
            std::slice::from_ref(&table),
            &keep,
            GenerateOptions::TAB,
            Dialect::Postgres
        )
        .left_out
        .is_empty()
    );
    let choices: BTreeMap<_, _> = [
        (("orders".to_owned(), "_loaded_at".to_owned()), Choice::Keep),
        (
            ("orders".to_owned(), "customer_id".to_owned()),
            Choice::LeaveOut,
        ),
    ]
    .into_iter()
    .collect();
    let generated = generate(
        &Generation {
            tables: std::slice::from_ref(&table),
            views: &[],
            rules: &rules(&["_*"], &[]),
            choices: &choices,
            options: GenerateOptions::TAB,
        },
        Dialect::Postgres,
    );
    assert!(generated.text.contains("_loaded_at"));
    assert!(!generated.text.contains("orders_customer_idx"));
    assert_eq!(
        generated.left_out[0],
        LeftOut::Column {
            table: "orders".into(),
            column: "customer_id".into(),
            reason: ColumnReason::ByHand,
        }
    );
}

#[test]
fn parts_and_style() {
    let options = GenerateOptions {
        parts: Parts {
            constraints: false,
            indexes: false,
            comments: false,
            partitioning: true,
            storage: true,
            sequences: true,
            drop_first: true,
        },
        naming: Naming::Bare,
        if_not_exists: true,
    };
    let generated = run(
        &[TableModel::Catalog(postgres_orders())],
        &DdlRules::default(),
        options,
        Dialect::Postgres,
    );
    assert_eq!(
        generated.text,
        "DROP TABLE IF EXISTS orders;\n\nCREATE TABLE IF NOT EXISTS orders (\n    tenant_id integer NOT NULL,\n    id bigint NOT NULL,\n    customer_id bigint NOT NULL,\n    subtotal numeric(12,2) NOT NULL,\n    total numeric(12,2) GENERATED ALWAYS AS (subtotal * 1.2) STORED,\n    _loaded_at timestamp with time zone,\n    PRIMARY KEY (tenant_id, id)\n) PARTITION BY RANGE (id) WITH (fillfactor='70');\n"
    );
    let without_key = run(
        &[TableModel::Catalog(postgres_orders())],
        &rules(&["id"], &[]),
        options,
        Dialect::Postgres,
    );
    assert!(!without_key.text.contains("PARTITION BY"));
    assert!(without_key.left_out.contains(&LeftOut::Part {
        table: "orders".into(),
        part: "partitioning",
        column: "id".into(),
    }));
}

#[test]
fn a_partition_is_written_as_one() {
    let mut table = postgres_orders();
    table.options.partition_of = Some((
        TableName {
            schema: "public".into(),
            name: "orders_all".into(),
        },
        "FOR VALUES FROM (0) TO (1000)".into(),
    ));
    table.options.partition_by = None;
    let mut options = GenerateOptions::TAB;
    options.parts.partitioning = true;
    options.parts.constraints = false;
    options.parts.indexes = false;
    options.parts.comments = false;
    let generated = run(
        &[TableModel::Catalog(table)],
        &DdlRules::default(),
        options,
        Dialect::Postgres,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE \"public\".orders PARTITION OF \"public\".orders_all FOR VALUES FROM (0) TO (1000);\n"
    );
}

/// A system-versioned SQL Server table with hidden period columns and a computed column.
fn sqlserver_accounts() -> CatalogTable {
    let period = |name: &str, which| ColumnDetail {
        name: name.into(),
        kinds: [ColumnKind::Hidden, ColumnKind::System]
            .into_iter()
            .collect(),
        period: Some(which),
        ..ColumnDetail::default()
    };
    CatalogTable {
        spec: TableSpec {
            name: ObjectName::new(Some("dbo"), "accounts"),
            columns: vec![
                column("id", "int", false),
                column("balance", "decimal(12, 2)", false),
                column("doubled", "decimal(13, 2)", true),
                column("valid_from", "datetime2", false),
                column("valid_to", "datetime2", false),
            ],
            primary_key: vec!["id".into()],
            unique_keys: Vec::new(),
            foreign_keys: Vec::new(),
            checks: Vec::new(),
        },
        details: vec![
            ColumnDetail {
                name: "doubled".into(),
                kinds: [ColumnKind::Computed].into_iter().collect(),
                computed: Some(ComputedColumn {
                    expression: "[balance]*(2)".into(),
                    stored: true,
                }),
                comment: Some("twice".into()),
                ..ColumnDetail::default()
            },
            period("valid_from", PeriodColumn::RowStart),
            period("valid_to", PeriodColumn::RowEnd),
        ],
        options: TableOptions {
            system_versioning: Some(TableName {
                schema: "dbo".into(),
                name: "accounts_history".into(),
            }),
            storage: Some("ON [PRIMARY]".into()),
            ..TableOptions::default()
        },
        constraints: Vec::new(),
        indexes: Vec::new(),
        sequences: Vec::new(),
    }
}

#[test]
fn sql_server_periods_and_computed_columns() {
    let table = TableModel::Catalog(sqlserver_accounts());
    let whole = run(
        std::slice::from_ref(&table),
        &DdlRules::default(),
        GenerateOptions::TAB,
        Dialect::SqlServer,
    );
    assert_eq!(
        whole.text,
        "CREATE TABLE dbo.accounts (\n    id int NOT NULL,\n    balance decimal(12, 2) NOT NULL,\n    doubled AS ([balance]*(2)) PERSISTED,\n    valid_from datetime2 GENERATED ALWAYS AS ROW START HIDDEN NOT NULL,\n    valid_to datetime2 GENERATED ALWAYS AS ROW END HIDDEN NOT NULL,\n    PRIMARY KEY (id),\n    PERIOD FOR SYSTEM_TIME (valid_from, valid_to)\n) WITH (SYSTEM_VERSIONING = ON (HISTORY_TABLE = dbo.accounts_history));\n\nEXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'twice', @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'accounts', @level2type = N'COLUMN', @level2name = N'doubled';\n"
    );
    let plain = run(
        std::slice::from_ref(&table),
        &rules(&[], &[ColumnKind::Hidden]),
        GenerateOptions {
            if_not_exists: true,
            ..GenerateOptions::TAB
        },
        Dialect::SqlServer,
    );
    assert!(plain.text.starts_with(
        "CREATE TABLE dbo.accounts (\n    id int NOT NULL,\n    balance decimal(12, 2) NOT NULL,\n    doubled AS ([balance]*(2)) PERSISTED,\n    PRIMARY KEY (id)\n);"
    ));
    assert!(plain.left_out.contains(&LeftOut::Part {
        table: "accounts".into(),
        part: "system versioning",
        column: "valid_from".into(),
    }));
}

#[test]
fn a_required_column_stays_against_a_rule() {
    let mut table = sqlserver_accounts();
    table.details.push(ColumnDetail {
        required: Some("a ledger column".into()),
        ..detail("balance")
    });
    let generated = run(
        &[TableModel::Catalog(table)],
        &rules(&["balance"], &[]),
        GenerateOptions::TAB,
        Dialect::SqlServer,
    );
    assert!(generated.text.contains("balance decimal"));
    assert_eq!(
        generated.left_out,
        vec![LeftOut::Kept {
            table: "accounts".into(),
            column: "balance".into(),
            why: "a ledger column".into(),
        }]
    );
}

#[test]
fn a_table_with_every_column_left_out_is_not_written() {
    let generated = run(
        &[TableModel::Catalog(postgres_orders())],
        &rules(&["*"], &[]),
        GenerateOptions::TAB,
        Dialect::Postgres,
    );
    assert_eq!(generated.text, "");
    assert_eq!(
        generated.left_out.last(),
        Some(&LeftOut::Table {
            table: "orders".into()
        })
    );
}

/// `SHOW CREATE TABLE` on MySQL 8.4, with the generated invisible primary key shown.
const MYSQL_ORDERS: &str = "CREATE TABLE `orders` (
  `my_row_id` bigint unsigned NOT NULL AUTO_INCREMENT /*!80023 INVISIBLE */,
  `id` int NOT NULL,
  `tenant_id` int NOT NULL,
  `customer_id` int DEFAULT NULL,
  `subtotal` decimal(10,2) NOT NULL,
  `total` decimal(10,2) GENERATED ALWAYS AS ((`subtotal` * 1.2)) STORED,
  `_loaded_at` datetime DEFAULT CURRENT_TIMESTAMP COMMENT 'set by the loader',
  PRIMARY KEY (`my_row_id`),
  UNIQUE KEY `orders_tenant_id` (`tenant_id`,`id`),
  KEY `orders_customer` (`customer_id`),
  CONSTRAINT `orders_customer_fk` FOREIGN KEY (`customer_id`) REFERENCES `customers` (`id`),
  CONSTRAINT `orders_total_check` CHECK ((`subtotal` >= 0))
) ENGINE=InnoDB AUTO_INCREMENT=3 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci COMMENT='orders'";

const MYSQL_PARTITIONED: &str = "CREATE TABLE `events` (
  `id` int NOT NULL,
  `at` date NOT NULL,
  PRIMARY KEY (`id`,`at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci
/*!50100 PARTITION BY RANGE (year(`at`))
(PARTITION p2025 VALUES LESS THAN (2026) ENGINE = InnoDB,
 PARTITION pmax VALUES LESS THAN MAXVALUE ENGINE = InnoDB) */";

/// `SHOW CREATE TABLE` on MariaDB 11.4, system versioned with declared period columns.
const MARIADB_PRICES: &str = "CREATE TABLE `prices` (
  `id` int(11) NOT NULL,
  `amount` int(11) DEFAULT NULL,
  `note` varchar(10) DEFAULT NULL INVISIBLE,
  `row_start` timestamp(6) GENERATED ALWAYS AS ROW START,
  `row_end` timestamp(6) GENERATED ALWAYS AS ROW END,
  PRIMARY KEY (`id`,`row_end`),
  PERIOD FOR SYSTEM_TIME (`row_start`, `row_end`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci WITH SYSTEM VERSIONING";

/// `SHOW CREATE TABLE` on ClickHouse 25.8.
const CLICKHOUSE_HITS: &str = "CREATE TABLE shop.hits
(
    `id` UInt64,
    `tenant_id` UInt32,
    `url` String COMMENT 'the page',
    `domain` String MATERIALIZED domain(url),
    `_loaded_at` DateTime DEFAULT now(),
    INDEX hits_url url TYPE bloom_filter GRANULARITY 1
)
ENGINE = MergeTree
PARTITION BY toYYYYMM(_loaded_at)
ORDER BY (tenant_id, id)
TTL _loaded_at + toIntervalDay(30)
SETTINGS index_granularity = 8192
COMMENT 'page hits'";

const SQLITE_ITEMS: &str = "CREATE TABLE items(
  id INTEGER PRIMARY KEY, -- the key
  \"Name, full\" TEXT NOT NULL,
  _batch TEXT,
  price REAL CHECK (price > (0)),
  doubled REAL GENERATED ALWAYS AS (price * 2) VIRTUAL,
  UNIQUE (_batch, id),
  FOREIGN KEY (id) REFERENCES other(id)
) STRICT";

const DUCKDB_ITEMS: &str = "CREATE TABLE items(id INTEGER PRIMARY KEY, \"_batch\" VARCHAR, price DOUBLE, total DOUBLE GENERATED ALWAYS AS ((price * 2)) VIRTUAL);";

#[test]
fn stored_statements_split_and_join_back_byte_for_byte() {
    for (sql, dialect, items) in [
        (MYSQL_ORDERS, Dialect::Mysql, 12),
        (MYSQL_PARTITIONED, Dialect::Mysql, 3),
        (MARIADB_PRICES, Dialect::Mysql, 7),
        (CLICKHOUSE_HITS, Dialect::ClickHouse, 6),
        (SQLITE_ITEMS, Dialect::Sqlite, 7),
        (DUCKDB_ITEMS, Dialect::DuckDb, 4),
    ] {
        let split = StoredStatement::split(sql, dialect).expect("splits");
        assert_eq!(split.items.len(), items, "{sql}");
        assert_eq!(split.join(), sql);
    }
}

#[test]
fn items_are_read_by_kind() {
    let split = StoredStatement::split(MYSQL_ORDERS, Dialect::Mysql).expect("splits");
    let kinds: Vec<&ItemKind> = split.items.iter().map(|item| &item.kind).collect();
    assert_eq!(kinds[0], &ItemKind::Column("my_row_id".into()));
    assert_eq!(kinds[7], &ItemKind::PrimaryKey);
    assert_eq!(kinds[8], &ItemKind::Unique);
    assert_eq!(kinds[9], &ItemKind::Index);
    assert_eq!(kinds[10], &ItemKind::ForeignKey);
    assert_eq!(kinds[11], &ItemKind::Check);
    assert_eq!(
        split.items[8].names,
        ["id", "tenant_id"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(
        split.items[10].names,
        ["customer_id"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(
        split.items[10].reference(Dialect::Mysql),
        Some(("customers".into(), ["id".to_owned()].into_iter().collect()))
    );
    assert!(split.items[5].names.contains("subtotal"));
    let sqlite = StoredStatement::split(SQLITE_ITEMS, Dialect::Sqlite).expect("splits");
    assert_eq!(sqlite.items[1].kind, ItemKind::Column("Name, full".into()));
    assert_eq!(sqlite.items[3].kind, ItemKind::Column("price".into()));
    assert_eq!(sqlite.items[5].kind, ItemKind::Unique);
    let clickhouse = StoredStatement::split(CLICKHOUSE_HITS, Dialect::ClickHouse).expect("splits");
    assert_eq!(clickhouse.items[5].kind, ItemKind::Index);
    assert!(clickhouse.items[5].names.contains("url"));
}

#[test]
fn statements_it_cannot_split_are_refused() {
    for (sql, dialect) in [
        ("CREATE TABLE t AS SELECT 1 AS a", Dialect::Postgres),
        ("CREATE TABLE t LIKE u", Dialect::Mysql),
        ("CREATE TABLE t (a int", Dialect::Sqlite),
        ("CREATE VIEW v AS SELECT (1)", Dialect::Sqlite),
        ("CREATE TABLE t (a int, , b int)", Dialect::Sqlite),
        ("CREATE TABLE t (a int, 'x' int)", Dialect::Sqlite),
    ] {
        assert!(StoredStatement::split(sql, dialect).is_err(), "{sql}");
    }
}

fn stored(name: &str, schema: &str, statement: &str, details: Vec<ColumnDetail>) -> TableModel {
    TableModel::Stored(StoredTable {
        name: ObjectName::new(Some(schema), name),
        statement: statement.to_owned(),
        details,
        indexes: Vec::new(),
        options: TableOptions::default(),
    })
}

fn mysql_details() -> Vec<ColumnDetail> {
    vec![
        ColumnDetail {
            kinds: [ColumnKind::Hidden, ColumnKind::System]
                .into_iter()
                .collect(),
            ..detail("my_row_id")
        },
        ColumnDetail {
            kinds: [ColumnKind::Computed].into_iter().collect(),
            ..detail("total")
        },
    ]
}

#[test]
fn copy_ddl_of_a_stored_statement_is_unchanged_without_rules() {
    for (sql, dialect) in [
        (MYSQL_ORDERS, Dialect::Mysql),
        (CLICKHOUSE_HITS, Dialect::ClickHouse),
        (SQLITE_ITEMS, Dialect::Sqlite),
        (DUCKDB_ITEMS, Dialect::DuckDb),
        ("CREATE TABLE t AS SELECT 1", Dialect::Sqlite),
    ] {
        let generated = run(
            &[stored("t", "s", sql, Vec::new())],
            &DdlRules::default(),
            GenerateOptions::COPY_DDL,
            dialect,
        );
        assert_eq!(generated.text, format!("{};\n", sql.trim_end_matches(';')));
        assert!(generated.left_out.is_empty());
    }
}

#[test]
fn mysql_leaves_out_invisible_and_loader_columns() {
    let generated = run(
        &[stored("orders", "shop", MYSQL_ORDERS, mysql_details())],
        &rules(&["_*", "tenant_id"], &[ColumnKind::System]),
        GenerateOptions::COPY_DDL,
        Dialect::Mysql,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE `orders` (
  `id` int NOT NULL,
  `customer_id` int DEFAULT NULL,
  `subtotal` decimal(10,2) NOT NULL,
  `total` decimal(10,2) GENERATED ALWAYS AS ((`subtotal` * 1.2)) STORED,
  KEY `orders_customer` (`customer_id`),
  CONSTRAINT `orders_customer_fk` FOREIGN KEY (`customer_id`) REFERENCES `customers` (`id`),
  CONSTRAINT `orders_total_check` CHECK ((`subtotal` >= 0))
) ENGINE=InnoDB AUTO_INCREMENT=3 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci COMMENT='orders';
"
    );
    let names: Vec<String> = generated.left_out.iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        vec![
            "orders.my_row_id (rule: maintained by the system)",
            "orders.tenant_id (rule: name tenant_id)",
            "orders._loaded_at (rule: name _*)",
            "orders: written without its primary key, which names my_row_id",
            "orders: constraint orders_tenant_id, which names tenant_id",
        ]
    );
}

#[test]
fn mysql_parts_and_style() {
    let options = GenerateOptions {
        parts: Parts {
            constraints: false,
            indexes: false,
            comments: false,
            partitioning: false,
            storage: false,
            sequences: true,
            drop_first: true,
        },
        naming: Naming::Qualified,
        if_not_exists: true,
    };
    let generated = run(
        &[stored("orders", "shop", MYSQL_ORDERS, mysql_details())],
        &rules(&["_*"], &[]),
        options,
        Dialect::Mysql,
    );
    assert_eq!(
        generated.text,
        "DROP TABLE IF EXISTS shop.orders;

CREATE TABLE IF NOT EXISTS shop.orders (
  `my_row_id` bigint unsigned NOT NULL AUTO_INCREMENT /*!80023 INVISIBLE */,
  `id` int NOT NULL,
  `tenant_id` int NOT NULL,
  `customer_id` int DEFAULT NULL,
  `subtotal` decimal(10,2) NOT NULL,
  `total` decimal(10,2) GENERATED ALWAYS AS ((`subtotal` * 1.2)) STORED,
  PRIMARY KEY (`my_row_id`)
);
"
    );
    let partitioned = run(
        &[stored("events", "shop", MYSQL_PARTITIONED, Vec::new())],
        &DdlRules::default(),
        GenerateOptions::TAB,
        Dialect::Mysql,
    );
    assert_eq!(
        partitioned.text,
        "CREATE TABLE shop.events (\n  `id` int NOT NULL,\n  `at` date NOT NULL,\n  PRIMARY KEY (`id`,`at`)\n);\n"
    );
    let with_partitions = run(
        &[stored("events", "shop", MYSQL_PARTITIONED, Vec::new())],
        &DdlRules::default(),
        GenerateOptions {
            parts: Parts {
                partitioning: true,
                ..GenerateOptions::TAB.parts
            },
            naming: Naming::AsStored,
            if_not_exists: false,
        },
        Dialect::Mysql,
    );
    assert!(
        with_partitions
            .text
            .starts_with("CREATE TABLE `events` (\n")
    );
    assert!(
        with_partitions
            .text
            .contains(")\n/*!50100 PARTITION BY RANGE")
    );
    assert!(!with_partitions.text.contains("ENGINE=InnoDB DEFAULT"));
}

#[test]
fn several_mysql_tables_move_their_foreign_keys_after_the_tables() {
    let customers =
        "CREATE TABLE `customers` (\n  `id` int NOT NULL,\n  PRIMARY KEY (`id`)\n) ENGINE=InnoDB";
    let generated = run(
        &[
            stored("orders", "shop", MYSQL_ORDERS, mysql_details()),
            stored("customers", "shop", customers, Vec::new()),
        ],
        &rules(&["_*", "tenant_id", "my_row_id", "total"], &[]),
        GenerateOptions {
            parts: Parts {
                indexes: false,
                ..GenerateOptions::TAB.parts
            },
            ..GenerateOptions::TAB
        },
        Dialect::Mysql,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE shop.orders (
  `id` int NOT NULL,
  `customer_id` int DEFAULT NULL,
  `subtotal` decimal(10,2) NOT NULL,
  CONSTRAINT `orders_total_check` CHECK ((`subtotal` >= 0))
) COMMENT='orders';

CREATE TABLE shop.customers (
  `id` int NOT NULL,
  PRIMARY KEY (`id`)
);

ALTER TABLE shop.orders ADD CONSTRAINT `orders_customer_fk` FOREIGN KEY (`customer_id`) REFERENCES `customers` (`id`);
"
    );
    let customers_without_id = run(
        &[
            stored("orders", "shop", MYSQL_ORDERS, mysql_details()),
            stored("customers", "shop", customers, Vec::new()),
        ],
        &rules(&["customers.id"], &[]),
        GenerateOptions::TAB,
        Dialect::Mysql,
    );
    assert!(!customers_without_id.text.contains("orders_customer_fk"));
    assert!(customers_without_id.left_out.contains(&LeftOut::Dependent {
        table: "orders".into(),
        what: "foreign key",
        name: "orders_customer_fk".into(),
        column: "customers.id".into(),
    }));
}

#[test]
fn mariadb_without_its_period_columns_is_a_plain_table() {
    let period = |name: &str, which| ColumnDetail {
        kinds: [ColumnKind::System].into_iter().collect(),
        period: Some(which),
        ..detail(name)
    };
    let generated = run(
        &[stored(
            "prices",
            "shop",
            MARIADB_PRICES,
            vec![
                period("row_start", PeriodColumn::RowStart),
                period("row_end", PeriodColumn::RowEnd),
                ColumnDetail {
                    kinds: [ColumnKind::Hidden].into_iter().collect(),
                    ..detail("note")
                },
            ],
        )],
        &rules(&[], &[ColumnKind::System, ColumnKind::Hidden]),
        GenerateOptions::COPY_DDL,
        Dialect::Mysql,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE `prices` (
  `id` int(11) NOT NULL,
  `amount` int(11) DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci;
"
    );
    assert!(
        !generated.left_out.iter().any(LeftOut::is_warning),
        "the key MariaDB extended keeps its own columns: {:?}",
        generated.left_out
    );
    let kept = run(
        &[stored("prices", "shop", MARIADB_PRICES, Vec::new())],
        &DdlRules::default(),
        GenerateOptions::TAB,
        Dialect::Mysql,
    );
    assert!(
        kept.text.contains("PERIOD FOR SYSTEM_TIME"),
        "{}",
        kept.text
    );
    // Storage options are off, but versioning is what the table is, and stays with its period.
    assert!(
        kept.text.contains("PRIMARY KEY (`id`,`row_end`),\n  PERIOD FOR SYSTEM_TIME (`row_start`, `row_end`)\n) WITH SYSTEM VERSIONING;"),
        "{}",
        kept.text
    );
    assert!(kept.left_out.is_empty(), "{:?}", kept.left_out);
}

#[test]
fn clickhouse_keeps_its_keys_and_edits_its_clauses() {
    let key = |name: &str| ColumnDetail {
        required: Some("in the sorting key".into()),
        ..detail(name)
    };
    let generated = run(
        &[stored(
            "hits",
            "shop",
            CLICKHOUSE_HITS,
            vec![
                key("tenant_id"),
                key("id"),
                ColumnDetail {
                    kinds: [ColumnKind::Hidden, ColumnKind::Computed]
                        .into_iter()
                        .collect(),
                    ..detail("domain")
                },
            ],
        )],
        &rules(&["tenant_id", "_*"], &[ColumnKind::Hidden]),
        GenerateOptions {
            naming: Naming::AsStored,
            ..GenerateOptions::TAB
        },
        Dialect::ClickHouse,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE shop.hits
(
    `id` UInt64,
    `tenant_id` UInt32,
    `url` String COMMENT 'the page',
    INDEX hits_url url TYPE bloom_filter GRANULARITY 1
)
ENGINE = MergeTree
ORDER BY (tenant_id, id)
COMMENT 'page hits';
"
    );
    assert_eq!(
        generated.left_out[0],
        LeftOut::Kept {
            table: "hits".into(),
            column: "tenant_id".into(),
            why: "in the sorting key".into(),
        }
    );
}

#[test]
fn sqlite_keeps_its_layout_and_comments() {
    let generated = run(
        &[stored("items", "main", SQLITE_ITEMS, Vec::new())],
        &rules(&["_*", "price"], &[]),
        GenerateOptions {
            naming: Naming::AsStored,
            ..GenerateOptions::TAB
        },
        Dialect::Sqlite,
    );
    assert_eq!(
        generated.text,
        "CREATE TABLE items(
  id INTEGER PRIMARY KEY, -- the key
  \"Name, full\" TEXT NOT NULL,
  FOREIGN KEY (id) REFERENCES other(id)
) STRICT;
"
    );
    let first_gone = run(
        &[stored("items", "main", DUCKDB_ITEMS, Vec::new())],
        &rules(&["id"], &[]),
        GenerateOptions::COPY_DDL,
        Dialect::DuckDb,
    );
    assert_eq!(
        first_gone.text,
        "CREATE TABLE items(\"_batch\" VARCHAR, price DOUBLE, total DOUBLE GENERATED ALWAYS AS ((price * 2)) VIRTUAL);\n"
    );
}

#[test]
fn stored_indexes_and_unsplit_tables() {
    let table = TableModel::Stored(StoredTable {
        name: ObjectName::new(Some("main"), "items"),
        statement: SQLITE_ITEMS.into(),
        details: Vec::new(),
        indexes: vec![
            dependent(
                "items_batch",
                "CREATE INDEX items_batch ON items (_batch)",
                &["_batch"],
            ),
            dependent(
                "items_price",
                "CREATE INDEX items_price ON items (price)",
                &["price"],
            ),
        ],
        options: TableOptions::default(),
    });
    let generated = run(
        std::slice::from_ref(&table),
        &rules(&["_*"], &[]),
        GenerateOptions::TAB,
        Dialect::Sqlite,
    );
    assert!(
        generated
            .text
            .ends_with(";\n\nCREATE INDEX items_price ON items (price);\n")
    );
    assert!(generated.left_out.contains(&LeftOut::Dependent {
        table: "items".into(),
        what: "index",
        name: "items_batch".into(),
        column: "_batch".into(),
    }));
    let unsplit = run(
        &[stored(
            "t",
            "main",
            "CREATE TABLE t AS SELECT 1 AS _a",
            Vec::new(),
        )],
        &rules(&["_*"], &[]),
        GenerateOptions::TAB,
        Dialect::Sqlite,
    );
    assert_eq!(unsplit.text, "CREATE TABLE t AS SELECT 1 AS _a;\n");
    assert!(unsplit.left_out[0].is_warning());
}

#[test]
fn views_that_read_a_left_out_column_are_flagged() {
    let views = [
        ViewDdl {
            name: ObjectName::new(Some("public"), "order_totals"),
            sql: "CREATE VIEW public.order_totals AS SELECT tenant_id, sum(total) FROM public.orders GROUP BY 1".into(),
            reads: None,
        },
        ViewDdl {
            name: ObjectName::new(Some("public"), "recent"),
            sql: "CREATE VIEW public.recent AS SELECT id FROM public.orders".into(),
            reads: Some(vec![("orders".into(), "id".into())]),
        },
    ];
    let tables = [
        TableModel::Catalog(postgres_orders()),
        TableModel::Catalog(postgres_orders()),
    ];
    let choices = BTreeMap::new();
    let generated = generate(
        &Generation {
            tables: &tables,
            views: &views,
            rules: &rules(&["tenant_id"], &[]),
            choices: &choices,
            options: GenerateOptions {
                naming: Naming::Bare,
                ..GenerateOptions::TAB
            },
        },
        Dialect::Postgres,
    );
    assert!(generated.text.contains(
        "CREATE VIEW order_totals AS SELECT tenant_id, sum(total) FROM orders GROUP BY 1;"
    ));
    assert!(generated.left_out.contains(&LeftOut::View {
        view: "order_totals".into(),
        column: "tenant_id".into(),
    }));
    assert!(
        !generated
            .left_out
            .iter()
            .any(|item| matches!(item, LeftOut::View { view, .. } if view == "recent"))
    );
}

#[test]
fn tables_are_ordered_before_the_tables_that_point_at_them() {
    let table = |name: &str| stored(name, "main", "CREATE TABLE x (a INT)", Vec::new());
    let references: BTreeMap<String, BTreeSet<String>> = [
        (
            "orders".to_owned(),
            ["customers".to_owned()].into_iter().collect(),
        ),
        (
            "lines".to_owned(),
            ["orders".to_owned(), "lines".to_owned()]
                .into_iter()
                .collect(),
        ),
    ]
    .into_iter()
    .collect();
    let ordered = order_tables(
        vec![table("lines"), table("orders"), table("customers")],
        &references,
    );
    let names: Vec<&str> = ordered
        .iter()
        .map(|table| table.name().name.as_str())
        .collect();
    assert_eq!(names, ["customers", "orders", "lines"]);
}

#[test]
fn a_stored_statement_states_its_computed_and_hidden_columns() {
    let kinds = |statement: &str, dialect| -> Vec<(String, Vec<ColumnKind>)> {
        with_stated_kinds(statement, dialect, Vec::new())
            .into_iter()
            .map(|detail| (detail.name, detail.kinds.into_iter().collect()))
            .collect()
    };
    assert_eq!(
        kinds(DUCKDB_ITEMS, Dialect::DuckDb),
        [("total".to_owned(), vec![ColumnKind::Computed])]
    );
    assert_eq!(
        kinds(SQLITE_ITEMS, Dialect::Sqlite),
        [("doubled".to_owned(), vec![ColumnKind::Computed])]
    );
    assert_eq!(
        kinds(CLICKHOUSE_HITS, Dialect::ClickHouse),
        [(
            "domain".to_owned(),
            vec![ColumnKind::Hidden, ColumnKind::Computed]
        )]
    );
    assert!(
        kinds(
            "CREATE TABLE t (a int DEFAULT (CAST(1 AS int)), b int GENERATED ALWAYS AS IDENTITY)",
            Dialect::Postgres
        )
        .is_empty()
    );
    let merged = with_stated_kinds(
        DUCKDB_ITEMS,
        Dialect::DuckDb,
        vec![ColumnDetail {
            comment: Some("twice the price".into()),
            ..detail("total")
        }],
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].comment.as_deref(), Some("twice the price"));
    assert!(merged[0].kinds.contains(&ColumnKind::Computed));
}
