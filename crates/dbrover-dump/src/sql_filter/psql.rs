//! A plain PostgreSQL dump on its way to `psql`.

use super::{SqlFilter, contains, find, quote_end, word_length};

/// Whether a restore keeps who owned a dump's objects and what others were granted on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owners {
    Keep,
    LeaveOut,
}

/// Sends a dump to a `psql` that runs its SQL and none of its commands, leaving out its owners
/// and privileges if asked.
///
/// `psql` stops running commands (`\!`, `\copy … program`, `\connect`) at `\restrict` and a key,
/// until `\unrestrict` and the same key. `pg_dump` writes both itself, but then the key is the
/// dump's: whoever wrote the file could lift it. So the filter sends one of its own first, never
/// lifts it, and leaves out the dump's, which `psql` would refuse as commands.
///
/// Text is read as `psql` reads it. One thing is left out, since `pg_dump` writes nothing that
/// needs it: a statement in the body of a `BEGIN ATOMIC` function counts as one of its own. None
/// of the statements the filter looks for can be written there.
#[derive(Debug)]
pub struct PsqlFilter {
    key: String,
    owners: Owners,
    position: Position,
    /// The statement being read, while it may still be one the filter acts on.
    held: Vec<u8>,
    /// `held` without what its quotes hold, and a space for each comment.
    code: Vec<u8>,
    /// Whether the start of the statement being read has been sent.
    sent: bool,
    parentheses: usize,
    /// Whether a backslash escapes in a plain `'…'`: `standard_conforming_strings` is off.
    escapes: bool,
}

/// What the text about to be read is in.
#[derive(Debug, PartialEq, Eq)]
enum Position {
    Code,
    Quoted {
        quote: u8,
        escapes: bool,
    },
    /// `$tag$ … $tag$`, which ends with this.
    DollarQuoted(Vec<u8>),
    /// `/* … */`, this many deep.
    Comment(usize),
    /// A table's rows, from the line after `COPY … FROM stdin;` to `\.`.
    Rows,
}

/// What a piece of a dump is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// White space or a comment.
    Blank,
    Quoted,
    Code,
    /// The `;` that ends a statement.
    End,
}

/// What a statement is to the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Statement {
    OwnerOrPrivilege,
    /// The rows that follow it are read by `psql` as they are.
    CopyFromStdin,
    /// `SET standard_conforming_strings`, which `pg_dump` writes first.
    StandardStrings {
        on: bool,
    },
    Other,
}

/// How the statements the filter acts on start, as `pg_dump` writes them.
const STARTS: [&[u8]; 5] = [b"ALTER ", b"COPY ", b"GRANT ", b"REVOKE ", b"SET "];

impl Statement {
    fn of(code: &[u8]) -> Self {
        let owner = code.starts_with(b"ALTER ") && contains(code, b" OWNER TO ");
        let privilege = [&b"GRANT "[..], b"REVOKE ", b"ALTER DEFAULT PRIVILEGES "]
            .iter()
            .any(|start| code.starts_with(start));
        if owner || privilege {
            Self::OwnerOrPrivilege
        } else if code.starts_with(b"COPY ") && code.ends_with(b" FROM stdin;") {
            Self::CopyFromStdin
        } else if code == b"SET standard_conforming_strings = off;" {
            Self::StandardStrings { on: false }
        } else if code == b"SET standard_conforming_strings = on;" {
            Self::StandardStrings { on: true }
        } else {
            Self::Other
        }
    }

    /// Whether a statement that starts with `code` may be one the filter acts on.
    fn may_matter(code: &[u8]) -> bool {
        STARTS.iter().any(|start| {
            let shared = start.len().min(code.len());
            start[..shared] == code[..shared]
        })
    }
}

impl PsqlFilter {
    /// `key` is what `psql` is restricted with: letters and digits, which nobody who wrote the
    /// dump can know.
    pub fn new(owners: Owners, key: String) -> Self {
        Self {
            key,
            owners,
            position: Position::Code,
            held: Vec::new(),
            code: Vec::new(),
            sent: false,
            parentheses: 0,
            escapes: false,
        }
    }

    fn between_statements(&self) -> bool {
        self.position == Position::Code && self.code.is_empty() && !self.sent
    }

