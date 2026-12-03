//! `/`, `?`, `n`, `N`, `*`, `#`, `g*` and `g#`: Rust's regular expressions rather than Vim's,
//! searching on past the text's end from its start, as Vim's `wrapscan` does.

use regex::{Regex, RegexBuilder};

use super::motion::WordSearch;
use super::text::{Class, Text};

/// A search, as `n` repeats it.
#[derive(Debug, Clone)]
pub struct Search {
    pub regex: Regex,
    /// `?` and `#` search towards the text's start, and `n` then goes on that way.
    pub backward: bool,
}

/// Whether a search tells upper from lower case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// As Vim's `smartcase`: a pattern all in lower case ignores case.
    Smart,
    /// As Vim's `ignorecase`, which `*` and `#` follow without `smartcase`.
    Ignore,
}

impl Search {
    /// `None` when `pattern` isn't a regular expression Rust reads.
    pub fn new(pattern: &str, backward: bool, case: Case) -> Option<Self> {
        let ignore_case = match case {
            Case::Smart => !pattern.chars().any(char::is_uppercase),
            Case::Ignore => true,
        };
        let regex = RegexBuilder::new(pattern)
            .case_insensitive(ignore_case)
            .multi_line(true)
            .build()
            .ok()?;
        Some(Self { regex, backward })
    }

    /// `*` and `#` on the word at or after `at` on its line: the whole word, or, for `g*` and
    /// `g#`, the word inside longer ones too. Returns the search and where the word starts,
    /// which is where Vim searches from.
    pub fn for_word(text: &Text, at: usize, word_search: WordSearch) -> Option<(Self, usize)> {
        let word = word_at(text, at)?;
        let escaped = regex::escape(&text.string(word.clone()));
        let pattern = if word_search.whole {
            format!(r"\b{escaped}\b")
        } else {
            escaped
        };
        let search = Self::new(&pattern, word_search.backward, Case::Ignore)?;
        Some((search, word.start))
    }

    /// Where the `count`th match from `from` starts, `forward` or back, a character index.
    pub fn find(&self, text: &Text, from: usize, forward: bool, count: usize) -> Option<usize> {
        let string = text.to_string();
        let starts: Vec<usize> = self
            .regex
            .find_iter(&string)
            .map(|found| text.index_of_byte(found.start()))
            .collect();
        let mut at = from;
        for _ in 0..count.max(1) {
            at = if forward {
                starts.iter().find(|&&start| start > at).or(starts.first())
            } else {
                starts
                    .iter()
                    .rev()
                    .find(|&&start| start < at)
                    .or(starts.last())
            }
            .copied()?;
        }
        Some(at)
    }

    /// Every match, as byte ranges, for the editor to highlight.
    pub fn matches(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        self.regex
            .find_iter(text)
            .filter(|found| !found.is_empty())
            .map(|found| found.range())
            .collect()
    }
}

/// The word under the cursor, or the first after it on the line: its characters' range.
fn word_at(text: &Text, at: usize) -> Option<std::ops::Range<usize>> {
    let end_of_line = text.line_end(at);
    let start = (at..end_of_line).find(|&i| text.class(i, false) == Class::Keyword)?;
    let line_start = text.line_start(at);
    let mut first = start;
    while first > line_start && text.class(first - 1, false) == Class::Keyword {
        first -= 1;
    }
    let mut last = start;
    while last + 1 < end_of_line && text.class(last + 1, false) == Class::Keyword {
        last += 1;
    }
    Some(first..last + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_case_ignores_case_only_in_lower_case_patterns() {
        let text = Text::new("Order order ORDER");
        let lower = Search::new("order", false, Case::Smart).unwrap();
        assert_eq!(lower.matches(&text.to_string()).len(), 3);
        let upper = Search::new("Order", false, Case::Smart).unwrap();
        assert_eq!(upper.matches(&text.to_string()), vec![0..5]);
        assert!(Search::new("(", false, Case::Smart).is_none());
    }

    #[test]
    fn finds_on_past_the_ends() {
        let text = Text::new("a x a x a");
        let search = Search::new("a", false, Case::Smart).unwrap();
        assert_eq!(search.find(&text, 0, true, 1), Some(4));
        assert_eq!(search.find(&text, 0, true, 3), Some(0));
        assert_eq!(search.find(&text, 0, false, 1), Some(8));
        let none = Search::new("z", false, Case::Smart).unwrap();
        assert_eq!(none.find(&text, 0, true, 1), None);
    }
}
