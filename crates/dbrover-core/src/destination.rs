//! Where a data source's settings lead: the server or service it connects to, how, as whom, and
//! which environment variables it sends the values of. What a user is shown when settings that
//! came from elsewhere (a `git pull`, an import) would send a secret somewhere they haven't
//! agreed to. See `docs/persistence.md`.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::cloud_sign_in::CloudSignIn;
use crate::data_source::{
    AthenaConfig, AwsSignInKind, BigQueryConfig, ConnectionConfig, DatabricksConfig,
    DatabricksSignIn, DuckDbConfig, DuckDbDatabase, DynamoDbConfig, MongoConfig, ServerConfig,
    SnowflakeConfig, SnowflakeSignIn, SshConfig, SshLogin, TlsMode,
};
use crate::object_storage::{
    AzureContainer, AzureSignIn, GcsBucket, GoogleCloudSignIn, ObjectStorage, S3Bucket, S3SignIn,
};
use crate::placeholder::Variables;

/// One thing about where a data source connects, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DestinationPart {
    Engine,
    Address,
    User,
    Tls,
    Ssh,
    SignIn,
    /// Where Athena writes what its queries return.
    Results,
    Variables,
}

impl DestinationPart {
    /// Its label where the user reads it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Engine => "Engine",
            Self::Address => "Address",
            Self::User => "User",
            Self::Tls => "TLS",
            Self::Ssh => "SSH server",
            Self::SignIn => "Signs in with",
            Self::Results => "Query results",
            Self::Variables => "Environment variables",
        }
    }
}

/// Where a data source's settings lead, as the settings are written: a `${NAME}` stays one, so
/// changing the variable on this machine, which only its user can do, changes nothing here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// Everything but the variables, in [`DestinationPart`]'s order.
    parts: Vec<(DestinationPart, String)>,
    variables: BTreeSet<String>,
}

/// One part of a [`Destination`] that isn't as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationChange {
    pub part: DestinationPart,
    /// `None` for a part that wasn't there.
    pub before: Option<String>,
    /// `None` for a part that no longer is.
    pub now: Option<String>,
}

impl Destination {
    fn of(config: &ConnectionConfig, details: Details) -> Self {
        let engine = config.driver().display_name().to_owned();
        let parts = [
            (DestinationPart::Engine, Some(engine)),
            (DestinationPart::Address, Some(details.address)),
            (DestinationPart::User, details.user),
            (DestinationPart::Tls, details.tls),
            (DestinationPart::Ssh, details.ssh),
            (DestinationPart::SignIn, details.sign_in),
            (DestinationPart::Results, details.results),
        ];
        Self {
            parts: parts
                .into_iter()
                .filter_map(|(part, text)| Some((part, text.filter(|text| !text.is_empty())?)))
                .collect(),
            variables: variables_in(config),
        }
    }

    /// The environment variables whose values the settings use.
    pub fn variables(&self) -> &BTreeSet<String> {
        &self.variables
    }

    /// What differs from `accepted`, or everything when there is nothing to compare with. Empty
    /// when a connection sends nothing to anyone it didn't before: a variable the settings no
    /// longer use isn't a difference.
    pub fn changes_since(&self, accepted: Option<&Self>) -> Vec<DestinationChange> {
        let mut changes = self.changed_parts(accepted);
        changes.extend(self.new_variables(accepted));
        changes
    }

    fn changed_parts(&self, accepted: Option<&Self>) -> Vec<DestinationChange> {
        let mut parts: BTreeSet<DestinationPart> =
            self.parts.iter().map(|(part, _)| *part).collect();
        if let Some(accepted) = accepted {
            parts.extend(accepted.parts.iter().map(|(part, _)| *part));
        }
        parts
            .into_iter()
            .map(|part| DestinationChange {
                part,
                before: accepted.and_then(|accepted| accepted.text(part)),
                now: self.text(part),
            })
            .filter(|change| change.before != change.now)
            .collect()
    }

    fn new_variables(&self, accepted: Option<&Self>) -> Option<DestinationChange> {
        let before = accepted.map(|accepted| &accepted.variables);
        let nothing_new = before.map_or(self.variables.is_empty(), |before| {
            self.variables.is_subset(before)
        });
        (!nothing_new).then(|| DestinationChange {
            part: DestinationPart::Variables,
            before: before.filter(|before| !before.is_empty()).map(listed),
            now: Some(listed(&self.variables)),
        })
    }

