//! The edits that change the text in place, each returning where the cursor goes: joining
//! lines, putting a register, adding to a number, shifting lines, changing case and replacing
//! characters.

use std::ops::Range;

use super::parse::{Leave, Put, Side};
use super::registers::Yanked;
use super::text::Text;

/// Spaces `>` and `<` shift a line by: the editor's own indent.
pub const SHIFT_WIDTH: usize = 4;

fn is_blank(c: Option<char>) -> bool {
    matches!(c, Some(' ' | '\t'))
}

/// `J` and `gJ`: `count` lines (at least two) into one, as far as there are lines. `J`
/// (`spaces`) drops the next line's indent and puts one space between, except after a blank,
/// before a `)` or around an empty line. `None` on the last line.
pub fn join(text: &mut Text, at: usize, count: usize, spaces: bool) -> Option<usize> {
    let first_line = text.line_of(at);
    let last_line = text.line_count() - 1;
    if first_line == last_line {
        return None;
    }
    let joins = (count.max(2) - 1).min(last_line - first_line);
    let mut cursor = at;
    for _ in 0..joins {
        let newline = text.line_end(text.start_of_line(first_line));
        let mut joined_start = newline + 1;
        if spaces {
            while is_blank(text.char(joined_start)) {
                joined_start += 1;
            }
        }
        let line_start = text.line_start(newline);
        let next = text.char(joined_start);
        let space = spaces
            && newline > line_start
            && !is_blank(text.char(newline - 1))
            && !matches!(next, None | Some('\n' | ')'));
        text.replace(newline..joined_start, if space { " " } else { "" });
        cursor = newline;
    }
    Some(cursor)
}

/// `p` and `P`, `count` times: lines go below (or above) the cursor's line, with the cursor
/// on the first's first non-blank; other text goes after (or at) the cursor, with the cursor
/// on its last character, or its first when it spans lines. `gp` and `gP` leave the cursor
/// just after what was put.
pub fn put(text: &mut Text, at: usize, yanked: &Yanked, count: usize, put: Put) -> usize {
    let repeated = yanked.text.repeat(count.max(1));
    if yanked.linewise {
        return put_lines(text, at, &repeated, put);
    }
    let insert_at = if put.side == Side::Before || text.line_is_empty(at) {
        at
    } else {
        (at + 1).min(text.line_end(at))
    };
    text.replace(insert_at..insert_at, &repeated);
    let length = repeated.chars().count();
    if put.leave == Leave::AfterText {
        insert_at + length
    } else if repeated.contains('\n') {
        insert_at
    } else {
        insert_at + length.saturating_sub(1)
    }
}

fn put_lines(text: &mut Text, at: usize, lines: &str, put: Put) -> usize {
    let (insert_at, inserted, first) = match (put.side, text.next_line_start(at)) {
        (Side::Before, _) => {
            let start = text.line_start(at);
            (start, lines.to_owned(), start)
        }
        (Side::After, Some(next)) => (next, lines.to_owned(), next),
        // Below the last line, which has no line break to put the lines after.
        (Side::After, None) => {
            let end = text.len();
            let lines = lines.strip_suffix('\n').unwrap_or(lines);
            (end, format!("\n{lines}"), end + 1)
        }
    };
    text.replace(insert_at..insert_at, &inserted);
    if put.leave == Leave::AfterText {
        return (insert_at + inserted.chars().count()).min(text.len());
    }
    text.first_non_blank(first)
}

/// `Ctrl-A` and `Ctrl-X`: adds `delta` to the decimal number under or after the cursor on its
/// line (with its `-`), keeping its leading zeros' width. The cursor goes to its last digit.
pub fn add_to_number(text: &mut Text, at: usize, delta: i64) -> Option<usize> {
    let (line_start, line_end) = (text.line_start(at), text.line_end(at));
    let is_digit = |i: usize| text.char(i).is_some_and(|c| c.is_ascii_digit());
    let mut start = (at..line_end).find(|&i| is_digit(i))?;
    if start == at {
        while start > line_start && is_digit(start - 1) {
            start -= 1;
        }
    }
    let end = (start..line_end)
        .find(|&i| !is_digit(i))
        .unwrap_or(line_end);
    let negative = start > line_start && text.char(start - 1) == Some('-');
    let digits = text.string(start..end);
    let magnitude: i64 = digits.parse().unwrap_or(i64::MAX);
    let value = if negative { -magnitude } else { magnitude };
    let added = value.saturating_add(delta);
    let width = if digits.len() > 1 && digits.starts_with('0') {
        digits.len()
    } else {
        0
    };
    let sign = if added < 0 { "-" } else { "" };
    let written = format!("{sign}{:0width$}", added.unsigned_abs());
    let replaced_from = if negative { start - 1 } else { start };
    text.replace(replaced_from..end, &written);
    Some(replaced_from + written.chars().count() - 1)
}

