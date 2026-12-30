//! Keeping DbRover's own files from the computer's other accounts. On Unix a new file or folder
//! can be read by all of them unless its mode says otherwise; on Windows the user's own folder,
//! which these are in, is already closed to them.

use std::io;
use std::path::Path;

/// Lets only `folder`'s owner into it, if it exists. What is in it, whatever its own mode, is out
/// of the others' reach then.
///
/// # Errors
///
/// The file system's error, such as for a folder that belongs to someone else.
#[cfg(unix)]
pub fn make_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let mut permissions = match std::fs::metadata(folder) {
        Ok(metadata) => metadata.permissions(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if permissions.mode() & OTHERS == 0 {
        return Ok(());
    }
    permissions.set_mode(permissions.mode() & !OTHERS);
    std::fs::set_permissions(folder, permissions)
}

#[cfg(not(unix))]
pub fn make_private(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// What a mode lets the file's group and everyone else do.
#[cfg(unix)]
const OTHERS: u32 = 0o077;

/// Creates `file`, empty, for its owner alone. One that exists is left as it is.
///
/// # Errors
///
/// The file system's error.
pub(crate) fn create_private(file: &Path) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file).map(drop)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn closes_a_folder_to_everyone_but_its_owner() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("dbrover");
        make_private(&folder).unwrap();
        assert!(!folder.exists(), "a missing folder isn't created");

        std::fs::create_dir(&folder).unwrap();
        for (before, after) in [
            (0o755, 0o700),
            (0o777, 0o700),
            (0o700, 0o700),
            (0o550, 0o500),
        ] {
            set_mode(&folder, before);
            make_private(&folder).unwrap();
            assert_eq!(mode(&folder), after, "{before:o}");
        }
    }

    #[test]
    fn creates_a_file_for_its_owner_and_keeps_one_that_exists() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.sqlite");
        create_private(&file).unwrap();
        assert_eq!(mode(&file), 0o600);

        std::fs::write(&file, "kept").unwrap();
        set_mode(&file, 0o640);
        create_private(&file).unwrap();
        assert_eq!(mode(&file), 0o640);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");
    }
}