    /// What `rest` starts with, and its length, moving `position` on past it.
    fn read(&mut self, rest: &[u8]) -> (Piece, usize) {
        match &mut self.position {
            Position::Code => self.read_code(rest),
            Position::Quoted { quote, escapes } => {
                let end = quote_end(rest, *quote, *escapes);
                (Piece::Quoted, self.close(end, rest))
            }
            Position::DollarQuoted(tag) => {
                let end = find(rest, tag).map(|at| at + tag.len());
                (Piece::Quoted, self.close(end, rest))
            }
            Position::Comment(depth) => {
                let end = comment_end(rest, depth);
                (Piece::Blank, self.close(end, rest))
            }
            // What is left of the line of `COPY`: its ending.
            Position::Rows => (Piece::Blank, rest.len()),
        }
    }

    /// How much of `rest` is in what `position` says: up to `end`, where code follows, or all.
    fn close(&mut self, end: Option<usize>, rest: &[u8]) -> usize {
        if end.is_some() {
            self.position = Position::Code;
        }
        end.unwrap_or(rest.len())
    }

    fn read_code(&mut self, rest: &[u8]) -> (Piece, usize) {
        if let Some((position, length)) = self.opening(rest) {
            let piece = match position {
                Position::Comment(_) => Piece::Blank,
                _ => Piece::Quoted,
            };
            self.position = position;
            return (piece, length);
        }
        match rest {
            [b'-', b'-', ..] => {
                let end = rest.iter().position(|byte| matches!(byte, b'\n' | b'\r'));
                (Piece::Blank, end.unwrap_or(rest.len()))
            }
            [b';', ..] if self.parentheses == 0 => (Piece::End, 1),
            [b'(', ..] => {
                self.parentheses += 1;
                (Piece::Code, 1)
            }
            [b')', ..] => {
                self.parentheses = self.parentheses.saturating_sub(1);
                (Piece::Code, 1)
            }
            [byte, ..] if byte.is_ascii_whitespace() => (Piece::Blank, 1),
            // A `$` after a number starts a dollar quote, but in a name it doesn't.
            [byte, ..] if !byte.is_ascii_digit() => (Piece::Code, word_length(rest).max(1)),
            _ => (Piece::Code, 1),
        }
    }

    /// The quote or comment `rest` opens, if it does, and the length of what opens it.
    fn opening(&self, rest: &[u8]) -> Option<(Position, usize)> {
        let quoted = |quote, escapes| Position::Quoted { quote, escapes };
        match rest {
            [b'\'', ..] => Some((quoted(b'\'', self.escapes), 1)),
            [b'"', ..] => Some((quoted(b'"', false), 1)),
            [b'E' | b'e', b'\'', ..] => Some((quoted(b'\'', true), 2)),
            [b'/', b'*', ..] => Some((Position::Comment(1), 2)),
            [b'$', ..] => {
                let tag = dollar_tag(rest)?;
                Some((Position::DollarQuoted(tag.to_vec()), tag.len()))
            }
            _ => None,
        }
    }

    /// Sends `text`, or holds it while its statement may be one the filter acts on.
    fn place(&mut self, piece: Piece, text: &[u8], out: &mut Vec<u8>) {
        if self.sent || (piece == Piece::Blank && self.code.is_empty()) {
            out.extend_from_slice(text);
        } else {
            self.held.extend_from_slice(text);
            match piece {
                Piece::Blank => self.code.push(b' '),
                Piece::Quoted => self.code.push(b'\''),
                Piece::Code | Piece::End => self.code.extend_from_slice(text),
            }
            if !Statement::may_matter(&self.code) {
                out.append(&mut self.held);
                self.sent = true;
            }
        }
        if piece == Piece::End {
            self.end_statement(out);
        }
    }

    fn end_statement(&mut self, out: &mut Vec<u8>) {
        let statement = if self.sent {
            Statement::Other
        } else {
            Statement::of(&self.code)
        };
        if statement == Statement::OwnerOrPrivilege && self.owners == Owners::LeaveOut {
            self.held.clear();
        }
        out.append(&mut self.held);
        self.code.clear();
        self.sent = false;
        match statement {
            Statement::StandardStrings { on } => self.escapes = !on,
            Statement::CopyFromStdin => self.position = Position::Rows,
            Statement::OwnerOrPrivilege | Statement::Other => {}
        }
    }
}

