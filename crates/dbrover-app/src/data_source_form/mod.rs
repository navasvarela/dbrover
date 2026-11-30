//! The editable fields behind the data source dialog, and their validation. No egui here, so
//! the rules are testable without a UI.

mod athena;
mod bigquery;
mod bucket;
mod byte_limit;
mod cassandra;
mod databricks;
mod dynamodb;
mod elasticsearch;
mod mongo;
mod redshift;
mod server;
mod service;
mod snowflake;
mod ssh;
mod time_limit;
mod trino;

use dbrover_core::{
    ClickHouseConfig, CloudProvider, ConnectionConfig, DataSource, DataSourceId, DdlRules,
    DriverKind, DuckDbConfig, DuckDbDatabase, McpLogin, MysqlConfig, Password, Port,
    PostgresConfig, ProjectId, RedisConfig, SafetyLevel, SourceColor, SqlServerConfig,
    SqliteConfig, StorageProvider, TemplateError, TimeLimit, has_placeholder,
};
use dbrover_engine::PasswordUpdate;
use dbrover_engine::read_only::Storage;

pub use athena::{AthenaFields, LIMIT_LABEL as ATHENA_LIMIT_LABEL};
pub use bigquery::{BigQueryFields, BigQuerySignIn, LIMIT_LABEL as BIGQUERY_LIMIT_LABEL};
pub use bucket::{BucketFields, BucketSignIn, LAKE_LIMIT_LABEL};
pub use cassandra::CassandraFields;
pub use databricks::{
    DatabricksFields, DatabricksSignInChoice, LIMIT_LABEL as DATABRICKS_LIMIT_LABEL,
};
pub use dynamodb::DynamoDbFields;
pub use elasticsearch::ElasticsearchFields;
pub use mongo::{MongoFields, MongoTarget};
pub use redshift::{
    LIMIT_LABEL as REDSHIFT_LIMIT_LABEL, RedshiftFields, SignInAs as RedshiftSignInAs,
    TargetKind as RedshiftTargetKind,
};
pub use server::{
    CloudFields, DatabaseField, ServerDefaults, ServerFields, TlsChoice, TlsOffer, UserField,
};
pub use snowflake::{LIMIT_LABEL as SNOWFLAKE_LIMIT_LABEL, SnowflakeFields, SnowflakeSignInChoice};
pub use ssh::{SshFields, SshLoginChoice};
pub use trino::TrinoFields;

const POSTGRES_DEFAULTS: ServerDefaults = ServerDefaults {
    host: "localhost",
    port: PostgresConfig::DEFAULT_PORT,
    database: "postgres",
    database_field: DatabaseField::Name,
    user: "postgres",
    user_field: UserField::Required,
    tls: TlsOffer::Negotiated,
    cloud: DriverKind::Postgres.cloud_providers(),
};

/// `mysql` exists on every server, as `postgres` does on PostgreSQL; `root` is the account
/// every installation starts with.
const MYSQL_DEFAULTS: ServerDefaults = ServerDefaults {
    host: "localhost",
    port: MysqlConfig::DEFAULT_PORT,
    database: "mysql",
    database_field: DatabaseField::Name,
    user: "root",
    user_field: UserField::Required,
    tls: TlsOffer::Negotiated,
    cloud: DriverKind::Mysql.cloud_providers(),
};

/// `master` exists on every server and every login may open it; `sa` is the administrator
/// every installation (and the official container) starts with.
const SQL_SERVER_DEFAULTS: ServerDefaults = ServerDefaults {
    host: "localhost",
    port: SqlServerConfig::DEFAULT_PORT,
    database: "master",
    database_field: DatabaseField::Name,
    user: "sa",
    user_field: UserField::Required,
    tls: TlsOffer::Negotiated,
    cloud: DriverKind::SqlServer.cloud_providers(),
};

