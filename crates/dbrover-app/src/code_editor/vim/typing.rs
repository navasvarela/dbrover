//! Insert and replace mode's keys: typing, Backspace, `Ctrl-W`, `Ctrl-U` and the arrows.

use super::keys::VimKey;
use super::text::{Class, Text};

/// What a key typed needs to know of the insert or replace mode under way.
pub struct Typing<'a> {
    /// Where typing started, for `Ctrl-U`.
    pub started_at: usize,
    /// Replace mode's record of the characters typed over, for Backspace to put back; `None`
    /// in insert mode.
    pub replaced: Option<&'a mut Vec<Option<char>>>,
}

/// One key typed at `at` in insert or replace mode; returns where the cursor goes.
pub fn type_key(text: &mut Text, at: usize, key: VimKey, typing: Typing<'_>) -> usize {
    let Typing {
        started_at,
        replaced,
    } = typing;
    match key {
        VimKey::Char(c) => {
            if let Some(replaced) = replaced {
                let over = (at < text.line_end(at)).then(|| text.char(at)).flatten();
                replaced.push(over);
                let end = if over.is_some() { at + 1 } else { at };
                text.replace(at..end, &c.to_string());
            } else {
                text.replace(at..at, &c.to_string());
            }
            at + 1
        }
        VimKey::Enter => {
            text.replace(at..at, "\n");
            at + 1
        }
        VimKey::Backspace if at > 0 => {
            match replaced {
                Some(replaced) => {
                    if let Some(over) = replaced.pop() {
                        let back = over.map(String::from).unwrap_or_default();
                        text.replace(at - 1..at, &back);
                    }
                }
                None => text.replace(at - 1..at, ""),
            }
            at - 1
        }
        VimKey::Ctrl('w') => {
            let start = word_before(text, at);
            text.replace(start..at, "");
            start
        }
        VimKey::Ctrl('u') => {
            let line_start = text.line_start(at);
            let start = if started_at > line_start && started_at < at {
                started_at
            } else if at == line_start && at > 0 {
                at - 1
            } else {
                line_start
            };
            text.replace(start..at, "");
            start
        }
        VimKey::Left if at > text.line_start(at) => at - 1,
        VimKey::Right if at < text.line_end(at) => at + 1,
        VimKey::Up | VimKey::Down => {
            let line = text.line_of(at);
            let target = if key == VimKey::Up {
                line.checked_sub(1)
            } else {
                (line + 1 < text.line_count()).then_some(line + 1)
            };
            target.map_or(at, |target| {
                let start = text.start_of_line(target);
                (start + text.column(at)).min(text.line_end(start))
            })
        }
        VimKey::Home => text.line_start(at),
        VimKey::End => text.line_end(at),
        VimKey::Delete => {
            if at < text.len() {
                text.replace(at..at + 1, "");
            }
            at
        }
        _ => at,
    }
}

/// Where `Ctrl-W` deletes back to: over blanks, then over one word or run of punctuation; at
/// a line's start, over the line break.
fn word_before(text: &Text, at: usize) -> usize {
    let line_start = text.line_start(at);
    if at == line_start {
        return at.saturating_sub(1);
    }
    let mut start = at;
    while start > line_start && text.class(start - 1, false) == Class::Blank {
        start -= 1;
    }
    if start > line_start {
        let class = text.class(start - 1, false);
        while start > line_start && text.class(start - 1, false) == class {
            start -= 1;
        }
    }
    start
}
