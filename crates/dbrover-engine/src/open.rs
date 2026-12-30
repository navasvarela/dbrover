//! Opening connections: resolving the secrets, opening the SSH tunnel if there is one, then
//! dispatching to the right driver. The database password is typed, run for (W9's password
//! command) or looked up.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use dbrover_core::{
    Connection, ConnectionConfig, DataSource, DataSourceId, DriverError, Password, PasswordCommand,
    PlaceholderError, Route, ServerConfig, ServerInfo, SnowflakeConfig, SnowflakeSignIn, SshConfig,
    SshLogin, describe_error,
};
use dbrover_ssh::{HostKey, SshError, Tunnel, TunnelRequest};
use dbrover_store::{Secret, SecretError, SecretStore};
use tokio::task::JoinError;
use tokio::time::timeout;

use crate::accepted_settings::{SettingsCheck, SettingsToReview, Standing};
use crate::cloud_sign_in::{self, CloudSignInError, DatabaseLogin};
use crate::environment::ProcessEnvironment;
use crate::events::EventSink;
use crate::password_commands::{PasswordCommandError, PasswordCommands};
use crate::passwords::{self, Lookup, PasswordNeeded, Prompting};
use crate::read_only;
use crate::tunnels::{Tunnelled, Tunnels};
use crate::{DatabaseFile, Event, PasswordUpdate};

