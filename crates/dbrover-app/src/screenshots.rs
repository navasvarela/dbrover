//! Renders the app headlessly into PNG screenshots, so the user manual's pictures are
//! regenerated from code instead of taken by hand.
//!
//! Ignored by default, because it needs a GPU adapter and rewrites files:
//!
//! ```text
//! cargo test -p dbrover-app regenerate_screenshots -- --ignored
//! ```
//!
//! Images go to `book/src/images`, or `DBROVER_SCREENSHOTS_DIR` when set. Scenes are rendered in
//! the light theme, or in each theme `DBROVER_SCREENSHOTS_THEMES` lists (`light,dark`), against a
//! SQLite fixture database. When `DBROVER_TEST_POSTGRES_URL` is set, a PostgreSQL data source
//! joins it. `DBROVER_SCREENSHOTS_ONLY=report-runs,welcome` renders only the scenes it names.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dbrover_core::{
    ConnectionConfig, DataSource, DataSourceId, MysqlConfig, Password, PostgresConfig, ProjectId,
    ServerConfig, SourceColor, SqlServerConfig, SqliteConfig, TlsMode,
};
use dbrover_store::{
    ChosenFolder, ChosenFolderFile, DataSourceFile, HistoryEntry, HistoryFile, HistoryOutcome,
    HistorySource, InstallFolders, NamedCell, Project, ProjectFile, ProjectSlug, Projects,
    ReplacedCell, RowChange, RowChangeKind, Secret, SecretStore, SettingsFolder,
};
use egui::accesskit::Role;
use egui::{Theme, Vec2};
use egui_kittest::kittest::{By, NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::{Layer as _, reload};

use crate::app::DbRoverApp;
use crate::folder_switch::FolderInUse;
use crate::log_console::{self, LogConsoleLayer};
use crate::telemetry;
use crate::test_support::{MemorySecrets, start_app, step_until, step_until_visible};

mod review;
mod site;

/// A typical laptop window; wide enough for the explorer, a console and its results.
const WINDOW_SIZE: Vec2 = Vec2::new(1180.0, 740.0);
/// The window the Charts chapter's gallery is rendered in. Those pictures are cropped to the
/// chart alone, so the window is wider and taller than a console shot needs: the chart is then
/// tall enough to read values off, and its toolbar fits on one row.
const GALLERY_WINDOW: Vec2 = Vec2::new(1360.0, 900.0);
/// Rendered at 2x so the images stay sharp on high-density screens.
const PIXELS_PER_POINT: f32 = 2.0;
/// Enough frames for egui's fade-in animations and the dock's layout to settle.
const SETTLE_STEPS: usize = 8;

const SHOP_SCHEMA: &str = "
    CREATE TABLE customers (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        email TEXT UNIQUE,
        country TEXT NOT NULL
    );
    CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT NOT NULL, price NUMERIC NOT NULL);
    CREATE TABLE orders (
        id INTEGER PRIMARY KEY,
        customer_id INTEGER NOT NULL REFERENCES customers (id),
        placed_at TEXT NOT NULL,
        status TEXT NOT NULL
    );
    CREATE TABLE order_items (
        order_id INTEGER NOT NULL REFERENCES orders (id),
        product_id INTEGER NOT NULL REFERENCES products (id),
        quantity INTEGER NOT NULL,
        PRIMARY KEY (order_id, product_id)
    );
    CREATE INDEX orders_by_customer ON orders (customer_id);
    CREATE VIEW order_totals AS
        SELECT o.id, o.customer_id, SUM(i.quantity * p.price) AS total
        FROM orders o
        JOIN order_items i ON i.order_id = o.id
        JOIN products p ON p.id = i.product_id
        GROUP BY o.id;

    INSERT INTO customers (name, email, country) VALUES
        ('Ada Lovelace', 'ada@example.com', 'GB'),
        ('Grace Hopper', 'grace@example.com', 'US'),
        ('Edsger Dijkstra', 'edsger@example.com', 'NL'),
        ('Barbara Liskov', 'barbara@example.com', 'US'),
        ('Donald Knuth', 'don@example.com', 'US'),
        ('Margaret Hamilton', 'margaret@example.com', 'US'),
        ('Niklaus Wirth', 'niklaus@example.com', 'CH'),
        ('Frances Allen', NULL, 'US');
    INSERT INTO products (name, price) VALUES
        ('Mechanical keyboard', 129.00), ('Desk lamp', 45.50), ('Monitor arm', 89.90),
        ('Notebook', 6.20), ('Fountain pen', 32.00), ('Headphones', 199.00);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60)
    INSERT INTO orders (customer_id, placed_at, status)
        SELECT (i * 5) % 8 + 1, date('2026-01-01', '+' || (i * 3) || ' days'),
               CASE WHEN i % 11 = 0 THEN 'cancelled' WHEN i % 4 = 0 THEN 'open' ELSE 'shipped' END
        FROM n;
    INSERT INTO order_items (order_id, product_id, quantity)
        SELECT id, id % 6 + 1, id % 3 + 1 FROM orders
        UNION ALL SELECT id, (id + 2) % 6 + 1, 1 FROM orders WHERE id % 2 = 0;

    CREATE TABLE events (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, happened_at TEXT NOT NULL);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1200)
    INSERT INTO events (kind, happened_at)
        SELECT CASE i % 3 WHEN 0 THEN 'login' WHEN 1 THEN 'search' ELSE 'checkout' END,
               datetime('2026-03-01', '+' || (i * 7) || ' minutes')
        FROM n;
";

const BEST_CUSTOMERS: &str = "-- Best customers this year
SELECT c.name, c.country, COUNT(*) AS orders, ROUND(SUM(t.total), 2) AS spent
FROM customers c
JOIN order_totals t ON t.customer_id = c.id
JOIN orders o ON o.id = t.id
WHERE o.status <> 'cancelled'
GROUP BY c.id
ORDER BY spent DESC;
";

const MISSING_TABLE: &str = "SELECT id, carrier\nFROM shipments\nWHERE delivered_at IS NULL;\n";

/// More rows than one page (500), so the results show "more available".
const ALL_EVENTS: &str = "SELECT * FROM events;\n";

const SCRIPT: &str = "SELECT count(*) AS customers FROM customers;
SELECT status, count(*) AS orders FROM orders GROUP BY status;
UPDATE orders SET status = 'shipped' WHERE id = 4;
";

const DELETE_EVERYTHING: &str = "DELETE FROM order_items;\n";

const REVENUE_BY_MONTH: &str = "-- Revenue by month
SELECT strftime('%Y-%m', o.placed_at) AS month, ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month
ORDER BY month;
";

// The Charts chapter's gallery. Each statement carries the `[chart]` block that draws it, so a
// reader copies the same chart the picture shows, and the scene needs no click in the toolbar.

const CHART_BARS: &str = r#"-- [chart]
-- kind = "bars"
-- x = "month"
-- y = "revenue"
-- title = "Revenue by month"
SELECT strftime('%Y-%m', o.placed_at) AS month, ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month
ORDER BY month;
"#;

const CHART_LINES: &str = r#"-- [chart]
-- x = "week"
-- y = "revenue"
-- title = "Revenue by week"
SELECT date(o.placed_at, 'weekday 1', '-7 days') AS week, ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY week
ORDER BY week;
"#;

const CHART_SCATTER: &str = r#"-- [chart]
-- x = "day_of_year"
-- y = "total"
-- title = "What each order came to"
SELECT CAST(strftime('%j', o.placed_at) AS INTEGER) AS day_of_year,
       ROUND(t.total, 2) AS total
FROM orders o
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
ORDER BY day_of_year;
"#;

const CHART_SERIES: &str = r#"-- [chart]
-- x = "month"
-- y = "revenue"
-- series = "country"
-- title = "Revenue by month, a series per country"
SELECT strftime('%Y-%m', o.placed_at) AS month, c.country,
       ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN customers c ON c.id = o.customer_id
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month, c.country
ORDER BY month, c.country;
"#;

const CHART_HBARS: &str = r#"-- [chart]
-- kind = "hbars"
-- x = "customer"
-- y = "revenue"
-- sort = "revenue desc"
-- limit = 5
-- title = "The five best customers"
SELECT c.name AS customer, ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN customers c ON c.id = o.customer_id
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY customer
ORDER BY revenue DESC;
"#;

const CHART_AREA: &str = r#"-- [chart]
-- kind = "area"
-- x = "month"
-- y = "revenue"
-- series = "country"
-- title = "Revenue by month and country"
SELECT strftime('%Y-%m', o.placed_at) AS month, c.country,
       ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN customers c ON c.id = o.customer_id
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month, c.country
ORDER BY month, c.country;
"#;

const CHART_OVERLAY: &str = r#"-- [chart]
-- x = "day"
-- y = "revenue"
-- overlay = ["trend", "mean"]
-- title = "Revenue by day, with its trend and mean"
SELECT date(o.placed_at) AS day, ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY day
ORDER BY day;
"#;

const CHART_STACKED: &str = r#"-- [chart]"""
-- kind = "bars"
-- stack = true
-- x = "month"
-- y = "revenue"
-- series = "country"
-- title = "Revenue by month, stacked by country"
SELECT strftime('%Y-%m', o.placed_at) AS month, c.country,
       ROUND(SUM(t.total), 2) AS revenue
FROM orders o
JOIN customers c ON c.id = o.customer_id
JOIN order_totals t ON t.id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month, c.country
ORDER BY month, c.country;
"#;

const CHART_COLUMNS: &str = r#"-- [chart]
-- x = "month"
-- y = ["orders", "items"]
-- title = "Orders and items by month"
SELECT strftime('%Y-%m', o.placed_at) AS month,
       COUNT(DISTINCT o.id) AS orders,
       SUM(i.quantity) AS items
FROM orders o
JOIN order_items i ON i.order_id = o.id
WHERE o.status <> 'cancelled'
GROUP BY month
ORDER BY month;
"#;

const CHART_MOVING_AVERAGE: &str = r#"-- [chart]
-- x = "day"
-- y = ["revenue", "moving_average"]
-- title = "Revenue by day, and its moving average"
WITH daily AS (
    SELECT date(o.placed_at) AS day, ROUND(SUM(t.total), 2) AS revenue
    FROM orders o
    JOIN order_totals t ON t.id = o.id
    WHERE o.status <> 'cancelled'
    GROUP BY day
)
SELECT day, revenue,
       ROUND(AVG(revenue) OVER (ORDER BY day ROWS BETWEEN 6 PRECEDING AND CURRENT ROW), 2)
           AS moving_average
FROM daily
ORDER BY day;
"#;

const CHART_BUCKETS: &str = r#"-- [chart]
-- kind = "bars"
-- x = "band"
-- y = "orders"
-- title = "Orders by value, in bands of 100"
SELECT CAST(total / 100 AS INTEGER) * 100 AS band, COUNT(*) AS orders
FROM order_totals
GROUP BY band
ORDER BY band;
"#;

struct Scene {
    name: &'static str,
    data_sources: FixtureSources,
    /// Drives a freshly started app into the state to capture.
    play: fn(&mut Harness<'static, DbRoverApp>, &Fixture),
    /// Leaves the pointer where the scene put it, for a tooltip; otherwise it is taken away,
    /// so no cursor or hover highlight ends up in the image.
    keeps_pointer: bool,
    /// The part of the window the picture shows.
    region: Region,
    /// The test server variables the scene needs; without them it is skipped and its image
    /// left as it is.
    needs: &'static [&'static str],
}

impl Scene {
    /// The window to render this scene in: [`GALLERY_WINDOW`] for the ones cropped to a chart,
    /// and a laptop's for the rest.
    fn window(&self) -> Vec2 {
        if std::ptr::fn_addr_eq(self.region, chart_panel as Region) {
            GALLERY_WINDOW
        } else {
            WINDOW_SIZE
        }
    }
}

const POSTGRES_URL: &str = "DBROVER_TEST_POSTGRES_URL";
const SSH_URL: &str = "DBROVER_TEST_SSH_URL";
const SSH_POSTGRES_URL: &str = "DBROVER_TEST_SSH_POSTGRES_URL";
const MYSQL_URL: &str = "DBROVER_TEST_MYSQL_URL";
const SQLSERVER_URL: &str = "DBROVER_TEST_SQLSERVER_URL";
/// The compose MySQL server's root password, which may manage accounts; the test login may
/// not.
const MYSQL_ROOT_PASSWORD: &str = "dbrover";

