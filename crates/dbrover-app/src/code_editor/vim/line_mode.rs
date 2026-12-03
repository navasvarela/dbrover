//! The machine while the command line is open, and what runs when Enter closes it: a search
//! for `/` and `?`, a `:` command for `:`. Also `*`, `#`, `n` and `N`, which search too.

use std::ops::RangeInclusive;

use super::command_line::{CommandLine, Ex, LineNumber, Lines, Substitute, parse_ex, substitute};
use super::motion::{Moved, Reach, WordSearch};
use super::parse::LineKind;
use super::search::{Case, Search};
use super::text::Text;
use super::{Editing, Mode, OwnerRequest, Request, Vim, VimKey};

const NO_PREVIOUS_SEARCH: &str = "No previous regular expression";
const INVALID_RANGE: &str = "Invalid range";

impl Vim {
    /// `:`, `/` or `?` typed: the command line opens. `:` leaves visual mode, typing `'<,'>`
    /// for the lines it selected; a search keeps it, to move the selection's end.
    pub(super) fn open_command_line(&mut self, kind: LineKind, editing: &Editing<'_>) {
        let mut line = CommandLine {
            kind,
            text: String::new(),
            selected_lines: None,
        };
        if kind == LineKind::Command && self.mode.is_visual() {
            let text = &editing.text;
            let anchor = text.line_of(text.index_of_byte(self.visual_anchor));
            let cursor = text.line_of(editing.cursor);
            line.selected_lines = Some(anchor.min(cursor)..=anchor.max(cursor));
            line.text = "'<,'>".to_owned();
            self.mode = Mode::Normal;
        }
        self.command_line = Some(line);
    }

    /// A key while the command line is open.
    pub(super) fn command_line_key(&mut self, key: VimKey, editing: &mut Editing<'_>) {
        let Some(line) = &mut self.command_line else {
            return;
        };
        match key {
            VimKey::Esc | VimKey::Ctrl('c') => self.command_line = None,
            VimKey::Enter => {
                if let Some(line) = self.command_line.take() {
                    self.run_command_line(&line, editing);
                    self.want_column = editing.text.column(editing.cursor);
                }
            }
            VimKey::Backspace => {
                if line.text.pop().is_none() {
                    self.command_line = None;
                }
            }
            VimKey::Ctrl('u') => line.text.clear(),
            VimKey::Ctrl('w') => line.delete_word(),
            VimKey::Char(c) => line.text.push(c),
            _ => {}
        }
        if self.command_line.is_none() && self.mode == Mode::InsertCommand {
            self.resume_typing(editing);
        }
    }

    fn run_command_line(&mut self, line: &CommandLine, editing: &mut Editing<'_>) {
        match line.kind {
            LineKind::Command => self.run_ex(line, editing),
            LineKind::SearchForward => self.run_search(&line.text, false, editing),
            LineKind::SearchBackward => self.run_search(&line.text, true, editing),
        }
    }

    /// `/pattern` or `?pattern`: an empty pattern searches for the last one again.
    fn run_search(&mut self, pattern: &str, backward: bool, editing: &mut Editing<'_>) {
        let Some(search) = self.search_for(pattern, backward, Case::Smart) else {
            return;
        };
        let found = search.find(&editing.text, editing.cursor, !backward, 1);
        let shown = search.regex.as_str().to_owned();
        self.remember_search(search);
        match found {
            Some(to) => editing.cursor = to,
            None => self.message = Some(format!("Pattern not found: {shown}")),
        }
    }

    /// The search for `pattern`, or the last search's pattern when it is empty. `None`, with a
    /// message, when there is none or `pattern` isn't a regular expression.
    fn search_for(&mut self, pattern: &str, backward: bool, case: Case) -> Option<Search> {
        let search = if pattern.is_empty() {
            self.last_search.as_ref().map(|last| Search {
                regex: last.regex.clone(),
                backward,
            })
        } else {
            Search::new(pattern, backward, case)
        };
        if search.is_none() {
            self.message = Some(if pattern.is_empty() {
                NO_PREVIOUS_SEARCH.to_owned()
            } else {
                format!("Not a regular expression: {pattern}")
            });
        }
        search
    }

    /// A search done becomes what `n` repeats, and its matches are highlighted again.
    fn remember_search(&mut self, search: Search) {
        self.last_search = Some(search);
        self.highlight = true;
    }

    /// `n` and `N` highlight the matches again after `:noh`, and say when there is nothing to
    /// find.
    pub(super) fn searched_again(&mut self, found: bool) {
        match &self.last_search {
            None => self.message = Some(NO_PREVIOUS_SEARCH.to_owned()),
            Some(search) if !found => {
                self.message = Some(format!("Pattern not found: {}", search.regex.as_str()));
            }
            Some(_) => {}
        }
        self.highlight = self.last_search.is_some();
    }

