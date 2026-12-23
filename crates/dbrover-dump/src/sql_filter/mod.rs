//! What DbRover changes in a plain SQL dump as it is sent to its client, line by line:
//!
//! - **PostgreSQL** ([`PsqlFilter`]): for **Leave out owners and privileges**, what
//!   `pg_restore --no-owner --no-privileges` does for an archive; and `psql` is kept to the
//!   dump's SQL, running none of the commands written in it.
//! - **MySQL and MariaDB** ([`DefinerFilter`]): a view, routine, trigger or event names the
//!   account that made it (`DEFINER=\`root\`@\`%\``), and a restore by another account
//!   fails on it without `SET_USER_ID` or `SUPER`. The clause is taken out, so the restoring
//!   account defines them.
//!
//! A dump holds text that its database's users chose: comments, defaults, routines, names and
//! rows. Any of it can read like a `GRANT` or a `DEFINER` clause, on a line of its own too, and
//! taking part of a string out would leave the rest to run as SQL. So each filter follows where
//! strings, quoted names and comments start and end, and takes out only whole statements or
//! clauses between them.

mod mysql;
mod psql;

pub use mysql::DefinerFilter;
pub use psql::{Owners, PsqlFilter};

/// Changes a plain SQL dump on its way to its client.
pub trait SqlFilter {
    /// Adds to `out` what the client is sent before the dump.
    fn start(&mut self, _out: &mut Vec<u8>) {}

    /// Adds to `out` what the client is sent for the dump's next line, given with its ending.
    fn line(&mut self, line: &[u8], out: &mut Vec<u8>);

    /// Adds to `out` what was held back when the dump ended.
    fn finish(&mut self, _out: &mut Vec<u8>) {}
}

/// Sends a dump as it is.
#[derive(Debug, Default)]
pub struct Unchanged;

impl SqlFilter for Unchanged {
    fn line(&mut self, line: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(line);
    }
}

/// The length of `text` up to and with the `quote` that closes it, a quote written twice
/// standing for itself, and with `escapes` one after a backslash too. `None` when it goes on
/// after `text`.
fn quote_end(text: &[u8], quote: u8, escapes: bool) -> Option<usize> {
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        if escapes && byte == b'\\' {
            at += 2;
        } else if byte != quote {
            at += 1;
        } else if text.get(at + 1) == Some(&quote) {
            at += 2;
        } else {
            return Some(at + 1);
        }
    }
    None
}

/// The length of the word at the start of `text`: letters, digits, `_`, `$` and anything that
/// isn't ASCII, as both databases read an unquoted name.
fn word_length(text: &[u8]) -> usize {
    text.iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..))
        .count()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

#[cfg(test)]
fn filtered(mut filter: impl SqlFilter, dump: &str) -> String {
    let mut out = Vec::new();
    filter.start(&mut out);
    for line in dump.split_inclusive('\n') {
        filter.line(line.as_bytes(), &mut out);
    }
    filter.finish(&mut out);
    String::from_utf8(out).unwrap()
}