/// Gives up on a connection attempt after this long. Long enough for a slow VPN or a cold
/// cloud database to answer, short enough that a wrong host doesn't leave the UI showing
/// "connecting" for minutes (TCP's own timeout can exceed two minutes).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("could not read the saved password")]
    Password(#[source] SecretError),
    #[error("{} is needed: {reason}", passwords::describe(*secret))]
    PasswordNeeded {
        secret: Secret,
        reason: PasswordNeeded,
    },
    #[error(transparent)]
    PasswordCommand(#[from] PasswordCommandError),
    #[error("could not sign in with the cloud account: {0}")]
    CloudSignIn(#[from] CloudSignInError),
    /// Boxed: it carries two whole configurations, which would make every result this large.
    #[error(transparent)]
    SettingsNotAccepted(Box<SettingsToReview>),
    #[error(transparent)]
    Placeholder(#[from] PlaceholderError),
    #[error(
        "the MCP login {user:?} has no saved password; set it in the data source's settings in \
         DbRover"
    )]
    NoMcpPassword { user: String },
    #[error("could not open the SSH tunnel")]
    Ssh(#[source] SshError),
    /// The driver failed through a tunnel whose SSH server had refused to forward, which the
    /// driver only sees as a closed connection.
    #[error("{reason}")]
    NotForwarded {
        reason: String,
        #[source]
        error: DriverError,
    },
    #[error(transparent)]
    Driver(#[from] DriverError),
    #[error("could not connect within {0:?}")]
    TimedOut(Duration),
    #[error("a background task failed")]
    Task(#[source] JoinError),
}

impl OpenError {
    /// The SSH server's host key, if connecting stopped because nobody has trusted it yet.
    pub(crate) fn unknown_host_key(&self) -> Option<&HostKey> {
        match self {
            Self::Ssh(SshError::UnknownHostKey(key)) => Some(key),
            _ => None,
        }
    }

    /// The password command, if connecting stopped because nobody has trusted it yet.
    fn untrusted_password_command(&self) -> Option<&PasswordCommand> {
        match self {
            Self::PasswordCommand(PasswordCommandError::NotTrusted(command)) => Some(command),
            _ => None,
        }
    }

    /// What the app has to ask the user before connecting to `data_source` can go on, if that
    /// is why it stopped: a password, or whether to trust a host key or a password command or
    /// accept settings that lead somewhere new.
    pub(crate) fn question(&self, data_source: DataSourceId) -> Option<Event> {
        if let Some(key) = self.unknown_host_key() {
            return Some(Event::HostKeyUnknown {
                data_source,
                key: key.clone(),
            });
        }
        if let Some(command) = self.untrusted_password_command() {
            return Some(Event::PasswordCommandUntrusted {
                data_source,
                command: command.clone(),
            });
        }
        match self {
            Self::SettingsNotAccepted(review) => Some(Event::SettingsNotAccepted {
                data_source,
                review: review.clone(),
            }),
            Self::PasswordNeeded { secret, reason } => Some(Event::PasswordNeeded {
                data_source,
                secret: *secret,
                reason: reason.clone(),
            }),
            _ => None,
        }
    }
}

/// Secrets typed in the data source dialog, which the connection test uses instead of the
/// saved ones.
#[derive(Debug, Clone, Default)]
pub(crate) struct TypedSecrets {
    pub(crate) password: PasswordUpdate,
    pub(crate) ssh: PasswordUpdate,
}

/// What opening a connection needs besides the data source.
#[derive(Clone, Copy)]
pub(crate) struct Connector<'a> {
    pub(crate) secrets: &'a Arc<dyn SecretStore>,
    pub(crate) tunnels: &'a Tunnels,
    pub(crate) commands: &'a PasswordCommands,
    pub(crate) settings: &'a SettingsCheck,
    pub(crate) prompting: Prompting<'a>,
}

/// What connecting to a saved data source takes, for the front ends that can't ask the user
/// for anything: `dbrover mcp`, a report's run, a schema snapshot.
#[derive(Clone, Copy)]
pub struct SourceAccess<'a> {
    pub secrets: &'a Arc<dyn SecretStore>,
    pub tunnels: &'a Tunnels,
    pub commands: &'a PasswordCommands,
    pub settings: &'a SettingsCheck,
}

impl<'a> SourceAccess<'a> {
    fn connector(self) -> Connector<'a> {
        Connector {
            secrets: self.secrets,
            tunnels: self.tunnels,
            commands: self.commands,
            settings: self.settings,
            prompting: Prompting::Never,
        }
    }
}

/// Opens the SSH tunnel first, if there is one, then finds the database password and
/// connects: the SSH server is asked about (its host key, its login) before anything is sent
/// to the database or asked for it. Each network step has [`CONNECT_TIMEOUT`] of its own;
/// looking secrets up isn't timed, since the keychain may be waiting on the user.
pub(crate) async fn open(
    data_source: &DataSource,
    typed: &TypedSecrets,
    connector: Connector<'_>,
) -> Result<Box<dyn Connection>, OpenError> {
    connect_through(reach(data_source, typed, connector).await?).await
}

async fn connect_through(reached: Reach) -> Result<Box<dyn Connection>, OpenError> {
    let Reach {
        config,
        password,
        tunnel,
    } = reached;
    let route = tunnel
        .as_ref()
        .map_or(Route::Direct, |tunnel| Route::Tunnel(tunnel.local_addr()));
    let connected = timeout(CONNECT_TIMEOUT, connect(&config, password.as_ref(), route))
        .await
        .map_err(|_| OpenError::TimedOut(CONNECT_TIMEOUT))?;
    let Some(tunnel) = tunnel else {
        return Ok(connected?);
    };
    let connection = connected.map_err(|error| match tunnel.forward_error() {
        Some(reason) => OpenError::NotForwarded { reason, error },
        None => OpenError::Driver(error),
    })?;
    Ok(Box::new(Tunnelled { connection, tunnel }))
}

/// What connecting to a data source needs, short of the driver: its settings with their
/// placeholders resolved, its password, and its SSH tunnel, held open for as long as this is.
/// An engine's own program (`pg_dump`, W17) connects with these as a driver would.
pub(crate) struct Reach {
    pub(crate) config: ConnectionConfig,
    pub(crate) password: Option<Password>,
    pub(crate) tunnel: Option<Arc<Tunnel>>,
}

/// Checks that the user accepted where the data source's settings lead, resolves them, opens
/// its SSH tunnel if it has one, then finds its password, in the order and under the timeouts
/// [`open`] describes.
pub(crate) async fn reach(
    data_source: &DataSource,
    typed: &TypedSecrets,
    connector: Connector<'_>,
) -> Result<Reach, OpenError> {
    let standing = connector.settings.standing(data_source)?;
    reach_as(data_source, standing, typed, connector).await
}

/// [`reach`], once `standing` says how far the data source's settings may be used.
///
/// Its future is on the heap so that every connection's caller holds a pointer to it. Nested in
/// place in a report's or an MCP tool's future, it goes past the depth rustc follows types to,
/// and `cargo clippy -p dbrover-app` stops with "queries overflow the depth limit".
fn reach_as<'a>(
    data_source: &'a DataSource,
    standing: Standing<'a>,
    typed: &'a TypedSecrets,
    connector: Connector<'a>,
) -> Pin<Box<dyn Future<Output = Result<Reach, OpenError>> + Send + 'a>> {
    Box::pin(reach_in_place(data_source, standing, typed, connector))
}

