//! Functions that do more than compute a value, though called from an innocent `SELECT`.
//!
//! The lists can't be complete: a user-defined function can do any of it too. They catch the
//! well-known ones even where a read-only transaction doesn't (`pg_terminate_backend`,
//! `set_config` and `dblink` all work in one), and the database's grants on a dedicated MCP
//! login remain what makes a project airtight.

use sqlparser::ast::{
    Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments, Ident, ObjectName, Value,
};

use crate::dialect::Dialect;

/// What calling a function does, as far as its name tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// Nothing known.
    Unknown,
    /// What [`super::StatementKind::Admin`] stands for: ends other sessions, changes server
    /// settings, reads and writes the server's files, or reaches other servers.
    Administers,
    /// Reads a table that its arguments name in a string, or in some other way the parser
    /// doesn't show.
    ReadsNamed,
    /// Runs the SQL in its leading arguments, of which it takes up to `texts`.
    RunsSql { texts: usize },
}

/// Mostly PostgreSQL's, with the contrib modules it ships and Amazon's; MySQL does most of
/// these with statements, which are classified as such.
const ADMIN_FUNCTIONS: &[&str] = &[
    // Sessions.
    "pg_cancel_backend",
    "pg_terminate_backend",
    // Settings and the server itself.
    "set_config",
    "pg_reload_conf",
    "pg_rotate_logfile",
    "pg_log_backend_memory_contexts",
    "pg_log_standby_snapshot",
    "pg_promote",
    "pg_switch_wal",
    "pg_create_restore_point",
    "pg_backup_start",
    "pg_backup_stop",
    "pg_start_backup",
    "pg_stop_backup",
    "pg_stat_statements_reset",
    "pg_prewarm",
    // Replication.
    "pg_create_physical_replication_slot",
    "pg_create_logical_replication_slot",
    "pg_copy_physical_replication_slot",
    "pg_copy_logical_replication_slot",
    "pg_drop_replication_slot",
    "pg_replication_slot_advance",
    "pg_sync_replication_slots",
    "pg_logical_slot_get_changes",
    "pg_logical_slot_get_binary_changes",
    "pg_logical_emit_message",
    // Files on the server.
    "pg_read_file",
    "pg_read_binary_file",
    "pg_stat_file",
    "pg_logdir_ls",
    "lo_import",
    "lo_export",
    "load_file",
    // Large objects, which a read-only transaction guards only since PostgreSQL 16.
    "lo_creat",
    "lo_create",
    "lo_from_bytea",
    "lo_put",
    "lo_truncate",
    "lo_truncate64",
    "lo_unlink",
    "lowrite",
    // Tables named in a string, or a cursor, which `NamedSchemas` can't see.
    "cursor_to_xml",
    "cursor_to_xmlschema",
    "table_to_xml",
    "table_to_xmlschema",
    "table_to_xml_and_xmlschema",
    "schema_to_xml",
    "schema_to_xmlschema",
    "schema_to_xml_and_xmlschema",
    "database_to_xml",
    "database_to_xmlschema",
    "database_to_xml_and_xmlschema",
    // Build a statement from the names they are given, or, `ts_rewrite`, run one of its later
    // arguments.
    "connectby",
    "ts_rewrite",
    "xpath_table",
    // Other servers and services: Amazon's S3 extension, `pgsql-http`, and SQL Server's
    // statements sent to a linked server.
    "query_export_to_s3",
    "table_import_from_s3",
    "http",
    "http_delete",
    "http_get",
    "http_head",
    "http_patch",
    "http_post",
    "http_put",
    "opendatasource",
    "openquery",
    "openrowset",
    // SQLite: loads native code into the process.
    "load_extension",
];

/// Families whose every function administers.
const ADMIN_PREFIXES: &[&str] = &[
    "dblink",
    // Locks other sessions wait for, held as long as this one likes.
    "pg_advisory_",
    "pg_try_advisory_",
    "pg_file_",
    "pg_ls_",
    "pg_replication_origin_",
    "pg_stat_reset",
    "pg_wal_replay_",
];

/// Amazon's extensions, whose functions call its services. Their names say too little alone
/// (`invoke`).
const ADMIN_SCHEMAS: &[&str] = &["aws_lambda", "aws_s3"];

