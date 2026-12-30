//! How SQL that DbRover writes itself quotes identifiers and strings, which differs between
//! dialects: MySQL reads `"x"` as a string and `\` inside a string as an escape, and SQL
//! Server reads `"x"` as an identifier only while the session's `QUOTED_IDENTIFIER` is on.

/// The quoting rules of one dialect, for generated SQL. `dbrover-sql`'s `Dialect::quoting`
/// says which applies to a data source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quoting {
    /// Opens a quoted identifier.
    pub identifier_open: char,
    /// Closes a quoted identifier. The same as `identifier_open` except for SQL Server's
    /// `[brackets]`.
    pub identifier_close: char,
    /// How `identifier_close` is written inside a quoted identifier.
    pub identifier_escape: QuoteEscape,
    /// Whether a backslash inside a string literal escapes the next character, so a literal
    /// backslash has to be written twice.
    pub backslash_escapes: bool,
    /// Written before a string literal's opening quote: `N` on SQL Server, where a plain
    /// `'…'` is read in the database's code page and loses the characters it lacks.
    pub string_prefix: &'static str,
    /// Which names read the same without quotes, which [`Self::identifier_if_needed`] leaves
    /// bare.
    pub bare_names: BareNames,
    /// How a quote inside a string literal is written.
    pub quote_escape: QuoteEscape,
    /// What the catalog calls a function or a procedure.
    pub routine_names: RoutineNames,
}

/// What a dialect's driver names a function or a procedure in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutineNames {
    /// By its name as the database stores it, like any other object.
    Stored,
    /// By its signature, as [`Quoting::signature`] writes it, where functions may share a name.
    /// It is SQL already, and must not be quoted as a whole.
    Signature,
}

/// How a dialect writes the closing quote inside a string literal or a quoted identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteEscape {
    /// Doubled, as the SQL standard writes it: `'it''s'`.
    Doubled,
    /// After a backslash: `'it\'s'`. Databricks reads `'it''s'` as two strings side by side,
    /// which Spark joins into `its`. BigQuery refuses that, and reads two quotes in a row at
    /// the start of a string as the start of a `'''…'''` one, which ends elsewhere.
    ///
    /// Inside a quoted identifier, a backslash itself is then written twice.
    Backslash,
}

/// Which names a dialect reads the same quoted or not, so that text a person reads may leave
/// them bare: that depends on how the dialect folds the case of an unquoted name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BareNames {
    /// Plain lowercase names, which read the same in every dialect that folds unquoted names
    /// to lowercase (PostgreSQL) or matches them whatever their case.
    Lowercase,
    /// Plain uppercase names, which may hold `$` after their first character, and aren't one
    /// of `reserved` (uppercase): Snowflake folds unquoted names to uppercase, as the SQL
    /// standard does, so `ORDERS` is the table created as `orders`, and `"orders"` another.
    Uppercase { reserved: &'static [&'static str] },
}

impl Quoting {
    /// Standard SQL, as PostgreSQL and SQLite read it: `"identifier"`, `'it''s'`.
    pub const STANDARD: Self = Self {
        identifier_open: '"',
        identifier_close: '"',
        identifier_escape: QuoteEscape::Doubled,
        backslash_escapes: false,
        string_prefix: "",
        bare_names: BareNames::Lowercase,
        quote_escape: QuoteEscape::Doubled,
        routine_names: RoutineNames::Stored,
    };

    /// Quotes `name` even where it needs no quoting, as generated statements must not depend
    /// on whether a name happens to be a keyword.
    pub fn identifier(self, name: &str) -> String {
        let (open, close) = (self.identifier_open, self.identifier_close);
        let escaped = match self.identifier_escape {
            QuoteEscape::Doubled => name.replace(close, &format!("{close}{close}")),
            QuoteEscape::Backslash => name
                .replace('\\', "\\\\")
                .replace(close, &format!("\\{close}")),
        };
        format!("{open}{escaped}{close}")
    }

    /// Quotes `name` unless it reads the same without quotes (see [`BareNames`]). For text a
    /// person reads and edits, such as completions.
    pub fn identifier_if_needed(self, name: &str) -> String {
        if self.bare_names.reads_bare(name) {
            name.to_owned()
        } else {
            self.identifier(name)
        }
    }

    /// `name(arguments)`, the name quoted unless it reads the same without, so that a name
    /// holding parentheses or a whole statement stays a name.
    pub fn signature(self, name: &str, arguments: &str) -> String {
        format!("{}({arguments})", self.identifier_if_needed(name))
    }

    /// The name and the arguments [`Self::signature`] wrote, the name without its quotes.
    /// `None` for text of another shape.
    pub fn read_signature(self, signature: &str) -> Option<(String, &str)> {
        let (name, rest) = match signature.strip_prefix(self.identifier_open) {
            Some(quoted) => self.read_quoted(quoted)?,
            None => {
                let end = signature.find('(')?;
                (signature[..end].to_owned(), &signature[end..])
            }
        };
        let arguments = rest.strip_prefix('(')?.strip_suffix(')')?;
        Some((name, arguments))
    }

    /// The name `quoted` starts with, up to its closing quote, and the text after that.
    fn read_quoted(self, quoted: &str) -> Option<(String, &str)> {
        let close = self.identifier_close;
        let mut name = String::new();
        let mut chars = quoted.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let escapes = match self.identifier_escape {
                QuoteEscape::Doubled => {
                    c == close && chars.peek().is_some_and(|&(_, next)| next == close)
                }
                QuoteEscape::Backslash => c == '\\',
            };
            if escapes {
                name.push(chars.next()?.1);
            } else if c == close {
                return Some((name, &quoted[at + c.len_utf8()..]));
            } else {
                name.push(c);
            }
        }
        None
    }

    /// `text` as a string literal.
    pub fn string_literal(self, text: &str) -> String {
        let escaped = if self.backslash_escapes {
            text.replace('\\', "\\\\")
        } else {
            text.to_owned()
        };
        let quote = match self.quote_escape {
            QuoteEscape::Doubled => "''",
            QuoteEscape::Backslash => "\\'",
        };
        format!("{}'{}'", self.string_prefix, escaped.replace('\'', quote))
    }
}

