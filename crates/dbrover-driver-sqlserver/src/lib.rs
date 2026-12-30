//! SQL Server and Azure SQL driver for DbRover, built on `tiberius`.
//!
//! Signs in with a SQL Server login. Every statement is sent as a plain batch (a TDS
//! `SQLBatch`), never through `sp_executesql`, so the temporary tables, variables and `SET`
//! options it creates belong to the session, as in SQL Server's own tools. Must run inside a
//! tokio runtime.

mod activity;
mod catalog;
mod constraint;
mod ddl_detail;
mod errors;
mod execution;
mod principals;
mod search;
mod table;
mod tls;
mod values;
mod warehouse;

use std::sync::Arc;

use async_trait::async_trait;
use dbrover_core::{
    BareNames, BoxError, CancelHandle, CatalogNode, CatalogPath, Cell, CloudSignIn, Connection,
    DriverError, KeptInGrid, Password, PrincipalDescription, QuoteEscape, Quoting, Rejection,
    RelationName, ResultCursor, Route, RoutineNames, SearchableTable, ServerActivity, ServerInfo,
    SessionId, SessionStop, SqlServerConfig, StopOutcome, TableConstraints, TableDescription,
    TableDetail, TableName, TablesToSearch, TransactionStatus, UserManagement,
};
use tiberius::{AuthMethod, Client, Config};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

pub use tls::TlsSetupError;

/// Shown in `sys.dm_exec_sessions.program_name`, so a DBA can tell DbRover's sessions apart.
const APPLICATION_NAME: &str = "dbrover";

/// What the SQL this driver writes quotes names with: brackets, which mean an identifier
/// whatever the session's `QUOTED_IDENTIFIER`. The same as `dbrover-sql`'s SQL Server dialect.
pub(crate) const SQL_SERVER_QUOTING: Quoting = Quoting {
    identifier_open: '[',
    identifier_close: ']',
    identifier_escape: QuoteEscape::Doubled,
    backslash_escapes: false,
    string_prefix: "N",
    bare_names: BareNames::Lowercase,
    quote_escape: QuoteEscape::Doubled,
    routine_names: RoutineNames::Stored,
};

/// The session options SQL Server's own tools and its ODBC and OLE DB drivers set on every
/// connection; a bare TDS login gets the server's older defaults instead. Without them,
/// `"name"` is a string rather than an identifier, `= NULL` is true for nulls, and indexes on
/// computed columns and indexed views refuse changes.
const SESSION_OPTIONS: &str = "SET QUOTED_IDENTIFIER ON; SET ANSI_NULLS ON; \
     SET ANSI_PADDING ON; SET ANSI_WARNINGS ON; SET ANSI_NULL_DFLT_ON ON; \
     SET CONCAT_NULL_YIELDS_NULL ON; SET ARITHABORT ON";

pub(crate) type SqlClient = Client<Compat<TcpStream>>;

/// Opens a connection, encrypted as `config.server.tls` says.
///
/// # Errors
///
/// [`DriverError::Connect`] if the TLS settings can't be used (a missing CA file, say), the
/// server is unreachable, the TLS handshake or certificate check fails, the server rejects
/// the login, or the database doesn't exist or the login may not open it.
pub async fn connect(
    config: &SqlServerConfig,
    password: Option<&Password>,
    route: Route,
) -> Result<SqlServerConnection, DriverError> {
    tls::install_crypto_provider();
    let mut tiberius_config = base_config(config, config.server.port_number()?, password);
    tls::configure(&mut tiberius_config, &config.server.tls).map_err(connect_error)?;
    let mut client = open_client(tiberius_config, route).await?;
    client
        .simple_query(SESSION_OPTIONS)
        .await
        .map_err(connect_error)?
        .into_results()
        .await
        .map_err(connect_error)?;
    let server_info = server_info(&mut client, &config.server.host)
        .await
        .map_err(connect_error)?;
    Ok(SqlServerConnection {
        client: Arc::new(Mutex::new(client)),
        cancel: Arc::new(execution::CancelSlot::default()),
        catalog: warehouse::support(server_info.service),
        server_info,
        statistics_xml: false,
        kept: KeptInGrid::DEFAULT,
    })
}