/// Which data sources a scene's app starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FixtureSources {
    /// None at all, as on first launch.
    None,
    /// The `shop` SQLite database, plus `warehouse` on PostgreSQL when one is configured.
    Shop,
    /// The same, grouped into projects, with two more SQLite data sources over the shop
    /// database: `archive` beside `shop`, and `scratch` in no project.
    Projects,
    /// The shop, plus `crm` on the MySQL test server and `erp` on the SQL Server one, each
    /// signed in as the server's administrator, for the users chapter (W18). Kept apart so the
    /// other pictures don't show them.
    Servers,
}

const SCENES: &[Scene] = &[
    Scene {
        name: "first-launch",
        data_sources: FixtureSources::None,
        play: settle,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "welcome",
        data_sources: FixtureSources::Shop,
        play: settle,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "sqlite-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: sqlite_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "mysql-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: mysql_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "sqlserver-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: sqlserver_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "duckdb-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: duckdb_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "clickhouse-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: clickhouse_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "cassandra-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: cassandra_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "cloud-service-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: cloud_service_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "dynamodb-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: dynamodb_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "data-source-placeholders",
        data_sources: FixtureSources::Shop,
        play: data_source_placeholders,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "ssh-data-source-dialog",
        data_sources: FixtureSources::Shop,
        play: ssh_data_source_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "host-key-prompt",
        data_sources: FixtureSources::Shop,
        play: host_key_prompt,
        keeps_pointer: false,
        region: whole_window,
        needs: &[SSH_URL, SSH_POSTGRES_URL],
    },
    Scene {
        name: "password-prompt",
        data_sources: FixtureSources::Shop,
        play: password_prompt,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "password-command-prompt",
        data_sources: FixtureSources::Shop,
        play: password_command_prompt,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "settings-prompt",
        data_sources: FixtureSources::Shop,
        play: settings_prompt,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "export-data-sources",
        data_sources: FixtureSources::Projects,
        play: export_data_sources,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "import-preview",
        data_sources: FixtureSources::Shop,
        play: import_preview,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "safety-level",
        data_sources: FixtureSources::Shop,
        play: safety_level,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "careful-confirmation",
        data_sources: FixtureSources::Shop,
        play: careful_confirmation,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "read-only-refusal",
        data_sources: FixtureSources::Shop,
        play: read_only_refusal,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "explorer-menu",
        data_sources: FixtureSources::Shop,
        play: explorer_menu,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "new-table",
        data_sources: FixtureSources::Shop,
        play: new_table,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "modify-table",
        data_sources: FixtureSources::Shop,
        play: modify_table,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "drop-table",
        data_sources: FixtureSources::Shop,
        play: drop_table,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "new-view",
        data_sources: FixtureSources::Shop,
        play: new_view,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "new-user",
        data_sources: FixtureSources::Shop,
        play: new_user,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "new-account",
        data_sources: FixtureSources::Servers,
        play: new_account,
        keeps_pointer: false,
        region: whole_window,
        needs: &[MYSQL_URL],
    },
    Scene {
        name: "new-login",
        data_sources: FixtureSources::Servers,
        play: new_login,
        keeps_pointer: false,
        region: whole_window,
        needs: &[SQLSERVER_URL],
    },
    Scene {
        name: "sqlserver-users",
        data_sources: FixtureSources::Servers,
        play: sqlserver_users,
        keeps_pointer: false,
        region: whole_window,
        needs: &[SQLSERVER_URL],
    },
    Scene {
        name: "report-page",
        data_sources: FixtureSources::Shop,
        play: report_page,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "report-problems",
        data_sources: FixtureSources::Shop,
        play: report_problems,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "report-runs",
        data_sources: FixtureSources::Shop,
        play: report_runs,
        keeps_pointer: false,
        region: report_runs_region,
        needs: &[],
    },
    Scene {
        name: "report-profile",
        data_sources: FixtureSources::Shop,
        play: report_profile,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "explorer-projects",
        data_sources: FixtureSources::Projects,
        play: explorer_projects,
        // The Move to project submenu stays open only while the pointer is over it.
        keeps_pointer: true,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "project-menu",
        data_sources: FixtureSources::Projects,
        play: project_menu,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "project-settings",
        data_sources: FixtureSources::Projects,
        play: project_settings,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "settings",
        data_sources: FixtureSources::Shop,
        play: settings_editor,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "settings-mcp",
        data_sources: FixtureSources::Shop,
        play: settings_mcp,
        keeps_pointer: false,
        region: above_settings_file_line,
        needs: &[],
    },
    Scene {
        name: "settings-files",
        data_sources: FixtureSources::Shop,
        play: settings_files,
        keeps_pointer: false,
        region: above_settings_file_line,
        needs: &[],
    },
    Scene {
        name: "settings-keymap",
        data_sources: FixtureSources::Shop,
        play: settings_keymap,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "settings-actions",
        data_sources: FixtureSources::Shop,
        play: settings_actions,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "history-mcp",
        data_sources: FixtureSources::Shop,
        play: history_mcp,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "history-audit",
        data_sources: FixtureSources::Shop,
        play: history_audit,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "explorer-filter",
        data_sources: FixtureSources::Shop,
        play: explorer_filter,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "definition",
        data_sources: FixtureSources::Shop,
        play: definition,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "generate-ddl",
        data_sources: FixtureSources::Shop,
        play: generate_ddl,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "ddl-rules",
        data_sources: FixtureSources::Shop,
        play: ddl_rules,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "workspace",
        data_sources: FixtureSources::Shop,
        play: workspace,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "quick-open",
        data_sources: FixtureSources::Shop,
        play: quick_open,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "split-panes",
        data_sources: FixtureSources::Shop,
        play: split_panes,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "vim-mode",
        data_sources: FixtureSources::Shop,
        play: vim_mode,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "results-paging",
        data_sources: FixtureSources::Shop,
        play: results_paging,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "multiple-statements",
        data_sources: FixtureSources::Shop,
        play: multiple_statements,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "chart",
        data_sources: FixtureSources::Shop,
        play: chart,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "chart-bars",
        data_sources: FixtureSources::Shop,
        play: chart_bars,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-lines",
        data_sources: FixtureSources::Shop,
        play: chart_lines,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-scatter",
        data_sources: FixtureSources::Shop,
        play: chart_scatter,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-series",
        data_sources: FixtureSources::Shop,
        play: chart_series,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-hbars",
        data_sources: FixtureSources::Shop,
        play: chart_hbars,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-area",
        data_sources: FixtureSources::Shop,
        play: chart_area,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-overlay",
        data_sources: FixtureSources::Shop,
        play: chart_overlay,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-stacked",
        data_sources: FixtureSources::Shop,
        play: chart_stacked,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-columns",
        data_sources: FixtureSources::Shop,
        play: chart_columns,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-moving-average",
        data_sources: FixtureSources::Shop,
        play: chart_moving_average,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "chart-buckets",
        data_sources: FixtureSources::Shop,
        play: chart_buckets,
        keeps_pointer: false,
        region: chart_panel,
        needs: &[],
    },
    Scene {
        name: "console-error",
        data_sources: FixtureSources::Shop,
        play: console_error,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "run-anyway",
        data_sources: FixtureSources::Shop,
        play: run_anyway,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "completion",
        data_sources: FixtureSources::Shop,
        play: completion,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "problems",
        data_sources: FixtureSources::Shop,
        play: problems,
        keeps_pointer: true,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "grid-changes",
        data_sources: FixtureSources::Shop,
        play: grid_changes,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "follow-key",
        data_sources: FixtureSources::Shop,
        play: follow_key,
        keeps_pointer: true,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "value-panel",
        data_sources: FixtureSources::Shop,
        play: value_panel,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "value-image",
        data_sources: FixtureSources::Shop,
        play: value_image,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "value-hex",
        data_sources: FixtureSources::Shop,
        play: value_hex,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "value-map",
        data_sources: FixtureSources::Shop,
        play: value_map,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "value-map-column",
        data_sources: FixtureSources::Shop,
        play: value_map_column,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "parameters",
        data_sources: FixtureSources::Shop,
        play: parameters,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "find-replace",
        data_sources: FixtureSources::Shop,
        play: find_replace,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "export-dialog",
        data_sources: FixtureSources::Shop,
        play: export_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "csv-import",
        data_sources: FixtureSources::Shop,
        play: csv_import,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "console-reconnect",
        data_sources: FixtureSources::Shop,
        play: console_reconnect,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "server-activity",
        data_sources: FixtureSources::Shop,
        play: server_activity,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "server-activity-kill",
        data_sources: FixtureSources::Shop,
        play: server_activity_kill,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "data-search",
        data_sources: FixtureSources::Shop,
        play: data_search,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "data-search-scope",
        data_sources: FixtureSources::Shop,
        play: data_search_scope,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "dump-dialog",
        data_sources: FixtureSources::Shop,
        play: dump_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "restore-dialog",
        data_sources: FixtureSources::Shop,
        play: restore_dialog,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "saved-dumps",
        data_sources: FixtureSources::Shop,
        play: saved_dumps,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "explain-plan",
        data_sources: FixtureSources::Shop,
        play: explain_plan,
        keeps_pointer: false,
        region: whole_window,
        needs: &[POSTGRES_URL],
    },
    Scene {
        name: "er-diagram",
        data_sources: FixtureSources::Shop,
        play: er_diagram,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
];

/// Search data (W16) on the shop for "an": a customer's name, a product's and the cancelled
/// orders' status, each table with its rows.
fn data_search(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_data_search(harness);
    let field = "A value to find";
    harness.get_by_label(field).focus();
    harness.run_ok();
    harness.get_by_label(field).type_text("an");
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::Button, "Search")
        .click();
    step_until_visible(harness, "Searched");
    harness.run_ok();
}

/// The same tab's **Change…**, ticking some of the shop's tables.
fn data_search_scope(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_data_search(harness);
    harness.get_by_label("Change\u{2026}").click();
    step_until_visible(harness, "main.order_items");
    harness.run_ok();
    harness.get_by_label("main.order_items").click();
    harness.run_ok();
}

fn open_data_search(harness: &mut Harness<'static, DbRoverApp>) {
    harness.get_by_label("shop").click_secondary();
    harness.run_ok();
    harness.get_by_label("Search data\u{2026}").click();
    step_until_visible(harness, "A value to find");
}

/// Dump… on the PostgreSQL data source (W17): its content, format and options, the file, and
/// the `pg_dump` DbRover chose beside the server's version.
fn dump_dialog(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    // Where a reader's own dumps go; the dialog only shows it, nothing is written.
    harness.state_mut().pick_dump_file = Box::new(|_| {
        Some("~/Documents/DbRover dumps/warehouse/dbrover-2026-11-27-141203.dump".into())
    });
    connect_for_dumps(harness, &postgres.name);
    harness.get_by_label("Dump\u{2026}").click();
    step_until(harness, "the program chosen", |harness| {
        harness
            .query_by_label_contains("for a server of version")
            .is_some()
    });
    harness.get_by_label("Browse…").hover();
    harness.run_ok();
    harness.get_by_label("Browse…").click();
    harness.run_ok();
}

/// Restore… of a plain dump into the PostgreSQL data source: the file read, a new database,
/// and `psql`.
fn restore_dialog(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    let dump = fixture.dir.path().join("warehouse-2026-11-27-141203.sql");
    std::fs::write(
        &dump,
        "--\n-- PostgreSQL database dump\n--\nCREATE TABLE notes (body text);\n",
    )
    .unwrap();
    harness.state_mut().pick_restore_file = Box::new(move || Some(dump.clone()));
    connect_for_dumps(harness, &postgres.name);
    harness.get_by_label("Restore\u{2026}").click();
    step_until(harness, "the program chosen", |harness| {
        harness
            .query_by_label_contains("for a server of version")
            .is_some()
    });
    harness.run_ok();
}

