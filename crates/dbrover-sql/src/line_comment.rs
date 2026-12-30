//! Text that isn't DbRover's own, written into an SQL comment.

/// `text` as one comment to the end of the line, `-- text`.
///
/// A name or a value may hold a line break, which would end the comment there and leave the rest
/// as SQL. Line breaks, and the other control characters that some databases take for one, are
/// written as escapes: `\n`, `\u{85}`.
pub fn line_comment(text: &str) -> String {
    let mut comment = String::with_capacity(text.len() + "-- ".len());
    comment.push_str("-- ");
    for character in text.chars() {
        if ends_a_line(character) {
            comment.extend(character.escape_default());
        } else {
            comment.push(character);
        }
    }
    comment
}

fn ends_a_line(character: char) -> bool {
    const LINE_SEPARATOR: char = '\u{2028}';
    const PARAGRAPH_SEPARATOR: char = '\u{2029}';
    (character.is_control() && character != '\t')
        || matches!(character, LINE_SEPARATOR | PARAGRAPH_SEPARATOR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dialect, split_statements};

    #[test]
    fn stays_one_comment_whatever_the_text_holds() {
        let cases = [
            ("Drops table orders", "-- Drops table orders"),
            ("a\tb", "-- a\tb"),
            ("x\nDELETE FROM t; --", r"-- x\nDELETE FROM t; --"),
            ("x\r\nDELETE FROM t", r"-- x\r\nDELETE FROM t"),
            ("x\u{85}y\u{2028}z\u{b}", r"-- x\u{85}y\u{2028}z\u{b}"),
        ];
        for (text, written) in cases {
            let comment = line_comment(text);
            assert_eq!(comment, written);
            for dialect in Dialect::ALL {
                assert!(
                    split_statements(&comment, dialect).is_empty(),
                    "{dialect:?}: {comment}"
                );
            }
        }
    }
}
