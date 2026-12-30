//! Secrets in documents: `pwd: "…"` in a MongoDB command, `"password": "…"` in a request's JSON
//! body or in JSON a statement stores.

use std::ops::Range;

use super::names::is_secret_field;

/// The strings given to fields that name a secret, wherever in `text` they are.
pub(super) fn secret_fields(text: &str) -> Vec<Range<usize>> {
    text.match_indices(':')
        .filter(|&(colon, _)| is_secret_field(key_before(text, colon)))
        .filter_map(|(colon, _)| string_after(text, colon + 1))
        .collect()
}

/// The field's name that ends at `colon`, without its quotes; empty for none.
fn key_before(text: &str, colon: usize) -> &str {
    let before = text[..colon].trim_end();
    let before = before.strip_suffix(['"', '\'']).unwrap_or(before);
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map_or(0, |(at, c)| at + c.len_utf8());
    &before[start..]
}

/// What is between the quotes of the string that starts at `start`, after any spaces, or to the
/// end of the text if it never closes. `None` when another kind of value is there.
fn string_after(text: &str, start: usize) -> Option<Range<usize>> {
    let rest = text[start..].trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let first = text.len() - rest.len() + 1;
    let mut escaped = false;
    for (at, c) in text[first..].char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if c == quote => return Some(first..first + at),
            _ => {}
        }
    }
    Some(first..text.len())
}
