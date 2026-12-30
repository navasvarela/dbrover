//! Whether the token of a cloud account's sign-in goes to the provider it is from. A token is good
//! for everything it was made for, wherever it ends up, so one sent to a host that only a shared
//! file names is one its owner has given away. See [`crate::Destination`] for what else counts.

use std::net::{IpAddr, Ipv6Addr};

use crate::DriverKind;
use crate::cloud_sign_in::{CloudProvider, CloudSignIn};
use crate::data_source::{
    ConnectionConfig, DatabricksConfig, DatabricksSignIn, ServerConfig, SnowflakeConfig,
    SnowflakeSignIn,
};
use crate::managed_service::{ManagedService, ServiceVendor};
use crate::object_storage::{AzureSignIn, GoogleCloudSignIn, ObjectStorage};

const GOOGLE_APIS: &[&str] = &[".googleapis.com"];
const AZURE_STORAGE: &[&str] = &[".blob.core.windows.net"];
const SNOWFLAKE: &[&str] = &[".snowflakecomputing.com", ".snowflakecomputing.cn"];
const AZURE_DATABRICKS: &[&str] = &[
    ".azuredatabricks.net",
    ".databricks.azure.us",
    ".databricks.azure.cn",
];

impl ConnectionConfig {
    /// Whether connecting sends a cloud account's token to a server that isn't, by its name, its
    /// provider's own, nor on this computer.
    ///
    /// Tokens the user keeps in DbRover (a personal access token, an OAuth secret) aren't counted:
    /// those are passwords. Nor are AWS's requests and RDS's tokens, which are signed for the one
    /// host they are sent to, or the Databricks CLI's, which it only gives for a workspace the user
    /// signed in to.
    pub fn sends_token_elsewhere(&self) -> bool {
        match self {
            Self::Sqlite(_) | Self::DynamoDb(_) | Self::Athena(_) => false,
            Self::DuckDb(config) => config.storage.as_ref().is_some_and(bucket),
            Self::BigQuery(config) => google_api(&config.endpoint, &config.sign_in),
            Self::Snowflake(config) => snowflake(config),
            Self::Databricks(config) => databricks(config),
            // Through the Data API, AWS's requests are all there is.
            Self::Postgres(_) if self.redshift_data_api().is_some() => false,
            Self::Postgres(_)
            | Self::Mysql(_)
            | Self::SqlServer(_)
            | Self::ClickHouse(_)
            | Self::Redis(_)
            | Self::Mongo(_)
            | Self::Elasticsearch(_)
            | Self::Cassandra(_)
            | Self::Trino(_) => self
                .server()
                .is_some_and(|config| server(config, self.driver())),
        }
    }
}

fn server(config: &ServerConfig, driver: DriverKind) -> bool {
    let Some(vendor) = config
        .cloud_sign_in
        .as_ref()
        .and_then(|sign_in| token_vendor(sign_in, driver, &config.host))
    else {
        return false;
    };
    // The SSH server says where a tunnel ends, whatever name it was asked for.
    if config.ssh.is_some() {
        return true;
    }
    let host = ManagedService::recognise(driver, &config.host).map(ManagedService::vendor);
    !is_this_computer(&config.host) && host != Some(vendor)
}

/// Whose servers the sign-in's token is for; `None` for RDS's, which only its own host can use.
fn token_vendor(sign_in: &CloudSignIn, driver: DriverKind, host: &str) -> Option<ServiceVendor> {
    match sign_in.provider() {
        CloudProvider::Google => Some(ServiceVendor::GoogleCloud),
        CloudProvider::Entra => Some(ServiceVendor::Azure),
        // Redshift's credentials are a user and password of the cluster's.
        CloudProvider::Aws => sign_in.redshift(driver, host).map(|_| ServiceVendor::Aws),
    }
}