/// Saved dumps… on the shop, after saving a nightly dump from the Dump dialog and turning its
/// schedule on. Not run: its folder is a reader's, which the picture only shows.
fn saved_dumps(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.state_mut().pick_dump_file =
        Box::new(|_| Some("~/Documents/DbRover dumps/shop/shop-2026-11-27-141203.sqlite".into()));
    connect_for_dumps(harness, "shop");
    harness.get_by_label("Dump\u{2026}").click();
    step_until_visible(harness, "Dump from shop");
    for button in ["Browse…", "Save…"] {
        harness.get_by_label(button).hover();
        harness.run_ok();
        harness.get_by_label(button).click();
        harness.run_ok();
    }
    harness.get_by_role_and_label(Role::Button, "Save").hover();
    harness.run_ok();
    harness.get_by_role_and_label(Role::Button, "Save").click();
    harness.run_ok();
    harness.get_by_label("shop").click_secondary();
    harness.run_ok();
    harness.get_by_label("Saved dumps\u{2026}").click();
    step_until_visible(harness, "shop dump");
    let toggle = "Run shop dump's schedule here";
    harness.get_by_label(toggle).hover();
    harness.run_ok();
    harness.get_by_label(toggle).click();
    // The engine saves the schedule's state and sends the list back.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        harness.run_ok();
    }
}

/// Connects the data source `name` and leaves its menu open, with Dump… in it: the menu offers
/// dumps only once DbRover knows the server.
fn connect_for_dumps(harness: &mut Harness<'static, DbRoverApp>, name: &str) {
    harness.get_by_label(name).click_secondary();
    harness.run_ok();
    harness.get_by_label("Connect").click();
    harness.run_ok();
    // The explorer's connection is up once the menu, opened again, offers Dump….
    for _ in 0..200 {
        harness.get_by_label(name).click_secondary();
        harness.run_ok();
        if harness.query_by_label("Dump\u{2026}").is_some() {
            return;
        }
        harness.key_press(egui::Key::Escape);
        harness.run_ok();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{name} never offered Dump…");
}

/// The shop's schema as an ER diagram (ER1): every table, laid out with referenced tables
/// first, and the events table, which no key joins, beside them.
fn er_diagram(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop"]);
    step_until_visible(harness, "Expand main");
    harness.get_by_label("main").click_secondary();
    harness.run_ok();
    harness.get_by_label("Diagram…").click();
    step_until_visible(harness, "order_items");
    harness.run_ok();
    harness.get_by_label("Open").click();
    step_until_visible(harness, "5 tables");
    harness.run_ok();
}

#[test]
#[ignore = "needs a GPU adapter and rewrites the screenshots; run with --ignored"]
fn regenerate_screenshots() {
    let out_dir = output_dir();
    std::fs::create_dir_all(&out_dir).unwrap();
    let themes = themes();
    let only = only_scenes();
    let wanted = |scene: &&Scene| {
        only.as_ref()
            .is_none_or(|names| names.contains(&scene.name))
    };
    for scene in SCENES
        .iter()
        .filter(|scene| has_servers_for(scene))
        .filter(wanted)
    {
        for &theme in &themes {
            let file_name = match themes.as_slice() {
                [_] => format!("{}.png", scene.name),
                _ => format!("{}-{}.png", scene.name, theme_name(theme)),
            };
            let path = out_dir.join(file_name);
            render_scene(scene, theme, scene.window(), scene.region)
                .save(&path)
                .unwrap();
            println!("wrote {}", path.display());
        }
    }
}

/// The scenes `DBROVER_SCREENSHOTS_ONLY` names, comma-separated, to render a picture or two
/// without rendering every other; `None` renders them all.
fn only_scenes() -> Option<Vec<&'static str>> {
    let names = std::env::var("DBROVER_SCREENSHOTS_ONLY").ok()?;
    let wanted: Vec<&str> = names.split(',').map(str::trim).collect();
    Some(
        SCENES
            .iter()
            .map(|scene| scene.name)
            .filter(|name| wanted.contains(name))
            .collect(),
    )
}

/// Picks the part of the window a picture shows, in points; `None` keeps all of it.
type Region = fn(&Harness<'static, DbRoverApp>) -> Option<egui::Rect>;

/// Plays `scene` in a fresh app with a window of `size` and renders `region` of where it ends.
fn render_scene(scene: &Scene, theme: Theme, size: Vec2, region: Region) -> image::RgbaImage {
    let fixture = Fixture::new(scene.data_sources);
    let mut harness = fixture.start(theme, size);
    (scene.play)(&mut harness, &fixture);
    if !scene.keeps_pointer {
        harness.event(egui::Event::PointerGone);
    }
    harness.run_steps(SETTLE_STEPS);
    let image = harness.render().unwrap();
    match region(&harness) {
        Some(rect) => crop(&image, rect),
        None => image,
    }
}

fn whole_window(_: &Harness<'static, DbRoverApp>) -> Option<egui::Rect> {
    None
}

/// The window down to just above the Settings tab's "Saved in" line, which names the
/// fixture's temporary folder rather than a folder a reader would recognise.
fn above_settings_file_line(harness: &Harness<'static, DbRoverApp>) -> Option<egui::Rect> {
    const GAP: f32 = 12.0;
    let line = harness.query_by_label_contains("Saved in")?.rect();
    let window = harness.ctx.content_rect();
    Some(egui::Rect::from_min_max(
        window.min,
        egui::pos2(window.max.x, line.min.y - GAP),
    ))
}

/// The pixels under `rect`, in points, kept inside the image.
fn crop(image: &image::RgbaImage, rect: egui::Rect) -> image::RgbaImage {
    let pixels = |points: f32, limit: u32| ((points * PIXELS_PER_POINT).max(0.0) as u32).min(limit);
    let left = pixels(rect.min.x, image.width());
    let top = pixels(rect.min.y, image.height());
    let right = pixels(rect.max.x, image.width());
    let bottom = pixels(rect.max.y, image.height());
    image::imageops::crop_imm(image, left, top, right - left, bottom - top).to_image()
}

/// Whether every test server variable `scene` needs is set, saying which isn't.
fn has_servers_for(scene: &Scene) -> bool {
    match scene
        .needs
        .iter()
        .find(|variable| std::env::var_os(variable).is_none())
    {
        Some(missing) => {
            println!("skipped {}: {missing} is not set", scene.name);
            false
        }
        None => true,
    }
}

/// The manual uses the light theme, which also prints well. Design reviews ask for both.
fn themes() -> Vec<Theme> {
    let Ok(names) = std::env::var("DBROVER_SCREENSHOTS_THEMES") else {
        return vec![Theme::Light];
    };
    names
        .split(',')
        .map(|name| match name.trim() {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            other => panic!("unknown theme {other:?} in DBROVER_SCREENSHOTS_THEMES"),
        })
        .collect()
}

fn output_dir() -> PathBuf {
    std::env::var_os("DBROVER_SCREENSHOTS_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../book/src/images"),
        PathBuf::from,
    )
}

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "light",
        Theme::Dark => "dark",
    }
}

/// A temporary directory with the fixture database and a data source file pointing at it.
struct Fixture {
    dir: tempfile::TempDir,
    postgres: Option<(DataSource, Password)>,
    /// `crm` and `erp`, for [`FixtureSources::Servers`].
    servers: Vec<(DataSource, Password)>,
    sources: FixtureSources,
}

impl Fixture {
    fn new(sources: FixtureSources) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if sources == FixtureSources::None {
            return Self {
                dir,
                postgres: None,
                servers: Vec::new(),
                sources,
            };
        }
        let shop = dir.path().join("shop.db");
        rusqlite::Connection::open(&shop)
            .unwrap()
            .execute_batch(SHOP_SCHEMA)
            .unwrap();
        let postgres = std::env::var(POSTGRES_URL)
            .ok()
            .map(|url| postgres_data_source(&url));
        let mut data_sources = vec![DataSource {
            id: DataSourceId::generate(),
            name: "shop".to_owned(),
            color: Some(SourceColor::Orange),
            safety: dbrover_core::SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Sqlite(SqliteConfig {
                path: shop,
                read_only: false,
            }),
        }];
        data_sources.extend(postgres.iter().map(|(data_source, _)| data_source.clone()));
        let servers = if sources == FixtureSources::Servers {
            server_data_sources()
        } else {
            Vec::new()
        };
        data_sources.extend(servers.iter().map(|(data_source, _)| data_source.clone()));
        if sources == FixtureSources::Projects {
            group_into_projects(dir.path(), &mut data_sources);
        }
        DataSourceFile::new(dir.path().join("data_sources.toml"))
            .save(&data_sources)
            .unwrap();
        Self {
            dir,
            postgres,
            servers,
            sources,
        }
    }

    fn start(&self, theme: Theme, size: Vec2) -> Harness<'static, DbRoverApp> {
        let builder = HarnessBuilder::default()
            .with_size(size)
            .with_pixels_per_point(PIXELS_PER_POINT)
            .with_theme(theme)
            .wgpu();
        let secrets = MemorySecrets::default();
        for (data_source, password) in self.postgres.iter().chain(&self.servers) {
            secrets
                .set(data_source.id, Secret::Database, password)
                .unwrap();
        }
        let mut harness = start_app(builder, self.dir.path(), log_feed(), secrets);
        let ready = match self.sources {
            FixtureSources::None => "No data sources yet",
            FixtureSources::Shop | FixtureSources::Projects | FixtureSources::Servers => {
                "Expand shop"
            }
        };
        step_until_visible(&mut harness, ready);
        harness
    }
}

/// Puts `shop` and a new `archive` in a "Web shop" project, `warehouse` (if there is one) in
/// "Reporting", and adds `scratch` in no project; writes `projects.toml`.
fn group_into_projects(dir: &Path, data_sources: &mut Vec<DataSource>) {
    let project = |name: &str| {
        Project::new(
            ProjectId::generate(),
            name.to_owned(),
            ProjectSlug::from_name(name),
        )
    };
    let web_shop = project("Web shop");
    let reporting = project("Reporting");
    let sqlite_copy = |shop: &DataSource, name: &str, project: Option<ProjectId>| DataSource {
        id: DataSourceId::generate(),
        name: name.to_owned(),
        color: None,
        project,
        ..shop.clone()
    };
    let shop = &mut data_sources[0];
    shop.project = Some(web_shop.id);
    let shop = shop.clone();
    for data_source in data_sources.iter_mut().skip(1) {
        data_source.project = Some(reporting.id);
    }
    data_sources.push(sqlite_copy(&shop, "archive", Some(web_shop.id)));
    data_sources.push(sqlite_copy(&shop, "scratch", None));
    ProjectFile::new(dir.join("projects.toml"))
        .save(&Projects {
            projects: vec![web_shop, reporting],
            ..Projects::default()
        })
        .unwrap();
}

/// `crm` on the MySQL test server, as root, and `erp` on the SQL Server one, as the URL's
/// login (`sa`), where their URLs are set.
fn server_data_sources() -> Vec<(DataSource, Password)> {
    let mut servers = Vec::new();
    if let Ok(url) = std::env::var(MYSQL_URL) {
        let (mut server, _) = server_config(&url, "mysql://");
        server.user = "root".to_owned();
        servers.push((
            server_data_source("crm", ConnectionConfig::Mysql(MysqlConfig { server })),
            Password::new(MYSQL_ROOT_PASSWORD),
        ));
    }
    if let Ok(url) = std::env::var(SQLSERVER_URL) {
        let (server, password) = server_config(&url, "sqlserver://");
        servers.push((
            server_data_source(
                "erp",
                ConnectionConfig::SqlServer(SqlServerConfig { server }),
            ),
            password,
        ));
    }
    servers
}

fn server_data_source(name: &str, config: ConnectionConfig) -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: name.to_owned(),
        color: None,
        safety: dbrover_core::SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config,
    }
}

/// Reads `<scheme>user:password@host:port/database`.
fn server_config(url: &str, scheme: &str) -> (ServerConfig, Password) {
    let rest = url.strip_prefix(scheme).unwrap();
    let (credentials, rest) = rest.split_once('@').unwrap();
    let (user, password) = credentials.split_once(':').unwrap();
    let (address, database) = rest.split_once('/').unwrap();
    let (host, port) = address.split_once(':').unwrap();
    let server = ServerConfig {
        host: host.to_owned(),
        port: port.parse::<u16>().unwrap().into(),
        database: database.to_owned(),
        user: user.to_owned(),
        tls: TlsMode::default(),
        ssh: None,
        password_command: None,
        cloud_sign_in: None,
    };
    (server, Password::new(password))
}

