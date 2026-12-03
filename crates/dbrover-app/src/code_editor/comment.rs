//! Toggle comment (W21b, `docs/editor-ergonomics.md`): commenting out the lines a selection
//! touches with a language's line marker, and uncommenting them.

use std::ops::Range;

/// The text after toggling the line comments of the lines `selection` touches, and the
/// selection moved with its text. `None` when every one of those lines is blank.
///
/// The lines are uncommented when every non-blank one starts with `marker` after its
/// indentation, and commented otherwise, so toggling twice gives back the text. A comment is
/// the marker and a space, at the smallest indentation of the lines, so an indented block stays
/// aligned; uncommenting removes the marker and the one space after it, if there is one.
/// Blank lines are left alone.
pub fn toggle_line_comment(
    text: &str,
    selection: Range<usize>,
    marker: &str,
) -> Option<(String, Range<usize>)> {
    let lines = touched_lines(text, &selection);
    let non_blank: Vec<&Range<usize>> = lines
        .iter()
        .filter(|line| !text[(*line).clone()].trim().is_empty())
        .collect();
    let indent = non_blank
        .iter()
        .map(|line| indentation(&text[(*line).clone()]))
        .min()?;
    let commented = non_blank.iter().all(|line| {
        let content = &text[(*line).clone()];
        content[indentation(content)..].starts_with(marker)
    });
    let edits: Vec<Edit> = non_blank
        .iter()
        .map(|line| {
            let content = &text[(*line).clone()];
            if commented {
                uncomment(line.start, content, marker)
            } else {
                Edit::insert(line.start + indent, format!("{marker} "))
            }
        })
        .collect();
    Some(apply(text, &edits, selection))
}

/// The byte ranges of the lines `selection` touches, without their line breaks. A selection
/// that ends at the very start of a line doesn't touch that line, as in other editors: a
/// selection of whole lines ends there.
fn touched_lines(text: &str, selection: &Range<usize>) -> Vec<Range<usize>> {
    let start = selection.start.min(selection.end);
    let mut end = selection.start.max(selection.end);
    if end > start && text[..end].ends_with('\n') {
        end -= 1;
    }
    let first = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let last = text[end..].find('\n').map_or(text.len(), |at| end + at);
    let mut lines = Vec::new();
    let mut line_start = first;
    for line in text[first..last].split('\n') {
        lines.push(line_start..line_start + line.len());
        line_start += line.len() + 1;
    }
    lines
}

/// The length in bytes of `line`'s leading spaces and tabs.
fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Removing the marker after the indentation of the line starting at `line_start`, and the one
/// space after it, if there is one.
fn uncomment(line_start: usize, content: &str, marker: &str) -> Edit {
    let at = indentation(content);
    let after_marker = &content[at + marker.len()..];
    let removed = marker.len() + usize::from(after_marker.starts_with(' '));
    Edit {
        at: line_start + at,
        removed,
        inserted: String::new(),
    }
}

/// One change to the text: `removed` bytes at `at` replaced by `inserted`. A toggle's edits
/// are in the order of their lines, and either all insert or all remove.
struct Edit {
    at: usize,
    removed: usize,
    inserted: String,
}

impl Edit {
    fn insert(at: usize, inserted: String) -> Self {
        Self {
            at,
            removed: 0,
            inserted,
        }
    }
}

/// `edits` applied to `text`, and `selection` moved with the text around it.
fn apply(text: &str, edits: &[Edit], selection: Range<usize>) -> (String, Range<usize>) {
    let mut result = String::with_capacity(text.len() + edits.len() * 4);
    let mut copied = 0;
    for edit in edits {
        result.push_str(&text[copied..edit.at]);
        result.push_str(&edit.inserted);
        copied = edit.at + edit.removed;
    }
    result.push_str(&text[copied..]);
    // The start of a selection stays before a marker inserted where it is, so a selection of
    // whole lines takes in their new markers; its end, and a cursor, go after it, so the cursor
    // stays with the text it was on.
    let is_cursor = selection.start == selection.end;
    let (start_side, end_side) = if selection.start <= selection.end {
        (is_cursor, true)
    } else {
        (true, is_cursor)
    };
    let moved =
        map_offset(edits, selection.start, start_side)..map_offset(edits, selection.end, end_side);
    (result, moved)
}

