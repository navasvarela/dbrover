//! The command line that `:`, `/` and `?` open, and the `:` commands it runs: `:w`, `:q`,
//! `:q!`, `:wq`, `:x`, `:{n}`, `:s` over a range of lines, and `:noh`.

use std::ops::RangeInclusive;

use regex::Regex;

use super::parse::LineKind;

/// The command line while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub kind: LineKind,
    pub text: String,
    /// The lines visual mode selected when `:` opened it, for `'<,'>`, counted from 0.
    pub selected_lines: Option<RangeInclusive<usize>>,
}

impl CommandLine {
    /// `Ctrl-W`: the last word typed goes, and the blanks after it.
    pub fn delete_word(&mut self) {
        let trimmed = self.text.trim_end().len();
        let start = self.text[..trimmed]
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map_or(0, |at| {
                // A run of punctuation goes as one word, as a word does.
                if at + 1 == trimmed { at } else { at + 1 }
            });
        self.text.truncate(start);
    }
}

/// A `:` command, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ex {
    Write,
    Quit {
        discard: bool,
    },
    /// `:wq` and `:x`.
    WriteQuit,
    /// `:{n}` and `:$`: the line's first non-blank. Counted from 1; 0 is the first line too.
    GoToLine(LineNumber),
    Substitute(Substitute),
    /// `:noh`: the last search's matches stop being highlighted, until the next search.
    NoHighlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineNumber {
    Number(usize),
    Last,
}

/// `:s/pattern/replacement/flags` over a range of lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitute {
    pub lines: Lines,
    /// Empty for the last search's pattern, as in Vim.
    pub pattern: String,
    /// Regex's replacement syntax: `$1` and `${name}` for groups, `$$` for a dollar.
    pub replacement: String,
    /// `g`: every match on a line rather than the first.
    pub global: bool,
    /// `i`: case ignored whatever the pattern's case.
    pub ignore_case: bool,
}

/// The lines a `:` command works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    /// None given: the cursor's.
    Current,
    /// `%`.
    All,
    /// `'<,'>`: what visual mode selected.
    Selection,
    /// `{a},{b}` or `{a}`, counted from 1.
    Numbers { first: usize, last: usize },
}

/// Why a `:` command couldn't be read, as Vim's message says it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExError {
    #[error("Not an editor command: {0}")]
    NotACommand(String),
    #[error("Trailing characters: {0}")]
    TrailingCharacters(String),
}

/// Reads what was typed after `:`.
pub fn parse_ex(typed: &str) -> Result<Ex, ExError> {
    let not_a_command = || ExError::NotACommand(typed.to_owned());
    let text = typed.trim();
    let (lines, rest) = read_lines(text);
    let rest = rest.trim_start();
    if let Some(after) = rest
        .strip_prefix("substitute")
        .or_else(|| rest.strip_prefix('s'))
    {
        return read_substitute(lines.unwrap_or(Lines::Current), after).ok_or_else(not_a_command);
    }
    let command = match rest {
        "" => {
            return match lines {
                Some(Lines::Numbers { last, .. }) => Ok(Ex::GoToLine(LineNumber::Number(last))),
                _ => Err(not_a_command()),
            };
        }
        "$" => Ex::GoToLine(LineNumber::Last),
        "w" | "write" => Ex::Write,
        "q" | "quit" => Ex::Quit { discard: false },
        "q!" | "quit!" => Ex::Quit { discard: true },
        "wq" | "x" | "xit" | "exit" => Ex::WriteQuit,
        _ if is_abbreviation(rest, "noh", "nohlsearch") => Ex::NoHighlight,
        _ => return Err(not_a_command()),
    };
    if lines.is_some() {
        return Err(ExError::TrailingCharacters(typed.to_owned()));
    }
    Ok(command)
}

/// Whether `typed` is `full` cut short no further than `shortest`, as Vim takes `:noh` to
/// `:nohlsearch`.
fn is_abbreviation(typed: &str, shortest: &str, full: &str) -> bool {
    typed.len() >= shortest.len() && full.starts_with(typed)
}

/// The range before a command, and what follows it.
fn read_lines(text: &str) -> (Option<Lines>, &str) {
    if let Some(rest) = text.strip_prefix('%') {
        return (Some(Lines::All), rest);
    }
    if let Some(rest) = text.strip_prefix("'<,'>") {
        return (Some(Lines::Selection), rest);
    }
    let digits =
        |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let first_len = digits(text);
    if first_len == 0 {
        return (None, text);
    }
    let first: usize = text[..first_len].parse().unwrap_or(usize::MAX);
    let rest = &text[first_len..];
    if let Some(after_comma) = rest.strip_prefix(',') {
        let last_len = digits(after_comma);
        if last_len > 0 {
            let last = after_comma[..last_len].parse().unwrap_or(usize::MAX);
            return (
                Some(Lines::Numbers { first, last }),
                &after_comma[last_len..],
            );
        }
    }
    (Some(Lines::Numbers { first, last: first }), rest)
}

