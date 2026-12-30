//! The modal dialog for creating or editing a data source, with "Test connection".

use std::path::Path;

use dbrover_core::{
    AthenaConfig, AwsSignInKind, AzureTool, CloudProvider, DataSource, DataSourceId, DriverKind,
    DuckDbConfig, ElasticsearchAuth, ManagedService, MongoConfig, ProjectId, RedshiftEndpoint,
    RedshiftRoute, RedshiftTarget, SafetyLevel, ScanGuard, ServerInfo, SourceColor,
    StorageProvider, TrinoProtocol, expand, expand_path, has_placeholder,
};
use dbrover_engine::read_only::{self, Guard};
use dbrover_engine::{DatabaseFile, Event, PasswordUpdate, ProcessEnvironment};
use egui::{
    Button, Color32, Grid, Id, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo,
    WidgetType, vec2,
};

use crate::data_source_form::{
    ATHENA_LIMIT_LABEL, AthenaFields, BIGQUERY_LIMIT_LABEL, BigQueryFields, BigQuerySignIn,
    BucketFields, BucketSignIn, CassandraFields, CloudFields, DATABRICKS_LIMIT_LABEL,
    DataSourceForm, DatabaseField, DatabricksFields, DatabricksSignInChoice, DriverFields,
    DuckDbFields, DuckDbLocation, DynamoDbFields, ElasticsearchFields, FormError, LAKE_LIMIT_LABEL,
    McpLoginFields, McpPasswordChange, MongoFields, MongoTarget, PostgresFields,
    REDSHIFT_LIMIT_LABEL, RedshiftFields, RedshiftSignInAs, RedshiftTargetKind,
    SNOWFLAKE_LIMIT_LABEL, ServerFields, SnowflakeFields, SnowflakeSignInChoice, SshFields,
    SshLoginChoice, TlsChoice, TrinoFields,
};
use crate::dialog::{self, DialogSize};
use crate::file_picker::{self, FileEngine};
use crate::form;
use crate::icons;
use crate::theme::Palette;
use crate::widgets;

const FIELD_WIDTH: f32 = 280.0;
/// The window height the dialog keeps for everything but its fields: the header, status line
/// and footer take about 140 points and the margins 32, and the rest keeps the dialog clear of
/// the window's edges. Less, and a short window pushes the footer off screen.
const DIALOG_CHROME_HEIGHT: f32 = 240.0;
const SWATCH_RADIUS: f32 = 8.0;

pub enum DialogAction {
    Test {
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
    },
    Save {
        data_source: DataSource,
        password: PasswordUpdate,
        ssh_secret: PasswordUpdate,
        mcp_password: McpPasswordChange,
    },
    /// Create an empty database file at the path chosen in the Save dialog.
    CreateDatabaseFile(DatabaseFile),
    Close,
}

pub struct DataSourceDialog {
    id: DataSourceId,
    is_new: bool,
    form: DataSourceForm,
    /// The safety level in `data_sources.toml`, when it was made looser than the one the form
    /// starts from other than in this dialog.
    looser_safety: Option<SafetyLevel>,
    status: Status,
}

enum Status {
    Editing,
    Invalid(FormError),
    Testing,
    Tested(Result<ServerInfo, String>),
    Saving,
    SaveFailed(String),
    Creating,
    Created(Result<(), String>),
}

impl DataSourceDialog {
    /// `project` is the project the data source is saved into: the one whose header asked for
    /// it (D9), and `None` from the toolbar's `+` and the Welcome tab.
    pub fn create(driver: DriverKind, project: Option<ProjectId>) -> Self {
        Self {
            id: DataSourceId::generate(),
            is_new: true,
            form: DataSourceForm {
                project,
                ..DataSourceForm::new(driver)
            },
            looser_safety: None,
            status: Status::Editing,
        }
    }

    /// A new data source of a managed service (C1f), its preset filled in.
    pub fn create_for_service(service: ManagedService, project: Option<ProjectId>) -> Self {
        Self {
            form: DataSourceForm {
                project,
                ..DataSourceForm::for_service(service)
            },
            ..Self::create(service.driver(), project)
        }
    }

    pub fn edit(data_source: &DataSource, looser_safety: Option<SafetyLevel>) -> Self {
        Self {
            id: data_source.id,
            is_new: false,
            form: DataSourceForm::from_data_source(data_source),
            looser_safety,
            status: Status::Editing,
        }
    }

    /// Updates the dialog from an engine event. Returns `true` once its data source has been
    /// saved, meaning the dialog is done.
    pub fn apply(&mut self, event: &Event) -> bool {
        match event {
            Event::ConnectionTested { id, result } if *id == self.id => {
                self.status = Status::Tested(result.clone());
                false
            }
            Event::DataSourceSaveFailed { id, error } if *id == self.id => {
                self.status = Status::SaveFailed(error.clone());
                false
            }
            Event::DataSourceSaved(data_source) => data_source.id == self.id,
            Event::DatabaseFileCreated { file, result } if self.is_creating(file) => {
                self.status = Status::Created(result.clone());
                false
            }
            _ => false,
        }
    }

