//! Restoring an `EXPORT DATABASE` folder into a new database.

use std::io;
use std::path::{Path, PathBuf};

use dbrover_core::DriverError;

use crate::errors::import_error;
use crate::workspace::{Allowed, string_literal};
use crate::{connect_error, create, duckdb_config};

/// Creates a database at `path` and imports the export in `folder` into it.
///
/// `IMPORT DATABASE` runs the folder's `schema.sql` and `load.sql` as they are written, and
/// whoever made the export wrote them. So they run in a database that reaches nothing but
/// itself and `folder`, and can't change that.
///
/// # Errors
///
/// [`DriverError::Connect`] if `path` already exists or can't be written, or `folder` can't be
/// read or holds a link; [`DriverError::Statement`] if the export can't be imported, reaches
/// for anything else, or needs an extension DuckDB isn't built with, which it would download.
/// What was made at `path` by then is left there.
pub async fn import_database(path: &Path, folder: &Path) -> Result<(), DriverError> {
    let (path, folder) = (path.to_owned(), folder.to_owned());
    tokio::task::spawn_blocking(move || import(&path, &folder))
        .await
        .map_err(connect_error)?
}

/// The statement an export in `folder` is imported with.
pub fn import_statement(folder: &Path) -> String {
    format!(
        "IMPORT DATABASE {}",
        string_literal(&folder.to_string_lossy())
    )
}

fn import(path: &Path, folder: &Path) -> Result<(), DriverError> {
    if let Some(link) = link_in(folder).map_err(connect_error)? {
        return Err(connect_error(format!(
            "{} is a link, which an export doesn't hold",
            link.display()
        )));
    }
    create(path)?;
    let connection = duckdb_config()
        .and_then(|config| duckdb::Connection::open_with_flags(path, config))
        .map_err(connect_error)?;
    let lock = Allowed::folders(&[folder]).lock_statements();
    for sql in [lock, import_statement(folder)] {
        connection
            .execute_batch(&sql)
            .map_err(|error| import_error(error, &sql))?;
    }
    // Closed here rather than dropped, so that the file is whole and unlocked once this returns.
    connection
        .close()
        .map_err(|(_, error)| connect_error(error))
}

/// A link in `folder` or a folder inside it, if there is one.
///
/// DuckDB follows a link to a file that exists before it says whether the export may reach it.
/// One to a file that doesn't exist yet it takes for a file of the folder, and creates the file
/// where the link leads.
fn link_in(folder: &Path) -> io::Result<Option<PathBuf>> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Ok(Some(entry.path()));
        }
        if kind.is_dir()
            && let Some(link) = link_in(&entry.path())?
        {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// An export of a table `t` with the row 1, made by DuckDB, its `schema.sql` followed by
    /// `schema` and its `load.sql` by `load`.
    fn export(dir: &Path, schema: &str, load: &str) -> PathBuf {
        let folder = dir.join("export");
        let connection = duckdb::Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "CREATE TABLE t (id INTEGER); INSERT INTO t VALUES (1); EXPORT DATABASE {}",
                string_literal(&folder.to_string_lossy())
            ))
            .unwrap();
        for (file, added) in [("schema.sql", schema), ("load.sql", load)] {
            let path = folder.join(file);
            let text = fs::read_to_string(&path).unwrap();
            fs::write(path, format!("{text}\n{added}\n")).unwrap();
        }
        folder
    }

    fn imported(dir: &Path, folder: &Path) -> Result<PathBuf, DriverError> {
        let path = dir.join("restored.duckdb");
        import(&path, folder).map(|()| path)
    }

    #[test]
    fn imports_an_export_into_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = export(
            dir.path(),
            "CREATE VIEW v AS SELECT id + 1 AS next FROM t;",
            "",
        );
        let path = imported(dir.path(), &folder).unwrap();
        let connection = duckdb::Connection::open(path).unwrap();
        let next: i32 = connection
            .query_row("SELECT next FROM v", [], |row| row.get(0))
            .unwrap();
        assert_eq!(next, 2);
    }

    /// Everything the export's own SQL could reach for, in the file DuckDB runs it from.
    #[test]
    fn an_export_reaches_nothing_but_its_folder() {
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("file.csv");
        fs::write(&file, "a\n1\n").unwrap();
        let literal = string_literal(&file.to_string_lossy());
        let database = string_literal(&outside.path().join("new.duckdb").to_string_lossy());
        let refused = [
            format!("COPY (SELECT 2 AS a) TO {literal};"),
            format!("CREATE TABLE read AS SELECT * FROM read_csv({literal});"),
            format!("CREATE TABLE read AS SELECT * FROM read_text({literal});"),
            format!("ATTACH {database} AS other;"),
            "INSTALL httpfs;".to_owned(),
            "LOAD httpfs;".to_owned(),
            "SET enable_external_access = true;".to_owned(),
            "SET allowed_directories = ['/'];".to_owned(),
        ];
        for sql in refused {
            let dir = tempfile::tempdir().unwrap();
            let folder = export(dir.path(), &sql, "");
            let error = imported(dir.path(), &folder).unwrap_err();
            assert!(
                matches!(error, DriverError::Statement { .. }),
                "{sql}: {error:?}"
            );
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "a\n1\n");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    }

    /// DuckDB takes the paths of `load.sql` to be in the export's folder, wherever that is, so
    /// the export needn't know it to write through a link there.
    #[cfg(unix)]
    #[test]
    fn an_export_with_a_link_is_refused() {
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("not-there-yet");
        let dir = tempfile::tempdir().unwrap();
        let folder = export(dir.path(), "", "COPY (SELECT 2 AS a) TO 'link.csv';");
        std::os::unix::fs::symlink(&file, folder.join("link.csv")).unwrap();

        let error = imported(dir.path(), &folder).unwrap_err();

        let message = dbrover_core::describe_error(&error);
        assert!(message.contains("link.csv is a link"), "{message}");
        assert!(!file.exists());
        assert!(!dir.path().join("restored.duckdb").exists());
    }

    #[test]
    fn an_export_that_needs_an_extension_says_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let folder = export(dir.path(), "CREATE TABLE hosts (address INET);", "");
        let error = imported(dir.path(), &folder).unwrap_err();
        let message = dbrover_core::describe_error(&error);
        assert!(
            message.contains("needs DuckDB's inet extension"),
            "{message}"
        );
        assert!(message.contains("IMPORT DATABASE '"), "{message}");
    }
}
