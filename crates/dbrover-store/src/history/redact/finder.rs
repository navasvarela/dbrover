//! Finds the secrets in a statement by the words, the functions and the punctuation before them.

use std::ops::Range;

use super::calls::{Call, secret_arguments};
use super::names::{Introduces, introduced_by};
use super::scanner::{Quoted, Scanner, Token};
use super::text::{holds_quoted_secret, secrets_in_connection_string};

/// Adds the byte ranges of `sql` that are secrets, offset by `offset` (for the body of a
/// dollar-quoted string, scanned as SQL of its own).
pub(super) fn find_secrets(sql: &str, offset: usize, secrets: &mut Vec<Range<usize>>) {
    let mut finder = Finder {
        sql,
        offset,
        secrets,
        depth: 0,
        clause: None,
        after: After::Other,
        called: None,
        calls: Vec::new(),
    };
    let mut scanner = Scanner { sql, at: 0 };
    while let Some(token) = scanner.next_token() {
        if let Some(end) = finder.take(token) {
            scanner.at = end;
        }
    }
}

/// The part of a statement that a word that introduces a secret opened.
#[derive(Debug, Clone, Copy)]
struct Clause {
    introduces: Introduces,
    /// The parenthesis depth of the word.
    depth: usize,
}

/// What stands just before a token, in a clause. A single-quoted string in a clause is always
/// hidden; one in double quotes only right after the word or what gives it its value, since most
/// databases write names that way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    SecretWord,
    /// An operator (`=`, `:=`, `=>`), `(` or a word such as `BY`, between the word and its value.
    Introducer,
    Other,
}

struct Finder<'a, 's> {
    sql: &'a str,
    offset: usize,
    secrets: &'s mut Vec<Range<usize>>,
    depth: usize,
    clause: Option<Clause>,
    after: After,
    /// The secret arguments of the function just named, if its `(` comes next.
    called: Option<&'static [usize]>,
    calls: Vec<Call>,
}

impl Finder<'_, '_> {
    /// Looks at the next token. Returns where to scan on from when that isn't the token's end.
    fn take(&mut self, token: Token) -> Option<usize> {
        let called = self.called.take();
        match token {
            Token::Word(word) => self.word(word),
            Token::Literal(literal) => return self.literal(&literal),
            Token::DoubleQuoted(quoted) => return self.double_quoted(&quoted),
            Token::DollarQuoted(body) => self.dollar_quoted(body),
            Token::Punct(punct) => self.punct(punct, called),
        }
        None
    }

    fn word(&mut self, range: Range<usize>) {
        let word = &self.sql[range.clone()];
        if self.clause.is_some() && is_binary_literal(word) {
            // SQL Server's hashed password, `PASSWORD = 0x0200… HASHED`: the digits go, the `0x`
            // stays, so the statement still reads as what it is.
            self.hide(range.start + 2..range.end);
            return;
        }
        let introduced = introduced_by(word);
        if introduced.is_none() && self.sql[range.end..].starts_with('\'') {
            // `N'…'`, `E'…'`, `_utf8mb4'…'`: part of the string that follows.
            return;
        }
        self.called = secret_arguments(word);
        if self.introduced(Introduces::Clause)
            && self.after == After::SecretWord
            && word.eq_ignore_ascii_case("for")
        {
            self.open(Introduces::Assignment);
        } else if !self.is_in_whole_clause() && !self.introduces_value(word) {
            self.clause = None;
            if let Some(introduces) = introduced {
                self.open(introduces);
            }
        }
        self.after = if introduced.is_some() {
            After::SecretWord
        } else if self.introduces_value(word) {
            After::Introducer
        } else {
            After::Other
        };
    }

    fn open(&mut self, introduces: Introduces) {
        self.clause = Some(Clause {
            introduces,
            depth: self.depth,
        });
    }

    fn introduced(&self, introduces: Introduces) -> bool {
        self.clause
            .is_some_and(|clause| clause.introduces == introduces)
    }

    /// Whether the scanner is in a clause that goes on after its first value.
    fn is_in_whole_clause(&self) -> bool {
        self.clause.is_some() && !self.introduced(Introduces::Value)
    }