    /// Whether `file` is the database this dialog's File field names.
    fn is_creating(&self, file: &DatabaseFile) -> bool {
        let path = match (&self.form.fields, file) {
            (DriverFields::Sqlite(fields), DatabaseFile::Sqlite(_)) => &fields.path,
            (
                DriverFields::DuckDb(DuckDbFields {
                    location: DuckDbLocation::File,
                    path,
                    ..
                }),
                DatabaseFile::DuckDb(_),
            ) => path,
            _ => return false,
        };
        Path::new(path.trim()) == file.path()
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<DialogAction> {
        let id = Id::new("data_source_dialog");
        let modal = dialog::modal(ctx, id, DialogSize::Wide).show(ctx, |ui| self.contents(ui));
        if modal.should_close() {
            return Some(DialogAction::Close);
        }
        modal.inner
    }

    fn contents(&mut self, ui: &mut Ui) -> Option<DialogAction> {
        let palette = &Palette::for_visuals(ui.visuals());
        let title = self.title();
        form::Header::with_image(icons::driver_logo(self.form.driver(), palette), &title).show(ui);
        // Scrolled when the window is too short for every card, so the footer stays on screen.
        let fields_height = ui.ctx().content_rect().height() - DIALOG_CHROME_HEIGHT;
        let new_database = ScrollArea::vertical()
            .max_height(fields_height)
            .show(ui, |ui| self.fields(ui))
            .inner;
        ui.add_space(ui.spacing().item_spacing.y);
        self.status_line(ui);
        let action = self.buttons(ui);
        match new_database {
            Some(file) => {
                self.status = Status::Creating;
                Some(DialogAction::CreateDatabaseFile(file))
            }
            None => action,
        }
    }

    fn title(&self) -> String {
        let driver = self.form.driver().display_name();
        if self.is_new {
            format!("New {driver} data source")
        } else {
            format!("Edit {driver} data source")
        }
    }

    /// Draws the form. Returns a database file if the user chose to create one.
    /// The form's rows in one card, so its fields stand out from the dialog behind them.
    /// Returns a database file to create, if the file row asked for one.
    fn fields(&mut self, ui: &mut Ui) -> Option<DatabaseFile> {
        card_grid(ui, "data_source_fields", |ui| {
            text_row(ui, "Name", &mut self.form.name, "optional");
            ui.label("Colour");
            color_picker(ui, &mut self.form.color);
            ui.end_row();
            safety_rows(ui, &mut self.form);
            if let Some(looser) = self.looser_safety {
                looser_safety_row(ui, self.form.safety, looser);
            }
            service_rows(ui, &mut self.form);
            let created = self.connection_rows(ui);
            // Only where `dbrover mcp` can serve the engine; elsewhere it would never be used.
            let driver = self.form.driver();
            if signs_in_to_redshift_with_aws(&self.form.fields) {
                redshift_mcp_profile_row(ui, &mut self.form.mcp_login);
                return created;
            }
            match read_only::guard(driver, self.form.storage()) {
                Guard::Session(_) => {
                    mcp_login_rows(ui, &mut self.form.mcp_login, McpLabels::of(driver), false);
                }
                Guard::Login if !driver.mcp_login_has_password() => {
                    mcp_profile_row(ui, &mut self.form.mcp_login, driver);
                }
                Guard::Login => {
                    mcp_login_rows(ui, &mut self.form.mcp_login, McpLabels::of(driver), true);
                }
                Guard::CheckOnly => {}
            }
            created
        })
    }

    /// Where the data source is and whom to connect as, by engine.
    fn connection_rows(&mut self, ui: &mut Ui) -> Option<DatabaseFile> {
        let password_hint = if self.is_new { "none" } else { "unchanged" };
        let server = match &mut self.form.fields {
            DriverFields::Postgres(fields) => Some(&mut fields.server),
            DriverFields::Mysql(fields) => Some(&mut fields.server),
            DriverFields::SqlServer(fields) => Some(&mut fields.server),
            DriverFields::ClickHouse(fields) => Some(&mut fields.server),
            DriverFields::Redis(fields) => Some(&mut fields.server),
            DriverFields::Cassandra(fields) => Some(&mut fields.server),
            DriverFields::Trino(fields) => Some(&mut fields.server),
            DriverFields::Mongo(fields) => {
                mongo_rows(ui, fields, password_hint);
                None
            }
            DriverFields::Elasticsearch(fields) => {
                elasticsearch_rows(ui, fields, password_hint);
                None
            }
            DriverFields::DynamoDb(fields) => {
                dynamodb_rows(ui, fields);
                None
            }
            DriverFields::Athena(fields) => {
                athena_rows(ui, fields);
                None
            }
            DriverFields::BigQuery(fields) => {
                bigquery_rows(ui, fields);
                None
            }
            DriverFields::Snowflake(fields) => {
                snowflake_rows(ui, fields);
                None
            }
            DriverFields::Databricks(fields) => {
                databricks_rows(ui, fields);
                None
            }
            DriverFields::Sqlite(fields) => {
                return file_rows(
                    ui,
                    FileEngine::Sqlite,
                    &mut fields.path,
                    &mut fields.read_only,
                );
            }
            DriverFields::DuckDb(fields) => return duckdb_rows(ui, fields, password_hint),
        };
        if let Some(server) = server {
            server_rows(ui, server, password_hint);
        }
        if let DriverFields::Postgres(fields) = &mut self.form.fields
            && fields.server.is_redshift()
        {
            redshift_limit_row(ui, fields);
        }
        if let DriverFields::Redis(fields) = &mut self.form.fields {
            text_row(ui, "Key separator", &mut fields.separator, "none");
        }
        if let DriverFields::Cassandra(fields) = &mut self.form.fields {
            cassandra_rows(ui, fields);
        }
        if let DriverFields::Trino(fields) = &mut self.form.fields {
            trino_rows(ui, fields);
        }
        None
    }

    fn status_line(&self, ui: &mut Ui) {
        let palette = &Palette::for_visuals(ui.visuals());
        let error_color = palette.error;
        match &self.status {
            Status::Editing => {}
            Status::Invalid(error) => {
                ui.colored_label(error_color, error.to_string());
            }
            Status::Testing => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Testing connection…");
                });
            }
            Status::Tested(Ok(server)) => {
                widgets::status(
                    ui,
                    icons::CHECK_CIRCLE,
                    palette.success,
                    &format!("Connected to {server}."),
                );
            }
            Status::Tested(Err(error)) => {
                ui.colored_label(error_color, error);
            }
            Status::Saving => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Saving…");
                });
            }
            Status::SaveFailed(error) => {
                ui.colored_label(error_color, format!("Could not save: {error}"));
            }
            Status::Creating => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Creating the database file…");
                });
            }
            Status::Created(Ok(())) => {
                widgets::status(
                    ui,
                    icons::CHECK_CIRCLE,
                    palette.success,
                    "Created an empty database. Save to keep this data source.",
                );
            }
            Status::Created(Err(error)) => {
                ui.colored_label(error_color, format!("Could not create the file: {error}"));
            }
        }
    }

    fn buttons(&mut self, ui: &mut Ui) -> Option<DialogAction> {
        let testing = matches!(self.status, Status::Testing);
        let saving = matches!(self.status, Status::Saving);
        let (test, (save, cancel)) = form::footer_with_leading(
            ui,
            |ui| {
                let test = Button::new("Test connection");
                ui.add_enabled(!testing && !saving, test).clicked()
            },
            |ui| {
                let save = form::primary_button(ui, "Save", !saving).clicked();
                (save, ui.button("Cancel").clicked())
            },
        );

        if cancel {
            Some(DialogAction::Close)
        } else if test {
            let ssh_secret = self.form.ssh_secret_update();
            self.submit(Status::Testing)
                .map(|(data_source, password)| DialogAction::Test {
                    data_source,
                    password,
                    ssh_secret,
                })
        } else if save {
            let mcp_password = self.form.mcp_password_change();
            let ssh_secret = self.form.ssh_secret_update();
            self.submit(Status::Saving)
                .map(|(data_source, password)| DialogAction::Save {
                    data_source,
                    password,
                    ssh_secret,
                    mcp_password,
                })
        } else {
            None
        }
    }

    /// Validates the form and, if it is valid, moves to `next` and returns what to send.
    fn submit(&mut self, next: Status) -> Option<(DataSource, PasswordUpdate)> {
        match self.form.to_data_source(self.id) {
            Ok(data_source) => {
                self.status = next;
                Some((data_source, self.form.password_update()))
            }
            Err(error) => {
                self.status = Status::Invalid(error);
                None
            }
        }
    }
}

/// What the form calls a server that is none of the managed services.
const NO_SERVICE: &str = "Self-hosted or other";

/// The managed service the data source is on (C1f): the one its host names, or the one chosen
/// from its cloud's submenu of **New data source**. Choosing another fills in its port, TLS mode and
/// sign-in. Then what DbRover can't fill in for it, in a line of its own.
///
/// Only for a data source on a service: a plain server's dialog keeps its height, which a
/// 900-point window only just holds for PostgreSQL.
fn service_rows(ui: &mut Ui, form: &mut DataSourceForm) {
    let Some(current) = form.service() else {
        return;
    };
    let current = Some(current);
    let label = ui.label("Service");
    let mut chosen = current;
    egui::ComboBox::from_id_salt("data_source_service")
        .selected_text(current.map_or(NO_SERVICE, ManagedService::display_name))
        .width(FIELD_WIDTH)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, NO_SERVICE);
            for service in form.services() {
                ui.selectable_value(&mut chosen, Some(service), service.display_name());
            }
        })
        .response
        .labelled_by(label.id);
    ui.end_row();
    if chosen != current {
        match chosen {
            Some(service) => form.apply_service(service),
            None => form.forget_service(),
        }
    }
    if let Some(note) = form.service().map(service_note) {
        let palette = &Palette::for_visuals(ui.visuals());
        ui.label("");
        ui.add(
            egui::Label::new(RichText::new(note).small().color(palette.text_weak))
                .wrap_mode(egui::TextWrapMode::Wrap),
        );
        ui.end_row();
    }
}

/// What a service expects that its preset can't fill in, shown under the Service row.
fn service_note(service: ManagedService) -> &'static str {
    match service {
        ManagedService::RdsPostgres | ManagedService::RdsMysql => {
            "verify-full needs Amazon RDS's certificate bundle as the CA file. AWS IAM needs \
             IAM database authentication on the instance."
        }
        ManagedService::Redshift => {
            "Signs in with a database user's password or with AWS IAM, over the network or \
             through the Data API. Tables open read-only."
        }
        ManagedService::CloudSqlPostgres
        | ManagedService::CloudSqlMysql
        | ManagedService::CloudSqlSqlServer => {
            "The instance's IP address, or localhost through the Cloud SQL Auth Proxy. \
             verify-full needs the instance's server-ca.pem."
        }
        ManagedService::AzurePostgres | ManagedService::AzureMysql => {
            "Microsoft Entra ID needs an Entra administrator set on the server."
        }
        ManagedService::AzureSql => {
            "Inside Azure, the gateway redirects to ports 11000 to 11999, which must be open."
        }
        ManagedService::SynapseDedicated => {
            "Only the connected pool's database is listed. No foreign keys or checks."
        }
        ManagedService::SynapseServerless => {
            "External tables and views over files; the helpers don't write their DDL."
        }
        ManagedService::Fabric => {
            "Signs in only with Microsoft Entra ID. The database is the warehouse or lakehouse."
        }
        ManagedService::Neon => {
            "A host with -pooler goes through Neon's pooler, which keeps no session between \
             transactions."
        }
        ManagedService::Supabase => {
            "The pooler's user is postgres.<project>; port 6543 keeps no session between \
             transactions. verify-full needs Supabase's certificate."
        }
        ManagedService::ClickHouseCloud => {
            "An idle service wakes on the first connection, which can take many seconds."
        }
        ManagedService::StarburstGalaxy => {
            "The user is your email and a role, as user@example.com/accountadmin. A suspended \
             cluster starts on the first query, which can take a minute."
        }
    }
}