fn bucket(storage: &ObjectStorage) -> bool {
    match storage {
        ObjectStorage::S3(_) => false,
        ObjectStorage::Gcs(bucket) => google_api(&bucket.endpoint, &bucket.sign_in),
        ObjectStorage::Azure(container) => match container.sign_in {
            AzureSignIn::Anonymous => false,
            AzureSignIn::Entra { .. } => {
                let account = format!("https://{}.blob.core.windows.net", container.account);
                leaves(or(&container.endpoint, &account), AZURE_STORAGE)
            }
        },
    }
}

fn google_api(endpoint: &str, sign_in: &GoogleCloudSignIn) -> bool {
    match sign_in {
        GoogleCloudSignIn::Anonymous => false,
        GoogleCloudSignIn::Google | GoogleCloudSignIn::CredentialsFile { .. } => {
            !endpoint.trim().is_empty() && leaves(endpoint, GOOGLE_APIS)
        }
    }
}

fn snowflake(config: &SnowflakeConfig) -> bool {
    match config.sign_in {
        SnowflakeSignIn::ProgrammaticAccessToken | SnowflakeSignIn::OAuth => false,
        SnowflakeSignIn::KeyPair { .. } => {
            let account = format!("https://{}.snowflakecomputing.com", config.account.trim());
            leaves(or(&config.endpoint, &account), SNOWFLAKE)
        }
    }
}

fn databricks(config: &DatabricksConfig) -> bool {
    match config.sign_in {
        DatabricksSignIn::PersonalAccessToken
        | DatabricksSignIn::ServicePrincipal { .. }
        | DatabricksSignIn::DatabricksCli => false,
        DatabricksSignIn::AzureCli { .. } => leaves(&config.address(), AZURE_DATABRICKS),
    }
}

fn or<'a>(endpoint: &'a str, own: &'a str) -> &'a str {
    match endpoint.trim() {
        "" => own,
        endpoint => endpoint,
    }
}

/// Whether `address` is neither on this computer nor on a host ending in one of `domains`.
fn leaves(address: &str, domains: &[&str]) -> bool {
    let Some(host) = host_of(address) else {
        return true;
    };
    let within = |domain: &&str| host.len() > domain.len() && host.ends_with(domain);
    !is_this_computer(&host) && !domains.iter().any(within)
}

/// The host of an `http(s)://` address, in lower case. `None` unless it is plainly a host and
/// perhaps a port: a user name before an `@`, say, makes a reader and an HTTP client disagree
/// about where an address leads, as an account's name with a `/` in it does.
fn host_of(address: &str) -> Option<String> {
    let address = address.trim().to_ascii_lowercase();
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => authority,
    };
    let bracketed = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'));
    if let Some(address) = bracketed {
        return address.parse::<Ipv6Addr>().ok().map(|_| address.to_owned());
    }
    let in_a_host = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    (!host.is_empty() && host.chars().all(in_a_host)).then(|| host.to_owned())
}