fn base_config(config: &SqlServerConfig, port: u16, password: Option<&Password>) -> Config {
    let server = &config.server;
    let mut tiberius_config = Config::new();
    tiberius_config.host(&server.host);
    tiberius_config.port(port);
    tiberius_config.database(&server.database);
    tiberius_config.application_name(APPLICATION_NAME);
    // `tiberius` gives up on a statement after 30 seconds without a reply by default, and
    // leaves the connection unusable. A console's statements may rightly run for hours; ⌘.
    // stops one.
    tiberius_config.command_timeout(None);
    let secret = password.map_or("", Password::expose);
    // An Entra ID token signs in through TDS's federated authentication, which carries no
    // user name: the token says who it is.
    let authentication = match &server.cloud_sign_in {
        Some(CloudSignIn::Entra { .. }) => AuthMethod::aad_token(secret),
        _ => AuthMethod::sql_server(&server.user, secret),
    };
    tiberius_config.authentication(authentication);
    tiberius_config
}

/// Connects and signs in, following one redirect: Azure SQL's gateway may answer the login
/// by naming the server that holds the database, which the client must then connect to.
///
/// The socket goes where `route` says, while `config` keeps the server's name for TLS.
async fn open_client(mut config: Config, route: Route) -> Result<SqlClient, DriverError> {
    let address = match route {
        Route::Direct => config.get_addr(),
        Route::Tunnel(local) => local.to_string(),
    };
    let tcp = tcp_connect(&address).await?;
    match Client::connect(config.clone(), tcp.compat_write()).await {
        Ok(client) => Ok(client),
        Err(tiberius::error::Error::Routing { host, port }) if route == Route::Direct => {
            config.host(&host);
            config.port(port);
            let tcp = tcp_connect(&config.get_addr()).await?;
            Client::connect(config, tcp.compat_write())
                .await
                .map_err(connect_error)
        }
        // The tunnel only reaches the server it was opened to.
        Err(tiberius::error::Error::Routing { host, port }) => Err(DriverError::Connect(
            format!(
                "the server redirected the login to {host}:{port}, which the SSH tunnel \
                 doesn't reach"
            )
            .into(),
        )),
        Err(error) => Err(connect_error(error)),
    }
}

async fn tcp_connect(address: &str) -> Result<TcpStream, DriverError> {
    let tcp = TcpStream::connect(address).await.map_err(connect_error)?;
    // Statements and their replies are small messages; waiting to batch them only adds
    // latency.
    tcp.set_nodelay(true).map_err(connect_error)?;
    Ok(tcp)
}

/// `SERVERPROPERTY('ProductVersion')` is `16.0.4305.5` on SQL Server 2022; Azure SQL reports
/// itself as edition `SQL Azure`. `EngineEdition` and the host name tell Synapse's pools and
/// Fabric apart (C1e).
async fn server_info(client: &mut SqlClient, host: &str) -> tiberius::Result<ServerInfo> {
    let row = client
        .simple_query(
            "SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(128)), \
             CAST(SERVERPROPERTY('Edition') AS nvarchar(128)), \
             CAST(SERVERPROPERTY('EngineEdition') AS int)",
        )
        .await?
        .into_row()
        .await?;
    let text = |index: usize| {
        row.as_ref()
            .and_then(|row| column::<&str>(row, index))
            .unwrap_or_default()
            .to_owned()
    };
    let engine_edition = row.as_ref().and_then(|row| column::<i32>(row, 2));
    let service = warehouse::service_of(engine_edition, host);
    let product = match service {
        Some(service) => service.display_name(),
        None if text(1) == "SQL Azure" => "Azure SQL",
        None => "SQL Server",
    };
    Ok(ServerInfo::new(product, text(0)).on_service(service))
}

/// Column `index` of `row`, or `None` if it is `NULL` or not a `T`. Never
/// `tiberius::Row::get`, which panics on a type it can't convert.
pub(crate) fn column<'a, T: tiberius::FromSql<'a>>(
    row: &'a tiberius::Row,
    index: usize,
) -> Option<T> {
    row.try_get(index).ok().flatten()
}

