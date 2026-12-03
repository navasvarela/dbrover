//! Where each motion moves the cursor, pure over the text. The word motions follow Vim's own
//! `fwd_word`, `bck_word`, `end_word` and `bckend_word` (`src/textobject.c`), step for step:
//! that is what makes `dw` on a line's last word, `cw` on a word and `e` across blank lines do
//! what Vim users expect.
//!
//! Positions are character indices. A line's `\n` (or the text's end, on the last line) is
//! where Vim's cursor sits "past the end of the line": motions may pass through it, and the
//! caller moves a normal-mode cursor off it.

use std::ops::Range;

use super::search::Search;
use super::text::{Class, Text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordForward {
        big: bool,
    },
    WordBackward {
        big: bool,
    },
    WordEnd {
        big: bool,
    },
    WordEndBackward {
        big: bool,
    },
    LineStart,
    FirstNonBlank,
    /// `+` and Enter: the first non-blank `count` lines down.
    NextLineStart,
    /// `-`: the first non-blank `count` lines up.
    PreviousLineStart,
    LineEnd,
    LastNonBlank,
    /// `gg`, or `{n}gg`.
    FirstLine,
    /// `G`, or `{n}G`.
    LastLine,
    Find(Find),
    RepeatFind {
        reverse: bool,
    },
    MatchingBracket,
    ParagraphForward,
    ParagraphBackward,
    /// `)`: the next statement's start, as DbRover splits statements.
    StatementForward,
    /// `(`: the current statement's start, or the previous one's.
    StatementBackward,
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
    /// `n`, or `N` with `reverse`: the last search's next match, the way it searched.
    SearchNext {
        reverse: bool,
    },
    /// `*`, `#`, `g*` and `g#`: a search for the word at the cursor, which the machine makes
    /// the last search.
    SearchWord(WordSearch),
}

/// `*` and `#`, or `g*` and `g#` without `whole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordSearch {
    pub backward: bool,
    /// Only the whole word, not inside longer ones.
    pub whole: bool,
}

/// `f`, `F`, `t` or `T` and the character looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Find {
    pub forward: bool,
    /// `t` and `T`: stop before the character rather than on it.
    pub till: bool,
    pub target: char,
}

/// What an operator does with the text between the cursor and where a motion went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Up to the motion's end, not including it.
    Exclusive,
    /// Including the character at the motion's end.
    Inclusive,
    /// Whole lines.
    Linewise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    pub to: usize,
    pub reach: Reach,
}

/// What some motions need besides the text.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// The column `j` and `k` aim for: where the cursor last moved sideways. `usize::MAX`
    /// after `$`.
    pub want_column: usize,
    pub last_find: Option<Find>,
    /// An operator waits for the motion: `l` may then reach past the line's last character,
    /// and `w` stops at the line's end.
    pub operator: bool,
    /// The statements, as character ranges, in order.
    pub statements: &'a [Range<usize>],
    /// The first line shown, and how many are, for `H`, `M` and `L`.
    pub first_visible_line: usize,
    pub visible_lines: usize,
    /// What `n` and `N` search for.
    pub last_search: Option<&'a Search>,
}

