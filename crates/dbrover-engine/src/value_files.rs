//! Writing a value's raw bytes to a file, from the value panel's **Save…** (W19c).

use std::path::PathBuf;

use dbrover_core::describe_error;

use crate::Event;
use crate::whole_file::write_whole;

/// Writes `bytes` to `path` on the blocking pool, beside it first and renamed into place once
/// whole. Answered with [`Event::ValueSaved`].
pub(crate) async fn save(path: PathBuf, bytes: Vec<u8>) -> Event {
    let task_path = path.clone();
    let result = tokio::task::spawn_blocking(move || write_whole(&task_path, &bytes))
        .await
        .map_err(|error| describe_error(&error))
        .and_then(|written| written.map_err(|error| describe_error(&error)));
    if let Err(error) = &result {
        tracing::warn!("could not save a value to {}: {error}", path.display());
    }
    Event::ValueSaved { path, result }
}