/// Whether `host` is the computer the connection is made from. The Cloud SQL Auth Proxy listens
/// there without TLS, and encrypts what it sends on. Through an SSH tunnel it is the SSH server,
/// and SSH encrypts the way to it.
pub fn is_this_computer(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{
        AzureContainer, AzureTool, BigQueryConfig, DuckDbConfig, DuckDbDatabase, GcsBucket,
        MysqlConfig, Port, PostgresConfig, RedshiftSignIn, RedshiftTarget, SqlServerConfig,
        SshConfig, SshLogin, TlsMode,
    };

    fn on(host: &str, sign_in: CloudSignIn) -> ServerConfig {
        ServerConfig {
            host: host.to_owned(),
            port: Port::Number(5432),
            database: "shop".to_owned(),
            user: "ada".to_owned(),
            tls: TlsMode::Require,
            ssh: None,
            password_command: None,
            cloud_sign_in: Some(sign_in),
        }
    }

    fn postgres(server: ServerConfig) -> ConnectionConfig {
        ConnectionConfig::Postgres(PostgresConfig {
            server,
            stop_after: None,
        })
    }

    fn google() -> CloudSignIn {
        CloudSignIn::Google {
            credentials_file: None,
        }
    }

    fn entra() -> CloudSignIn {
        CloudSignIn::Entra {
            tool: AzureTool::default(),
            tenant: String::new(),
        }
    }

    fn aws(redshift: Option<RedshiftSignIn>) -> CloudSignIn {
        CloudSignIn::Aws {
            profile: String::new(),
            region: String::new(),
            redshift,
        }
    }

    #[test]
    fn tells_this_computer_from_others() {
        for (host, expected) in [
            ("localhost", true),
            ("LocalHost", true),
            ("127.0.0.1", true),
            ("127.0.0.2", true),
            ("::1", true),
            ("10.0.0.5", false),
            ("0.0.0.0", false),
            ("localhost.example.com", false),
            ("127.0.0.1.example.com", false),
            ("", false),
        ] {
            assert_eq!(is_this_computer(host), expected, "{host}");
        }
    }

    #[test]
    fn a_servers_token_stays_on_its_providers_hosts_and_this_computer() {
        let cluster = RedshiftSignIn {
            target: Some(RedshiftTarget::Cluster("analytics".to_owned())),
            ..RedshiftSignIn::default()
        };
        for (host, sign_in, elsewhere) in [
            ("shop.postgres.database.azure.com", entra(), false),
            ("SHOP.postgres.database.azure.com.", entra(), false),
            ("localhost", google(), false),
            ("127.0.0.1", google(), false),
            ("a1.b2.europe-west1.sql.goog", google(), false),
            ("10.0.0.5", google(), true),
            ("db.example.com", google(), true),
            ("db.example.com", entra(), true),
            ("shop.postgres.database.azure.com", google(), true),
            ("a1.b2.europe-west1.sql.goog", entra(), true),
            (".postgres.database.azure.com", entra(), true),
            ("postgres.database.azure.com.example.com", entra(), true),
            // RDS's token names its host, and only that host takes it.
            ("db.example.com", aws(None), false),
            ("shop.x.eu-west-1.redshift.amazonaws.com", aws(None), false),
            ("db.example.com", aws(Some(cluster)), true),
        ] {
            let config = postgres(on(host, sign_in));
            assert_eq!(config.sends_token_elsewhere(), elsewhere, "{config}");
        }
    }

    #[test]
    fn an_ssh_server_can_lead_a_token_anywhere() {
        let ssh = Some(SshConfig {
            host: "jump.example.com".to_owned(),
            port: Port::Number(22),
            user: "ops".to_owned(),
            login: SshLogin::Agent,
        });
        for (host, sign_in, elsewhere) in [
            ("shop.postgres.database.azure.com", entra(), true),
            ("localhost", google(), true),
            ("shop.x.eu-west-1.rds.amazonaws.com", aws(None), false),
        ] {
            let config = postgres(ServerConfig {
                ssh: ssh.clone(),
                ..on(host, sign_in)
            });
            assert_eq!(config.sends_token_elsewhere(), elsewhere, "{config}");
        }
    }

    #[test]
    fn knows_each_engines_own_hosts() {
        let mysql = ConnectionConfig::Mysql(MysqlConfig {
            server: on("shop.mysql.database.azure.com", entra()),
        });
        assert!(!mysql.sends_token_elsewhere());
        let sql_server = ConnectionConfig::SqlServer(SqlServerConfig {
            server: on("shop.database.windows.net", entra()),
        });
        assert!(!sql_server.sends_token_elsewhere());
    }

    #[test]
    fn a_google_apis_token_stays_with_google() {
        for (endpoint, elsewhere) in [
            ("", false),
            ("https://bigquery.googleapis.com", false),
            ("https://bigquery.googleapis.com:443/", false),
            ("https://BigQuery.GoogleAPIs.com", false),
            ("http://localhost:9050", false),
            ("http://[::1]:9050", false),
            ("http://[::1]", false),
            ("https://[::1]@example.com", true),
            ("https://[::1].example.com", true),
            ("https://localhost:443@example.com", true),
            ("https://example.com", true),
            ("https://bigquery.googleapis.com.example.com", true),
            ("https://bigquery.googleapis.com@example.com", true),
            ("https://example.com/.googleapis.com", true),
            ("https://example.com?.googleapis.com", true),
            ("https://example.com#.googleapis.com", true),
            ("https://example.com\\.googleapis.com", true),
            ("https://notgoogleapis.com", true),
            ("https://localhost.example.com", true),
            ("bigquery.googleapis.com", true),
        ] {
            let bigquery = ConnectionConfig::BigQuery(BigQueryConfig {
                endpoint: endpoint.to_owned(),
                ..BigQueryConfig::default()
            });
            assert_eq!(bigquery.sends_token_elsewhere(), elsewhere, "{endpoint}");
            let bucket = in_duckdb(ObjectStorage::Gcs(GcsBucket {
                bucket: "shop".to_owned(),
                endpoint: endpoint.to_owned(),
                sign_in: GoogleCloudSignIn::Google,
            }));
            assert_eq!(bucket.sends_token_elsewhere(), elsewhere, "{endpoint}");
        }
        let nobody = ConnectionConfig::BigQuery(BigQueryConfig {
            endpoint: "https://example.com".to_owned(),
            sign_in: GoogleCloudSignIn::Anonymous,
            ..BigQueryConfig::default()
        });
        assert!(!nobody.sends_token_elsewhere());
    }

    fn in_duckdb(storage: ObjectStorage) -> ConnectionConfig {
        ConnectionConfig::DuckDb(DuckDbConfig {
            storage: Some(storage),
            ..DuckDbConfig::new(DuckDbDatabase::InMemory)
        })
    }

    /// An account's name is part of its host's, so one with a `/` in it is another host.
    #[test]
    fn an_accounts_name_cant_name_another_host() {
        for (account, endpoint, elsewhere) in [
            ("shop", "", false),
            ("shop", "http://127.0.0.1:10000", false),
            ("shop", "https://shop.blob.core.windows.net", false),
            ("shop", "https://example.com", true),
            ("example.com/shop", "", true),
            ("example.com#", "", true),
            ("ada@example.com/", "", true),
        ] {
            let azure = in_duckdb(ObjectStorage::Azure(AzureContainer {
                account: account.to_owned(),
                container: "sales".to_owned(),
                endpoint: endpoint.to_owned(),
                sign_in: AzureSignIn::Entra {
                    tool: AzureTool::default(),
                    tenant: String::new(),
                },
            }));
            assert_eq!(
                azure.sends_token_elsewhere(),
                elsewhere,
                "{account} {endpoint}"
            );
        }
        for (account, elsewhere) in [
            ("myorg-myaccount", false),
            ("xy12345.us-east-2.aws", false),
            ("example.com/", true),
        ] {
            let snowflake = ConnectionConfig::Snowflake(SnowflakeConfig {
                account: account.to_owned(),
                sign_in: SnowflakeSignIn::KeyPair {
                    private_key_file: PathBuf::from("/keys/ada.p8"),
                },
                ..SnowflakeConfig::default()
            });
            assert_eq!(snowflake.sends_token_elsewhere(), elsewhere, "{account}");
        }
    }

    #[test]
    fn a_workspaces_token_is_azures_only_when_the_azure_cli_gives_it() {
        let azure_cli = || DatabricksSignIn::AzureCli { tenant: None };
        for (host, sign_in, elsewhere) in [
            (
                "adb-1234567890123456.7.azuredatabricks.net",
                azure_cli(),
                false,
            ),
            (
                "https://adb-1234567890123456.7.azuredatabricks.net",
                azure_cli(),
                false,
            ),
            ("dbc-a1b2c3d4-e5f6.cloud.databricks.com", azure_cli(), true),
            ("example.com/.azuredatabricks.net", azure_cli(), true),
            ("example.com", DatabricksSignIn::DatabricksCli, false),
            ("example.com", DatabricksSignIn::PersonalAccessToken, false),
        ] {
            let databricks = ConnectionConfig::Databricks(DatabricksConfig {
                host: host.to_owned(),
                sign_in,
                ..DatabricksConfig::default()
            });
            assert_eq!(databricks.sends_token_elsewhere(), elsewhere, "{host}");
        }
    }
}