async fn reach_in_place(
    data_source: &DataSource,
    standing: Standing<'_>,
    typed: &TypedSecrets,
    connector: Connector<'_>,
) -> Result<Reach, OpenError> {
    let config = data_source.config.resolve(&ProcessEnvironment)?;
    let lookup = Lookup {
        id: data_source.id,
        secrets: connector.secrets,
        prompting: connector.prompting,
        standing,
    };
    let ssh = config
        .server()
        .filter(|_| config.redshift_data_api().is_none())
        .and_then(|server| Some((server, server.ssh.as_ref()?)));
    let tunnel = match ssh {
        Some((server, ssh)) => Some(
            timeout(
                CONNECT_TIMEOUT,
                open_tunnel(lookup, server, ssh, typed, connector.tunnels),
            )
            .await
            .map_err(|_| OpenError::TimedOut(CONNECT_TIMEOUT))??,
        ),
        None => None,
    };
    let login = match data_source.config.uses_password() {
        true => database_login(lookup, &config, typed, connector.commands).await?,
        false => None,
    };
    let (config, password) = match login {
        Some(DatabaseLogin {
            user: Some(user),
            password,
        }) => (config.as_database_user(&user), Some(password)),
        Some(DatabaseLogin {
            user: None,
            password,
        }) => (config, Some(password)),
        None => (config, None),
    };
    Ok(Reach {
        config,
        password,
        tunnel,
    })
}

/// The password typed in the dialog, or else the token of the data source's cloud sign-in (and
/// on Redshift the user it names) or the one its password command prints, or else the one the
/// session or the keychain holds.
///
/// A typed password wins over the command and the cloud sign-in so the MCP login, whose own
/// password is passed in as typed, signs in with that rather than with a token made for the
/// data source's user.
async fn database_login(
    lookup: Lookup<'_>,
    config: &ConnectionConfig,
    typed: &TypedSecrets,
    commands: &PasswordCommands,
) -> Result<Option<DatabaseLogin>, OpenError> {
    if no_passphrase_needed(config) {
        return Ok(None);
    }
    let server = config.server();
    let command = config.password_command();
    let cloud = server.and_then(|server| Some((server, server.cloud_sign_in.as_ref()?)));
    let as_configured = |password: Option<Password>| {
        password.map(|password| DatabaseLogin {
            user: None,
            password,
        })
    };
    match (cloud, command, &typed.password) {
        (Some(_), Some(_), _) => Err(CloudSignInError::Both.into()),
        (Some((server, sign_in)), None, PasswordUpdate::Keep) => Ok(Some(
            cloud_sign_in::login(sign_in, server, config.driver()).await?,
        )),
        (None, Some(command), PasswordUpdate::Keep) => {
            // The command goes first because one nobody has trusted yet asks a question whose
            // answer also accepts new settings; checking those before it would ask twice.
            let password = commands.password(lookup.id, command, config).await?;
            lookup.standing.may_send_secret()?;
            Ok(as_configured(Some(password)))
        }
        (_, _, typed_password) => lookup
            .resolve(Secret::Database, typed_password)
            .await
            .map(as_configured),
    }
}