/// Where `motion` moves from `from`, `count` times (or to line `count`, for `gg` and `G`);
/// `None` where it can't move at all, which cancels an operator waiting for it.
pub fn apply(
    motion: Motion,
    text: &Text,
    from: usize,
    count: Option<usize>,
    context: &Context<'_>,
) -> Option<Moved> {
    let n = count.unwrap_or(1).max(1);
    let exclusive = |to| Moved {
        to,
        reach: Reach::Exclusive,
    };
    let inclusive = |to| Moved {
        to,
        reach: Reach::Inclusive,
    };
    let linewise = |to| Moved {
        to,
        reach: Reach::Linewise,
    };
    match motion {
        Motion::Left => {
            let start = text.line_start(from);
            (from > start).then(|| exclusive(from.saturating_sub(n).max(start)))
        }
        // With an operator `l` may reach the line's end, and on an empty line covers nothing
        // rather than failing: `s` there still starts insert mode.
        Motion::Right if context.operator => Some(exclusive((from + n).min(text.line_end(from)))),
        Motion::Right => {
            let limit = text.last_column(from);
            (from < limit).then(|| exclusive((from + n).min(limit)))
        }
        Motion::Down => vertical(text, from, n, true, context.want_column).map(linewise),
        Motion::Up => vertical(text, from, n, false, context.want_column).map(linewise),
        Motion::WordForward { big } => {
            let mut at = from;
            let moved = forward_word(text, &mut at, n, big, context.operator);
            (moved || at != from).then(|| exclusive(at))
        }
        Motion::WordBackward { big } => {
            let mut at = from;
            backward_word(text, &mut at, n, big).then(|| exclusive(at))
        }
        Motion::WordEnd { big } => {
            let mut at = from;
            end_word(text, &mut at, n, big, false, false).then(|| inclusive(at))
        }
        Motion::WordEndBackward { big } => {
            let mut at = from;
            backward_end_word(text, &mut at, n, big).then(|| inclusive(at))
        }
        Motion::LineStart => Some(exclusive(text.line_start(from))),
        Motion::FirstNonBlank => Some(exclusive(text.first_non_blank(from))),
        Motion::NextLineStart => {
            let line = text.line_of(from);
            let last = text.line_count() - 1;
            (line < last).then(|| linewise(to_line(text, (line + n).min(last))))
        }
        Motion::PreviousLineStart => {
            let line = text.line_of(from);
            (line > 0).then(|| linewise(to_line(text, line.saturating_sub(n))))
        }
        Motion::LineEnd => {
            let line = down_lines(text, from, n - 1)?;
            Some(inclusive(text.last_column(line)))
        }
        Motion::LastNonBlank => {
            let line = down_lines(text, from, n - 1)?;
            let start = text.line_start(line);
            let end = text.line_end(line);
            let last = (start..end)
                .rev()
                .find(|&at| !matches!(text.char(at), Some(' ' | '\t')))
                .unwrap_or(start);
            Some(inclusive(last))
        }
        Motion::FirstLine => {
            let line = count.map_or(0, |n| n.saturating_sub(1));
            Some(linewise(to_line(text, line)))
        }
        Motion::LastLine => {
            let line = count.map_or(text.line_count() - 1, |n| n.saturating_sub(1));
            Some(linewise(to_line(text, line)))
        }
        Motion::Find(find) => find_char(text, from, find, n, false),
        Motion::RepeatFind { reverse } => {
            let last = context.last_find?;
            let find = Find {
                forward: last.forward != reverse,
                ..last
            };
            find_char(text, from, find, n, true)
        }
        Motion::MatchingBracket => match count {
            Some(percent) => {
                let line = (percent * text.line_count()).div_ceil(100);
                Some(linewise(to_line(text, line.saturating_sub(1))))
            }
            None => matching_bracket(text, from).map(inclusive),
        },
        Motion::ParagraphForward => paragraph(text, from, n, true),
        Motion::ParagraphBackward => paragraph(text, from, n, false),
        Motion::StatementForward => {
            let mut at = from;
            for _ in 0..n {
                at = context
                    .statements
                    .iter()
                    .map(|statement| statement.start)
                    .find(|&start| start > at)?;
            }
            Some(exclusive(at))
        }
        Motion::StatementBackward => {
            let mut at = from;
            for _ in 0..n {
                at = context
                    .statements
                    .iter()
                    .rev()
                    .map(|statement| statement.start)
                    .find(|&start| start < at)?;
            }
            Some(exclusive(at))
        }
        Motion::ScreenTop => {
            let line = context.first_visible_line + n - 1;
            Some(linewise(to_line(text, line)))
        }
        Motion::ScreenMiddle => {
            let shown = context
                .visible_lines
                .min(text.line_count().saturating_sub(context.first_visible_line));
            let line = context.first_visible_line + shown.saturating_sub(1) / 2;
            Some(linewise(to_line(text, line)))
        }
        Motion::ScreenBottom => {
            let last_shown = (context.first_visible_line + context.visible_lines)
                .min(text.line_count())
                .saturating_sub(1);
            let line = last_shown.saturating_sub(n - 1);
            Some(linewise(to_line(text, line)))
        }
        Motion::SearchNext { reverse } => {
            let search = context.last_search?;
            let forward = search.backward == reverse;
            search.find(text, from, forward, n).map(exclusive)
        }
        // The machine runs it, since it changes the last search.
        Motion::SearchWord(_) => None,
    }
}

/// The first non-blank of line `line`, clamped to the last line.
fn to_line(text: &Text, line: usize) -> usize {
    let line = line.min(text.line_count() - 1);
    text.first_non_blank(text.start_of_line(line))
}

/// The start of the line `n` lines below `from`'s; `None` past the last line.
fn down_lines(text: &Text, from: usize, n: usize) -> Option<usize> {
    let mut at = text.line_start(from);
    for _ in 0..n {
        at = text.next_line_start(at)?;
    }
    Some(at)
}