fn connect_error(error: impl Into<BoxError>) -> DriverError {
    DriverError::Connect(error.into())
}

/// A failure of the connection, as [`DriverError::Lost`] when it means the session is over.
fn connection_error(error: impl Into<BoxError>) -> DriverError {
    let error = error.into();
    if error
        .downcast_ref::<tiberius::error::Error>()
        .is_some_and(errors::is_lost)
    {
        DriverError::Lost(error)
    } else {
        DriverError::Connection(error)
    }
}

/// A session with a SQL Server or Azure SQL database.
pub struct SqlServerConnection {
    /// Behind an async mutex because a running statement's task owns the lock until its
    /// cursor finishes: `tiberius` borrows the client for as long as a result is open.
    client: Arc<Mutex<SqlClient>>,
    cancel: Arc<execution::CancelSlot>,
    server_info: ServerInfo,
    /// What the server's catalog has: all of SQL Server's, or a warehouse's part of it (C1e).
    catalog: &'static warehouse::CatalogSupport,
    /// Whether the session's `STATISTICS XML` is on, as the last statement that switched it
    /// left it: each statement's reply then ends with its actual plan, which is what the
    /// statement answers with (Explain analyse, W10).
    statistics_xml: bool,
    kept: KeptInGrid,
}

impl SqlServerConnection {
    fn refuse_warehouses(&self) -> Result<(), DriverError> {
        match self.server_info.service {
            Some(_) => Err(DriverError::Unsupported(
                "A warehouse's server activity can't be shown yet.",
            )),
            None => Ok(()),
        }
    }

    /// The warehouses' users are Microsoft Entra's, managed in the portal (W18).
    fn refuse_without_principals(&self) -> Result<(), DriverError> {
        if self.catalog.principals {
            Ok(())
        } else {
            Err(DriverError::Unsupported(
                "A warehouse's users are managed in the Azure portal.",
            ))
        }
    }

    /// The client, once no statement holds it, unless a lost cancel acknowledgement has left
    /// it out of step with the server.
    async fn client(&self) -> Result<tokio::sync::MutexGuard<'_, SqlClient>, DriverError> {
        self.cancel.ensure_in_step()?;
        Ok(self.client.lock().await)
    }

    /// Runs a user's statement, answering with its actual plan while `STATISTICS XML` is on,
    /// and noting a statement that switches it.
    async fn run(
        &mut self,
        sql: &str,
        values: &[Cell],
    ) -> Result<Box<dyn ResultCursor>, DriverError> {
        self.cancel.ensure_in_step()?;
        let answer = if self.statistics_xml {
            execution::Answer::ActualPlan
        } else {
            execution::Answer::Rows
        };
        let statement = execution::Statement {
            sql: sql.to_owned(),
            values: values.to_vec(),
            answer,
            kept: self.kept,
        };
        let cursor = execution::execute(&self.client, &self.cancel, statement).await?;
        if let Some(on) = execution::statistics_xml_switch(sql) {
            self.statistics_xml = on;
        }
        Ok(cursor)
    }
}

#[async_trait]
impl Connection for SqlServerConnection {
    fn server_info(&self) -> &ServerInfo {
        &self.server_info
    }

    async fn ping(&mut self) -> Result<(), DriverError> {
        execution::run_quietly(&mut *self.client().await?, "SELECT 1").await
    }

    async fn children(&mut self, path: &CatalogPath) -> Result<Vec<CatalogNode>, DriverError> {
        catalog::children(&mut *self.client().await?, path, self.catalog).await
    }

    async fn definition(&mut self, path: &CatalogPath) -> Result<String, DriverError> {
        catalog::definition(&mut *self.client().await?, path, self.catalog).await
    }

    async fn execute(&mut self, sql: &str) -> Result<Box<dyn ResultCursor>, DriverError> {
        self.run(sql, &[]).await
    }