impl SqlFilter for PsqlFilter {
    fn start(&mut self, out: &mut Vec<u8>) {
        out.extend_from_slice(format!("\\restrict {}\n", self.key).as_bytes());
    }

    fn line(&mut self, line: &[u8], out: &mut Vec<u8>) {
        let (text, ending) = split_line_ending(line);
        if self.position == Position::Rows {
            out.extend_from_slice(line);
            if text == b"\\." {
                self.position = Position::Code;
            }
            return;
        }
        if self.between_statements() && is_restriction(text) {
            out.extend_from_slice(ending);
            return;
        }
        let mut rest = line;
        while !rest.is_empty() {
            let (piece, length) = self.read(rest);
            let (text, after) = rest.split_at(length.min(rest.len()));
            self.place(piece, text, out);
            rest = after;
        }
    }

    fn finish(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.held);
    }
}

/// `line` without its `\n` or `\r\n`, and that. Any other space belongs to the line: `\. ` is a
/// row, and `\.` ends them.
fn split_line_ending(line: &[u8]) -> (&[u8], &[u8]) {
    let text = line.strip_suffix(b"\n").unwrap_or(line);
    let text = text.strip_suffix(b"\r").unwrap_or(text);
    line.split_at(text.len())
}

fn is_restriction(line: &[u8]) -> bool {
    line.starts_with(b"\\restrict ") || line.starts_with(b"\\unrestrict ")
}

/// The `$tag$` or `$$` at the start of `text`, a tag being a name without a `$`.
fn dollar_tag(text: &[u8]) -> Option<&[u8]> {
    let end = 1 + text.get(1..)?.iter().position(|byte| *byte == b'$')?;
    let name = &text[1..end];
    let is_name = !name.first().is_some_and(u8::is_ascii_digit) && word_length(name) == name.len();
    is_name.then(|| &text[..=end])
}