/// PostgreSQL's functions that take queries as text and run them, and how many they take.
const SQL_RUNNING_FUNCTIONS: &[(&str, usize)] = &[
    ("crosstab", 2),
    ("crosstab2", 1),
    ("crosstab3", 1),
    ("crosstab4", 1),
    ("query_to_xml", 1),
    ("query_to_xmlschema", 1),
    ("query_to_xml_and_xmlschema", 1),
    ("ts_stat", 1),
];

/// Each dialect's own functions that read a table their arguments name; PostgreSQL's are among
/// [`ADMIN_FUNCTIONS`].
fn named_readers(dialect: Dialect) -> &'static [&'static str] {
    match dialect {
        Dialect::DuckDb => &["query", "query_table"],
        Dialect::ClickHouse => &[
            "cluster",
            "clusterallreplicas",
            "dictionary",
            "joinget",
            "joingetornull",
            "loop",
            "merge",
            "mergetreeindex",
            "mergetreeprojection",
            "remote",
            "remotesecure",
            // The operators of the same names, whose second argument may be a table.
            "in",
            "notin",
            "globalin",
            "globalnotin",
            "nullin",
            "notnullin",
            "globalnullin",
            "globalnotnullin",
        ],
        Dialect::BigQuery => &["external_query"],
        Dialect::Databricks => &["identifier", "table_changes"],
        _ => &[],
    }
}

/// ClickHouse's functions that read a dictionary, `dictGet` and its kin.
const CLICKHOUSE_DICTIONARY_PREFIX: &str = "dict";

fn reads_named(function: &str, dialect: Dialect) -> bool {
    named_readers(dialect).contains(&function)
        || dialect == Dialect::ClickHouse && function.starts_with(CLICKHOUSE_DICTIONARY_PREFIX)
}

/// What calling the function named `name` does. The last part of the name decides, so a
/// schema-qualified call (`pg_catalog.set_config`) is caught too.
pub(super) fn effect(name: &ObjectName, dialect: Dialect) -> Effect {
    let mut parts = name.0.iter().rev().map(|part| part.as_ident().map(folded));
    let Some(Some(function)) = parts.next() else {
        return Effect::Unknown;
    };
    let schema = parts.next().flatten();
    let administers = ADMIN_FUNCTIONS.contains(&function.as_str())
        || ADMIN_PREFIXES
            .iter()
            .any(|prefix| function.starts_with(prefix))
        || schema.is_some_and(|schema| ADMIN_SCHEMAS.contains(&schema.as_str()));
    if administers {
        return Effect::Administers;
    }
    if reads_named(&function, dialect) {
        return Effect::ReadsNamed;
    }
    SQL_RUNNING_FUNCTIONS
        .iter()
        .find(|(name, _)| *name == function)
        .map_or(Effect::Unknown, |&(_, texts)| Effect::RunsSql { texts })
}

/// Unquoted names fold case in every dialect served; a quoted one only names the built-in when
/// spelt in lower case.
fn folded(name: &Ident) -> String {
    if name.quote_style.is_some() {
        name.value.clone()
    } else {
        name.value.to_ascii_lowercase()
    }
}

/// A call's arguments, where it has a plain list of them.
pub(super) fn arguments(function: &Function) -> &[FunctionArg] {
    match &function.args {
        FunctionArguments::List(list) => &list.args,
        FunctionArguments::None | FunctionArguments::Subquery(_) => &[],
    }
}

/// The SQL in a call's leading arguments, `None` for what is only known when it runs. A number is
/// none: `crosstab` also takes a count after its query.
pub(super) fn sql_texts(
    arguments: &[FunctionArg],
    texts: usize,
) -> impl Iterator<Item = Option<&str>> {
    arguments
        .iter()
        .take(texts)
        .filter(|argument| !matches!(literal(argument), Some(Value::Number(..))))
        .map(|argument| literal(argument).and_then(text))
}

fn literal(argument: &FunctionArg) -> Option<&Value> {
    match argument {
        FunctionArg::Unnamed(FunctionArgExpr::Expr(Expr::Value(value))) => Some(&value.value),
        _ => None,
    }
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::SingleQuotedString(text) | Value::EscapedStringLiteral(text) => Some(text),
        Value::DollarQuotedString(quoted) => Some(&quoted.value),
        _ => None,
    }
}