/// The rows every network engine shares: where the server is, whom to connect as, and how to
/// encrypt. An engine's own rows go before or after them.
fn server_rows(ui: &mut Ui, fields: &mut ServerFields, password_hint: &str) {
    let defaults = fields.defaults;
    let default_port = fields.default_port().to_string();
    let host_hint = fields.host_hint();
    setting_row(ui, "Host", &mut fields.host, host_hint, Resolve::Text);
    setting_row(ui, "Port", &mut fields.port, &default_port, Resolve::Text);
    if defaults.database_field != DatabaseField::Absent {
        setting_row(
            ui,
            defaults.database_field.label(),
            &mut fields.database,
            defaults.database,
            Resolve::Text,
        );
    }
    setting_row(ui, "User", &mut fields.user, defaults.user, Resolve::Text);
    password_rows(ui, fields, password_hint);
    // The Data API reaches Redshift over AWS's HTTPS: no TLS mode or tunnel of the data
    // source's own applies.
    if !fields.through_data_api() {
        tls_rows(ui, fields);
        ssh_rows(ui, &mut fields.ssh, password_hint);
    }
}

/// Elasticsearch's rows: the shared server rows, or, signing in with an API key, the same rows
/// with the key in the password's place and no user.
fn elasticsearch_rows(ui: &mut Ui, fields: &mut ElasticsearchFields, password_hint: &str) {
    ui.label("Sign in with");
    ui.horizontal(|ui| {
        ui.radio_value(
            &mut fields.auth,
            ElasticsearchAuth::Password,
            "User and password",
        );
        ui.radio_value(&mut fields.auth, ElasticsearchAuth::ApiKey, "API key");
    });
    ui.end_row();
    let server = &mut fields.server;
    match fields.auth {
        ElasticsearchAuth::Password => server_rows(ui, server, password_hint),
        ElasticsearchAuth::ApiKey => {
            let defaults = server.defaults;
            let default_port = server.default_port().to_string();
            setting_row(ui, "Host", &mut server.host, defaults.host, Resolve::Text);
            setting_row(ui, "Port", &mut server.port, &default_port, Resolve::Text);
            secret_rows(ui, server, "API key", password_hint);
            ui.label("");
            ui.weak("The encoded key Elasticsearch gives, kept in the keychain as a password is.");
            ui.end_row();
            tls_rows(ui, server);
            ssh_rows(ui, &mut server.ssh, password_hint);
        }
    }
}

/// Cassandra's own rows, after the shared server rows.
fn cassandra_rows(ui: &mut Ui, fields: &mut CassandraFields) {
    text_row(ui, "Local datacenter", &mut fields.local_datacenter, "none");
    ui.label("");
    ui.weak("The datacenter requests go to first, as the cluster names it.");
    ui.end_row();
    text_row(
        ui,
        "Statement timeout",
        &mut fields.statement_timeout,
        "the server's",
    );
    ui.label("");
    ui.weak("In seconds. On ScyllaDB, the server stops a query that runs longer, too.");
    ui.end_row();
}

/// A profile, region and endpoint, each left to AWS when empty, or an emulator's endpoint.
fn dynamodb_rows(ui: &mut Ui, fields: &mut DynamoDbFields) {
    ui.label("Sign in with");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.sign_in, AwsSignInKind::Profile, "AWS profile");
        ui.radio_value(
            &mut fields.sign_in,
            AwsSignInKind::LocalEmulator,
            "Local emulator",
        );
    });
    ui.end_row();
    match fields.sign_in {
        AwsSignInKind::Profile => {
            setting_row(ui, "Profile", &mut fields.profile, "default", Resolve::Text);
            ui.label("");
            ui.weak("From your AWS config and credentials files; DbRover keeps only its name.");
            ui.end_row();
            setting_row(
                ui,
                "Region",
                &mut fields.region,
                "the profile's",
                Resolve::Text,
            );
            setting_row(
                ui,
                "Endpoint",
                &mut fields.endpoint,
                "AWS's own",
                Resolve::Text,
            );
        }
        AwsSignInKind::LocalEmulator => {
            setting_row(
                ui,
                "Endpoint",
                &mut fields.endpoint,
                "http://localhost:8000",
                Resolve::Text,
            );
            ui.label("");
            ui.weak("DynamoDB Local or LocalStack, which take made-up credentials.");
            ui.end_row();
            setting_row(ui, "Region", &mut fields.region, "us-east-1", Resolve::Text);
        }
    }
    ui.label("Cost guard");
    let mut asks = fields.cost_guard.whole_table == ScanGuard::AskBeforeScans;
    let checkbox = widgets::checkbox(ui, &mut asks, "Ask before reading a whole table")
        .on_hover_text(
            "A SELECT without = or IN on the partition key reads every item, and DynamoDB \
             bills each one. Run to file and MCP clients are refused one instead.",
        );
    if checkbox.changed() {
        fields.cost_guard.whole_table = match asks {
            true => ScanGuard::AskBeforeScans,
            false => ScanGuard::Off,
        };
    }
    ui.end_row();
}

/// Trino's own rows, after the shared server rows: the schema a console starts in, and the
/// protocol's spelling.
fn trino_rows(ui: &mut Ui, fields: &mut TrinoFields) {
    text_row(ui, "Schema", &mut fields.schema, "none");
    ui.label("Protocol");
    ui.horizontal(|ui| {
        for protocol in TrinoProtocol::ALL {
            ui.radio_value(&mut fields.protocol, protocol, protocol.product());
        }
    });
    ui.end_row();
    ui.label("");
    ui.weak("Trino and Starburst take Trino's headers; Presto takes its own.");
    ui.end_row();
}

/// The AWS sign-in as DynamoDB's, then where Athena runs the data source's queries.
fn athena_rows(ui: &mut Ui, fields: &mut AthenaFields) {
    ui.label("Sign in with");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.sign_in, AwsSignInKind::Profile, "AWS profile");
        ui.radio_value(
            &mut fields.sign_in,
            AwsSignInKind::LocalEmulator,
            "Local emulator",
        );
    });
    ui.end_row();
    match fields.sign_in {
        AwsSignInKind::Profile => {
            setting_row(ui, "Profile", &mut fields.profile, "default", Resolve::Text);
            ui.label("");
            ui.weak("From your AWS config and credentials files; DbRover keeps only its name.");
            ui.end_row();
            setting_row(
                ui,
                "Region",
                &mut fields.region,
                "the profile's",
                Resolve::Text,
            );
        }
        AwsSignInKind::LocalEmulator => {
            setting_row(
                ui,
                "Endpoint",
                &mut fields.endpoint,
                "http://localhost:4566",
                Resolve::Text,
            );
            ui.label("");
            ui.weak("LocalStack's Athena, which takes made-up credentials.");
            ui.end_row();
            setting_row(ui, "Region", &mut fields.region, "us-east-1", Resolve::Text);
        }
    }
    setting_row(
        ui,
        "Workgroup",
        &mut fields.workgroup,
        AthenaConfig::DEFAULT_WORKGROUP,
        Resolve::Text,
    );
    setting_row(
        ui,
        "Catalog",
        &mut fields.catalog,
        AthenaConfig::DEFAULT_CATALOG,
        Resolve::Text,
    );
    setting_row(
        ui,
        "Database",
        &mut fields.database,
        AthenaConfig::DEFAULT_DATABASE,
        Resolve::Text,
    );
    setting_row(
        ui,
        "Output location",
        &mut fields.output_location,
        "the workgroup's",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("Where query results go in S3, for a workgroup that doesn't say.");
    ui.end_row();
    text_row(ui, ATHENA_LIMIT_LABEL, &mut fields.limit_gb, "no limit");
    ui.label("");
    ui.weak(
        "In GB scanned, which Athena bills. A workgroup's own limit wins; DbRover's stops a \
         query within two seconds of passing it.",
    );
    ui.end_row();
}