    fn text(&self, wanted: DestinationPart) -> Option<String> {
        self.parts
            .iter()
            .find(|(part, _)| *part == wanted)
            .map(|(_, text)| text.clone())
    }
}

fn listed(variables: &BTreeSet<String>) -> String {
    variables
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// What each kind of configuration says about where it leads.
#[derive(Default)]
struct Details {
    address: String,
    user: Option<String>,
    tls: Option<String>,
    ssh: Option<String>,
    sign_in: Option<String>,
    results: Option<String>,
}

impl ConnectionConfig {
    /// Where these settings lead; `None` for a database in a local file or in memory, which
    /// nothing is sent to.
    pub fn destination(&self) -> Option<Destination> {
        let details = match self {
            Self::Sqlite(_) => return None,
            Self::DuckDb(config) => duckdb(config)?,
            Self::Mongo(config) => mongo(config),
            Self::Postgres(config) => server(&config.server),
            Self::Mysql(config) => server(&config.server),
            Self::SqlServer(config) => server(&config.server),
            Self::ClickHouse(config) => server(&config.server),
            Self::Redis(config) => server(&config.server),
            Self::Elasticsearch(config) => server(&config.server),
            Self::Cassandra(config) => server(&config.server),
            Self::Trino(config) => server(&config.server),
            Self::DynamoDb(config) => dynamodb(config),
            Self::Athena(config) => athena(config),
            Self::BigQuery(config) => bigquery(config),
            Self::Snowflake(config) => snowflake(config),
            Self::Databricks(config) => databricks(config),
        };
        Some(Destination::of(self, details))
    }
}

fn server(config: &ServerConfig) -> Details {
    Details {
        address: format!("{}:{}", config.host, config.port),
        user: Some(config.user.clone()),
        tls: Some(tls(&config.tls)),
        ssh: config.ssh.as_ref().map(ssh),
        sign_in: config.cloud_sign_in.as_ref().map(cloud_sign_in),
        results: None,
    }
}

/// With a connection string, the string says where the servers are and `host` only names the
/// data source ([`MongoConfig`]).
fn mongo(config: &MongoConfig) -> Details {
    let details = server(&config.server);
    match &config.connection_string {
        Some(address) => Details {
            address: address.clone(),
            ..details
        },
        None => details,
    }
}

fn tls(mode: &TlsMode) -> String {
    match mode {
        TlsMode::Disable => "disable".to_owned(),
        TlsMode::Prefer => "prefer".to_owned(),
        TlsMode::Require => "require".to_owned(),
        TlsMode::VerifyFull { ca_file: None } => "verify-full".to_owned(),
        TlsMode::VerifyFull {
            ca_file: Some(path),
        } => format!("verify-full, trusting {}", path.display()),
    }
}

fn ssh(config: &SshConfig) -> String {
    match &config.login {
        SshLogin::Agent => format!("{config}, with the SSH agent"),
        SshLogin::Password => format!("{config}, with a password"),
        SshLogin::KeyFile { key_file } => format!("{config}, with the key {}", key_file.display()),
    }
}

fn cloud_sign_in(sign_in: &CloudSignIn) -> String {
    match sign_in {
        CloudSignIn::Aws {
            profile,
            region,
            redshift,
        } => {
            let endpoint = redshift
                .as_ref()
                .map_or("", |redshift| redshift.endpoint.as_str());
            let signed_in = in_region(&aws_profile(profile), region);
            match endpoint {
                "" => signed_in,
                endpoint => format!("{signed_in}, asked for at {endpoint}"),
            }
        }
        CloudSignIn::Google { credentials_file } => google_credentials(credentials_file.as_ref()),
        CloudSignIn::Entra { tool, tenant } => entra(*tool, tenant),
    }
}

fn duckdb(config: &DuckDbConfig) -> Option<Details> {
    match (&config.database, &config.storage) {
        (DuckDbDatabase::MotherDuck { .. }, None) => Some(Details {
            address: "MotherDuck".to_owned(),
            ..Details::default()
        }),
        (_, Some(ObjectStorage::S3(bucket))) => Some(s3(bucket)),
        (_, Some(ObjectStorage::Gcs(bucket))) => Some(gcs(bucket)),
        (_, Some(ObjectStorage::Azure(container))) => Some(azure(container)),
        (DuckDbDatabase::File { .. } | DuckDbDatabase::InMemory, None) => None,
    }
}

fn s3(bucket: &S3Bucket) -> Details {
    Details {
        address: aws_address("Amazon S3", &bucket.endpoint, &bucket.region),
        sign_in: Some(match &bucket.sign_in {
            S3SignIn::Aws => aws_profile(""),
            S3SignIn::Profile { profile } => aws_profile(profile),
            S3SignIn::AccessKey { key_id } => format!("the access key {key_id}"),
            S3SignIn::Anonymous => NO_CREDENTIALS.to_owned(),
        }),
        ..Details::default()
    }
}

fn gcs(bucket: &GcsBucket) -> Details {
    Details {
        address: or_provider(&bucket.endpoint, "Google Cloud Storage"),
        sign_in: Some(google(&bucket.sign_in)),
        ..Details::default()
    }
}

fn azure(container: &AzureContainer) -> Details {
    let account = format!("https://{}.blob.core.windows.net", container.account);
    Details {
        address: or_provider(&container.endpoint, &account),
        sign_in: Some(match &container.sign_in {
            AzureSignIn::Entra { tool, tenant } => entra(*tool, tenant),
            AzureSignIn::Anonymous => NO_CREDENTIALS.to_owned(),
        }),
        ..Details::default()
    }
}

fn dynamodb(config: &DynamoDbConfig) -> Details {
    Details {
        address: aws_address("Amazon DynamoDB", &config.endpoint, &config.region),
        sign_in: Some(aws(config.sign_in, &config.profile)),
        ..Details::default()
    }
}

fn athena(config: &AthenaConfig) -> Details {
    Details {
        address: aws_address("Amazon Athena", &config.endpoint, &config.region),
        sign_in: Some(aws(config.sign_in, &config.profile)),
        results: Some(config.output_location.clone()),
        ..Details::default()
    }
}

fn bigquery(config: &BigQueryConfig) -> Details {
    Details {
        address: or_provider(&config.endpoint, "Google BigQuery"),
        sign_in: Some(google(&config.sign_in)),
        ..Details::default()
    }
}

fn snowflake(config: &SnowflakeConfig) -> Details {
    let address = match config.endpoint.as_str() {
        "" => config.account.clone(),
        endpoint => format!("{endpoint}, for the account {}", config.account),
    };
    Details {
        address,
        user: Some(config.user.clone()),
        sign_in: Some(match &config.sign_in {
            SnowflakeSignIn::KeyPair { private_key_file } => {
                format!("the private key {}", private_key_file.display())
            }
            SnowflakeSignIn::ProgrammaticAccessToken => "a programmatic access token".to_owned(),
            SnowflakeSignIn::OAuth => "an OAuth access token".to_owned(),
        }),
        ..Details::default()
    }
}

fn databricks(config: &DatabricksConfig) -> Details {
    Details {
        address: config.address(),
        sign_in: Some(match &config.sign_in {
            DatabricksSignIn::PersonalAccessToken => "a personal access token".to_owned(),
            DatabricksSignIn::ServicePrincipal { client_id } => {
                format!("the service principal {client_id}")
            }
            DatabricksSignIn::DatabricksCli => "the Databricks CLI's token".to_owned(),
            DatabricksSignIn::AzureCli { tenant } => entra(
                crate::AzureTool::default(),
                tenant.as_deref().unwrap_or_default(),
            ),
        }),
        ..Details::default()
    }
}

const NO_CREDENTIALS: &str = "no credentials";

/// The endpoint the settings name, or else the provider's own address.
fn or_provider(endpoint: &str, provider: &str) -> String {
    match endpoint {
        "" => provider.to_owned(),
        endpoint => endpoint.to_owned(),
    }
}

/// The region is part of AWS's address: it is a label of the host's name.
fn aws_address(service: &str, endpoint: &str, region: &str) -> String {
    match endpoint {
        "" => in_region(service, region),
        endpoint => endpoint.to_owned(),
    }
}

fn in_region(what: &str, region: &str) -> String {
    match region {
        "" => what.to_owned(),
        region => format!("{what}, in {region}"),
    }
}

fn aws(sign_in: AwsSignInKind, profile: &str) -> String {
    match sign_in {
        AwsSignInKind::Profile => aws_profile(profile),
        AwsSignInKind::LocalEmulator => "a local emulator's credentials".to_owned(),
    }
}

fn aws_profile(profile: &str) -> String {
    match profile {
        "" => "AWS's default credentials".to_owned(),
        profile => format!("the AWS profile {profile}"),
    }
}

fn google(sign_in: &GoogleCloudSignIn) -> String {
    match sign_in {
        GoogleCloudSignIn::Google => google_credentials(None),
        GoogleCloudSignIn::CredentialsFile { credentials_file } => {
            google_credentials(Some(credentials_file))
        }
        GoogleCloudSignIn::Anonymous => NO_CREDENTIALS.to_owned(),
    }
}

fn google_credentials(file: Option<&PathBuf>) -> String {
    match file {
        None => "Google's default credentials".to_owned(),
        Some(file) => format!("the Google credentials in {}", file.display()),
    }
}

fn entra(tool: crate::AzureTool, tenant: &str) -> String {
    let token = format!("a Microsoft Entra ID token from the {tool}");
    match tenant {
        "" => token,
        tenant => format!("{token}, of the tenant {tenant}"),
    }
}

/// The variables that resolving `config` asks for.
///
/// Asking [`ConnectionConfig::resolve`] rather than searching the text: a setting that starts
/// taking placeholders is then listed here without anyone having to remember to.
fn variables_in(config: &ConnectionConfig) -> BTreeSet<String> {
    let asked = Asked::default();
    // It fails only on text no connection gets past either, where nothing is sent.
    let _ = config.resolve(&asked);
    asked.0.into_inner()
}

/// Answers every variable, noting which were asked for.
#[derive(Default)]
struct Asked(RefCell<BTreeSet<String>>);

impl Variables for Asked {
    fn var(&self, name: &str) -> Option<String> {
        self.0.borrow_mut().insert(name.to_owned());
        // A number, so a port that is a variable resolves too.
        Some("1".to_owned())
    }

    fn home(&self) -> Option<PathBuf> {
        Some(PathBuf::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MysqlConfig, Port, PostgresConfig, SqliteConfig};

    fn shop() -> ServerConfig {
        ServerConfig {
            host: "db.example.com".to_owned(),
            port: Port::Number(5432),
            database: "shop".to_owned(),
            user: "ada".to_owned(),
            tls: TlsMode::Require,
            ssh: None,
            password_command: None,
            cloud_sign_in: None,
        }
    }

    fn postgres(server: ServerConfig) -> ConnectionConfig {
        ConnectionConfig::Postgres(PostgresConfig {
            server,
            stop_after: None,
        })
    }

    fn changes(before: &ConnectionConfig, now: &ConnectionConfig) -> Vec<DestinationChange> {
        now.destination()
            .unwrap()
            .changes_since(before.destination().as_ref())
    }

    fn change(part: DestinationPart, before: Option<&str>, now: Option<&str>) -> DestinationChange {
        DestinationChange {
            part,
            before: before.map(str::to_owned),
            now: now.map(str::to_owned),
        }
    }

    #[test]
    fn says_which_part_of_a_servers_settings_changed() {
        let jump = SshConfig {
            host: "jump.example.com".to_owned(),
            port: Port::Number(22),
            user: "ops".to_owned(),
            login: SshLogin::Agent,
        };
        let cases = [
            (
                ServerConfig {
                    host: "other.example.com".to_owned(),
                    ..shop()
                },
                change(
                    DestinationPart::Address,
                    Some("db.example.com:5432"),
                    Some("other.example.com:5432"),
                ),
            ),
            (
                ServerConfig {
                    port: Port::Number(6432),
                    ..shop()
                },
                change(
                    DestinationPart::Address,
                    Some("db.example.com:5432"),
                    Some("db.example.com:6432"),
                ),
            ),
            (
                ServerConfig {
                    user: "root".to_owned(),
                    ..shop()
                },
                change(DestinationPart::User, Some("ada"), Some("root")),
            ),
            (
                ServerConfig {
                    tls: TlsMode::Disable,
                    ..shop()
                },
                change(DestinationPart::Tls, Some("require"), Some("disable")),
            ),
            (
                ServerConfig {
                    ssh: Some(jump),
                    ..shop()
                },
                change(
                    DestinationPart::Ssh,
                    None,
                    Some("ops@jump.example.com:22, with the SSH agent"),
                ),
            ),
            (
                ServerConfig {
                    cloud_sign_in: Some(CloudSignIn::Google {
                        credentials_file: None,
                    }),
                    ..shop()
                },
                change(
                    DestinationPart::SignIn,
                    None,
                    Some("Google's default credentials"),
                ),
            ),
        ];
        for (now, expected) in cases {
            assert_eq!(changes(&postgres(shop()), &postgres(now)), [expected]);
        }
    }

    #[test]
    fn a_setting_that_leads_nowhere_else_is_no_change() {
        let elsewhere_in_the_server = ServerConfig {
            database: "archive".to_owned(),
            ..shop()
        };
        assert_eq!(
            changes(&postgres(shop()), &postgres(elsewhere_in_the_server)),
            []
        );
    }

    #[test]
    fn another_engine_is_a_change_even_at_the_same_address() {
        let mysql = ConnectionConfig::Mysql(MysqlConfig { server: shop() });
        assert_eq!(
            changes(&postgres(shop()), &mysql),
            [change(
                DestinationPart::Engine,
                Some("PostgreSQL"),
                Some("MySQL / MariaDB")
            )]
        );
    }

    #[test]
    fn a_variable_counts_wherever_it_is_used_and_only_when_it_is_new() {
        let using = |database: &str| {
            postgres(ServerConfig {
                database: database.to_owned(),
                ..shop()
            })
        };
        assert_eq!(
            changes(&using("shop"), &using("${TOKEN}")),
            [change(DestinationPart::Variables, None, Some("TOKEN"))]
        );
        assert_eq!(
            changes(&using("${SHOP}"), &using("${SHOP}-${TOKEN}")),
            [change(
                DestinationPart::Variables,
                Some("SHOP"),
                Some("SHOP, TOKEN")
            )]
        );
        assert_eq!(changes(&using("${SHOP}"), &using("shop")), []);
        assert_eq!(changes(&using("${SHOP}"), &using("${SHOP}2")), []);
    }

    #[test]
    fn finds_a_variable_in_the_port_too() {
        let config = postgres(ServerConfig {
            port: Port::Placeholder("${PGPORT}".to_owned()),
            user: "${PGUSER}".to_owned(),
            ..shop()
        });
        let destination = config.destination().unwrap();
        assert_eq!(
            destination.variables().iter().collect::<Vec<_>>(),
            ["PGPORT", "PGUSER"]
        );
    }

    #[test]
    fn a_local_file_leads_nowhere() {
        let sqlite = ConnectionConfig::Sqlite(SqliteConfig {
            path: "${HOME}/shop.db".into(),
            read_only: false,
        });
        assert_eq!(sqlite.destination(), None);
        let all: Vec<DestinationPart> = changes(&sqlite, &postgres(shop()))
            .into_iter()
            .map(|change| change.part)
            .collect();
        assert_eq!(
            all,
            [
                DestinationPart::Engine,
                DestinationPart::Address,
                DestinationPart::User,
                DestinationPart::Tls
            ],
            "everything is new after a file"
        );
    }

    #[test]
    fn a_connection_string_is_the_address() {
        let mongo = |address: &str| {
            ConnectionConfig::Mongo(MongoConfig {
                server: shop(),
                auth_database: String::new(),
                connection_string: Some(address.to_owned()),
            })
        };
        assert_eq!(
            changes(&mongo("mongodb://a.example"), &mongo("mongodb://b.example")),
            [change(
                DestinationPart::Address,
                Some("mongodb://a.example"),
                Some("mongodb://b.example")
            )]
        );
    }

    #[test]
    fn a_cloud_services_own_address_is_named_and_another_is_shown() {
        let bigquery = |endpoint: &str| {
            ConnectionConfig::BigQuery(BigQueryConfig {
                sign_in: GoogleCloudSignIn::Google,
                project: "analytics".to_owned(),
                dataset: String::new(),
                location: String::new(),
                other_projects: Vec::new(),
                endpoint: endpoint.to_owned(),
                cost_guard: crate::CostGuard::default(),
            })
        };
        assert_eq!(
            changes(&bigquery(""), &bigquery("https://bq.example")),
            [change(
                DestinationPart::Address,
                Some("Google BigQuery"),
                Some("https://bq.example")
            )]
        );
        let athena = |output_location: &str| {
            ConnectionConfig::Athena(AthenaConfig {
                region: "eu-west-1".to_owned(),
                output_location: output_location.to_owned(),
                ..AthenaConfig::default()
            })
        };
        assert_eq!(
            changes(&athena("s3://mine/"), &athena("s3://theirs/")),
            [change(
                DestinationPart::Results,
                Some("s3://mine/"),
                Some("s3://theirs/")
            )]
        );
    }
}