    async fn execute_bound(
        &mut self,
        sql: &str,
        values: &[Cell],
    ) -> Result<Box<dyn ResultCursor>, DriverError> {
        self.run(sql, values).await
    }

    async fn searchable_tables(
        &mut self,
        tables: &TablesToSearch,
    ) -> Result<Vec<SearchableTable>, DriverError> {
        search::searchable_tables(&mut *self.client().await?, tables).await
    }

    async fn describe_table(
        &mut self,
        table: &RelationName,
    ) -> Result<Option<TableDescription>, DriverError> {
        table::describe_table(&mut *self.client().await?, table).await
    }

    async fn describe_constraints(
        &mut self,
        table: &TableName,
    ) -> Result<TableConstraints, DriverError> {
        constraint::describe_constraints(&mut *self.client().await?, table).await
    }

    async fn describe_table_detail(
        &mut self,
        table: &TableName,
    ) -> Result<TableDetail, DriverError> {
        let major = self
            .server_info
            .version
            .split('.')
            .next()
            .and_then(|major| major.parse().ok())
            .unwrap_or_default();
        ddl_detail::describe_table_detail(&mut *self.client().await?, table, major).await
    }

    async fn user_management(&mut self) -> Result<UserManagement, DriverError> {
        self.refuse_without_principals()?;
        principals::user_management(&mut *self.client().await?).await
    }

    async fn describe_principal(
        &mut self,
        path: &CatalogPath,
    ) -> Result<PrincipalDescription, DriverError> {
        self.refuse_without_principals()?;
        let support = self.catalog;
        principals::describe(&mut *self.client().await?, path, |database| {
            catalog::catalog_of(database, support)
        })
        .await
    }

    /// Synapse's and Fabric's warehouses keep their sessions in views of their own
    /// (`sys.dm_pdw_exec_sessions`), not read yet.
    async fn server_activity(&mut self) -> Result<ServerActivity, DriverError> {
        self.refuse_warehouses()?;
        activity::read(&mut *self.client().await?).await
    }

    async fn stop_session(&mut self, stop: &SessionStop) -> Result<StopOutcome, DriverError> {
        self.refuse_warehouses()?;
        activity::stop(&mut *self.client().await?, stop).await
    }

    async fn own_session(&mut self) -> Result<Option<SessionId>, DriverError> {
        if self.server_info.service.is_some() {
            return Ok(None);
        }
        activity::own_session(&mut *self.client().await?)
            .await
            .map(Some)
    }

    async fn validate(&mut self, sql: &str) -> Result<Option<Rejection>, DriverError> {
        execution::validate(&mut *self.client().await?, sql).await
    }

    /// `@@TRANCOUNT` counts the open transactions (nested `BEGIN TRANSACTION`s included), and
    /// `XACT_STATE()` is `-1` once an error has doomed the transaction, which then only
    /// accepts `ROLLBACK`.
    async fn transaction_status(&mut self) -> Result<TransactionStatus, DriverError> {
        let mut client = self.client().await?;
        let row = client
            .simple_query("SELECT @@TRANCOUNT, XACT_STATE()")
            .await
            .map_err(connection_error)?
            .into_row()
            .await
            .map_err(connection_error)?;
        let count: i32 = row.as_ref().and_then(|row| column(row, 0)).unwrap_or(0);
        let state: i16 = row.as_ref().and_then(|row| column(row, 1)).unwrap_or(0);
        Ok(match (count, state) {
            (0, _) => TransactionStatus::Idle,
            (_, -1) => TransactionStatus::Failed,
            _ => TransactionStatus::InTransaction,
        })
    }

    fn keep_in_grid(&mut self, kept: KeptInGrid) {
        self.kept = kept;
    }

    fn cancel_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::clone(&self.cancel) as Arc<dyn CancelHandle>
    }

    async fn close(self: Box<Self>) -> Result<(), DriverError> {
        match Arc::try_unwrap(self.client) {
            Ok(client) => client.into_inner().close().await.map_err(connection_error),
            // A statement's task still holds the client, which is closed when that task drops
            // it; the session ends either way.
            Err(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