/// `default` exists on every server, and is the user every installation (and the official
/// container) starts with.
const CLICKHOUSE_DEFAULTS: ServerDefaults = ServerDefaults {
    host: "localhost",
    port: ClickHouseConfig::DEFAULT_PORT,
    database: "default",
    database_field: DatabaseField::Name,
    user: "default",
    user_field: UserField::Required,
    tls: TlsOffer::OwnPort(ClickHouseConfig::DEFAULT_TLS_PORT),
    cloud: &[],
};

/// Every server has database `0` and the `default` user, which signs in with no user name.
/// TLS is a port of its own, set in the server's configuration with no usual number, so the
/// port stays 6379 until changed.
const REDIS_DEFAULTS: ServerDefaults = ServerDefaults {
    host: "localhost",
    port: RedisConfig::DEFAULT_PORT,
    database: RedisConfig::DEFAULT_DATABASE,
    database_field: DatabaseField::Number,
    user: "default",
    user_field: UserField::Optional,
    tls: TlsOffer::OwnPort(RedisConfig::DEFAULT_PORT),
    cloud: &[],
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormError {
    #[error("Host is required.")]
    HostMissing,
    #[error("Port must be a number from 1 to 65535, or a ${{VARIABLE}}.")]
    InvalidPort,
    #[error("Database is required.")]
    DatabaseMissing,
    #[error("Database number must be a number such as 0, or a ${{VARIABLE}}.")]
    InvalidDatabaseNumber,
    #[error("Connection string must start with mongodb:// or mongodb+srv://.")]
    InvalidConnectionString,
    #[error("User is required.")]
    UserMissing,
    #[error("File is required.")]
    PathMissing,
    #[error("Endpoint is required to sign in as a local emulator.")]
    EndpointMissing,
    #[error("Output location must be in S3: s3://bucket/prefix/.")]
    OutputLocationNotS3,
    #[error("{0} must be a number of gigabytes, such as 10 or 0.5.")]
    InvalidByteLimit(&'static str),
    #[error("SSH host is required.")]
    SshHostMissing,
    #[error("SSH port must be a number from 1 to 65535, or a ${{VARIABLE}}.")]
    InvalidSshPort,
    #[error("SSH user is required.")]
    SshUserMissing,
    #[error("Key file is required to sign in with a key file.")]
    SshKeyFileMissing,
    #[error("Password command: {0}.")]
    PasswordCommand(TemplateError),
    #[error("Statement timeout must be a whole number of seconds, or empty.")]
    InvalidStatementTimeout,
    #[error("This service signs in only with {0}.")]
    CloudSignInRequired(CloudProvider),
    #[error("Bucket is required.")]
    BucketMissing,
    #[error("Storage account is required.")]
    StorageAccountMissing,
    #[error("Profile is required to sign in with an AWS profile.")]
    ProfileMissing,
    #[error("Access key is required to sign in with an access key.")]
    AccessKeyMissing,
    #[error("Project is required: the Google Cloud project BigQuery's jobs run in.")]
    ProjectMissing,
    #[error("Credentials file is required to sign in with one.")]
    CredentialsFileMissing,
    #[error("Account is required: the account identifier in Snowflake's address.")]
    AccountMissing,
    #[error("Private key file is required to sign in with a key pair.")]
    PrivateKeyFileMissing,
    #[error("SQL warehouse is required: Databricks runs every statement on one.")]
    WarehouseMissing,
    #[error("Client ID is required to sign in as a service principal.")]
    ClientIdMissing,
    /// The field's label, and the longest limit the engine takes, as said.
    #[error("{0} must be a number of minutes, such as 10 or 0.5, up to {1}.")]
    InvalidTimeLimit(&'static str, &'static str),
    #[error("{1} doesn't sign in with {0}.")]
    BucketSignInNotOffered(&'static str, StorageProvider),
    #[error(
        "A MotherDuck database keeps its token as the password, so its bucket can't sign in \
         with an access key: use an AWS profile."
    )]
    MotherDuckWithAccessKey,
    #[error("{0}.")]
    Redshift(dbrover_core::RedshiftSignInError),
}

/// Text as the user typed it. Converted to a [`DataSource`] only on Test or Save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSourceForm {
    /// Optional: an empty name becomes [`ConnectionConfig::default_name`].
    pub name: String,
    pub color: Option<SourceColor>,
    pub safety: SafetyLevel,
    /// Not edited in the dialog, only carried through it, so saving an edit keeps the data
    /// source in its project.
    pub project: Option<ProjectId>,
    pub mcp_login: McpLoginFields,
    /// Not edited in the dialog either (they have a dialog of their own), only carried, so
    /// saving an edit keeps the data source's DDL rules.
    pub ddl: DdlRules,
    pub fields: DriverFields,
}

