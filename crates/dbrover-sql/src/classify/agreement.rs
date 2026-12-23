//! Whether a database can only read a text as the statement [`super::analyze`] read.
//!
//! The text is parsed here and sent as it was typed, so what it means is decided twice: by
//! `sqlparser`, and by the database. Where a comment or a string ends is what the two may see
//! differently, and then the statement parsed is not the one that runs. So the text is refused
//! unless `sqlparser` and [`tokenize`], which follows each database's own rules, find the same
//! comments, strings and quoted names in it. What both could miss has a rule of its own.

use std::ops::Range;
use std::str::CharIndices;

use sqlparser::tokenizer::{Location, Token as ParserToken, Tokenizer, Whitespace};

use super::Ambiguity;
use crate::dialect::Dialect;
use crate::lexer::{Token, TokenKind, tokenize, tokenize_with_backslash_escapes};

/// Checks that `sql` can only be read one way.
///
/// # Errors
///
/// The [`Ambiguity`] found.
pub(super) fn check(sql: &str, dialect: Dialect) -> Result<(), Ambiguity> {
    let tokens = tokenize(sql, dialect);
    for token in &tokens {
        let text = &sql[token.range.clone()];
        check_comment(text, token.kind)?;
        check_space(text, token.kind, dialect)?;
    }
    if dialect == Dialect::Postgres && backslashes_change_it(sql, &tokens) {
        return Err(Ambiguity::Backslash);
    }
    match parser_enclosures(sql, dialect) {
        Enclosures::Found(found) if found != enclosures(sql, &tokens) => Err(Ambiguity::Enclosure),
        Enclosures::Misplaced => Err(Ambiguity::Enclosure),
        Enclosures::Found(_) | Enclosures::Unreadable => Ok(()),
    }
}

/// The comments some databases read as something else, which the lexers alone don't tell.
fn check_comment(text: &str, kind: TokenKind) -> Result<(), Ambiguity> {
    match kind {
        // Many databases end the comment at a carriage return, and others at a line feed only.
        // One at the comment's very end is a Windows line ending.
        TokenKind::LineComment if text.trim_end_matches('\r').contains('\r') => {
            Err(Ambiguity::CarriageReturn)
        }
        // MySQL and MariaDB run what is in `/*! … */`, some of it depending on their version,
        // and MariaDB alone what is in `/*M! … */`.
        TokenKind::BlockComment
            if ["/*!", "/*M!", "/*m!"]
                .iter()
                .any(|opening| text.starts_with(opening)) =>
        {
            Err(Ambiguity::ExecutableComment)
        }
        _ => Ok(()),
    }
}

/// The spaces outside ASCII, such as a no-break space or U+0085. Both lexers here take them for
/// spaces, while a database may read one as part of a name, which then goes on: `x$$` after it
/// ends the name in DuckDB, rather than opening a string.
fn check_space(text: &str, kind: TokenKind, dialect: Dialect) -> Result<(), Ambiguity> {
    let is_unusual = |c: char| c.is_whitespace() && !c.is_ascii();
    let unusual = match kind {
        TokenKind::Whitespace => text.contains(is_unusual),
        // The space after the dashes is what makes them a comment.
        TokenKind::LineComment if dialect.lexical_rules().dash_comments_need_space => text
            .strip_prefix("--")
            .is_some_and(|rest| rest.starts_with(is_unusual)),
        _ => false,
    };
    if unusual {
        Err(Ambiguity::Space)
    } else {
        Ok(())
    }
}

/// Whether `sql` also reads whole, and otherwise, where a backslash escapes the quote after it
/// in every string: on Redshift, and on PostgreSQL with `standard_conforming_strings` off. A
/// text that leaves a string open when read so, as `LIKE 'a\_' ESCAPE '\'` does, is an error
/// there and not another statement.
fn backslashes_change_it(sql: &str, tokens: &[Token]) -> bool {
    if !sql.contains("\\'") {
        return false;
    }
    // An open string or comment would swallow the semicolon.
    let closed = format!("{sql}\n;");
    let mut escaped = tokenize_with_backslash_escapes(&closed, Dialect::Postgres);
    let whole = escaped
        .pop()
        .is_some_and(|last| last.kind == TokenKind::Semicolon);
    whole && enclosures(&closed, &escaped) != enclosures(sql, tokens)
}

