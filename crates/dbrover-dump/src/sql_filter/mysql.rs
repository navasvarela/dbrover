//! A MySQL or MariaDB dump on its way to its client.

use super::{SqlFilter, contains, find, quote_end, word_length};

/// Takes the `DEFINER=…` clause out of each view, routine, trigger and event a dump creates.
///
/// Text is read as the server reads it, so only a clause that is itself read as SQL is taken
/// out, and where `mysqldump` and `mariadb-dump` write one: right after `CREATE`, which may be
/// in a versioned comment (`/*!50003 CREATE*/ /*!50017 DEFINER=…*/`).
#[derive(Debug)]
pub struct DefinerFilter {
    position: Position,
    /// The words and signs of the statement being read, as far as a clause can follow them.
    start: Vec<Vec<u8>>,
    /// What ends a statement: `;`, or what the dump's last `DELIMITER` line says.
    delimiter: Vec<u8>,
    mode: SqlMode,
}

/// What the text about to be read is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    Code,
    Quoted(u8),
    /// `/* … */`, which holds no comment of its own, as one that starts `/*!` can.
    Comment,
}

/// What a dump's `sql_mode` says of its quotes: a routine's text is read in the mode it was
/// written in, which the dump sets before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SqlMode {
    /// Not `NO_BACKSLASH_ESCAPES`.
    backslash_escapes: bool,
    /// `ANSI_QUOTES`: `"…"` is a name, in which a backslash is itself.
    double_quoted_names: bool,
}

/// Words and signs kept of a statement: one more than `CREATE OR REPLACE ALGORITHM = UNDEFINED`,
/// so a longer statement is told from it.
const START_KEPT: usize = 7;

const DEFINER: &[u8] = b"DEFINER=";

impl Default for SqlMode {
    fn default() -> Self {
        Self {
            backslash_escapes: true,
            double_quoted_names: false,
        }
    }
}

impl SqlMode {
    /// The mode `line` sets, if it is the one that comes before a routine:
    /// `/*!50003 SET sql_mode = '…' */`, or `= @saved_sql_mode` to go back after it.
    fn set_by(line: &[u8]) -> Option<Self> {
        let value = line
            .strip_prefix(b"/*!50003 SET sql_mode")?
            .trim_ascii_start()
            .strip_prefix(b"=")?;
        Some(Self {
            backslash_escapes: !contains(value, b"NO_BACKSLASH_ESCAPES"),
            double_quoted_names: contains(value, b"ANSI_QUOTES"),
        })
    }

    fn escapes_in(self, quote: u8) -> bool {
        match quote {
            b'\'' => self.backslash_escapes,
            b'"' => self.backslash_escapes && !self.double_quoted_names,
            _ => false,
        }
    }
}

impl Default for DefinerFilter {
    fn default() -> Self {
        Self {
            position: Position::Code,
            start: Vec::new(),
            delimiter: b";".to_vec(),
            mode: SqlMode::default(),
        }
    }
}

impl DefinerFilter {
    /// The length of the clause `rest` starts with, where a dump program writes one.
    fn definer(&self, rest: &[u8]) -> Option<usize> {
        if self.position != Position::Code || !self.takes_a_definer() {
            return None;
        }
        let account = rest.strip_prefix(DEFINER)?;
        Some(DEFINER.len() + account_length(account)?)
    }

    fn takes_a_definer(&self) -> bool {
        let words: Vec<&[u8]> = self.start.iter().map(Vec::as_slice).collect();
        matches!(
            words[..],
            [b"CREATE"]
                | [b"CREATE", b"OR", b"REPLACE"]
                | [b"CREATE", b"ALGORITHM", b"=", _]
                | [b"CREATE", b"OR", b"REPLACE", b"ALGORITHM", b"=", _]
        )
    }

    /// The length of what `rest` starts with, moving `position` on past it.
    fn read(&mut self, rest: &[u8]) -> usize {
        let end = match self.position {
            Position::Code => return self.read_code(rest),
            Position::Quoted(quote) => quote_end(rest, quote, self.mode.escapes_in(quote)),
            Position::Comment => find(rest, b"*/").map(|at| at + 2),
        };
        if end.is_some() {
            self.position = Position::Code;
        }
        end.unwrap_or(rest.len())
    }