/// Whether the data source signs in to Snowflake with a key that isn't encrypted, so its
/// password, the passphrase, is never asked for: the keychain is left alone, as an SSH key
/// file's passphrase is until the key turns out to need one.
fn no_passphrase_needed(config: &ConnectionConfig) -> bool {
    match config {
        ConnectionConfig::Snowflake(SnowflakeConfig {
            sign_in: SnowflakeSignIn::KeyPair { private_key_file },
            ..
        }) => !dbrover_cloud::snowflake::is_encrypted(private_key_file),
        _ => false,
    }
}

/// The data source's tunnel to `server`, signing in with the secret its SSH login needs.
///
/// A key file's passphrase is only looked for in the keychain once the key turns out to be
/// encrypted, so an unencrypted key never touches the keychain.
async fn open_tunnel(
    lookup: Lookup<'_>,
    server: &ServerConfig,
    ssh: &SshConfig,
    typed: &TypedSecrets,
    tunnels: &Tunnels,
) -> Result<Arc<Tunnel>, OpenError> {
    let target_port = server.port_number()?;
    let lease = |secret: Option<Password>| async move {
        tunnels
            .lease(
                lookup.id,
                TunnelRequest {
                    ssh,
                    secret: secret.as_ref(),
                    target_host: &server.host,
                    target_port,
                    known_hosts: tunnels.known_hosts(),
                },
            )
            .await
    };
    let resolve = || lookup.resolve(Secret::Ssh, &typed.ssh);
    let first = match ssh.login {
        SshLogin::Password => resolve().await?,
        SshLogin::KeyFile { .. } => lookup.known(Secret::Ssh, &typed.ssh),
        SshLogin::Agent => None,
    };
    let tried_without = first.is_none();
    match lease(first).await {
        Err(SshError::SecretNeeded(_)) if tried_without => {
            let secret = resolve().await?;
            lease(secret).await.map_err(OpenError::Ssh)
        }
        result => result.map_err(OpenError::Ssh),
    }
}

/// Opens a connection to a saved data source with its saved password, or the one its trusted
/// password command prints, if it needs one, and through its SSH tunnel, if it has one.
///
/// For other front ends than the app's UI, such as `dbrover mcp`, so every way in connects
/// through the same drivers, keychain, password commands, tunnels and timeout.
///
/// # Errors
///
/// [`OpenError`] if the user hasn't accepted where the settings lead, a secret can't be read,
/// the password command isn't trusted or fails, the tunnel or the driver fails, or connecting
/// takes longer than the connect timeout.
pub async fn open_data_source(
    data_source: &DataSource,
    access: SourceAccess<'_>,
) -> Result<Box<dyn Connection>, OpenError> {
    open(data_source, &TypedSecrets::default(), access.connector()).await
}

/// Opens a connection for `dbrover mcp`: as the data source's MCP login when it has one,
/// with that login's own saved password, and otherwise as [`open_data_source`] does.
///
/// An MCP login without a saved password is an error rather than a reason to fall back to
/// the data source's own login, whose grants are what the MCP login exists to narrow.
///
/// # Errors
///
/// [`OpenError`] as for [`open_data_source`], and [`OpenError::NoMcpPassword`].
pub async fn open_data_source_for_mcp(
    data_source: &DataSource,
    access: SourceAccess<'_>,
) -> Result<Box<dyn Connection>, OpenError> {
    let Some(login) = &data_source.mcp_login else {
        return open_data_source(data_source, access).await;
    };
    let Some(config) = data_source.config.with_user(&login.user) else {
        return open_data_source(data_source, access).await;
    };
    // The user accepted the data source's own settings, so it is those that are checked, not
    // the ones naming the MCP login in their place.
    let standing = access.settings.standing(data_source)?;
    let connector = access.connector();
    // A DynamoDB MCP login is an AWS profile, which needs no password of DbRover's, as is a
    // Redshift one signed in with AWS IAM, and a Snowflake one a role, which signs in with the
    // data source's own key or token.
    if !config.mcp_login_has_password() {
        let as_mcp = DataSource {
            ddl: Default::default(),
            config,
            ..data_source.clone()
        };
        let typed = TypedSecrets::default();
        return connect_through(reach_as(&as_mcp, standing, &typed, connector).await?).await;
    }
    let id = data_source.id;
    let store = Arc::clone(access.secrets);
    let password = tokio::task::spawn_blocking(move || store.get(id, Secret::McpLogin))
        .await
        .map_err(OpenError::Task)?
        .map_err(OpenError::Password)?
        .ok_or_else(|| OpenError::NoMcpPassword {
            user: login.user.clone(),
        })?;
    standing.may_send_secret()?;
    let as_mcp = DataSource {
        config,
        ..data_source.clone()
    };
    let typed = TypedSecrets {
        password: PasswordUpdate::Set(password),
        ssh: PasswordUpdate::Keep,
    };
    connect_through(reach_as(&as_mcp, standing, &typed, connector).await?).await
}

