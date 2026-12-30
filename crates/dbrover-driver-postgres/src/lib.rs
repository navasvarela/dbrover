//! PostgreSQL driver for DbRover, built on `tokio-postgres`.
//!
//! Must run inside a tokio runtime: each connection spawns a task that drives the socket.

mod activity;
mod catalog;
mod ddl_detail;
mod execution;
pub mod redshift;
mod roles;
mod schema;
mod search;
mod table;
pub mod time_limit;
mod tls;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::poll_fn;
use std::sync::Arc;

use async_trait::async_trait;
use dbrover_core::{
    CancelHandle, CatalogMatches, CatalogNode, CatalogPath, CatalogSearch, ChildrenPage,
    ChildrenQuery, Connection, DriverError, KeptInGrid, ManagedService, NodeKind, Password,
    PostgresConfig, Rejection, RelationName, ResultCursor, RoleDescription, Route,
    SchemaDescription, SearchableTable, ServerActivity, ServerInfo, SessionId, SessionStop,
    StopOutcome, TableConstraints, TableDescription, TableDetail, TableName, TablesToSearch,
    TransactionStatus,
};
use tokio::task::{JoinError, JoinHandle};
use tokio_postgres::tls::MakeTlsConnect;
use tokio_postgres::{AsyncMessage, Client, SimpleQueryMessage, Socket};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::time_limit::ServerLimit;
pub use tls::TlsSetupError;

/// Shown in `pg_stat_activity`, so a DBA can tell DbRover's sessions apart.
const APPLICATION_NAME: &str = "dbrover";
const PRODUCT: &str = "PostgreSQL";
const REDSHIFT_PRODUCT: &str = "Amazon Redshift";
/// What a message says stopped a statement on Redshift.
const REDSHIFT_SERVER: &str = "Redshift";
const REDSHIFT_ACTIVITY: DriverError =
    DriverError::Unsupported("Redshift's server activity can't be shown yet.");

/// Opens a connection, encrypted as `config.server.tls` says.
///
/// # Errors
///
/// [`DriverError::Connect`] if the TLS settings can't be used (a missing CA file, say), the
/// server is unreachable, the TLS handshake or certificate check fails, the server rejects
/// the credentials, or the database doesn't exist.
///
/// `route` says whether to connect to the server itself or through an SSH tunnel.
pub async fn connect(
    config: &PostgresConfig,
    password: Option<&Password>,
    route: Route,
) -> Result<PostgresConnection, DriverError> {
    let tls = tls::connector(&config.server.tls)
        .map_err(|error| DriverError::Connect(Box::new(error)))?;
    let server = Server {
        config: config.clone(),
        password: password.cloned(),
        tls,
        route,
    };
    let primary = server.open(&config.server.database).await?;
    let (version, description) = server_version(&primary.client)
        .await
        .map_err(connect_error)?;
    let (catalog, server_info) = match redshift::redshift_version(&description) {
        Some(redshift) => (
            Catalog::Redshift,
            ServerInfo::new(REDSHIFT_PRODUCT, redshift).on_service(Some(ManagedService::Redshift)),
        ),
        None => (Catalog::Postgres, ServerInfo::new(PRODUCT, version)),
    };
    let time_limit = config.stop_after.map(|limit| ServerLimit {
        limit,
        server: match catalog {
            Catalog::Postgres => PRODUCT,
            Catalog::Redshift => REDSHIFT_SERVER,
        },
    });

    Ok(PostgresConnection {
        server,
        primary,
        others: HashMap::new(),
        server_info,
        catalog,
        time_limit,
        kept: KeptInGrid::DEFAULT,
    })
}

/// The server's version number and its `version()` text, which names Redshift on Redshift
/// (C1d). Asked with the simple protocol, which prepares nothing a pooler could lose (C1c).
async fn server_version(client: &Client) -> Result<(String, String), tokio_postgres::Error> {
    let messages = client
        .simple_query("SELECT current_setting('server_version'), version()")
        .await?;
    let row = messages.iter().find_map(|message| match message {
        SimpleQueryMessage::Row(row) => Some(row),
        _ => None,
    });
    let column = |index| {
        row.and_then(|row| row.get(index))
            .unwrap_or_default()
            .to_owned()
    };
    Ok((column(0), column(1)))
}

/// Whose catalog the server keeps: PostgreSQL's, or Redshift's, which lists through views of
/// its own (C1d).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Catalog {
    Postgres,
    Redshift,
}

fn connect_error(error: tokio_postgres::Error) -> DriverError {
    DriverError::Connect(Box::new(error))
}

/// A client error, as [`DriverError::Lost`] when it means the session is over.
fn connection_error(error: tokio_postgres::Error) -> DriverError {
    if is_lost(&error) {
        DriverError::Lost(Box::new(error))
    } else {
        DriverError::Connection(Box::new(error))
    }
}

/// Whether `error` means the session is over: the socket closed or failed, the server ended
/// the session (an administrator's `pg_terminate_backend`, a shutdown or a crash), or it
/// reported a connection exception (SQLSTATE class 08).
fn is_lost(error: &tokio_postgres::Error) -> bool {
    use tokio_postgres::error::SqlState;

    if error.is_closed() {
        return true;
    }
    match error.code() {
        Some(code) => {
            code.code().starts_with("08")
                || [
                    SqlState::ADMIN_SHUTDOWN,
                    SqlState::CRASH_SHUTDOWN,
                    SqlState::CANNOT_CONNECT_NOW,
                ]
                .contains(code)
        }
        None => {
            std::error::Error::source(error).is_some_and(|source| source.is::<std::io::Error>())
        }
    }
}

/// A client bound to one database, and the task that drives its socket.
struct DatabaseClient {
    client: Client,
    /// Finishes once `client` is dropped and the server has been told the session is over.
    connection_task: JoinHandle<()>,
}

/// What opening a client needs, kept for the connection's lifetime to open one for each
/// other database the explorer browses.
struct Server {
    config: PostgresConfig,
    /// Kept in memory, for the session's lifetime only.
    password: Option<Password>,
    tls: MakeRustlsConnect,
    route: Route,
}

impl Server {
    async fn open(&self, database: &str) -> Result<DatabaseClient, DriverError> {
        let server = &self.config.server;
        let mut pg_config = tokio_postgres::Config::new();
        // Through a tunnel, `hostaddr` is where the socket goes while `host` stays the name
        // TLS checks the certificate against, as libpq does with both set.
        pg_config.host(&server.host);
        match self.route {
            Route::Direct => pg_config.port(server.port_number()?),
            Route::Tunnel(local) => pg_config.hostaddr(local.ip()).port(local.port()),
        };
        pg_config
            .dbname(database)
            .user(&server.user)
            .application_name(APPLICATION_NAME)
            .ssl_mode(tls::ssl_mode(&server.tls));
        if let Some(password) = &self.password {
            pg_config.password(password.expose());
        }

        let (client, connection) = pg_config
            .connect(self.tls.clone())
            .await
            .map_err(connect_error)?;
        let escapes_backslashes = connection.parameter(PLAIN_BACKSLASHES) == Some("off");
        let connection_task = tokio::spawn(drive_connection(connection, database.to_owned()));
        if escapes_backslashes {
            read_backslashes_plainly(&client, database).await?;
        }
        if let Some(limit) = self.config.stop_after {
            client
                .simple_query(&time_limit::set_statement(limit))
                .await
                .map_err(connect_error)?;
        }
        Ok(DatabaseClient {
            client,
            connection_task,
        })
    }
}

