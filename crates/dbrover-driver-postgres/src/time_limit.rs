//! **Stop statements after** on PostgreSQL's protocol (C7e, `docs/cloud-data.md`): the data
//! source's time limit, sent as `SET statement_timeout` when each connection opens, so the
//! server itself stops a statement past it. On Redshift Serverless that bounds what a
//! statement is billed; on a provisioned cluster, how long it holds the queue. A console's own
//! `SET statement_timeout` changes it for that console.
//!
//! A statement the server stopped at the limit is cancelled (SQLSTATE 57014), and says which
//! limit stopped it. PostgreSQL's message names the timeout; Redshift's reads as any cancel's
//! (*Query (…) cancelled on user's request*), so a cancel that came after the limit had passed
//! is taken for the limit's.

use std::time::Instant;

use dbrover_core::TimeLimit;
use tokio_postgres::error::SqlState;

/// The longest `statement_timeout` takes, in milliseconds: an `int`.
const LONGEST_MILLISECONDS: u64 = i32::MAX as u64;

/// What PostgreSQL's message for a statement past `statement_timeout` says.
const POSTGRES_TIMEOUT: &str = "statement timeout";

/// `SET statement_timeout = <milliseconds>`, as both servers take it, and the Redshift Data
/// API's sessions (C7f).
pub fn set_statement(limit: TimeLimit) -> String {
    let milliseconds = (u64::from(limit.seconds()) * 1000).min(LONGEST_MILLISECONDS);
    format!("SET statement_timeout = {milliseconds}")
}

/// A connection's time limit, and the server that keeps it, for saying so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ServerLimit {
    pub(crate) limit: TimeLimit,
    /// `PostgreSQL` or `Redshift`.
    pub(crate) server: &'static str,
}

/// A statement the server stopped at the data source's time limit, saying so, on either of
/// Redshift's paths.
#[derive(Debug, thiserror::Error)]
#[error(
    "{message}: {server} stopped it after {limit}, this data source's limit. Raise Stop \
     statements after in the data source's settings to let it run longer."
)]
pub struct StoppedAtLimit {
    message: String,
    server: &'static str,
    limit: TimeLimit,
}

impl StoppedAtLimit {
    /// The server's `message` for a statement `server` stopped at `limit`.
    pub fn new(message: impl Into<String>, server: &'static str, limit: TimeLimit) -> Self {
        Self {
            message: message.into(),
            server,
            limit,
        }
    }
}

/// One statement's run under a connection's limit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Watch {
    limit: Option<ServerLimit>,
    started: Instant,
}

impl Watch {
    pub(crate) fn start(limit: Option<ServerLimit>) -> Self {
        Self {
            limit,
            started: Instant::now(),
        }
    }

    /// The explanation for `error`, when it is the server stopping the statement at the limit.
    pub(crate) fn stopped(&self, error: &tokio_postgres::Error) -> Option<StoppedAtLimit> {
        let limit = self.limit?;
        let db_error = error.as_db_error()?;
        if *db_error.code() != SqlState::QUERY_CANCELED {
            return None;
        }
        let message = db_error.message();
        let past_the_limit = self.started.elapsed() >= limit.limit.duration();
        (message.contains(POSTGRES_TIMEOUT) || past_the_limit)
            .then(|| StoppedAtLimit::new(message, limit.server, limit.limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_sent_in_milliseconds_up_to_the_longest_the_server_takes() {
        let limit = |seconds| TimeLimit::from_seconds(seconds).unwrap();
        assert_eq!(set_statement(limit(1)), "SET statement_timeout = 1000");
        assert_eq!(set_statement(limit(600)), "SET statement_timeout = 600000");
        assert_eq!(
            set_statement(limit(u32::MAX)),
            "SET statement_timeout = 2147483647"
        );
    }

    #[test]
    fn a_stopped_statement_says_which_limit_stopped_it() {
        let stopped = StoppedAtLimit::new(
            "Query (150) cancelled on user's request",
            "Redshift",
            TimeLimit::from_seconds(600).unwrap(),
        );
        assert_eq!(
            stopped.to_string(),
            "Query (150) cancelled on user's request: Redshift stopped it after 10 min, this \
             data source's limit. Raise Stop statements after in the data source's settings to \
             let it run longer."
        );
    }
}
