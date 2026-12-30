use std::fmt;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::placeholder::{PlaceholderError, Setting, Variables, expand, expand_path};
use crate::{
    CloudSignIn, CostGuard, DdlRules, DriverError, GoogleCloudSignIn, ObjectStorage,
    PasswordCommand, RedshiftRoute, RedshiftSignIn,
};

/// Stable identity of a data source. Written once when the data source is created, so renaming
/// it never breaks the keychain entry, consoles or history that refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DataSourceId(Uuid);

impl DataSourceId {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for DataSourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Parses the form [`Display`](fmt::Display) writes, as found in folder names under `consoles/`.
impl FromStr for DataSourceId {
    type Err = uuid::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(text).map(Self)
    }
}

/// Stable identity of a project, a named group of data sources. Like [`DataSourceId`], written
/// once, so renaming a project never breaks the data sources (or MCP clients) that refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(Uuid);

impl ProjectId {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A saved connection configuration. Never holds a password; those live in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSource {
    pub id: DataSourceId,
    pub name: String,
    /// Tints the data source's explorer row and its consoles, so production stands out from
    /// a local copy at a glance. Optional, and absent from files written before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<SourceColor>,
    /// What consoles may change: everything, everything after asking, or nothing. Written
    /// only when it isn't [`SafetyLevel::Normal`], so older files load unchanged.
    #[serde(default, skip_serializing_if = "SafetyLevel::is_normal")]
    pub safety: SafetyLevel,
    /// The project the data source is grouped under; `None` is "No project". Absent from
    /// files written before projects existed. An id `projects.toml` doesn't know also means
    /// no project, rather than an error, so deleting that file never loses a data source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    /// Another login for `dbrover mcp` to connect as instead of the data source's own, so
    /// the database's grants limit what an assistant can do. Its password has a keychain
    /// entry of its own. Only engines that sign in with a password use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_login: Option<McpLogin>,
    /// The columns generated DDL and Copy DDL leave out on this data source (W20), written as
    /// `[data_source.ddl]` only when there are rules, so older files load unchanged. Boxed, so
    /// a data source stays small in the events that carry one.
    #[serde(default, skip_serializing_if = "no_ddl_rules")]
    pub ddl: Box<DdlRules>,
    #[serde(flatten)]
    pub config: ConnectionConfig,
}

/// Whether a data source's DDL rules have nothing to write, for `skip_serializing_if`, which
/// passes the field as it is, boxed.
fn no_ddl_rules(rules: &impl std::ops::Deref<Target = DdlRules>) -> bool {
    rules.is_empty_rules()
}

/// The database user `dbrover mcp` signs in as, written in `data_sources.toml` as
/// `mcp_login = { user = "assistant" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpLogin {
    pub user: String,
}

/// The colours a data source can be marked with.
///
/// A fixed set of names rather than free-form RGB: the app picks each one's shade per theme,
/// so a colour chosen in the dark theme still reads in the light one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceColor {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Violet,
    Pink,
}

impl SourceColor {
    pub const ALL: [Self; 8] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Pink,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Teal => "Teal",
            Self::Blue => "Blue",
            Self::Violet => "Violet",
            Self::Pink => "Pink",
        }
    }
}

/// How careful DbRover is with a data source's data. Its own setting, apart from the colour:
/// a colour is only a look, though red suggests [`Careful`](Self::Careful).
///
/// Declared from the least strict to the strictest, which is how they compare: the stricter of
/// two levels is their `max`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum SafetyLevel {
    /// Changes run when asked; only an `UPDATE` or `DELETE` without `WHERE` asks first.
    #[default]
    Normal,
    /// Every change asks first, naming the data source: statements that change data or the
    /// schema, and grid edits. New consoles start in manual commit mode. MCP clients aren't
    /// asked, since nobody is there to answer: their project's permissions decide.
    Careful,
    /// Changes are refused: statements are classified before they are sent, and run in the
    /// database's read-only mode, as the MCP server's read-only projects are. MCP clients are
    /// refused every change too, whatever their project allows.
    ReadOnly,
}

impl SafetyLevel {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Careful, Self::ReadOnly];

    pub fn is_normal(&self) -> bool {
        *self == Self::Normal
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Careful => "Careful",
            Self::ReadOnly => "Read-only",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Normal => "Changes run when asked. UPDATE or DELETE without WHERE asks first.",
            Self::Careful => {
                "Every change asks first: statements and grid edits. Consoles start in manual \
                 commit mode. AI assistants aren't asked: their project's permissions decide."
            }
            Self::ReadOnly => {
                "Changes are refused, by DbRover and by the database, AI assistants' included."
            }
        }
    }

    /// The level a colour suggests: red usually marks production.
    pub fn suggested_by(color: Option<SourceColor>) -> Option<Self> {
        (color == Some(SourceColor::Red)).then_some(Self::Careful)
    }
}

/// Engine-specific connection settings.
///
/// A closed enum rather than an open driver registry: each variant needs its own form in the
/// UI and its own driver crate anyway, and the compiler then points at every place a new
/// engine must be handled. See `docs/adr/0002-native-drivers-behind-a-trait.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "driver", rename_all = "lowercase")]
pub enum ConnectionConfig {
    Postgres(PostgresConfig),
    Sqlite(SqliteConfig),
    /// MySQL and MariaDB: one driver serves both.
    Mysql(MysqlConfig),
    /// Microsoft SQL Server and Azure SQL.
    #[serde(rename = "sqlserver")]
    SqlServer(SqlServerConfig),
    /// DuckDB, in a file or in memory.
    #[serde(rename = "duckdb")]
    DuckDb(DuckDbConfig),
    #[serde(rename = "clickhouse")]
    ClickHouse(ClickHouseConfig),
    /// Redis, Valkey and Dragonfly: one driver serves all three.
    Redis(RedisConfig),
    #[serde(rename = "mongodb")]
    Mongo(MongoConfig),
    /// Elasticsearch and OpenSearch: one driver serves both.
    Elasticsearch(ElasticsearchConfig),
    /// Apache Cassandra and ScyllaDB: one driver serves both.
    Cassandra(CassandraConfig),
    /// Amazon DynamoDB, on AWS or an emulator of it.
    #[serde(rename = "dynamodb")]
    DynamoDb(DynamoDbConfig),
    /// Amazon Athena, through AWS's API (C3).
    Athena(AthenaConfig),
    /// Trino, Starburst and Presto, over Trino's HTTP protocol (C3).
    Trino(TrinoConfig),
    /// Google BigQuery, over its REST API (C4).
    #[serde(rename = "bigquery")]
    BigQuery(BigQueryConfig),
    /// Snowflake, over its SQL API (C5).
    Snowflake(SnowflakeConfig),
    /// Databricks SQL, over its Statement Execution API (C6).
    Databricks(DatabricksConfig),
}

impl ConnectionConfig {
    /// The same configuration signing in as `user`; `None` for engines without a login. A
    /// DynamoDB or Athena data source's login is an AWS profile, and an emulator's is unused;
    /// a BigQuery data source's is a credentials file.
    pub fn with_user(&self, user: &str) -> Option<Self> {
        let mut config = self.clone();
        if let Self::DynamoDb(dynamodb) = &mut config {
            user.clone_into(&mut dynamodb.profile);
            return Some(config);
        }
        if let Self::Athena(athena) = &mut config {
            user.clone_into(&mut athena.profile);
            return Some(config);
        }
        if let Self::BigQuery(bigquery) = &mut config {
            bigquery.sign_in = GoogleCloudSignIn::CredentialsFile {
                credentials_file: user.into(),
            };
            return Some(config);
        }
        // A Snowflake data source's MCP login is a role, its user and secret staying its own:
        // Snowflake's grants to that role are what limit an MCP client (C5g).
        if let Self::Snowflake(snowflake) = &mut config {
            user.clone_into(&mut snowflake.role);
            return Some(config);
        }
        // A Databricks data source's MCP login is a service principal: its client ID, and its
        // client secret as the MCP login's password, granted only what reading needs (C6g).
        if let Self::Databricks(databricks) = &mut config {
            databricks.sign_in = DatabricksSignIn::ServicePrincipal {
                client_id: user.trim().to_owned(),
            };
            databricks.password_command = None;
            return Some(config);
        }
        // A Redshift data source signed in with AWS IAM has an AWS profile as its MCP login:
        // Redshift hands that identity a database user of its own (C7g).
        if self.signs_in_to_redshift_with_aws()
            && let Self::Postgres(postgres) = &mut config
            && let Some(CloudSignIn::Aws { profile, .. }) = &mut postgres.server.cloud_sign_in
        {
            user.trim().clone_into(profile);
            return Some(config);
        }
        let server = config.server_mut()?;
        user.clone_into(&mut server.user);
        Some(config)
    }

    /// The same configuration connecting as the database user `user`, which a cloud sign-in
    /// hands out with its password on Redshift (C7b); unlike [`ConnectionConfig::with_user`],
    /// never the MCP login's profile.
    pub fn as_database_user(&self, user: &str) -> Self {
        let mut config = self.clone();
        if let Some(server) = config.server_mut() {
            user.clone_into(&mut server.user);
        }
        config
    }

    /// Whether the MCP login signs in with a password of its own: not where it is a profile, a
    /// role or a credentials file, whose sign-in is the data source's own.
    pub fn mcp_login_has_password(&self) -> bool {
        !self.signs_in_to_redshift_with_aws() && self.driver().mcp_login_has_password()
    }

    /// Whether this is a Redshift data source signed in with AWS IAM (C7b).
    fn signs_in_to_redshift_with_aws(&self) -> bool {
        let Self::Postgres(postgres) = self else {
            return false;
        };
        let server = &postgres.server;
        server.cloud_sign_in.as_ref().is_some_and(|sign_in| {
            sign_in
                .redshift(DriverKind::Postgres, &server.host)
                .is_some()
        })
    }

    /// The data source's cost guard, on an engine that bills each read; `None` elsewhere.
    pub fn cost_guard(&self) -> Option<CostGuard> {
        match self {
            Self::DynamoDb(config) => Some(config.cost_guard),
            Self::Athena(config) => Some(config.cost_guard),
            Self::BigQuery(config) => Some(config.cost_guard),
            // Its time limit (C5f); Snowflake bills time, so nothing estimates bytes on it.
            Self::Snowflake(config) => Some(config.cost_guard),
            // Its time limit, kept by cancelling at the poll past it (C6f).
            Self::Databricks(config) => Some(config.cost_guard),
            // Only a lake in its bucket is judged by it (RS7); its own statements read what
            // they name, on this machine or in a database file.
            Self::DuckDb(config) => Some(config.cost_guard),
            Self::Postgres(_)
            | Self::Sqlite(_)
            | Self::Mysql(_)
            | Self::SqlServer(_)
            | Self::ClickHouse(_)
            | Self::Redis(_)
            | Self::Mongo(_)
            | Self::Elasticsearch(_)
            | Self::Cassandra(_)
            | Self::Trino(_) => None,
        }
    }

    /// Whether connecting needs the data source's password, from the keychain or as typed:
    /// every engine with a login, and a DuckDB data source whose bucket signs in with an
    /// access key, whose secret is kept as its password.
    pub fn uses_password(&self) -> bool {
        match self {
            // A MotherDuck database's token is its password, and an access key's secret its
            // bucket's; the dialog keeps a data source from needing both.
            Self::DuckDb(config) => {
                matches!(config.database, DuckDbDatabase::MotherDuck { .. })
                    || config
                        .storage
                        .as_ref()
                        .is_some_and(ObjectStorage::uses_password)
            }
            // A personal access token, or a service principal's client secret; the CLIs'
            // sign-ins need none of DbRover's.
            Self::Databricks(config) => config.sign_in.uses_password(),
            // Through the Data API, only the AWS sign-in is (C7f).
            Self::Postgres(_) if self.redshift_data_api().is_some() => false,
            _ => self.driver().uses_password(),
        }
    }

    /// The Redshift sign-in of a data source whose statements go through the Redshift Data
    /// API (C7f), rather than PostgreSQL's protocol to its host.
    pub fn redshift_data_api(&self) -> Option<RedshiftSignIn> {
        let Self::Postgres(config) = self else {
            return None;
        };
        let server = &config.server;
        server
            .cloud_sign_in
            .as_ref()?
            .redshift(DriverKind::Postgres, &server.host)
            .filter(|redshift| redshift.through == RedshiftRoute::DataApi)
    }

    /// The program run for the password on every connection, where the data source has one:
    /// a server's (W9), or the one that prints a Snowflake data source's token (C5).
    pub fn password_command(&self) -> Option<&PasswordCommand> {
        match self {
            Self::Snowflake(config) => config.password_command.as_ref(),
            Self::Databricks(config) => config.password_command.as_ref(),
            other => other.server()?.password_command.as_ref(),
        }
    }

    /// Where the server is, for engines that connect over the network.
    pub fn server(&self) -> Option<&ServerConfig> {
        match self {
            Self::Postgres(config) => Some(&config.server),
            Self::Mysql(config) => Some(&config.server),
            Self::SqlServer(config) => Some(&config.server),
            Self::ClickHouse(config) => Some(&config.server),
            Self::Redis(config) => Some(&config.server),
            Self::Mongo(config) => Some(&config.server),
            Self::Elasticsearch(config) => Some(&config.server),
            Self::Cassandra(config) => Some(&config.server),
            Self::Trino(config) => Some(&config.server),
            Self::Sqlite(_)
            | Self::DuckDb(_)
            | Self::DynamoDb(_)
            | Self::Athena(_)
            | Self::BigQuery(_)
            | Self::Snowflake(_)
            | Self::Databricks(_) => None,
        }
    }