/// Where the comment `depth` deep that `text` is in ends, counting the ones inside it in
/// `depth`. `None` when it goes on after `text`.
fn comment_end(text: &[u8], depth: &mut usize) -> Option<usize> {
    let mut at = 0;
    while at < text.len() {
        match text[at..] {
            [b'/', b'*', ..] => {
                *depth += 1;
                at += 2;
            }
            [b'*', b'/', ..] => {
                *depth -= 1;
                at += 2;
                if *depth == 0 {
                    return Some(at);
                }
            }
            _ => at += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::filtered;
    use super::*;

    const START: &str = "\\restrict k3y\n";

    fn sent(owners: Owners, dump: &str) -> String {
        let sent = filtered(PsqlFilter::new(owners, "k3y".to_owned()), dump);
        sent.strip_prefix(START).unwrap().to_owned()
    }

    #[test]
    fn leaves_out_owners_and_privileges_but_never_rows() {
        let dump = "\
CREATE TABLE public.notes (body text);
ALTER TABLE public.notes OWNER TO ada;
COPY public.notes (body) FROM stdin;
GRANT ALL ON TABLE x TO y;
ALTER TABLE t OWNER TO z;
\\.
GRANT SELECT ON TABLE public.notes TO reporting;
REVOKE ALL ON SCHEMA public FROM PUBLIC;
ALTER DEFAULT PRIVILEGES FOR ROLE ada IN SCHEMA public GRANT SELECT ON TABLES TO reporting;
ALTER TABLE ONLY public.notes ADD CONSTRAINT notes_pkey PRIMARY KEY (body);
";
        assert_eq!(
            sent(Owners::LeaveOut, dump),
            "\
CREATE TABLE public.notes (body text);

COPY public.notes (body) FROM stdin;
GRANT ALL ON TABLE x TO y;
ALTER TABLE t OWNER TO z;
\\.



ALTER TABLE ONLY public.notes ADD CONSTRAINT notes_pkey PRIMARY KEY (body);
"
        );
        assert_eq!(sent(Owners::Keep, dump), dump);
    }

    /// Text its users chose, on lines that look like the ones left out.
    #[test]
    fn never_takes_text_out_of_a_quote_or_a_comment() {
        let kept = [
            "COMMENT ON TABLE t IS 'notes\nGRANT x';\n",
            "COMMENT ON TABLE t IS 'it''s\nGRANT x';\n",
            "COMMENT ON TABLE t IS E'it\\'s\nGRANT x';\n",
            "COMMENT ON TABLE t IS 'C:\\';\nCOMMENT ON TABLE u IS '\nGRANT x';\n",
            "CREATE TABLE \"notes\nGRANT x;\" (id integer);\n",
            "CREATE FUNCTION f() RETURNS text LANGUAGE sql AS $_$\nGRANT x;\n$_$;\n",
            "CREATE FUNCTION f() RETURNS text LANGUAGE sql AS $$\nSELECT $_$;\nGRANT x;\n$_$\n$$;\n",
            "SELECT a$b$, 'x\nGRANT x$b$;';\n",
            "/* one /* two */\nGRANT x;\n*/\n",
            "-- a 'quote\nSELECT 1;\n",
            "ALTER TABLE t ALTER COLUMN c SET DEFAULT ' OWNER TO ';\n",
            "ALTER TABLE \"a OWNER TO b\" ADD COLUMN c text;\n",
            "CREATE RULE r AS ON INSERT TO t DO ALSO (DELETE FROM u;\nGRANT x;\n);\n",
        ];
        for dump in kept {
            assert_eq!(sent(Owners::LeaveOut, dump), dump, "{dump}");
        }
    }

    #[test]
    fn leaves_out_statements_whose_names_hold_anything() {
        let left_out = [
            "GRANT SELECT ON TABLE public.\"a\nb;\" TO \"x;\ny\";",
            "ALTER TABLE public.\"it's\" OWNER TO \"a\nb\";",
            "REVOKE ALL ON FUNCTION public.f(\"$$\") FROM PUBLIC;",
        ];
        for statement in left_out {
            let dump = format!("SELECT 1;\n{statement}\nSELECT 'GRANT';\n");
            assert_eq!(
                sent(Owners::LeaveOut, &dump),
                "SELECT 1;\n\nSELECT 'GRANT';\n",
                "{statement}"
            );
        }
    }

    #[test]
    fn a_table_named_with_a_line_break_keeps_its_rows() {
        let dump = "COPY public.\"a\nb\" (c) FROM stdin;\nGRANT x;\nit's\n\\. \nGRANT x;\n\\.\n";
        assert_eq!(sent(Owners::LeaveOut, dump), dump);
        let then = format!("{dump}GRANT x TO y;\nSELECT 1;\n");
        assert_eq!(
            sent(Owners::LeaveOut, &then),
            format!("{dump}\nSELECT 1;\n")
        );
    }

    /// A dump of a server with `standard_conforming_strings` off says so first.
    #[test]
    fn follows_what_a_backslash_does_in_the_dump() {
        let dump = "SET standard_conforming_strings = off;\n\
                    COMMENT ON TABLE t IS 'it\\'s\nGRANT x';\n";
        assert_eq!(sent(Owners::LeaveOut, dump), dump);
        let back_on = "SET standard_conforming_strings = off;\n\
                       SET standard_conforming_strings = on;\n\
                       COMMENT ON TABLE t IS 'C:\\';\nGRANT x TO y;\n";
        assert!(!sent(Owners::LeaveOut, back_on).contains("GRANT"));
    }

    /// The dump's own key would be refused inside the filter's, and could lift nothing.
    #[test]
    fn restricts_psql_with_its_own_key_only() {
        let dump = "--\n\\restrict theirs\nSELECT 1;\n\\unrestrict theirs\n\\! ls\n";
        let filter = PsqlFilter::new(Owners::Keep, "k3y".to_owned());
        assert_eq!(
            filtered(filter, dump),
            "\\restrict k3y\n--\n\nSELECT 1;\n\n\\! ls\n"
        );
        let quoted = "SELECT '\n\\restrict theirs\n';\nCOPY t (a) FROM stdin;\n\\restrict a\n\\.\n";
        assert_eq!(sent(Owners::Keep, quoted), quoted);
    }

    #[test]
    fn keeps_windows_line_endings_and_an_unfinished_statement() {
        assert_eq!(
            sent(
                Owners::LeaveOut,
                "ALTER SCHEMA s OWNER TO a;\r\nSELECT 1;\r\nCOPY t FROM stdin;\r\nGRANT x;\r\n\\.\r\nGRANT x"
            ),
            "\r\nSELECT 1;\r\nCOPY t FROM stdin;\r\nGRANT x;\r\n\\.\r\nGRANT x"
        );
    }
}