impl BareNames {
    fn reads_bare(self, name: &str) -> bool {
        let mut chars = name.chars();
        match self {
            Self::Lowercase => {
                chars
                    .next()
                    .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
                    && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            }
            Self::Uppercase { reserved } => {
                chars
                    .next()
                    .is_some_and(|first| first.is_ascii_uppercase() || first == '_')
                    && chars.all(|c| {
                        c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$')
                    })
                    && !reserved.contains(&name)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKTICKS: Quoting = Quoting {
        identifier_open: '`',
        identifier_close: '`',
        identifier_escape: QuoteEscape::Doubled,
        backslash_escapes: true,
        string_prefix: "",
        bare_names: BareNames::Lowercase,
        quote_escape: QuoteEscape::Doubled,
        routine_names: RoutineNames::Stored,
    };

    const BACKSLASHES: Quoting = Quoting {
        identifier_escape: QuoteEscape::Backslash,
        quote_escape: QuoteEscape::Backslash,
        ..BACKTICKS
    };

    const BRACKETS: Quoting = Quoting {
        identifier_open: '[',
        identifier_close: ']',
        identifier_escape: QuoteEscape::Doubled,
        backslash_escapes: false,
        string_prefix: "N",
        bare_names: BareNames::Lowercase,
        quote_escape: QuoteEscape::Doubled,
        routine_names: RoutineNames::Stored,
    };

    const UPPERCASE: Quoting = Quoting {
        bare_names: BareNames::Uppercase {
            reserved: &["ORDER", "TABLE"],
        },
        ..Quoting::STANDARD
    };

    #[test]
    fn quotes_identifiers_escaping_the_quote_inside() {
        let cases = [
            (Quoting::STANDARD, "users", "\"users\"", "users"),
            (
                Quoting::STANDARD,
                "Order \"Items\"",
                "\"Order \"\"Items\"\"\"",
                "\"Order \"\"Items\"\"\"",
            ),
            (BACKTICKS, "order`s", "`order``s`", "`order``s`"),
            (BACKTICKS, "Users", "`Users`", "`Users`"),
            (BACKTICKS, "users_2", "`users_2`", "users_2"),
            (BACKTICKS, r"a\`b", r"`a\``b`", r"`a\``b`"),
            (BACKSLASHES, r"a\`b", r"`a\\\`b`", r"`a\\\`b`"),
            (BACKSLASHES, r"a\", r"`a\\`", r"`a\\`"),
            (BRACKETS, "a]b[c", "[a]]b[c]", "[a]]b[c]"),
            (BRACKETS, "order", "[order]", "order"),
            (UPPERCASE, "ORDERS", "\"ORDERS\"", "ORDERS"),
            (UPPERCASE, "MY$TABLE_2", "\"MY$TABLE_2\"", "MY$TABLE_2"),
            (UPPERCASE, "_X", "\"_X\"", "_X"),
            (UPPERCASE, "orders", "\"orders\"", "\"orders\""),
            (UPPERCASE, "Orders", "\"Orders\"", "\"Orders\""),
            (UPPERCASE, "ORDER", "\"ORDER\"", "\"ORDER\""),
            (UPPERCASE, "$X", "\"$X\"", "\"$X\""),
            (UPPERCASE, "2X", "\"2X\"", "\"2X\""),
            (Quoting::STANDARD, "MY$T", "\"MY$T\"", "\"MY$T\""),
        ];
        for (quoting, name, always, if_needed) in cases {
            assert_eq!(quoting.identifier(name), always, "{name}");
            assert_eq!(quoting.identifier_if_needed(name), if_needed, "{name}");
        }
    }

    #[test]
    fn a_signature_reads_back_into_its_name_and_arguments() {
        let names = [
            "refresh_totals",
            "Total",
            "odd(name",
            "x(); DROP TABLE orders; --",
            r#"a "b" ``c`` ]d\"#,
        ];
        for quoting in [Quoting::STANDARD, BACKTICKS, BACKSLASHES, BRACKETS] {
            for name in names {
                for arguments in ["", "integer, numeric(10,2)", "\"a) (b\" integer"] {
                    let signature = quoting.signature(name, arguments);
                    assert_eq!(
                        quoting.read_signature(&signature),
                        Some((name.to_owned(), arguments)),
                        "{signature}"
                    );
                }
            }
        }
        assert_eq!(
            Quoting::STANDARD.signature("x(); DROP TABLE orders; --", ""),
            "\"x(); DROP TABLE orders; --\"()"
        );
        for other in [
            "total",
            "total(integer",
            "\"total(integer)",
            "\"total\" (integer)",
        ] {
            assert_eq!(Quoting::STANDARD.read_signature(other), None, "{other}");
        }
    }

    #[test]
    fn escapes_backslashes_only_where_they_are_escapes() {
        let text = r"it's C:\temp";

        assert_eq!(Quoting::STANDARD.string_literal(text), r"'it''s C:\temp'");
        assert_eq!(BACKTICKS.string_literal(text), r"'it''s C:\\temp'");
        assert_eq!(BACKSLASHES.string_literal(text), r"'it\'s C:\\temp'");
        assert_eq!(BRACKETS.string_literal("José"), "N'José'");
    }
}