/// What the parser finds in a text.
enum Enclosures {
    Found(Vec<Range<usize>>),
    /// Tokens the parser took from inside another, as from an executable comment.
    Misplaced,
    /// The parser refuses the text itself.
    Unreadable,
}

/// The comments, strings and quoted names among `tokens`, as [`enclosure`] gives them.
fn enclosures(sql: &str, tokens: &[Token]) -> Vec<Range<usize>> {
    tokens
        .iter()
        .filter(|token| {
            matches!(
                token.kind,
                TokenKind::LineComment
                    | TokenKind::BlockComment
                    | TokenKind::String
                    | TokenKind::QuotedIdentifier
            )
        })
        .map(|token| enclosure(sql, token.range.clone()))
        .collect()
}

/// The comments, strings and quoted names `sqlparser` finds in `sql`.
fn parser_enclosures(sql: &str, dialect: Dialect) -> Enclosures {
    let Some(parser) = dialect.sqlparser_dialect() else {
        return Enclosures::Unreadable;
    };
    let Ok(tokens) = Tokenizer::new(parser, sql).tokenize_with_location() else {
        return Enclosures::Unreadable;
    };
    let mut places = Places::of(sql);
    let mut found = Vec::new();
    for token in tokens {
        let (Some(start), Some(end)) = (
            places.byte_at(token.span.start),
            places.byte_at(token.span.end),
        ) else {
            return Enclosures::Misplaced;
        };
        if encloses(&token.token) {
            found.push(enclosure(sql, start..end));
        }
    }
    Enclosures::Found(found)
}

/// Where a comment, string or quoted name starts and ends, leaving out what the two lexers
/// count differently though they read it alike: a string's prefix (`E'…'`, `X'…'`), and the
/// line ending after a line comment.
fn enclosure(sql: &str, range: Range<usize>) -> Range<usize> {
    let text = &sql[range.clone()];
    let prefix = text
        .find(|c: char| !c.is_ascii_alphabetic() && c != '&')
        .unwrap_or(0);
    range.start + prefix..range.start + text.trim_end_matches(['\r', '\n']).len()
}

fn encloses(token: &ParserToken) -> bool {
    match token {
        ParserToken::Word(word) => word.quote_style.is_some(),
        ParserToken::Whitespace(space) => matches!(
            space,
            Whitespace::SingleLineComment { .. } | Whitespace::MultiLineComment(_)
        ),
        ParserToken::SingleQuotedString(_)
        | ParserToken::DoubleQuotedString(_)
        | ParserToken::TripleSingleQuotedString(_)
        | ParserToken::TripleDoubleQuotedString(_)
        | ParserToken::DollarQuotedString(_)
        | ParserToken::SingleQuotedByteStringLiteral(_)
        | ParserToken::DoubleQuotedByteStringLiteral(_)
        | ParserToken::TripleSingleQuotedByteStringLiteral(_)
        | ParserToken::TripleDoubleQuotedByteStringLiteral(_)
        | ParserToken::SingleQuotedRawStringLiteral(_)
        | ParserToken::DoubleQuotedRawStringLiteral(_)
        | ParserToken::TripleSingleQuotedRawStringLiteral(_)
        | ParserToken::TripleDoubleQuotedRawStringLiteral(_)
        | ParserToken::NationalStringLiteral(_)
        | ParserToken::QuoteDelimitedStringLiteral(_)
        | ParserToken::NationalQuoteDelimitedStringLiteral(_)
        | ParserToken::EscapedStringLiteral(_)
        | ParserToken::UnicodeStringLiteral(_)
        | ParserToken::HexStringLiteral(_) => true,
        _ => false,
    }
}

/// Turns `sqlparser`'s lines and columns into byte positions, walking the text once: tokens
/// come in order, so each place is at or after the one before it.
struct Places<'a> {
    rest: CharIndices<'a>,
    at: Location,
}

impl<'a> Places<'a> {
    fn of(sql: &'a str) -> Self {
        Self {
            rest: sql.char_indices(),
            at: Location::new(1, 1),
        }
    }

    /// The byte `location` is at, or `None` when it is behind the last one asked for or past
    /// the end.
    fn byte_at(&mut self, location: Location) -> Option<usize> {
        while self.at < location {
            let (_, passed) = self.rest.next()?;
            if passed == '\n' {
                self.at = Location::new(self.at.line + 1, 1);
            } else {
                self.at.column += 1;
            }
        }
        (self.at == location).then(|| self.rest.offset())
    }
}
