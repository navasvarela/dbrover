//! `u` and `Ctrl-R`: the text before each change, and where the cursor was when it started.
//! Whole texts rather than diffs: a console's statements are small, and a hundred copies of
//! them cost less than the code to merge diffs.

/// The text at one point of the history, and the cursor (a byte offset) when the change that
/// left that point started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    pub cursor: usize,
}

/// How many changes `u` can take back. Vim's own default is a thousand; a hundred is plenty
/// for a statement, and bounds the copies kept.
const MAX_UNDO: usize = 100;

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    /// Keeps `before`, the text as it was before a change, for `u`.
    pub fn record(&mut self, before: Snapshot) {
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The text before the last change, and the cursor where Vim puts it; `current` is kept
    /// for `Ctrl-R`.
    pub fn undo(&mut self, current: &str) -> Option<(String, usize)> {
        let before = self.undo.pop()?;
        let cursor = cursor_after(&before.text, current, before.cursor);
        self.redo.push(Snapshot {
            text: current.to_owned(),
            cursor: before.cursor,
        });
        Some((before.text, cursor))
    }

    pub fn redo(&mut self, current: &str) -> Option<(String, usize)> {
        let after = self.redo.pop()?;
        let cursor = cursor_after(&after.text, current, after.cursor);
        self.undo.push(Snapshot {
            text: current.to_owned(),
            cursor: after.cursor,
        });
        Some((after.text, cursor))
    }
}

/// Where `u` and `Ctrl-R` leave the cursor, as Vim's `u_undoredo`: on the first line that
/// changed, at the column the change started from when that is the line it started on, and
/// at the line's first non-blank otherwise. A change that started one line above the first
/// changed line (`o`) counts as starting on it.
fn cursor_after(restored: &str, replaced: &str, started_at: usize) -> usize {
    let changed_line = restored
        .split('\n')
        .zip(replaced.split('\n'))
        .take_while(|(restored, replaced)| restored == replaced)
        .count();
    let line_count = restored.split('\n').count();
    let started_line = restored[..started_at.min(restored.len())]
        .matches('\n')
        .count();
    let mut line = changed_line.min(line_count - 1);
    if started_line + 1 == line && line > 0 {
        line -= 1;
    }
    let line_start: usize = restored
        .split('\n')
        .take(line)
        .map(|line| line.len() + 1)
        .sum();
    let line_text = restored[line_start..]
        .split('\n')
        .next()
        .unwrap_or_default();
    if started_line == line {
        let column = started_at - line_start;
        let last = line_text.char_indices().last().map_or(0, |(at, _)| at);
        return line_start + column.min(last);
    }
    let first_non_blank = line_text
        .char_indices()
        .find(|(_, c)| !matches!(c, ' ' | '\t'))
        .or_else(|| line_text.char_indices().last())
        .map_or(0, |(at, _)| at);
    line_start + first_non_blank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_the_changes() {
        let mut history = History::default();
        history.record(Snapshot {
            text: "one two".to_owned(),
            cursor: 4,
        });
        assert_eq!(history.undo("one "), Some(("one two".to_owned(), 4)));
        assert_eq!(history.redo("one two"), Some(("one ".to_owned(), 3)));
        assert_eq!(history.redo("one "), None);
        assert_eq!(history.undo("one "), Some(("one two".to_owned(), 4)));
        assert_eq!(history.undo("one two"), None);
    }

    #[test]
    fn undo_goes_to_the_first_changed_line() {
        let mut history = History::default();
        history.record(Snapshot {
            text: "a\nb\n  c".to_owned(),
            cursor: 0,
        });
        assert_eq!(history.undo("a\nb\nc").map(|(_, cursor)| cursor), Some(6));
        history.record(Snapshot {
            text: "a\n  b\nc".to_owned(),
            cursor: 4,
        });
        assert_eq!(history.undo("a\nc").map(|(_, cursor)| cursor), Some(4));
    }
}