/// How BigQuery signs in, the project its jobs run in, and the limit its dry runs ask above.
fn bigquery_rows(ui: &mut Ui, fields: &mut BigQueryFields) {
    ui.label("Sign in with");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.sign_in, BigQuerySignIn::Google, "Google Cloud");
        ui.radio_value(
            &mut fields.sign_in,
            BigQuerySignIn::CredentialsFile,
            "Credentials file",
        );
        ui.radio_value(&mut fields.sign_in, BigQuerySignIn::Emulator, "Emulator");
    });
    ui.end_row();
    match fields.sign_in {
        BigQuerySignIn::Google => {
            ui.label("");
            ui.weak("Application Default Credentials: gcloud auth application-default login.");
            ui.end_row();
        }
        BigQuerySignIn::CredentialsFile => setting_row(
            ui,
            "Credentials file",
            &mut fields.credentials_file,
            "a service account's key",
            Resolve::Path,
        ),
        BigQuerySignIn::Emulator => {
            setting_row(
                ui,
                "Endpoint",
                &mut fields.endpoint,
                "http://localhost:9050",
                Resolve::Text,
            );
            ui.label("");
            ui.weak("The BigQuery emulator, which takes no sign-in.");
            ui.end_row();
        }
    }
    setting_row(
        ui,
        "Project",
        &mut fields.project,
        "my-project",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("Queries run in this project, which is billed for them.");
    ui.end_row();
    setting_row(ui, "Dataset", &mut fields.dataset, "none", Resolve::Text);
    setting_row(
        ui,
        "Location",
        &mut fields.location,
        "BigQuery's choice",
        Resolve::Text,
    );
    setting_row(
        ui,
        "Other projects",
        &mut fields.other_projects,
        "bigquery-public-data",
        Resolve::Text,
    );
    text_row(ui, BIGQUERY_LIMIT_LABEL, &mut fields.limit_gb, "no limit");
    ui.label("");
    ui.weak(
        "In GB scanned, which BigQuery bills. A statement whose dry run says more asks first, \
         and none bills more without asking.",
    );
    ui.end_row();
}

/// Snowflake's account, how its user signs in, and the context statements start in (C5).
fn snowflake_rows(ui: &mut Ui, fields: &mut SnowflakeFields) {
    setting_row(
        ui,
        "Account",
        &mut fields.account,
        "myorg-myaccount",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("The account identifier in its address: <account>.snowflakecomputing.com.");
    ui.end_row();
    setting_row(ui, "User", &mut fields.user, "JANE", Resolve::Text);
    ui.label("Sign in with");
    ui.horizontal(|ui| {
        ui.radio_value(
            &mut fields.sign_in,
            SnowflakeSignInChoice::KeyPair,
            "Key pair",
        );
        ui.radio_value(
            &mut fields.sign_in,
            SnowflakeSignInChoice::ProgrammaticAccessToken,
            "Access token",
        );
        ui.radio_value(&mut fields.sign_in, SnowflakeSignInChoice::OAuth, "OAuth");
    });
    ui.end_row();
    if fields.sign_in == SnowflakeSignInChoice::KeyPair {
        setting_row(
            ui,
            "Private key file",
            &mut fields.private_key_file,
            "rsa_key.p8",
            Resolve::Path,
        );
    }
    snowflake_secret_rows(ui, fields);
    for (label, value, hint) in [
        ("Warehouse", &mut fields.warehouse, "the user's default"),
        ("Role", &mut fields.role, "the user's default"),
        ("Database", &mut fields.database, "the user's default"),
        ("Schema", &mut fields.schema, "the user's default"),
    ] {
        setting_row(ui, label, value, hint, Resolve::Text);
    }
    ui.label("");
    ui.weak("As Snowflake shows them, usually in capitals: it reads them case-sensitively.");
    ui.end_row();
    setting_row(
        ui,
        "Storage integration",
        &mut fields.storage_integration,
        "none",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("For reports that hand a large result over through an S3 bucket (COPY INTO).");
    ui.end_row();
    text_row(
        ui,
        SNOWFLAKE_LIMIT_LABEL,
        &mut fields.limit_minutes,
        "no limit",
    );
    ui.label("");
    ui.weak(
        "In minutes. Snowflake stops a statement that runs longer and bills its warehouse \
         until then; a warehouse's own lower limit still wins.",
    );
    ui.end_row();
}

/// Databricks's workspace, how it signs in, the SQL warehouse statements run on, and the
/// catalog and schema they start in (C6).
fn databricks_rows(ui: &mut Ui, fields: &mut DatabricksFields) {
    setting_row(
        ui,
        "Host",
        &mut fields.host,
        "dbc-a1b2c3d4-e5f6.cloud.databricks.com",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("The workspace's address, as its browser tab shows it.");
    ui.end_row();
    ui.label("Sign in with");
    ui.horizontal_wrapped(|ui| {
        for (choice, label) in [
            (DatabricksSignInChoice::PersonalAccessToken, "Access token"),
            (
                DatabricksSignInChoice::ServicePrincipal,
                "Service principal",
            ),
            (DatabricksSignInChoice::DatabricksCli, "Databricks CLI"),
            (DatabricksSignInChoice::AzureCli, "Azure CLI"),
        ] {
            ui.radio_value(&mut fields.sign_in, choice, label);
        }
    });
    ui.end_row();
    match fields.sign_in {
        DatabricksSignInChoice::ServicePrincipal => setting_row(
            ui,
            "Client ID",
            &mut fields.client_id,
            "the service principal's application ID",
            Resolve::Text,
        ),
        DatabricksSignInChoice::DatabricksCli => {
            ui.label("");
            ui.weak("Sign in once with databricks auth login --host <workspace>.");
            ui.end_row();
        }
        DatabricksSignInChoice::AzureCli => {
            setting_row(
                ui,
                "Tenant",
                &mut fields.tenant,
                "the Azure CLI's default",
                Resolve::Text,
            );
            ui.label("");
            ui.weak("For Azure Databricks: sign in once with az login.");
            ui.end_row();
        }
        DatabricksSignInChoice::PersonalAccessToken => {}
    }
    if let Some(secret_label) = fields.sign_in.secret_label() {
        let label = ui.label(secret_label);
        ui.add(
            TextEdit::singleline(&mut fields.secret)
                .password(true)
                .hint_text("kept in the keychain")
                .desired_width(FIELD_WIDTH),
        )
        .labelled_by(label.id);
        ui.end_row();
    }
    setting_row(
        ui,
        "SQL warehouse",
        &mut fields.warehouse,
        "its ID",
        Resolve::Text,
    );
    ui.label("");
    ui.weak("Every statement runs on it; browsing the catalog doesn't start it.");
    ui.end_row();
    for (label, value) in [
        ("Catalog", &mut fields.catalog),
        ("Schema", &mut fields.schema),
    ] {
        setting_row(ui, label, value, "the workspace's default", Resolve::Text);
    }
    text_row(
        ui,
        DATABRICKS_LIMIT_LABEL,
        &mut fields.limit_minutes,
        "no limit",
    );
    ui.label("");
    ui.weak(
        "In minutes. DbRover cancels a statement that runs longer, within about two seconds, \
         and the warehouse is billed until then; its own statement timeout still applies.",
    );
    ui.end_row();
}

/// The passphrase of an encrypted key, or the token, kept in the keychain; an OAuth token may
/// come from a command run on every connection instead.
fn snowflake_secret_rows(ui: &mut Ui, fields: &mut SnowflakeFields) {
    let oauth = fields.sign_in == SnowflakeSignInChoice::OAuth;
    if oauth && fields.token_from_command {
        password_command_row(ui, &mut fields.token_command);
    } else {
        let hint = match fields.sign_in {
            SnowflakeSignInChoice::KeyPair => "only for an encrypted key",
            _ => "kept in the keychain",
        };
        let label = ui.label(fields.sign_in.secret_label());
        ui.add(
            TextEdit::singleline(&mut fields.secret)
                .password(true)
                .hint_text(hint)
                .desired_width(FIELD_WIDTH),
        )
        .labelled_by(label.id);
        ui.end_row();
    }
    if oauth {
        ui.label("");
        widgets::checkbox(ui, &mut fields.token_from_command, "Token from a command")
            .on_hover_text(
                "For an identity provider's CLI: DbRover runs the command on every connection, \
                 and what it prints is the OAuth token",
            );
        ui.end_row();
    }
}

/// The password to save in the keychain, or the command that prints one on every connection,
/// or, on engines with managed services, the cloud account that signs in instead.
fn password_rows(ui: &mut Ui, fields: &mut ServerFields, password_hint: &str) {
    if !fields.defaults.cloud.is_empty() {
        sign_in_choice_row(ui, fields);
    }
    let redshift_host = fields.is_redshift().then(|| fields.host.clone());
    match fields.cloud_provider {
        None => secret_rows(ui, fields, "Password", password_hint),
        Some(provider) => cloud_rows(ui, provider, &mut fields.cloud, redshift_host.as_deref()),
    }
}

fn sign_in_choice_row(ui: &mut Ui, fields: &mut ServerFields) {
    let label = ui.label("Sign in with");
    let selected = fields
        .cloud_provider
        .map_or_else(|| "Password".to_owned(), |provider| provider.to_string());
    egui::ComboBox::from_id_salt("data_source_sign_in")
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut fields.cloud_provider, None, "Password");
            for provider in fields.defaults.cloud {
                ui.selectable_value(
                    &mut fields.cloud_provider,
                    Some(*provider),
                    provider.to_string(),
                );
            }
        })
        .response
        .labelled_by(label.id)
        .on_hover_text(
            "A cloud account's short-lived token in place of a password, fetched on every \
             connection from the sign-in already on this machine; DbRover stores no secret",
        );
    ui.end_row();
}