/// `j` and `k`: `n` lines down or up, as far as there are lines, at the wanted column. Fails
/// only on the first or last line.
fn vertical(text: &Text, from: usize, n: usize, down: bool, want_column: usize) -> Option<usize> {
    let line = text.line_of(from);
    let last = text.line_count() - 1;
    let target = if down {
        if line == last {
            return None;
        }
        (line + n).min(last)
    } else {
        if line == 0 {
            return None;
        }
        line.saturating_sub(n)
    };
    Some(text.at_column(text.start_of_line(target), want_column))
}

/// One step forward, as Vim's `inc()`: 0 within the line, 2 onto the line's end, 1 onto the
/// next line, `None` past the text's end.
pub(super) fn inc(text: &Text, at: &mut usize) -> Option<u8> {
    if *at < text.len() && !text.is_newline(*at) {
        *at += 1;
        let at_end = *at == text.len() || text.is_newline(*at);
        return Some(if at_end { 2 } else { 0 });
    }
    if *at < text.len() {
        *at += 1;
        return Some(1);
    }
    None
}

/// One step back, as Vim's `dec()`: 0 within the line, 1 onto the previous line's end, `None`
/// at the text's start.
fn dec(text: &Text, at: &mut usize) -> Option<u8> {
    if *at == 0 {
        return None;
    }
    let crossed = *at == text.line_start(*at);
    *at -= 1;
    Some(u8::from(crossed))
}

fn on_empty_line(text: &Text, at: usize) -> bool {
    at == text.line_start(at) && text.line_is_empty(at)
}

fn is_last_line(text: &Text, at: usize) -> bool {
    text.line_end(at) == text.len()
}

/// Vim's `fwd_word`. `stop_at_line_end` is set when an operator waits: the last word then ends
/// at the line's end rather than the next line's first word. Returns whether it moved at all.
pub(super) fn forward_word(
    text: &Text,
    at: &mut usize,
    count: usize,
    big: bool,
    stop_at_line_end: bool,
) -> bool {
    for remaining in (0..count).rev() {
        let last_count = remaining == 0;
        let start_class = text.class(*at, big);
        let last_line = is_last_line(text, *at);
        let step = inc(text, at);
        match step {
            None => return false,
            Some(step) if step >= 1 && last_line => return false,
            Some(step) if step >= 1 && stop_at_line_end && last_count => return true,
            Some(_) => {}
        }
        if start_class != Class::Blank {
            while text.class(*at, big) == start_class {
                match inc(text, at) {
                    None => return true,
                    Some(step) if step >= 1 && stop_at_line_end && last_count => return true,
                    Some(_) => {}
                }
            }
        }
        while text.class(*at, big) == Class::Blank {
            if on_empty_line(text, *at) {
                break;
            }
            match inc(text, at) {
                None => return true,
                Some(step) if step >= 1 && stop_at_line_end && last_count => return true,
                Some(_) => {}
            }
        }
    }
    true
}

/// Vim's `bck_word`, with `stop` unset as `b` calls it. Reaching the text's start ends every
/// count there.
fn backward_word(text: &Text, at: &mut usize, count: usize, big: bool) -> bool {
    for _ in 0..count {
        if dec(text, at).is_none() {
            return false;
        }
        while text.class(*at, big) == Class::Blank {
            if on_empty_line(text, *at) {
                break;
            }
            if dec(text, at).is_none() {
                return true;
            }
        }
        if on_empty_line(text, *at) {
            continue;
        }
        let class = text.class(*at, big);
        while text.class(*at, big) == class {
            if dec(text, at).is_none() {
                return true;
            }
        }
        inc(text, at);
    }
    true
}

/// Vim's `end_word`. `stop` is set for `cw` on a word: the first count stays on this word's
/// end. `empty` stops at an empty line, as the word text objects want.
pub(super) fn end_word(
    text: &Text,
    at: &mut usize,
    count: usize,
    big: bool,
    mut stop: bool,
    empty: bool,
) -> bool {
    for _ in 0..count {
        let start_class = text.class(*at, big);
        if inc(text, at).is_none() {
            return false;
        }
        if text.class(*at, big) == start_class && start_class != Class::Blank {
            if skip_forward(text, at, start_class, big) {
                return false;
            }
        } else if !stop || start_class == Class::Blank {
            let mut reached_empty_line = false;
            while text.class(*at, big) == Class::Blank {
                if empty && on_empty_line(text, *at) {
                    reached_empty_line = true;
                    break;
                }
                if inc(text, at).is_none() {
                    return false;
                }
            }
            if reached_empty_line {
                stop = false;
                continue;
            }
            let class = text.class(*at, big);
            if skip_forward(text, at, class, big) {
                return false;
            }
        }
        dec(text, at);
        stop = false;
    }
    true
}