/// `>` and `<`: lines `lines` (indices) indented by `SHIFT_WIDTH` spaces more or less. Empty
/// lines aren't indented.
pub fn shift_lines(text: &mut Text, lines: Range<usize>, right: bool) {
    for line in lines {
        let start = text.start_of_line(line);
        let end = text.line_end(start);
        if right {
            if start < end {
                text.replace(start..start, &" ".repeat(SHIFT_WIDTH));
            }
            continue;
        }
        let mut removed = 0;
        let mut indent_end = start;
        while removed < SHIFT_WIDTH && indent_end < end {
            match text.char(indent_end) {
                Some(' ') => removed += 1,
                Some('\t') => removed = SHIFT_WIDTH,
                _ => break,
            }
            indent_end += 1;
        }
        text.replace(start..indent_end, "");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Lower,
    Upper,
    Toggle,
}

pub fn change_case(text: &mut Text, range: Range<usize>, case: Case) {
    let changed: String = text
        .chars(range.clone())
        .iter()
        .flat_map(|&c| -> Box<dyn Iterator<Item = char>> {
            let upper = match case {
                Case::Lower => false,
                Case::Upper => true,
                Case::Toggle => !c.is_uppercase(),
            };
            if upper {
                Box::new(c.to_uppercase())
            } else {
                Box::new(c.to_lowercase())
            }
        })
        .collect();
    text.replace(range, &changed);
}

/// `r`: `count` characters from the cursor become `with`, if the line has that many. A line
/// break replaces them all with one. The cursor goes to the last one replaced.
pub fn replace_chars(text: &mut Text, at: usize, count: usize, with: char) -> Option<usize> {
    let end = at + count.max(1);
    if end > text.line_end(at) {
        return None;
    }
    if with == '\n' {
        text.replace(at..end, "\n");
        return Some(at + 1);
    }
    text.replace(at..end, &with.to_string().repeat(end - at));
    Some(end - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_as_vim_does() {
        let cases = [
            ("a\n  b", 2, true, "a b", 1),
            ("a \n  b", 2, true, "a b", 2),
            ("f(\n  )", 2, true, "f()", 2),
            ("a\n\nb", 3, true, "a b", 1),
            ("a\n  b", 2, false, "a  b", 1),
            ("a\nb\nc", 9, true, "a b c", 3),
        ];
        for (before, count, spaces, after, cursor) in cases {
            let mut text = Text::new(before);
            assert_eq!(
                join(&mut text, 0, count, spaces),
                Some(cursor),
                "{before:?}"
            );
            assert_eq!(text.to_string(), after, "{before:?}");
        }
        assert_eq!(join(&mut Text::new("last"), 0, 2, true), None);
    }

    #[test]
    fn adds_to_numbers() {
        let cases = [
            ("x 41 y", 0, 1, "x 42 y", 3),
            ("x 41 y", 3, 1, "x 42 y", 3),
            ("a-1", 0, 2, "a1", 1),
            ("007", 0, 1, "008", 2),
            ("1", 0, -3, "-2", 1),
        ];
        for (before, at, delta, after, cursor) in cases {
            let mut text = Text::new(before);
            assert_eq!(
                add_to_number(&mut text, at, delta),
                Some(cursor),
                "{before:?}"
            );
            assert_eq!(text.to_string(), after, "{before:?}");
        }
        assert_eq!(add_to_number(&mut Text::new("none"), 0, 1), None);
    }

    #[test]
    fn shifts_lines() {
        let mut text = Text::new("a\n\n      b\n\tc");
        shift_lines(&mut text, 0..4, false);
        assert_eq!(text.to_string(), "a\n\n  b\nc");
        shift_lines(&mut text, 0..3, true);
        assert_eq!(text.to_string(), "    a\n\n      b\nc");
    }
}