/// The settings of the chosen cloud sign-in, each left to the provider's own tools when empty.
/// On a Redshift server at `redshift_host`, AWS's has Redshift's own rows.
fn cloud_rows(
    ui: &mut Ui,
    provider: CloudProvider,
    cloud: &mut CloudFields,
    redshift_host: Option<&str>,
) {
    let note = match provider {
        CloudProvider::Aws => {
            setting_row(ui, "Profile", &mut cloud.profile, "default", Resolve::Text);
            let region_hint = match redshift_host.and_then(RedshiftEndpoint::of_host) {
                Some(RedshiftEndpoint {
                    region: Some(_), ..
                }) => "the host's",
                _ => "the profile's",
            };
            setting_row(ui, "Region", &mut cloud.region, region_hint, Resolve::Text);
            match redshift_host {
                Some(host) => redshift_rows(ui, &mut cloud.redshift, host),
                None => {
                    "An RDS IAM token, made from the profile's credentials. The user needs \
                     rds_iam (PostgreSQL) or AWSAuthenticationPlugin (MySQL)."
                }
            }
        }
        CloudProvider::Google => {
            setting_row(
                ui,
                "Credentials file",
                &mut cloud.credentials_file,
                "Application Default Credentials",
                Resolve::Path,
            );
            "A Google Cloud token, for Cloud SQL's IAM users: gcloud auth \
             application-default login, or a service account's key file."
        }
        CloudProvider::Entra => {
            ui.label("Signed in with");
            ui.horizontal(|ui| {
                for tool in [AzureTool::AzureCli, AzureTool::AzureDeveloperCli] {
                    ui.radio_value(&mut cloud.tool, tool, tool.to_string());
                }
            });
            ui.end_row();
            setting_row(
                ui,
                "Tenant",
                &mut cloud.tenant,
                "the CLI's default",
                Resolve::Text,
            );
            "A Microsoft Entra ID token from az login's or azd auth login's sign-in."
        }
    };
    ui.label("");
    ui.weak(note);
    ui.end_row();
}

/// Redshift's rows of an AWS IAM sign-in (C7g): the cluster or workgroup, read from the host
/// unless named, whom a provisioned cluster signs in as, and how statements reach it. Answers
/// the note shown under them.
fn redshift_rows(ui: &mut Ui, fields: &mut RedshiftFields, host: &str) -> &'static str {
    let from_host = RedshiftEndpoint::of_host(host).map(|endpoint| endpoint.target);
    if fields.name.trim().is_empty()
        && let Some(RedshiftTarget::Workgroup(_)) = &from_host
    {
        fields.kind = RedshiftTargetKind::Workgroup;
    }
    ui.label("Redshift");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.kind, RedshiftTargetKind::Cluster, "Provisioned");
        ui.radio_value(
            &mut fields.kind,
            RedshiftTargetKind::Workgroup,
            "Serverless",
        );
    });
    ui.end_row();
    let (label, named) = match fields.kind {
        RedshiftTargetKind::Cluster => ("Cluster", "its identifier"),
        RedshiftTargetKind::Workgroup => ("Workgroup", "its name"),
    };
    let hint = match &from_host {
        Some(RedshiftTarget::Cluster(name) | RedshiftTarget::Workgroup(name)) => {
            format!("{name}, from the host")
        }
        None => named.to_owned(),
    };
    setting_row(ui, label, &mut fields.name, &hint, Resolve::Text);
    if fields.kind == RedshiftTargetKind::Cluster {
        ui.label("Sign in as");
        ui.horizontal(|ui| {
            ui.radio_value(
                &mut fields.sign_in_as,
                RedshiftSignInAs::IamIdentity,
                "IAM identity",
            );
            ui.radio_value(
                &mut fields.sign_in_as,
                RedshiftSignInAs::DatabaseUser,
                "Database user",
            );
        });
        ui.end_row();
    } else {
        fields.sign_in_as = RedshiftSignInAs::IamIdentity;
    }
    let database_user = fields.sign_in_as == RedshiftSignInAs::DatabaseUser;
    if database_user {
        text_row(ui, "Groups", &mut fields.groups, "none");
        ui.label("");
        widgets::checkbox(ui, &mut fields.create_user, "Create the user")
            .on_hover_text("Redshift creates the database user when it doesn't exist yet");
        ui.end_row();
    }
    ui.label("Connect through");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.through, RedshiftRoute::Network, "The network");
        ui.radio_value(&mut fields.through, RedshiftRoute::DataApi, "The Data API");
    });
    ui.end_row();
    match (fields.through, database_user) {
        (RedshiftRoute::DataApi, _) => {
            "Statements go through the Redshift Data API over AWS's HTTPS, with no route to \
             the cluster needed: the profile needs redshift-data:* and its credentials \
             permission."
        }
        (RedshiftRoute::Network, false) => {
            "A user and password from GetClusterCredentialsWithIAM (Serverless: GetCredentials) \
             on every connection, as the IAM identity's own database user."
        }
        (RedshiftRoute::Network, true) => {
            "A password from GetClusterCredentials on every connection, for the user above \
             and the groups it joins."
        }
    }
}

/// **Stop statements after** on Redshift: sent as `statement_timeout` when each connection
/// opens, so Redshift stops a statement past it (C7e). A new Serverless data source starts at
/// ten minutes.
fn redshift_limit_row(ui: &mut Ui, fields: &mut PostgresFields) {
    let mut typed = fields.limit_text();
    let label = ui.label(REDSHIFT_LIMIT_LABEL);
    let changed = ui
        .add(
            TextEdit::singleline(&mut typed)
                .hint_text("no limit")
                .desired_width(FIELD_WIDTH),
        )
        .labelled_by(label.id)
        .changed();
    ui.end_row();
    if changed {
        fields.limit_minutes = Some(typed);
    }
    ui.label("");
    ui.weak(
        "In minutes. Redshift stops a statement that runs longer: on Serverless, what bounds \
         its bill.",
    );
    ui.end_row();
}

/// Whether the form signs a Redshift data source in with AWS IAM, whose MCP login is then a
/// profile rather than a user and password.
fn signs_in_to_redshift_with_aws(fields: &DriverFields) -> bool {
    matches!(
        fields,
        DriverFields::Postgres(fields)
            if fields.server.is_redshift()
                && fields.server.cloud_provider == Some(CloudProvider::Aws)
    )
}