    fn read_code(&mut self, rest: &[u8]) -> usize {
        if rest.starts_with(&self.delimiter) {
            self.start.clear();
            return self.delimiter.len();
        }
        if let Some(length) = versioned_comment(rest) {
            return length;
        }
        match rest {
            [quote @ (b'\'' | b'"' | b'`'), ..] => {
                self.position = Position::Quoted(*quote);
                self.keep(&rest[..1]);
                1
            }
            [b'/', b'*', ..] => {
                self.position = Position::Comment;
                2
            }
            [b'*', b'/', ..] => 2,
            [b'#', ..] => rest.len(),
            [b'-', b'-', after @ ..] if after.first().is_none_or(u8::is_ascii_whitespace) => {
                rest.len()
            }
            [byte, ..] if byte.is_ascii_whitespace() => 1,
            _ => {
                let length = word_length(rest).max(1);
                self.keep(&rest[..length]);
                length
            }
        }
    }

    fn keep(&mut self, word: &[u8]) {
        if self.start.len() < START_KEPT {
            self.start.push(word.to_ascii_uppercase());
        }
    }
}

impl SqlFilter for DefinerFilter {
    fn line(&mut self, line: &[u8], out: &mut Vec<u8>) {
        if self.position == Position::Code && self.start.is_empty() {
            if let Some(delimiter) = delimiter_set_by(line) {
                self.delimiter = delimiter.to_vec();
                out.extend_from_slice(line);
                return;
            }
            if let Some(mode) = SqlMode::set_by(line) {
                self.mode = mode;
            }
        }
        let mut rest = line;
        while !rest.is_empty() {
            if let Some(length) = self.definer(rest) {
                self.keep(DEFINER);
                rest = &rest[length..];
                // The clause's own space, so `CREATE DEFINER=… PROCEDURE` reads
                // `CREATE PROCEDURE`.
                if out.last() == Some(&b' ') {
                    rest = rest.strip_prefix(b" ").unwrap_or(rest);
                }
                continue;
            }
            let length = self.read(rest).min(rest.len());
            out.extend_from_slice(&rest[..length]);
            rest = &rest[length..];
        }
    }
}

/// What a `DELIMITER` line makes the end of a statement. It is the client's own command, on a
/// line of its own.
fn delimiter_set_by(line: &[u8]) -> Option<&[u8]> {
    let (command, delimiter) = line.split_at_checked(b"DELIMITER ".len())?;
    let delimiter = delimiter.trim_ascii();
    (command.eq_ignore_ascii_case(b"DELIMITER ") && !delimiter.is_empty()).then_some(delimiter)
}

/// The length of what opens a versioned comment, whose text is read as SQL: `/*!50003`, or
/// MariaDB's `/*M!100616`.
fn versioned_comment(text: &[u8]) -> Option<usize> {
    let version = text
        .strip_prefix(b"/*!")
        .or_else(|| text.strip_prefix(b"/*M!"))?;
    let digits = version.iter().take_while(|byte| byte.is_ascii_digit());
    Some(text.len() - version.len() + digits.count())
}

/// The length of `` `user`@`host` ``, `'user'@'host'` or `CURRENT_USER` at the start of
/// `text`.
fn account_length(text: &[u8]) -> Option<usize> {
    if let Some(after) = text.strip_prefix(b"CURRENT_USER") {
        let call = if after.starts_with(b"()") { 2 } else { 0 };
        return Some(text.len() - after.len() + call);
    }
    let user = name_length(text)?;
    let host = text.get(user..)?.strip_prefix(b"@")?;
    Some(user + 1 + name_length(host)?)
}