    fn server_mut(&mut self) -> Option<&mut ServerConfig> {
        match self {
            Self::Postgres(config) => Some(&mut config.server),
            Self::Mysql(config) => Some(&mut config.server),
            Self::SqlServer(config) => Some(&mut config.server),
            Self::ClickHouse(config) => Some(&mut config.server),
            Self::Redis(config) => Some(&mut config.server),
            Self::Mongo(config) => Some(&mut config.server),
            Self::Elasticsearch(config) => Some(&mut config.server),
            Self::Cassandra(config) => Some(&mut config.server),
            Self::Trino(config) => Some(&mut config.server),
            Self::Sqlite(_)
            | Self::DuckDb(_)
            | Self::DynamoDb(_)
            | Self::Athena(_)
            | Self::BigQuery(_)
            | Self::Snowflake(_)
            | Self::Databricks(_) => None,
        }
    }

    pub fn driver(&self) -> DriverKind {
        match self {
            Self::Postgres(_) => DriverKind::Postgres,
            Self::Sqlite(_) => DriverKind::Sqlite,
            Self::Mysql(_) => DriverKind::Mysql,
            Self::SqlServer(_) => DriverKind::SqlServer,
            Self::DuckDb(_) => DriverKind::DuckDb,
            Self::ClickHouse(_) => DriverKind::ClickHouse,
            Self::Redis(_) => DriverKind::Redis,
            Self::Mongo(_) => DriverKind::Mongo,
            Self::Elasticsearch(_) => DriverKind::Elasticsearch,
            Self::Cassandra(_) => DriverKind::Cassandra,
            Self::DynamoDb(_) => DriverKind::DynamoDb,
            Self::Athena(_) => DriverKind::Athena,
            Self::BigQuery(_) => DriverKind::BigQuery,
            Self::Trino(_) => DriverKind::Trino,
            Self::Snowflake(_) => DriverKind::Snowflake,
            Self::Databricks(_) => DriverKind::Databricks,
        }
    }

    /// The database a connection opens, on engines whose catalog has databases above its
    /// schemas; the explorer lists that database's schemas. MySQL's and ClickHouse's databases
    /// are their schemas, so they have no such level, Redis's numbered databases hold keys,
    /// MongoDB's hold collections, and Elasticsearch and DynamoDB have none. Cassandra's
    /// keyspaces are its schemas. Athena's catalogs are above its databases, which are its
    /// schemas, and the explorer lists every catalog.
    pub fn database(&self) -> Option<&str> {
        match self {
            Self::Postgres(config) => Some(&config.server.database),
            Self::SqlServer(config) => Some(&config.server.database),
            Self::DuckDb(config) => config.database_name(),
            Self::Sqlite(_)
            | Self::Mysql(_)
            | Self::ClickHouse(_)
            | Self::Redis(_)
            | Self::Mongo(_)
            | Self::Elasticsearch(_)
            | Self::Cassandra(_) => None,
            // Trino's catalogs are its top level, listed whole, as Athena's are.
            // BigQuery's projects are its top level, as Trino's catalogs are.
            Self::DynamoDb(_) | Self::Athena(_) | Self::Trino(_) | Self::BigQuery(_) => None,
            // The explorer lists every database the role can see, as Trino's catalogs; the
            // data source's own is the one its statements start in. So are Databricks's
            // catalogs.
            Self::Snowflake(_) | Self::Databricks(_) => None,
        }
    }

    /// The schema unqualified names resolve to, as a new connection sees it. A fact of the
    /// configuration rather than of the dialect: on MySQL and ClickHouse it is the database
    /// connected to.
    /// On SQL Server it is each user's own setting, `dbo` unless an administrator chose
    /// another.
    pub fn default_schema(&self) -> &str {
        match self {
            Self::Postgres(_) => "public",
            Self::SqlServer(_) => "dbo",
            Self::DuckDb(_) => "main",
            Self::ClickHouse(config) => &config.server.database,
            Self::Sqlite(_) => "main",
            Self::Mysql(config) => &config.server.database,
            // The number of the database a connection selects, which keys belong to.
            Self::Redis(config) => &config.server.database,
            // The database a console's commands run in until `use` changes it.
            Self::Mongo(config) => &config.server.database,
            // Empty: indices belong to no database.
            Self::Elasticsearch(config) => &config.server.database,
            // The keyspace a console starts in, which may be empty: then only qualified names
            // resolve until `USE` picks one.
            Self::Cassandra(config) => &config.server.database,
            // Tables belong to an account's region, not to a database or schema.
            Self::DynamoDb(_) => "",
            // The database each query names in its context, in the data source's catalog.
            Self::Athena(config) => &config.database,
            Self::BigQuery(config) => &config.dataset,
            // The schema a console starts in, in the catalog its server settings name.
            Self::Trino(config) => &config.schema,
            // The schema a console starts in, which `USE` changes (C5d).
            Self::Snowflake(config) => &config.schema,
            // The schema a console starts in, which `USE` changes (C6d).
            Self::Databricks(config) => &config.schema,
        }
    }

    /// These settings with every `${NAME}` placeholder replaced, and a leading `~` in paths
    /// replaced by the home folder: what a driver connects with.
    ///
    /// # Errors
    ///
    /// [`PlaceholderError`] naming the setting that uses an unset variable, or whose port
    /// doesn't resolve to a number.
    pub fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        Ok(match self {
            Self::Postgres(config) => Self::Postgres(PostgresConfig {
                server: config.server.resolve(variables)?,
                stop_after: config.stop_after,
            }),
            Self::Mysql(config) => Self::Mysql(MysqlConfig {
                server: config.server.resolve(variables)?,
            }),
            Self::SqlServer(config) => Self::SqlServer(SqlServerConfig {
                server: config.server.resolve(variables)?,
            }),
            Self::ClickHouse(config) => Self::ClickHouse(ClickHouseConfig {
                server: config.server.resolve(variables)?,
                read_only: config.read_only,
            }),
            Self::Redis(config) => Self::Redis(RedisConfig {
                server: config.server.resolve(variables)?,
                separator: config.separator.clone(),
            }),
            Self::Mongo(config) => Self::Mongo(MongoConfig {
                server: config.server.resolve(variables)?,
                auth_database: expand(&config.auth_database, variables)
                    .map_err(PlaceholderError::in_setting(Setting::AuthDatabase))?,
                connection_string: config
                    .connection_string
                    .as_deref()
                    .map(|text| {
                        expand(text, variables)
                            .map_err(PlaceholderError::in_setting(Setting::ConnectionString))
                    })
                    .transpose()?,
            }),
            Self::Elasticsearch(config) => Self::Elasticsearch(ElasticsearchConfig {
                server: config.server.resolve(variables)?,
                auth: config.auth,
            }),
            Self::Cassandra(config) => Self::Cassandra(CassandraConfig {
                server: config.server.resolve(variables)?,
                local_datacenter: expand(&config.local_datacenter, variables)
                    .map_err(PlaceholderError::in_setting(Setting::LocalDatacenter))?,
                statement_timeout: config.statement_timeout,
            }),
            Self::DynamoDb(config) => Self::DynamoDb(config.resolve(variables)?),
            Self::Athena(config) => Self::Athena(config.resolve(variables)?),
            Self::BigQuery(config) => Self::BigQuery(config.resolve(variables)?),
            Self::Snowflake(config) => Self::Snowflake(config.resolve(variables)?),
            Self::Databricks(config) => Self::Databricks(config.resolve(variables)?),
            Self::Trino(config) => Self::Trino(TrinoConfig {
                server: config.server.resolve(variables)?,
                schema: expand(&config.schema, variables)
                    .map_err(PlaceholderError::in_setting(Setting::Schema))?,
                protocol: config.protocol,
            }),
            Self::Sqlite(config) => Self::Sqlite(SqliteConfig {
                path: expand_path(&config.path, variables)
                    .map_err(PlaceholderError::in_setting(Setting::File))?,
                read_only: config.read_only,
            }),
            Self::DuckDb(config) => Self::DuckDb(DuckDbConfig {
                database: match &config.database {
                    DuckDbDatabase::File { path, read_only } => DuckDbDatabase::File {
                        path: expand_path(path, variables)
                            .map_err(PlaceholderError::in_setting(Setting::File))?,
                        read_only: *read_only,
                    },
                    DuckDbDatabase::InMemory => DuckDbDatabase::InMemory,
                    DuckDbDatabase::MotherDuck { name } => DuckDbDatabase::MotherDuck {
                        name: expand(name, variables)
                            .map_err(PlaceholderError::in_setting(Setting::Database))?,
                    },
                },
                storage: config
                    .storage
                    .as_ref()
                    .map(|storage| storage.resolve(variables))
                    .transpose()?,
                cost_guard: config.cost_guard,
            }),
        })
    }

    /// A name for a data source the user didn't name: `database@host` (`db0@host` on Redis), or
    /// the file name.
    pub fn default_name(&self) -> String {
        match self {
            Self::Postgres(config) => config.server.default_name(),
            Self::Mysql(config) => config.server.default_name(),
            Self::SqlServer(config) => config.server.default_name(),
            Self::ClickHouse(config) => config.server.default_name(),
            // `db0@localhost`, as the explorer labels a numbered database.
            Self::Redis(config) => format!("db{}", config.server.default_name()),
            Self::Mongo(config) => config.server.default_name(),
            // The host alone: a cluster has no database to name.
            Self::Elasticsearch(config) => config.server.host.clone(),
            // `keyspace@host`, or the host alone when no keyspace is chosen.
            Self::Cassandra(config) if config.server.database.is_empty() => {
                config.server.host.clone()
            }
            Self::Cassandra(config) => config.server.default_name(),
            Self::DynamoDb(config) => config.default_name(),
            Self::Athena(config) => config.default_name(),
            Self::BigQuery(config) => config.project.clone(),
            Self::Snowflake(config) => config.default_name(),
            Self::Databricks(config) => config.default_name(),
            // `catalog@host`, or the host alone when no catalog is chosen.
            Self::Trino(config) if config.server.database.is_empty() => config.server.host.clone(),
            Self::Trino(config) => config.server.default_name(),
            Self::Sqlite(config) => file_name(&config.path),
            Self::DuckDb(config) => match &config.database {
                DuckDbDatabase::File { path, .. } => file_name(path),
                DuckDbDatabase::InMemory => DuckDbConfig::IN_MEMORY_NAME.to_owned(),
                DuckDbDatabase::MotherDuck { name } => DuckDbDatabase::motherduck_path(name),
            },
        }
    }
}

impl DriverKind {
    /// Whether a data source signs in as someone whose grants the database enforces: a user
    /// with a password, or, on DynamoDB and Athena, an AWS profile whose IAM policy AWS
    /// enforces, and on BigQuery a credentials file whose roles Google enforces. Such an engine
    /// without a read-only mode is served to MCP clients through an MCP login.
    pub fn has_logins(self) -> bool {
        self.uses_password() || matches!(self, Self::DynamoDb | Self::Athena | Self::BigQuery)
    }

    /// Whether an MCP login brings a password of its own, kept as the MCP login's secret: a
    /// user's, on the engines that sign in with one. Not on Snowflake, whose MCP login is a
    /// role the data source's own user takes, nor on the engines whose login is a profile or a
    /// credentials file.
    pub fn mcp_login_has_password(self) -> bool {
        self.uses_password() && self != Self::Snowflake
    }

    /// Whether connections authenticate with a password, so the keychain is worth asking.
    /// Skipping the lookup for other drivers avoids pointless keychain prompts.
    pub fn uses_password(self) -> bool {
        match self {
            Self::Postgres
            | Self::Mysql
            | Self::SqlServer
            | Self::ClickHouse
            | Self::Redis
            | Self::Mongo
            | Self::Elasticsearch
            | Self::Cassandra
            | Self::Trino => true,
            // An encrypted key's passphrase, or a programmatic access or OAuth token (C5).
            Self::Snowflake => true,
            // A personal access token or a service principal's secret (C6); a data source
            // that signs in through a CLI says so itself (`ConnectionConfig::uses_password`).
            Self::Databricks => true,
            // AWS's SDK signs DynamoDB's and Athena's requests with what the profile names.
            // Google's token is BigQuery's, from C0b's sign-in.
            Self::Sqlite | Self::DuckDb | Self::DynamoDb | Self::Athena | Self::BigQuery => false,
        }
    }
}

/// Describes where the connection goes, for logs and tooltips. Never includes secrets.
impl fmt::Display for ConnectionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Postgres(config) => config.server.fmt(f),
            Self::Mysql(config) => config.server.fmt(f),
            Self::SqlServer(config) => config.server.fmt(f),
            Self::ClickHouse(config) => config.server.fmt(f),
            Self::Redis(config) => config.server.fmt(f),
            Self::Mongo(config) => match &config.connection_string {
                Some(_) => write!(f, "{} (connection string)", config.server.host),
                None => config.server.fmt(f),
            },
            Self::Elasticsearch(config) => config.server.fmt(f),
            Self::Cassandra(config) => config.server.fmt(f),
            Self::DynamoDb(config) => config.fmt(f),
            Self::Athena(config) => config.fmt(f),
            Self::BigQuery(config) => config.fmt(f),
            Self::Snowflake(config) => config.fmt(f),
            Self::Databricks(config) => config.fmt(f),
            Self::Trino(config) => config.server.fmt(f),
            Self::Sqlite(config) if config.read_only => {
                write!(f, "{} (read-only)", config.path.display())
            }
            Self::Sqlite(config) => write!(f, "{}", config.path.display()),
            Self::DuckDb(config) => config.fmt(f),
        }
    }
}

