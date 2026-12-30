//! A text's tags, one after the other, found as roxmltree's tokenizer finds them.
//!
//! This doesn't check that the text is well-formed. It only has to read as far as roxmltree does,
//! and alike up to there.

/// One piece of markup, by what it does to the depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Markup {
    /// `<a b="c">`, which what follows is inside.
    Open,
    /// `</a>`.
    Close,
    /// `<a/>`, a comment, a `CDATA` section or a processing instruction.
    Other,
}

/// The sections that run to an end of their own, whatever is in them.
const SECTIONS: [(&str, &str); 3] = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")];

/// Reads the markup of a text, up to its end or to where it is cut off.
pub(crate) struct MarkupReader<'a> {
    rest: &'a str,
}

impl<'a> MarkupReader<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { rest: text }
    }

    fn skip_through(&mut self, end: &str) -> Option<()> {
        let at = self.rest.find(end)?;
        self.rest = &self.rest[at + end.len()..];
        Some(())
    }

    /// The tag that starts here, up to its `>`. One in an attribute's value doesn't end it.
    fn tag(&mut self) -> Option<&'a str> {
        let mut quote = None;
        for (at, character) in self.rest.char_indices() {
            match quote {
                Some(open) if character == open => quote = None,
                Some(_) => {}
                None if matches!(character, '"' | '\'') => quote = Some(character),
                None if character == '>' => {
                    let (tag, rest) = self.rest.split_at(at + 1);
                    self.rest = rest;
                    return Some(tag);
                }
                None => {}
            }
        }
        None
    }
}

impl Iterator for MarkupReader<'_> {
    type Item = Markup;

    fn next(&mut self) -> Option<Markup> {
        self.rest = &self.rest[self.rest.find('<')?..];
        for (start, end) in SECTIONS {
            if let Some(inside) = self.rest.strip_prefix(start) {
                self.rest = inside;
                return self.skip_through(end).map(|()| Markup::Other);
            }
        }
        if self.rest.starts_with("</") {
            return self.skip_through(">").map(|()| Markup::Close);
        }
        let tag = self.tag()?;
        Some(if tag.ends_with("/>") {
            Markup::Other
        } else {
            Markup::Open
        })
    }
}