/// Parses `postgres://user:password@host:port/database`, the form the tests' URL takes.
fn postgres_data_source(url: &str) -> (DataSource, Password) {
    let rest = url.strip_prefix("postgres://").unwrap();
    let (credentials, rest) = rest.split_once('@').unwrap();
    let (user, password) = credentials.split_once(':').unwrap();
    let (address, database) = rest.split_once('/').unwrap();
    let (host, port) = address.split_once(':').unwrap();
    let data_source = DataSource {
        id: DataSourceId::generate(),
        name: "warehouse".to_owned(),
        color: Some(SourceColor::Red),
        safety: dbrover_core::SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config: ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: host.to_owned(),
                port: port.parse::<u16>().unwrap().into(),
                database: database.to_owned(),
                user: user.to_owned(),
                tls: TlsMode::default(),
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        }),
    };
    (data_source, Password::new(password))
}

/// A log feed that also receives what the engine logs on its own threads.
///
/// A thread-local subscriber would only see the UI thread, so one global subscriber is
/// installed for the whole run, and each app's log console layer is swapped into it.
fn log_feed() -> log_console::LogFeed {
    type Handle = reload::Handle<Option<LogConsoleLayer>, tracing_subscriber::Registry>;
    static HANDLE: OnceLock<Handle> = OnceLock::new();

    let (layer, feed) = log_console::pipeline();
    let handle = HANDLE.get_or_init(|| {
        let (reloadable, handle) = reload::Layer::new(None);
        let subscriber =
            tracing_subscriber::registry().with(reloadable.with_filter(telemetry::targets()));
        tracing::subscriber::set_global_default(subscriber).unwrap();
        handle
    });
    handle.reload(Some(layer)).unwrap();
    feed
}

fn expand(harness: &mut Harness<'static, DbRoverApp>, labels: &[&str]) {
    for label in labels {
        let expander = format!("Expand {label}");
        step_until_visible(harness, &expander);
        harness.get_by_label(&expander).click();
        harness.run_ok();
    }
}

fn open_console(harness: &mut Harness<'static, DbRoverApp>, data_source: &str, sql: &str) {
    harness.get_by_label(data_source).click_secondary();
    harness.run_ok();
    // The Welcome tab has a card of the same name; the context menu comes first.
    harness
        .get_all_by_label("New query console")
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    let editor = harness.get_by_role(Role::MultilineTextInput);
    editor.focus();
    harness.run_ok();
    harness.get_by_role(Role::MultilineTextInput).type_text(sql);
    harness.run_ok();
}

fn run_all(harness: &mut Harness<'static, DbRoverApp>, finished: &str) {
    harness.get_by_label("Run all").click();
    step_until_visible(harness, finished);
}

fn settle(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.run_ok();
}

fn data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
}

fn sqlite_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "SQLite");
}

fn mysql_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "MySQL / MariaDB");
}

fn sqlserver_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "SQL Server");
}

fn duckdb_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "DuckDB");
}

fn clickhouse_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "ClickHouse");
}

fn cassandra_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "Cassandra / ScyllaDB");
    retype(harness, "Name", "events");
    retype(harness, "Keyspace", "shop");
    retype(harness, "Local datacenter", "datacenter1");
}

fn dynamodb_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness
        .get_all_by_label("New data source")
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    harness.get_by_label_contains("Amazon Web Services").hover();
    harness.run_ok();
    harness.get_by_label("DynamoDB").click();
    harness.run_ok();
    retype(harness, "Name", "orders (AWS)");
    retype(harness, "Profile", "analytics");
    retype(harness, "Region", "eu-west-1");
}

/// A Fabric warehouse from **New data source › Microsoft Azure** (C1f): its preset, the Entra ID
/// sign-in it takes, and what the Service row says about it.
fn cloud_service_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness
        .get_all_by_label("New data source")
        .next()
        .unwrap()
        .click();
    harness.run();
    harness.get_by_label_contains("Microsoft Azure").click();
    step_until_visible(harness, "Microsoft Fabric");
    harness.get_by_label("Microsoft Fabric").click();
    step_until_visible(harness, "New SQL Server data source");
    retype(harness, "Name", "sales warehouse");
    retype(
        harness,
        "Host",
        "abc123xyz.datawarehouse.fabric.microsoft.com",
    );
    retype(harness, "Database", "sales");
    retype(harness, "User", "analyst@contoso.com");
}

fn open_new_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, driver: &str) {
    harness
        .get_all_by_label("New data source")
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    harness.get_by_label(driver).click();
    harness.run_ok();
}

/// Replaces the text of the field labelled `label` with `text`.
fn retype(harness: &mut Harness<'static, DbRoverApp>, label: &str, text: &str) {
    harness
        .get_by_role_and_label(Role::TextInput, label)
        .focus();
    harness.run_ok();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.key_press(egui::Key::Backspace);
    harness
        .get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    harness.run_ok();
}

fn data_source_placeholders(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "staging");
    retype(harness, "Host", "db-${DBROVER_ENV}.internal");
    retype(harness, "Port", "${PGPORT}");
    retype(harness, "User", "${USER}");
}

fn ssh_data_source_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "orders (production)");
    retype(harness, "Host", "10.0.4.12");
    retype(harness, "Database", "orders");
    retype(harness, "User", "reporting");
    harness
        .get_by_label("Connect through an SSH server")
        .click();
    harness.run_ok();
    retype(harness, "SSH host", "bastion.example.com");
    retype(harness, "SSH user", "deploy");
    choose(harness, "SSH agent", "Key file");
    retype(harness, "Key file", "~/.ssh/id_ed25519");
}

/// Picks `choice` in the combo box showing `current`, scrolling to it first: a dialog's fields
/// may scroll, and a box scrolled out of sight can't be clicked.
fn choose(harness: &mut Harness<'static, DbRoverApp>, current: &str, choice: &str) {
    harness
        .get_by(|node| node.role() == Role::ComboBox && node.value().as_deref() == Some(current))
        .scroll_to_me();
    harness.run_ok();
    harness
        .get_by(|node| node.role() == Role::ComboBox && node.value().as_deref() == Some(current))
        .click();
    harness.run_ok();
    harness.get_by_label(choice).click();
    harness.run_ok();
}

/// A PostgreSQL data source behind the `ssh` compose service, saved through the dialog, then
/// connected to for the first time, with a `known_hosts` that doesn't know the server yet.
fn host_key_prompt(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    let ssh = std::env::var(SSH_URL).unwrap();
    let (ssh_host, ssh_port) = ssh.rsplit_once('@').unwrap().1.split_once(':').unwrap();
    let postgres = std::env::var(SSH_POSTGRES_URL).unwrap();
    let (login, rest) = postgres
        .strip_prefix("postgres://")
        .unwrap()
        .split_once('@')
        .unwrap();
    let user = login.split_once(':').unwrap().0;
    let (address, database) = rest.split_once('/').unwrap();
    let (host, port) = address.split_once(':').unwrap();
    let key_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker/ssh/client_ed25519");
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "orders (production)");
    retype(harness, "Host", host);
    retype(harness, "Port", port);
    retype(harness, "Database", database);
    retype(harness, "User", user);
    harness
        .get_by_label("Connect through an SSH server")
        .click();
    harness.run_ok();
    retype(harness, "SSH host", ssh_host);
    retype(harness, "SSH port", ssh_port);
    retype(harness, "SSH user", "dbrover");
    choose(harness, "SSH agent", "Key file");
    retype(harness, "Key file", &key_file.display().to_string());
    harness.get_by_label("Save").click();
    expand(harness, &["orders (production)"]);
    step_until_visible(harness, "Trust the SSH server");
}

/// A console whose session ended under it, here by its own hand so no other session on the
/// test server is touched, then asked to run something.
fn console_reconnect(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    open_console(
        harness,
        &postgres.name,
        "SELECT pg_terminate_backend(pg_backend_pid());",
    );
    run_all(harness, "session settings are gone");
    harness.get_by_role(Role::MultilineTextInput).focus();
    harness.run_ok();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text("SELECT status, count(*) FROM orders GROUP BY status;\n");
    harness.run_ok();
    run_all(harness, "reconnect to go on");
}

/// A table the two consoles of the Server activity scenes fight over. A real table, since the
/// second console must see the first's row; it stays on the test server, one row, unchanged
/// once the scene's connections close and roll back.
const CONTESTED_ORDERS: &str = "\
CREATE TABLE IF NOT EXISTS screenshot_orders (id int PRIMARY KEY, status text NOT NULL);
INSERT INTO screenshot_orders VALUES (3, 'open') ON CONFLICT DO NOTHING;
BEGIN;
UPDATE screenshot_orders SET status = 'paid' WHERE id = 3;
";

/// Server activity (W15) on `warehouse`: one console holds a row in its open transaction,
/// another waits on it, drawn under it; the holder is selected, its details below the list.
fn server_activity(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    open_console(harness, &postgres.name, CONTESTED_ORDERS);
    run_all(harness, "Done in");
    open_console(
        harness,
        &postgres.name,
        "UPDATE screenshot_orders SET status = 'shipped' WHERE id = 3;",
    );
    harness.get_by_label("Run all").click();
    harness.run_ok();
    harness.get_by_label(&postgres.name).click_secondary();
    harness.run_ok();
    harness.get_by_label("Server activity").click();
    step_until(harness, "a session waiting", |harness| {
        harness.query_all_by_label("waiting").next().is_some()
    });
    harness
        .get_all_by_label("idle in transaction")
        .next()
        .unwrap()
        .click();
    step_until_visible(harness, "Transaction open for");
    harness.run_ok();
}

/// The same, with Kill… asking first.
fn server_activity_kill(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    server_activity(harness, fixture);
    if fixture.postgres.is_none() {
        return;
    }
    harness.get_by_label("Kill\u{2026}").click();
    step_until_visible(harness, "This sends:");
    harness.run_ok();
}

/// Customers and their orders as temporary tables, the console's own, so nothing is left on
/// the test server; analysed, so the plan's estimates are the same every time.
const EXPLAINED_SHOP: &str = "\
CREATE TEMP TABLE customers AS
  SELECT g AS id, 'customer ' || g AS name, CASE WHEN g % 3 = 0 THEN 'ES' ELSE 'FR' END AS country
  FROM generate_series(1, 1000) g;
CREATE TEMP TABLE orders AS
  SELECT g AS id, 1 + g % 1000 AS customer_id, (g % 97) * 1.5 AS total
  FROM generate_series(1, 20000) g;
ANALYZE customers;
ANALYZE orders;
";

/// A join of orders and their customers explained by running it (W10): the plan as a tree,
/// the costliest step highlighted and selected, with what each step did.
fn explain_plan(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    open_console(harness, &postgres.name, EXPLAINED_SHOP);
    run_all(harness, "Done in");
    harness.get_by_role(Role::MultilineTextInput).focus();
    harness.run_ok();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_role(Role::MultilineTextInput).type_text(
        "SELECT c.country, count(*) AS orders, sum(o.total) AS total\n\
         FROM orders o\n\
         JOIN customers c ON c.id = o.customer_id\n\
         GROUP BY c.country\n\
         ORDER BY total DESC;",
    );
    harness.run_ok();
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::ALT | egui::Modifiers::SHIFT,
        egui::Key::E,
    );
    step_until_visible(harness, "Actual rows");
}

fn password_prompt(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "staging");
    retype(harness, "Host", "staging.internal");
    harness.get_by_label("Save").click();
    expand(harness, &["staging"]);
    step_until_visible(harness, "Connect to staging");
}

/// An RDS data source whose password is an IAM token, saved through the dialog, then connected
/// to for the first time. Nothing runs: the picture is the question before the first run.
fn password_command_prompt(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "orders (production)");
    retype(
        harness,
        "Host",
        "orders.cluster-c9x2.eu-west-1.rds.amazonaws.com",
    );
    retype(harness, "User", "app_reader");
    harness.get_by_label("Password from a command").click();
    harness.run_ok();
    let command = [
        "aws",
        "rds",
        "generate-db-auth-token",
        "--hostname",
        "{host}",
        "--port",
        "{port}",
        "--username",
        "{user}",
        "--region",
        "eu-west-1",
    ]
    .join("\n");
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Password command")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Password command")
        .type_text(&command);
    harness.run_ok();
    harness.get_by_label("Save").click();
    expand(harness, &["orders (production)"]);
    step_until_visible(harness, "Run this command for a password?");
}