/// `/pattern/replacement/flags`, with any punctuation as the separator and `\` before it
/// to type it. Without `/flags` or `/replacement`, those are empty.
fn read_substitute(lines: Lines, text: &str) -> Option<Ex> {
    let mut chars = text.chars();
    let separator = chars.next()?;
    if separator.is_alphanumeric() || separator.is_whitespace() || separator == '\\' {
        return None;
    }
    let rest = chars.as_str();
    let mut parts = split_unescaped(rest, separator).into_iter();
    let pattern = parts.next().unwrap_or_default();
    let replacement = parts.next().unwrap_or_default();
    let flags = parts.next().unwrap_or_default();
    if parts.next().is_some() {
        return None;
    }
    let mut substitute = Substitute {
        lines,
        pattern,
        replacement,
        global: false,
        ignore_case: false,
    };
    for flag in flags.trim().chars() {
        match flag {
            'g' => substitute.global = true,
            'i' => substitute.ignore_case = true,
            _ => return None,
        }
    }
    Some(Ex::Substitute(substitute))
}

/// `text` split at each `separator` not after a `\`; `\` and the separator become the
/// separator alone, and other `\`s stay for the regular expression.
fn split_unescaped(text: &str, separator: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let part = parts.last_mut();
        match (c, chars.peek()) {
            ('\\', Some(&next)) if next == separator => {
                chars.next();
                part.into_iter().for_each(|part| part.push(separator));
            }
            (c, _) if c == separator => parts.push(String::new()),
            (c, _) => part.into_iter().for_each(|part| part.push(c)),
        }
    }
    parts
}

/// `:s` on `lines` (counted from 0) of `text`: each line's first match, or every one with
/// `global`, replaced. Returns the new text and the last line changed, or `None` when no line
/// had a match.
pub fn substitute(
    text: &str,
    lines: RangeInclusive<usize>,
    regex: &Regex,
    replacement: &str,
    global: bool,
) -> Option<(String, usize)> {
    let mut last_changed = None;
    let replaced: Vec<String> = text
        .split('\n')
        .enumerate()
        .map(|(number, line)| {
            if !lines.contains(&number) || !regex.is_match(line) {
                return line.to_owned();
            }
            last_changed = Some(number);
            let limit = if global { 0 } else { 1 };
            regex.replacen(line, limit, replacement).into_owned()
        })
        .collect();
    last_changed.map(|line| (replaced.join("\n"), line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn substitute_ex(
        lines: Lines,
        pattern: &str,
        replacement: &str,
        global: bool,
        ignore_case: bool,
    ) -> Ex {
        Ex::Substitute(Substitute {
            lines,
            pattern: pattern.to_owned(),
            replacement: replacement.to_owned(),
            global,
            ignore_case,
        })
    }

    #[test]
    fn reads_the_commands() {
        let cases = [
            ("w", Ok(Ex::Write)),
            ("q", Ok(Ex::Quit { discard: false })),
            ("q!", Ok(Ex::Quit { discard: true })),
            ("wq", Ok(Ex::WriteQuit)),
            ("x", Ok(Ex::WriteQuit)),
            ("noh", Ok(Ex::NoHighlight)),
            ("nohlsearch", Ok(Ex::NoHighlight)),
            ("12", Ok(Ex::GoToLine(LineNumber::Number(12)))),
            ("$", Ok(Ex::GoToLine(LineNumber::Last))),
            (
                "s/a/b/",
                Ok(substitute_ex(Lines::Current, "a", "b", false, false)),
            ),
            (
                "%s/st(a)te/s$1/gi",
                Ok(substitute_ex(Lines::All, "st(a)te", "s$1", true, true)),
            ),
            (
                "'<,'>s#a/b#c",
                Ok(substitute_ex(Lines::Selection, "a/b", "c", false, false)),
            ),
            (
                r"2,3s/a\/b/c/g",
                Ok(substitute_ex(
                    Lines::Numbers { first: 2, last: 3 },
                    "a/b",
                    "c",
                    true,
                    false,
                )),
            ),
            (
                "s/a",
                Ok(substitute_ex(Lines::Current, "a", "", false, false)),
            ),
            ("e foo", Err(ExError::NotACommand("e foo".to_owned()))),
            ("s/a/b/z", Err(ExError::NotACommand("s/a/b/z".to_owned()))),
            ("%w", Err(ExError::TrailingCharacters("%w".to_owned()))),
        ];
        for (typed, expected) in cases {
            assert_eq!(parse_ex(typed), expected, "{typed}");
        }
    }

    #[test]
    fn substitutes_on_the_lines_given() {
        let regex = Regex::new("a").unwrap();
        assert_eq!(
            substitute("aa\naa\naa", 1..=2, &regex, "b", false),
            Some(("aa\nba\nba".to_owned(), 2))
        );
        assert_eq!(
            substitute("aa\naa", 0..=0, &regex, "b", true),
            Some(("bb\naa".to_owned(), 0))
        );
        assert_eq!(substitute("xx", 0..=0, &regex, "b", true), None);
    }

    #[test]
    fn ctrl_w_deletes_a_word() {
        let mut line = CommandLine {
            kind: LineKind::Command,
            text: "s/one two ".to_owned(),
            selected_lines: None,
        };
        line.delete_word();
        assert_eq!(line.text, "s/one ");
        line.text = "s/".to_owned();
        line.delete_word();
        assert_eq!(line.text, "s");
    }
}
