//! Long values cut for the history and the log, where a whole file's bytes would only bury the
//! statement around them (W19d: a cell set from a file is up to 16 MiB of hex).

use std::borrow::Cow;

use crate::ByteCount;

/// How many characters of a long value are kept: enough to recognise it by.
const KEPT_CHARS: usize = 32;

/// `text` as it is, or, past `longest` characters, its first ones, `…`, its closing quote if it
/// is a quoted literal, and its whole length: `'\x89504e470d0a1a0a…' (96.4 KB)`.
pub fn shortened(text: &str, longest: usize) -> Cow<'_, str> {
    if text.chars().nth(longest.max(KEPT_CHARS)).is_none() {
        return Cow::Borrowed(text);
    }
    let kept = text
        .char_indices()
        .nth(KEPT_CHARS)
        .map_or(text, |(end, _)| &text[..end]);
    let quote = match (text.chars().next(), text.chars().last()) {
        (Some(open @ ('\'' | '"')), Some(close)) if open == close => Some(close),
        _ => None,
    };
    let length = ByteCount(u64::try_from(text.len()).unwrap_or(u64::MAX));
    Cow::Owned(match quote {
        Some(quote) => format!("{kept}…{quote} ({length})"),
        None => format!("{kept}… ({length})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_short_text_and_cuts_long_text_saying_how_long() {
        assert_eq!(shortened("'\\xdead'", 64), "'\\xdead'");
        let literal = format!("'\\x{}'", "ab".repeat(50_000));
        assert_eq!(
            shortened(&literal, 64),
            "'\\xababababababababababababababa…' (100.0 KB)"
        );
        let hex = format!("0x{}", "AB".repeat(100));
        assert_eq!(
            shortened(&hex, 64),
            "0xABABABABABABABABABABABABABABAB… (202 bytes)"
        );
    }
}
