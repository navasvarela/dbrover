//! Secrets in the text of one string: the options and URLs of connection strings, and SQL a
//! statement runs from a string.

use std::ops::Range;

use super::names::{introduced_by, is_secret_option};

/// Whether a string holds a statement with a secret of its own, as dynamic SQL does
/// (`EXECUTE 'ALTER ROLE app PASSWORD ''…'''`): a secret word with a quoted value after it.
pub(super) fn holds_quoted_secret(text: &str) -> bool {
    let Some(last_quoted) = text.rfind("''") else {
        return false;
    };
    text[..last_quoted]
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| introduced_by(word).is_some())
}

/// The values of secret keys (`password=…`, `pwd=…`, as libpq and ODBC take them) and the
/// password of a URL's `user:password@`, in the text of one literal.
pub(super) fn secrets_in_connection_string(text: &str) -> Vec<Range<usize>> {
    let mut secrets = Vec::new();
    let bytes = text.as_bytes();
    for (equals, _) in text.match_indices('=') {
        let key_end = text[..equals].trim_end().len();
        let key_start = text[..key_end]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(0, |(before, c)| before + c.len_utf8());
        if !is_secret_option(&text[key_start..key_end]) {
            continue;
        }
        let value_start =
            equals + 1 + (text[equals + 1..].len() - text[equals + 1..].trim_start().len());
        // A T-SQL Unicode literal inside the literal, as dynamic SQL writes a contained user's
        // password (`sp_executesql N'… PASSWORD = N''…'''`), is quoted like any other.
        let unicode = usize::from(text[value_start..].starts_with(['N', 'n']));
        let value = if text[value_start + unicode..].starts_with("''") {
            // A quoted value, its quotes doubled inside the SQL literal.
            let inner = value_start + unicode + 2;
            inner..quoted_value_end(text, inner)
        } else {
            let end = text[value_start..]
                .find(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '\''))
                .map_or(text.len(), |end| value_start + end);
            value_start..end
        };
        if !value.is_empty() {
            secrets.push(value);
        }
    }
    for (scheme_end, _) in text.match_indices("://") {
        let user_start = scheme_end + 3;
        let Some(at) = text[user_start..]
            .find(|c: char| matches!(c, '@' | '/' | '?' | '#') || c.is_whitespace())
            .map(|end| user_start + end)
            .filter(|&end| bytes[end] == b'@')
        else {
            continue;
        };
        if let Some(colon) = text[user_start..at].find(':') {
            secrets.push(user_start + colon + 1..at);
        }
    }
    secrets.sort_by_key(|secret| secret.start);
    secrets.dedup_by(|later, earlier| later.start < earlier.end);
    secrets
}

/// Where a value quoted with `''` inside a literal ends: at a `''` that isn't the first half
/// of `''''`, which is how a quote inside the value is written there.
fn quoted_value_end(text: &str, start: usize) -> usize {
    let mut at = start;
    while let Some(found) = text[at..].find("''") {
        let quote = at + found;
        if text[quote + 2..].starts_with("''") {
            at = quote + 4;
        } else {
            return quote;
        }
    }
    text.len()
}