    /// `*`, `#`, `g*` and `g#`: the word at the cursor becomes the last search, which goes on
    /// from the word's start.
    pub(super) fn search_word(
        &mut self,
        word: WordSearch,
        count: Option<usize>,
        editing: &Editing<'_>,
    ) -> Option<Moved> {
        let Some((search, start)) = Search::for_word(&editing.text, editing.cursor, word) else {
            self.message = Some("No string under cursor".to_owned());
            return None;
        };
        let found = search.find(&editing.text, start, !word.backward, count.unwrap_or(1));
        self.remember_search(search);
        found.map(|to| Moved {
            to,
            reach: Reach::Exclusive,
        })
    }

    fn run_ex(&mut self, line: &CommandLine, editing: &mut Editing<'_>) {
        if line.text.trim().is_empty() {
            return;
        }
        let ex = match parse_ex(&line.text) {
            Ok(ex) => ex,
            Err(error) => {
                self.message = Some(error.to_string());
                return;
            }
        };
        let owner = |request| Request::Owner(request);
        match ex {
            Ex::Write => editing.requests.push(owner(OwnerRequest::Save)),
            Ex::Quit { discard } => editing
                .requests
                .push(owner(OwnerRequest::Close { discard })),
            Ex::WriteQuit => editing.requests.push(owner(OwnerRequest::SaveAndClose)),
            Ex::GoToLine(number) => {
                if go_to_line(number, editing).is_none() {
                    self.message = Some(INVALID_RANGE.to_owned());
                }
            }
            Ex::NoHighlight => self.highlight = false,
            Ex::Substitute(substitute) => {
                self.substitute(&substitute, line.selected_lines.clone(), editing);
            }
        }
    }

    /// `:s`, one change for `u`; the cursor goes to the last line changed, as in Vim.
    fn substitute(
        &mut self,
        command: &Substitute,
        selected_lines: Option<RangeInclusive<usize>>,
        editing: &mut Editing<'_>,
    ) {
        let Some(lines) = substituted_lines(command.lines, selected_lines, editing) else {
            self.message = Some(INVALID_RANGE.to_owned());
            return;
        };
        let case = if command.ignore_case {
            Case::Ignore
        } else {
            Case::Smart
        };
        let Some(search) = self.search_for(&command.pattern, false, case) else {
            return;
        };
        let replaced = substitute(
            &editing.text.to_string(),
            lines,
            &search.regex,
            &command.replacement,
            command.global,
        );
        let shown = search.regex.as_str().to_owned();
        self.remember_search(search);
        let Some((text, last_changed)) = replaced else {
            self.message = Some(format!("Pattern not found: {shown}"));
            return;
        };
        self.begin_change(editing);
        editing.text = Text::new(&text);
        editing.cursor = editing
            .text
            .first_non_blank(editing.text.start_of_line(last_changed));
        self.end_change(editing);
    }

    /// The command line, prompt and all, while it is open, for the editor to show.
    pub fn command_line(&self) -> Option<String> {
        self.command_line
            .as_ref()
            .map(|line| format!("{}{}", line.kind.prompt(), line.text))
    }

    /// What the last command said went wrong, until the next key.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The last search's matches in `text`, as byte ranges, while they are highlighted.
    pub fn search_matches(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        match &self.last_search {
            Some(search) if self.highlight => search.matches(text),
            _ => Vec::new(),
        }
    }
}

/// `:{n}`: the line's first non-blank, `:0` being the first line. `None`, moving nothing, for
/// a line past the last, as in Vim.
fn go_to_line(number: LineNumber, editing: &mut Editing<'_>) -> Option<()> {
    let line = match number {
        LineNumber::Number(number) => line_index(number, &editing.text)?,
        LineNumber::Last => editing.text.line_count().saturating_sub(1),
    };
    editing.cursor = editing
        .text
        .first_non_blank(editing.text.start_of_line(line));
    Some(())
}

/// A line number as typed, counted from 1, as an index from 0; `None` past the last line.
fn line_index(number: usize, text: &Text) -> Option<usize> {
    let index = number.saturating_sub(1);
    (index < text.line_count()).then_some(index)
}

/// The lines a `:s` works on, counted from 0. `'<,'>` without a visual selection before it is
/// the cursor's line. `None` for a line past the last.
fn substituted_lines(
    lines: Lines,
    selected_lines: Option<RangeInclusive<usize>>,
    editing: &Editing<'_>,
) -> Option<RangeInclusive<usize>> {
    let current = editing.text.line_of(editing.cursor);
    let range = match lines {
        Lines::Current => current..=current,
        Lines::All => 0..=editing.text.line_count().saturating_sub(1),
        Lines::Selection => selected_lines.unwrap_or(current..=current),
        Lines::Numbers { first, last } => {
            let first = line_index(first, &editing.text)?;
            let last = line_index(last, &editing.text)?;
            first.min(last)..=first.max(last)
        }
    };
    Some(range)
}
