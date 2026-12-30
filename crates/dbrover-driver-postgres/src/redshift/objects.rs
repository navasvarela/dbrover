//! A Redshift schema's materialized views, functions and procedures (C7d, `docs/cloud-data.md`).
//!
//! Materialized views come from `SVV_MV_INFO`, which says whether each is stale; Redshift lists
//! them as views in `svv_all_tables` too, so the views folder leaves them out. Functions and
//! procedures both come from `SVV_REDSHIFT_FUNCTIONS`, every database's, told apart by its
//! `function_type`. A function or procedure is named with its argument types, as PostgreSQL's
//! catalog names functions, because overloads share a name and a path must name one.

use std::collections::HashSet;

use dbrover_core::{CatalogNode, CatalogPath, DriverError, NodeKind, Quoting};

use super::{CatalogQueries, is_true, node, optional_text, query, text};

/// `SVV_REDSHIFT_FUNCTIONS.function_type` of a procedure; functions are `REGULAR FUNCTION` or
/// `AGGREGATE FUNCTION`.
const PROCEDURE_TYPE: &str = "STORED PROCEDURE";

/// The names of a schema's materialized views, to leave out of its views.
pub(super) async fn materialized_view_names(
    client: &dyn CatalogQueries,
    database: &str,
    schema: &str,
) -> Result<HashSet<String>, DriverError> {
    let sql = "SELECT name::text FROM svv_mv_info WHERE database_name = $1 AND schema_name = $2";
    query(client, sql, &[database, schema])
        .await?
        .iter()
        .map(|row| text(row, 0))
        .collect()
}

/// The connected database's materialized views, by schema and name, to tell them from views
/// where `svv_all_tables` lists both.
pub(super) async fn connected_materialized_views(
    client: &dyn CatalogQueries,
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
    client: &dyn CatalogQueries,
    path: &CatalogPath,
    database: &str,
    schema: &str,
) -> Result<Vec<CatalogNode>, DriverError> {
    let sql = "SELECT name::text, is_stale::text, (database_name = current_database())::text \
               FROM svv_mv_info WHERE database_name = $1 AND schema_name = $2 ORDER BY 1";
    query(client, sql, &[database, schema])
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
    client: &dyn CatalogQueries,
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
    query(client, &sql, &[database, schema])
        .await?
        .iter()
        .map(|row| {
            let arguments = optional_text(row, 1);
            let result = optional_text(row, 2);
            let arguments = arguments.as_deref().unwrap_or("").trim();
            let name = Quoting::STANDARD.signature(&text(row, 0)?, arguments);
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

/// `SHOW PROCEDURE "schema"."name"(integer, character varying)`, the statement Redshift shows a
/// procedure's `CREATE OR REPLACE PROCEDURE` for: it needs the argument types to pick one of
/// its overloads. `None` when `signature` isn't one [`routines`] lists: a path can come from an
/// assistant, and the types go into the statement as they are.
pub(super) fn show_procedure(schema: &str, signature: &str) -> Option<String> {
    let (name, arguments) = Quoting::STANDARD.read_signature(signature)?;
    arguments.chars().all(is_in_type_names).then(|| {
        format!(
            "SHOW PROCEDURE {}.{}({arguments})",
            Quoting::STANDARD.identifier(schema),
            Quoting::STANDARD.identifier(&name)
        )
    })
}

/// Whether `character` is one that a list of types is written with: `numeric(10,2), "char"`.
fn is_in_type_names(character: char) -> bool {
    character.is_alphanumeric() || " ,_()[]\"".contains(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_procedure_names_the_procedures_arguments() {
        assert_eq!(
            show_procedure("Sales", "refresh_totals(integer, character varying)").as_deref(),
            Some(r#"SHOW PROCEDURE "Sales"."refresh_totals"(integer, character varying)"#)
        );
        assert_eq!(
            show_procedure("Sales", r#""Odd (name"(numeric(10,2))"#).as_deref(),
            Some(r#"SHOW PROCEDURE "Sales"."Odd (name"(numeric(10,2))"#)
        );
        for other in ["refresh_totals", "f(integer); DROP TABLE t; --)"] {
            assert_eq!(show_procedure("Sales", other), None, "{other}");
        }
    }
}