/// The file name of `path`, or the whole path if it has none.
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Where a database server is and whom to connect as: what every network engine's settings
/// start with, and what the data source dialog's server section edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: Port,
    pub database: String,
    pub user: String,
    /// Absent from files written before TLS existed, which then get the default.
    #[serde(default)]
    pub tls: TlsMode,
    /// The SSH server to reach the database through, for databases only a jump host can
    /// reach. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<SshConfig>,
    /// A program to run for the password on every connection, in place of the keychain's,
    /// for tokens that expire. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_command: Option<PasswordCommand>,
    /// A cloud account whose token is the password on every connection, in place of the
    /// keychain's (C0d). Written only when set.
    ///
    /// A data source has this or [`Self::password_command`], never both: the dialog offers one
    /// choice, and connecting refuses both. Two options rather than one enum keep W9's
    /// `password_command = [...]` key as it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_sign_in: Option<CloudSignIn>,
}

impl ServerConfig {
    fn default_name(&self) -> String {
        format!("{}@{}", self.database, self.host)
    }

    /// The port to connect to, for drivers.
    ///
    /// # Errors
    ///
    /// [`DriverError::Connect`] if the port is still a placeholder: the engine resolves
    /// every setting before it connects, so this points at a caller that skipped that.
    pub fn port_number(&self) -> Result<u16, DriverError> {
        self.port.number().ok_or_else(|| {
            DriverError::Connect(
                format!("the port {} has not been resolved to a number", self.port).into(),
            )
        })
    }

    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let text = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            host: text(&self.host, Setting::Host)?,
            port: self.port.resolve(Setting::Port, variables)?,
            database: text(&self.database, Setting::Database)?,
            user: text(&self.user, Setting::User)?,
            tls: match &self.tls {
                TlsMode::VerifyFull {
                    ca_file: Some(path),
                } => TlsMode::VerifyFull {
                    ca_file: Some(
                        expand_path(path, variables)
                            .map_err(PlaceholderError::in_setting(Setting::CaFile))?,
                    ),
                },
                tls => tls.clone(),
            },
            ssh: self
                .ssh
                .as_ref()
                .map(|ssh| ssh.resolve(variables))
                .transpose()?,
            // Its arguments are filled in from the settings resolved here, as it runs. `${NAME}`
            // in an argument stays as written: the program gets DbRover's environment and can
            // read the variable itself.
            password_command: self.password_command.clone(),
            cloud_sign_in: self
                .cloud_sign_in
                .as_ref()
                .map(|sign_in| sign_in.resolve(variables))
                .transpose()?,
        })
    }
}

/// An SSH server that forwards connections to the database server: a jump host, or the
/// database's own machine when its port is only open to itself. DbRover opens a tunnel to it
/// before the driver connects, and the driver connects through the tunnel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshConfig {
    pub host: String,
    pub port: Port,
    pub user: String,
    #[serde(flatten)]
    pub login: SshLogin,
}

impl SshConfig {
    pub const DEFAULT_PORT: u16 = 22;

    /// The port to connect to, once resolved; see [`ServerConfig::port_number`].
    ///
    /// # Errors
    ///
    /// [`DriverError::Connect`] if the port is still a placeholder.
    pub fn port_number(&self) -> Result<u16, DriverError> {
        self.port.number().ok_or_else(|| {
            DriverError::Connect(
                format!(
                    "the SSH port {} has not been resolved to a number",
                    self.port
                )
                .into(),
            )
        })
    }

    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let text = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            host: text(&self.host, Setting::SshHost)?,
            port: self.port.resolve(Setting::SshPort, variables)?,
            user: text(&self.user, Setting::SshUser)?,
            login: match &self.login {
                SshLogin::KeyFile { key_file } => SshLogin::KeyFile {
                    key_file: expand_path(key_file, variables)
                        .map_err(PlaceholderError::in_setting(Setting::SshKeyFile))?,
                },
                login @ (SshLogin::Agent | SshLogin::Password) => login.clone(),
            },
        })
    }
}

/// `user@host:port`.
impl fmt::Display for SshConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}:{}", self.user, self.host, self.port)
    }
}

/// How DbRover signs in to the SSH server. The secret a key file or password needs is kept in
/// the keychain, never in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "login", rename_all = "kebab-case")]
pub enum SshLogin {
    /// With the keys the running SSH agent holds (`SSH_AUTH_SOCK`, or Pageant on Windows).
    Agent,
    /// With a private key file, in OpenSSH's format. An encrypted key's passphrase is the
    /// secret.
    KeyFile { key_file: PathBuf },
    /// With the SSH user's password, which is the secret.
    Password,
}

impl SshLogin {
    /// Whether signing in may need a secret from the keychain: a password always does, a key
    /// file only when it is encrypted.
    pub fn may_need_secret(&self) -> bool {
        !matches!(self, Self::Agent)
    }
}

/// Where a network driver opens its TCP connections: to the server in its settings, or to
/// the local end of an SSH tunnel that forwards to it. Either way, TLS checks the server's
/// certificate against [`ServerConfig::host`], the name the user gave it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Direct,
    Tunnel(SocketAddr),
}

/// A server's port: a number, or text with a `${NAME}` placeholder that resolves to one when
/// connecting. Written to the file as a number, or as a string when it has a placeholder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Port {
    Number(u16),
    Placeholder(String),
}

impl Port {
    /// The port number, once resolved. `None` for a placeholder: drivers only see ports that
    /// [`ConnectionConfig::resolve`] has turned into numbers.
    pub fn number(&self) -> Option<u16> {
        match self {
            Self::Number(port) => Some(*port),
            Self::Placeholder(_) => None,
        }
    }

    fn resolve(
        &self,
        setting: Setting,
        variables: &dyn Variables,
    ) -> Result<Self, PlaceholderError> {
        let Self::Placeholder(text) = self else {
            return Ok(self.clone());
        };
        let value = expand(text, variables).map_err(PlaceholderError::in_setting(setting))?;
        value
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .map(Self::Number)
            .ok_or(PlaceholderError::InvalidPort { setting, value })
    }
}

impl From<u16> for Port {
    fn from(port: u16) -> Self {
        Self::Number(port)
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(port) => port.fmt(f),
            Self::Placeholder(text) => f.write_str(text),
        }
    }
}

/// `user@host:port/database`, then `via` and the SSH server when there is one.
impl fmt::Display for ServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}@{}:{}/{}",
            self.user, self.host, self.port, self.database
        )?;
        match &self.ssh {
            Some(ssh) => write!(f, " via {ssh}"),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostgresConfig {
    /// Flattened, so the file keeps `host`, `port` and the rest next to `driver`, as it did
    /// before the server settings were shared between engines.
    #[serde(flatten)]
    pub server: ServerConfig,
    /// How long a statement may run, sent as `statement_timeout` when each connection opens,
    /// so the server stops it (C7e): on Redshift Serverless, what bounds a statement's bill.
    /// Written only when set.
    #[serde(
        rename = "stop_after_seconds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub stop_after: Option<crate::TimeLimit>,
}

impl PostgresConfig {
    pub const DEFAULT_PORT: u16 = 5432;
}

/// A MySQL or MariaDB server. Its `database` is the one connected to, which unqualified
/// names resolve in, and the explorer lists every database the user can see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MysqlConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
}

impl MysqlConfig {
    pub const DEFAULT_PORT: u16 = 3306;
}

/// A SQL Server or Azure SQL database, signed in to with a SQL Server login. Its `database` is
/// the one connected to; the explorer lists every database the login may open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlServerConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
}

impl SqlServerConfig {
    pub const DEFAULT_PORT: u16 = 1433;
}

/// Whether and how a network connection is encrypted. The modes are libpq's `sslmode` values
/// of the same names, so they mean what PostgreSQL users already expect.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum TlsMode {
    /// Never encrypt.
    Disable,
    /// Encrypt if the server offers it, without checking its certificate; otherwise connect
    /// unencrypted. The default, as in libpq: it changes nothing for servers without TLS.
    #[default]
    Prefer,
    /// Always encrypt, without checking the server's certificate. Protects against someone
    /// reading the traffic, not against someone impersonating the server.
    Require,
    /// Always encrypt, and check that the certificate is signed by a trusted authority and
    /// names the host connected to.
    VerifyFull {
        /// A PEM file with the authorities to trust instead of the public web ones, for
        /// servers with a private or self-signed certificate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ca_file: Option<PathBuf>,
    },
}

/// A ClickHouse server, reached through its HTTP interface. Its `database` is the one
/// unqualified names resolve in, and the explorer lists every database the user can see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClickHouseConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// Whether every request carries `readonly = 2`, so the server refuses any change. Never
    /// saved: a read-only data source's connections are opened with it, and its safety level
    /// is the setting users see.
    #[serde(skip)]
    pub read_only: bool,
}

impl ClickHouseConfig {
    /// The HTTP interface's port.
    pub const DEFAULT_PORT: u16 = 8123;
    /// The HTTPS interface's port: TLS is a port of its own, not an upgrade of the HTTP one.
    pub const DEFAULT_TLS_PORT: u16 = 8443;
}

/// A Redis, Valkey or Dragonfly server. Its `database` is the number of the database a
/// connection selects, `0` unless told otherwise; its user is optional, and an empty one signs in
/// as the server's `default` user. The explorer lists every database that holds keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedisConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// What the explorer groups keys by: `user:42:cart` sits under `user` › `42` with `:`.
    /// Empty lists keys ungrouped. Written only when it isn't `:`.
    #[serde(
        default = "RedisConfig::default_separator",
        skip_serializing_if = "RedisConfig::is_default_separator"
    )]
    pub separator: String,
}

impl RedisConfig {
    pub const DEFAULT_PORT: u16 = 6379;
    /// The database a new data source selects.
    pub const DEFAULT_DATABASE: &str = "0";
    /// The separator most applications' keys use.
    pub const DEFAULT_SEPARATOR: &str = ":";

    fn default_separator() -> String {
        Self::DEFAULT_SEPARATOR.to_owned()
    }

    fn is_default_separator(separator: &str) -> bool {
        separator == Self::DEFAULT_SEPARATOR
    }
}

/// A MongoDB server: the shared server form, or a connection string pasted whole.
///
/// The server's `database` is the one a console's commands run in until `use` changes it; the
/// explorer lists every database the user may see. Its user is optional, for a server without
/// access control, and signs in against `auth_database` (`admin` when empty).
///
/// With a connection string, the host, port, TLS and SSH tunnel are the string's, and `host` only
/// names the data source: the string may name several hosts, or a DNS record (`mongodb+srv://`).
/// The user and password are kept out of the string, the password in the keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MongoConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// Written only when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub auth_database: String,
    /// `mongodb://…` or `mongodb+srv://…`, without its user and password. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_string: Option<String>,
}

impl MongoConfig {
    pub const DEFAULT_PORT: u16 = 27017;
    /// The database a new data source's consoles start in, as the shell's do.
    pub const DEFAULT_DATABASE: &str = "test";
    /// Where a user's credentials are kept unless the data source says otherwise.
    pub const DEFAULT_AUTH_DATABASE: &str = "admin";
}

/// An Elasticsearch or OpenSearch cluster, reached through one of its nodes. Its `database` is
/// empty, since indices belong to no database, and its user is used only when it signs in with
/// a password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElasticsearchConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// Written only for an API key.
    #[serde(default, skip_serializing_if = "ElasticsearchAuth::is_password")]
    pub auth: ElasticsearchAuth,
}

impl ElasticsearchConfig {
    /// The REST API's port, plain or over TLS, as the servers configure it.
    pub const DEFAULT_PORT: u16 = 9200;
}

/// What an Elasticsearch data source signs in with. Either way the secret is kept where a
/// password is (the keychain, or a password command), so there is one per data source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElasticsearchAuth {
    /// The server's user and its password, over HTTP basic authentication.
    #[default]
    Password,
    /// An API key, in Elasticsearch's encoded form (base64 of `id:key`), in the password's place.
    ApiKey,
}

impl ElasticsearchAuth {
    pub fn is_password(&self) -> bool {
        *self == Self::Password
    }
}

/// An Apache Cassandra or ScyllaDB cluster, reached through one of its nodes. Its `database` is
/// the keyspace a console starts in, which may be empty; its user may be empty too, for a
/// cluster that doesn't ask for a password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CassandraConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// The datacenter requests go to first, as the cluster names it (`datacenter1`). Empty
    /// prefers none, which a cluster in one datacenter doesn't need. Written only when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_datacenter: String,
    /// How long a statement may run, in seconds, before the client stops waiting and, on
    /// ScyllaDB, the server stops it too (`USING TIMEOUT`). `None` leaves the server's own
    /// timeouts. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statement_timeout: Option<NonZeroU32>,
}

impl CassandraConfig {
    /// CQL's native protocol port.
    pub const DEFAULT_PORT: u16 = 9042;
    /// The port most servers take CQL over TLS on, beside the plain one.
    pub const DEFAULT_TLS_PORT: u16 = 9142;
}