/// Moves past the characters of `class`; `true` if the text ended first.
fn skip_forward(text: &Text, at: &mut usize, class: Class, big: bool) -> bool {
    while text.class(*at, big) == class {
        if inc(text, at).is_none() {
            return true;
        }
    }
    false
}

/// Vim's `bckend_word`, with `eol` unset as `ge` calls it.
fn backward_end_word(text: &Text, at: &mut usize, count: usize, big: bool) -> bool {
    for _ in 0..count {
        let start_class = text.class(*at, big);
        if dec(text, at).is_none() {
            return false;
        }
        if start_class != Class::Blank {
            while text.class(*at, big) == start_class {
                if dec(text, at).is_none() {
                    return true;
                }
            }
        }
        while text.class(*at, big) == Class::Blank {
            if on_empty_line(text, *at) {
                break;
            }
            if dec(text, at).is_none() {
                return true;
            }
        }
    }
    true
}

/// `f`, `F`, `t`, `T`, and `;` and `,` repeating them (`again`): a `t` repeated looks from one
/// character further, so it doesn't stay put before the same character.
fn find_char(text: &Text, from: usize, find: Find, count: usize, again: bool) -> Option<Moved> {
    let (start, end) = (text.line_start(from), text.line_end(from));
    let mut at = from;
    for index in 0..count {
        let skip = usize::from(find.till && again && index == 0);
        at = if find.forward {
            (at + 1 + skip..end).find(|&i| text.char(i) == Some(find.target))?
        } else {
            (start..at.saturating_sub(skip))
                .rev()
                .find(|&i| text.char(i) == Some(find.target))?
        };
    }
    let to = match (find.till, find.forward) {
        (true, true) => at - 1,
        (true, false) => at + 1,
        (false, _) => at,
    };
    let reach = if find.forward {
        Reach::Inclusive
    } else {
        Reach::Exclusive
    };
    Some(Moved { to, reach })
}

const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// `%`: the bracket matching the one under the cursor, or the first one after it on the line.
fn matching_bracket(text: &Text, from: usize) -> Option<usize> {
    let end = text.line_end(from);
    let at = (from..end).find(|&i| {
        text.char(i).is_some_and(|c| {
            BRACKETS
                .iter()
                .any(|&(open, close)| c == open || c == close)
        })
    })?;
    let here = text.char(at)?;
    let (open, close) = BRACKETS
        .iter()
        .copied()
        .find(|&(open, close)| here == open || here == close)?;
    let mut depth = 0usize;
    if here == open {
        for i in at..text.len() {
            match text.char(i) {
                Some(c) if c == open => depth += 1,
                Some(c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
    } else {
        for i in (0..=at).rev() {
            match text.char(i) {
                Some(c) if c == close => depth += 1,
                Some(c) if c == open => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// `}` and `{`, as Vim's `findpar`: to the next (or previous) empty line after some text, or
/// the text's end (or start).
fn paragraph(text: &Text, from: usize, count: usize, forward: bool) -> Option<Moved> {
    let last = text.line_count() - 1;
    let mut line = text.line_of(from);
    let empty = |line: usize| text.line_is_empty(text.start_of_line(line));
    for remaining in (0..count).rev() {
        let mut did_skip = false;
        let mut first = true;
        loop {
            if !empty(line) {
                did_skip = true;
            }
            if !first && did_skip && empty(line) {
                break;
            }
            first = false;
            let next = if forward {
                (line < last).then_some(line + 1)
            } else {
                line.checked_sub(1)
            };
            match next {
                Some(next) => line = next,
                None if remaining > 0 => return None,
                None => break,
            }
        }
    }
    let start = text.start_of_line(line);
    if forward && line == last && !empty(line) {
        return Some(Moved {
            to: text.last_column(start),
            reach: Reach::Inclusive,
        });
    }
    if !forward && line == 0 && !empty(line) {
        return Some(Moved {
            to: 0,
            reach: Reach::Exclusive,
        });
    }
    Some(Moved {
        to: start,
        reach: Reach::Exclusive,
    })
}
