use std::ops::Range;

use crate::dialect::{Dialect, LexicalRules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Whitespace,
    LineComment,
    BlockComment,
    /// A string literal, including dollar-quoted bodies.
    String,
    QuotedIdentifier,
    Number,
    /// A keyword or an unquoted identifier; see [`is_keyword`](crate::is_keyword).
    Word,
    Semicolon,
    /// Any other single character: operators, parentheses, commas, `$1` markers…
    Punctuation,
}

impl TokenKind {
    /// Whitespace and comments: tokens with no meaning to the database.
    pub fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace | Self::LineComment | Self::BlockComment
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
}

/// Splits `sql` into tokens that together cover every byte of it, in order.
pub fn tokenize(sql: &str, dialect: Dialect) -> Vec<Token> {
    tokenize_by(sql, dialect.lexical_rules())
}

/// As [`tokenize`], where a backslash escapes the next character of every string.
pub(crate) fn tokenize_with_backslash_escapes(sql: &str, dialect: Dialect) -> Vec<Token> {
    let rules = LexicalRules {
        backslash_escapes: true,
        ..dialect.lexical_rules()
    };
    tokenize_by(sql, rules)
}

fn tokenize_by(sql: &str, rules: LexicalRules) -> Vec<Token> {
    let mut lexer = Lexer {
        sql,
        position: 0,
        rules,
    };
    let mut tokens = Vec::new();
    while lexer.position < sql.len() {
        let start = lexer.position;
        let kind = lexer.next_kind();
        tokens.push(Token {
            kind,
            range: start..lexer.position,
        });
    }
    tokens
}

/// The statement's first word, lowercased, skipping comments: usually its verb (`select`,
/// `update`, `create`, …).
pub fn first_word(sql: &str, dialect: Dialect) -> Option<String> {
    tokenize(sql, dialect)
        .into_iter()
        .find(|token| !token.kind.is_trivia())
        .filter(|token| token.kind == TokenKind::Word)
        .map(|token| sql[token.range].to_ascii_lowercase())
}

