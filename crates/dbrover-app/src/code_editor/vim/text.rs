//! The text as Vim's motions see it: characters by index, lines, and the classes words are
//! made of. The editor keeps byte offsets; the machine works in character indices, converting
//! at its edges, so no motion can land inside a character.

use std::fmt;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    chars: Vec<char>,
    /// The byte offset of each character, and the text's length last.
    bytes: Vec<usize>,
}

/// What a word is made of, as Vim's `iskeyword` sorts characters by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Blank,
    /// Letters, digits and `_`.
    Keyword,
    /// Any other character that isn't blank.
    Punctuation,
}

impl Text {
    pub fn new(text: &str) -> Self {
        let mut chars = Vec::with_capacity(text.len());
        let mut bytes = Vec::with_capacity(text.len() + 1);
        for (at, character) in text.char_indices() {
            chars.push(character);
            bytes.push(at);
        }
        bytes.push(text.len());
        Self { chars, bytes }
    }

    /// Replaces the characters in `range` with `with`.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        self.chars.splice(range, with.chars());
        self.bytes.clear();
        let mut at = 0;
        for character in &self.chars {
            self.bytes.push(at);
            at += character.len_utf8();
        }
        self.bytes.push(at);
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn char(&self, at: usize) -> Option<char> {
        self.chars.get(at).copied()
    }

    pub fn chars(&self, range: Range<usize>) -> &[char] {
        &self.chars[range]
    }

    pub fn string(&self, range: Range<usize>) -> String {
        self.chars[range].iter().collect()
    }

    pub fn byte(&self, at: usize) -> usize {
        self.bytes[at.min(self.chars.len())]
    }

    /// The character index at `byte`, or the one it falls inside.
    pub fn index_of_byte(&self, byte: usize) -> usize {
        match self.bytes.binary_search(&byte) {
            Ok(index) => index,
            Err(next) => next.saturating_sub(1),
        }
    }

    pub fn is_newline(&self, at: usize) -> bool {
        self.char(at) == Some('\n')
    }

    pub fn line_start(&self, at: usize) -> usize {
        let at = at.min(self.len());
        self.chars[..at]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |newline| newline + 1)
    }

    /// The index of the line's `\n`, or the text's end on the last line.
    pub fn line_end(&self, at: usize) -> usize {
        let at = at.min(self.len());
        self.chars[at..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.len(), |newline| at + newline)
    }

    /// The index of the line's last character, or its start when it is empty: where the
    /// cursor may go in normal mode.
    pub fn last_column(&self, at: usize) -> usize {
        let (start, end) = (self.line_start(at), self.line_end(at));
        if end > start { end - 1 } else { start }
    }

    pub fn line_is_empty(&self, at: usize) -> bool {
        self.line_start(at) == self.line_end(at)
    }

    pub fn line_of(&self, at: usize) -> usize {
        let at = at.min(self.len());
        self.chars[..at].iter().filter(|&&c| c == '\n').count()
    }

    pub fn line_count(&self) -> usize {
        self.chars.iter().filter(|&&c| c == '\n').count() + 1
    }

    pub fn start_of_line(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        self.chars
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == '\n')
            .nth(line - 1)
            .map_or(self.len(), |(newline, _)| newline + 1)
    }

    /// The first character of the line that isn't blank, or its last column.
    pub fn first_non_blank(&self, at: usize) -> usize {
        let (start, end) = (self.line_start(at), self.line_end(at));
        (start..end)
            .find(|&index| !matches!(self.chars[index], ' ' | '\t'))
            .unwrap_or_else(|| self.last_column(start))
    }

    /// The character index `column` characters into the line, clamped to its last column.
    pub fn at_column(&self, line_start: usize, column: usize) -> usize {
        line_start
            .saturating_add(column)
            .min(self.last_column(line_start))
    }

    pub fn column(&self, at: usize) -> usize {
        at - self.line_start(at)
    }

    pub fn class(&self, at: usize, big_word: bool) -> Class {
        match self.char(at) {
            None => Class::Blank,
            Some(c) if c.is_whitespace() => Class::Blank,
            Some(_) if big_word => Class::Keyword,
            Some(c) if c.is_alphanumeric() || c == '_' => Class::Keyword,
            Some(_) => Class::Punctuation,
        }
    }

    /// The start of the line after the one `at` is on, if there is one.
    pub fn next_line_start(&self, at: usize) -> Option<usize> {
        let end = self.line_end(at);
        (end < self.len()).then_some(end + 1)
    }

    /// The whole lines from `first`'s to `last`'s, with the `\n` after the last when there is
    /// one.
    pub fn lines_range(&self, first: usize, last: usize) -> Range<usize> {
        let start = self.line_start(first);
        let end = self.line_end(last);
        start..(end + 1).min(self.len())
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.chars
            .iter()
            .try_for_each(|character| fmt::Write::write_char(f, *character))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_columns() {
        let text = Text::new("ab\n\n  cé d");
        assert_eq!(text.line_count(), 3);
        assert_eq!(text.line_start(5), 4);
        assert_eq!(text.line_end(0), 2);
        assert_eq!(
            text.last_column(3),
            3,
            "an empty line's last column is its start"
        );
        assert_eq!(text.first_non_blank(4), 6);
        assert_eq!(text.start_of_line(2), 4);
        assert_eq!(text.byte(8), 9, "é takes two bytes");
        assert_eq!(text.index_of_byte(9), 8);
        assert_eq!(text.lines_range(0, 0), 0..3);
        assert_eq!(text.lines_range(4, 4), 4..text.len());
    }

    #[test]
    fn replacing_keeps_the_byte_offsets() {
        let mut text = Text::new("aé b");
        text.replace(1..2, "xy");
        assert_eq!(text.to_string(), "axy b");
        assert_eq!(text.byte(4), 4);
        text.replace(0..0, "é");
        assert_eq!(text.byte(1), 2);
    }
}
