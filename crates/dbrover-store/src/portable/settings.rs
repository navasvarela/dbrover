//! A project's and a data source's settings in words, for the import preview to compare and
//! list.
//!
//! The preview is where someone sees what a file from elsewhere would set: the host a password
//! goes to, the program that is run for it, what an assistant may do. So it leaves nothing out,
//! and each type is taken apart here without `..`: a setting added to one doesn't compile until
//! it is worded.

use std::fmt::Display;

use dbrover_core::{
    AthenaConfig, AwsSignInKind, AzureContainer, AzureSignIn, BigQueryConfig, CassandraConfig,
    ClickHouseConfig, CloudSignIn, ConnectionConfig, CostGuard, DataSource, DatabricksConfig,
    DatabricksSignIn, DdlRules, DuckDbConfig, DuckDbDatabase, DynamoDbConfig, ElasticsearchAuth,
    ElasticsearchConfig, GcsBucket, GoogleCloudSignIn, MongoConfig, MysqlConfig, ObjectStorage,
    PasswordCommand, PostgresConfig, RedisConfig, RedshiftRoute, RedshiftSignIn, RedshiftTarget,
    RedshiftUser, S3Bucket, S3SignIn, ScanGuard, ServerConfig, SnowflakeConfig, SnowflakeSignIn,
    SqlServerConfig, SqliteConfig, SshConfig, SshLogin, TlsMode, TrinoConfig,
};

use crate::projects::{McpOverrides, Project, SchemaScope};

/// One setting, as the preview shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedSetting {
    pub name: &'static str,
    pub value: String,
    /// Whether the file sets it: `value` is otherwise what leaving it out means.
    pub is_set: bool,
}

/// Every setting of a project or a data source, in the order the preview shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Settings(Vec<ImportedSetting>);

impl Settings {
    pub(super) fn into_vec(self) -> Vec<ImportedSetting> {
        self.0
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &'static str> {
        self.0.iter().map(|setting| setting.name)
    }

    pub(super) fn value(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|setting| setting.name == name)
            .map(|setting| setting.value.as_str())
    }

    fn push(&mut self, name: &'static str, value: &str, is_set: bool) {
        self.0.push(ImportedSetting {
            name,
            value: on_one_line(value),
            is_set,
        });
    }

    fn set(&mut self, name: &'static str, value: impl Display) {
        self.push(name, &value.to_string(), true);
    }

    /// A setting that may be left out, which then means `otherwise`.
    fn optional(&mut self, name: &'static str, value: Option<impl Display>, otherwise: &str) {
        match value {
            Some(value) => self.set(name, value),
            None => self.push(name, otherwise, false),
        }
    }

    /// A text that is left out by being empty.
    fn text(&mut self, name: &'static str, value: &str, otherwise: &str) {
        self.optional(name, (!value.is_empty()).then_some(value), otherwise);
    }

    /// A setting that is worth saying only when it is on.
    fn switch(&mut self, name: &'static str, is_on: bool) {
        self.push(name, yes_no(is_on), is_on);
    }
}

/// `text` with its line breaks and other invisible characters written as escapes, so a name or a
/// host in the file can't draw what looks like another line of the preview, or run backwards.
pub fn on_one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() || changes_direction_or_line(character) {
            line.extend(character.escape_unicode());
        } else {
            line.push(character);
        }
    }
    line
}