/// The AWS profile `dbrover mcp` signs a Redshift data source in with, instead of the data
/// source's own, so MCP clients get only that identity's grants; their statements run
/// read-only besides.
fn redshift_mcp_profile_row(ui: &mut Ui, fields: &mut McpLoginFields) {
    let label = ui.label("MCP profile").on_hover_text(
        "Another AWS profile for MCP clients to sign in as, used only by dbrover mcp: Redshift \
         hands it its own database user. MCP clients' statements also run read-only.",
    );
    ui.add(
        TextEdit::singleline(&mut fields.user)
            .hint_text("none: the profile above")
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
}

/// [`password_rows`] for a secret with another name, such as an API key.
fn secret_rows(ui: &mut Ui, fields: &mut ServerFields, name: &str, password_hint: &str) {
    if fields.password_from_command {
        password_command_row(ui, &mut fields.password_command);
    } else {
        let label = ui.label(name);
        ui.add(
            TextEdit::singleline(&mut fields.password)
                .password(true)
                .hint_text(password_hint)
                .desired_width(FIELD_WIDTH),
        )
        .labelled_by(label.id);
        ui.end_row();
    }
    ui.label("");
    widgets::checkbox(
        ui,
        &mut fields.password_from_command,
        "Password from a command",
    )
    .on_hover_text(
        "For short-lived tokens and secret stores (aws, gcloud, az, op, vault): DbRover runs \
             the command on every connection, and what it prints is the password",
    );
    ui.end_row();
}

fn password_command_row(ui: &mut Ui, command: &mut String) {
    let label = ui.label("Password command");
    ui.vertical(|ui| {
        ui.add(
            TextEdit::multiline(command)
                .font(egui::TextStyle::Monospace)
                .hint_text("op\nread\nop://Work/{host}/password")
                .desired_rows(3)
                .desired_width(FIELD_WIDTH),
        )
        .labelled_by(label.id);
        let palette = &Palette::for_visuals(ui.visuals());
        ui.label(
            RichText::new(
                "The program, then each argument, one per line, with no shell. {host}, {port}, \
                 {user} and {database} are filled in.",
            )
            .small()
            .color(palette.text_weak),
        );
    });
    ui.end_row();
}

/// Whether to connect through an SSH server and, if so, where it is and how to sign in.
fn ssh_rows(ui: &mut Ui, fields: &mut SshFields, secret_hint: &str) {
    let label = ui.label("SSH");
    widgets::checkbox(ui, &mut fields.enabled, "Connect through an SSH server")
        .labelled_by(label.id)
        .on_hover_text(
            "For a database only a jump host can reach: DbRover opens an SSH tunnel and \
             connects through it",
        );
    ui.end_row();
    if !fields.enabled {
        return;
    }
    let default_port = dbrover_core::SshConfig::DEFAULT_PORT.to_string();
    setting_row(
        ui,
        "SSH host",
        &mut fields.host,
        "bastion.example.com",
        Resolve::Text,
    );
    setting_row(
        ui,
        "SSH port",
        &mut fields.port,
        &default_port,
        Resolve::Text,
    );
    setting_row(ui, "SSH user", &mut fields.user, "required", Resolve::Text);
    let label = ui.label("SSH login");
    egui::ComboBox::from_id_salt("data_source_ssh_login")
        .selected_text(fields.login.label())
        .show_ui(ui, |ui| {
            for choice in SshLoginChoice::ALL {
                ui.selectable_value(&mut fields.login, choice, choice.label())
                    .on_hover_text(choice.description());
            }
        })
        .response
        .labelled_by(label.id)
        .on_hover_text(fields.login.description());
    ui.end_row();
    if fields.login == SshLoginChoice::KeyFile {
        setting_row(
            ui,
            "Key file",
            &mut fields.key_file,
            "~/.ssh/id_ed25519",
            Resolve::Path,
        );
        ui.label("");
        let palette = &Palette::for_visuals(ui.visuals());
        if file_button(ui, icons::FOLDER_OPEN, palette.warning, "Browse…")
            .on_hover_text("Choose a private key in OpenSSH's format")
            .clicked()
            && let Some(path) = file_picker::pick_ssh_key_file(&fields.key_file)
        {
            fields.key_file = path.display().to_string();
        }
        ui.end_row();
    }
    let Some(secret_label) = fields.login.secret_label() else {
        return;
    };
    let hint = match fields.login {
        SshLoginChoice::KeyFile => "only for an encrypted key",
        SshLoginChoice::Agent | SshLoginChoice::Password => secret_hint,
    };
    let label = ui.label(secret_label);
    ui.add(
        TextEdit::singleline(&mut fields.secret)
            .password(true)
            .hint_text(hint)
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
}

/// The login `dbrover mcp` signs in as, so the database's grants limit what an assistant can
/// do; the project settings warn when a project allows changes without one.
/// The MCP login's user and password. `required` where the engine has no read-only mode, so
/// MCP clients are served only through such a login.
/// The MCP login of a data source that signs in with a cloud account rather than a password:
/// another AWS profile (DynamoDB, Athena) or another credentials file (BigQuery), whose policy
/// or roles are the guard, and no password of DbRover's.
fn mcp_profile_row(ui: &mut Ui, fields: &mut McpLoginFields, driver: DriverKind) {
    let (label, other) = match driver {
        DriverKind::BigQuery => ("MCP credentials file", "Another credentials file"),
        DriverKind::Snowflake => ("MCP role", "A role of the data source's user"),
        _ => ("MCP profile", "Another AWS profile"),
    };
    let label = ui.label(label).on_hover_text(format!(
        "{other} for MCP clients to sign in as, used only by dbrover mcp. {} has no read-only \
         mode, so MCP clients are served only through it: use {}.",
        driver.display_name(),
        read_only::read_only_login(driver)
    ));
    ui.add(
        TextEdit::singleline(&mut fields.user)
            .hint_text("none: not served to MCP clients")
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
}

/// What the MCP login's two rows are called: a user and its password, or on Databricks a
/// service principal's client ID and secret, which sign in with OAuth for machines (C6g).
#[derive(Debug, Clone, Copy)]
struct McpLabels {
    login: &'static str,
    secret: &'static str,
}

impl McpLabels {
    fn of(driver: DriverKind) -> Self {
        match driver {
            DriverKind::Databricks => Self {
                login: "MCP client ID",
                secret: "MCP client secret",
            },
            _ => Self {
                login: "MCP login",
                secret: "MCP password",
            },
        }
    }
}

fn mcp_login_rows(ui: &mut Ui, fields: &mut McpLoginFields, labels: McpLabels, required: bool) {
    let label = ui.label(labels.login).on_hover_text(if required {
        "Another user for MCP clients to sign in as, used only by dbrover mcp. This engine has \
         no read-only mode, so MCP clients are served only through such a login: give it \
         nothing but reading."
    } else {
        "Another user for MCP clients to sign in as, used only by dbrover mcp. Give it only the \
         grants an assistant should have: beyond reading, only the database's grants are \
         airtight."
    });
    let hint = if required {
        "none: not served to MCP clients"
    } else {
        "none: the user above"
    };
    ui.add(
        TextEdit::singleline(&mut fields.user)
            .hint_text(hint)
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
    if fields.user.trim().is_empty() {
        return;
    }
    let label = ui.label(labels.secret);
    ui.add(
        TextEdit::singleline(&mut fields.password)
            .password(true)
            .hint_text("unchanged")
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
}

/// The TLS mode and, for `verify-full`, the file of authorities to trust.
fn tls_rows(ui: &mut Ui, fields: &mut ServerFields) {
    let label = ui.label("TLS");
    let mut chosen = fields.tls;
    egui::ComboBox::from_id_salt("data_source_tls")
        .selected_text(fields.tls.label())
        .show_ui(ui, |ui| {
            for &choice in fields.tls_choices() {
                ui.selectable_value(&mut chosen, choice, choice.label())
                    .on_hover_text(choice.description());
            }
        })
        .response
        .labelled_by(label.id)
        .on_hover_text(fields.tls.description());
    ui.end_row();
    if chosen != fields.tls {
        fields.choose_tls(chosen);
    }
    if fields.tls != TlsChoice::VerifyFull {
        return;
    }
    setting_row(
        ui,
        "CA file",
        &mut fields.ca_file,
        "public authorities",
        Resolve::Path,
    );
    ui.label("");
    let palette = &Palette::for_visuals(ui.visuals());
    if file_button(ui, icons::FOLDER_OPEN, palette.warning, "Browse…")
        .on_hover_text("Choose a PEM file of authorities to trust")
        .clicked()
        && let Some(path) = file_picker::pick_ca_file(&fields.ca_file)
    {
        fields.ca_file = path.display().to_string();
    }
    ui.end_row();
}

/// The file field, then Browse… (open an existing database) and New… (create one). Returns the
/// database to create, if New… was used; the engine creates it.
fn file_rows(
    ui: &mut Ui,
    engine: FileEngine,
    path: &mut String,
    read_only: &mut bool,
) -> Option<DatabaseFile> {
    let hint = match engine {
        FileEngine::Sqlite => "/path/to/database.db",
        FileEngine::DuckDb => "/path/to/database.duckdb",
    };
    setting_row(ui, "File", path, hint, Resolve::Path);
    ui.label("");
    let new_database = ui
        .horizontal(|ui| {
            let palette = &Palette::for_visuals(ui.visuals());
            if file_button(ui, icons::FOLDER_OPEN, palette.warning, "Browse…")
                .on_hover_text("Open an existing database file")
                .clicked()
                && let Some(chosen) = file_picker::pick_database_file(engine, path)
            {
                *path = chosen.display().to_string();
            }
            let new_path = file_button(ui, icons::FILE_PLUS, palette.success, "New…")
                .on_hover_text("Create a new, empty database file")
                .clicked()
                .then(|| file_picker::pick_new_database_file(engine, path))
                .flatten()?;
            *path = new_path.display().to_string();
            // A database you just created is one you mean to write to.
            *read_only = false;
            Some(engine.file(new_path))
        })
        .inner;
    ui.end_row();
    ui.label("");
    widgets::checkbox(ui, read_only, "Read-only");
    ui.end_row();
    new_database
}

/// A file, as for SQLite, or a database in memory, for querying CSV, Parquet and JSON files.
/// MongoDB's rows: the shared server rows, or a connection string with the database, user and
/// password beside it, and the database the user signs in against.
fn mongo_rows(ui: &mut Ui, fields: &mut MongoFields, password_hint: &str) {
    ui.label("Connect with");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.target, MongoTarget::Server, "Server");
        ui.radio_value(
            &mut fields.target,
            MongoTarget::ConnectionString,
            "Connection string",
        );
    });
    ui.end_row();
    match fields.target {
        MongoTarget::Server => server_rows(ui, &mut fields.server, password_hint),
        MongoTarget::ConnectionString => {
            setting_row(
                ui,
                "Connection string",
                &mut fields.connection_string,
                "mongodb+srv://cluster0.example.mongodb.net/",
                Resolve::Text,
            );
            fields.take_credentials();
            ui.label("");
            ui.weak("Its user and password move to their own fields; the password is kept in the keychain.");
            ui.end_row();
            let server = &mut fields.server;
            let database_hint = server.defaults.database;
            setting_row(
                ui,
                "Database",
                &mut server.database,
                database_hint,
                Resolve::Text,
            );
            setting_row(ui, "User", &mut server.user, "none", Resolve::Text);
            password_rows(ui, server, password_hint);
        }
    }
    setting_row(
        ui,
        "Auth database",
        &mut fields.auth_database,
        MongoConfig::DEFAULT_AUTH_DATABASE,
        Resolve::Text,
    );
}

fn duckdb_rows(
    ui: &mut Ui,
    fields: &mut DuckDbFields,
    password_hint: &str,
) -> Option<DatabaseFile> {
    ui.label("Database");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fields.location, DuckDbLocation::File, "File");
        ui.radio_value(&mut fields.location, DuckDbLocation::InMemory, "In memory");
        ui.radio_value(
            &mut fields.location,
            DuckDbLocation::MotherDuck,
            "MotherDuck",
        );
    });
    ui.end_row();
    let creating = match fields.location {
        DuckDbLocation::File => file_rows(
            ui,
            FileEngine::DuckDb,
            &mut fields.path,
            &mut fields.read_only,
        ),
        DuckDbLocation::InMemory => {
            ui.label("");
            ui.weak(
                "Starts empty each time it connects. Query files with read_csv(), \
                 read_parquet() and read_json(), or by naming them: FROM 'orders.csv'.",
            );
            ui.end_row();
            None
        }
        DuckDbLocation::MotherDuck => {
            motherduck_rows(ui, fields, password_hint);
            None
        }
    };
    bucket_rows(ui, &mut fields.bucket, &mut fields.secret, password_hint);
    creating
}