/// Where byte `offset` of the text is once `edits` are applied. An offset inside removed text
/// goes to where it was; one exactly where text is inserted goes after it when `after_insert`.
fn map_offset(edits: &[Edit], offset: usize, after_insert: bool) -> usize {
    let mut shift = 0isize;
    for edit in edits {
        let end = edit.at + edit.removed;
        let moves = if edit.removed == 0 {
            edit.at < offset || (edit.at == offset && after_insert)
        } else {
            end <= offset
        };
        if moves {
            shift += signed(edit.inserted.len()) - signed(edit.removed);
        } else if edit.at < offset {
            // Inside the removed text: it moves back to where the removal starts.
            shift -= signed(offset - edit.at);
            break;
        } else {
            break;
        }
    }
    offset.saturating_add_signed(shift)
}

fn signed(length: usize) -> isize {
    isize::try_from(length).unwrap_or(isize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toggles `text`, where `[` and `]` mark the selection (one `|` marks a cursor), and gives
    /// back the result marked the same way.
    fn toggle(marked: &str, marker: &str) -> Option<String> {
        let (text, selection) = unmark(marked);
        toggle_line_comment(&text, selection, marker)
            .map(|(text, selection)| mark(&text, selection))
    }

    fn unmark(marked: &str) -> (String, Range<usize>) {
        if let Some(cursor) = marked.find('|') {
            return (marked.replace('|', ""), cursor..cursor);
        }
        let start = marked.find('[').expect("a test text marks its selection");
        let end = marked.find(']').expect("a test text marks its selection") - 1;
        (marked.replace(['[', ']'], ""), start..end)
    }

    fn mark(text: &str, selection: Range<usize>) -> String {
        let mut marked = text.to_owned();
        if selection.start == selection.end {
            marked.insert(selection.start, '|');
        } else {
            marked.insert(selection.end, ']');
            marked.insert(selection.start, '[');
        }
        marked
    }

    #[test]
    fn comments_and_uncomments_lines() {
        let cases = [
            (
                "the cursor's line",
                "SELECT 1;\nSEL|ECT 2;",
                "SELECT 1;\n-- SEL|ECT 2;",
            ),
            (
                "every line the selection touches, at the smallest indentation",
                "SELECT *\nFROM t\nWH[ERE a\n  AND b]",
                "SELECT *\nFROM t\n-- WH[ERE a\n--   AND b]",
            ),
            (
                "a selection of whole lines takes in the markers",
                "[a\nb\n]c",
                "[-- a\n-- b\n]c",
            ),
            (
                "an indented block stays aligned",
                "[  a\n    b]",
                "[  -- a\n  --   b]",
            ),
            (
                "blank lines are left alone",
                "[a\n\n  \nb]",
                "[-- a\n\n  \n-- b]",
            ),
            (
                "uncommenting removes the marker and one space",
                "[-- a\n--   b\n--c]",
                "[a\n  b\nc]",
            ),
            (
                "mixed lines are all commented",
                "[-- a\nb]",
                "[-- -- a\n-- b]",
            ),
            (
                "an indented comment is uncommented in place",
                "  -- a|",
                "  a|",
            ),
            (
                "the cursor stays with its text when uncommenting",
                "-- ab|c",
                "ab|c",
            ),
            (
                "a line break of Windows stays",
                "[a\r\nb]",
                "[-- a\r\n-- b]",
            ),
        ];
        for (case, before, after) in cases {
            assert_eq!(toggle(before, "--").as_deref(), Some(after), "{case}");
        }
    }

    #[test]
    fn a_blank_line_is_left_alone() {
        assert_eq!(toggle("a\n  |\nb", "--"), None);
    }

    #[test]
    fn uses_the_marker_given() {
        assert_eq!(
            toggle("[GET a\nGET b]", "#").as_deref(),
            Some("[# GET a\n# GET b]")
        );
        assert_eq!(
            toggle("db.t.find(|)", "//").as_deref(),
            Some("// db.t.find(|)")
        );
        assert_eq!(
            toggle("// db.t.find(|)", "//").as_deref(),
            Some("db.t.find(|)")
        );
    }

    #[test]
    fn toggling_twice_gives_back_the_text() {
        for text in [
            "[SELECT *\n  FROM t\n\n-- note\nWHERE a]",
            "  -- a\n  b|",
            "[x\n]",
        ] {
            let once = toggle(text, "--").expect("each text has a line to toggle");
            assert_eq!(toggle(&once, "--").as_deref(), Some(text), "{text:?}");
        }
    }

    #[test]
    fn a_backwards_selection_stays_backwards() {
        let text = "a\nb";
        let backwards = Range { start: 3, end: 0 };
        let (toggled, selection) =
            toggle_line_comment(text, backwards, "--").expect("the lines are not blank");
        assert_eq!(toggled, "-- a\n-- b");
        assert_eq!((selection.start, selection.end), (9, 0));
    }
}
