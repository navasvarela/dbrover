//! Splits a statement of any database into the tokens the redaction looks at.

use std::ops::Range;

pub(super) enum Token {
    Word(Range<usize>),
    /// `'…'`.
    Literal(Quoted),
    /// `"…"`: a string or a name.
    DoubleQuoted(Quoted),
    /// The body of `$tag$…$tag$`, between the tags.
    DollarQuoted(Range<usize>),
    Punct(u8),
}

/// A quoted string or name.
pub(super) struct Quoted {
    /// Its opening quote.
    start: usize,
    /// Just past the closing quote, where a doubled quote is a quote and a backslash is a
    /// character (standard SQL), or just past the end of the text if it never closes.
    end: usize,
    /// The same where a backslash also escapes the next character (MySQL, and PostgreSQL's
    /// `E'…'`).
    end_with_backslashes: usize,
}

/// What a backslash in a string does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Backslash {
    Escapes,
    IsText,
}

impl Quoted {
    fn at(bytes: &[u8], start: usize) -> Self {
        Self {
            start,
            end: quoted_end(bytes, start, Backslash::IsText),
            end_with_backslashes: quoted_end(bytes, start, Backslash::Escapes),
        }
    }

    /// What is between its quotes in `sql`, as standard SQL reads it.
    pub(super) fn content(&self, sql: &str) -> Range<usize> {
        between_quotes(sql, self.start, self.end)
    }

    /// The same read either way, whichever is longer, and where the string ends then.
    pub(super) fn longest_content(&self, sql: &str) -> (Range<usize>, usize) {
        let end = self.end.max(self.end_with_backslashes);
        (between_quotes(sql, self.start, end), end)
    }
}

/// Between the quotes of the string from `start` to `end`, or to the end of the text if it never
/// closes.
fn between_quotes(sql: &str, start: usize, end: usize) -> Range<usize> {
    let bytes = sql.as_bytes();
    let closed = end > start + 1 && bytes[end - 1] == bytes[start];
    start + 1..if closed { end - 1 } else { end }
}

/// Just past the string or name whose opening quote is at `start`.
fn quoted_end(bytes: &[u8], start: usize, backslash: Backslash) -> usize {
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if backslash == Backslash::Escapes => at += 2,
            byte if byte == quote && bytes.get(at + 1) == Some(&quote) => at += 2,
            byte if byte == quote => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

pub(super) struct Scanner<'a> {
    pub(super) sql: &'a str,
    pub(super) at: usize,
}

impl Scanner<'_> {
    pub(super) fn next_token(&mut self) -> Option<Token> {
        loop {
            let bytes = self.sql.as_bytes();
            let &byte = bytes.get(self.at)?;
            let rest = &self.sql[self.at..];
            let start = self.at;
            match byte {
                _ if byte.is_ascii_whitespace() => self.at += 1,
                _ if rest.starts_with("--") => self.skip_past("\n"),
                _ if rest.starts_with("/*") => self.skip_past("*/"),
                b'`' => self.at = quoted_end(bytes, start, Backslash::IsText),
                b'[' if bracketed_name(rest) => self.skip_past("]"),
                b'"' => {
                    let quoted = Quoted::at(bytes, start);
                    self.at = quoted.end;
                    return Some(Token::DoubleQuoted(quoted));
                }
                b'\'' => {
                    let literal = Quoted::at(bytes, start);
                    let escaped = self.sql[..start].ends_with(['E', 'e']);
                    self.at = if escaped {
                        literal.end_with_backslashes
                    } else {
                        literal.end
                    };
                    return Some(Token::Literal(literal));
                }
                b'$' => {
                    if let Some((body, end)) = dollar_quoted(self.sql, start) {
                        self.at = end;
                        return Some(Token::DollarQuoted(body));
                    }
                    self.at += 1;
                    return Some(Token::Punct(byte));
                }
                _ if is_word_byte(byte) => {
                    let end = bytes[start..]
                        .iter()
                        .position(|&byte| !is_word_byte(byte))
                        .map_or(bytes.len(), |length| start + length);
                    self.at = end;
                    return Some(Token::Word(start..end));
                }
                _ => {
                    self.at += 1;
                    return Some(Token::Punct(byte));
                }
            }
        }
    }

    fn skip_past(&mut self, end: &str) {
        self.at = self.sql[self.at + 1..]
            .find(end)
            .map_or(self.sql.len(), |found| self.at + 1 + found + end.len());
    }
}

/// Letters, digits, `_`, `$` inside a word, and every byte of a non-ASCII character: the
/// scanner only ever splits the text at ASCII bytes, so slices stay on character boundaries.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || !byte.is_ascii()
}

/// Whether `[` starts a SQL Server name (`[order details]`) rather than an array subscript:
/// it closes on the same line, with no quote before.
fn bracketed_name(rest: &str) -> bool {
    rest[1..]
        .find([']', '\'', '\n'])
        .is_some_and(|found| rest.as_bytes()[1 + found] == b']')
}

/// A PostgreSQL dollar-quoted literal opening at `start`: its body, and just past its end.
/// `None` if `$` doesn't open one (`$1`, or a `$` inside a word).
fn dollar_quoted(sql: &str, start: usize) -> Option<(Range<usize>, usize)> {
    let tag_length = sql[start + 1..].find('$')?;
    let tag = &sql[start + 1..start + 1 + tag_length];
    let valid_tag = tag
        .chars()
        .next()
        .is_none_or(|first| !first.is_ascii_digit())
        && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid_tag {
        return None;
    }
    let delimiter = &sql[start..start + tag_length + 2];
    let body_start = start + delimiter.len();
    let body_end = sql[body_start..]
        .find(delimiter)
        .map_or(sql.len(), |found| body_start + found);
    let end = (body_end + delimiter.len()).min(sql.len());
    Some((body_start..body_end, end))
}