/// The setting that says whether a backslash in a plain string is a character like any other,
/// as standard SQL has it, or escapes the next one. The server reports it when a connection
/// opens, and a pooler keeps it for the client (PgBouncer tracks it).
const PLAIN_BACKSLASHES: &str = "standard_conforming_strings";

/// Has the session read a backslash in a plain string as a character. DbRover writes strings
/// so, and reads them so to tell what a statement does; with the setting off, a string would
/// end somewhere else for the server.
///
/// A server that keeps the setting off is connected to all the same: Redshift isn't known to
/// take it.
async fn read_backslashes_plainly(client: &Client, database: &str) -> Result<(), DriverError> {
    let set = format!("SET {PLAIN_BACKSLASHES} = on");
    match client.simple_query(&set).await {
        Ok(_) => Ok(()),
        Err(error) if is_lost(&error) => Err(connect_error(error)),
        Err(error) => {
            tracing::warn!(database, error = %error, "the server keeps {PLAIN_BACKSLASHES} off");
            Ok(())
        }
    }
}

impl DatabaseClient {
    async fn close(self) -> Result<(), JoinError> {
        drop(self.client);
        self.connection_task.await
    }
}

/// Drives a connection's socket until the client is dropped, logging server notices (from
/// `RAISE NOTICE`, `VACUUM VERBOSE`, "relation already exists, skipping", …) on the way.
///
/// The connection future must be polled through `poll_message` for this: awaiting it
/// directly, as the tokio-postgres examples do, silently drops every notice.
async fn drive_connection(
    mut connection: tokio_postgres::Connection<Socket, TlsStream>,
    database: String,
) {
    while let Some(message) = poll_fn(|cx| connection.poll_message(cx)).await {
        match message {
            Ok(AsyncMessage::Notice(notice)) => {
                tracing::info!(database, "{}: {}", notice.severity(), notice.message());
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(database, error = %error, "PostgreSQL connection closed with an error");
                return;
            }
        }
    }
}

/// What a connection's socket carries: TLS or, with `disable` or a `prefer` the server
/// declined, the bare socket.
type TlsStream = <MakeRustlsConnect as MakeTlsConnect<Socket>>::Stream;

/// A session with a PostgreSQL server.
///
/// PostgreSQL binds each connection to one database, but the explorer lists every database
/// on the server. Browsing a database other than the configured one opens an extra
/// connection to it on first use, kept until the session closes.
pub struct PostgresConnection {
    server: Server,
    primary: DatabaseClient,
    others: HashMap<String, DatabaseClient>,
    server_info: ServerInfo,
    catalog: Catalog,
    /// The data source's time limit, which every connection's `statement_timeout` keeps.
    time_limit: Option<ServerLimit>,
    kept: KeptInGrid,
}

impl PostgresConnection {
    /// The client for the database a catalog path belongs to: the one named by the path's
    /// first segment, or the configured database for the root and for malformed paths (which
    /// the catalog then rejects without ever opening a connection for them).
    async fn client_for(&mut self, path: &CatalogPath) -> Result<&Client, DriverError> {
        let database = match path.segments().first() {
            Some(segment)
                if segment.kind == NodeKind::Database
                    && segment.name != self.server.config.server.database =>
            {
                segment.name.as_str()
            }
            _ => return Ok(&self.primary.client),
        };
        match self.others.entry(database.to_owned()) {
            Entry::Occupied(entry) => Ok(&entry.into_mut().client),
            Entry::Vacant(entry) => {
                let client = self.server.open(database).await?;
                tracing::info!(
                    database,
                    "opened a connection for browsing another database"
                );
                Ok(&entry.insert(client).client)
            }
        }
    }
}

#[async_trait]
impl Connection for PostgresConnection {
    fn server_info(&self) -> &ServerInfo {
        &self.server_info
    }

    async fn ping(&mut self) -> Result<(), DriverError> {
        self.primary
            .client
            .simple_query("SELECT 1")
            .await
            .map(drop)
            .map_err(connection_error)
    }

    /// On Redshift, every database's catalog is read on the connection's own (C1d).
    async fn children(&mut self, path: &CatalogPath) -> Result<Vec<CatalogNode>, DriverError> {
        if self.catalog == Catalog::Redshift {
            return redshift::children(&self.primary.client, path).await;
        }
        let client = self.client_for(path).await?;
        catalog::children(client, path).await
    }

    async fn children_page(
        &mut self,
        path: &CatalogPath,
        query: &ChildrenQuery,
    ) -> Result<ChildrenPage, DriverError> {
        if self.catalog == Catalog::Redshift {
            let nodes = redshift::children(&self.primary.client, path).await?;
            return Ok(ChildrenPage::whole(nodes, query));
        }
        let client = self.client_for(path).await?;
        catalog::children_page(client, path, query).await
    }

    async fn search_catalog(
        &mut self,
        search: &CatalogSearch,
    ) -> Result<Option<CatalogMatches>, DriverError> {
        let client = &self.primary.client;
        Ok(Some(match self.catalog {
            Catalog::Postgres => catalog::search(client, search).await?,
            Catalog::Redshift => redshift::search(client, search).await?,
        }))
    }

    async fn definition(&mut self, path: &CatalogPath) -> Result<String, DriverError> {
        if self.catalog == Catalog::Redshift {
            return redshift::definition(&self.primary.client, path).await;
        }
        let client = self.client_for(path).await?;
        catalog::definition(client, path).await
    }

    /// Always runs on the configured database. The console's connection is its own session,
    /// so there is no other database to pick.
    async fn execute(&mut self, sql: &str) -> Result<Box<dyn ResultCursor>, DriverError> {
        execution::execute(&self.primary.client, sql, self.time_limit, self.kept).await
    }

    /// Roles belong to the server, but what the role owns is counted in the configured
    /// database, where the helpers' statements run.
    ///
    /// Redshift's explorer has no roles folder to describe.
    async fn describe_role(&mut self, path: &CatalogPath) -> Result<RoleDescription, DriverError> {
        if self.catalog == Catalog::Redshift {
            return Err(DriverError::InvalidPath(path.clone()));
        }
        roles::describe(&self.primary.client, path).await
    }