/// The one place that maps a configuration to its driver.
async fn connect(
    config: &ConnectionConfig,
    password: Option<&Password>,
    route: Route,
) -> Result<Box<dyn Connection>, DriverError> {
    Ok(match config {
        // A Redshift data source going through the Data API reaches AWS's HTTPS directly, so no
        // tunnel is opened for it (C7f).
        ConnectionConfig::Postgres(postgres) if config.redshift_data_api().is_some() => {
            Box::new(on_heap(|| dbrover_driver_redshift::connect(postgres)).await?)
        }
        ConnectionConfig::Postgres(config) => {
            Box::new(on_heap(|| dbrover_driver_postgres::connect(config, password, route)).await?)
        }
        ConnectionConfig::Sqlite(config) => {
            Box::new(on_heap(|| dbrover_driver_sqlite::connect(config)).await?)
        }
        ConnectionConfig::Mysql(config) => {
            Box::new(on_heap(|| dbrover_driver_mysql::connect(config, password, route)).await?)
        }
        ConnectionConfig::SqlServer(config) => {
            Box::new(on_heap(|| dbrover_driver_sqlserver::connect(config, password, route)).await?)
        }
        // The password is the secret of the bucket's access key, when it signs in with one.
        ConnectionConfig::DuckDb(config) => Box::new(
            on_heap(|| dbrover_driver_duckdb::connect_with_secret(config, password)).await?,
        ),
        ConnectionConfig::ClickHouse(config) => {
            Box::new(on_heap(|| dbrover_driver_clickhouse::connect(config, password, route)).await?)
        }
        ConnectionConfig::Redis(config) => {
            Box::new(on_heap(|| dbrover_driver_redis::connect(config, password, route)).await?)
        }
        ConnectionConfig::Mongo(config) => {
            Box::new(on_heap(|| dbrover_driver_mongodb::connect(config, password, route)).await?)
        }
        ConnectionConfig::Elasticsearch(config) => Box::new(
            on_heap(|| dbrover_driver_elasticsearch::connect(config, password, route)).await?,
        ),
        ConnectionConfig::Cassandra(config) => {
            Box::new(on_heap(|| dbrover_driver_cassandra::connect(config, password, route)).await?)
        }
        // AWS's SDK reaches the region's endpoint or the one set, and signs every request:
        // SSH tunnels aren't offered for DynamoDB, so the route is always direct.
        ConnectionConfig::DynamoDb(config) => {
            Box::new(on_heap(|| dbrover_driver_dynamodb::connect(config)).await?)
        }
        // The same for Athena: its API is AWS's, reached directly.
        ConnectionConfig::Athena(config) => {
            Box::new(on_heap(|| dbrover_driver_athena::connect(config)).await?)
        }
        ConnectionConfig::Trino(config) => {
            Box::new(on_heap(|| dbrover_driver_trino::connect(config, password, route)).await?)
        }
        // BigQuery's REST API is Google's, reached directly over HTTPS, as AWS's are.
        ConnectionConfig::BigQuery(config) => {
            Box::new(on_heap(|| dbrover_driver_bigquery::connect(config)).await?)
        }
        // So is Snowflake's SQL API: over HTTPS to the account's own host.
        ConnectionConfig::Snowflake(config) => {
            Box::new(on_heap(|| dbrover_driver_snowflake::connect(config, password)).await?)
        }
        // And Databricks's Statement Execution API, over HTTPS to the workspace's host.
        ConnectionConfig::Databricks(config) => {
            Box::new(on_heap(|| dbrover_driver_databricks::connect(config, password)).await?)
        }
    })
}

