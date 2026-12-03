//! Text objects: `iw aw iW aW`, the quotes, the brackets, `ip ap`, and `is as`, which are the
//! statement at the cursor as DbRover splits statements rather than Vim's sentence.

use std::ops::Range;

use super::motion;
use super::text::{Class, Text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    Word { big: bool },
    Quote(char),
    Bracket { open: char, close: char },
    Paragraph,
    Statement,
}

impl Object {
    /// The object a key names after `i` or `a`.
    pub fn from_key(key: char) -> Option<Self> {
        let bracket = |open, close| Some(Self::Bracket { open, close });
        match key {
            'w' => Some(Self::Word { big: false }),
            'W' => Some(Self::Word { big: true }),
            '"' | '\'' | '`' => Some(Self::Quote(key)),
            '(' | ')' | 'b' => bracket('(', ')'),
            '[' | ']' => bracket('[', ']'),
            '{' | '}' | 'B' => bracket('{', '}'),
            '<' | '>' => bracket('<', '>'),
            'p' => Some(Self::Paragraph),
            's' => Some(Self::Statement),
            _ => None,
        }
    }
}

/// The text an object covers, in characters, and whether it is whole lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub range: Range<usize>,
    pub linewise: bool,
}

impl Selected {
    fn chars(range: Range<usize>) -> Self {
        Self {
            range,
            linewise: false,
        }
    }
}

/// The object around `at`: its inside (`i`) or all of it (`a`), `count` times outward where
/// that means something. `statements` are the statements' character ranges, in order.
pub fn select(
    object: Object,
    text: &Text,
    at: usize,
    around: bool,
    count: usize,
    statements: &[Range<usize>],
) -> Option<Selected> {
    match object {
        Object::Word { big } => word(text, at, around, count.max(1), big).map(Selected::chars),
        Object::Quote(quote) => quoted(text, at, around, quote).map(Selected::chars),
        Object::Bracket { open, close } => bracketed(text, at, around, count.max(1), open, close),
        Object::Paragraph => paragraph(text, at, around, count.max(1)),
        Object::Statement => statement(text, at, around, statements).map(Selected::chars),
    }
}

/// The run of characters of one class around `at`, within its line.
fn run(text: &Text, at: usize, big: bool) -> Range<usize> {
    let (line_start, line_end) = (text.line_start(at), text.line_end(at));
    let class = text.class(at, big);
    let mut start = at;
    while start > line_start && text.class(start - 1, big) == class {
        start -= 1;
    }
    let mut end = at;
    while end < line_end && text.class(end, big) == class {
        end += 1;
    }
    start..end
}

/// `iw` and `aw`, as Vim's `current_word`: `iw` takes words and the blanks between them
/// alike, one for each count; `aw` takes a word and the blanks after it (or blanks and the
/// word after them), and when no blanks follow the last word, the blanks before the first.
fn word(text: &Text, at: usize, around: bool, count: usize, big: bool) -> Option<Range<usize>> {
    let on_blank = |at: usize| text.class(at, big) == Class::Blank;
    let mut start = run(text, at, big).start;
    let mut cursor = start;
    let mut inclusive = true;
    let mut include_white = false;
    if on_blank(cursor) == around {
        if !motion::end_word(text, &mut cursor, 1, big, true, true) {
            return None;
        }
    } else {
        motion::forward_word(text, &mut cursor, 1, big, true);
        cursor = cursor.saturating_sub(1);
        include_white = around;
    }
    for remaining in (0..count.saturating_sub(1)).rev() {
        inclusive = true;
        if !step_over_line_end(text, &mut cursor) {
            return None;
        }
        if around != on_blank(cursor) {
            if !motion::forward_word(text, &mut cursor, 1, big, true) && remaining > 0 {
                return None;
            }
            if text.column(cursor) > 0 {
                cursor -= 1;
            } else {
                inclusive = false;
            }
        } else if !motion::end_word(text, &mut cursor, 1, big, true, true) {
            return None;
        }
    }
    let ends_on_word = !on_blank(cursor) || (text.column(cursor) == 0 && !inclusive);
    if include_white && ends_on_word && start > text.line_start(start) {
        let blanks = run(text, start - 1, big).start;
        if on_blank(blanks) && text.column(blanks) > 0 {
            start = blanks;
        }
    }
    let past = inclusive && text.char(cursor).is_some_and(|c| c != '\n');
    Some(start..if past { cursor + 1 } else { cursor })
}

/// One character forward, past a line's end onto the next line: Vim's `incl`.
fn step_over_line_end(text: &Text, at: &mut usize) -> bool {
    match motion::inc(text, at) {
        None => false,
        Some(step) if step >= 1 && text.column(*at) != 0 => motion::inc(text, at).is_some(),
        Some(_) => true,
    }
}

