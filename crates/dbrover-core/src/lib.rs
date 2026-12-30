//! Domain types and the [`Connection`] trait shared by every DbRover crate.
//!
//! Nothing here does I/O. Driver crates implement [`Connection`]; the engine owns the
//! connections and the UI only ever sees the plain data types.

mod account;
mod activity;
mod batch;
mod binary;
mod blob_id;
mod byte_size;
mod catalog;
mod catalog_page;
mod catalog_walk;
mod cloud_sign_in;
mod cloud_token;
mod command_template;
mod connection;
mod content;
mod cost;
mod data_search;
mod data_source;
mod ddl_rules;
mod destination;
mod dump;
mod error;
mod execution;
mod handoff;
mod job;
mod login;
mod managed_service;
mod mongo_uri;
mod object_storage;
mod password;
mod password_command;
mod placeholder;
mod principal;
mod quoting;
mod redshift_sign_in;
mod role;
mod schema;
mod shortened;
mod sql_template;
mod table;
mod value_address;

#[cfg(feature = "conformance")]
pub mod conformance;

pub use account::{
    AccountDescription, AccountKind, AccountLimits, AccountName, AdminOption, DefinedKind,
    DefinedObject, FailedLoginLock, LockTime, MysqlFlavor, ObjectLevel, ObjectPrivilege,
    PasswordLifetime, Privilege, PrivilegeSet, RoutineKind,
};
pub use activity::{
    ActivityRow, Hidden, LockWait, Restriction, ServerActivity, ServerSession, SessionId,
    SessionState, SessionStatement, SessionStop, StopKind, StopOutcome, blocking_order,
    spoken_duration,
};
pub use batch::{BatchCursor, bulk_kind};
pub use binary::{BinarySpelling, HexCase, KeptInGrid, NotKept, NotKeptText};
pub use blob_id::{BlobId, InvalidBlobId};
pub use byte_size::ByteSize;
pub use catalog::{
    CatalogNode, CatalogPath, FolderKind, KeyType, NodeKind, ObjectKind, PathSegment, TableFormat,
};
pub use catalog_page::{
    CATALOG_PAGE_SIZE, CATALOG_SEARCH_LIMIT, CatalogMatches, CatalogSearch, ChildrenPage,
    ChildrenQuery, PageToken, like_contains,
};
pub use catalog_walk::searchable_tables_from_catalog;
pub use cloud_sign_in::{AzureTool, CloudProvider, CloudSignIn};
pub use cloud_token::is_this_computer;
pub use command_template::{CommandTemplate, DataSourceFields};
pub use connection::{Connection, Rejection, RejectionKind, ServerInfo};
pub use content::{Format, ValueContent};
pub use cost::{
    ByteCount, CostEstimate, CostGuard, FullScan, Precision, ReadPace, ScanEstimate, ScanGuard,
    TimeLimit,
};
pub use data_search::{
    CaseMatch, DataSearch, EmptySearch, MatchKind, RelationKind, Relations, RowsPerTable,
    SearchColumn, SearchDate, SearchNumber, SearchScope, SearchValue, SearchableTable,
    TablesToSearch,
};
pub use data_source::{
    AthenaConfig, AwsSignInKind, BigQueryConfig, CassandraConfig, ClickHouseConfig,
    ConnectionConfig, DataSource, DataSourceId, DatabricksConfig, DatabricksSignIn, DriverKind,
    DuckDbConfig, DuckDbDatabase, DynamoDbConfig, ElasticsearchAuth, ElasticsearchConfig, McpLogin,
    MongoConfig, MysqlConfig, Port, PostgresConfig, ProjectId, RedisConfig, Route, SafetyLevel,
    ServerConfig, SnowflakeConfig, SnowflakeSignIn, SourceColor, SqlServerConfig, SqliteConfig,
    SshConfig, SshLogin, TlsMode, TrinoConfig, TrinoProtocol,
};
pub use ddl_rules::{
    ColumnDetail, ColumnKind, ComputedColumn, DdlRules, DdlStatement, PeriodColumn, RuleMatch,
    TableDetail, TableOptions,
};
pub use destination::{Destination, DestinationChange, DestinationPart};
pub use dump::{
    DumpContent, DumpEngine, DumpFormat, DumpOptions, DumpRequest, DumpScope, RestoreOptions,
    RestoreRequest, RestoreTarget,
};
pub use error::{BoxError, DriverError, describe_error, position_at};
pub use execution::{
    CancelHandle, Cell, ColumnInfo, ResultCursor, ResultShape, Row, TransactionStatus, ValueKind,
};
pub use handoff::{HandedOver, Handoff, HandoffFiles, HandoffFolder, HandoffSupport};
pub use job::{
    JobFailure, JobId, JobPage, JobProgress, JobService, JobState, Jobs, ProgressHandle,
};
pub use login::{
    DatabaseUserDescription, DatabaseUserKind, DatabaseUserName, LoginDescription, LoginKind,
    PermissionGrant, PermissionState, PrincipalScope, Securable, SqlLoginState,
    SqlServerRoleDescription, sql_server_is_administrative,
};
pub use managed_service::{
    ManagedService, ServiceAddress, ServiceEngine, ServicePreset, ServiceSignIn, ServiceTls,
    ServiceVendor,
};
pub use mongo_uri::MongoUri;
pub use object_storage::{
    AzureContainer, AzureSignIn, GcsBucket, GoogleCloudSignIn, ICEBERG_METADATA_SUFFIX, LakeFormat,
    LakePath, LakePathError, ObjectStorage, S3Bucket, S3SignIn, StorageProvider, object_source,
    object_url, reads_as_table,
};
pub use password::Password;
pub use password_command::PasswordCommand;
pub use placeholder::{
    ExpandError, PlaceholderError, Setting, Variables, expand, expand_path, has_placeholder,
};
pub use principal::{
    AccountServer, LoginServer, ManagedUsers, Permit, PrincipalDescription, UserManagement,
};
pub use quoting::{BareNames, QuoteEscape, Quoting};
pub use redshift_sign_in::{
    RedshiftEndpoint, RedshiftRoute, RedshiftSettingsError, RedshiftSignIn, RedshiftSignInError,
    RedshiftTarget, RedshiftUser,
};
pub use role::{RoleAttribute, RoleDescription};
pub use schema::{IndexDescription, SchemaDescription, SchemaTable, ViewDescription};
pub use shortened::shortened;
pub use sql_template::{
    Placeholder, RenderError, SelectedCells, SqlTemplate, TemplateError, TemplateValues,
};
pub use table::{
    CheckConstraint, ColumnDescription, ForeignKey, ForeignKeyConstraint, Identifier, Identity,
    IdentityGeneration, ReferentialAction, RelationName, TableConstraints, TableDescription,
    TableName, UniqueConstraint,
};
pub use value_address::ValueAddress;
