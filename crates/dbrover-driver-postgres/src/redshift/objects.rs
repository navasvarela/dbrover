//! A Redshift schema's materialized views, functions and procedures (C7d, `docs/cloud-data.md`).
//!
//! Materialized views come from `SVV_MV_INFO`, which says whether each is stale; Redshift lists
//! them as views in `svv_all_tables` too, so the views folder leaves them out. Functions and
//! procedures both come from `SVV_REDSHIFT_FUNCTIONS`, every database's, told apart by its
//! `function_type`. A function or procedure is named with its argument types, as PostgreSQL's
//! catalog names functions, because overloads share a name and a path must name one.

use std::collections::HashSet;

use dbrover_core::{CatalogNode, CatalogPath, DriverError, NodeKind, Quoting};
use tokio_postgres::Client;

use super::{is_true, node, query, text};

/// `SVV_REDSHIFT_FUNCTIONS.function_type` of a procedure; functions are `REGULAR FUNCTION` or
/// `AGGREGATE FUNCTION`.
const PROCEDURE_TYPE: &str = "STORED PROCEDURE";

/// The names of a schema's materialized views, to leave out of its views.
pub(super) async fn materialized_view_names(
    client: &Client,
    database: &str,
    schema: &str,
) -> Result<HashSet<String>, DriverError> {
    let sql = "SELECT name::text FROM svv_mv_info WHERE database_name = $1 AND schema_name = $2";
    query(client, sql, &[&database, &schema])
        .await?
        .iter()
        .map(|row| text(row, 0))
        .collect()
}

/// The connected database's materialized views, by schema and name, to tell them from views
/// where `svv_all_tables` lists both.
pub(super) async fn connected_materialized_views(
    client: &Client,
) -> Result<HashSet<(String, String)>, DriverError> {
    let sql = "SELECT schema_name::text, name::text FROM svv_mv_info \
               WHERE database_name = current_database()";
    query(client, sql, &[])
        .await?
        .iter()
        .map(|row| Ok((text(row, 0)?, text(row, 1)?)))
        .collect()
}

/// A schema's materialized views, marked stale where `SVV_MV_INFO` says so. Only the connected
/// database's have a definition: `SHOW VIEW` reads nowhere else.
pub(super) async fn materialized_views(
    client: &Client,
    path: &CatalogPath,
    database: &str,
    schema: &str,
) -> Result<Vec<CatalogNode>, DriverError> {
    let sql = "SELECT name::text, is_stale::text, (database_name = current_database())::text \
               FROM svv_mv_info WHERE database_name = $1 AND schema_name = $2 ORDER BY 1";
    query(client, sql, &[&database, &schema])
        .await?
        .iter()
        .map(|row| {
            Ok(CatalogNode {
                detail: is_true(&text(row, 1)?).then(|| "stale".to_owned()),
                has_children: true,
                has_definition: is_true(&text(row, 2)?),
                ..node(path, NodeKind::MaterializedView, text(row, 0)?)
            })
        })
        .collect()
}

/// A schema's functions, or its procedures. A procedure of the connected database has a
/// definition, `SHOW PROCEDURE`'s; Redshift shows no function's.
pub(super) async fn routines(
    client: &Client,
    path: &CatalogPath,
    database: &str,
    schema: &str,
    kind: NodeKind,
) -> Result<Vec<CatalogNode>, DriverError> {
    let wanted = if kind == NodeKind::Procedure {
        "="
    } else {
        "<>"
    };
    let sql = format!(
        "SELECT function_name::text, argument_type::text, result_type::text, \
         (database_name = current_database())::text FROM svv_redshift_functions \
         WHERE database_name = $1 AND schema_name = $2 AND function_type {wanted} \
         '{PROCEDURE_TYPE}' ORDER BY 1, 2"
    );
    query(client, &sql, &[&database, &schema])
        .await?
        .iter()
        .map(|row| {
            let arguments: Option<String> = row.try_get(1).map_err(crate::connection_error)?;
            let result: Option<String> = row.try_get(2).map_err(crate::connection_error)?;
            let name = routine_name(&text(row, 0)?, arguments.as_deref().unwrap_or(""));
            let is_procedure = kind == NodeKind::Procedure;
            Ok(CatalogNode {
                detail: result
                    .filter(|result| !is_procedure && !result.is_empty())
                    .map(|result| format!("returns {result}")),
                has_definition: is_procedure && is_true(&text(row, 3)?),
                ..node(path, kind, name)
            })
        })
        .collect()
}

/// `name(integer, character varying)`.
fn routine_name(name: &str, arguments: &str) -> String {
    format!("{name}({})", arguments.trim())
}

/// A routine's name and argument types, from the name [`routine_name`] made: the arguments
/// are what is inside the parentheses that close the name, so a name with a parenthesis of
/// its own still reads back.
fn split_routine_name(named: &str) -> Option<(&str, &str)> {
    let inside = named.strip_suffix(')')?;
    let mut depth = 0_u32;
    for (at, character) in inside.char_indices().rev() {
        match character {
            ')' => depth += 1,
            '(' if depth == 0 => return Some((&inside[..at], &inside[at + 1..])),
            '(' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `SHOW PROCEDURE "schema"."name"(integer, character varying)`, the statement Redshift shows a
/// procedure's `CREATE OR REPLACE PROCEDURE` for: it needs the argument types to pick one of
/// its overloads.
pub(super) fn show_procedure(schema: &str, named: &str) -> Option<String> {
    let (name, arguments) = split_routine_name(named)?;
    Some(format!(
        "SHOW PROCEDURE {}.{}({arguments})",
        Quoting::STANDARD.identifier(schema),
        Quoting::STANDARD.identifier(name)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_routines_name_reads_back_into_its_name_and_arguments() {
        for (name, arguments) in [
            ("refresh_totals", "integer, character varying"),
            ("no_arguments", ""),
            ("odd(name", "numeric(10,2)"),
        ] {
            let named = routine_name(name, arguments);
            assert_eq!(
                split_routine_name(&named),
                Some((name, arguments)),
                "{named}"
            );
        }
        assert_eq!(split_routine_name("not a routine"), None);
    }

    #[test]
    fn show_procedure_names_the_procedures_arguments() {
        assert_eq!(
            show_procedure("Sales", "refresh_totals(integer, character varying)").as_deref(),
            Some(r#"SHOW PROCEDURE "Sales"."refresh_totals"(integer, character varying)"#)
        );
    }
}