struct Lexer<'a> {
    sql: &'a str,
    position: usize,
    rules: LexicalRules,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.sql[self.position..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_second(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.position += c.len_utf8();
        Some(c)
    }

    fn bump_while(&mut self, predicate: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&predicate) {
            self.bump();
        }
    }

    /// Consumes one token, which always advances by at least one character.
    fn next_kind(&mut self) -> TokenKind {
        let Some(first) = self.peek() else {
            return TokenKind::Whitespace;
        };
        let second = self.peek_second();
        match (first, second) {
            (c, _) if c.is_whitespace() => {
                self.bump_while(char::is_whitespace);
                TokenKind::Whitespace
            }
            ('-', Some('-')) if self.dashes_start_comment() => self.line_comment(),
            ('#', _) if self.rules.hash_comments => self.line_comment(),
            ('/', Some('/')) if self.rules.slash_comments && !self.follows_colon() => {
                self.line_comment()
            }
            ('/', Some('*')) => self.block_comment(),
            ('\'', _) => self.string('\''),
            (c, _) if is_word_start(c) && self.string_prefix_length().is_some() => {
                self.prefixed_string()
            }
            ('e' | 'E', Some('\'')) if self.rules.escape_strings => {
                self.bump();
                self.escape_string()
            }
            ('n' | 'N', Some('\'')) if self.rules.national_strings => {
                self.bump();
                self.quoted('\'', TokenKind::String)
            }
            ('"', _) if self.rules.double_quoted_strings => self.string('"'),
            ('"', _) => self.quoted('"', TokenKind::QuotedIdentifier),
            ('`', _) if self.rules.backtick_identifiers => {
                self.quoted('`', TokenKind::QuotedIdentifier)
            }
            ('[', _) if self.rules.bracket_identifiers => self.bracketed(),
            ('$', _) if self.rules.dollar_quoting => self.dollar(),
            (c, _) if c.is_ascii_digit() => self.number(),
            ('.', Some(c)) if c.is_ascii_digit() => self.number(),
            ('@' | '#', Some(next)) if self.rules.sigil_identifiers && is_sigil_word_part(next) => {
                self.word()
            }
            (c, _) if is_word_start(c) => self.word(),
            (';', _) => {
                self.bump();
                TokenKind::Semicolon
            }
            _ => {
                self.bump();
                TokenKind::Punctuation
            }
        }
    }

    /// `--` is a comment, except in a dialect where it needs whitespace (or the end of the
    /// text) after it: there `1--1` is one minus minus one.
    fn dashes_start_comment(&self) -> bool {
        !self.rules.dash_comments_need_space
            || self.rest()[2..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
    }

    /// Whether the text so far ends in `:` and any slashes. Then a `//` is a URL's, as in
    /// Snowflake's `PUT file:///tmp/a.csv @stage`, which Snowflake's clients read so, rather
    /// than a comment that would swallow the statement's `;`.
    fn follows_colon(&self) -> bool {
        self.sql[..self.position]
            .trim_end_matches('/')
            .ends_with(':')
    }

    fn word(&mut self) -> TokenKind {
        let rules = self.rules;
        self.bump();
        self.bump_while(|c| is_word_part(c, rules));
        TokenKind::Word
    }

    /// `[name]`, where `]]` stands for `]`. Only SQL Server reads it so, but SQLite has no
    /// way to write `]` in a bracketed name at all, so no valid SQLite reads differently.
    fn bracketed(&mut self) -> TokenKind {
        self.bump();
        while let Some(c) = self.bump() {
            if c == ']' {
                if self.peek() == Some(']') {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        TokenKind::QuotedIdentifier
    }

    fn line_comment(&mut self) -> TokenKind {
        self.bump_while(|c| c != '\n');
        TokenKind::LineComment
    }

    /// `/* … */`, nested or ending at the first `*/` as the dialect has it.
    fn block_comment(&mut self) -> TokenKind {
        self.position += 2;
        let mut depth = 1;
        while depth > 0 {
            if self.rest().starts_with("*/") {
                self.position += 2;
                depth -= 1;
            } else if self.rules.nested_block_comments && self.rest().starts_with("/*") {
                self.position += 2;
                depth += 1;
            } else if self.bump().is_none() {
                break;
            }
        }
        TokenKind::BlockComment
    }

    /// A string opening with `quote`: triple-quoted where the dialect has those, else quoted.
    fn string(&mut self, quote: char) -> TokenKind {
        let triple = if quote == '"' { "\"\"\"" } else { "'''" };
        if self.rules.triple_quoted_strings && self.rest().starts_with(triple) {
            self.triple_quoted(triple)
        } else {
            self.quoted(quote, TokenKind::String)
        }
    }

    /// How many characters of GoogleSQL's string prefix (`r`, `b`, `rb`, `br`, in any case)
    /// start the rest, right before a quote; `None` where none does, or the dialect has none.
    fn string_prefix_length(&self) -> Option<usize> {
        if !self.rules.string_prefixes {
            return None;
        }
        let is_prefix = |c: &u8| matches!(c.to_ascii_lowercase(), b'r' | b'b');
        let is_quote = |c: &u8| matches!(c, b'\'' | b'"');
        match self.rest().as_bytes() {
            [first, quote, ..] if is_prefix(first) && is_quote(quote) => Some(1),
            [first, second, quote, ..]
                if is_prefix(first)
                    && is_prefix(second)
                    && !first.eq_ignore_ascii_case(second)
                    && is_quote(quote) =>
            {
                Some(2)
            }
            _ => None,
        }
    }

    /// A string after its prefix. A raw string is read like any other: its backslashes are
    /// kept rather than escapes, but one still keeps the quote after it from ending the
    /// string, which is why a raw string can't end in an odd number of backslashes.
    fn prefixed_string(&mut self) -> TokenKind {
        let Some(length) = self.string_prefix_length() else {
            return self.word();
        };
        self.position += length;
        let quote = if self.peek() == Some('"') { '"' } else { '\'' };
        self.string(quote)
    }

    /// `'''…'''` or `"""…"""`, ending at the first three quotes a backslash doesn't escape.
    fn triple_quoted(&mut self, delimiter: &str) -> TokenKind {
        self.position += delimiter.len();
        while !self.rest().is_empty() {
            if self.rest().starts_with(delimiter) {
                self.position += delimiter.len();
                break;
            }
            if self.bump() == Some('\\') {
                self.bump();
            }
        }
        TokenKind::String
    }

    /// Text between `quote`s, where a doubled quote stands for itself (`'it''s'`), and, in a
    /// string of a dialect with backslash escapes (or a name, where those escape names too),
    /// `\` escapes the next character.
    fn quoted(&mut self, quote: char, kind: TokenKind) -> TokenKind {
        let backslash_escapes = if kind == TokenKind::String {
            self.rules.backslash_escapes
        } else {
            self.rules.backslash_escapes_in_identifiers
        };
        self.bump();
        while let Some(c) = self.bump() {
            if c == '\\' && backslash_escapes {
                self.bump();
            } else if c == quote {
                if self.peek() == Some(quote) {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        kind
    }

    /// PostgreSQL `E'…'`, where a backslash escapes the next character, quotes included.
    fn escape_string(&mut self) -> TokenKind {
        self.bump();
        while let Some(c) = self.bump() {
            match c {
                '\\' => {
                    self.bump();
                }
                '\'' if self.peek() == Some('\'') => {
                    self.bump();
                }
                '\'' => break,
                _ => {}
            }
        }
        TokenKind::String
    }

    /// `$tag$ … $tag$` (dollar quoting) or `$1` (a parameter marker).
    fn dollar(&mut self) -> TokenKind {
        let tag_length = self.rest()[1..]
            .find(|c: char| !is_plain_word_part(c))
            .unwrap_or(self.rest().len() - 1);
        let tag = &self.rest()[..tag_length + 1];
        let opens_quote = self.rest()[tag_length + 1..].starts_with('$')
            && !tag[1..].starts_with(|c: char| c.is_ascii_digit());
        if !opens_quote {
            self.bump();
            return TokenKind::Punctuation;
        }
        let delimiter = format!("{tag}$");
        self.position += delimiter.len();
        match self.rest().find(&delimiter) {
            Some(end) => self.position += end + delimiter.len(),
            None => self.position = self.sql.len(),
        }
        TokenKind::String
    }

    fn number(&mut self) -> TokenKind {
        self.bump();
        self.bump_while(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
        TokenKind::Number
    }
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_word_part(c: char, rules: LexicalRules) -> bool {
    is_plain_word_part(c)
        || (c == '$' && rules.dollar_in_identifiers)
        || (matches!(c, '@' | '#') && rules.sigil_identifiers)
}

/// What may follow a Transact-SQL `@` or `#` for the two to be one name: `@@rowcount`,
/// `##global`, `@x`. Anything else leaves the sigil a character of its own.
fn is_sigil_word_part(c: char) -> bool {
    is_word_start(c) || matches!(c, '@' | '#')
}

/// A character of an identifier in every dialect; also what a `$tag$` is made of.
fn is_plain_word_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(sql: &str, dialect: Dialect) -> Vec<(TokenKind, &str)> {
        tokenize(sql, dialect)
            .into_iter()
            .filter(|token| token.kind != TokenKind::Whitespace)
            .map(|token| (token.kind, &sql[token.range]))
            .collect()
    }

    #[test]
    fn covers_the_input_without_gaps() {
        let sql = "SELECT 'a;b', \"x\"\"y\" -- c\n/* d */ FROM t WHERE é = $1; $$ body; $$";
        let tokens = tokenize(sql, Dialect::Postgres);

        let mut expected_start = 0;
        for token in &tokens {
            assert_eq!(token.range.start, expected_start);
            expected_start = token.range.end;
        }
        assert_eq!(expected_start, sql.len());
    }

    /// Input, dialect, and the expected non-whitespace tokens.
    type Case = (&'static str, Dialect, Vec<(TokenKind, &'static str)>);

    #[test]
    fn recognises_dialect_specific_quoting() {
        use TokenKind::*;
        let cases: [Case; 18] = [
            (
                "$fn$ a; $x$ b $fn$ ;",
                Dialect::Postgres,
                vec![(String, "$fn$ a; $x$ b $fn$"), (Semicolon, ";")],
            ),
            (
                "$1 + $2",
                Dialect::Postgres,
                vec![
                    (Punctuation, "$"),
                    (Number, "1"),
                    (Punctuation, "+"),
                    (Punctuation, "$"),
                    (Number, "2"),
                ],
            ),
            (
                r"E'it\'s' x",
                Dialect::Postgres,
                vec![(String, r"E'it\'s'"), (Word, "x")],
            ),
            (
                "/* a /* b */ c */ d",
                Dialect::Postgres,
                vec![(BlockComment, "/* a /* b */ c */"), (Word, "d")],
            ),
            (
                "[my col] `x` ;",
                Dialect::Sqlite,
                vec![
                    (QuotedIdentifier, "[my col]"),
                    (QuotedIdentifier, "`x`"),
                    (Semicolon, ";"),
                ],
            ),
            (
                "'unterminated; string",
                Dialect::Sqlite,
                vec![(String, "'unterminated; string")],
            ),
            (
                r#"select 'it\'s', "a \"b\"", `my``col`, a$b"#,
                Dialect::Mysql,
                vec![
                    (Word, "select"),
                    (String, r"'it\'s'"),
                    (Punctuation, ","),
                    (String, r#""a \"b\"""#),
                    (Punctuation, ","),
                    (QuotedIdentifier, "`my``col`"),
                    (Punctuation, ","),
                    (Word, "a$b"),
                ],
            ),
            (
                "# note\nselect 1--1, 2 -- end\n",
                Dialect::Mysql,
                vec![
                    (LineComment, "# note"),
                    (Word, "select"),
                    (Number, "1"),
                    (Punctuation, "-"),
                    (Punctuation, "-"),
                    (Number, "1"),
                    (Punctuation, ","),
                    (Number, "2"),
                    (LineComment, "-- end"),
                ],
            ),
            (
                r"'C:\\' x",
                Dialect::Mysql,
                vec![(String, r"'C:\\'"), (Word, "x")],
            ),
            (
                "select [a]]b], N'it''s', @x, @@rowcount, #tmp, ##g, a$b#c from \"t\"",
                Dialect::SqlServer,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "[a]]b]"),
                    (Punctuation, ","),
                    (String, "N'it''s'"),
                    (Punctuation, ","),
                    (Word, "@x"),
                    (Punctuation, ","),
                    (Word, "@@rowcount"),
                    (Punctuation, ","),
                    (Word, "#tmp"),
                    (Punctuation, ","),
                    (Word, "##g"),
                    (Punctuation, ","),
                    (Word, "a$b#c"),
                    (Word, "from"),
                    (QuotedIdentifier, "\"t\""),
                ],
            ),
            (
                "/* a /* b */ c */ x @ 1, n'x'",
                Dialect::SqlServer,
                vec![
                    (BlockComment, "/* a /* b */ c */"),
                    (Word, "x"),
                    (Punctuation, "@"),
                    (Number, "1"),
                    (Punctuation, ","),
                    (String, "n'x'"),
                ],
            ),
            (
                r#"select `a b`, "c", 'it\'s', $$x;y$$ # note"#,
                Dialect::ClickHouse,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "`a b`"),
                    (Punctuation, ","),
                    (QuotedIdentifier, "\"c\""),
                    (Punctuation, ","),
                    (String, r"'it\'s'"),
                    (Punctuation, ","),
                    (String, "$$x;y$$"),
                    (LineComment, "# note"),
                ],
            ),
            // Trino's names in `"…"`, Athena's DDL's in backquotes, and no `$` in names, no
            // backslash escapes and no nested comments.
            (
                "select `a b`, \"c\", 'it''s\\', x$ /* /* */ 1",
                Dialect::Trino,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "`a b`"),
                    (Punctuation, ","),
                    (QuotedIdentifier, "\"c\""),
                    (Punctuation, ","),
                    (String, "'it''s\\'"),
                    (Punctuation, ","),
                    (Word, "x"),
                    (Punctuation, "$"),
                    (BlockComment, "/* /* */"),
                    (Number, "1"),
                ],
            ),
            // GoogleSQL: a whole path in backquotes, strings in either quote with backslash
            // escapes, which names take too, `#` comments and block comments that don't nest.
            (
                r#"select `my-project.sales.orders`, `a\`b`, "it's", 'a\'b', x$ # note
-- dash
/* a /* b */ c"#,
                Dialect::BigQuery,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "`my-project.sales.orders`"),
                    (Punctuation, ","),
                    (QuotedIdentifier, r"`a\`b`"),
                    (Punctuation, ","),
                    (String, "\"it's\""),
                    (Punctuation, ","),
                    (String, r"'a\'b'"),
                    (Punctuation, ","),
                    (Word, "x"),
                    (Punctuation, "$"),
                    (LineComment, "# note"),
                    (LineComment, "-- dash"),
                    (BlockComment, "/* a /* b */"),
                    (Word, "c"),
                ],
            ),
            // GoogleSQL's triple-quoted strings, over lines, and its raw and bytes prefixes in
            // any order and case; a prefix without a quote after it is a name.
            (
                "'''x\n'y'' z''' \"\"\"a \\\"\"\" b\"\"\" r'\\d+\\'' b'\\x00' RB'''raw''' bR\"x\" rb br'",
                Dialect::BigQuery,
                vec![
                    (String, "'''x\n'y'' z'''"),
                    (String, "\"\"\"a \\\"\"\" b\"\"\""),
                    (String, "r'\\d+\\''"),
                    (String, "b'\\x00'"),
                    (String, "RB'''raw'''"),
                    (String, "bR\"x\""),
                    (Word, "rb"),
                    (String, "br'"),
                ],
            ),
            // Snowflake: `"…"` names, `'…'` strings with backslash escapes, `$$` bodies, `$`
            // inside names, `//` comments (but not a URL's `//`), and `$1` and `$name` as a
            // sign before a word or number.
            (
                "select \"a\"\"b\", 'it\\'s', $$ x; y $$, system$typeof(v), $1, $var // note\n\
                 put file:///tmp/a.csv @s; /* c */",
                Dialect::Snowflake,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "\"a\"\"b\""),
                    (Punctuation, ","),
                    (String, "'it\\'s'"),
                    (Punctuation, ","),
                    (String, "$$ x; y $$"),
                    (Punctuation, ","),
                    (Word, "system$typeof"),
                    (Punctuation, "("),
                    (Word, "v"),
                    (Punctuation, ")"),
                    (Punctuation, ","),
                    (Punctuation, "$"),
                    (Number, "1"),
                    (Punctuation, ","),
                    (Punctuation, "$"),
                    (Word, "var"),
                    (LineComment, "// note"),
                    (Word, "put"),
                    (Word, "file"),
                    (Punctuation, ":"),
                    (Punctuation, "/"),
                    (Punctuation, "/"),
                    (Punctuation, "/"),
                    (Word, "tmp"),
                    (Punctuation, "/"),
                    (Word, "a"),
                    (Punctuation, "."),
                    (Word, "csv"),
                    (Punctuation, "@"),
                    (Word, "s"),
                    (Semicolon, ";"),
                    (BlockComment, "/* c */"),
                ],
            ),
            // Databricks: `` `…` `` names with a doubled backquote, strings in either quote with
            // backslash escapes, a raw string, and block comments that nest.
            (
                "select `a``b`, \"it\\\"s\", 'x\\'y', r'C:\\t' /* a /* b */ c */ from t",
                Dialect::Databricks,
                vec![
                    (Word, "select"),
                    (QuotedIdentifier, "`a``b`"),
                    (Punctuation, ","),
                    (String, "\"it\\\"s\""),
                    (Punctuation, ","),
                    (String, "'x\\'y'"),
                    (Punctuation, ","),
                    (String, "r'C:\\t'"),
                    (BlockComment, "/* a /* b */ c */"),
                    (Word, "from"),
                    (Word, "t"),
                ],
            ),
            // Only Transact-SQL has `@` names; elsewhere `@p` is a parameter marker's sign.
            (
                "@p N'x'",
                Dialect::Sqlite,
                vec![
                    (Punctuation, "@"),
                    (Word, "p"),
                    (Word, "N"),
                    (String, "'x'"),
                ],
            ),
        ];

        for (sql, dialect, expected) in cases {
            assert_eq!(kinds(sql, dialect), expected, "{sql}");
        }
    }

    /// CQL's `//` comments, `$$` strings and `''` quotes, with no backslash escapes; `//` is two
    /// divisions elsewhere.
    #[test]
    fn reads_cql_comments_and_strings() {
        use TokenKind::*;
        assert_eq!(
            kinds("a // b\n$$ c; $$ 'it''s \\' /* d */", Dialect::Cassandra),
            [
                (Word, "a"),
                (LineComment, "// b"),
                (String, "$$ c; $$"),
                (String, "'it''s \\'"),
                (BlockComment, "/* d */"),
            ]
        );
        assert_eq!(
            kinds("a // b", Dialect::Postgres),
            [
                (Word, "a"),
                (Punctuation, "/"),
                (Punctuation, "/"),
                (Word, "b")
            ]
        );
    }

    /// What DbRover generates must read back as one token in its own dialect: a quoted name
    /// as one identifier, a literal as one string, whatever quotes and backslashes they hold.
    #[test]
    fn generated_quoting_reads_back_as_one_token() {
        for dialect in Dialect::ALL {
            let quoting = dialect.quoting();
            for awkward in AWKWARD {
                let cases = [
                    (quoting.identifier(awkward), TokenKind::QuotedIdentifier),
                    (quoting.string_literal(awkward), TokenKind::String),
                ];
                for (sql, kind) in cases {
                    assert_eq!(kinds(&sql, dialect), [(kind, sql.as_str())], "{dialect:?}");
                }
            }
        }
    }

    const AWKWARD: [&str; 9] = [
        r#"it's "a" `b` \ c"#,
        "'",
        "''",
        "\"",
        "`",
        "]",
        r"\",
        r"\'; DROP TABLE t; -- ",
        r"\`; DROP TABLE t; -- ",
    ];

    /// Two of them in one statement can't pair their quotes with each other's.
    #[test]
    fn generated_quoting_keeps_a_statement_whole() {
        for dialect in Dialect::ALL {
            let quoting = dialect.quoting();
            for first in AWKWARD {
                for second in ["'; DROP TABLE t; -- ", "`; DROP TABLE t; -- "] {
                    let sql = format!(
                        "SELECT * FROM {} WHERE {} = {} AND b = {}",
                        quoting.identifier(first),
                        quoting.identifier(second),
                        quoting.string_literal(first),
                        quoting.string_literal(second),
                    );
                    let statements = crate::split_statements(&sql, dialect);
                    assert_eq!(statements.len(), 1, "{dialect:?}: {sql}");
                }
            }
        }
    }
}

/// `sql` with each token longer than `longest` characters cut by [`dbrover_core::shortened`],
/// for the history and the log: a literal of a file's bytes would bury the statement around it.
pub fn shortened_tokens(sql: &str, dialect: Dialect, longest: usize) -> String {
    let mut shortened = String::with_capacity(sql.len().min(longest * 4));
    for token in tokenize(sql, dialect) {
        let text = &sql[token.range];
        shortened.push_str(&dbrover_core::shortened(text, longest));
    }
    shortened
}

#[cfg(test)]
mod shortened_tests {
    use super::*;

    #[test]
    fn cuts_only_tokens_past_the_limit() {
        let sql = format!(
            "UPDATE \"photos\" SET \"photo\" = X'{}' WHERE \"id\" = '7'",
            "AB".repeat(1000)
        );
        assert_eq!(
            shortened_tokens(&sql, Dialect::Sqlite, 64),
            "UPDATE \"photos\" SET \"photo\" = X'ABABABABABABABABABABABABABABABA…' (2.0 KB) \
             WHERE \"id\" = '7'"
        );
        let short = "SELECT 1";
        assert_eq!(shortened_tokens(short, Dialect::Sqlite, 64), short);
    }
}