/// Unicode's line and paragraph separators, and its marks for text that runs the other way.
fn changes_direction_or_line(character: char) -> bool {
    matches!(
        character,
        '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

pub(super) fn of_project(project: &Project) -> Settings {
    const DEFAULT: &str = "default";
    let Project {
        id: _,
        name,
        // A project here keeps its slug, which the preview says when the two differ.
        slug: _,
        mcp_enabled,
        mcp:
            McpOverrides {
                read,
                write,
                schema,
                admin,
                reports,
                activity,
                max_rows,
                statement_timeout,
                schemas,
            },
    } = project;
    let mut settings = Settings::default();
    settings.set("Name", name);
    settings.switch("Served to MCP clients", *mcp_enabled);
    for (name, allowed) in [
        ("MCP reading", read),
        ("MCP writing", write),
        ("MCP schema changes", schema),
        ("MCP administration", admin),
        ("MCP running reports", reports),
        ("MCP server activity", activity),
    ] {
        settings.optional(name, allowed.map(yes_no), DEFAULT);
    }
    let schemas = schemas.as_ref().map(|scope| match scope {
        SchemaScope::All => "all".to_owned(),
        SchemaScope::Only(schemas) => schemas.join(", "),
    });
    settings.optional("MCP schemas", schemas, DEFAULT);
    settings.optional("MCP row limit", *max_rows, DEFAULT);
    settings.optional("MCP statement timeout", *statement_timeout, DEFAULT);
    settings
}

/// `project` is the name of the data source's project, if it is in one.
pub(super) fn of_data_source(data_source: &DataSource, project: Option<&str>) -> Settings {
    let DataSource {
        id: _,
        name,
        color,
        safety,
        project: _,
        mcp_login,
        ddl,
        config,
    } = data_source;
    let mut settings = Settings::default();
    settings.set("Name", name);
    settings.optional("Colour", color.map(|color| color.display_name()), "none");
    settings.set("Safety", safety.display_name());
    settings.optional("Project", project, "No project");
    let mcp_user = mcp_login.as_ref().map(|login| &login.user);
    settings.optional("MCP login", mcp_user, "none");
    settings.set("Driver", config.driver().display_name());
    connection(config, &mut settings);
    ddl_rules(ddl, &mut settings);
    settings
}

fn ddl_rules(rules: &DdlRules, settings: &mut Settings) {
    let DdlRules {
        leave_out,
        keep,
        leave_out_kinds,
    } = rules;
    let kinds: Vec<&str> = leave_out_kinds.iter().map(|kind| kind.label()).collect();
    for (name, rules) in [
        ("Columns left out of DDL", leave_out.join(", ")),
        ("Kinds left out of DDL", kinds.join(", ")),
        ("Columns kept in DDL", keep.join(", ")),
    ] {
        settings.text(name, &rules, "none");
    }
}

fn connection(config: &ConnectionConfig, settings: &mut Settings) {
    match config {
        ConnectionConfig::Postgres(config) => postgres(config, settings),
        ConnectionConfig::Mysql(MysqlConfig { server: at })
        | ConnectionConfig::SqlServer(SqlServerConfig { server: at }) => server(at, settings),
        ConnectionConfig::ClickHouse(config) => clickhouse(config, settings),
        ConnectionConfig::Redis(config) => redis(config, settings),
        ConnectionConfig::Elasticsearch(config) => elasticsearch(config, settings),
        ConnectionConfig::Trino(config) => trino(config, settings),
        ConnectionConfig::Cassandra(config) => cassandra(config, settings),
        ConnectionConfig::Mongo(config) => mongo(config, settings),
        ConnectionConfig::DynamoDb(config) => dynamodb(config, settings),
        ConnectionConfig::Athena(config) => athena(config, settings),
        ConnectionConfig::BigQuery(config) => bigquery(config, settings),
        ConnectionConfig::Snowflake(config) => snowflake(config, settings),
        ConnectionConfig::Databricks(config) => databricks(config, settings),
        ConnectionConfig::Sqlite(SqliteConfig { path, read_only }) => {
            settings.set("File", path.display());
            settings.switch("Read-only", *read_only);
        }
        ConnectionConfig::DuckDb(config) => duckdb(config, settings),
    }
}

fn server(server: &ServerConfig, settings: &mut Settings) {
    let ServerConfig {
        host,
        port,
        database,
        user,
        tls,
        ssh,
        password_command,
        cloud_sign_in,
    } = server;
    settings.set("Host", host);
    settings.set("Port", port);
    settings.text("Database", database, "none");
    settings.text("User", user, "none");
    if let TlsMode::VerifyFull {
        ca_file: Some(ca_file),
    } = tls
    {
        settings.set("CA file", ca_file.display());
    }
    let tls = match tls {
        TlsMode::Disable => "disable",
        TlsMode::Prefer => "prefer",
        TlsMode::Require => "require",
        TlsMode::VerifyFull { ca_file: _ } => "verify-full",
    };
    settings.set("TLS", tls);
    password(password_command.as_ref(), settings);
    let token = cloud_sign_in.as_ref().map(cloud_token);
    settings.optional("Cloud sign-in", token, "none");
    ssh_tunnel(ssh.as_ref(), settings);
}

fn password(command: Option<&PasswordCommand>, settings: &mut Settings) {
    // As a list, so an argument with a space in it reads as one.
    let command = command.map(|command| format!("from {:?}", command.source()));
    settings.optional("Password", command, "from the keychain");
}

fn ssh_tunnel(ssh: Option<&SshConfig>, settings: &mut Settings) {
    let Some(ssh) = ssh else {
        settings.push("SSH", "none", false);
        return;
    };
    // `user@host:port`.
    settings.set("SSH", ssh);
    let login = match &ssh.login {
        SshLogin::Agent => "agent".to_owned(),
        SshLogin::KeyFile { key_file } => format!("key file {}", key_file.display()),
        SshLogin::Password => "password".to_owned(),
    };
    settings.set("SSH login", login);
}

/// `AWS IAM, profile staging, region eu-west-1`: whose token is the password.
fn cloud_token(sign_in: &CloudSignIn) -> String {
    let mut parts = vec![sign_in.provider().to_string()];
    let mut part = |name: &str, value: &str| {
        if !value.is_empty() {
            parts.push(format!("{name} {value}"));
        }
    };
    match sign_in {
        CloudSignIn::Aws {
            profile,
            region,
            redshift,
        } => {
            part("profile", profile);
            part("region", region);
            if let Some(redshift) = redshift {
                parts.extend(redshift_sign_in(redshift));
            }
        }
        CloudSignIn::Google { credentials_file } => {
            if let Some(file) = credentials_file {
                part("credentials file", &file.display().to_string());
            }
        }
        CloudSignIn::Entra { tool, tenant } => {
            part("through", &tool.to_string());
            part("tenant", tenant);
        }
    }
    parts.join(", ")
}

fn redshift_sign_in(sign_in: &RedshiftSignIn) -> Vec<String> {
    let RedshiftSignIn {
        target,
        user,
        endpoint,
        credentials,
        through,
    } = sign_in;
    let mut parts = Vec::new();
    match target {
        Some(RedshiftTarget::Cluster(cluster)) => parts.push(format!("cluster {cluster}")),
        Some(RedshiftTarget::Workgroup(workgroup)) => {
            parts.push(format!("workgroup {workgroup}"));
        }
        None => {}
    }
    if let RedshiftUser::DatabaseUser { create, groups } = user {
        parts.push("as the database user".to_owned());
        if *create {
            parts.push("created if missing".to_owned());
        }
        if !groups.is_empty() {
            parts.push(format!("in the groups {}", groups.join(", ")));
        }
    }
    if !endpoint.is_empty() {
        parts.push(format!("Redshift's API at {endpoint}"));
    }
    if *credentials == AwsSignInKind::LocalEmulator {
        parts.push("made-up keys".to_owned());
    }
    if *through == RedshiftRoute::DataApi {
        parts.push("through the Data API".to_owned());
    }
    parts
}

fn postgres(config: &PostgresConfig, settings: &mut Settings) {
    let PostgresConfig {
        server: at,
        stop_after,
    } = config;
    server(at, settings);
    settings.optional("Stops a statement after", *stop_after, "no limit");
}

fn clickhouse(config: &ClickHouseConfig, settings: &mut Settings) {
    let ClickHouseConfig {
        server: at,
        read_only,
    } = config;
    server(at, settings);
    settings.switch("Read-only", *read_only);
}

fn redis(config: &RedisConfig, settings: &mut Settings) {
    let RedisConfig {
        server: at,
        separator,
    } = config;
    server(at, settings);
    let grouping = if separator.is_empty() {
        "nothing"
    } else {
        separator
    };
    let is_set = separator != RedisConfig::DEFAULT_SEPARATOR;
    settings.push("Groups keys by", grouping, is_set);
}

fn elasticsearch(config: &ElasticsearchConfig, settings: &mut Settings) {
    let ElasticsearchConfig { server: at, auth } = config;
    server(at, settings);
    let api_key = (*auth == ElasticsearchAuth::ApiKey).then_some("an API key");
    settings.optional("Signs in with", api_key, "a password");
}

fn trino(config: &TrinoConfig, settings: &mut Settings) {
    let TrinoConfig {
        server: at,
        schema,
        protocol,
    } = config;
    server(at, settings);
    settings.text("Schema", schema, "none");
    settings.set("Protocol", protocol.product());
}

fn cassandra(config: &CassandraConfig, settings: &mut Settings) {
    let CassandraConfig {
        server: at,
        local_datacenter,
        statement_timeout,
    } = config;
    server(at, settings);
    settings.text("Local datacenter", local_datacenter, "none");
    let timeout = statement_timeout.map(|seconds| format!("{seconds} s"));
    settings.optional("Statement timeout", timeout, "the server's");
}

fn mongo(config: &MongoConfig, settings: &mut Settings) {
    let MongoConfig {
        server: at,
        auth_database,
        connection_string,
    } = config;
    server(at, settings);
    settings.text("Authentication database", auth_database, "not set");
    settings.optional("Connection string", connection_string.as_ref(), "none");
}

/// An AWS service's sign-in, as DynamoDB's and Athena's settings hold it.
struct AwsSettings<'a> {
    sign_in: AwsSignInKind,
    profile: &'a str,
    region: &'a str,
    endpoint: &'a str,
}

fn aws(aws: &AwsSettings<'_>, settings: &mut Settings) {
    const SIGNS_IN: &str = "Signs in as";
    match aws.sign_in {
        AwsSignInKind::Profile => settings.text(SIGNS_IN, aws.profile, "AWS's default chain"),
        AwsSignInKind::LocalEmulator => settings.set(SIGNS_IN, "a local emulator"),
    }
    settings.text("Region", aws.region, "the profile's");
    settings.text("Endpoint", aws.endpoint, "AWS's own");
}

fn dynamodb(config: &DynamoDbConfig, settings: &mut Settings) {
    let DynamoDbConfig {
        sign_in,
        profile,
        region,
        endpoint,
        cost_guard: guard,
    } = config;
    let sign_in = AwsSettings {
        sign_in: *sign_in,
        profile,
        region,
        endpoint,
    };
    aws(&sign_in, settings);
    cost_guard(guard, ScanGuard::AskBeforeScans, settings);
}

fn athena(config: &AthenaConfig, settings: &mut Settings) {
    let AthenaConfig {
        sign_in,
        profile,
        region,
        workgroup,
        catalog,
        database,
        output_location,
        endpoint,
        cost_guard: guard,
    } = config;
    let sign_in = AwsSettings {
        sign_in: *sign_in,
        profile,
        region,
        endpoint,
    };
    aws(&sign_in, settings);
    settings.set("Workgroup", workgroup);
    settings.set("Catalog", catalog);
    settings.set("Database", database);
    settings.text("Output location", output_location, "the workgroup's");
    cost_guard(guard, ScanGuard::AskBeforeScans, settings);
}

fn google_sign_in(sign_in: &GoogleCloudSignIn, settings: &mut Settings) {
    let given = match sign_in {
        GoogleCloudSignIn::Google => None,
        GoogleCloudSignIn::CredentialsFile { credentials_file } => {
            Some(format!("credentials file {}", credentials_file.display()))
        }
        GoogleCloudSignIn::Anonymous => Some("no one (an emulator)".to_owned()),
    };
    settings.optional("Signs in as", given, "Application Default Credentials");
}

fn bigquery(config: &BigQueryConfig, settings: &mut Settings) {
    let BigQueryConfig {
        sign_in,
        project,
        dataset,
        location,
        other_projects,
        endpoint,
        cost_guard: guard,
    } = config;
    google_sign_in(sign_in, settings);
    settings.set("Google Cloud project", project);
    settings.text("Dataset", dataset, "none");
    settings.text("Location", location, "BigQuery's choice");
    settings.text("Other projects", &other_projects.join(", "), "none");
    settings.text("Endpoint", endpoint, "Google's own");
    cost_guard(guard, ScanGuard::AskBeforeScans, settings);
}

fn snowflake(config: &SnowflakeConfig, settings: &mut Settings) {
    const USERS_DEFAULT: &str = "the user's default";
    let SnowflakeConfig {
        account,
        user,
        sign_in,
        password_command,
        warehouse,
        role,
        database,
        schema,
        endpoint,
        storage_integration,
        cost_guard: guard,
    } = config;
    settings.set("Account", account);
    settings.set("User", user);
    let signs_in = match sign_in {
        SnowflakeSignIn::KeyPair { private_key_file } => {
            format!("key pair {}", private_key_file.display())
        }
        SnowflakeSignIn::ProgrammaticAccessToken => "a programmatic access token".to_owned(),
        SnowflakeSignIn::OAuth => "an OAuth token".to_owned(),
    };
    settings.set("Signs in with", signs_in);
    password(password_command.as_ref(), settings);
    settings.text("Warehouse", warehouse, USERS_DEFAULT);
    settings.text("Role", role, USERS_DEFAULT);
    settings.text("Database", database, USERS_DEFAULT);
    settings.text("Schema", schema, USERS_DEFAULT);
    settings.text("Endpoint", endpoint, "Snowflake's own");
    settings.text("Storage integration", storage_integration, "none");
    cost_guard(guard, ScanGuard::AskBeforeScans, settings);
}

fn databricks(config: &DatabricksConfig, settings: &mut Settings) {
    const WORKSPACES_DEFAULT: &str = "the workspace's default";
    let DatabricksConfig {
        host,
        sign_in,
        password_command,
        warehouse,
        catalog,
        schema,
        cost_guard: guard,
    } = config;
    settings.set("Host", host);
    let signs_in = match sign_in {
        DatabricksSignIn::PersonalAccessToken => "a personal access token".to_owned(),
        DatabricksSignIn::ServicePrincipal { client_id } => {
            format!("service principal {client_id}")
        }
        DatabricksSignIn::DatabricksCli => "the Databricks CLI".to_owned(),
        DatabricksSignIn::AzureCli { tenant } => match tenant {
            Some(tenant) => format!("the Azure CLI, tenant {tenant}"),
            None => "the Azure CLI".to_owned(),
        },
    };
    settings.set("Signs in with", signs_in);
    password(password_command.as_ref(), settings);
    settings.set("SQL warehouse", warehouse);
    settings.text("Catalog", catalog, WORKSPACES_DEFAULT);
    settings.text("Schema", schema, WORKSPACES_DEFAULT);
    cost_guard(guard, ScanGuard::AskBeforeScans, settings);
}

fn duckdb(config: &DuckDbConfig, settings: &mut Settings) {
    let DuckDbConfig {
        database,
        storage,
        cost_guard: guard,
    } = config;
    match database {
        DuckDbDatabase::File { path, read_only } => {
            settings.set("File", path.display());
            settings.switch("Read-only", *read_only);
        }
        DuckDbDatabase::InMemory => settings.set("File", "in memory"),
        DuckDbDatabase::MotherDuck { name } => {
            settings.set("Database", DuckDbDatabase::motherduck_path(name));
        }
    }
    // Its address, with the endpoint or the account it is at.
    settings.optional("Bucket", storage.as_ref(), "none");
    if let Some(storage) = storage {
        bucket_sign_in(storage, settings);
    }
    // A database on this computer costs nothing to read, so it starts with the guard off.
    cost_guard(guard, ScanGuard::Off, settings);
}

fn bucket_sign_in(storage: &ObjectStorage, settings: &mut Settings) {
    const SIGNS_IN: &str = "Signs in as";
    match storage {
        ObjectStorage::S3(S3Bucket {
            bucket: _,
            region,
            endpoint: _,
            sign_in,
        }) => {
            let given = match sign_in {
                S3SignIn::Aws => None,
                S3SignIn::Profile { profile } => Some(format!("AWS profile {profile}")),
                S3SignIn::AccessKey { key_id } => Some(format!("access key {key_id}")),
                S3SignIn::Anonymous => Some("no one (a public bucket)".to_owned()),
            };
            settings.optional(SIGNS_IN, given, "AWS's default chain");
            settings.text("Region", region, "the profile's");
        }
        ObjectStorage::Gcs(GcsBucket {
            bucket: _,
            endpoint: _,
            sign_in,
        }) => google_sign_in(sign_in, settings),
        ObjectStorage::Azure(AzureContainer {
            account,
            container: _,
            endpoint: _,
            sign_in,
        }) => {
            settings.set("Storage account", account);
            let signs_in = match sign_in {
                AzureSignIn::Entra { tool, tenant } if tenant.is_empty() => tool.to_string(),
                AzureSignIn::Entra { tool, tenant } => format!("{tool}, tenant {tenant}"),
                AzureSignIn::Anonymous => "no one (a public container)".to_owned(),
            };
            settings.set(SIGNS_IN, signs_in);
        }
    }
}

/// `usual` is how a data source of this engine guards whole tables unless told otherwise.
fn cost_guard(guard: &CostGuard, usual: ScanGuard, settings: &mut Settings) {
    let CostGuard {
        whole_table,
        ask_above_bytes,
        stop_after,
    } = guard;
    settings.push(
        "Asks before reading a whole table",
        yes_no(*whole_table == ScanGuard::AskBeforeScans),
        *whole_table != usual,
    );
    settings.optional("Asks before scanning more than", *ask_above_bytes, "any");
    settings.optional("Stops a statement after", *stop_after, "no limit");
}