/// The length of the quoted name at the start of `text`. One with a backslash isn't measured:
/// `mysqldump` quotes with backquotes, where it is itself, and elsewhere it may not be.
fn name_length(text: &[u8]) -> Option<usize> {
    let quote = *text.first().filter(|quote| matches!(quote, b'`' | b'\''))?;
    let length = 1 + quote_end(&text[1..], quote, false)?;
    (quote == b'`' || !text[..length].contains(&b'\\')).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::super::filtered;
    use super::*;

    fn sent(dump: &str) -> String {
        filtered(DefinerFilter::default(), dump)
    }

    #[test]
    fn takes_out_the_definers_dump_programs_write() {
        let cases = [
            (
                "/*!50001 CREATE ALGORITHM=UNDEFINED */\n\
                 /*!50013 DEFINER=`root`@`%` SQL SECURITY DEFINER */\n\
                 /*!50001 VIEW `v` AS select 1 AS `1` */;\n",
                "/*!50001 CREATE ALGORITHM=UNDEFINED */\n\
                 /*!50013 SQL SECURITY DEFINER */\n\
                 /*!50001 VIEW `v` AS select 1 AS `1` */;\n",
            ),
            (
                "DELIMITER ;;\nCREATE DEFINER=`ad``min`@`localhost` PROCEDURE `p`()\nBEGIN\n  \
                 SELECT 1;\nEND ;;\nCREATE DEFINER=`a`@`b` FUNCTION `f`() RETURNS int\n;;\n\
                 DELIMITER ;\n",
                "DELIMITER ;;\nCREATE PROCEDURE `p`()\nBEGIN\n  \
                 SELECT 1;\nEND ;;\nCREATE FUNCTION `f`() RETURNS int\n;;\n\
                 DELIMITER ;\n",
            ),
            (
                "/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`%`*/ /*!50003 TRIGGER `t` BEFORE\n",
                "/*!50003 CREATE*/ /*!50017 */ /*!50003 TRIGGER `t` BEFORE\n",
            ),
            (
                "/*!50106 CREATE*/ /*!50117 DEFINER='app'@'10.0.0.%'*/ /*!50106 EVENT `e`\n",
                "/*!50106 CREATE*/ /*!50117 */ /*!50106 EVENT `e`\n",
            ),
            (
                "/*M!100616 CREATE OR REPLACE DEFINER=`root`@`%` PACKAGE */ `p`\n",
                "/*M!100616 CREATE OR REPLACE PACKAGE */ `p`\n",
            ),
            ("CREATE DEFINER=CURRENT_USER VIEW v\n", "CREATE VIEW v\n"),
            ("CREATE DEFINER=CURRENT_USER() VIEW v\n", "CREATE VIEW v\n"),
            (
                "SELECT 1;\r\nCREATE DEFINER=`a`@`b` VIEW v;\r\n",
                "SELECT 1;\r\nCREATE VIEW v;\r\n",
            ),
        ];
        for (dump, expected) in cases {
            assert_eq!(sent(dump), expected, "{dump}");
        }
    }

    /// Text its users chose, which reads like the clause.
    #[test]
    fn never_takes_text_out_of_a_quote_a_comment_or_a_routine() {
        let kept = [
            "INSERT INTO `notes` VALUES ('CREATE DEFINER=`root`@`%`');\n",
            "INSERT INTO `notes` VALUES ('it\\'s\nCREATE DEFINER=`root`@`%`');\n",
            "CREATE TABLE `t` (`a` int COMMENT 'x\nCREATE DEFINER=`root`@`%`');\n",
            "/*!50001 CREATE VIEW `v` AS select 1 AS `DEFINER=``a``@``b``` */;\n",
            "/*!50001 CREATE VIEW `v` AS select 1 AS `a DEFINER='a'@'b` */;\n",
            "-- CREATE DEFINER=`root`@`%`\n",
            "# CREATE DEFINER=`root`@`%`\n",
            "/* CREATE\nDEFINER=`root`@`%` */\n",
            "CREATE PROCEDURE `p`() CREATE DEFINER=`a`@`b` VIEW v AS SELECT 1;\n",
            "SELECT DEFINER=`a`@`b`;\n",
        ];
        for dump in kept {
            assert_eq!(sent(dump), dump, "{dump}");
        }
    }

    /// A routine written with `NO_BACKSLASH_ESCAPES` or `ANSI_QUOTES` is dumped with its mode.
    #[test]
    fn reads_a_routine_in_its_own_mode() {
        for mode in ["NO_BACKSLASH_ESCAPES", "ANSI_QUOTES"] {
            let quote = if mode == "ANSI_QUOTES" { '"' } else { '\'' };
            let set = format!(
                "/*!50003 SET sql_mode              = 'STRICT_TRANS_TABLES,{mode}' */ ;\n\
                 DELIMITER ;;\n"
            );
            let body = format!(" PROCEDURE `p`()\nSELECT {quote}\\{quote}, '\n");
            let text = "CREATE DEFINER=`c`@`d` VIEW v' ;;\n";
            let next = " PROCEDURE `q`()\nSELECT 1 ;;\n";
            let back = "DELIMITER ;\n/*!50003 SET sql_mode              = @saved_sql_mode */ ;\n\
                        SELECT 'it\\'s ;\n";
            let definer = " DEFINER=`a`@`b`";
            assert_eq!(
                sent(&format!(
                    "{set}CREATE{definer}{body}{text}CREATE{definer}{next}{back}{text}"
                )),
                format!("{set}CREATE{body}{text}CREATE{next}{back}{text}"),
                "{mode}"
            );
        }
    }

    #[test]
    fn keeps_an_account_it_cannot_measure() {
        for dump in [
            "CREATE DEFINER=`role` VIEW v;\n",
            "CREATE DEFINER='a\\'@'b' VIEW v;\n",
            "CREATE DEFINER=`a\nb`@`c` VIEW v;\n",
        ] {
            assert_eq!(sent(dump), dump, "{dump}");
        }
    }
}