    /// Always on the configured database, the one consoles run on.
    ///
    /// Redshift's tables aren't described for editing, so their rows open read-only: Redshift
    /// doesn't enforce its keys, so an edit by one could change several rows (C7's decision).
    /// Its own description of a table is the explorer's (`redshift::layout`, C7c).
    async fn describe_table(
        &mut self,
        table: &RelationName,
    ) -> Result<Option<TableDescription>, DriverError> {
        match self.catalog {
            Catalog::Postgres => table::describe_table(&self.primary.client, table).await,
            Catalog::Redshift => Ok(None),
        }
    }

    async fn describe_constraints(
        &mut self,
        table: &TableName,
    ) -> Result<TableConstraints, DriverError> {
        match self.catalog {
            Catalog::Postgres => table::describe_constraints(&self.primary.client, table).await,
            Catalog::Redshift => Ok(TableConstraints::default()),
        }
    }

    async fn describe_table_detail(
        &mut self,
        table: &TableName,
    ) -> Result<TableDetail, DriverError> {
        match self.catalog {
            Catalog::Postgres => {
                ddl_detail::describe_table_detail(&self.primary.client, table).await
            }
            Catalog::Redshift => Ok(TableDetail::default()),
        }
    }

    /// Always on the configured database, the one consoles run on. Redshift's catalog has
    /// none of what the schema is read from (C1d).
    async fn describe_schema(
        &mut self,
        schema: &str,
    ) -> Result<Option<SchemaDescription>, DriverError> {
        match self.catalog {
            Catalog::Postgres => schema::describe_schema(&mut self.primary.client, schema).await,
            Catalog::Redshift => Err(DriverError::Unsupported(
                "Redshift's schemas can't be compared yet.",
            )),
        }
    }

    async fn searchable_tables(
        &mut self,
        tables: &TablesToSearch,
    ) -> Result<Vec<SearchableTable>, DriverError> {
        match self.catalog {
            Catalog::Postgres => search::searchable_tables(&self.primary.client, tables).await,
            Catalog::Redshift => Err(DriverError::Unsupported(
                "Redshift's data can't be searched yet.",
            )),
        }
    }

    /// Redshift keeps its sessions in tables of its own (`STV_SESSIONS`, `STV_RECENTS`), not
    /// read yet.
    async fn server_activity(&mut self) -> Result<ServerActivity, DriverError> {
        match self.catalog {
            Catalog::Postgres => activity::read(&self.primary.client).await,
            Catalog::Redshift => Err(REDSHIFT_ACTIVITY),
        }
    }

    async fn stop_session(&mut self, stop: &SessionStop) -> Result<StopOutcome, DriverError> {
        match self.catalog {
            Catalog::Postgres => activity::stop(&self.primary.client, stop).await,
            Catalog::Redshift => Err(REDSHIFT_ACTIVITY),
        }
    }

    async fn own_session(&mut self) -> Result<Option<SessionId>, DriverError> {
        match self.catalog {
            Catalog::Postgres => activity::own_session(&self.primary.client).await.map(Some),
            Catalog::Redshift => Ok(None),
        }
    }

    async fn validate(&mut self, sql: &str) -> Result<Option<Rejection>, DriverError> {
        execution::validate(&self.primary.client, sql).await
    }

    async fn transaction_status(&mut self) -> Result<TransactionStatus, DriverError> {
        execution::transaction_status(&self.primary.client).await
    }

    fn keep_in_grid(&mut self, kept: KeptInGrid) {
        self.kept = kept;
    }