/// Starts a driver's connect future on the heap, so [`connect`] holds a pointer to it rather
/// than the future itself.
///
/// An unoptimised (debug) build gives each future an `async fn` awaits a stack slot of its
/// own in its poll function, and doesn't reuse them. With every driver's future awaited in
/// place, [`connect`]'s poll frame was the size of all of them together (about 230 KB), and
/// its future the size of the largest, held again in each caller's frame. That pushed the MCP
/// permissions test past Windows' 1 MB main-thread stack.
///
/// Why a closure: `Box::pin(driver::connect(..))` written in [`connect`] would still build the
/// future in [`connect`]'s frame before moving it to the heap. Calling `start` here builds it in
/// this short-lived frame instead, one driver at a time.
fn on_heap<F: Future>(start: impl FnOnce() -> F) -> Pin<Box<F>> {
    Box::pin(start())
}

/// What testing a connection from the dialog needs besides the data source and its secrets.
pub(crate) struct TestServices {
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) tunnels: Tunnels,
    /// Already [`PasswordCommands::shown`]: the dialog shows the command it tests.
    pub(crate) commands: PasswordCommands,
    pub(crate) events: EventSink,
}

/// Connects, pings and disconnects, then reports the outcome as [`Event::ConnectionTested`].
pub(crate) async fn test_connection(
    data_source: DataSource,
    typed: TypedSecrets,
    services: TestServices,
) {
    let TestServices {
        secrets,
        tunnels,
        commands,
        events,
    } = services;
    tracing::info!(data_source = %data_source.name, "testing connection to {}", data_source.config);
    let data_source = read_only::session_config(data_source);
    let connector = Connector {
        secrets: &secrets,
        tunnels: &tunnels,
        commands: &commands,
        // The dialog shows the settings it tests, so choosing Test accepts them this once.
        settings: &SettingsCheck::as_they_are(),
        prompting: Prompting::Never,
    };
    let result = open_ping_close(&data_source, &typed, connector).await;
    match &result {
        Ok(server) => tracing::info!(
            data_source = %data_source.name,
            "test connection succeeded: {server}"
        ),
        Err(error) => tracing::warn!(
            data_source = %data_source.name,
            "test connection failed: {}",
            describe_error(error)
        ),
    }
    if let Err(error) = &result
        && let Some(key) = error.unknown_host_key()
    {
        events.send(Event::HostKeyUnknown {
            data_source: data_source.id,
            key: key.clone(),
        });
    }
    events.send(Event::ConnectionTested {
        id: data_source.id,
        result: result.map_err(|error| describe_error(&error)),
    });
}

async fn open_ping_close(
    data_source: &DataSource,
    typed: &TypedSecrets,
    connector: Connector<'_>,
) -> Result<ServerInfo, OpenError> {
    let mut connection = open(data_source, typed, connector).await?;
    connection.ping().await?;
    let server = connection.server_info().clone();
    connection.close().await?;
    Ok(server)
}

/// Creates an empty database file, then reports it as [`Event::DatabaseFileCreated`].
pub(crate) async fn create_database_file(file: DatabaseFile, events: EventSink) {
    let result = match &file {
        DatabaseFile::Sqlite(path) => dbrover_driver_sqlite::create_database(path).await,
        DatabaseFile::DuckDb(path) => dbrover_driver_duckdb::create_database(path).await,
    };
    let engine = file.driver().display_name();
    let path = file.path().display();
    match &result {
        Ok(()) => tracing::info!("created {engine} database {path}"),
        Err(error) => tracing::warn!(
            "could not create {engine} database {path}: {}",
            describe_error(error)
        ),
    }
    events.send(Event::DatabaseFileCreated {
        file,
        result: result.map_err(|error| describe_error(&error)),
    });
}
