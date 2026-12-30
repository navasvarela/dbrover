use std::path::Path;
use std::{fs, io};

use dbrover_export::write_whole;

/// Writes `contents` to `path`, creating the folder if needed, so that a crash mid-write leaves
/// either the old or the new file, never a truncated one.
pub(crate) fn write_atomically(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    write_whole(path, contents.as_bytes())
}
