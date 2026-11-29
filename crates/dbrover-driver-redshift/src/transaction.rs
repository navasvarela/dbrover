//! Whether a console's Data API session is inside a transaction, kept from the statements it
//! ran (C7f). Over PostgreSQL's protocol the driver asks the server; through the Data API that
//! would be a statement more after each one, each billed on Serverless, so the session's own
//! `BEGIN`, `COMMIT` and failures are followed instead.

use dbrover_core::TransactionStatus;

/// Whether a statement ran to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Succeeded,
    Failed,
}

/// The session's state after `statement` ended as `outcome`, from `before`.
pub(crate) fn after(
    before: TransactionStatus,
    statement: &str,
    outcome: Outcome,
) -> TransactionStatus {
    let keyword = first_keyword(statement).to_ascii_uppercase();
    match (keyword.as_str(), outcome) {
        // A failed COMMIT rolls back; ROLLBACK and ABORT end the block either way.
        ("COMMIT" | "END" | "ROLLBACK" | "ABORT", _) => TransactionStatus::Idle,
        ("BEGIN" | "START", Outcome::Succeeded) => TransactionStatus::InTransaction,
        (_, Outcome::Failed) if before == TransactionStatus::InTransaction => {
            TransactionStatus::Failed
        }
        _ => before,
    }
}

/// The statement's first word, past whitespace and `--` comments.
fn first_keyword(statement: &str) -> &str {
    let mut rest = statement.trim_start();
    while let Some(comment) = rest.strip_prefix("--") {
        rest = comment
            .split_once('\n')
            .map_or("", |(_, after)| after)
            .trim_start();
    }
    rest.split(|character: char| !character.is_ascii_alphabetic())
        .next()
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use TransactionStatus::{Failed, Idle, InTransaction};

    #[test]
    fn a_session_follows_its_own_transactions() {
        for (before, statement, outcome, expected) in [
            (Idle, "begin", Outcome::Succeeded, InTransaction),
            (
                Idle,
                "-- note\n  START TRANSACTION",
                Outcome::Succeeded,
                InTransaction,
            ),
            (
                InTransaction,
                "INSERT INTO t VALUES (1)",
                Outcome::Failed,
                Failed,
            ),
            (Failed, "SELECT 1", Outcome::Failed, Failed),
            (Failed, "ROLLBACK", Outcome::Succeeded, Idle),
            (InTransaction, "commit;", Outcome::Failed, Idle),
            (Idle, "SELECT 1", Outcome::Failed, Idle),
            (InTransaction, "SELECT 1", Outcome::Succeeded, InTransaction),
        ] {
            assert_eq!(after(before, statement, outcome), expected, "{statement}");
        }
    }
}