/// `i"` and `a"`: the quoted text on the line around the cursor, or the first after it. `a"`
/// takes the blanks after the closing quote too (or before the opening one, when none follow).
fn quoted(text: &Text, at: usize, around: bool, quote: char) -> Option<Range<usize>> {
    let (start, end) = (text.line_start(at), text.line_end(at));
    let quotes: Vec<usize> = (start..end)
        .filter(|&i| text.char(i) == Some(quote) && !escaped(text, i, start))
        .collect();
    let (pairs, _) = quotes.as_chunks::<2>();
    let &[open, close] = pairs
        .iter()
        .find(|&&[open, close]| open <= at && at <= close)
        .or_else(|| pairs.iter().find(|&&[open, _]| open > at))?;
    if !around {
        return Some(open + 1..close);
    }
    let mut range = open..close + 1;
    let blanks_after = (range.end..end)
        .take_while(|&i| matches!(text.char(i), Some(' ' | '\t')))
        .count();
    if blanks_after > 0 {
        range.end += blanks_after;
    } else {
        while range.start > start && matches!(text.char(range.start - 1), Some(' ' | '\t')) {
            range.start -= 1;
        }
    }
    Some(range)
}

fn escaped(text: &Text, at: usize, line_start: usize) -> bool {
    at > line_start && text.char(at - 1) == Some('\\')
}

/// `i(` and `a(` and the other brackets: the `count`th pair around the cursor. When the
/// opening bracket ends its line and the closing one starts its own, `i(` is the whole lines
/// between them, as in Vim.
fn bracketed(
    text: &Text,
    at: usize,
    around: bool,
    count: usize,
    open: char,
    close: char,
) -> Option<Selected> {
    let mut opening = at;
    if text.char(at) == Some(close) {
        opening = matching_open(text, at, open, close)?;
    } else if text.char(at) != Some(open) {
        opening = enclosing_open(text, at, open, close)?;
    }
    for _ in 1..count {
        opening = enclosing_open(text, opening, open, close)?;
    }
    let closing = matching_close(text, opening, open, close)?;
    if around {
        return Some(Selected::chars(opening..closing + 1));
    }
    let mut start = opening + 1;
    let mut end = closing;
    if text.is_newline(start) {
        start += 1;
        let before_close = text.line_start(closing);
        let only_indent = (before_close..closing).all(|i| matches!(text.char(i), Some(' ' | '\t')));
        if only_indent && before_close > start {
            return Some(Selected {
                range: start..before_close,
                linewise: true,
            });
        }
    }
    if start > end {
        end = start;
    }
    Some(Selected::chars(start..end))
}

fn enclosing_open(text: &Text, at: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for i in (0..at).rev() {
        match text.char(i) {
            Some(c) if c == close => depth += 1,
            Some(c) if c == open => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn matching_open(text: &Text, closing: usize, open: char, close: char) -> Option<usize> {
    enclosing_open(text, closing, open, close)
}

fn matching_close(text: &Text, opening: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for i in opening + 1..text.len() {
        match text.char(i) {
            Some(c) if c == open => depth += 1,
            Some(c) if c == close => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn blank_line(text: &Text, line_start: usize) -> bool {
    (line_start..text.line_end(line_start)).all(|i| matches!(text.char(i), Some(' ' | '\t')))
}

/// `ip` and `ap`: the lines like the cursor's (with text, or blank), and for `ap` the blank
/// lines after them (or before, when none follow). Whole lines.
fn paragraph(text: &Text, at: usize, around: bool, count: usize) -> Option<Selected> {
    let lines: Vec<usize> = (0..text.line_count())
        .map(|line| text.start_of_line(line))
        .collect();
    let blank: Vec<bool> = lines.iter().map(|&start| blank_line(text, start)).collect();
    let first = text.line_of(at);
    let mut start_line = first;
    while start_line > 0 && blank[start_line - 1] == blank[first] {
        start_line -= 1;
    }
    let run_end = |from: usize| {
        let mut line = from;
        while line + 1 < lines.len() && blank[line + 1] == blank[from] {
            line += 1;
        }
        line
    };
    let mut last_line = run_end(first);
    let mut runs = if around { 2 * count - 1 } else { count - 1 };
    if around && blank[first] {
        runs = 2 * count - 1;
    }
    while runs > 0 && last_line + 1 < lines.len() {
        last_line = run_end(last_line + 1);
        runs -= 1;
    }
    if around && runs > 0 && !blank[first] {
        while start_line > 0 && blank[start_line - 1] {
            start_line -= 1;
        }
    }
    let start = lines[start_line];
    let end = text.lines_range(lines[last_line], lines[last_line]).end;
    Some(Selected {
        range: start..end,
        linewise: true,
    })
}

/// `is` is the statement around the cursor (or the next one, between statements); `as` takes
/// the blanks and empty lines after it too, or before it when none follow.
fn statement(
    text: &Text,
    at: usize,
    around: bool,
    statements: &[Range<usize>],
) -> Option<Range<usize>> {
    let statement = statements
        .iter()
        .find(|statement| statement.start <= at && at < statement.end)
        .or_else(|| statements.iter().find(|statement| statement.start >= at))
        .or_else(|| statements.last())?;
    let mut range = statement.clone();
    if !around {
        return Some(range);
    }
    let after = (range.end..text.len())
        .take_while(|&i| text.char(i).is_some_and(char::is_whitespace))
        .count();
    if after > 0 {
        range.end += after;
        // A statement on lines of its own leaves the next one starting its line.
        let next_line_start = text.line_start(range.end);
        if range.end < text.len() && next_line_start > statement.end {
            range.end = next_line_start;
        }
    } else {
        while range.start > 0 && text.char(range.start - 1).is_some_and(char::is_whitespace) {
            range.start -= 1;
        }
    }
    Some(range)
}