/// The bucket a DuckDB data source reads from (C2): its provider, where it is, and how it
/// signs in. `secret` is the data source's password, an access key's secret here.
fn bucket_rows(ui: &mut Ui, bucket: &mut BucketFields, secret: &mut String, password_hint: &str) {
    ui.label("Bucket");
    widgets::checkbox(ui, &mut bucket.enabled, "Read from a bucket").on_hover_text(
        "DuckDB is given the bucket's credentials, and the explorer lists its folders and \
             files",
    );
    ui.end_row();
    if !bucket.enabled {
        return;
    }
    let label = ui.label("Provider");
    let mut provider = bucket.provider;
    egui::ComboBox::from_id_salt("data_source_bucket_provider")
        .selected_text(provider.to_string())
        .show_ui(ui, |ui| {
            for offered in StorageProvider::ALL {
                ui.selectable_value(&mut provider, offered, offered.to_string());
            }
        })
        .response
        .labelled_by(label.id);
    ui.end_row();
    bucket.choose_provider(provider);
    match bucket.provider {
        StorageProvider::S3 => {
            setting_row(
                ui,
                "Bucket name",
                &mut bucket.bucket,
                "sales",
                Resolve::Text,
            );
            setting_row(
                ui,
                "Region",
                &mut bucket.region,
                "the profile's, or us-east-1",
                Resolve::Text,
            );
            setting_row(
                ui,
                "Endpoint",
                &mut bucket.endpoint,
                "AWS's own",
                Resolve::Text,
            );
        }
        StorageProvider::Gcs => {
            setting_row(
                ui,
                "Bucket name",
                &mut bucket.bucket,
                "sales",
                Resolve::Text,
            );
            setting_row(
                ui,
                "Endpoint",
                &mut bucket.endpoint,
                "Google's own",
                Resolve::Text,
            );
        }
        StorageProvider::Azure => {
            setting_row(ui, "Account", &mut bucket.account, "acme", Resolve::Text);
            setting_row(ui, "Container", &mut bucket.bucket, "sales", Resolve::Text);
            setting_row(
                ui,
                "Endpoint",
                &mut bucket.endpoint,
                "https://<account>.blob.core.windows.net",
                Resolve::Text,
            );
        }
    }
    bucket_sign_in_rows(ui, bucket, secret, password_hint);
    // What a report's lake in this bucket may hold before a run refuses it (RS7): the bytes
    // its files hold, which a bucket bills for reading.
    text_row(ui, LAKE_LIMIT_LABEL, &mut bucket.limit_gb, "no limit");
}

fn bucket_sign_in_rows(
    ui: &mut Ui,
    bucket: &mut BucketFields,
    secret: &mut String,
    password_hint: &str,
) {
    let provider = bucket.provider;
    let label = ui.label("Sign in with");
    egui::ComboBox::from_id_salt("data_source_bucket_sign_in")
        .selected_text(bucket.sign_in.label(provider))
        .show_ui(ui, |ui| {
            for sign_in in BucketSignIn::offered(provider) {
                ui.selectable_value(&mut bucket.sign_in, *sign_in, sign_in.label(provider));
            }
        })
        .response
        .labelled_by(label.id);
    ui.end_row();
    match (bucket.sign_in, provider) {
        (BucketSignIn::Profile, _) => {
            setting_row(ui, "Profile", &mut bucket.profile, "default", Resolve::Text)
        }
        (BucketSignIn::AccessKey, _) => {
            setting_row(
                ui,
                "Access key",
                &mut bucket.key_id,
                "the store's key id",
                Resolve::Text,
            );
            let label = ui.label("Secret key");
            ui.add(
                TextEdit::singleline(secret)
                    .password(true)
                    .hint_text(password_hint)
                    .desired_width(FIELD_WIDTH),
            )
            .labelled_by(label.id);
            ui.end_row();
        }
        (BucketSignIn::CredentialsFile, _) => setting_row(
            ui,
            "Credentials file",
            &mut bucket.credentials_file,
            "a service account's key",
            Resolve::Path,
        ),
        (BucketSignIn::Provider, StorageProvider::Azure) => {
            ui.label("Signed in with");
            ui.horizontal(|ui| {
                for tool in [AzureTool::AzureCli, AzureTool::AzureDeveloperCli] {
                    ui.radio_value(&mut bucket.tool, tool, tool.to_string());
                }
            });
            ui.end_row();
            setting_row(
                ui,
                "Tenant",
                &mut bucket.tenant,
                "the CLI's default",
                Resolve::Text,
            );
        }
        (BucketSignIn::Provider | BucketSignIn::Anonymous, _) => {}
    }
    ui.label("");
    ui.weak(
        "DuckDB downloads the extension that reads the bucket the first time, and is handed \
         short-lived credentials that DbRover never stores.",
    );
    ui.end_row();
}