/// A data source whose address and user another program changed, connected to afterwards. The
/// picture is the question: nothing is reached.
fn settings_prompt(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    open_new_data_source_dialog(harness, "PostgreSQL");
    retype(harness, "Name", "analytics");
    retype(harness, "Host", "analytics.internal");
    retype(harness, "User", "analyst");
    harness.get_by_label("Save").click();
    step_until_visible(harness, "Expand analytics");
    let path = fixture.dir.path().join("data_sources.toml");
    let saved = std::fs::read_to_string(&path).unwrap();
    let pulled = saved
        .replace("analytics.internal", "db7.example.com")
        .replace("\"analyst\"", "\"${ANALYTICS_USER}\"");
    assert_ne!(saved, pulled);
    std::fs::write(&path, pulled).unwrap();
    // The window losing the focus and getting it back is when the app reads the file again.
    for focused in [false, true] {
        let viewports = &mut harness.input_mut().viewports;
        viewports.entry(egui::ViewportId::ROOT).or_default().focused = Some(focused);
        harness.step();
    }
    harness.run_ok();
    expand(harness, &["analytics"]);
    step_until_visible(harness, "Connect with the changed settings?");
}

fn open_file_menu_item(harness: &mut Harness<'static, DbRoverApp>, item: &str) {
    harness.get_by_label("File").click();
    harness.run_ok();
    harness.get_by_label(item).click();
    harness.run_ok();
}

fn export_data_sources(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    harness
        .state_mut()
        .answer_file_dialogs_with(&fixture.dir.path().join("dbrover.toml"));
    open_file_menu_item(harness, "Export data sources…");
    harness
        .get_by_role_and_label(Role::CheckBox, "Web shop")
        .click();
    harness.run_ok();
}

/// A file from a teammate: the shop marked differently, a new project with a PostgreSQL data
/// source whose host is a placeholder, and a SQLite file this machine doesn't have.
fn import_preview(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let local = DataSourceFile::new(fixture.dir.path().join("data_sources.toml"))
        .load()
        .unwrap();
    let shop = local[0].clone();
    let reporting = Project::new(
        ProjectId::generate(),
        "Reporting".to_owned(),
        ProjectSlug::from_name("Reporting"),
    );
    let teams_shop = DataSource {
        color: Some(SourceColor::Green),
        ..shop.clone()
    };
    let analytics = DataSource {
        id: DataSourceId::generate(),
        name: "analytics".to_owned(),
        color: Some(SourceColor::Red),
        safety: dbrover_core::SafetyLevel::Normal,
        project: Some(reporting.id),
        mcp_login: None,
        ddl: Default::default(),
        config: ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: "${ANALYTICS_HOST}".to_owned(),
                port: 5432.into(),
                database: "analytics".to_owned(),
                user: "reporting".to_owned(),
                tls: TlsMode::Require,
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        }),
    };
    let archive = DataSource {
        id: DataSourceId::generate(),
        name: "archive".to_owned(),
        color: None,
        safety: dbrover_core::SafetyLevel::Normal,
        project: Some(reporting.id),
        mcp_login: None,
        ddl: Default::default(),
        config: ConnectionConfig::Sqlite(SqliteConfig {
            path: fixture.dir.path().join("archive/2025.db"),
            read_only: true,
        }),
    };
    let file = fixture.dir.path().join("team.toml");
    dbrover_store::write_export(
        &file,
        &[teams_shop, analytics, archive],
        std::slice::from_ref(&reporting),
        None,
    )
    .unwrap();
    harness.state_mut().answer_file_dialogs_with(&file);
    open_file_menu_item(harness, "Import data sources…");
    step_until_visible(harness, "Imports 1 project and 3 data sources.");
}

fn edit_shop(harness: &mut Harness<'static, DbRoverApp>) {
    harness.get_by_label("shop").click_secondary();
    harness.run_ok();
    harness.get_by_label("Edit…").click();
    harness.run_ok();
}

/// Sets `shop`'s safety level through its dialog, as a user would.
fn set_shop_safety(harness: &mut Harness<'static, DbRoverApp>, level: &str) {
    edit_shop(harness);
    harness
        .get_by_role_and_label(Role::RadioButton, level)
        .click();
    harness.run_ok();
    harness.get_by_label("Save").click();
    harness.run_ok();
    step_until_visible(harness, "Expand shop");
}

fn safety_level(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    edit_shop(harness);
    harness.get_by_label("Red").click();
    harness.run_ok();
}

fn careful_confirmation(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    set_shop_safety(harness, "Careful");
    open_console(
        harness,
        "shop",
        "UPDATE orders SET status = 'shipped' WHERE id = 4;\n",
    );
    run_all(harness, "Run on \u{201c}shop\u{201d}?");
}

fn read_only_refusal(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    set_shop_safety(harness, "Read-only");
    open_console(
        harness,
        "shop",
        "DELETE FROM order_items WHERE order_id = 4;\n",
    );
    run_all(harness, "Refused:");
}

fn explorer_menu(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "tables", "orders", "columns"]);
    step_until_visible(harness, "customer_id");
    harness.get_by_label("orders").click_secondary();
    harness.run_ok();
}

/// Opens a menu button and ticks or picks `item` in it, then closes the menu.
fn pick(harness: &mut Harness<'static, DbRoverApp>, menu: &str, item: &str) {
    harness.get_by_label(menu).click();
    harness.run_ok();
    harness.get_by_label(item).click();
    harness.run_ok();
    harness.key_press(egui::Key::Escape);
    harness.run_ok();
}

/// New table with a few columns and a foreign key to `orders`, and the SQL it will run.
fn new_table(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "tables"]);
    step_until_visible(harness, "Expand orders");
    harness.get_by_label("tables").click_secondary();
    harness.run_ok();
    harness.get_by_label("New").hover();
    harness.run_ok();
    harness.get_by_label("Table…").click();
    harness.run_ok();
    retype(harness, "Name", "shipments");
    for (row, name, data_type) in [
        (2, "order_id", "integer"),
        (3, "carrier", "text"),
        (4, "shipped_at", "text"),
    ] {
        harness.get_by_label("Add column").click();
        harness.run_ok();
        retype(harness, &format!("Column {row} name"), name);
        retype(harness, &format!("Column {row} type"), data_type);
    }
    for row in [2, 3] {
        harness
            .get_by_label(&format!("Column {row} nullable"))
            .click();
        harness.run_ok();
    }
    harness.get_by_label("Foreign keys").click();
    harness.run_ok();
    harness.get_by_label("Add foreign key").click();
    harness.run_ok();
    pick(harness, "Foreign key 1 columns", "order_id");
    harness.get_by_label("Foreign key 1 references").click();
    harness.run_ok();
    harness.get_by_label("main.orders").click();
    step_until_visible(harness, "Foreign key 1 referenced columns");
    pick(harness, "Foreign key 1 referenced columns", "id");
    // The foreign key's own "Columns" row label is there too; the tab is the one to click.
    harness
        .get_all_by_label("Columns")
        .find(|node| node.accesskit_node().role() != Role::Label)
        .unwrap()
        .click();
    harness.run_ok();
}

/// Modify table on `orders`: a column renamed and one added, and the `ALTER TABLE`
/// statements that make the change.
fn modify_table(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "tables"]);
    step_until_visible(harness, "Expand orders");
    harness.get_by_label("orders").click_secondary();
    harness.run_ok();
    harness.get_by_label("Modify table…").click();
    step_until_visible(harness, "Column 4 name");
    retype(harness, "Column 4 name", "state");
    harness.get_by_label("Add column").click();
    harness.run_ok();
    retype(harness, "Column 5 name", "shipped_at");
    retype(harness, "Column 5 type", "text");
}

/// Drop… on a data source coloured red, which wants the table's name typed.
fn drop_table(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    edit_shop(harness);
    harness.get_by_label("Red").click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::RadioButton, "Normal")
        .click();
    harness.run_ok();
    harness.get_by_label("Save").click();
    harness.run_ok();
    expand(harness, &["shop", "main", "tables"]);
    step_until_visible(harness, "Expand events");
    harness.get_by_label("events").click_secondary();
    harness.run_ok();
    harness.get_by_label("Drop…").click();
    harness.run_ok();
}

/// New view, its query in the highlighted editor, and the SQL it will run.
fn new_view(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main"]);
    step_until_visible(harness, "Expand views");
    harness.get_by_label("views").click_secondary();
    harness.run_ok();
    harness.get_by_label("New").hover();
    harness.run_ok();
    harness.get_by_label("View…").click();
    harness.run_ok();
    retype(harness, "Name", "shipped_orders");
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Query")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Query")
        .type_text(
            "SELECT o.id, c.name, o.placed_at\nFROM orders o\nJOIN customers c ON c.id = \
             o.customer_id\nWHERE o.status = 'shipped'",
        );
    harness.run_ok();
}

/// New user on the PostgreSQL data source, filled in but not run: the review panel shows the
/// password redacted.
fn new_user(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let Some((postgres, _)) = &fixture.postgres else {
        return;
    };
    expand(harness, &[postgres.name.as_str(), "roles"]);
    harness.get_by_label("roles").click_secondary();
    harness.run_ok();
    harness.get_by_label("New").hover();
    harness.run_ok();
    harness.get_by_label("User…").click();
    harness.run_ok();
    retype(harness, "Name", "report_reader");
    for label in ["Password", "Confirm password"] {
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .focus();
        harness.run_ok();
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .type_text("correct horse battery");
        harness.run_ok();
    }
    harness.get_by_label("Limit to").click();
    harness.run_ok();
    harness.get_by_label("Roles it belongs to").click();
    harness.run_ok();
    // PostgreSQL's own roles are hidden in the tree but offered here, once the folder loads.
    step_until_visible(harness, "pg_read_all_data");
    harness
        .get_by_role_and_label(Role::CheckBox, "pg_read_all_data")
        .click();
    harness.run_ok();
    harness.key_press(egui::Key::Escape);
    harness.run_ok();
}

/// New user on MySQL (W18): a name and a password hashed for `caching_sha2_password`, the
/// statement showing it redacted.
fn new_account(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["crm", "users"]);
    harness.get_by_label("users").click_secondary();
    harness.run_ok();
    harness.get_by_label("New").hover();
    harness.run_ok();
    harness.get_by_label("User…").click();
    step_until_visible(harness, "Authentication");
    retype(harness, "Name", "report");
    type_passwords(harness, "correct horse battery");
    step_until_visible(harness, "Execute");
    harness.run_ok();
}

/// New login on SQL Server (W18): a SQL login hashed (the policy unticked), with a user in
/// the test database reading through `db_datareader`.
fn new_login(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["erp", "logins"]);
    harness.get_by_label("logins").click_secondary();
    harness.run_ok();
    harness.get_by_label("New").hover();
    harness.run_ok();
    harness.get_by_label("Login…").click();
    step_until_visible(harness, "Enforce password policy");
    retype(harness, "Name", "reports_svc");
    type_passwords(harness, "Correct-Horse-2026");
    harness.get_by_label("Enforce password policy").click();
    harness.run_ok();
    harness.get_by_label_contains("Map to databases").click();
    harness.run_ok();
    harness.get_by_label("Database to map").click();
    harness.run_ok();
    // The menu's entry, after the explorer's node of the same name.
    if let Some(entry) = harness.get_all_by_label("dbrover").next_back() {
        entry.click();
    }
    harness.run_ok();
    harness.get_by_label("Add a user there").click();
    step_until_visible(harness, "db_datareader");
    harness.get_by_label("db_datareader").click();
    harness.run_ok();
}

/// SQL Server's folders, and a database's users with system objects shown, each saying its
/// login and roles (W18).
fn sqlserver_users(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness
        .get_by_label("Show system schemas and tables")
        .click();
    harness.run_ok();
    expand(harness, &["erp", "dbrover", "users"]);
    step_until_visible(harness, "dbo");
    harness.run_ok();
}

fn type_passwords(harness: &mut Harness<'static, DbRoverApp>, password: &str) {
    for label in ["Password", "Confirm password"] {
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .focus();
        harness.run_ok();
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .type_text(password);
        harness.run_ok();
    }
}

fn explorer_projects(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.get_by_label("scratch").click_secondary();
    harness.run_ok();
    harness.get_by_label("Move to project").hover();
    harness.run_ok();
}

fn project_menu(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.get_by_label("Web shop").click_secondary();
    harness.run_ok();
}