/// Amazon DynamoDB, on AWS or on an emulator of it (DynamoDB Local, LocalStack). Nothing in it
/// is secret: the profile names an entry of the shared AWS files, which AWS's SDK reads, and an
/// empty setting leaves the choice to AWS's default chain (`docs/nosql.md`, N5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamoDbConfig {
    /// Written only for an emulator.
    #[serde(default, skip_serializing_if = "AwsSignInKind::is_profile")]
    pub sign_in: AwsSignInKind,
    /// The profile of the shared AWS files to sign in with; empty for the default chain's.
    /// Unused by an emulator.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile: String,
    /// Empty for the profile's or the environment's region.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    /// An address instead of AWS's own: DynamoDB Local, LocalStack or a VPC endpoint. An
    /// emulator needs one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    /// Written only where it differs from the default (C0e).
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

impl DynamoDbConfig {
    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let expand_setting = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            sign_in: self.sign_in,
            profile: expand_setting(&self.profile, Setting::Profile)?,
            region: expand_setting(&self.region, Setting::Region)?,
            endpoint: expand_setting(&self.endpoint, Setting::Endpoint)?,
            cost_guard: self.cost_guard,
        })
    }

    /// The endpoint's address when there is one, else the region, else the profile.
    fn default_name(&self) -> String {
        [&self.endpoint, &self.region, &self.profile]
            .into_iter()
            .find(|setting| !setting.is_empty())
            .map_or_else(|| "DynamoDB".to_owned(), |setting| setting.clone())
    }
}

impl fmt::Display for DynamoDbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let region = match self.region.as_str() {
            "" => "the profile's region",
            region => region,
        };
        match (self.sign_in, self.endpoint.as_str(), self.profile.as_str()) {
            (AwsSignInKind::LocalEmulator, endpoint, _) => {
                write!(f, "{endpoint} (local emulator, {region})")
            }
            (AwsSignInKind::Profile, "", "") => write!(f, "DynamoDB in {region}"),
            (AwsSignInKind::Profile, "", profile) => {
                write!(f, "DynamoDB in {region} as profile {profile}")
            }
            (AwsSignInKind::Profile, endpoint, "") => write!(f, "{endpoint} ({region})"),
            (AwsSignInKind::Profile, endpoint, profile) => {
                write!(f, "{endpoint} ({region}) as profile {profile}")
            }
        }
    }
}

/// A Trino, Starburst or Presto cluster, reached through its coordinator. Its `database` is the
/// catalog a console starts in and its `schema` the schema, either of which may be empty: then
/// only qualified names resolve until `USE` picks them. Its user is required, as Trino asks for
/// one on every request, and its password is used only over HTTPS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrinoConfig {
    #[serde(flatten)]
    pub server: ServerConfig,
    /// Written only when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub schema: String,
    /// Written only for Presto.
    #[serde(default, skip_serializing_if = "TrinoProtocol::is_trino")]
    pub protocol: TrinoProtocol,
}

impl TrinoConfig {
    /// The coordinator's HTTP port, as Trino's own configuration sets it.
    pub const DEFAULT_PORT: u16 = 8080;
    /// The HTTPS port Starburst Galaxy and most clusters behind a load balancer take.
    pub const DEFAULT_TLS_PORT: u16 = 443;
}

/// How the protocol's headers are spelt: Trino's (and Starburst's), or Presto's, which Trino
/// forked from and which names them `X-Presto-…`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrinoProtocol {
    #[default]
    Trino,
    Presto,
}

impl TrinoProtocol {
    pub const ALL: [Self; 2] = [Self::Trino, Self::Presto];

    pub fn is_trino(&self) -> bool {
        *self == Self::Trino
    }

    /// What the server is called, in messages and on Test connection.
    pub fn product(self) -> &'static str {
        match self {
            Self::Trino => "Trino",
            Self::Presto => "Presto",
        }
    }
}

/// Amazon Athena in one region and workgroup (`docs/cloud-data.md`, C3). Like DynamoDB's, nothing
/// in it is secret: the profile names an entry of the shared AWS files, which AWS's SDK reads,
/// and an empty profile or region leaves the choice to AWS's default chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AthenaConfig {
    /// Written only for a test server.
    #[serde(default, skip_serializing_if = "AwsSignInKind::is_profile")]
    pub sign_in: AwsSignInKind,
    /// The profile of the shared AWS files to sign in with; empty for the default chain's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile: String,
    /// Empty for the profile's or the environment's region.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    /// The workgroup queries run in, which may set where results go and a limit per query.
    #[serde(default = "AthenaConfig::default_workgroup")]
    pub workgroup: String,
    /// The catalog unqualified names resolve in: the Glue Data Catalog, or a federated one.
    #[serde(default = "AthenaConfig::default_catalog")]
    pub catalog: String,
    /// The database unqualified names resolve in.
    #[serde(default = "AthenaConfig::default_database")]
    pub database: String,
    /// Where in S3 query results go (`s3://bucket/prefix/`), for a workgroup that names no
    /// location of its own. A workgroup that enforces its own ignores it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output_location: String,
    /// An address instead of AWS's own: a VPC endpoint, or a test server. A test server
    /// needs one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    /// Written only where it differs from the default (C0e).
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

impl Default for AthenaConfig {
    fn default() -> Self {
        Self {
            sign_in: AwsSignInKind::default(),
            profile: String::new(),
            region: String::new(),
            workgroup: Self::default_workgroup(),
            catalog: Self::default_catalog(),
            database: Self::default_database(),
            output_location: String::new(),
            endpoint: String::new(),
            cost_guard: CostGuard::default(),
        }
    }
}

impl AthenaConfig {
    /// The workgroup every account has.
    pub const DEFAULT_WORKGROUP: &str = "primary";
    /// The Glue Data Catalog's name in Athena.
    pub const DEFAULT_CATALOG: &str = "AwsDataCatalog";
    /// The database Athena's console starts in, which Glue creates.
    pub const DEFAULT_DATABASE: &str = "default";

    fn default_workgroup() -> String {
        Self::DEFAULT_WORKGROUP.to_owned()
    }

    fn default_catalog() -> String {
        Self::DEFAULT_CATALOG.to_owned()
    }

    fn default_database() -> String {
        Self::DEFAULT_DATABASE.to_owned()
    }

    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let expand_setting = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            sign_in: self.sign_in,
            profile: expand_setting(&self.profile, Setting::Profile)?,
            region: expand_setting(&self.region, Setting::Region)?,
            workgroup: expand_setting(&self.workgroup, Setting::Workgroup)?,
            catalog: expand_setting(&self.catalog, Setting::Catalog)?,
            database: expand_setting(&self.database, Setting::Database)?,
            output_location: expand_setting(&self.output_location, Setting::OutputLocation)?,
            endpoint: expand_setting(&self.endpoint, Setting::Endpoint)?,
            cost_guard: self.cost_guard,
        })
    }

    /// `workgroup@region`, or the workgroup alone when the region is the profile's.
    fn default_name(&self) -> String {
        match self.region.as_str() {
            "" => format!("Athena {}", self.workgroup),
            region => format!("{}@{region}", self.workgroup),
        }
    }
}

/// `Athena workgroup primary in eu-west-1 as profile analytics`, or what of it is set.
impl fmt::Display for AthenaConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let region = match self.region.as_str() {
            "" => "the profile's region",
            region => region,
        };
        write!(f, "Athena workgroup {} in {region}", self.workgroup)?;
        match (self.sign_in, self.profile.as_str(), self.endpoint.as_str()) {
            (AwsSignInKind::LocalEmulator, _, endpoint) => {
                write!(f, " at {endpoint} (test server)")
            }
            (AwsSignInKind::Profile, "", "") => Ok(()),
            (AwsSignInKind::Profile, profile, "") => write!(f, " as profile {profile}"),
            (AwsSignInKind::Profile, "", endpoint) => write!(f, " at {endpoint}"),
            (AwsSignInKind::Profile, profile, endpoint) => {
                write!(f, " at {endpoint} as profile {profile}")
            }
        }
    }
}

/// Google BigQuery, its jobs run and billed in one project (`docs/cloud-data.md`, C4). Nothing
/// in it is secret: the sign-in is C0b's Application Default Credentials or a credentials file
/// it names, which DbRover reads when connecting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BigQueryConfig {
    #[serde(default, skip_serializing_if = "GoogleCloudSignIn::is_default")]
    pub sign_in: GoogleCloudSignIn,
    /// The project jobs run in and are billed to, listed first in the explorer. Written as
    /// `project_id`, Google's own name for it, since `project` is the data source's own key.
    #[serde(rename = "project_id")]
    pub project: String,
    /// The dataset unqualified table names resolve in; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dataset: String,
    /// Where jobs run (`US`, `EU`, `europe-west2`, …); empty to let BigQuery choose from the
    /// tables a query reads.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub location: String,
    /// Projects to show in the explorer besides those the sign-in can list, such as
    /// `bigquery-public-data`, which BigQuery's own listing never shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_projects: Vec<String>,
    /// An address instead of Google's: the emulator, or a test server.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    /// Written only where it differs from the default (C0e).
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

impl BigQueryConfig {
    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let expand_setting = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            sign_in: self.sign_in.resolve(variables)?,
            project: expand_setting(&self.project, Setting::Project)?,
            dataset: expand_setting(&self.dataset, Setting::Dataset)?,
            location: expand_setting(&self.location, Setting::Location)?,
            other_projects: self
                .other_projects
                .iter()
                .map(|project| expand_setting(project, Setting::Project))
                .collect::<Result<_, _>>()?,
            endpoint: expand_setting(&self.endpoint, Setting::Endpoint)?,
            cost_guard: self.cost_guard,
        })
    }
}

/// `BigQuery project analytics, dataset sales, in EU`, or what of it is set.
impl fmt::Display for BigQueryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BigQuery project {}", self.project)?;
        if !self.dataset.is_empty() {
            write!(f, ", dataset {}", self.dataset)?;
        }
        if !self.location.is_empty() {
            write!(f, ", in {}", self.location)?;
        }
        match (&self.sign_in, self.endpoint.as_str()) {
            (GoogleCloudSignIn::Anonymous, "") => f.write_str(", signed in as no one"),
            (GoogleCloudSignIn::Anonymous, endpoint) => write!(f, " at {endpoint} (emulator)"),
            (GoogleCloudSignIn::CredentialsFile { credentials_file }, endpoint) => {
                if !endpoint.is_empty() {
                    write!(f, " at {endpoint}")?;
                }
                write!(f, " as {}", credentials_file.display())
            }
            (GoogleCloudSignIn::Google, "") => Ok(()),
            (GoogleCloudSignIn::Google, endpoint) => write!(f, " at {endpoint}"),
        }
    }
}

/// Snowflake, over its SQL API (`docs/cloud-data.md`, C5). The secret, when there is one, is the
/// data source's password, in the keychain or printed by its password command: an encrypted
/// key's passphrase, or a programmatic access or OAuth token. Nothing in this is secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnowflakeConfig {
    /// The account identifier in Snowflake's host name: `myorg-myaccount`, or a locator with
    /// its region (`xy12345.us-east-2.aws`).
    pub account: String,
    pub user: String,
    pub sign_in: SnowflakeSignIn,
    /// A program to run for the token on every connection, in place of the keychain's: an
    /// identity provider's CLI for an OAuth token. Written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_command: Option<PasswordCommand>,
    /// The warehouse, role, database and schema each statement is sent with until a console's
    /// `USE` changes them; empty for the user's defaults. Snowflake reads them case-sensitively,
    /// so they are sent as typed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warehouse: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub schema: String,
    /// An address instead of `https://<account>.snowflakecomputing.com`: a private endpoint,
    /// or a test server.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    /// The storage integration a report's handoff unloads through (C5h): an account object an
    /// administrator creates, holding Snowflake's own access to the bucket. Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub storage_integration: String,
    /// Written only where it differs from the default (C0e).
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

impl SnowflakeConfig {
    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let expand_setting = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            account: expand_setting(&self.account, Setting::Account)?,
            user: expand_setting(&self.user, Setting::User)?,
            sign_in: self.sign_in.resolve(variables)?,
            password_command: self.password_command.clone(),
            warehouse: expand_setting(&self.warehouse, Setting::Warehouse)?,
            role: expand_setting(&self.role, Setting::Role)?,
            database: expand_setting(&self.database, Setting::Database)?,
            schema: expand_setting(&self.schema, Setting::Schema)?,
            endpoint: expand_setting(&self.endpoint, Setting::Endpoint)?,
            storage_integration: expand_setting(
                &self.storage_integration,
                Setting::StorageIntegration,
            )?,
            cost_guard: self.cost_guard,
        })
    }

    /// `ANALYTICS@myorg-myaccount`, or the account alone without a database.
    fn default_name(&self) -> String {
        match self.database.as_str() {
            "" => self.account.clone(),
            database => format!("{database}@{}", self.account),
        }
    }
}

/// `Snowflake myorg-myaccount as JANE, warehouse ANALYTICS_WH`, or what of it is set.
impl fmt::Display for SnowflakeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Snowflake {}", self.account)?;
        if !self.endpoint.is_empty() {
            write!(f, " at {}", self.endpoint)?;
        }
        write!(f, " as {}", self.user)?;
        if !self.warehouse.is_empty() {
            write!(f, ", warehouse {}", self.warehouse)?;
        }
        Ok(())
    }
}

