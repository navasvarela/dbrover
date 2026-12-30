//! Writing a file so that a failure never leaves half of it: beside its name first, renamed into
//! place once whole.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

/// What a file's name ends in until it is whole.
const PARTIAL_SUFFIX: &str = ".partial";

/// Writes `bytes` beside `path` first, then renames them into place once whole, so a failed
/// write leaves any earlier file as it was.
///
/// # Errors
///
/// The first I/O error, after removing the partial file.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut partial = new_partial(path)?;
    partial.write_all(bytes)?;
    partial.persist(path)?;
    Ok(())
}

/// Makes an empty file beside `path`, to be written, then renamed to `path` or removed.
pub(crate) fn create_partial(path: &Path) -> io::Result<PathBuf> {
    Ok(new_partial(path)?.into_temp_path().keep()?)
}

/// A new file in `path`'s folder, under a name nobody can tell beforehand. In a folder that came
/// from someone else, such as a clone, a link could wait under a name they could tell, and what
/// is written would go where it points.
fn new_partial(path: &Path) -> io::Result<NamedTempFile> {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut prefix = path.file_name().unwrap_or_default().to_owned();
    prefix.push(".");
    let mut builder = tempfile::Builder::new();
    builder.prefix(&prefix).suffix(PARTIAL_SUFFIX);
    // The file is the user's own once renamed, so it is made as any other is, with what the
    // umask leaves, and not for its owner alone as a temporary file is.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    builder.tempfile_in(folder)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replaces_a_file_and_leaves_nothing_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shop.sql");
        write_whole(&path, b"one").unwrap();
        write_whole(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(names_in(folder.path()), ["shop.sql"]);
    }

    #[test]
    fn a_failed_write_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let taken = folder.path().join("taken");
        fs::create_dir(&taken).unwrap();
        fs::write(taken.join("inside"), "").unwrap();
        write_whole(&taken, b"one").unwrap_err();
        assert_eq!(names_in(folder.path()), ["taken"]);
        write_whole(&folder.path().join("missing/shop.sql"), b"one").unwrap_err();
    }

    /// The names DbRover used to write to first, which a folder from someone else could hold.
    #[cfg(unix)]
    #[test]
    fn writes_through_no_link_left_beside_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("target");
        fs::write(&target, "before").unwrap();
        for suffix in ["part", "partial", "tmp"] {
            let link = folder.path().join(format!("shop.sql.{suffix}"));
            std::os::unix::fs::symlink(&target, link).unwrap();
        }
        let path = folder.path().join("shop.sql");
        write_whole(&path, b"after").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "before");
        assert_eq!(fs::read_to_string(&path).unwrap(), "after");
        assert!(!path.is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn makes_the_file_as_any_other() {
        use std::os::unix::fs::PermissionsExt as _;

        let folder = tempfile::tempdir().unwrap();
        let mode = |name: &str| {
            let metadata = fs::metadata(folder.path().join(name)).unwrap();
            metadata.permissions().mode()
        };
        fs::write(folder.path().join("plain"), "").unwrap();
        write_whole(&folder.path().join("whole"), b"").unwrap();
        assert_eq!(mode("whole"), mode("plain"));
    }
}