/// The project with `warehouse` when there is one, so the missing MCP login is warned about;
/// otherwise the SQLite one.
fn project_settings(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let project = if fixture.postgres.is_some() {
        "Reporting"
    } else {
        "Web shop"
    };
    // The page is taller than the room the log console leaves, and the picture is about
    // both the Write row and the warning at the bottom.
    harness.state_mut().close_log_console();
    harness.get_by_label(project).click_secondary();
    harness.run_ok();
    harness.get_by_label("Project settings…").click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::CheckBox, "Allow MCP clients to use this project")
        .click();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::CheckBox, "Write")
        .click();
    harness.run_ok();
    // The warning is below the page's fold.
    if let Some(warning) = harness.query_by_label_contains("No MCP login") {
        warning.scroll_to_me();
        harness.run_ok();
    }
}

/// View › Settings…, on the Editor page.
fn settings_editor(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_settings_page(harness, "Editor");
}

fn settings_mcp(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_settings_page(harness, "MCP");
}

fn settings_keymap(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_settings_page(harness, "Keymap");
}

/// Settings kept in a synced folder chosen on this page. The folders are only shown, so they
/// needn't exist.
fn settings_files(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    let synced = PathBuf::from("/Users/ada/Dropbox/DbRover");
    let data = PathBuf::from("/Users/ada/Library/Application Support/dbrover");
    harness.state_mut().folder_in_use = Some(FolderInUse {
        folders: InstallFolders {
            settings: synced.clone(),
            data: data.clone(),
        },
        source: SettingsFolder::Chosen(ChosenFolder {
            folder: synced,
            copy_from: None,
        }),
        default_settings: PathBuf::from("/Users/ada/.config/dbrover"),
        chosen_file: ChosenFolderFile::new(data.join("settings_folder.toml")),
        git: dbrover_store::GitStatus {
            repository: None,
            has_gitignore: true,
        },
    });
    open_settings_page(harness, "Files");
}

/// Two actions of the manual's examples, one of them a program.
const SETTINGS_ACTIONS: &str = r#"[[action]]
id = "row-count"
name = "Row count"
applies_to = ["table", "view"]
sql = "SELECT count(*) FROM {qualified_name}"

[[action]]
id = "rows-to-jq"
name = "Send rows to jq"
applies_to = ["grid.selection"]
command = ["jq", "-r", ".[] | .email"]
stdin = "json"
"#;

fn settings_actions(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    std::fs::write(fixture.dir.path().join("actions.toml"), SETTINGS_ACTIONS).unwrap();
    open_settings_page(harness, "Custom actions");
    harness.get_by_label("Reload").click();
    step_until_visible(harness, "2 actions");
}

/// Opens the Settings tab on its page `category`.
/// The manual's first report's tab, its runs in the run panel's Past runs, made tall enough to
/// show them all.
fn report_runs(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    report_page(harness, fixture);
    let height = egui::Id::new(("report_run_panel_height", "sales-by-category"));
    harness
        .ctx
        .data_mut(|data| data.insert_temp(height, RUNS_PANEL_HEIGHT));
    harness.run_steps(SETTLE_STEPS);
}

/// The manual's first report, its newest run measured step by step, in the run panel's Profile.
fn report_profile(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    use dbrover_store::{
        CombineMetrics, OutputMetrics, ReportName, ReportRun, RunOrigin, RunOutcome, RunProfile,
        SourceMetrics, SourcePhases, StepMetrics,
    };

    let output = |number: usize, file: &str, size: u64, elapsed_ms: u64, ended_ms: u64| {
        StepMetrics::Output(OutputMetrics {
            number,
            file: file.to_owned(),
            rows: 22,
            size,
            elapsed_ms,
            started_ms: Some(1_260),
            ended_ms: Some(ended_ms),
        })
    };
    let profiled = ReportRun {
        id: None,
        report: ReportName::new("sales-by-category").unwrap(),
        // 5 November 2026, 07:00 UTC: newer than report_page's runs.
        started_at: jiff::Timestamp::from_second(1_793_516_400 + 4 * 86_400).unwrap(),
        elapsed: std::time::Duration::from_millis(2_000),
        outcome: RunOutcome::Finished,
        params: [("since", "2026-10-01"), ("until", "2026-11-01")]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        steps: vec![
            StepMetrics::Source(SourceMetrics {
                id: "lines".to_owned(),
                data_source: "shop".to_owned(),
                rows: 246,
                bytes: 6_500,
                first_row_ms: Some(920),
                elapsed_ms: 1_240,
                batches: None,
                started_ms: Some(10),
                engine: Some("SQLite".to_owned()),
                waits_for: None,
                phases: Some(SourcePhases {
                    connect_ms: 20,
                    server_ms: 900,
                    transfer_ms: 250,
                    load_ms: 60,
                    type_ms: 10,
                }),
                limits: None,
                columns: Vec::new(),
                scanned_bytes: None,
                parts: Vec::new(),
                handed_over: None,
                reused_ms: None,
            }),
            StepMetrics::Combine(CombineMetrics {
                rows: 22,
                bytes: 900,
                first_row_ms: Some(80),
                elapsed_ms: 700,
                peak_memory: Some(3_400_000),
                peak_temp_size: Some(0),
                started_ms: Some(1_260),
                query_ms: Some(95),
                limits: None,
                plan: None,
                parts: Vec::new(),
            }),
            output(1, "sales-by-category-2026-10.xlsx", 7_400, 600, 1_960),
            output(2, "sales-by-category-2026-10.csv", 1_100, 2, 1_962),
        ],
        origin: RunOrigin::App,
        version: None,
        profile: RunProfile {
            reports: Vec::new(),
            peak_memory: Some(84_000_000),
            timeout_ms: Some(1_800_000),
            cores: Some(10),
            dbrover: Some(env!("CARGO_PKG_VERSION").to_owned()),
            kept: None,
            resumed_from: None,
        },
    };
    HistoryFile::new(fixture.dir.path().join("history.sqlite"))
        .open()
        .unwrap()
        .record_run(&profiled, dbrover_store::DEFAULT_RUNS_KEPT)
        .unwrap();
    report_page(harness, fixture);
    let height = egui::Id::new(("report_run_panel_height", "sales-by-category"));
    harness
        .ctx
        .data_mut(|data| data.insert_temp(height, RUNS_PANEL_HEIGHT));
    // A pointer's click: the run panel's tab row takes it, as a person's would.
    let at = harness.get_by_label("Profile").rect().center();
    for pressed in [true, false] {
        harness.input_mut().events.extend([
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        harness.step();
    }
    step_until(harness, "the Profile showing", |harness| {
        harness.query_all_by_label("Run").count() == 2
    });
    harness.run_steps(SETTLE_STEPS);
}

/// The run panel's height in the report-runs picture: as much as the window lets it have.
const RUNS_PANEL_HEIGHT: f32 = 480.0;

/// A report's tab with problems: a data source misspelt and a key an output doesn't have,
/// underlined in the file and listed in the side panel.
fn report_problems(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    use dbrover_store::{ReportFiles, ReportName};

    let files = ReportFiles::new(fixture.dir.path().join("reports"));
    std::fs::create_dir_all(files.dir()).unwrap();
    let text = include_str!("../../../examples/reports/sales-by-category.toml")
        .replace("data_source = \"shop\"", "data_source = \"shops\"")
        .replace("format = \"csv\"", "format = \"csv\"\nsheet = \"Sales\"");
    std::fs::write(
        files.path(&ReportName::new("sales-by-category").unwrap()),
        text,
    )
    .unwrap();
    harness
        .state_mut()
        .use_reports(crate::reports::ReportsSetup {
            results_root: std::path::PathBuf::new(),
            files,
            launcher: Box::new(crate::reports::ProcessLauncher {
                executable: PathBuf::from("dbrover"),
                settings_folder: fixture.dir.path().to_owned(),
            }),
            default_folder: PathBuf::from("/Users/ada/Downloads"),
            work_root: fixture.dir.path().join("report-runs"),
        });
    harness.state_mut().close_log_console();
    step_until_visible(harness, "sales-by-category");
    harness.get_by_label("sales-by-category").click();
    step_until_visible(harness, "2 problems");
    // The chip goes to the first problem, so its underline is in view.
    harness.get_by_label("2 problems").click();
    harness.run_steps(SETTLE_STEPS);
}

/// The manual's first report, run three times: from the tab, from cron, and once past a limit.
fn report_page(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    use dbrover_store::{
        CombineMetrics, OutputMetrics, ReportFiles, ReportName, ReportRun, RunError, RunOrigin,
        RunOutcome, SourceMetrics, StepMetrics,
    };

    let files = ReportFiles::new(fixture.dir.path().join("reports"));
    std::fs::create_dir_all(files.dir()).unwrap();
    std::fs::write(
        files.path(&ReportName::new("sales-by-category").unwrap()),
        include_str!("../../../examples/reports/sales-by-category.toml"),
    )
    .unwrap();
    let source = |elapsed_ms: u64| {
        StepMetrics::Source(SourceMetrics {
            id: "lines".to_owned(),
            data_source: "shop".to_owned(),
            rows: 246,
            bytes: 6_500,
            first_row_ms: Some(elapsed_ms / 3),
            elapsed_ms,
            batches: None,
            started_ms: None,
            engine: None,
            phases: None,
            limits: None,
            waits_for: None,
            columns: Vec::new(),
            scanned_bytes: None,
            parts: Vec::new(),
            handed_over: None,
            reused_ms: None,
        })
    };
    let finished = |day: i64, origin, combine_ms, excel_ms| ReportRun {
        report: ReportName::new("sales-by-category").unwrap(),
        // 1 November 2026, 07:00 UTC, and the days after.
        started_at: jiff::Timestamp::from_second(1_793_516_400 + day * 86_400).unwrap(),
        elapsed: std::time::Duration::from_millis(1_300 + combine_ms + excel_ms),
        outcome: RunOutcome::Finished,
        params: [("since", "2026-10-01"), ("until", "2026-11-01")]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        steps: vec![
            source(1_240 + combine_ms / 4),
            StepMetrics::Combine(CombineMetrics {
                rows: 22,
                bytes: 900,
                first_row_ms: Some(combine_ms - 5),
                elapsed_ms: combine_ms + excel_ms + 2,
                peak_memory: Some(3_400_000),
                peak_temp_size: Some(0),
                started_ms: None,
                query_ms: None,
                limits: None,
                plan: None,
                parts: Vec::new(),
            }),
            StepMetrics::Output(OutputMetrics {
                number: 1,
                file: "sales-by-category-2026-10.xlsx".to_owned(),
                rows: 22,
                size: 7_400,
                elapsed_ms: excel_ms,
                started_ms: None,
                ended_ms: None,
            }),
            StepMetrics::Output(OutputMetrics {
                number: 2,
                file: "sales-by-category-2026-10.csv".to_owned(),
                rows: 22,
                size: 1_100,
                elapsed_ms: 2,
                started_ms: None,
                ended_ms: None,
            }),
        ],
        origin,
        version: None,
        profile: Default::default(),
        id: None,
    };
    let failed = ReportRun {
        outcome: RunOutcome::Failed(RunError {
            step: "source \"lines\"".to_owned(),
            message: "the source returned more than 100 rows, its max_rows".to_owned(),
        }),
        steps: Vec::new(),
        ..finished(1, RunOrigin::App, 300, 500)
    };
    let history = HistoryFile::new(fixture.dir.path().join("history.sqlite"))
        .open()
        .unwrap();
    for run in [
        finished(0, RunOrigin::App, 310, 640),
        failed,
        finished(2, RunOrigin::App, 420, 610),
        finished(3, RunOrigin::Command, 380, 590),
    ] {
        history
            .record_run(&run, dbrover_store::DEFAULT_RUNS_KEPT)
            .unwrap();
    }
    harness
        .state_mut()
        .use_reports(crate::reports::ReportsSetup {
            results_root: std::path::PathBuf::new(),
            files,
            launcher: Box::new(crate::reports::ProcessLauncher {
                executable: PathBuf::from("dbrover"),
                settings_folder: fixture.dir.path().to_owned(),
            }),
            default_folder: PathBuf::from("/Users/ada/Downloads"),
            work_root: fixture.dir.path().join("report-runs"),
        });
    harness.state_mut().close_log_console();
    step_until_visible(harness, "Sales by category");
    harness.get_by_label("Sales by category").click();
    step_until_visible(harness, "from the command line");
    for (label, value) in [("since", "2026-10-01"), ("until", "2026-11-01")] {
        harness
            .get_by_role_and_label(Role::TextInput, label)
            .focus();
        harness.run_ok();
        harness
            .get_by_role_and_label(Role::TextInput, label)
            .type_text(value);
        harness.run_ok();
    }
    harness.key_press(egui::Key::Escape);
    harness.run_steps(SETTLE_STEPS);
}

/// A report's tab from its runs' heading to the line under them that names the step taking
/// the most time.
fn report_runs_region(harness: &Harness<'static, DbRoverApp>) -> Option<egui::Rect> {
    const MARGIN: f32 = 12.0;
    let heading = harness.query_by_label("Runs")?.rect();
    let note = harness
        .query_by_label_contains("An output is written as its rows come")?
        .rect();
    let last = harness
        .query_by_label_contains("takes the most time in every run listed")
        .map_or(note, |line| line.rect());
    // The table's last column ends with its widest date, a start or a parameter's value. The
    // side panel above the run panel names files with dates too, which are left out.
    let table = harness
        .query_all_by_label_contains("2026-")
        .map(|node| node.rect())
        .filter(|rect| rect.min.y > heading.min.y)
        .map(|rect| rect.max.x)
        .fold(note.max.x.max(last.max.x), f32::max);
    Some(egui::Rect::from_min_max(
        egui::pos2(heading.min.x - MARGIN, heading.min.y - MARGIN),
        egui::pos2(table + 2.0 * MARGIN, last.max.y + MARGIN),
    ))
}

/// A chart in the results panel, from the row of tabs above it down to the line that says what
/// was charted. The gallery's pictures are of charts, so the console and the explorer around
/// them are left out, and with them the log console's clock, which every run moves.
fn chart_panel(harness: &Harness<'static, DbRoverApp>) -> Option<egui::Rect> {
    const MARGIN: f32 = 10.0;
    let tabs = harness.query_by_label("Grid")?.rect();
    let note = harness.query_by_label_contains("Charting")?.rect();
    let window = harness.ctx.content_rect();
    Some(egui::Rect::from_min_max(
        egui::pos2(tabs.min.x - MARGIN, tabs.min.y - MARGIN),
        egui::pos2(window.max.x, note.max.y + MARGIN),
    ))
}

fn open_settings_page(harness: &mut Harness<'static, DbRoverApp>, category: &str) {
    harness.get_by_label("View").click();
    harness.run_ok();
    harness.get_by_label_contains("Settings…").click();
    harness.run_ok();
    // The last pages are below the sidebar's edge in the manual's window, where a click
    // misses them.
    harness.get_by_label(category).scroll_to_me();
    harness.run_ok();
    harness.get_by_label(category).click();
    harness.run_ok();
}

/// A few statements an assistant ran, recorded as `dbrover mcp` records them, beside the one
/// the console runs.
fn history_mcp(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let data_sources = DataSourceFile::new(fixture.dir.path().join("data_sources.toml"))
        .load()
        .unwrap();
    let shop = data_sources
        .iter()
        .find(|data_source| data_source.name == "shop")
        .unwrap();
    let history = HistoryFile::new(fixture.dir.path().join("history.sqlite"))
        .open()
        .unwrap();
    let now = jiff::Timestamp::now();
    for (minutes_ago, sql, rows) in [
        (12, "SELECT status, count(*) FROM orders GROUP BY status", 3),
        (9, "SELECT * FROM customers WHERE country = 'ES'", 2),
        (
            4,
            "INSERT INTO customers (name, country) VALUES ('Lucía', 'ES')",
            1,
        ),
    ] {
        history
            .record(&HistoryEntry {
                data_source: shop.id,
                executed_at: now - jiff::SignedDuration::from_mins(minutes_ago),
                sql: sql.to_owned(),
                duration: Some(std::time::Duration::from_millis(3)),
                rows: Some(rows),
                outcome: HistoryOutcome::Ok,
                source: HistorySource::Mcp {
                    client: Some("claude-ai".to_owned()),
                },
            })
            .unwrap();
    }
    open_console(harness, "shop", BEST_CUSTOMERS);
    run_all(harness, "8 rows");
    harness.get_by_label("History").click();
    step_until_visible(harness, "MCP");
}

/// Statements from several places, the grid edit's details open: the value it replaced, and
/// the statement that puts it back.
fn history_audit(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let data_sources = DataSourceFile::new(fixture.dir.path().join("data_sources.toml"))
        .load()
        .unwrap();
    let shop = data_sources
        .iter()
        .find(|data_source| data_source.name == "shop")
        .unwrap();
    let history = HistoryFile::new(fixture.dir.path().join("history.sqlite"))
        .open()
        .unwrap();
    let edit = r#"UPDATE "main"."customers" SET "country" = 'PT' WHERE "id" = '3'"#;
    let change = RowChange {
        table: "main.customers".to_owned(),
        kind: RowChangeKind::Updated {
            key: vec![NamedCell {
                column: "id".to_owned(),
                value: Some("3".to_owned()),
            }],
            cells: vec![ReplacedCell {
                column: "country".to_owned(),
                old: Some("ES".to_owned()),
                new: Some("PT".to_owned()),
            }],
        },
        revert: Some(
            r#"UPDATE "main"."customers" SET "country" = 'ES' WHERE "id" = '3'"#.to_owned(),
        ),
    };
    let now = jiff::Timestamp::now();
    for (minutes_ago, sql, source) in [
        (
            30,
            "CREATE INDEX orders_by_status ON orders (status)",
            HistorySource::ObjectHelper,
        ),
        (
            21,
            "SELECT * FROM customers WHERE country = 'ES'",
            HistorySource::Mcp {
                client: Some("claude-ai".to_owned()),
            },
        ),
        (8, edit, HistorySource::GridEdit(Some(change))),
    ] {
        history
            .record(&HistoryEntry {
                data_source: shop.id,
                executed_at: now - jiff::SignedDuration::from_mins(minutes_ago),
                sql: sql.to_owned(),
                duration: Some(std::time::Duration::from_millis(2)),
                rows: Some(1),
                outcome: HistoryOutcome::Ok,
                source,
            })
            .unwrap();
    }
    open_console(harness, "shop", BEST_CUSTOMERS);
    run_all(harness, "8 rows");
    harness.get_by_label("History").click();
    step_until_visible(harness, "MCP");
    harness.get_by_label(edit).click();
    harness.run_ok();
    step_until_visible(harness, "To put it back:");
}

fn explorer_filter(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "tables", "views"]);
    let filter =
        By::new().predicate(|node| node.placeholder() == Some("Filter, or search the server"));
    harness.get(filter).focus();
    harness.run_ok();
    let filter =
        By::new().predicate(|node| node.placeholder() == Some("Filter, or search the server"));
    harness.get(filter).type_text("order");
    harness.run_ok();
}