/// How a Snowflake data source signs in to the SQL API, which takes no password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "kebab-case")]
pub enum SnowflakeSignIn {
    /// A JWT DbRover signs with the user's private key, whose public half is registered on the
    /// user; an encrypted key's passphrase is the data source's password.
    KeyPair { private_key_file: PathBuf },
    /// A programmatic access token, kept as the data source's password.
    ProgrammaticAccessToken,
    /// An OAuth access token, kept as the data source's password or printed by its password
    /// command.
    #[serde(rename = "oauth")]
    OAuth,
}

impl Default for SnowflakeSignIn {
    fn default() -> Self {
        Self::KeyPair {
            private_key_file: PathBuf::new(),
        }
    }
}

impl SnowflakeSignIn {
    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        Ok(match self {
            Self::KeyPair { private_key_file } => Self::KeyPair {
                private_key_file: expand_path(private_key_file, variables)
                    .map_err(PlaceholderError::in_setting(Setting::PrivateKeyFile))?,
            },
            other => other.clone(),
        })
    }
}

/// Databricks SQL, over its Statement Execution API (`docs/cloud-data.md`, C6). The secret, when
/// there is one, is the data source's password, in the keychain or printed by its password
/// command: a personal access token, or a service principal's client secret. Nothing in this is
/// secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabricksConfig {
    /// The workspace's host, `dbc-a1b2c3d4-e5f6.cloud.databricks.com` or
    /// `adb-1234567890123456.7.azuredatabricks.net`, or a whole address (`https://…`), such as
    /// a private link's or a test server's.
    pub host: String,
    pub sign_in: DatabricksSignIn,
    /// A program to run for the token on every connection, in place of the keychain's. Written
    /// only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_command: Option<PasswordCommand>,
    /// The SQL warehouse every statement runs on, by its id.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub warehouse: String,
    /// The catalog and schema each statement starts in, until a console's `USE` changes them;
    /// empty for the workspace's defaults.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub catalog: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub schema: String,
    /// Written only where it differs from the default (C0e).
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

impl DatabricksConfig {
    /// The workspace's address: `https://` and the host, or the host as it is when it is a
    /// whole address already.
    pub fn address(&self) -> String {
        let host = self.host.trim().trim_end_matches('/');
        if host.contains("://") {
            host.to_owned()
        } else {
            format!("https://{host}")
        }
    }

    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let expand_setting = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            host: expand_setting(&self.host, Setting::Host)?,
            sign_in: self.sign_in.resolve(variables)?,
            password_command: self.password_command.clone(),
            warehouse: expand_setting(&self.warehouse, Setting::Warehouse)?,
            catalog: expand_setting(&self.catalog, Setting::Catalog)?,
            schema: expand_setting(&self.schema, Setting::Schema)?,
            cost_guard: self.cost_guard,
        })
    }

    /// The host's first label, as the workspace is known by: `dbc-a1b2c3d4-e5f6`, or
    /// `main@dbc-a1b2c3d4-e5f6` with a catalog.
    fn default_name(&self) -> String {
        let address = self.address();
        let host = address
            .split_once("://")
            .map_or(address.as_str(), |(_, rest)| rest);
        let workspace = host
            .split(['.', ':', '/'])
            .next()
            .unwrap_or(host)
            .to_owned();
        match self.catalog.as_str() {
            "" => workspace,
            catalog => format!("{catalog}@{workspace}"),
        }
    }
}

/// `Databricks dbc-a1b2c3d4-e5f6.cloud.databricks.com, warehouse 1234abcd`, or what of it is
/// set.
impl fmt::Display for DatabricksConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Databricks {}", self.host)?;
        if !self.warehouse.is_empty() {
            write!(f, ", warehouse {}", self.warehouse)?;
        }
        Ok(())
    }
}

/// How a Databricks data source signs in: each sends a bearer token.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "kebab-case")]
pub enum DatabricksSignIn {
    /// A personal access token, a user's or a service principal's, kept as the data source's
    /// password or printed by its password command.
    #[default]
    PersonalAccessToken,
    /// A service principal's OAuth client, whose secret is the data source's password.
    ServicePrincipal { client_id: String },
    /// The token the Databricks CLI prints after the user's own `databricks auth login`.
    DatabricksCli,
    /// An Entra ID token for Azure Databricks from the Azure CLI's sign-in, in the CLI's
    /// default directory or the one named.
    AzureCli {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tenant: Option<String>,
    },
}

impl DatabricksSignIn {
    /// Whether the data source keeps a secret of its own for this sign-in.
    pub fn uses_password(&self) -> bool {
        matches!(
            self,
            Self::PersonalAccessToken | Self::ServicePrincipal { .. }
        )
    }

    fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        Ok(match self {
            Self::ServicePrincipal { client_id } => Self::ServicePrincipal {
                client_id: expand(client_id, variables)
                    .map_err(PlaceholderError::in_setting(Setting::ClientId))?,
            },
            Self::AzureCli {
                tenant: Some(tenant),
            } => Self::AzureCli {
                tenant: Some(
                    expand(tenant, variables)
                        .map_err(PlaceholderError::in_setting(Setting::Tenant))?,
                ),
            },
            other => other.clone(),
        })
    }
}

/// Whom a data source on an AWS service (DynamoDB, Athena) signs in as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AwsSignInKind {
    /// The data source's profile, or AWS's default chain when it names none.
    #[default]
    Profile,
    /// Made-up credentials, which a local emulator (DynamoDB Local, LocalStack) or a test
    /// server takes and AWS never would.
    LocalEmulator,
}

impl AwsSignInKind {
    pub fn is_profile(&self) -> bool {
        *self == Self::Profile
    }
}

/// A DuckDB database: a file, or one in memory that starts empty each time, for querying CSV,
/// Parquet and JSON files with DuckDB's table functions; and a bucket it reads from, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuckDbConfig {
    #[serde(flatten)]
    pub database: DuckDbDatabase,
    /// A bucket in object storage that DuckDB is given credentials for and the explorer
    /// browses (C2). Absent from files written before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<ObjectStorage>,
    /// What a report's lake in that bucket may hold before a run refuses it
    /// (`ask_above_bytes`, RS7). Written only where it differs from the default, and only
    /// `ask_above_bytes` means anything for DuckDB: nothing here reads a whole table by
    /// surprise, and a bucket bills by the bytes read.
    #[serde(flatten)]
    pub cost_guard: CostGuard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "database", rename_all = "kebab-case")]
pub enum DuckDbDatabase {
    File {
        path: PathBuf,
        #[serde(default)]
        read_only: bool,
    },
    InMemory,
    /// A database on MotherDuck, hosted DuckDB (C2), signed in to with a token kept in the
    /// keychain as the data source's password.
    #[serde(rename = "motherduck")]
    MotherDuck {
        /// The database's name; empty for the account's default database (`my_db`).
        #[serde(
            default,
            rename = "motherduck_database",
            skip_serializing_if = "String::is_empty"
        )]
        name: String,
    },
}

impl DuckDbDatabase {
    /// What DuckDB opens for a MotherDuck database: `md:` and its name.
    pub fn motherduck_path(name: &str) -> String {
        format!("md:{name}")
    }
}

impl DuckDbConfig {
    /// What DuckDB calls an in-memory database in its catalog.
    pub const IN_MEMORY_NAME: &str = "memory";

    /// A database with no bucket.
    pub fn new(database: DuckDbDatabase) -> Self {
        Self {
            database,
            storage: None,
            cost_guard: CostGuard::OFF,
        }
    }

    /// The database MotherDuck opens when a data source names none.
    pub const MOTHERDUCK_DEFAULT_DATABASE: &str = "my_db";

    /// The name DuckDB gives the database it opens: the file's name without its extension,
    /// `memory`, or the MotherDuck database's. `None` for a file name that isn't valid UTF-8.
    pub fn database_name(&self) -> Option<&str> {
        match &self.database {
            DuckDbDatabase::File { path, .. } => path.file_stem()?.to_str(),
            DuckDbDatabase::InMemory => Some(Self::IN_MEMORY_NAME),
            DuckDbDatabase::MotherDuck { name } if name.is_empty() => {
                Some(Self::MOTHERDUCK_DEFAULT_DATABASE)
            }
            DuckDbDatabase::MotherDuck { name } => Some(name),
        }
    }
}