/// A MotherDuck database's name and token. The token is kept in the keychain, as a password
/// is, and handed to DuckDB on every connection.
fn motherduck_rows(ui: &mut Ui, fields: &mut DuckDbFields, password_hint: &str) {
    text_row(
        ui,
        "Name",
        &mut fields.motherduck_name,
        DuckDbConfig::MOTHERDUCK_DEFAULT_DATABASE,
    );
    let label = ui.label("Token");
    ui.add(
        TextEdit::singleline(&mut fields.secret)
            .password(true)
            .hint_text(password_hint)
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
    ui.label("");
    ui.weak(
        "A token from MotherDuck's settings, kept in the keychain. DuckDB downloads its \
         motherduck extension the first time it connects.",
    );
    ui.end_row();
}

/// A button with a coloured icon before its text, named by the text alone.
fn file_button(ui: &mut Ui, glyph: &str, icon_color: Color32, text: &str) -> egui::Response {
    let label = widgets::icon_text(ui, glyph, icon_color, text);
    widgets::name(ui.button(label), WidgetType::Button, text, true)
}

/// The safety level, like radio buttons, then a suggestion when the colour makes one, and a
/// note when the engine can only be made read-only in part.
fn safety_rows(ui: &mut Ui, form: &mut DataSourceForm) {
    let label = ui.label("Safety");
    ui.horizontal(|ui| {
        for level in SafetyLevel::ALL {
            let selected = form.safety == level;
            let response = ui.selectable_value(&mut form.safety, level, level.display_name());
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    true,
                    selected,
                    level.display_name(),
                )
            });
            response.on_hover_text(level.description());
        }
    })
    .response
    .labelled_by(label.id);
    ui.end_row();
    let palette = &Palette::for_visuals(ui.visuals());
    if let Some(suggested) = SafetyLevel::suggested_by(form.color)
        .filter(|suggested| form.safety == SafetyLevel::Normal && *suggested != form.safety)
    {
        ui.label("");
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Red usually marks production.")
                    .small()
                    .color(palette.text_weak),
            );
            if ui
                .small_button(format!(
                    "Make it {}",
                    suggested.display_name().to_lowercase()
                ))
                .clicked()
            {
                form.safety = suggested;
            }
        });
        ui.end_row();
    }
    let unchecked = "has no read-only mode DbRover can use: statements are checked, but a write \
                     inside a procedure or function isn't stopped.";
    let partly = match read_only::guard(form.driver(), form.storage()) {
        Guard::Session(_) => None,
        Guard::Login => Some(format!(
            "{unchecked} Sign in as {} to have the database refuse it.",
            read_only::read_only_login(form.driver())
        )),
        Guard::CheckOnly => {
            Some("can't open this database read-only: only the statements are checked.".to_owned())
        }
    };
    if let Some(partly) = partly.filter(|_| form.safety == SafetyLevel::ReadOnly) {
        ui.label("");
        ui.label(
            RichText::new(format!("{} {partly}", form.driver().display_name()))
                .small()
                .color(palette.warning),
        );
        ui.end_row();
    }
}

/// Why the form's level isn't the one in the file, until another is chosen.
fn looser_safety_row(ui: &mut Ui, shown: SafetyLevel, looser: SafetyLevel) {
    if shown <= looser {
        return;
    }
    let palette = &Palette::for_visuals(ui.visuals());
    let note = format!(
        "data_sources.toml says {}. DbRover keeps {} until you choose another level here.",
        looser.display_name(),
        shown.display_name()
    );
    ui.label("");
    ui.scope(|ui| {
        // As wide as the fields: a line of its own would widen the whole dialog.
        ui.set_max_width(FIELD_WIDTH);
        ui.add(egui::Label::new(RichText::new(note).small().color(palette.warning)).wrap());
    });
    ui.end_row();
}

/// "None" and one swatch per [`SourceColor`], like radio buttons.
fn color_picker(ui: &mut Ui, selected: &mut Option<SourceColor>) {
    let palette = &Palette::for_visuals(ui.visuals());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let choices = std::iter::once(None).chain(SourceColor::ALL.map(Some));
        for choice in choices {
            if swatch(ui, choice, *selected == choice, palette).clicked() {
                *selected = choice;
            }
        }
    });
}

/// A filled circle in `color`, or a struck-out empty one for "no colour". The selected one
/// gets a ring.
fn swatch(
    ui: &mut Ui,
    color: Option<SourceColor>,
    selected: bool,
    palette: &Palette,
) -> egui::Response {
    let size = vec2(SWATCH_RADIUS * 2.0 + 6.0, SWATCH_RADIUS * 2.0 + 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = color.map_or("No colour", SourceColor::display_name);
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, name));
    let center = rect.center();
    let painter = ui.painter();
    match color {
        Some(color) => {
            painter.circle_filled(center, SWATCH_RADIUS, palette.source(color));
        }
        None => {
            painter.circle_stroke(
                center,
                SWATCH_RADIUS - 0.5,
                Stroke::new(1.0, palette.text_weak),
            );
            let offset = vec2(SWATCH_RADIUS, -SWATCH_RADIUS) * std::f32::consts::FRAC_1_SQRT_2;
            painter.line_segment(
                [center - offset, center + offset],
                Stroke::new(1.0, palette.text_weak),
            );
        }
    }
    let ring = if selected {
        Stroke::new(2.0, palette.text)
    } else if response.hovered() {
        Stroke::new(1.0, palette.text_weak)
    } else {
        Stroke::new(0.0, Color32::TRANSPARENT)
    };
    painter.circle_stroke(center, SWATCH_RADIUS + 2.5, ring);
    response.on_hover_text(name)
}

/// How a setting's placeholders are resolved when connecting.
#[derive(Clone, Copy)]
enum Resolve {
    Text,
    /// Also turns a leading `~` into the home folder.
    Path,
}

/// A setting's row, then, when it holds a `${NAME}` placeholder, a row saying what that
/// currently resolves to, or why it doesn't: the same rules connecting uses.
fn setting_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str, resolve: Resolve) {
    text_row(ui, label, value, hint);
    let text = value.trim();
    if !has_placeholder(text) {
        return;
    }
    let resolved = match resolve {
        Resolve::Text => expand(text, &ProcessEnvironment),
        Resolve::Path => {
            expand_path(Path::new(text), &ProcessEnvironment).map(|path| path.display().to_string())
        }
    };
    let palette = &Palette::for_visuals(ui.visuals());
    ui.label("");
    match resolved {
        Ok(resolved) => ui.label(
            RichText::new(format!("= {resolved}"))
                .small()
                .color(palette.text_weak),
        ),
        Err(error) => ui.label(
            RichText::new(error.to_string())
                .small()
                .color(palette.warning),
        ),
    }
    .on_hover_text("Placeholders are resolved from the environment DbRover was started in");
    ui.end_row();
}

/// A card holding a grid of label and field rows. A grid rather than the card's own rows, so
/// each field stays labelled by its label for screen readers and tests, and the labels line
/// up. One card rather than a captioned card per group: three cards made the PostgreSQL
/// dialog too tall for a 900-point window.
fn card_grid<R>(ui: &mut Ui, id: &str, add_rows: impl FnOnce(&mut Ui) -> R) -> R {
    form::card(ui, |rows| {
        rows.full(|ui| Grid::new(id).num_columns(2).show(ui, add_rows).inner)
    })
}

/// A label and a text field, linked so screen readers (and UI tests) find the field by label.
fn text_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    let label = ui.label(label);
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(FIELD_WIDTH),
    )
    .labelled_by(label.id);
    ui.end_row();
}