fn definition(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "views"]);
    step_until_visible(harness, "order_totals");
    harness.get_by_label("order_totals").click_secondary();
    harness.run_ok();
    harness.get_by_label("Show definition").click();
    // The definition is the value of a read-only text field, not a label.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let loaded = || {
        By::new().predicate(|node| {
            node.value()
                .is_some_and(|text| text.contains("CREATE VIEW"))
        })
    };
    while harness.query_all(loaded()).next().is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the definition never loaded"
        );
        harness.step();
    }
}

/// Generate DDL… on `customers`, with `email` unticked (W20).
fn generate_ddl(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    expand(harness, &["shop", "main", "tables"]);
    step_until_visible(harness, "customers");
    harness.get_by_label("customers").click_secondary();
    harness.run_ok();
    harness.get_by_label("Generate DDL\u{2026}").click();
    step_until_visible(harness, "email");
    harness.get_by_label("email").click();
    harness.run_ok();
}

/// The shop's DDL rules, with a loader's columns added (W20).
fn ddl_rules(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    step_until_visible(harness, "shop");
    harness.get_by_label("shop").click_secondary();
    harness.run_ok();
    harness.get_by_label("DDL rules\u{2026}").click();
    step_until_visible(harness, "Add a loader's columns\u{2026}");
    harness
        .get_by_label("Add a loader's columns\u{2026}")
        .click();
    harness.run_ok();
    harness.get_by_label("Fivetran").click();
    harness.run_ok();
    harness.get_by_label("Hidden by the engine").click();
    harness.run_ok();
}

fn workspace(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    expand(harness, &["shop", "main", "tables", "views"]);
    if let Some((postgres, _)) = &fixture.postgres {
        expand(harness, &[postgres.name.as_str()]);
    }
    open_console(harness, "shop", BEST_CUSTOMERS);
    run_all(harness, "8 rows");
}

/// Quick open over a console, finding `order_items` from a few of its letters (W21f).
fn quick_open(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    workspace(harness, fixture);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::P);
    harness.run_ok();
    harness.event(egui::Event::Text("ordit".to_owned()));
    harness.run_ok();
}

/// Two consoles on the shop side by side, each with its results (W21e).
fn split_panes(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    workspace(harness, fixture);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Backslash);
    step_until(harness, "a second console", |harness| {
        harness.state().open_consoles().count() == 2
    });
    let second = harness
        .get_all_by_role(Role::MultilineTextInput)
        .nth(1)
        .expect("the second pane's editor");
    second.focus();
    harness.run_ok();
    harness
        .get_all_by_role(Role::MultilineTextInput)
        .nth(1)
        .expect("the second pane's editor")
        .type_text(SCRIPT_BY_STATUS);
    harness.run_ok();
    harness
        .get_all_by_label("Run all")
        .nth(1)
        .expect("the second console's Run all")
        .click();
    step_until_visible(harness, "3 rows");
}

/// Orders by status, for the second pane of `split-panes`.
const SCRIPT_BY_STATUS: &str = "SELECT status, count(*) AS orders
FROM orders
GROUP BY status;
";

/// A console in Vim mode, turned on from the Code menu: a search's matches highlighted, and a
/// `:s` typed on the command line (W21i, W21j).
fn vim_mode(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    workspace(harness, fixture);
    harness.get_by_label("Code").click();
    harness.run_ok();
    harness.get_by_label("Vim mode").click();
    step_until_visible(harness, "NORMAL");
    harness.get_by_role(Role::MultilineTextInput).focus();
    harness.run_ok();
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text("gg/orders");
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text(":%s//order_count/g");
    step_until_visible(harness, ":%s//order_count/g");
}

/// The label showing `value` in the grid's `column`, among other labels with the same text
/// (row numbers, other columns).
fn grid_cell<'a>(
    harness: &'a Harness<'static, DbRoverApp>,
    column: &str,
    value: &'a str,
) -> egui_kittest::Node<'a> {
    let header = harness.get_by_label(column).rect();
    harness
        .get_all_by_label(value)
        .find(|node| {
            let x = node.rect().center().x;
            x > header.min.x && x < header.min.x + 140.0
        })
        .unwrap_or_else(|| panic!("no {value:?} under {column:?}"))
}

/// Opens the cell editor on the selected cell, once the table is described and F2 edits.
fn edit_selected_cell(harness: &mut Harness<'static, DbRoverApp>, text: &str) {
    let editing = |harness: &Harness<'static, DbRoverApp>| {
        harness
            .query_by(|node| node.role() == Role::TextInput && node.is_focused())
            .is_some()
    };
    while !editing(harness) {
        harness.key_press(egui::Key::F2);
        harness.step();
    }
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by(|node| node.role() == Role::TextInput && node.is_focused())
        .type_text(text);
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
}

/// A changed cell, a row marked for deletion and a new row, waiting for Submit.
fn grid_changes(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", "SELECT * FROM customers WHERE id <= 4;\n");
    run_all(harness, "4 rows");
    step_until_visible(harness, "Add row");
    harness.get_by_label("grace@example.com").click();
    harness.run_ok();
    edit_selected_cell(harness, "grace.hopper@example.com");
    harness.get_by_label("Edsger Dijkstra").click_secondary();
    harness.run_ok();
    harness.get_by_label("Delete row").click();
    harness.run_ok();
    harness.get_by_label("Add row").click();
    harness.run_ok();
    new_row_cell(harness, 1).click();
    harness.run_ok();
    edit_selected_cell(harness, "Alan Turing");
    step_until_visible(harness, "1 changed cell · 1 new row · 1 deleted row");
}