    /// Whether `word` comes right before the value, as in `IDENTIFIED WITH … BY "…"` (and
    /// `… REPLACE "…"`, the password it had) or `SET token TO "…"`.
    fn introduces_value(&self, word: &str) -> bool {
        self.clause.is_some_and(|clause| match clause.introduces {
            Introduces::Identified => is_one_of(word, &["by", "as", "using", "replace"]),
            Introduces::Clause | Introduces::Assignment | Introduces::Value => {
                word.eq_ignore_ascii_case("to")
            }
        })
    }

    fn literal(&mut self, literal: &Quoted) -> Option<usize> {
        if self.clause.is_some() || self.is_secret_argument() {
            return Some(self.hide_quoted(literal));
        }
        let content = literal.content(self.sql);
        let text = &self.sql[content.clone()];
        let in_string = secrets_in_connection_string(text);
        if in_string.is_empty() && holds_quoted_secret(text) {
            self.hide(content.clone());
        }
        for secret in in_string {
            self.hide(content.start + secret.start..content.start + secret.end);
        }
        None
    }

    /// MySQL, MongoDB and JSON write strings in double quotes, and most databases names.
    fn double_quoted(&mut self, quoted: &Quoted) -> Option<usize> {
        let is_value = self.clause.is_some() && self.after != After::Other;
        if is_value || self.is_secret_argument() {
            return Some(self.hide_quoted(quoted));
        }
        self.end_value();
        self.after = After::Other;
        None
    }

    fn dollar_quoted(&mut self, body: Range<usize>) {
        if self.clause.is_some() {
            self.hide(body);
            self.end_value();
        } else {
            find_secrets(
                &self.sql[body.clone()],
                self.offset + body.start,
                self.secrets,
            );
        }
        self.after = After::Other;
    }

    fn punct(&mut self, punct: u8, called: Option<&'static [usize]>) {
        let is_operator = matches!(punct, b'=' | b':' | b'<' | b'>' | b'!');
        if !is_operator {
            self.end_value();
        }
        let gives_value = (is_operator || punct == b'(') && self.after != After::Other
            || punct == b'=' && self.introduced(Introduces::Assignment);
        match punct {
            b'(' => {
                self.depth += 1;
                self.calls.extend(called.map(|secrets| Call {
                    depth: self.depth,
                    argument: 0,
                    secrets,
                }));
            }
            b')' => self.close_parenthesis(),
            b',' | b';' => self.separate(),
            _ => {}
        }
        self.after = if gives_value {
            After::Introducer
        } else {
            After::Other
        };
    }

    fn close_parenthesis(&mut self) {
        self.calls.pop_if(|call| call.depth == self.depth);
        self.depth = self.depth.saturating_sub(1);
        if self.clause.is_some_and(|clause| self.depth < clause.depth) {
            self.clause = None;
        }
    }

    /// At a comma or a semicolon, which ends the clause it is in, and an argument.
    fn separate(&mut self) {
        if self.clause.is_some_and(|clause| clause.depth == self.depth) {
            self.clause = None;
        }
        if let Some(call) = self.calls.last_mut()
            && call.depth == self.depth
        {
            call.argument += 1;
        }
    }

    fn is_secret_argument(&self) -> bool {
        self.calls
            .last()
            .is_some_and(|call| call.is_at_secret(self.depth))
    }

    /// Ends a clause that holds one value.
    fn end_value(&mut self) {
        if self.introduced(Introduces::Value) {
            self.clause = None;
        }
    }

    /// Hides what is between the quotes, and returns where the string ends. It may be MySQL's,
    /// where `\'` doesn't end it: taking the longer of the two readings hides the whole of it
    /// either way.
    fn hide_quoted(&mut self, quoted: &Quoted) -> usize {
        let (content, end) = quoted.longest_content(self.sql);
        self.hide(content);
        self.end_value();
        self.after = After::Other;
        end
    }

    fn hide(&mut self, range: Range<usize>) {
        self.secrets
            .push(range.start + self.offset..range.end + self.offset);
    }
}

fn is_one_of(word: &str, words: &[&str]) -> bool {
    words.iter().any(|one| one.eq_ignore_ascii_case(word))
}

/// `0x` and hex digits: a binary literal, as SQL Server and MySQL write one.
fn is_binary_literal(word: &str) -> bool {
    word.strip_prefix("0x")
        .or_else(|| word.strip_prefix("0X"))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit()))
}