/// The login `dbrover mcp` signs in as instead of the data source's own. An empty user means
/// none, and MCP clients sign in as the data source does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpLoginFields {
    pub user: String,
    /// Empty keeps the saved one.
    pub password: String,
    /// Whether the data source had an MCP login when the dialog opened, so removing it also
    /// removes its saved password.
    had_login: bool,
}

/// What saving the dialog does to the MCP login's saved password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpPasswordChange {
    Keep,
    Set(Password),
    Remove,
}

/// Each engine's fields: the shared [`ServerFields`] for a network engine, plus whatever is
/// particular to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverFields {
    Postgres(PostgresFields),
    Sqlite(SqliteFields),
    Mysql(MysqlFields),
    SqlServer(SqlServerFields),
    DuckDb(DuckDbFields),
    ClickHouse(ClickHouseFields),
    Redis(RedisFields),
    Mongo(MongoFields),
    Elasticsearch(ElasticsearchFields),
    Cassandra(CassandraFields),
    DynamoDb(DynamoDbFields),
    Athena(AthenaFields),
    BigQuery(BigQueryFields),
    Trino(TrinoFields),
    Snowflake(SnowflakeFields),
    Databricks(DatabricksFields),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostgresFields {
    pub server: ServerFields,
    /// **Stop statements after**, in minutes, offered on Redshift (C7g); empty for none.
    /// `None` until typed in or read from the file: a new data source then starts with
    /// [`redshift::new_limit_text`]'s, which depends on whether it is Serverless.
    pub limit_minutes: Option<String>,
}

impl PostgresFields {
    /// The limit's field as it shows now.
    pub fn limit_text(&self) -> String {
        self.limit_minutes.clone().unwrap_or_else(|| {
            let serverless = self.server.is_redshift()
                && self.server.cloud.redshift.is_serverless(&self.server.host);
            redshift::new_limit_text(serverless)
        })
    }