/// The cell of the added row (the grid's last) in result column `column`, for a table
/// without defaults: until typed into, each of its cells shows `NULL`.
fn new_row_cell<'a>(
    harness: &'a Harness<'static, DbRoverApp>,
    column: usize,
) -> egui_kittest::Node<'a> {
    let bottom = harness
        .get_all_by_label("NULL")
        .map(|node| node.rect().center().y)
        .fold(f32::MIN, f32::max);
    let mut row: Vec<_> = harness
        .get_all_by_label("NULL")
        .filter(|node| (node.rect().center().y - bottom).abs() < 1.0)
        .collect();
    row.sort_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x));
    row.into_iter().nth(column).expect("the new row's cell")
}

/// An order's customer, a link, with its menu open on Referencing rows.
fn follow_key(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", "SELECT * FROM orders;\n");
    run_all(harness, "60 rows");
    step_until_visible(harness, "Add row");
    grid_cell(harness, "customer_id", "6").click_secondary();
    harness.run_ok();
    harness.get_by_label_contains("Referencing rows").click();
    harness.run_ok();
    step_until_visible(harness, "order_items.order_id");
    harness.get_by_label("order_items.order_id").hover();
    harness.run_ok();
}

/// The value panel beside the grid, showing a JSON cell as a tree.
fn value_panel(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(
        harness,
        "shop",
        "SELECT c.name,\n  json_object('email', c.email, 'country', c.country,\n    \
         'orders', json_group_array(o.id)) AS profile\nFROM customers c\n\
         JOIN orders o ON o.customer_id = c.id\nGROUP BY c.id;\n",
    );
    // A join can't be edited, so no Add row: Export… shows the rows are in.
    run_all(harness, "Export…");
    harness.get_by_label("Value").click();
    harness.run_ok();
    harness
        .get_all_by_label_contains("ada@example.com")
        .next()
        .unwrap()
        .click();
    harness.run_ok();
    step_until_visible(harness, "Value of profile");
}

/// The value panel's pictures (W19): a photo of each of the first products, which the scene
/// draws, and three stores' floor areas in Paris as GeoPackage polygons in WGS 84. Added by the
/// value panel's scenes alone, so the other pictures' explorer keeps the shop's tables.
fn add_photos_and_stores(fixture: &Fixture) {
    let connection = rusqlite::Connection::open(fixture.dir.path().join("shop.db")).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE product_photos (product_id INTEGER PRIMARY KEY, photo BLOB NOT NULL);
             CREATE TABLE stores (id INTEGER PRIMARY KEY, name TEXT NOT NULL, area POLYGON);",
        )
        .unwrap();
    for (product, hue) in [(1, [214, 98, 52]), (2, [64, 132, 196]), (3, [92, 160, 96])] {
        connection
            .execute(
                "INSERT INTO product_photos VALUES (?1, ?2)",
                rusqlite::params![product, product_photo(hue)],
            )
            .unwrap();
    }
    for (id, name, (west, south)) in [
        (1, "Rivoli", (2.3445, 48.8590)),
        (2, "Marais", (2.3590, 48.8575)),
        (3, "Bastille", (2.3685, 48.8530)),
    ] {
        let ring = [
            (west, south),
            (west + 0.0040, south),
            (west + 0.0046, south + 0.0021),
            (west + 0.0004, south + 0.0026),
            (west, south),
        ];
        connection
            .execute(
                "INSERT INTO stores VALUES (?1, ?2, ?3)",
                rusqlite::params![id, name, geopackage_polygon(&ring)],
            )
            .unwrap();
    }
}

/// A product's photo, as the fixture draws one: a soft backdrop, a lit floor and the product,
/// a rounded block in its colour.
fn product_photo([red, green, blue]: [u8; 3]) -> Vec<u8> {
    let (width, height) = (480_u32, 320_u32);
    let photo = image::RgbaImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (
            f64::from(x) / f64::from(width),
            f64::from(y) / f64::from(height),
        );
        let inside = (fx - 0.5).abs() < 0.28 && (fy - 0.52).abs() < 0.2;
        let shade = |channel: u8, light: f64| {
            // Within 0..=255 by construction.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let value = (f64::from(channel) * light).clamp(0.0, 255.0) as u8;
            value
        };
        if inside {
            let light = 1.15 - 0.5 * (fy - 0.32);
            image::Rgba([
                shade(red, light),
                shade(green, light),
                shade(blue, light),
                255,
            ])
        } else {
            let backdrop = if fy > 0.72 { 0.82 } else { 0.94 - 0.1 * fy };
            image::Rgba([
                shade(250, backdrop),
                shade(246, backdrop),
                shade(240, backdrop),
                255,
            ])
        }
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(photo)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

/// A polygon's ring as a GeoPackage geometry blob in SRID 4326, without an envelope.
fn geopackage_polygon(ring: &[(f64, f64)]) -> Vec<u8> {
    let mut blob = b"GP\x00\x01".to_vec();
    blob.extend(4326_i32.to_le_bytes());
    blob.extend([1, 3, 0, 0, 0]);
    blob.extend(1_u32.to_le_bytes());
    blob.extend(u32::try_from(ring.len()).unwrap().to_le_bytes());
    for (x, y) in ring {
        blob.extend(x.to_le_bytes());
        blob.extend(y.to_le_bytes());
    }
    blob
}

/// A product's photo in the value panel, drawn.
fn value_image(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    add_photos_and_stores(fixture);
    open_console(harness, "shop", "SELECT * FROM product_photos;\n");
    run_all(harness, "3 rows");
    harness.get_by_label("Value").click();
    harness.run_ok();
    harness
        .get_all_by_label_contains("x'89504e47")
        .next()
        .unwrap()
        .click();
    step_until_visible(harness, "480 × 320 pixels");
}

/// The same photo's bytes in the hex view, a few of them selected.
fn value_hex(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    value_image(harness, fixture);
    harness
        .get_by(|node| {
            node.role() == Role::ComboBox && node.value().as_deref() == Some("Show as Image")
        })
        .click();
    harness.run_ok();
    harness.get_by_label("Hex").click();
    harness.run_ok();
    harness.get_all_by_label("49").next().unwrap().click();
    harness.run_ok();
    harness
        .get_all_by_label("52")
        .next()
        .unwrap()
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run_ok();
}

/// A store's floor area on plain axes, in longitude and latitude.
fn value_map(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    add_photos_and_stores(fixture);
    open_console(harness, "shop", "SELECT * FROM stores;\n");
    run_all(harness, "3 rows");
    harness.get_by_label("Value").click();
    harness.run_ok();
    harness
        .get_all_by_label_contains("x'47500001")
        .next()
        .unwrap()
        .click();
    step_until_visible(harness, "Map of column");
}

/// Every store's area on one map, the selected row's in the accent colour.
fn value_map_column(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    value_map(harness, fixture);
    harness.get_by_label("Map of column").click();
    step_until_visible(harness, "The column's shapes in 3 loaded rows");
}

/// Import CSV… on customers: the columns matched by name, the first rows, and a warning.
fn export_dialog(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", "SELECT * FROM customers;");
    run_all(harness, "Add row");
    harness.get_by_label("Export…").click();
    harness.run_ok();
    harness.get_by_label("CSV for Excel").click();
    harness.run_ok();
}

fn csv_import(harness: &mut Harness<'static, DbRoverApp>, fixture: &Fixture) {
    let file = fixture.dir.path().join("new-customers.csv");
    std::fs::write(
        &file,
        "id,name,email,country\n\
         9,Alan Turing,alan@example.com,GB\n\
         10,Katherine Johnson,,US\n\
         A-11,Linus Torvalds,linus@example.com,FI\n\
         12,Ada Yonath,ada.yonath@example.com,IL\n",
    )
    .unwrap();
    harness.state_mut().pick_csv_file = Box::new(move || Some(file.clone()));
    expand(harness, &["shop", "main", "tables"]);
    step_until_visible(harness, "Expand customers");
    harness.get_by_label("customers").click_secondary();
    harness.run_ok();
    harness.get_by_label("Import CSV…").click();
    step_until_visible(harness, "Source of name");
    harness.run_ok();
}

fn parameters(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(
        harness,
        "shop",
        "SELECT * FROM orders\nWHERE placed_at >= :since\n  AND status = :status;",
    );
    harness.get_by_label("Run").click();
    step_until_visible(harness, "Parameter values");
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, ":since")
        .type_text("2026-01-01");
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, ":status")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, ":status")
        .type_text("shipped");
    harness.run_ok();
}

fn find_replace(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(
        harness,
        "shop",
        "SELECT o.id, c.name\nFROM orders o\nJOIN customers c ON c.id = o.customer_id\n\
         WHERE o.status = 'shipped';\n\nSELECT count(*) FROM orders;",
    );
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        egui::Key::F,
    );
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Find")
        .type_text("orders");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Replace")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Replace")
        .type_text("orders_2026");
    harness.run_ok();
}

fn results_paging(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", ALL_EVENTS);
    run_all(harness, "500 rows, more available");
}

fn multiple_statements(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", SCRIPT);
    run_all(harness, "Done in");
}

fn chart(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", REVENUE_BY_MONTH);
    run_all(harness, "6 rows");
    harness.get_by_label("Chart").click();
    step_until_visible(harness, "Charting 6 rows");
}

/// Runs a statement whose `[chart]` block opens its result on the chart, waits for the chart
/// to be drawn, and gives it the console's height.
fn run_charted(harness: &mut Harness<'static, DbRoverApp>, sql: &str) {
    open_console(harness, "shop", sql);
    harness.get_by_label("Run all").click();
    step_until_visible(harness, "Charting");
    grow_results(harness);
}

/// Gives the results panel all the height the split allows, so a gallery chart is a chart
/// rather than a strip. The splitter keeps its height in egui's temp data under the id
/// `console::view::split` builds, and `VerticalSplit::heights` clamps it to the console.
fn grow_results(harness: &mut Harness<'static, DbRoverApp>) {
    let console = harness
        .state()
        .open_consoles()
        .next()
        .expect("a console to grow the results of")
        .id();
    let id = egui::Id::new(("console_results_height", console.0));
    harness
        .ctx
        .data_mut(|data| data.insert_temp(id, f32::MAX / 2.0));
    harness.run_steps(SETTLE_STEPS);
}

fn chart_bars(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_BARS);
}

fn chart_lines(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_LINES);
}

fn chart_scatter(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_SCATTER);
}

fn chart_series(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_SERIES);
}

fn chart_hbars(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_HBARS);
}

fn chart_area(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_AREA);
}

fn chart_overlay(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_OVERLAY);
}

fn chart_stacked(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_STACKED);
}

fn chart_columns(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_COLUMNS);
}

fn chart_moving_average(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_MOVING_AVERAGE);
}

fn chart_buckets(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    run_charted(harness, CHART_BUCKETS);
}

fn console_error(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", MISSING_TABLE);
    run_all(harness, "no such table");
}

fn run_anyway(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(harness, "shop", DELETE_EVERYTHING);
    run_all(harness, "Run anyway");
}

fn completion(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(
        harness,
        "shop",
        "SELECT o.id, c.\nFROM orders o\nJOIN customers c ON c.id = o.customer_id",
    );
    // Back to just after `c.`, where the list opens on request.
    let after_dot = "SELECT o.id, c.".chars().count();
    let total = "SELECT o.id, c.\nFROM orders o\nJOIN customers c ON c.id = o.customer_id"
        .chars()
        .count();
    for _ in after_dot..total {
        harness.key_press(egui::Key::ArrowLeft);
    }
    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Space);
    // The columns load into the explorer's cache in the background.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while harness.query_by_label("country").is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the columns were never suggested"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        harness.step();
    }
    // The list sizes itself from the frame before; let it grow to its full height.
    harness.run_steps(4);
}

fn problems(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_console(
        harness,
        "shop",
        "SELECT id, status\nFROM orders\nWHERE placed_at = NULL;\n\nSELECT name FROM customers WHERE",
    );
    step_until_visible(harness, "1 error, 1 warning");
    let squiggle = harness
        .state()
        .open_consoles()
        .flat_map(|console| console.squiggle_rects().collect::<Vec<_>>())
        .next()
        .unwrap();
    harness.hover_at(squiggle.center());
    step_until_visible(harness, "never true");
}
