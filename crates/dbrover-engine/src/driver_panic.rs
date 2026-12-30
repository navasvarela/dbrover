//! A driver that panics, itself or in the library under it, loses its connection and not the task
//! that called it. Without this the task would end with nothing said, and the UI would show the
//! statement as running for ever.

use std::any::Any;
use std::panic::AssertUnwindSafe;

use futures_util::FutureExt as _;

/// Why a call to a driver gave no answer.
#[derive(Debug, thiserror::Error)]
#[error("DbRover failed on what the server sent: {0}")]
pub(crate) struct DriverPanic(String);

/// What `call` gives, or the panic that ended it.
///
/// What a call that panicked had been changing may be left half-changed, so its caller must not
/// use the connection again, other than to close it.
pub(crate) async fn caught<T>(call: impl Future<Output = T>) -> Result<T, DriverPanic> {
    AssertUnwindSafe(call)
        .catch_unwind()
        .await
        .map_err(|payload| DriverPanic(message(payload.as_ref())))
}

/// What the panic said: `panic!` gives a `&str` or a `String`.
fn message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "an internal error".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gives_the_answer_or_what_the_panic_said() {
        assert_eq!(caught(async { 7 }).await.unwrap(), 7);
        let scale = 70_000;
        let failed: Result<(), DriverPanic> = caught(async {
            tokio::task::yield_now().await;
            panic!("scale {scale}")
        })
        .await;
        assert_eq!(
            failed.unwrap_err().to_string(),
            "DbRover failed on what the server sent: scale 70000"
        );
    }
}
