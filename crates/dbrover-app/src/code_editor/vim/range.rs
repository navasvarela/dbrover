//! The text an operator works on: from the cursor to where a motion went, or whole lines, and
//! what goes in the registers from it.

use std::ops::Range;

use super::motion::{Motion, Moved, Reach};
use super::parse::Target;
use super::registers::{DeleteSize, Yanked};
use super::text::Text;
use super::text_object::Selected;

/// The text an operator covers from `from` to where a motion went, by Vim's rules for
/// exclusive motions: one ending at a later line's start ends at the line before's end, and
/// becomes whole lines if it started in the indent (`:help exclusive`).
pub fn operator_range(text: &Text, from: usize, moved: Moved) -> Selected {
    let (start, end) = (from.min(moved.to), from.max(moved.to));
    let chars = |range| Selected {
        range,
        linewise: false,
    };
    match moved.reach {
        Reach::Linewise => Selected {
            range: text.lines_range(start, end),
            linewise: true,
        },
        Reach::Inclusive => {
            let past = text.char(end).is_some_and(|c| c != '\n');
            chars(start..if past { end + 1 } else { end })
        }
        Reach::Exclusive => {
            let ends_at_line_start =
                end > start && text.column(end) == 0 && text.line_of(end) > text.line_of(start);
            if !ends_at_line_start {
                return chars(start..end);
            }
            let in_indent =
                (text.line_start(start)..start).all(|at| matches!(text.char(at), Some(' ' | '\t')));
            if in_indent {
                return Selected {
                    range: text.lines_range(start, end - 1),
                    linewise: true,
                };
            }
            chars(start..end - 1)
        }
    }
}

/// `count` lines from the cursor's, as many as there are; `None` for more than one on the
/// last line.
pub fn lines_from(text: &Text, at: usize, count: usize) -> Option<Selected> {
    let line = text.line_of(at);
    let last = text.line_count() - 1;
    if count > 1 && line == last {
        return None;
    }
    let end_line = (line + count - 1).min(last);
    Some(Selected {
        range: text.lines_range(at, text.start_of_line(end_line)),
        linewise: true,
    })
}

/// The indices of the lines `range` touches.
pub fn lines_of(text: &Text, range: &Range<usize>) -> Range<usize> {
    let first = text.line_of(range.start);
    let last = text.line_of(range.end.saturating_sub(1).max(range.start));
    first..last + 1
}

pub fn yanked(text: &Text, selected: &Selected) -> Yanked {
    let mut yanked = text.string(selected.range.clone());
    if selected.linewise && !yanked.ends_with('\n') {
        yanked.push('\n');
    }
    Yanked {
        text: yanked,
        linewise: selected.linewise,
    }
}

/// The motions whose deletes Vim always keeps in the numbered registers.
pub fn delete_size(target: Target) -> DeleteSize {
    match target {
        Target::Motion(
            Motion::MatchingBracket
            | Motion::ParagraphForward
            | Motion::ParagraphBackward
            | Motion::StatementForward
            | Motion::StatementBackward
            | Motion::SearchNext { .. }
            | Motion::SearchWord(_),
        ) => DeleteSize::Big,
        _ => DeleteSize::Small,
    }
}