    fn stop_after(&self) -> Result<Option<TimeLimit>, FormError> {
        redshift::parse_limit(&self.limit_text())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MysqlFields {
    pub server: ServerFields,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlServerFields {
    pub server: ServerFields,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickHouseFields {
    pub server: ServerFields,
}

/// Redis, Valkey and Dragonfly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisFields {
    pub server: ServerFields,
    /// What the explorer groups keys by, as typed: spaces count, since a separator may be one.
    pub separator: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuckDbFields {
    pub location: DuckDbLocation,
    /// Kept while In memory is chosen, so switching back to File doesn't lose it.
    pub path: String,
    pub read_only: bool,
    /// The MotherDuck database's name; empty for the account's default. Kept while another
    /// location is chosen.
    pub motherduck_name: String,
    /// The data source's password as typed: a MotherDuck token, or a bucket's access key's
    /// secret. Empty keeps the saved one.
    pub secret: String,
    pub bucket: BucketFields,
}

/// Where a DuckDB data source's database is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuckDbLocation {
    File,
    InMemory,
    MotherDuck,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteFields {
    pub path: String,
    pub read_only: bool,
}

impl DriverFields {
    fn new(driver: DriverKind) -> Self {
        match driver {
            DriverKind::Postgres => Self::Postgres(PostgresFields {
                server: ServerFields::new(POSTGRES_DEFAULTS),
                limit_minutes: None,
            }),
            DriverKind::Sqlite => Self::Sqlite(SqliteFields {
                path: String::new(),
                read_only: false,
            }),
            DriverKind::Mysql => Self::Mysql(MysqlFields {
                server: ServerFields::new(MYSQL_DEFAULTS),
            }),
            DriverKind::SqlServer => Self::SqlServer(SqlServerFields {
                server: ServerFields::new(SQL_SERVER_DEFAULTS),
            }),
            DriverKind::DuckDb => Self::DuckDb(DuckDbFields {
                location: DuckDbLocation::File,
                path: String::new(),
                read_only: false,
                motherduck_name: String::new(),
                secret: String::new(),
                bucket: BucketFields::default(),
            }),
            DriverKind::ClickHouse => Self::ClickHouse(ClickHouseFields {
                server: ServerFields::new(CLICKHOUSE_DEFAULTS),
            }),
            DriverKind::Redis => Self::Redis(RedisFields {
                server: ServerFields::new(REDIS_DEFAULTS),
                separator: RedisConfig::DEFAULT_SEPARATOR.to_owned(),
            }),
            DriverKind::Mongo => Self::Mongo(MongoFields::new()),
            DriverKind::Elasticsearch => Self::Elasticsearch(ElasticsearchFields::new()),
            DriverKind::Cassandra => Self::Cassandra(CassandraFields::new()),
            DriverKind::DynamoDb => Self::DynamoDb(DynamoDbFields::default()),
            DriverKind::Athena => Self::Athena(AthenaFields::default()),
            DriverKind::BigQuery => Self::BigQuery(BigQueryFields::default()),
            DriverKind::Trino => Self::Trino(TrinoFields::new()),
            DriverKind::Snowflake => Self::Snowflake(SnowflakeFields::default()),
            DriverKind::Databricks => Self::Databricks(DatabricksFields::default()),
        }
    }

    fn from_config(config: &ConnectionConfig) -> Self {
        match config {
            ConnectionConfig::Postgres(config) => Self::Postgres(PostgresFields {
                server: ServerFields::from_config(&config.server, POSTGRES_DEFAULTS),
                limit_minutes: Some(redshift::limit_text(config.stop_after)),
            }),
            ConnectionConfig::Sqlite(config) => Self::Sqlite(SqliteFields {
                path: config.path.display().to_string(),
                read_only: config.read_only,
            }),
            ConnectionConfig::Mysql(config) => Self::Mysql(MysqlFields {
                server: ServerFields::from_config(&config.server, MYSQL_DEFAULTS),
            }),
            ConnectionConfig::SqlServer(config) => Self::SqlServer(SqlServerFields {
                server: ServerFields::from_config(&config.server, SQL_SERVER_DEFAULTS),
            }),
            ConnectionConfig::DuckDb(config) => {
                let (location, path, read_only, motherduck_name) = match &config.database {
                    DuckDbDatabase::File { path, read_only } => (
                        DuckDbLocation::File,
                        path.display().to_string(),
                        *read_only,
                        String::new(),
                    ),
                    DuckDbDatabase::InMemory => (
                        DuckDbLocation::InMemory,
                        String::new(),
                        false,
                        String::new(),
                    ),
                    DuckDbDatabase::MotherDuck { name } => (
                        DuckDbLocation::MotherDuck,
                        String::new(),
                        false,
                        name.clone(),
                    ),
                };
                Self::DuckDb(DuckDbFields {
                    location,
                    path,
                    read_only,
                    motherduck_name,
                    secret: String::new(),
                    bucket: BucketFields::from_storage(config.storage.as_ref(), config.cost_guard),
                })
            }
            ConnectionConfig::ClickHouse(config) => Self::ClickHouse(ClickHouseFields {
                server: ServerFields::from_config(&config.server, CLICKHOUSE_DEFAULTS),
            }),
            ConnectionConfig::Redis(config) => Self::Redis(RedisFields {
                server: ServerFields::from_config(&config.server, REDIS_DEFAULTS),
                separator: config.separator.clone(),
            }),
            ConnectionConfig::Mongo(config) => Self::Mongo(MongoFields::from_config(config)),
            ConnectionConfig::Elasticsearch(config) => {
                Self::Elasticsearch(ElasticsearchFields::from_config(config))
            }
            ConnectionConfig::Cassandra(config) => {
                Self::Cassandra(CassandraFields::from_config(config))
            }
            ConnectionConfig::DynamoDb(config) => {
                Self::DynamoDb(DynamoDbFields::from_config(config))
            }
            ConnectionConfig::Athena(config) => Self::Athena(AthenaFields::from_config(config)),
            ConnectionConfig::BigQuery(config) => {
                Self::BigQuery(BigQueryFields::from_config(config))
            }
            ConnectionConfig::Trino(config) => Self::Trino(TrinoFields::from_config(config)),
            ConnectionConfig::Snowflake(config) => {
                Self::Snowflake(SnowflakeFields::from_config(config))
            }
            ConnectionConfig::Databricks(config) => {
                Self::Databricks(DatabricksFields::from_config(config))
            }
        }
    }

    fn driver(&self) -> DriverKind {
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

    /// The server section, for engines that connect over the network.
    fn server(&self) -> Option<&ServerFields> {
        match self {
            Self::Postgres(fields) => Some(&fields.server),
            Self::Mysql(fields) => Some(&fields.server),
            Self::SqlServer(fields) => Some(&fields.server),
            Self::ClickHouse(fields) => Some(&fields.server),
            Self::Redis(fields) => Some(&fields.server),
            Self::Mongo(fields) => Some(&fields.server),
            Self::Elasticsearch(fields) => Some(&fields.server),
            Self::Cassandra(fields) => Some(&fields.server),
            Self::Trino(fields) => Some(&fields.server),
            Self::Sqlite(_)
            | Self::DuckDb(_)
            | Self::DynamoDb(_)
            | Self::Athena(_)
            | Self::BigQuery(_)
            | Self::Snowflake(_)
            | Self::Databricks(_) => None,
        }
    }

    fn to_config(&self) -> Result<ConnectionConfig, FormError> {
        Ok(match self {
            Self::Postgres(fields) => ConnectionConfig::Postgres(PostgresConfig {
                server: fields.server.to_postgres_config()?,
                stop_after: fields.stop_after()?,
            }),
            Self::Sqlite(fields) => ConnectionConfig::Sqlite(fields.to_config()?),
            Self::Mysql(fields) => ConnectionConfig::Mysql(MysqlConfig {
                server: fields.server.to_config()?,
            }),
            Self::SqlServer(fields) => ConnectionConfig::SqlServer(SqlServerConfig {
                server: fields.server.to_config()?,
            }),
            Self::DuckDb(fields) => ConnectionConfig::DuckDb(fields.to_config()?),
            Self::ClickHouse(fields) => ConnectionConfig::ClickHouse(ClickHouseConfig {
                server: fields.server.to_config()?,
                read_only: false,
            }),
            Self::Redis(fields) => ConnectionConfig::Redis(RedisConfig {
                server: fields.server.to_config()?,
                separator: fields.separator.clone(),
            }),
            Self::Mongo(fields) => ConnectionConfig::Mongo(fields.to_config()?),
            Self::Elasticsearch(fields) => ConnectionConfig::Elasticsearch(fields.to_config()?),
            Self::Cassandra(fields) => ConnectionConfig::Cassandra(fields.to_config()?),
            Self::DynamoDb(fields) => ConnectionConfig::DynamoDb(fields.to_config()?),
            Self::Athena(fields) => ConnectionConfig::Athena(fields.to_config()?),
            Self::BigQuery(fields) => ConnectionConfig::BigQuery(fields.to_config()?),
            Self::Trino(fields) => ConnectionConfig::Trino(fields.to_config()?),
            Self::Snowflake(fields) => ConnectionConfig::Snowflake(fields.to_config()?),
            Self::Databricks(fields) => ConnectionConfig::Databricks(fields.to_config()?),
        })
    }
}

impl DataSourceForm {
    pub fn new(driver: DriverKind) -> Self {
        Self {
            name: String::new(),
            color: None,
            safety: SafetyLevel::Normal,
            project: None,
            mcp_login: McpLoginFields::default(),
            ddl: DdlRules::default(),
            fields: DriverFields::new(driver),
        }
    }

    pub fn from_data_source(data_source: &DataSource) -> Self {
        Self {
            name: data_source.name.clone(),
            color: data_source.color,
            safety: data_source.safety,
            project: data_source.project,
            mcp_login: McpLoginFields {
                user: data_source
                    .mcp_login
                    .as_ref()
                    .map(|login| login.user.clone())
                    .unwrap_or_default(),
                password: String::new(),
                had_login: data_source.mcp_login.is_some(),
            },
            ddl: (*data_source.ddl).clone(),
            fields: DriverFields::from_config(&data_source.config),
        }
    }

    pub fn driver(&self) -> DriverKind {
        self.fields.driver()
    }

    /// Where the database is kept, which with the engine decides its read-only guard.
    pub fn storage(&self) -> Storage {
        match &self.fields {
            DriverFields::DuckDb(DuckDbFields {
                location: DuckDbLocation::InMemory,
                ..
            }) => Storage::InMemory,
            DriverFields::DuckDb(DuckDbFields {
                location: DuckDbLocation::MotherDuck,
                ..
            }) => Storage::Hosted,
            _ => Storage::Kept,
        }
    }

    pub fn to_data_source(&self, id: DataSourceId) -> Result<DataSource, FormError> {
        let config = self.fields.to_config()?;
        self.check_service()?;
        let name = match self.name.trim() {
            "" => config.default_name(),
            name => name.to_owned(),
        };
        Ok(DataSource {
            id,
            name,
            color: self.color,
            safety: self.safety,
            project: self.project,
            mcp_login: self.mcp_login(),
            ddl: Box::new(self.ddl.clone()),
            config,
        })
    }

    /// Only engines that sign in have a login to swap.
    fn mcp_login(&self) -> Option<McpLogin> {
        let user = self.mcp_login.user.trim();
        (self.driver().has_logins() && !user.is_empty()).then(|| McpLogin {
            user: user.to_owned(),
        })
    }

    pub fn mcp_password_change(&self) -> McpPasswordChange {
        if self.mcp_login().is_none() {
            return if self.mcp_login.had_login {
                McpPasswordChange::Remove
            } else {
                McpPasswordChange::Keep
            };
        }
        match self.mcp_login.password.as_str() {
            "" => McpPasswordChange::Keep,
            password => McpPasswordChange::Set(Password::new(password.to_owned())),
        }
    }

    pub fn password_update(&self) -> PasswordUpdate {
        let typed = match &self.fields {
            DriverFields::DuckDb(fields) => {
                Some(fields.secret.as_str()).filter(|secret| !secret.is_empty())
            }
            DriverFields::Snowflake(fields) => fields.typed_secret(),
            DriverFields::Databricks(fields) => fields.typed_secret(),
            _ => self.fields.server().and_then(ServerFields::typed_password),
        };
        match typed {
            Some(password) => PasswordUpdate::Set(Password::new(password)),
            None => PasswordUpdate::Keep,
        }
    }

    /// The SSH password or key passphrase typed in the form, which replaces the saved one.
    pub fn ssh_secret_update(&self) -> PasswordUpdate {
        match self
            .fields
            .server()
            .and_then(|server| server.ssh.typed_secret())
        {
            Some(secret) => PasswordUpdate::Set(Password::new(secret)),
            None => PasswordUpdate::Keep,
        }
    }
}

impl SqliteFields {
    fn to_config(&self) -> Result<SqliteConfig, FormError> {
        Ok(SqliteConfig {
            path: required(&self.path, FormError::PathMissing)?.into(),
            read_only: self.read_only,
        })
    }
}

impl DuckDbFields {
    fn to_config(&self) -> Result<DuckDbConfig, FormError> {
        let database = match self.location {
            DuckDbLocation::File => DuckDbDatabase::File {
                path: required(&self.path, FormError::PathMissing)?.into(),
                read_only: self.read_only,
            },
            DuckDbLocation::InMemory => DuckDbDatabase::InMemory,
            DuckDbLocation::MotherDuck => DuckDbDatabase::MotherDuck {
                name: self.motherduck_name.trim().to_owned(),
            },
        };
        if self.location == DuckDbLocation::MotherDuck && self.bucket.uses_password() {
            return Err(FormError::MotherDuckWithAccessKey);
        }
        Ok(DuckDbConfig {
            database,
            storage: self.bucket.to_storage()?,
            cost_guard: self.bucket.to_cost_guard()?,
        })
    }
}

/// A port number, or text with a `${NAME}` placeholder that must resolve to one when
/// connecting.
fn parse_port(text: &str, invalid: FormError) -> Result<Port, FormError> {
    let port = text.trim();
    if has_placeholder(port) {
        return Ok(Port::Placeholder(port.to_owned()));
    }
    port.parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .map(Port::Number)
        .ok_or(invalid)
}

fn required(value: &str, missing: FormError) -> Result<String, FormError> {
    match value.trim() {
        "" => Err(missing),
        value => Ok(value.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use dbrover_core::{
        ByteCount, CostGuard, ObjectStorage, S3Bucket, S3SignIn, ServerConfig, SshConfig, SshLogin,
        TlsMode,
    };

    use super::*;

    fn postgres_form(edit: impl FnOnce(&mut ServerFields)) -> DataSourceForm {
        let mut form = DataSourceForm::new(DriverKind::Postgres);
        if let DriverFields::Postgres(fields) = &mut form.fields {
            edit(&mut fields.server);
        }
        form
    }

    #[test]
    fn names_unnamed_data_sources_and_reports_invalid_server_fields() {
        let named = postgres_form(|f| f.host = " db.internal ".to_owned())
            .to_data_source(DataSourceId::generate())
            .unwrap();
        let invalid = postgres_form(|f| f.port = "abc".to_owned());

        assert_eq!(named.name, "postgres@db.internal");
        assert_eq!(
            invalid.to_data_source(DataSourceId::generate()),
            Err(FormError::InvalidPort)
        );
    }

    #[test]
    fn round_trips_existing_data_sources() {
        let configs = [
            ConnectionConfig::Sqlite(SqliteConfig {
                path: "/data/chinook.db".into(),
                read_only: true,
            }),
            ConnectionConfig::Postgres(PostgresConfig {
                server: ServerConfig {
                    host: "db.internal".to_owned(),
                    port: 6432.into(),
                    database: "app".to_owned(),
                    user: "juan".to_owned(),
                    tls: TlsMode::VerifyFull {
                        ca_file: Some("/etc/ca.pem".into()),
                    },
                    ssh: None,
                    password_command: None,
                    cloud_sign_in: None,
                },
                stop_after: None,
            }),
            ConnectionConfig::Mysql(MysqlConfig {
                server: ServerConfig {
                    host: "10.0.0.5".to_owned(),
                    port: 3306.into(),
                    database: "shop".to_owned(),
                    user: "root".to_owned(),
                    tls: TlsMode::Prefer,
                    ssh: Some(SshConfig {
                        host: "bastion".to_owned(),
                        port: 2222.into(),
                        user: "deploy".to_owned(),
                        login: SshLogin::KeyFile {
                            key_file: "/home/juan/.ssh/id_ed25519".into(),
                        },
                    }),
                    password_command: None,
                    cloud_sign_in: None,
                },
            }),
            ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::MotherDuck {
                name: "analytics".to_owned(),
            })),
            ConnectionConfig::DuckDb(DuckDbConfig {
                database: DuckDbDatabase::InMemory,
                storage: Some(ObjectStorage::S3(S3Bucket {
                    bucket: "dbrover".to_owned(),
                    region: String::new(),
                    endpoint: "http://localhost:59000".to_owned(),
                    sign_in: S3SignIn::AccessKey {
                        key_id: "dbrover".to_owned(),
                    },
                })),
                // A lake's limit is part of the form too, so it must come back as it went in.
                cost_guard: CostGuard {
                    ask_above_bytes: Some(ByteCount(20_000_000_000)),
                    ..CostGuard::OFF
                },
            }),
        ];
        for config in configs {
            let data_source = DataSource {
                id: DataSourceId::generate(),
                name: "saved".to_owned(),
                color: Some(SourceColor::Teal),
                safety: SafetyLevel::ReadOnly,
                project: Some(ProjectId::generate()),
                mcp_login: config.driver().uses_password().then(|| McpLogin {
                    user: "assistant".to_owned(),
                }),
                ddl: Default::default(),
                config,
            };

            let form = DataSourceForm::from_data_source(&data_source);

            assert_eq!(form.to_data_source(data_source.id), Ok(data_source));
        }
    }

    #[test]
    fn a_typed_motherduck_token_is_the_password_to_save() {
        let mut form = DataSourceForm::new(DriverKind::DuckDb);
        let DriverFields::DuckDb(fields) = &mut form.fields else {
            unreachable!("a DuckDB form has DuckDB's fields");
        };
        fields.location = DuckDbLocation::MotherDuck;
        assert_eq!(form.password_update(), PasswordUpdate::Keep);
        assert_eq!(form.storage(), Storage::Hosted);

        if let DriverFields::DuckDb(fields) = &mut form.fields {
            fields.secret = "md-token".to_owned();
        }

        assert_eq!(
            form.password_update(),
            PasswordUpdate::Set(Password::new("md-token"))
        );
        let saved = form.to_data_source(DataSourceId::generate()).unwrap();
        assert_eq!(
            saved.config,
            ConnectionConfig::DuckDb(DuckDbConfig::new(DuckDbDatabase::MotherDuck {
                name: String::new(),
            }))
        );
    }

    #[test]
    fn only_a_typed_password_replaces_the_saved_one() {
        let mut form = DataSourceForm::new(DriverKind::Postgres);
        assert_eq!(form.password_update(), PasswordUpdate::Keep);

        form = postgres_form(|f| f.password = "s3cret".to_owned());

        assert_eq!(
            form.password_update(),
            PasswordUpdate::Set(Password::new("s3cret"))
        );
        assert_eq!(
            DataSourceForm::new(DriverKind::Sqlite).password_update(),
            PasswordUpdate::Keep
        );
    }

    #[test]
    fn only_a_typed_ssh_secret_replaces_the_saved_one() {
        let mut form = postgres_form(|f| {
            f.ssh.enabled = true;
            f.ssh.login = SshLoginChoice::Password;
        });
        assert_eq!(form.ssh_secret_update(), PasswordUpdate::Keep);

        if let DriverFields::Postgres(fields) = &mut form.fields {
            fields.server.ssh.secret = "over ssh".to_owned();
        }

        assert_eq!(
            form.ssh_secret_update(),
            PasswordUpdate::Set(Password::new("over ssh"))
        );
    }

    #[test]
    fn keeps_sets_or_removes_the_mcp_logins_password() {
        let mut form = postgres_form(|_| {});
        assert_eq!(form.mcp_password_change(), McpPasswordChange::Keep);

        form.mcp_login.user = " assistant ".to_owned();
        form.mcp_login.password = "for the assistant".to_owned();
        let saved = form.to_data_source(DataSourceId::generate()).unwrap();
        assert_eq!(
            saved.mcp_login,
            Some(McpLogin {
                user: "assistant".to_owned()
            })
        );
        assert_eq!(
            form.mcp_password_change(),
            McpPasswordChange::Set(Password::new("for the assistant"))
        );

        let mut edited = DataSourceForm::from_data_source(&saved);
        assert_eq!(edited.mcp_login.user, "assistant");
        assert_eq!(edited.mcp_password_change(), McpPasswordChange::Keep);
        edited.mcp_login.user.clear();
        assert_eq!(edited.mcp_password_change(), McpPasswordChange::Remove);
        assert_eq!(edited.to_data_source(saved.id).unwrap().mcp_login, None);

        let mut sqlite = DataSourceForm::new(DriverKind::Sqlite);
        sqlite.mcp_login.user = "assistant".to_owned();
        assert_eq!(sqlite.mcp_password_change(), McpPasswordChange::Keep);
    }
}