    fn cancel_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(execution::PostgresCancel {
            token: self.primary.client.cancel_token(),
            tls: self.server.tls.clone(),
        })
    }

    async fn close(self: Box<Self>) -> Result<(), DriverError> {
        let Self {
            primary, others, ..
        } = *self;
        let mut first_error = None;
        for client in std::iter::once(primary).chain(others.into_values()) {
            if let Err(error) = client.close().await {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), |error| {
            Err(DriverError::Connection(Box::new(error)))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::str::FromStr;

    use dbrover_core::{FolderKind, ServerConfig, TlsMode, conformance};
    use tokio_postgres::config::Host;

    use super::*;

    /// Points the tests at a server, e.g. `postgres://dbrover:dbrover@localhost:55432/dbrover`
    /// from the repository's `docker-compose.yml`. Tests that need a server are skipped when
    /// it is unset, so `cargo test` works offline.
    const TEST_URL_VAR: &str = "DBROVER_TEST_POSTGRES_URL";
    /// Points at a server that refuses unencrypted connections, the `postgres-tls` service in
    /// `docker-compose.yml`, e.g. `postgres://dbrover:dbrover@localhost:55443/dbrover`.
    const TLS_TEST_URL_VAR: &str = "DBROVER_TEST_POSTGRES_TLS_URL";

    pub(crate) fn test_server() -> Option<(PostgresConfig, Option<Password>)> {
        server_from(TEST_URL_VAR)
    }

    /// The TLS-only server, connected to with `tls`.
    fn tls_test_server(tls: TlsMode) -> Option<(PostgresConfig, Option<Password>)> {
        server_from(TLS_TEST_URL_VAR).map(|(config, password)| (with_tls(config, tls), password))
    }

    fn with_tls(config: PostgresConfig, tls: TlsMode) -> PostgresConfig {
        PostgresConfig {
            server: ServerConfig {
                tls,
                ..config.server
            },
            stop_after: config.stop_after,
        }
    }

    /// The authority that signed the TLS server's certificate.
    fn test_ca_file() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker/postgres-tls/ca.crt")
    }

    fn server_from(variable: &str) -> Option<(PostgresConfig, Option<Password>)> {
        let Ok(url) = std::env::var(variable) else {
            eprintln!("skipping: {variable} is not set");
            return None;
        };
        let parsed = tokio_postgres::Config::from_str(&url).expect("valid test URL");
        let host = match parsed.get_hosts().first() {
            Some(Host::Tcp(host)) => host.clone(),
            other => panic!("test URL needs a TCP host, got {other:?}"),
        };
        let config = PostgresConfig {
            server: ServerConfig {
                host,
                port: parsed
                    .get_ports()
                    .first()
                    .copied()
                    .unwrap_or(PostgresConfig::DEFAULT_PORT)
                    .into(),
                database: parsed
                    .get_dbname()
                    .expect("database in test URL")
                    .to_owned(),
                user: parsed.get_user().expect("user in test URL").to_owned(),
                tls: TlsMode::default(),
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        };
        let password = parsed
            .get_password()
            .map(|bytes| Password::new(String::from_utf8_lossy(bytes)));
        Some((config, password))
    }

    /// What an administrator's `pg_terminate_backend`, or a server restart, looks like to
    /// the client.
    #[tokio::test]
    async fn reports_a_session_the_server_ended_as_lost() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let killer = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let pid: i32 = connection
            .primary
            .client
            .query_one("SELECT pg_backend_pid()", &[])
            .await
            .unwrap()
            .get(0);

        killer
            .primary
            .client
            .execute("SELECT pg_terminate_backend($1)", &[&pid])
            .await
            .unwrap();
        conformance::wait_until("the session ending", || async {
            let sessions: i64 = killer
                .primary
                .client
                .query_one(
                    "SELECT count(*) FROM pg_stat_activity WHERE pid = $1",
                    &[&pid],
                )
                .await
                .unwrap()
                .get(0);
            sessions == 0
        })
        .await;

        conformance::check_lost(Box::new(connection)).await;
    }

    /// W15's blocking scenario: one session holds a row lock in an open transaction, another
    /// waits on it, and a third watches, cancels the waiter and ends the holder.
    #[tokio::test]
    async fn shows_a_waiting_session_under_its_blocker_and_stops_both() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let open = || async {
            Box::new(
                connect(&config, password.as_ref(), Route::Direct)
                    .await
                    .unwrap(),
            )
        };
        let mut watcher = open().await;

        conformance::check_server_activity(
            watcher.as_mut(),
            open().await,
            open().await,
            &conformance::BlockingScript {
                setup: &[
                    "DROP TABLE IF EXISTS w15_activity",
                    "CREATE TABLE w15_activity (id int PRIMARY KEY, n int NOT NULL)",
                    "INSERT INTO w15_activity VALUES (1, 0)",
                ],
                hold: &["BEGIN", "UPDATE w15_activity SET n = n + 1 WHERE id = 1"],
                before_wait: &["SET lock_timeout = '20s'"],
                wait: "UPDATE w15_activity SET n = n + 10 WHERE id = 1",
                wait_listed_as: "UPDATE w15_activity SET n = n + 10 WHERE id = 1",
                teardown: &["DROP TABLE w15_activity"],
                cancels: true,
            },
        )
        .await;
    }

    /// W16's data search, in a database of its own: the catalog walk of the test database
    /// would otherwise list the fixture's tables while this test drops them.
    #[tokio::test]
    async fn finds_a_value_across_tables() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let admin = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let database = format!("w16_search_{}", std::process::id());
        for sql in [
            format!("DROP DATABASE IF EXISTS {database}"),
            format!("CREATE DATABASE {database}"),
        ] {
            admin.primary.client.batch_execute(&sql).await.unwrap();
        }
        let mut searched = config.clone();
        searched.server.database.clone_from(&database);
        let mut connection = connect(&searched, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let write = |table: &dbrover_core::SearchableTable, search: &dbrover_core::DataSearch| {
            dbrover_sql::search_statement(
                dbrover_sql::Dialect::Postgres,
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
                    "CREATE TABLE dbrover_search_customers (id int PRIMARY KEY, \
                     name varchar(80), email text, phone varchar(40), notes text)",
                    "INSERT INTO dbrover_search_customers VALUES \
                     (1, 'Kate O''Brien', 'kate.obrien@example.com', '+44 20 1042 7731', 'VIP'), \
                     (2, 'Liam Hale', 'liam@example.org', NULL, 'asked for 50%_off [today]'), \
                     (3, 'Ana Ruiz', 'ana@example.com', NULL, '50 offers')",
                    "CREATE TABLE dbrover_search_orders (id int PRIMARY KEY, \
                     ref uuid, amount numeric(10, 2), placed date)",
                    "INSERT INTO dbrover_search_orders VALUES \
                     (1042, '3f2c8e1a-9b7d-4c3e-8a1f-0d2b4c6e8f10', 42.50, '2026-11-25'), \
                     (7, '0d2b4c6e-8f10-4c3e-8a1f-3f2c8e1a9b7d', 9.99, '2026-01-02')",
                    "CREATE TABLE dbrover_search_numbers (id int PRIMARY KEY, n int)",
                    "INSERT INTO dbrover_search_numbers VALUES (1, 21042)",
                ],
                teardown: &[
                    "DROP TABLE IF EXISTS dbrover_search_customers",
                    "DROP TABLE IF EXISTS dbrover_search_orders",
                    "DROP TABLE IF EXISTS dbrover_search_numbers",
                ],
                scope: CatalogPath::root()
                    .child(NodeKind::Database, database.clone())
                    .child(NodeKind::Schema, "public"),
                keyed: true,
            },
            &write,
        )
        .await;
        Box::new(connection).close().await.unwrap();
        let drop = format!("DROP DATABASE {database}");
        admin.primary.client.batch_execute(&drop).await.unwrap();
    }

    /// A login outside `pg_read_all_stats` sees every session, but not what other roles run,
    /// and is told which role would show it; it may stop only its own role's sessions.
    #[tokio::test]
    async fn tells_a_login_without_pg_read_all_stats_what_it_cannot_see() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let admin = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let role = format!("w15_watcher_{}", std::process::id());
        admin
            .primary
            .client
            .batch_execute(&format!(
                "DROP ROLE IF EXISTS {role}; CREATE ROLE {role} LOGIN PASSWORD 'watcher'"
            ))
            .await
            .unwrap();
        let mut watcher_config = config.clone();
        watcher_config.server.user.clone_from(&role);
        let mut watcher = connect(
            &watcher_config,
            Some(&Password::new("watcher")),
            Route::Direct,
        )
        .await
        .unwrap();
        let admin_pid: i32 = admin
            .primary
            .client
            .query_one("SELECT pg_backend_pid()", &[])
            .await
            .unwrap()
            .get(0);

        let activity = watcher.server_activity().await.unwrap();
        let own = watcher.own_session().await.unwrap().unwrap();
        Box::new(watcher).close().await.unwrap();
        admin
            .primary
            .client
            .batch_execute(&format!("DROP ROLE {role}"))
            .await
            .unwrap();

        let session = |id: &SessionId| {
            activity
                .sessions
                .iter()
                .find(|session| &session.id == id)
                .unwrap()
        };
        let other = session(&SessionId::Number(i64::from(admin_pid)));
        assert_eq!(
            other.state,
            dbrover_core::SessionState::Hidden,
            "{other:#?}"
        );
        assert_eq!(other.statement, None);
        assert!(other.stops.is_empty());
        let mine = session(&own);
        assert_eq!(mine.state, dbrover_core::SessionState::Active, "{mine:#?}");
        assert!(mine.statement.is_some());
        assert!(!mine.stops.is_empty());
        assert_eq!(
            activity.restrictions,
            [dbrover_core::Restriction {
                hidden: dbrover_core::Hidden::OthersStatements,
                shown_by: "pg_read_all_stats".to_owned(),
            }]
        );
        assert_eq!(
            activity.others_stopped_by.as_deref(),
            Some("pg_signal_backend")
        );
    }

    #[tokio::test]
    async fn conforms_to_the_connection_lifecycle() {
        let Some((config, password)) = test_server() else {
            return;
        };

        let connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();

        assert_eq!(connection.server_info().product, PRODUCT);
        conformance::check_lifecycle(Box::new(connection)).await;
    }

    #[tokio::test]
    async fn wrong_password_is_a_connect_error() {
        let Some((config, _)) = test_server() else {
            return;
        };

        let result = connect(
            &config,
            Some(&Password::new("definitely wrong")),
            Route::Direct,
        )
        .await;

        conformance::check_connect_failure(result);
    }

    #[tokio::test]
    async fn unreachable_server_is_a_connect_error() {
        let config = PostgresConfig {
            server: ServerConfig {
                host: "127.0.0.1".to_owned(),
                // Port 1 (tcpmux) is reserved and has no listener on any normal machine, so the
                // connection is refused immediately instead of timing out.
                port: 1.into(),
                database: "postgres".to_owned(),
                user: "postgres".to_owned(),
                tls: TlsMode::default(),
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        };

        conformance::check_connect_failure(connect(&config, None, Route::Direct).await);
    }

    /// Whether the session's own connection is encrypted, as the server sees it.
    async fn is_encrypted(connection: &PostgresConnection) -> bool {
        connection
            .primary
            .client
            .query_one(
                "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
                &[],
            )
            .await
            .unwrap()
            .get(0)
    }

    /// Through a tunnel the socket goes to a local port while TLS still checks the name the
    /// server was given: the test certificate names `localhost` and `127.0.0.1`, so the same
    /// server under another name is refused even though the tunnel's end is `127.0.0.1`.
    #[tokio::test]
    async fn connects_through_a_tunnel_checking_tls_against_the_servers_name() {
        let verified = TlsMode::VerifyFull {
            ca_file: Some(test_ca_file()),
        };
        let Some((config, password)) = tls_test_server(verified) else {
            return;
        };
        let server = format!(
            "{}:{}",
            config.server.host,
            config.server.port_number().unwrap()
        );
        let route = Route::Tunnel(conformance::forwarder(&server).await);

        let mut connection = connect(&config, password.as_ref(), route).await.unwrap();
        assert!(is_encrypted(&connection).await);
        // Browsing another database opens a connection of its own, through the tunnel too.
        let databases = connection.children(&CatalogPath::root()).await.unwrap();
        let other = databases
            .iter()
            .find(|node| node.label == "postgres")
            .expect("the postgres database");
        connection.children(&other.path).await.unwrap();
        Box::new(connection).close().await.unwrap();

        let mut renamed = config.clone();
        renamed.server.host = "db.invalid".to_owned();
        conformance::check_connect_failure(connect(&renamed, password.as_ref(), route).await);
    }

    #[tokio::test]
    async fn encrypts_when_the_server_requires_it() {
        let modes = [
            TlsMode::Prefer,
            TlsMode::Require,
            TlsMode::VerifyFull {
                ca_file: Some(test_ca_file()),
            },
        ];
        for tls in modes {
            let Some((config, password)) = tls_test_server(tls.clone()) else {
                return;
            };

            let connection = connect(&config, password.as_ref(), Route::Direct)
                .await
                .unwrap_or_else(|error| panic!("{tls:?}: {error:?}"));

            assert!(is_encrypted(&connection).await, "{tls:?}");
            Box::new(connection).close().await.unwrap();
        }
    }

    #[tokio::test]
    async fn runs_browses_and_cancels_over_tls() {
        let Some((config, password)) = tls_test_server(TlsMode::Require) else {
            return;
        };
        let mut connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();

        conformance::check_execution(&mut connection, conformance::Spelling::STANDARD).await;
        // Another database's connection and the cancel request are connections of their own,
        // which the server refuses unless they are encrypted too.
        let other = CatalogPath::root().child(NodeKind::Database, "postgres");
        assert!(!connection.children(&other).await.unwrap().is_empty());
        conformance::check_cancel(&mut connection, "SELECT pg_sleep(60)").await;

        conformance::check_lifecycle(Box::new(connection)).await;
    }

    #[tokio::test]
    async fn refuses_unencrypted_or_unverified_connections_where_they_are_not_allowed() {
        let cases = [
            // The TLS-only server rejects a plain connection.
            (TLS_TEST_URL_VAR, TlsMode::Disable),
            // Its certificate isn't signed by a public authority.
            (TLS_TEST_URL_VAR, TlsMode::VerifyFull { ca_file: None }),
            // The plain server offers no TLS to require.
            (TEST_URL_VAR, TlsMode::Require),
        ];
        for (variable, tls) in cases {
            let Some((config, password)) = server_from(variable) else {
                continue;
            };
            let config = with_tls(config, tls);

            conformance::check_connect_failure(
                connect(&config, password.as_ref(), Route::Direct).await,
            );
        }
    }

    #[tokio::test]
    async fn prefer_falls_back_to_plain_text_without_server_tls() {
        let Some((config, password)) = test_server() else {
            return;
        };
        assert_eq!(config.server.tls, TlsMode::Prefer);

        let connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();

        assert!(!is_encrypted(&connection).await);
        Box::new(connection).close().await.unwrap();
    }

    const FIXTURE_SCHEMA: &str = "dbrover_catalog_test";
    /// One object of every kind the explorer shows, in a schema of its own.
    const FIXTURE: &str = "
        DROP SCHEMA IF EXISTS dbrover_catalog_test CASCADE;
        CREATE SCHEMA dbrover_catalog_test;
        SET search_path TO dbrover_catalog_test;
        CREATE TABLE orders (
            id serial PRIMARY KEY,
            customer text NOT NULL,
            total numeric(10, 2) CHECK (total >= 0)
        );
        CREATE INDEX orders_customer ON orders (customer);
        CREATE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END $$;
        CREATE TRIGGER orders_touch BEFORE UPDATE ON orders
            FOR EACH ROW EXECUTE FUNCTION touch();
        CREATE VIEW big_orders AS SELECT id, total FROM orders WHERE total > 100;
        CREATE MATERIALIZED VIEW order_totals AS
            SELECT customer, sum(total) AS total FROM orders GROUP BY customer;
        CREATE FUNCTION add(a integer, b integer) RETURNS integer
            LANGUAGE sql AS 'SELECT a + b';
        CREATE SEQUENCE invoice_numbers;
    ";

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
    async fn walks_the_catalog_across_databases_and_shows_definitions() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let mut connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        connection
            .primary
            .client
            .batch_execute(FIXTURE)
            .await
            .unwrap();

        // The walk lists every database, role and schema but descends only into what this
        // test made. Other tests running at the same time create and drop databases (W16's
        // `w16_search_<pid>`) and tables in the test database: one listed here but gone by the
        // time the walk opens it fails the walk.
        let database =
            CatalogPath::root().child(NodeKind::Database, config.server.database.clone());
        let roles = folder(&CatalogPath::root(), FolderKind::Roles);
        let schema = database.child(NodeKind::Schema, FIXTURE_SCHEMA);
        let mut nodes = conformance::walk_catalog(&mut connection, 1).await;
        for (start, depth) in [(&roles, 1), (&database, 1), (&schema, 4)] {
            nodes.extend(conformance::walk_catalog_under(&mut connection, start, depth).await);
        }
        conformance::check_invalid_path(&mut connection).await;

        let root_labels = labels_under(&nodes, &CatalogPath::root());
        assert!(
            root_labels.contains(&config.server.database.as_str()),
            "{root_labels:?}"
        );
        assert!(root_labels.contains(&"postgres"), "{root_labels:?}");
        assert_eq!(root_labels.first(), Some(&"roles"), "{root_labels:?}");
        let login = nodes
            .iter()
            .find(|node| node.path == roles.child(NodeKind::Role, config.server.user.clone()))
            .expect("the test server's own role");
        assert_eq!(login.detail.as_deref(), Some("login, superuser"));
        assert!(!login.system);
        assert!(
            nodes
                .iter()
                .any(|node| node.path.parent().as_ref() == Some(&roles) && node.system),
            "PostgreSQL's predefined pg_ roles are system objects"
        );
        let pg_catalog = nodes
            .iter()
            .find(|node| node.path == database.child(NodeKind::Schema, "pg_catalog"))
            .unwrap();
        assert!(pg_catalog.system);

        let orders = folder(&schema, FolderKind::Tables).child(NodeKind::Table, "orders");
        let expected: [(CatalogPath, &[&str]); 9] = [
            (folder(&schema, FolderKind::Tables), &["orders"]),
            (folder(&schema, FolderKind::Views), &["big_orders"]),
            (
                folder(&schema, FolderKind::MaterializedViews),
                &["order_totals"],
            ),
            (
                folder(&schema, FolderKind::Functions),
                &["add(a integer, b integer)", "touch()"],
            ),
            (
                folder(&schema, FolderKind::Sequences),
                &["invoice_numbers", "orders_id_seq"],
            ),
            (
                folder(&orders, FolderKind::Columns),
                &["id", "customer", "total"],
            ),
            (
                folder(&orders, FolderKind::Indexes),
                &["orders_customer", "orders_pkey"],
            ),
            (
                folder(&orders, FolderKind::Constraints),
                &["orders_pkey", "orders_total_check"],
            ),
            (folder(&orders, FolderKind::Triggers), &["orders_touch"]),
        ];
        for (parent, labels) in expected {
            assert_eq!(labels_under(&nodes, &parent), labels, "under {parent}");
        }

        let view = folder(&schema, FolderKind::Views).child(NodeKind::View, "big_orders");
        let view_definition = connection.definition(&view).await.unwrap();
        assert!(
            view_definition.starts_with("CREATE VIEW dbrover_catalog_test.big_orders AS"),
            "{view_definition}"
        );
        let add = folder(&schema, FolderKind::Functions)
            .child(NodeKind::Function, "add(a integer, b integer)");
        assert!(connection.definition(&add).await.unwrap().contains("a + b"));

        Box::new(connection).close().await.unwrap();
    }

    /// A function may be called anything. The name the catalog gives one goes into SQL as it is,
    /// so what is dropped here is the function, and the table its name mentions stays.
    #[tokio::test]
    async fn a_functions_odd_name_stays_a_name() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let mut connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let schema_name = format!("dbrover_odd_names_{}", std::process::id());
        let name = format!("x(); DROP TABLE {schema_name}.kept; --");
        connection
            .primary
            .client
            .batch_execute(&format!(
                "CREATE SCHEMA {schema_name}; CREATE TABLE {schema_name}.kept (); \
                 CREATE FUNCTION {schema_name}.\"{name}\"(\"a) (b\" integer) RETURNS integer \
                 LANGUAGE sql AS 'SELECT 1'"
            ))
            .await
            .unwrap();

        let functions = folder(
            &CatalogPath::root()
                .child(NodeKind::Database, config.server.database.clone())
                .child(NodeKind::Schema, &schema_name),
            FolderKind::Functions,
        );
        let listed = connection.children(&functions).await.unwrap();
        let [function] = listed.as_slice() else {
            panic!("one function: {listed:?}");
        };
        assert_eq!(function.label, format!("\"{name}\"(\"a) (b\" integer)"));
        let definition = connection.definition(&function.path).await.unwrap();
        assert!(definition.contains("SELECT 1"), "{definition}");

        let written = function
            .path
            .quoted_name(dbrover_sql::Dialect::Postgres.quoting())
            .unwrap();
        connection
            .primary
            .client
            .batch_execute(&format!(
                "DROP FUNCTION {written}; DROP TABLE {schema_name}.kept; DROP SCHEMA {schema_name}"
            ))
            .await
            .unwrap();
        Box::new(connection).close().await.unwrap();
    }

    /// The postgres service through PgBouncer in transaction mode, with two server connections
    /// used in turn and protocol-level prepared statements off (C1c).
    const POOLER_URL_VAR: &str = "DBROVER_TEST_PGBOUNCER_URL";

    const POOLER_FIXTURE: &str = "
        DROP SCHEMA IF EXISTS dbrover_pooler_test CASCADE;
        CREATE SCHEMA dbrover_pooler_test;
        CREATE TABLE dbrover_pooler_test.invoices (id integer PRIMARY KEY, total numeric);
        CREATE VIEW dbrover_pooler_test.big_invoices AS
            SELECT id FROM dbrover_pooler_test.invoices WHERE total > 100;
    ";

    /// Everything the driver asks the server for itself, in turn on two connections that share
    /// the pooler's server connections: a statement prepared by name on one server connection
    /// and bound on the next isn't found there.
    ///
    /// The conformance suite's checks are left out: each keeps a temporary table across
    /// statements, which only a session pooler or a direct connection keeps.
    #[tokio::test]
    async fn browses_describes_and_checks_behind_a_transaction_pooler() {
        let Some((config, password)) = server_from(POOLER_URL_VAR) else {
            return;
        };
        let mut first = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let mut second = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        first
            .primary
            .client
            .batch_execute(POOLER_FIXTURE)
            .await
            .unwrap();
        let schema = CatalogPath::root()
            .child(NodeKind::Database, config.server.database.clone())
            .child(NodeKind::Schema, "dbrover_pooler_test");
        let invoices = folder(&schema, FolderKind::Tables).child(NodeKind::Table, "invoices");
        let view = folder(&schema, FolderKind::Views).child(NodeKind::View, "big_invoices");
        let unquoted = |name: &str| dbrover_core::Identifier {
            name: name.to_owned(),
            quoted: false,
        };
        let table = RelationName {
            schema: Some(unquoted("dbrover_pooler_test")),
            name: unquoted("invoices"),
        };
        let roles = folder(&CatalogPath::root(), FolderKind::Roles);
        let own_role = roles.child(NodeKind::Role, config.server.user.clone());
        let search = CatalogSearch::new("invoices");

        for _ in 0..3 {
            for connection in [&mut first, &mut second] {
                let tables = connection
                    .children(&folder(&schema, FolderKind::Tables))
                    .await
                    .unwrap();
                assert_eq!(tables.len(), 1);
                let columns = connection
                    .children(&folder(&invoices, FolderKind::Columns))
                    .await
                    .unwrap();
                assert_eq!(columns.len(), 2);
                assert!(connection.definition(&view).await.unwrap().contains("100"));
                let described = connection.describe_table(&table).await.unwrap();
                assert_eq!(described.map(|table| table.columns.len()), Some(2));
                let found = connection.search_catalog(&search).await.unwrap();
                assert!(found.is_some_and(|found| !found.nodes.is_empty()));
                let rejection = connection
                    .validate("SELECT missing FROM dbrover_pooler_test.invoices")
                    .await
                    .unwrap();
                assert!(rejection.is_some());
                assert!(!connection.children(&roles).await.unwrap().is_empty());
                connection.describe_role(&own_role).await.unwrap();
            }
        }

        let sql = "SELECT n n n FROM dbrover_pooler_test.invoices";
        let rejection = first.validate(sql).await.unwrap().expect("a syntax error");
        assert_eq!(rejection.position, Some("SELECT n n ".len()));
        assert_eq!(
            first
                .validate("SELECT id FROM dbrover_pooler_test.invoices -- a comment")
                .await
                .unwrap(),
            None
        );

        // A read-only data source's guard (W11): the transaction pins one server connection.
        for sql in ["BEGIN READ ONLY", "SELECT count(*) FROM pg_class"] {
            first.execute(sql).await.unwrap().finish().await.unwrap();
        }
        assert_eq!(
            first.transaction_status().await.unwrap(),
            TransactionStatus::InTransaction
        );
        let refused = first
            .execute("INSERT INTO dbrover_pooler_test.invoices VALUES (1, 1)")
            .await;
        assert!(matches!(refused, Err(DriverError::Statement { .. })));
        first
            .execute("ROLLBACK")
            .await
            .unwrap()
            .finish()
            .await
            .unwrap();
        Box::new(first).close().await.unwrap();
        Box::new(second).close().await.unwrap();
    }

    /// Redshift's system views, made from `information_schema` (C1d, C7c).
    const REDSHIFT_STAND_IN: &str = redshift::STAND_IN_SQL;

    /// Redshift's tree, on PostgreSQL with [`REDSHIFT_STAND_IN`] first on the search path, as
    /// Redshift's own views are in `pg_catalog`. Walked as the conformance walk does, without
    /// definitions: `SHOW TABLE` is Redshift's alone.
    #[tokio::test]
    async fn walks_redshifts_catalog_through_its_system_views() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let mut connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        connection
            .primary
            .client
            .batch_execute(REDSHIFT_STAND_IN)
            .await
            .unwrap();
        connection
            .primary
            .client
            .batch_execute("SET search_path TO dbrover_redshift_stand_in, pg_catalog")
            .await
            .unwrap();
        connection.catalog = Catalog::Redshift;

        let mut nodes = Vec::new();
        let mut frontier = vec![CatalogPath::root()];
        for _ in 0..6 {
            let mut next = Vec::new();
            for path in frontier {
                for node in connection.children(&path).await.unwrap() {
                    assert_eq!(node.path.parent().as_ref(), Some(&path));
                    if node.has_children && !node.system {
                        next.push(node.path.clone());
                    }
                    nodes.push(node);
                }
            }
            frontier = next;
        }
        conformance::check_invalid_path(&mut connection).await;

        let root_labels = labels_under(&nodes, &CatalogPath::root());
        assert!(root_labels.contains(&"postgres"), "{root_labels:?}");
        assert!(!root_labels.contains(&"roles"), "{root_labels:?}");
        let database =
            CatalogPath::root().child(NodeKind::Database, config.server.database.clone());
        let schema = database.child(NodeKind::Schema, "dbrover_redshift_sales");
        let orders = folder(&schema, FolderKind::Tables).child(NodeKind::Table, "orders");
        let materialized = folder(&schema, FolderKind::MaterializedViews);
        let expected: [(CatalogPath, &[&str]); 8] = [
            (
                schema.clone(),
                &[
                    "tables",
                    "views",
                    "materialized views",
                    "functions",
                    "procedures",
                ],
            ),
            (folder(&schema, FolderKind::Tables), &["orders"]),
            (folder(&schema, FolderKind::Views), &["big_orders"]),
            (materialized.clone(), &["daily_orders", "order_totals"]),
            (
                materialized
                    .child(NodeKind::MaterializedView, "order_totals")
                    .child(NodeKind::Folder(FolderKind::Columns), "columns"),
                &["customer_id", "total"],
            ),
            (
                folder(&schema, FolderKind::Functions),
                &["order_total(integer)"],
            ),
            (
                folder(&schema, FolderKind::Procedures),
                &["refresh_totals(integer, character varying)"],
            ),
            (
                folder(&orders, FolderKind::Columns),
                &["id", "customer_id", "created_at", "total"],
            ),
        ];
        for (parent, labels) in expected {
            assert_eq!(labels_under(&nodes, &parent), labels, "under {parent}");
        }
        let detail_of = |nodes: &[CatalogNode], path: &CatalogPath| {
            let node = nodes.iter().find(|node| node.path == *path).unwrap();
            node.detail.clone().unwrap_or_default()
        };
        let columns = folder(&orders, FolderKind::Columns);
        for (column, expected) in [
            (
                "id",
                "integer, not null, encode az64, sort key 2 — the order's id",
            ),
            ("customer_id", "integer, encode az64, distribution key"),
            ("created_at", "timestamp without time zone, sort key 1"),
            ("total", "numeric"),
        ] {
            let path = columns.child(NodeKind::Column, column);
            assert_eq!(detail_of(&nodes, &path), expected, "{column}");
        }
        assert_eq!(
            detail_of(&nodes, &orders),
            "distribution KEY(customer_id), sort key (created_at, id), 1234 rows, 12 MB"
        );
        let found = nodes.iter().find(|node| node.path == orders).unwrap();
        assert!(found.has_definition, "a table of the connected database");
        let stale = |name: &str| {
            let path = materialized.child(NodeKind::MaterializedView, name);
            detail_of(&nodes, &path)
        };
        assert_eq!(
            (
                stale("order_totals").as_str(),
                stale("daily_orders").as_str()
            ),
            ("stale", "")
        );
        let function = folder(&schema, FolderKind::Functions)
            .child(NodeKind::Function, "order_total(integer)");
        assert_eq!(detail_of(&nodes, &function), "returns numeric");
        let procedure = folder(&schema, FolderKind::Procedures).child(
            NodeKind::Procedure,
            "refresh_totals(integer, character varying)",
        );
        let shown = |path: &CatalogPath| {
            nodes
                .iter()
                .any(|node| node.path == *path && node.has_definition)
        };
        assert!(shown(&procedure) && !shown(&function));

        // A user who may not read SVV_TABLE_INFO gets none of its rows: the table's keys, and
        // the line saying why its size is missing.
        connection
            .primary
            .client
            .batch_execute("DELETE FROM dbrover_redshift_stand_in.stand_in_table_info")
            .await
            .unwrap();
        let tables = connection
            .children(&folder(&schema, FolderKind::Tables))
            .await
            .unwrap();
        assert_eq!(
            detail_of(&tables, &orders),
            format!(
                "distribution KEY(customer_id), sort key (created_at, id), {}",
                redshift::NO_TABLE_INFO
            )
        );
        assert_eq!(connection.children(&columns).await.unwrap().len(), 4);
        assert!(
            nodes
                .iter()
                .any(|node| node.label == "pg_catalog" && node.system)
        );

        let found = connection
            .search_catalog(&CatalogSearch::new("ORDERS"))
            .await
            .unwrap()
            .unwrap();
        // Other tests' schemas may have tables of the same names.
        let paths: Vec<_> = found
            .nodes
            .iter()
            .map(|node| node.path.clone())
            .filter(|path| path.name_of(NodeKind::Schema) == Some("dbrover_redshift_sales"))
            .collect();
        assert_eq!(
            paths,
            [
                folder(&schema, FolderKind::Views).child(NodeKind::View, "big_orders"),
                materialized.child(NodeKind::MaterializedView, "daily_orders"),
                orders.clone()
            ]
        );
        let table = RelationName {
            schema: Some(dbrover_core::Identifier {
                name: "dbrover_redshift_sales".to_owned(),
                quoted: false,
            }),
            name: dbrover_core::Identifier {
                name: "orders".to_owned(),
                quoted: false,
            },
        };
        assert_eq!(connection.describe_table(&table).await.unwrap(), None);

        connection
            .primary
            .client
            .batch_execute(
                "DROP SCHEMA dbrover_redshift_stand_in CASCADE; \
                 DROP SCHEMA dbrover_redshift_sales CASCADE",
            )
            .await
            .unwrap();
        Box::new(connection).close().await.unwrap();
    }

    /// The first value of the first row `sql` answers with.
    async fn first_value(connection: &mut PostgresConnection, sql: &str) -> Option<String> {
        let mut cursor = connection.execute(sql).await.unwrap();
        let page = cursor.next_page(1).await.unwrap();
        cursor.finish().await.unwrap();
        page.into_iter().next()?.into_iter().next()?
    }

    /// C7e's exit, on PostgreSQL, whose `statement_timeout` Redshift shares: a data source with
    /// a one-second limit has a two-second statement stopped by the server, saying which limit
    /// stopped it, on every connection it opens; one without a limit sends none.
    #[tokio::test]
    async fn the_server_stops_a_statement_at_the_data_sources_limit() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let mut unlimited = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        assert_eq!(
            first_value(&mut unlimited, "SHOW statement_timeout")
                .await
                .as_deref(),
            Some("0")
        );
        Box::new(unlimited).close().await.unwrap();

        let limited = PostgresConfig {
            stop_after: dbrover_core::TimeLimit::from_seconds(1),
            ..config
        };
        let mut connection = connect(&limited, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        assert_eq!(
            first_value(&mut connection, "SHOW statement_timeout")
                .await
                .as_deref(),
            Some("1s")
        );
        // The server describes the result before it runs the statement, so the cancel comes
        // with its rows.
        let error = match connection.execute("SELECT pg_sleep(2)").await {
            Ok(mut cursor) => cursor.next_page(1).await.unwrap_err(),
            Err(error) => error,
        };
        let said = dbrover_core::describe_error(&error);
        assert!(
            said.contains("PostgreSQL stopped it after 1 s, this data source's limit")
                && said.contains("Raise Stop statements after"),
            "{said}"
        );
        assert!(matches!(
            &error,
            DriverError::Statement { sqlstate: Some(code), .. } if code == "57014"
        ));
        // A connection to another database, opened for its catalog, has the limit too.
        let other = connection
            .client_for(&CatalogPath::root().child(NodeKind::Database, "postgres"))
            .await
            .unwrap();
        let shown = other.simple_query("SHOW statement_timeout").await.unwrap();
        assert!(shown.iter().any(
            |message| matches!(message, SimpleQueryMessage::Row(row) if row.get(0) == Some("1s"))
        ));
        Box::new(connection).close().await.unwrap();
    }

    /// The setting decides where a string with a backslash in it ends. A database can turn it
    /// off for everyone who connects, and DbRover reads and writes strings as if it were on.
    #[tokio::test]
    async fn a_backslash_is_a_character_whatever_the_databases_setting() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let database = format!("backslashes_{}", std::process::id());
        let admin = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        for sql in [
            format!("DROP DATABASE IF EXISTS {database}"),
            format!("CREATE DATABASE {database}"),
            format!("ALTER DATABASE {database} SET standard_conforming_strings = off"),
        ] {
            admin.primary.client.batch_execute(&sql).await.unwrap();
        }

        let mut elsewhere = config.clone();
        elsewhere.server.database.clone_from(&database);
        let mut connection = connect(&elsewhere, password.as_ref(), Route::Direct)
            .await
            .unwrap();
        let read = first_value(&mut connection, r"SELECT 'a\'").await;
        Box::new(connection).close().await.unwrap();
        admin
            .primary
            .client
            .batch_execute(&format!("DROP DATABASE {database}"))
            .await
            .unwrap();
        assert_eq!(read.as_deref(), Some(r"a\"));
    }

    #[tokio::test]
    async fn runs_pages_cancels_and_reports_error_positions() {
        let Some((config, password)) = test_server() else {
            return;
        };
        let mut connection = connect(&config, password.as_ref(), Route::Direct)
            .await
            .unwrap();

        conformance::check_execution(&mut connection, conformance::Spelling::STANDARD).await;
        conformance::check_transactions(&mut connection, conformance::Spelling::STANDARD).await;
        conformance::check_describe_table(
            &mut connection,
            conformance::UnquotedNames::IgnoreCase,
            conformance::Spelling::STANDARD,
        )
        .await;
        conformance::check_validate(&mut connection, conformance::Spelling::STANDARD).await;
        conformance::check_cancel(&mut connection, "SELECT pg_sleep(60)").await;

        Box::new(connection).close().await.unwrap();
    }
}