/// The file or memory, and the bucket when there is one.
impl fmt::Display for DuckDbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.database {
            DuckDbDatabase::File {
                path,
                read_only: true,
            } => write!(f, "{} (read-only)", path.display())?,
            DuckDbDatabase::File { path, .. } => write!(f, "{}", path.display())?,
            DuckDbDatabase::InMemory => f.write_str("in memory")?,
            DuckDbDatabase::MotherDuck { name } => {
                write!(f, "{} on MotherDuck", DuckDbDatabase::motherduck_path(name))?;
            }
        }
        match &self.storage {
            Some(storage) => write!(f, " with {storage}"),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqliteConfig {
    pub path: PathBuf,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    Postgres,
    Sqlite,
    Mysql,
    SqlServer,
    DuckDb,
    ClickHouse,
    Redis,
    Mongo,
    Elasticsearch,
    Cassandra,
    DynamoDb,
    Athena,
    Trino,
    BigQuery,
    Snowflake,
    Databricks,
}

impl DriverKind {
    pub const ALL: [Self; 16] = [
        Self::Postgres,
        Self::Sqlite,
        Self::Mysql,
        Self::SqlServer,
        Self::DuckDb,
        Self::ClickHouse,
        Self::Redis,
        Self::Mongo,
        Self::Elasticsearch,
        Self::Cassandra,
        Self::DynamoDb,
        Self::Athena,
        Self::Trino,
        Self::BigQuery,
        Self::Snowflake,
        Self::Databricks,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
            Self::Mysql => "MySQL / MariaDB",
            Self::SqlServer => "SQL Server",
            Self::DuckDb => "DuckDB",
            Self::ClickHouse => "ClickHouse",
            Self::Redis => "Redis / Valkey",
            Self::Mongo => "MongoDB",
            Self::Elasticsearch => "Elasticsearch / OpenSearch",
            Self::Cassandra => "Cassandra / ScyllaDB",
            Self::DynamoDb => "DynamoDB",
            Self::Athena => "Amazon Athena",
            Self::Trino => "Trino / Presto",
            Self::BigQuery => "BigQuery",
            Self::Snowflake => "Snowflake",
            Self::Databricks => "Databricks",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placeholder::tests::Fixed;
    use crate::{ByteCount, ScanGuard};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct File {
        data_source: Vec<DataSource>,
    }

    /// C7e's limit is written beside the server's settings, only when set.
    #[test]
    fn a_postgresql_time_limit_is_written_only_when_set() {
        let written = "driver = \"postgres\"\nhost = \"db\"\nport = 5439\ndatabase = \"dev\"\n\
                       user = \"analyst\"\nstop_after_seconds = 600\n";
        let config: ConnectionConfig = toml::from_str(written).unwrap();
        let ConnectionConfig::Postgres(postgres) = &config else {
            panic!("{config:?}");
        };
        assert_eq!(postgres.stop_after, crate::TimeLimit::from_seconds(600));
        assert!(
            toml::to_string(&config)
                .unwrap()
                .contains("stop_after_seconds = 600")
        );
        let unlimited = ConnectionConfig::Postgres(PostgresConfig {
            stop_after: None,
            ..postgres.clone()
        });
        assert!(!toml::to_string(&unlimited).unwrap().contains("stop_after"));
    }

    #[test]
    fn round_trips_through_toml_with_a_driver_tag() {
        let file = File {
            data_source: vec![
                DataSource {
                    id: DataSourceId::generate(),
                    name: "local".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::Postgres(PostgresConfig {
                        server: ServerConfig {
                            host: "localhost".to_owned(),
                            port: 5432.into(),
                            database: "app".to_owned(),
                            user: "juan".to_owned(),
                            tls: TlsMode::VerifyFull {
                                ca_file: Some("/etc/ssl/internal-ca.pem".into()),
                            },
                            ssh: None,
                            password_command: None,
                            cloud_sign_in: None,
                        },
                        stop_after: None,
                    }),
                },
                DataSource {
                    id: DataSourceId::generate(),
                    name: "chinook".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::Sqlite(SqliteConfig {
                        path: "/tmp/chinook.db".into(),
                        read_only: true,
                    }),
                },
            ],
        };

        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("driver = \"postgres\""), "{text}");
        assert!(text.contains("driver = \"sqlite\""), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn a_redis_data_source_round_trips_with_its_database_number() {
        let file = File {
            data_source: vec![DataSource {
                id: DataSourceId::generate(),
                name: "cache".to_owned(),
                color: None,
                safety: SafetyLevel::Normal,
                project: None,
                mcp_login: Some(McpLogin {
                    user: "mcp".to_owned(),
                }),
                ddl: Default::default(),
                config: ConnectionConfig::Redis(RedisConfig {
                    server: ServerConfig {
                        host: "localhost".to_owned(),
                        port: RedisConfig::DEFAULT_PORT.into(),
                        database: "2".to_owned(),
                        user: String::new(),
                        tls: TlsMode::Require,
                        ssh: None,
                        password_command: None,
                        cloud_sign_in: None,
                    },
                    separator: RedisConfig::DEFAULT_SEPARATOR.to_owned(),
                }),
            }],
        };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("driver = \"redis\""), "{text}");
        assert!(!text.contains("separator"), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
        assert_eq!(file.data_source[0].config.default_name(), "db2@localhost");
        assert_eq!(file.data_source[0].config.driver(), DriverKind::Redis);
        assert!(DriverKind::Redis.uses_password());

        let grouped_by_dots = text.replace(
            "driver = \"redis\"",
            "driver = \"redis\"\nseparator = \".\"",
        );
        let read = toml::from_str::<File>(&grouped_by_dots).unwrap();
        let ConnectionConfig::Redis(config) = &read.data_source[0].config else {
            panic!("expected a Redis data source");
        };
        assert_eq!(config.separator, ".");
    }

    #[test]
    fn a_mongodb_data_source_round_trips_with_its_connection_string() {
        let file = File {
            data_source: vec![DataSource {
                id: DataSourceId::generate(),
                name: "atlas".to_owned(),
                color: None,
                safety: SafetyLevel::Normal,
                project: None,
                mcp_login: None,
                ddl: Default::default(),
                config: ConnectionConfig::Mongo(MongoConfig {
                    server: ServerConfig {
                        host: "cluster0.example.mongodb.net".to_owned(),
                        port: MongoConfig::DEFAULT_PORT.into(),
                        database: "shop".to_owned(),
                        user: "app".to_owned(),
                        tls: TlsMode::Disable,
                        ssh: None,
                        password_command: None,
                        cloud_sign_in: None,
                    },
                    auth_database: String::new(),
                    connection_string: Some(
                        "mongodb+srv://cluster0.example.mongodb.net/shop".to_owned(),
                    ),
                }),
            }],
        };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("driver = \"mongodb\""), "{text}");
        assert!(!text.contains("auth_database"), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
        assert_eq!(
            file.data_source[0].config.default_name(),
            "shop@cluster0.example.mongodb.net"
        );
        assert_eq!(
            file.data_source[0].config.to_string(),
            "cluster0.example.mongodb.net (connection string)"
        );
    }

    #[test]
    fn a_bigquery_data_source_round_trips() {
        let data_source = |config| DataSource {
            id: DataSourceId::generate(),
            name: "warehouse".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::BigQuery(config),
        };
        let adc = BigQueryConfig {
            project: "analytics".to_owned(),
            dataset: "sales".to_owned(),
            location: "EU".to_owned(),
            other_projects: vec!["bigquery-public-data".to_owned()],
            cost_guard: CostGuard {
                whole_table: ScanGuard::AskBeforeScans,
                ask_above_bytes: Some(ByteCount(1_000_000_000)),
                stop_after: None,
            },
            ..BigQueryConfig::default()
        };
        let key_file = BigQueryConfig {
            sign_in: GoogleCloudSignIn::CredentialsFile {
                credentials_file: "/keys/reader.json".into(),
            },
            project: "analytics".to_owned(),
            ..BigQueryConfig::default()
        };
        let emulator = BigQueryConfig {
            sign_in: GoogleCloudSignIn::Anonymous,
            project: "dbrover".to_owned(),
            endpoint: "http://localhost:59050".to_owned(),
            ..BigQueryConfig::default()
        };
        for (config, written, shown) in [
            (
                adc,
                "driver = \"bigquery\"\nproject_id = \"analytics\"\ndataset = \"sales\"\n\
                 location = \"EU\"\nother_projects = [\"bigquery-public-data\"]\n\
                 ask_above_bytes = 1000000000",
                "BigQuery project analytics, dataset sales, in EU",
            ),
            (
                key_file,
                "[data_source.sign_in]\nwith = \"credentials-file\"\n\
                 credentials_file = \"/keys/reader.json\"",
                "BigQuery project analytics as /keys/reader.json",
            ),
            (
                emulator,
                "endpoint = \"http://localhost:59050\"",
                "BigQuery project dbrover at http://localhost:59050 (emulator)",
            ),
        ] {
            let file = File {
                data_source: vec![data_source(config)],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains(written), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.to_string(), shown);
            assert_eq!(config.driver(), DriverKind::BigQuery);
            assert!(!config.uses_password());
            assert!(config.cost_guard().is_some());
            assert!(config.driver().has_logins());
        }
        let ConnectionConfig::BigQuery(as_reader) = ConnectionConfig::BigQuery(BigQueryConfig {
            project: "analytics".to_owned(),
            ..BigQueryConfig::default()
        })
        .with_user("/keys/reader.json")
        .unwrap() else {
            panic!("not BigQuery");
        };
        assert_eq!(
            as_reader.sign_in,
            GoogleCloudSignIn::CredentialsFile {
                credentials_file: "/keys/reader.json".into()
            }
        );
    }

    #[test]
    fn a_databricks_data_source_round_trips_and_resolves() {
        let principal = DatabricksConfig {
            host: "dbc-a1b2c3d4-e5f6.cloud.databricks.com".to_owned(),
            sign_in: DatabricksSignIn::ServicePrincipal {
                client_id: "${CLIENT}".to_owned(),
            },
            warehouse: "abc123def456".to_owned(),
            catalog: "main".to_owned(),
            ..DatabricksConfig::default()
        };
        let azure = DatabricksConfig {
            host: "https://adb-1234567890123456.7.azuredatabricks.net".to_owned(),
            sign_in: DatabricksSignIn::AzureCli {
                tenant: Some("contoso.onmicrosoft.com".to_owned()),
            },
            warehouse: "w1".to_owned(),
            ..DatabricksConfig::default()
        };
        for (config, written, shown, named, address) in [
            (
                principal,
                "driver = \"databricks\"\nhost = \"dbc-a1b2c3d4-e5f6.cloud.databricks.com\"\n\
                 warehouse = \"abc123def456\"\ncatalog = \"main\"\n\n\
                 [data_source.sign_in]\nwith = \"service-principal\"\nclient_id = \"${CLIENT}\"",
                "Databricks dbc-a1b2c3d4-e5f6.cloud.databricks.com, warehouse abc123def456",
                "main@dbc-a1b2c3d4-e5f6",
                "https://dbc-a1b2c3d4-e5f6.cloud.databricks.com",
            ),
            (
                azure,
                "[data_source.sign_in]\nwith = \"azure-cli\"\ntenant = \"contoso.onmicrosoft.com\"",
                "Databricks https://adb-1234567890123456.7.azuredatabricks.net, warehouse w1",
                "adb-1234567890123456",
                "https://adb-1234567890123456.7.azuredatabricks.net",
            ),
        ] {
            let file = File {
                data_source: vec![DataSource {
                    id: DataSourceId::generate(),
                    name: "lakehouse".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::Databricks(config),
                }],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains(written), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.to_string(), shown);
            assert_eq!(config.default_name(), named);
            assert_eq!(config.driver(), DriverKind::Databricks);
            let ConnectionConfig::Databricks(databricks) = config else {
                panic!("not Databricks");
            };
            assert_eq!(databricks.address(), address);
        }
        let config = ConnectionConfig::Databricks(DatabricksConfig {
            sign_in: DatabricksSignIn::ServicePrincipal {
                client_id: "${CLIENT}".to_owned(),
            },
            warehouse: "${WAREHOUSE}".to_owned(),
            ..DatabricksConfig::default()
        });
        let variables = Fixed::new(&[("WAREHOUSE", "w2"), ("CLIENT", "a1b2")]);
        let ConnectionConfig::Databricks(resolved) = config.resolve(&variables).unwrap() else {
            panic!("not Databricks");
        };
        assert_eq!(resolved.warehouse, "w2");
        assert_eq!(
            resolved.sign_in,
            DatabricksSignIn::ServicePrincipal {
                client_id: "a1b2".to_owned()
            }
        );
        // A personal access token or a client secret is the password; a CLI's sign-in needs
        // none of DbRover's.
        let with = |sign_in| {
            ConnectionConfig::Databricks(DatabricksConfig {
                sign_in,
                ..DatabricksConfig::default()
            })
            .uses_password()
        };
        assert!(with(DatabricksSignIn::PersonalAccessToken));
        assert!(!with(DatabricksSignIn::DatabricksCli));
        assert!(!with(DatabricksSignIn::AzureCli { tenant: None }));
    }

    #[test]
    fn a_snowflake_data_source_round_trips_and_resolves() {
        let key_pair = SnowflakeConfig {
            account: "myorg-analytics".to_owned(),
            user: "JANE".to_owned(),
            sign_in: SnowflakeSignIn::KeyPair {
                private_key_file: "${KEYS}/rsa_key.p8".into(),
            },
            warehouse: "${WAREHOUSE}".to_owned(),
            role: "ANALYST".to_owned(),
            cost_guard: CostGuard {
                stop_after: crate::TimeLimit::from_seconds(600),
                ..CostGuard::default()
            },
            ..SnowflakeConfig::default()
        };
        let oauth = SnowflakeConfig {
            account: "xy12345.us-east-2.aws".to_owned(),
            user: "jane@example.com".to_owned(),
            sign_in: SnowflakeSignIn::OAuth,
            database: "SHOP".to_owned(),
            ..SnowflakeConfig::default()
        };
        for (config, written, shown, named) in [
            (
                key_pair,
                "driver = \"snowflake\"\naccount = \"myorg-analytics\"\nuser = \"JANE\"\n\
                 warehouse = \"${WAREHOUSE}\"\nrole = \"ANALYST\"\nstop_after_seconds = 600\n\n\
                 [data_source.sign_in]\nwith = \"key-pair\"\n\
                 private_key_file = \"${KEYS}/rsa_key.p8\"",
                "Snowflake myorg-analytics as JANE, warehouse ${WAREHOUSE}",
                "myorg-analytics",
            ),
            (
                oauth,
                "[data_source.sign_in]\nwith = \"oauth\"",
                "Snowflake xy12345.us-east-2.aws as jane@example.com",
                "SHOP@xy12345.us-east-2.aws",
            ),
        ] {
            let file = File {
                data_source: vec![DataSource {
                    id: DataSourceId::generate(),
                    name: "warehouse".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::Snowflake(config),
                }],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains(written), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.to_string(), shown);
            assert_eq!(config.default_name(), named);
            assert_eq!(config.driver(), DriverKind::Snowflake);
        }
        let config = ConnectionConfig::Snowflake(SnowflakeConfig {
            sign_in: SnowflakeSignIn::KeyPair {
                private_key_file: "${KEYS}/rsa_key.p8".into(),
            },
            warehouse: "${WAREHOUSE}".to_owned(),
            ..SnowflakeConfig::default()
        });
        let variables = Fixed::new(&[("WAREHOUSE", "BIG_WH"), ("KEYS", "/keys")]);
        let ConnectionConfig::Snowflake(resolved) = config.resolve(&variables).unwrap() else {
            panic!("not Snowflake");
        };
        assert_eq!(resolved.warehouse, "BIG_WH");
        assert_eq!(
            resolved.sign_in,
            SnowflakeSignIn::KeyPair {
                private_key_file: "/keys/rsa_key.p8".into()
            }
        );
    }

    #[test]
    fn a_bigquery_data_source_resolves_its_placeholders() {
        let config = ConnectionConfig::BigQuery(BigQueryConfig {
            sign_in: GoogleCloudSignIn::CredentialsFile {
                credentials_file: "${KEYS}/reader.json".into(),
            },
            project: "${PROJECT}".to_owned(),
            dataset: "${PROJECT}_sales".to_owned(),
            other_projects: vec!["${PROJECT}-shared".to_owned()],
            ..BigQueryConfig::default()
        });
        let variables = Fixed::new(&[("PROJECT", "acme"), ("KEYS", "/keys")]);
        let ConnectionConfig::BigQuery(resolved) = config.resolve(&variables).unwrap() else {
            panic!("not BigQuery");
        };
        assert_eq!(resolved.project, "acme");
        assert_eq!(resolved.dataset, "acme_sales");
        assert_eq!(resolved.other_projects, ["acme-shared"]);
        assert_eq!(
            resolved.sign_in,
            GoogleCloudSignIn::CredentialsFile {
                credentials_file: "/keys/reader.json".into()
            }
        );
        assert_eq!(config.default_name(), "${PROJECT}");
    }

    #[test]
    fn an_athena_data_source_round_trips_with_its_defaults_filled_in() {
        let data_source = |config| DataSource {
            id: DataSourceId::generate(),
            name: "lake".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Athena(config),
        };
        let profile = AthenaConfig {
            profile: "analytics".to_owned(),
            region: "eu-west-1".to_owned(),
            database: "sales".to_owned(),
            output_location: "s3://results/athena/".to_owned(),
            cost_guard: CostGuard {
                whole_table: ScanGuard::AskBeforeScans,
                ask_above_bytes: Some(ByteCount(1_000_000_000)),
                stop_after: None,
            },
            ..AthenaConfig::default()
        };
        let test_server = AthenaConfig {
            sign_in: AwsSignInKind::LocalEmulator,
            workgroup: "reports".to_owned(),
            endpoint: "http://127.0.0.1:4000".to_owned(),
            ..AthenaConfig::default()
        };
        for (config, written, name, shown) in [
            (
                profile,
                "driver = \"athena\"\nprofile = \"analytics\"\nregion = \"eu-west-1\"\n\
                 workgroup = \"primary\"\ncatalog = \"AwsDataCatalog\"\ndatabase = \"sales\"\n\
                 output_location = \"s3://results/athena/\"\nask_above_bytes = 1000000000",
                "primary@eu-west-1",
                "Athena workgroup primary in eu-west-1 as profile analytics",
            ),
            (
                test_server,
                "sign_in = \"local-emulator\"\nworkgroup = \"reports\"",
                "Athena reports",
                "Athena workgroup reports in the profile's region at http://127.0.0.1:4000 \
                 (test server)",
            ),
        ] {
            let file = File {
                data_source: vec![data_source(config)],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains(written), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.default_name(), name);
            assert_eq!(config.to_string(), shown);
            assert_eq!(config.driver(), DriverKind::Athena);
            assert!(!config.uses_password());
            assert!(config.driver().has_logins());
        }
        // Written by hand with only a region: every default is filled in.
        let text = "[[data_source]]\nid = \"00000000-0000-0000-0000-000000000001\"\n\
                    name = \"lake\"\ndriver = \"athena\"\nregion = \"us-east-1\"\n";
        let file: File = toml::from_str(text).unwrap();
        let ConnectionConfig::Athena(config) = &file.data_source[0].config else {
            panic!("not Athena: {file:?}");
        };
        assert_eq!(
            (config.workgroup.as_str(), config.catalog.as_str()),
            ("primary", "AwsDataCatalog")
        );
        assert_eq!(file.data_source[0].config.default_schema(), "default");
        // An MCP login is another profile.
        let as_reader = file.data_source[0].config.with_user("reader").unwrap();
        assert!(
            matches!(&as_reader, ConnectionConfig::Athena(athena) if athena.profile == "reader")
        );
    }

    #[test]
    fn a_dynamodb_data_source_writes_only_what_it_sets() {
        let data_source = |config| DataSource {
            id: DataSourceId::generate(),
            name: "orders".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::DynamoDb(config),
        };
        let default_chain = DynamoDbConfig::default();
        let profile = DynamoDbConfig {
            profile: "analytics".to_owned(),
            region: "eu-west-1".to_owned(),
            ..DynamoDbConfig::default()
        };
        let emulator = DynamoDbConfig {
            sign_in: AwsSignInKind::LocalEmulator,
            endpoint: "http://localhost:8000".to_owned(),
            cost_guard: CostGuard {
                whole_table: ScanGuard::Off,
                ask_above_bytes: None,
                stop_after: None,
            },
            ..DynamoDbConfig::default()
        };
        // C0e's byte limit, which no DynamoDB statement is estimated against, read and written
        // beside N5's switch.
        let limited = DynamoDbConfig {
            region: "eu-west-1".to_owned(),
            cost_guard: CostGuard {
                whole_table: ScanGuard::AskBeforeScans,
                ask_above_bytes: Some(ByteCount(10_000_000_000)),
                stop_after: None,
            },
            ..DynamoDbConfig::default()
        };
        for (config, written, name, shown) in [
            (
                default_chain,
                "",
                "DynamoDB",
                "DynamoDB in the profile's region",
            ),
            (
                profile,
                "profile = \"analytics\"\nregion = \"eu-west-1\"",
                "eu-west-1",
                "DynamoDB in eu-west-1 as profile analytics",
            ),
            (
                emulator,
                "sign_in = \"local-emulator\"\nendpoint = \"http://localhost:8000\"\ncost_guard = \"off\"",
                "http://localhost:8000",
                "http://localhost:8000 (local emulator, the profile's region)",
            ),
            (
                limited,
                "region = \"eu-west-1\"\nask_above_bytes = 10000000000",
                "eu-west-1",
                "DynamoDB in eu-west-1",
            ),
        ] {
            let file = File {
                data_source: vec![data_source(config)],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains("driver = \"dynamodb\""), "{text}");
            assert!(text.contains(written), "{text}");
            for key in ["sign_in", "profile", "region", "endpoint", "cost_guard"] {
                assert_eq!(
                    text.contains(&format!("{key} =")),
                    written.contains(&format!("{key} =")),
                    "{key}: {text}"
                );
            }
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.default_name(), name);
            assert_eq!(config.to_string(), shown);
            assert!(!config.driver().uses_password());
            assert_eq!(
                config
                    .cost_guard()
                    .is_some_and(|guard| guard.whole_table == ScanGuard::Off),
                written.contains("cost_guard")
            );
        }
    }

    #[test]
    fn an_elasticsearch_data_source_writes_its_api_key_choice_only_when_made() {
        let data_source = |auth| DataSource {
            id: DataSourceId::generate(),
            name: "logs".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Elasticsearch(ElasticsearchConfig {
                server: ServerConfig {
                    host: "search.example.com".to_owned(),
                    port: ElasticsearchConfig::DEFAULT_PORT.into(),
                    database: String::new(),
                    user: String::new(),
                    tls: TlsMode::VerifyFull { ca_file: None },
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
                auth,
            }),
        };
        for (auth, written) in [
            (ElasticsearchAuth::Password, None),
            (ElasticsearchAuth::ApiKey, Some("auth = \"api_key\"")),
        ] {
            let file = File {
                data_source: vec![data_source(auth)],
            };
            let text = toml::to_string(&file).unwrap();
            assert!(text.contains("driver = \"elasticsearch\""), "{text}");
            assert_eq!(text.contains("auth ="), written.is_some(), "{text}");
            if let Some(written) = written {
                assert!(text.contains(written), "{text}");
            }
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            assert_eq!(
                file.data_source[0].config.default_name(),
                "search.example.com"
            );
        }
    }

    #[test]
    fn writes_an_mcp_login_only_when_there_is_one() {
        let server = ServerConfig {
            host: "localhost".to_owned(),
            port: 5432.into(),
            database: "app".to_owned(),
            user: "juan".to_owned(),
            tls: TlsMode::Prefer,
            ssh: None,
            password_command: None,
            cloud_sign_in: None,
        };
        let mut data_source = DataSource {
            id: DataSourceId::generate(),
            name: "local".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Postgres(PostgresConfig {
                server,
                stop_after: None,
            }),
        };
        let without = toml::to_string(&File {
            data_source: vec![data_source.clone()],
        })
        .unwrap();
        assert!(!without.contains("mcp_login"), "{without}");

        data_source.mcp_login = Some(McpLogin {
            user: "assistant".to_owned(),
        });
        let file = File {
            data_source: vec![data_source],
        };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("user = \"assistant\""), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn writes_ddl_rules_only_when_there_are_some() {
        let mut data_source = DataSource {
            id: DataSourceId::generate(),
            name: "shop".to_owned(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: None,
            ddl: Default::default(),
            config: ConnectionConfig::Sqlite(SqliteConfig {
                path: "/tmp/shop.db".into(),
                read_only: false,
            }),
        };
        let without = toml::to_string(&File {
            data_source: vec![data_source.clone()],
        })
        .unwrap();
        assert!(!without.contains("ddl"), "{without}");

        data_source.ddl = Box::new(DdlRules {
            leave_out: vec!["_*".to_owned()],
            keep: vec!["_id".to_owned()],
            leave_out_kinds: [crate::ColumnKind::Hidden].into_iter().collect(),
        });
        let file = File {
            data_source: vec![data_source],
        };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("[data_source.ddl]"), "{text}");
        assert!(text.contains("leave_out_kinds = [\"hidden\"]"), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn swaps_the_user_of_engines_that_sign_in() {
        let server = ServerConfig {
            host: "localhost".to_owned(),
            port: 3306.into(),
            database: "shop".to_owned(),
            user: "owner".to_owned(),
            tls: TlsMode::Prefer,
            ssh: None,
            password_command: None,
            cloud_sign_in: None,
        };
        let mysql = ConnectionConfig::Mysql(MysqlConfig { server });

        let Some(ConnectionConfig::Mysql(as_assistant)) = mysql.with_user("assistant") else {
            panic!("expected a MySQL configuration");
        };
        assert_eq!(as_assistant.server.user, "assistant");
        assert_eq!(as_assistant.server.database, "shop");
        let sqlite = ConnectionConfig::Sqlite(SqliteConfig {
            path: "/tmp/a.db".into(),
            read_only: false,
        });
        assert_eq!(sqlite.with_user("assistant"), None);
        let snowflake = ConnectionConfig::Snowflake(SnowflakeConfig {
            user: "JANE".to_owned(),
            role: "ANALYST".to_owned(),
            ..SnowflakeConfig::default()
        });
        let Some(ConnectionConfig::Snowflake(as_mcp)) = snowflake.with_user("MCP_READER") else {
            panic!("expected a Snowflake configuration");
        };
        assert_eq!(
            (as_mcp.user.as_str(), as_mcp.role.as_str()),
            ("JANE", "MCP_READER")
        );
        assert!(!DriverKind::Snowflake.mcp_login_has_password());
        let redshift = ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com".to_owned(),
                port: Port::Number(5439),
                database: "dev".to_owned(),
                user: "analyst".to_owned(),
                tls: TlsMode::default(),
                ssh: None,
                password_command: None,
                cloud_sign_in: Some(CloudSignIn::Aws {
                    profile: "analytics".to_owned(),
                    region: String::new(),
                    redshift: None,
                }),
            },
            stop_after: None,
        });
        assert!(!redshift.mcp_login_has_password());
        let Some(ConnectionConfig::Postgres(as_mcp)) = redshift.with_user(" mcp-reader ") else {
            panic!("a Redshift data source has an MCP login");
        };
        assert_eq!(as_mcp.server.user, "analyst");
        assert!(matches!(
            &as_mcp.server.cloud_sign_in,
            Some(CloudSignIn::Aws { profile, .. }) if profile == "mcp-reader"
        ));
        assert!(DriverKind::Mysql.mcp_login_has_password());
        // A Databricks one is a service principal, its client secret the MCP login's password.
        let databricks = ConnectionConfig::Databricks(DatabricksConfig {
            host: "dbc-1.cloud.databricks.com".to_owned(),
            sign_in: DatabricksSignIn::DatabricksCli,
            ..DatabricksConfig::default()
        });
        let Some(ConnectionConfig::Databricks(as_mcp)) = databricks.with_user(" a1b2-reader ")
        else {
            panic!("expected a Databricks configuration");
        };
        assert_eq!(
            as_mcp.sign_in,
            DatabricksSignIn::ServicePrincipal {
                client_id: "a1b2-reader".to_owned()
            }
        );
        assert!(DriverKind::Databricks.mcp_login_has_password());
    }

    #[test]
    fn tls_defaults_to_prefer_in_files_written_before_it_existed() {
        let without = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "local"
            driver = "postgres"
            host = "localhost"
            port = 5432
            database = "app"
            user = "juan"
        "#;

        let file: File = toml::from_str(without).unwrap();

        let ConnectionConfig::Postgres(config) = &file.data_source[0].config else {
            panic!("expected a PostgreSQL data source");
        };
        assert_eq!(config.server.tls, TlsMode::Prefer);
    }

    #[test]
    fn writes_tls_as_a_mode_with_its_ca_file() {
        let modes = [
            (TlsMode::Disable, "mode = \"disable\""),
            (TlsMode::Require, "mode = \"require\""),
            (
                TlsMode::VerifyFull {
                    ca_file: Some("/ca.pem".into()),
                },
                "ca_file = \"/ca.pem\"",
            ),
            (
                TlsMode::VerifyFull { ca_file: None },
                "mode = \"verify-full\"",
            ),
        ];
        for (tls, expected) in modes {
            let file = File {
                data_source: vec![DataSource {
                    id: DataSourceId::generate(),
                    name: "local".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::Postgres(PostgresConfig {
                        server: ServerConfig {
                            host: "localhost".to_owned(),
                            port: 5432.into(),
                            database: "app".to_owned(),
                            user: "juan".to_owned(),
                            tls,
                            ssh: None,
                            password_command: None,
                            cloud_sign_in: None,
                        },
                        stop_after: None,
                    }),
                }],
            };

            let text = toml::to_string(&file).unwrap();

            assert!(text.contains(expected), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
        }
    }

    #[test]
    fn reads_a_mysql_data_source_with_its_driver_tag() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "shop"
            driver = "mysql"
            host = "localhost"
            port = 3306
            database = "shop"
            user = "root"
        "#;

        let file: File = toml::from_str(text).unwrap();

        let config = &file.data_source[0].config;
        assert_eq!(config.driver(), DriverKind::Mysql);
        assert_eq!(config.default_schema(), "shop");
        assert_eq!(config.database(), None);
        assert_eq!(config.to_string(), "root@localhost:3306/shop");
        assert_eq!(
            toml::from_str::<File>(&toml::to_string(&file).unwrap()).unwrap(),
            file
        );
    }

    #[test]
    fn reads_a_sql_server_data_source_with_its_driver_tag() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "sales"
            driver = "sqlserver"
            host = "localhost"
            port = 1433
            database = "sales"
            user = "sa"

            [data_source.tls]
            mode = "require"
        "#;

        let file: File = toml::from_str(text).unwrap();

        let config = &file.data_source[0].config;
        assert_eq!(config.driver(), DriverKind::SqlServer);
        assert_eq!(config.default_schema(), "dbo");
        assert_eq!(config.database(), Some("sales"));
        assert_eq!(config.to_string(), "sa@localhost:1433/sales");
        assert_eq!(
            toml::from_str::<File>(&toml::to_string(&file).unwrap()).unwrap(),
            file
        );
    }

    #[test]
    fn writes_duckdb_files_and_in_memory_databases_with_their_tags() {
        let cases = [
            (
                DuckDbDatabase::File {
                    path: "/data/orders.duckdb".into(),
                    read_only: true,
                },
                "database = \"file\"",
                Some("orders"),
                "orders.duckdb",
                "/data/orders.duckdb (read-only)",
            ),
            (
                DuckDbDatabase::InMemory,
                "database = \"in-memory\"",
                Some("memory"),
                "memory",
                "in memory",
            ),
        ];
        for (database, tag, catalog_name, default_name, shown) in cases {
            let file = File {
                data_source: vec![DataSource {
                    id: DataSourceId::generate(),
                    name: "duck".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::DuckDb(DuckDbConfig::new(database)),
                }],
            };

            let text = toml::to_string(&file).unwrap();

            assert!(text.contains("driver = \"duckdb\""), "{text}");
            assert!(text.contains(tag), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert_eq!(config.database(), catalog_name);
            assert_eq!(config.default_schema(), "main");
            assert_eq!(config.default_name(), default_name);
            assert_eq!(config.to_string(), shown);
        }
    }

    #[test]
    fn a_duckdb_data_source_keeps_its_bucket_and_needs_a_password_only_for_an_access_key() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "lake"
            driver = "duckdb"
            database = "in-memory"

            [data_source.storage]
            provider = "s3"
            bucket = "dbrover"
            endpoint = "http://localhost:59000"
            sign_in = { with = "access-key", key_id = "dbrover" }
        "#;

        let file: File = toml::from_str(text).unwrap();

        let config = &file.data_source[0].config;
        let ConnectionConfig::DuckDb(duckdb) = config else {
            panic!("not DuckDB: {config:?}");
        };
        assert_eq!(
            duckdb.storage.as_ref().map(ObjectStorage::url).as_deref(),
            Some("s3://dbrover")
        );
        assert!(config.uses_password());
        assert!(!config.driver().uses_password());
        assert_eq!(
            config.to_string(),
            "in memory with s3://dbrover at http://localhost:59000"
        );
        assert_eq!(
            toml::from_str::<File>(&toml::to_string(&file).unwrap()).unwrap(),
            file
        );
    }

    #[test]
    fn a_motherduck_database_is_named_by_its_md_path_and_needs_its_token() {
        let cases = [
            ("analytics", "md:analytics", Some("analytics")),
            ("", "md:", Some(DuckDbConfig::MOTHERDUCK_DEFAULT_DATABASE)),
        ];
        for (name, path, catalog_name) in cases {
            let file = File {
                data_source: vec![DataSource {
                    id: DataSourceId::generate(),
                    name: "hosted".to_owned(),
                    color: None,
                    safety: SafetyLevel::Normal,
                    project: None,
                    mcp_login: None,
                    ddl: Default::default(),
                    config: ConnectionConfig::DuckDb(DuckDbConfig::new(
                        DuckDbDatabase::MotherDuck {
                            name: name.to_owned(),
                        },
                    )),
                }],
            };

            let text = toml::to_string(&file).unwrap();

            assert!(text.contains("database = \"motherduck\""), "{text}");
            assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
            let config = &file.data_source[0].config;
            assert!(config.uses_password());
            assert_eq!(config.default_name(), path);
            assert_eq!(config.database(), catalog_name);
            assert_eq!(config.to_string(), format!("{path} on MotherDuck"));
        }
    }

    #[test]
    fn a_duckdb_data_source_written_before_buckets_reads_without_one() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "orders"
            driver = "duckdb"
            database = "file"
            path = "/data/orders.duckdb"
        "#;

        let file: File = toml::from_str(text).unwrap();

        let ConnectionConfig::DuckDb(duckdb) = &file.data_source[0].config else {
            panic!("not DuckDB");
        };
        assert_eq!(duckdb.storage, None);
        assert!(!file.data_source[0].config.uses_password());
        assert!(!toml::to_string(&file).unwrap().contains("storage"));
    }

    #[test]
    fn colour_is_optional_and_written_only_when_set() {
        let without = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "chinook"
            driver = "sqlite"
            path = "/tmp/chinook.db"
        "#;
        let mut file: File = toml::from_str(without).unwrap();
        assert_eq!(file.data_source[0].color, None);
        assert!(!toml::to_string(&file).unwrap().contains("color"));

        file.data_source[0].color = Some(SourceColor::Violet);
        let text = toml::to_string(&file).unwrap();

        assert!(text.contains("color = \"violet\""), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    /// A file as DbRover 0.2.0 wrote it, before projects existed.
    const FILE_FROM_0_2_0: &str = r#"
        # DbRover data sources. Safe to edit by hand while DbRover is closed.
        # Passwords are stored in the OS keychain, never in this file.
        # Comments are not preserved when DbRover saves this file.

        [[data_source]]
        id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
        name = "production"
        color = "red"
        driver = "postgres"
        host = "db.internal"
        port = 5432
        database = "app"
        user = "juan"

        [data_source.tls]
        mode = "verify-full"
        ca_file = "/etc/ssl/internal-ca.pem"

        [[data_source]]
        id = "0d6c2f4e-1b8a-4c3d-9e7f-5a6b7c8d9e0f"
        name = "shop"
        driver = "mysql"
        host = "localhost"
        port = 3306
        database = "shop"
        user = "root"

        [data_source.tls]
        mode = "prefer"

        [[data_source]]
        id = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d"
        name = "chinook.db"
        driver = "sqlite"
        path = "/data/chinook.db"
        read_only = true
    "#;

    #[test]
    fn files_from_0_2_0_load_unchanged_with_every_data_source_in_no_project() {
        let file: File = toml::from_str(FILE_FROM_0_2_0).unwrap();

        assert_eq!(file.data_source.len(), 3);
        assert!(file.data_source.iter().all(|ds| ds.project.is_none()));
        assert_eq!(file.data_source[0].color, Some(SourceColor::Red));
        let text = toml::to_string(&file).unwrap();
        assert!(!text.contains("project"), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn writes_the_project_only_when_set() {
        let mut file: File = toml::from_str(FILE_FROM_0_2_0).unwrap();
        let project = ProjectId::generate();
        file.data_source[2].project = Some(project);

        let text = toml::to_string(&file).unwrap();

        assert_eq!(text.matches("project = ").count(), 1, "{text}");
        assert!(text.contains(&format!("project = \"{project}\"")), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn describes_the_target_without_secrets() {
        let postgres = ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: "db.internal".to_owned(),
                port: 6432.into(),
                database: "app".to_owned(),
                user: "juan".to_owned(),
                tls: TlsMode::Require,
                ssh: None,
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        });
        let sqlite = ConnectionConfig::Sqlite(SqliteConfig {
            path: "/data/app.db".into(),
            read_only: true,
        });

        assert_eq!(postgres.to_string(), "juan@db.internal:6432/app");
        assert_eq!(sqlite.to_string(), "/data/app.db (read-only)");
    }

    #[test]
    fn safety_is_optional_written_only_when_not_normal() {
        let mut file: File = toml::from_str(FILE_FROM_0_2_0).unwrap();
        assert!(file.data_source.iter().all(|ds| ds.safety.is_normal()));
        assert!(!toml::to_string(&file).unwrap().contains("safety"));

        file.data_source[0].safety = SafetyLevel::ReadOnly;
        file.data_source[1].safety = SafetyLevel::Careful;
        let text = toml::to_string(&file).unwrap();

        assert!(text.contains(r#"safety = "read-only""#), "{text}");
        assert!(text.contains(r#"safety = "careful""#), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    #[test]
    fn resolves_placeholders_in_every_setting_that_may_hold_one() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "shared"
            driver = "postgres"
            host = "${PGHOST}"
            port = "${PGPORT}"
            database = "app_${ENV}"
            user = "${PGUSER}"

            [data_source.tls]
            mode = "verify-full"
            ca_file = "~/certs/${ENV}.pem"

            [[data_source]]
            id = "0d6c2f4e-1b8a-4c3d-9e7f-5a6b7c8d9e0f"
            name = "local"
            driver = "sqlite"
            path = "${DATA}/shop.db"
        "#;
        let variables = Fixed::new(&[
            ("PGHOST", "db.internal"),
            ("PGPORT", "6432"),
            ("ENV", "staging"),
            ("PGUSER", "juan"),
            ("DATA", "/srv"),
        ]);

        let file: File = toml::from_str(text).unwrap();
        let resolved: Vec<ConnectionConfig> = file
            .data_source
            .iter()
            .map(|ds| ds.config.resolve(&variables).unwrap())
            .collect();

        let ConnectionConfig::Postgres(postgres) = &resolved[0] else {
            panic!("expected a PostgreSQL data source");
        };
        assert_eq!(
            postgres.server.to_string(),
            "juan@db.internal:6432/app_staging"
        );
        assert_eq!(postgres.server.port.number(), Some(6432));
        assert_eq!(
            postgres.server.tls,
            TlsMode::VerifyFull {
                ca_file: Some("/home/juan/certs/staging.pem".into())
            }
        );
        let ConnectionConfig::Sqlite(sqlite) = &resolved[1] else {
            panic!("expected a SQLite data source");
        };
        assert_eq!(sqlite.path, PathBuf::from("/srv/shop.db"));
        let written = toml::to_string(&file).unwrap();
        assert!(written.contains(r#"port = "${PGPORT}""#), "{written}");
        assert_eq!(toml::from_str::<File>(&written).unwrap(), file);
    }

    #[test]
    fn writes_ssh_as_a_table_and_resolves_its_placeholders() {
        let text = r#"
            [[data_source]]
            id = "4b5f9a3e-8a52-4a7e-9c6b-1f0f2b0c9d11"
            name = "behind a bastion"
            driver = "postgres"
            host = "10.0.0.5"
            port = 5432
            database = "app"
            user = "juan"

            [data_source.ssh]
            host = "${BASTION}"
            port = "${BASTION_PORT}"
            user = "deploy"
            login = "key-file"
            key_file = "~/.ssh/id_ed25519"

            [[data_source]]
            id = "0d6c2f4e-1b8a-4c3d-9e7f-5a6b7c8d9e0f"
            name = "through the agent"
            driver = "mysql"
            host = "db"
            port = 3306
            database = "shop"
            user = "root"
            ssh = { host = "jump", port = 22, user = "juan", login = "agent" }
        "#;
        let variables = Fixed::new(&[("BASTION", "bastion.example.com"), ("BASTION_PORT", "2222")]);

        let file: File = toml::from_str(text).unwrap();
        let ConnectionConfig::Postgres(postgres) =
            file.data_source[0].config.resolve(&variables).unwrap()
        else {
            panic!("expected a PostgreSQL data source");
        };
        let ConnectionConfig::Mysql(mysql) = &file.data_source[1].config else {
            panic!("expected a MySQL data source");
        };

        assert_eq!(
            postgres.server.ssh,
            Some(SshConfig {
                host: "bastion.example.com".to_owned(),
                port: 2222.into(),
                user: "deploy".to_owned(),
                login: SshLogin::KeyFile {
                    key_file: "/home/juan/.ssh/id_ed25519".into()
                },
            })
        );
        assert_eq!(
            postgres.server.to_string(),
            "juan@10.0.0.5:5432/app via deploy@bastion.example.com:2222"
        );
        assert_eq!(
            mysql.server.ssh.as_ref().map(|ssh| &ssh.login),
            Some(&SshLogin::Agent)
        );
        let written = toml::to_string(&file).unwrap();
        assert!(written.contains(r#"login = "key-file""#), "{written}");
        assert_eq!(toml::from_str::<File>(&written).unwrap(), file);
    }

    #[test]
    fn names_the_ssh_setting_an_unset_variable_is_in() {
        let config = ConnectionConfig::Postgres(PostgresConfig {
            server: ServerConfig {
                host: "db".to_owned(),
                port: 5432.into(),
                database: "app".to_owned(),
                user: "juan".to_owned(),
                tls: TlsMode::Prefer,
                ssh: Some(SshConfig {
                    host: "jump".to_owned(),
                    port: Port::Placeholder("${SSH_PORT}".to_owned()),
                    user: "juan".to_owned(),
                    login: SshLogin::Password,
                }),
                password_command: None,
                cloud_sign_in: None,
            },
            stop_after: None,
        });

        let error = config.resolve(&Fixed::new(&[])).unwrap_err();

        assert_eq!(
            crate::describe_error(&error),
            "could not resolve the SSH port: ${SSH_PORT} is not set"
        );
    }

    #[test]
    fn names_the_setting_an_unset_or_wrong_variable_is_in() {
        let config = |host: &str, port: Port| {
            ConnectionConfig::Mysql(MysqlConfig {
                server: ServerConfig {
                    host: host.to_owned(),
                    port,
                    database: "shop".to_owned(),
                    user: "root".to_owned(),
                    tls: TlsMode::Prefer,
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
            })
        };
        let variables = Fixed::new(&[("WORD", "abc")]);
        let cases = [
            (
                config("${DBHOST}", 3306.into()),
                "could not resolve the host: ${DBHOST} is not set",
            ),
            (
                config("localhost", Port::Placeholder("${WORD}".to_owned())),
                "the port resolves to \"abc\", which is not a port number from 1 to 65535",
            ),
        ];
        for (config, expected) in cases {
            let error = config.resolve(&variables).unwrap_err();
            assert_eq!(crate::describe_error(&error), expected);
        }
    }
}
