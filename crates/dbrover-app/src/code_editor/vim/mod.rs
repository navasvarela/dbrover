//! An optional Vim mode for the code editor (W21h, `docs/editor-ergonomics.md`): the keys of
//! normal, insert, replace and visual mode, and of the command line (W21j), turned into edits
//! of the text and moves of the cursor. Pure: the editor hands each key over with its text and
//! cursor, and gets back the text, the cursor, and what only it or its owner can do (scroll,
//! set the system clipboard, save, close, go to another pane).
//!
//! What each key does follows Vim, checked against Vim itself by the tests when
//! `DBROVER_TEST_VIM` names a Vim to run. `is`, `as`, `(` and `)` work on statements as
//! DbRover splits them, rather than Vim's sentences.

mod command_line;
mod edit;
mod history;
mod keys;
mod line_mode;
mod motion;
mod parse;
mod range;
mod registers;
mod search;
#[cfg(test)]
mod tests;
mod text;
mod text_object;
mod typing;

use std::ops::Range;

pub use keys::VimKey;
pub use parse::PaneMove;
pub use registers::Registers;

use self::command_line::CommandLine;
use self::edit::Case;
use self::history::{History, Snapshot};
use self::motion::{Context, Find, Motion, Moved, Reach};
use self::parse::{Command, Edit, Entry, Operator, Parse, Parsed, Scroll, Side, Target, parse};
use self::range::{delete_size, lines_from, lines_of, operator_range, yanked};
use self::registers::{DeleteSize, Yanked};
use self::search::Search;
use self::text::Text;
use self::text_object::Selected;
use self::typing::{Typing, type_key};
use super::comment::toggle_line_comment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Replace,
    Visual,
    VisualLine,
    /// After `Ctrl-O` in insert mode: one normal mode command, then insert mode again.
    InsertCommand,
    /// The command line `:`, `/` and `?` open is taking the keys.
    CommandLine,
}

impl Mode {
    /// The mode as Vim's mode line shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Replace => "REPLACE",
            Self::Visual => "VISUAL",
            Self::VisualLine => "VISUAL LINE",
            Self::InsertCommand => "(insert)",
            Self::CommandLine => "COMMAND",
        }
    }

    pub fn is_visual(self) -> bool {
        matches!(self, Self::Visual | Self::VisualLine)
    }

    pub fn is_typing(self) -> bool {
        matches!(self, Self::Insert | Self::Replace)
    }
}

/// The editor's text and its cursor, a byte offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buffer {
    pub text: String,
    pub cursor: usize,
}

impl From<&Buffer> for Snapshot {
    fn from(buffer: &Buffer) -> Self {
        Self {
            text: buffer.text.clone(),
            cursor: buffer.cursor,
        }
    }
}

/// What the machine needs from the editor besides the text.
#[derive(Debug, Clone, Copy, Default)]
pub struct Host<'a> {
    /// The statements' byte ranges, in order, for `is`, `as`, `(` and `)`.
    pub statements: &'a [Range<usize>],
    /// The language's line comment marker, for `gc`; `None` leaves `gc` doing nothing.
    pub line_comment: Option<&'a str>,
    /// The first line shown, and how many are shown, for `H`, `M`, `L` and the scrolling keys.
    pub first_visible_line: usize,
    pub visible_lines: usize,
    /// Reads the system clipboard's text, for `"+` and `"*`: only when one of them is put,
    /// since reading it asks the system.
    pub read_clipboard: Option<fn() -> Option<String>>,
}

impl Host<'_> {
    fn clipboard(&self) -> Option<String> {
        self.read_clipboard.and_then(|read| read())
    }
}

/// What the editor does for the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    SetClipboard(String),
    /// Scrolls the view by lines, down when positive.
    ScrollLines(isize),
    /// Scrolls the view to put the cursor's line there.
    ScrollCursor(ScrollTo),
    /// What the editor's owner does: save, close, go to another pane.
    Owner(OwnerRequest),
}

/// What `:w`, `:q` and `Ctrl-W` ask of the tab the editor is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerRequest {
    /// `:w`, as ⌘S.
    Save,
    /// `:q`, as closing the tab, which asks about unsaved changes; `:q!` closes it without
    /// asking.
    Close { discard: bool },
    /// `:wq` and `:x`.
    SaveAndClose,
    /// `Ctrl-W` and a direction.
    FocusPane(PaneMove),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTo {
    Center,
    Top,
    Bottom,
}

/// One editor's Vim state. The registers are not part of it: every editor shares them, as
/// Vim's buffers do.
#[derive(Debug, Default)]
pub struct Vim {
    mode: Mode,
    pending: Vec<VimKey>,
    history: History,
    /// The column `j` and `k` aim for; `usize::MAX` after `$`.
    want_column: usize,
    /// Where the last key left the cursor, a byte offset: a cursor found elsewhere was moved
    /// by the editor (a click), and `j` and `k` then aim for its column.
    left_cursor: Option<usize>,
    last_find: Option<Find>,
    /// The selection's other end in visual mode, a byte offset.
    visual_anchor: usize,
    insertion: Option<Insertion>,
    last_change: Option<Repeatable>,
    /// Where insert mode was left last, a byte offset, for `gi`.
    last_insert: Option<usize>,
    /// The text when the change under way started, for `u`.
    change_start: Option<Snapshot>,
    /// `Ctrl-R` in insert mode waits for a register's name.
    awaiting_register: bool,
    command_line: Option<CommandLine>,
    /// What `n` and `N` look for, and whether its matches are highlighted (until `:noh`).
    last_search: Option<Search>,
    highlight: bool,
    /// What the last command line said went wrong, shown until the next key.
    message: Option<String>,
}

/// Insert or replace mode under way.
#[derive(Debug, Clone)]
struct Insertion {
    /// The command that started it, for `.`.
    command: Parsed,
    /// How many times what is typed goes in: `3ix<Esc>` types `xxx`.
    count: usize,
    /// `o` and `O` repeat by opening a line for each count.
    opens_lines: bool,
    /// The keys typed, for the count and for `.`.
    typed: Vec<VimKey>,
    /// Unset once `Ctrl-O` ran a command: `.` then repeats what was typed before it.
    recording: bool,
    /// Where typing started, a character index, for `Ctrl-U`.
    started_at: usize,
    /// In replace mode, the characters typed over, for Backspace to put back; `None` where
    /// the typing went past the line's end.
    replaced: Vec<Option<char>>,
    /// The line `Ctrl-O` was typed at the end of: the cursor steps back onto its last
    /// character for the command, and returns past it after, as in Vim.
    command_from_line_end: Option<usize>,
}

/// The last change, for `.`.
#[derive(Debug, Clone)]
struct Repeatable {
    command: Parsed,
    typed: Vec<VimKey>,
    /// A change made in visual mode repeats over as much text from the cursor.
    extent: Option<Extent>,
}

#[derive(Debug, Clone, Copy)]
struct Extent {
    linewise: bool,
    lines: usize,
    /// For one line, how many characters; for more, the last line's last column.
    last: usize,
}

/// One key's work: the text, the cursor as a character index, and the requests made.
struct Editing<'a> {
    text: Text,
    cursor: usize,
    statements: Vec<Range<usize>>,
    host: &'a Host<'a>,
    registers: &'a mut Registers,
    requests: Vec<Request>,
}

impl Editing<'_> {
    fn yank_requests(&mut self, clipboard: Option<String>) {
        if let Some(text) = clipboard {
            self.requests.push(Request::SetClipboard(text));
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.to_string(),
            cursor: self.text.byte(self.cursor),
        }
    }

    /// The cursor where normal mode keeps it: on a character, not past the line's end.
    fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.text.last_column(self.cursor));
    }
}

impl Vim {
    pub fn mode(&self) -> Mode {
        if self.command_line.is_some() {
            return Mode::CommandLine;
        }
        self.mode
    }

    /// The keys typed of a command not finished yet, as Vim's `showcmd` shows them.
    pub fn pending(&self) -> String {
        self.pending.iter().map(ToString::to_string).collect()
    }

    /// The visual selection as a byte range, when in visual mode.
    pub fn selection(&self, buffer: &Buffer) -> Option<Range<usize>> {
        if !self.mode.is_visual() {
            return None;
        }
        let text = Text::new(&buffer.text);
        let cursor = text.index_of_byte(buffer.cursor);
        let range = self.selected(&text, cursor).range;
        Some(text.byte(range.start)..text.byte(range.end))
    }

    /// The visual selection's other end, a byte offset: the cursor's side is the one it is
    /// at.
    pub fn visual_anchor(&self) -> usize {
        self.visual_anchor
    }

    /// Back to normal mode, leaving the text as it is: the editor lost the keyboard, or Vim
    /// mode was turned on.
    pub fn reset(&mut self, buffer: &Buffer) {
        if let Some(start) = self.change_start.take()
            && start.text != buffer.text
        {
            self.history.record(start);
        }
        self.mode = Mode::Normal;
        self.pending.clear();
        self.insertion = None;
        self.awaiting_register = false;
        self.command_line = None;
    }

    /// The text was replaced from outside the machine (formatted, a comment toggled,
    /// reloaded from its file): one `u` takes the replacement back. A change under way is kept
    /// as a step of its own first, and goes on from the new text.
    pub fn record(&mut self, before: &Buffer, after: &Buffer) {
        if let Some(start) = self.change_start.take()
            && start.text != before.text
        {
            self.history.record(start);
        }
        self.history.record(Snapshot::from(before));
        if self.mode.is_typing() {
            self.change_start = Some(Snapshot::from(after));
        }
        self.left_cursor = None;
    }

    /// The pointer moved the cursor to `selection.end`, selecting from `selection.start` when
    /// it dragged. In normal and visual mode a drag selects in visual mode and a click leaves
    /// it; while typing, the cursor only moves, a drag ending where it ended. An open command
    /// line closes, as in Vim.
    pub fn pointer_moved(&mut self, selection: Range<usize>, buffer: &mut Buffer) {
        let text = Text::new(&buffer.text);
        let mut cursor = text.index_of_byte(selection.end);
        self.pending.clear();
        self.command_line = None;
        self.left_cursor = None;
        if self.mode.is_typing() || self.mode == Mode::InsertCommand {
            buffer.cursor = text.byte(cursor);
            return;
        }
        if selection.start == selection.end {
            self.mode = Mode::Normal;
        } else {
            let mut anchor = text.index_of_byte(selection.start);
            // The selection's far end is past its last character, where visual mode's cursor
            // or anchor is on it.
            if cursor > anchor {
                cursor -= 1;
            } else {
                anchor -= 1;
            }
            self.visual_anchor = text.byte(anchor);
            if !self.mode.is_visual() {
                self.mode = Mode::Visual;
            }
        }
        buffer.cursor = text.byte(cursor.min(text.last_column(cursor)));
    }

    /// One key, which may change the text and move the cursor; returns what the editor is to
    /// do for it.
    pub fn handle(
        &mut self,
        key: VimKey,
        buffer: &mut Buffer,
        host: &Host<'_>,
        registers: &mut Registers,
    ) -> Vec<Request> {
        self.message = None;
        let text = Text::new(&buffer.text);
        let cursor = text.index_of_byte(buffer.cursor);
        if self.left_cursor != Some(buffer.cursor) {
            self.want_column = text.column(cursor);
        }
        let statements = host
            .statements
            .iter()
            .map(|statement| text.index_of_byte(statement.start)..text.index_of_byte(statement.end))
            .collect();
        let mut editing = Editing {
            text,
            cursor,
            statements,
            host,
            registers,
            requests: Vec::new(),
        };
        if self.command_line.is_some() {
            self.command_line_key(key, &mut editing);
        } else if self.mode.is_typing() {
            self.insert_key(key, &mut editing);
        } else {
            self.normal_key(key, &mut editing);
        }
        if matches!(self.mode, Mode::Normal) || self.mode.is_visual() {
            editing.clamp_cursor();
        }
        buffer.text = editing.text.to_string();
        buffer.cursor = editing.text.byte(editing.cursor);
        self.left_cursor = Some(buffer.cursor);
        editing.requests
    }

    fn normal_key(&mut self, key: VimKey, editing: &mut Editing<'_>) {
        self.pending.push(key);
        match parse(&self.pending, self.mode.is_visual()) {
            Parse::Incomplete => {}
            Parse::Invalid => self.pending.clear(),
            Parse::Done(parsed) => {
                self.pending.clear();
                let one_command = self.mode == Mode::InsertCommand;
                self.execute(parsed, editing);
                // A command line opened waits for its Enter or Esc.
                if one_command && self.mode == Mode::InsertCommand && self.command_line.is_none() {
                    self.resume_typing(editing);
                }
            }
        }
    }

    fn execute(&mut self, parsed: Parsed, editing: &mut Editing<'_>) {
        match parsed.command {
            Command::Move(motion) => self.move_cursor(motion, parsed.count, editing),
            Command::Operate { .. } | Command::Edit(_) | Command::Insert(_) | Command::Replace => {
                self.change(parsed, editing);
            }
            Command::Visual { linewise } => self.toggle_visual(linewise, editing),
            Command::SwapEnds => {
                let anchor = editing.text.index_of_byte(self.visual_anchor);
                self.visual_anchor = editing.text.byte(editing.cursor);
                editing.cursor = anchor;
            }
            Command::SelectObject { object, around } => {
                let selected = text_object::select(
                    object,
                    &editing.text,
                    editing.cursor,
                    around,
                    parsed.count1(),
                    &editing.statements,
                );
                if let Some(selected) = selected {
                    self.select(&selected, editing);
                }
            }
            Command::Undo => self.walk_history(parsed.count1(), editing, History::undo),
            Command::Redo => self.walk_history(parsed.count1(), editing, History::redo),
            Command::Repeat => self.repeat(parsed.count, editing),
            Command::Scroll(scroll) => self.scroll(scroll, parsed.count1(), editing),
            Command::Line(kind) => self.open_command_line(kind, editing),
            Command::Pane(pane) => editing
                .requests
                .push(Request::Owner(OwnerRequest::FocusPane(pane))),
            Command::Cancel => {
                if self.mode.is_visual() {
                    self.mode = Mode::Normal;
                }
            }
        }
        if !keeps_wanted_column(parsed.command) {
            self.want_column = if parsed.command == Command::Move(Motion::LineEnd) {
                usize::MAX
            } else {
                editing.text.column(editing.cursor)
            };
        }
    }

    fn context<'e>(&'e self, editing: &'e Editing<'_>, operator: bool) -> Context<'e> {
        Context {
            want_column: self.want_column,
            last_find: self.last_find,
            operator,
            statements: &editing.statements,
            first_visible_line: editing.host.first_visible_line,
            visible_lines: editing.host.visible_lines,
            last_search: self.last_search.as_ref(),
        }
    }

    fn move_cursor(&mut self, motion: Motion, count: Option<usize>, editing: &mut Editing<'_>) {
        if let Some(moved) = self.motion_target(motion, count, editing, None) {
            editing.cursor = moved.to;
        }
    }

    /// Where `motion` goes, for a move or for `operator`. The searches and `f`, `t`, `F` and
    /// `T` are remembered for `n` and `;`.
    fn motion_target(
        &mut self,
        motion: Motion,
        count: Option<usize>,
        editing: &Editing<'_>,
        operator: Option<Operator>,
    ) -> Option<Moved> {
        let moved = match (motion, operator) {
            (Motion::SearchWord(word), _) => return self.search_word(word, count, editing),
            (_, Some(operator)) => self.operator_motion(operator, motion, count, editing),
            (_, None) => motion::apply(
                motion,
                &editing.text,
                editing.cursor,
                count,
                &self.context(editing, false),
            ),
        };
        match motion {
            Motion::Find(find) if moved.is_some() => self.last_find = Some(find),
            Motion::SearchNext { .. } => self.searched_again(moved.is_some()),
            _ => {}
        }
        moved
    }

    /// A command that changes the text: one step for `u`, and the change `.` repeats.
    fn change(&mut self, parsed: Parsed, editing: &mut Editing<'_>) {
        let extent = matches!(
            parsed.command,
            Command::Operate {
                target: Target::Selection,
                ..
            } | Command::Edit(_)
        )
        .then(|| self.extent(editing))
        .flatten();
        self.begin_change(editing);
        let changed = match parsed.command {
            Command::Operate { operator, target } => {
                self.operate(operator, target, parsed, editing)
            }
            Command::Edit(edit) => self.edit(edit, parsed, editing),
            Command::Insert(entry) => {
                self.enter_insert(entry, parsed, editing);
                true
            }
            Command::Replace => {
                self.start_typing(parsed, parsed.count1(), false, editing);
                self.mode = Mode::Replace;
                true
            }
            _ => false,
        };
        if self.mode.is_typing() {
            return;
        }
        self.end_change(editing);
        if changed && is_repeatable(parsed.command) {
            self.last_change = Some(Repeatable {
                command: parsed,
                typed: Vec::new(),
                extent,
            });
        }
    }

    fn begin_change(&mut self, editing: &Editing<'_>) {
        if self.change_start.is_none() {
            self.change_start = Some(editing.snapshot());
        }
    }

    fn end_change(&mut self, editing: &Editing<'_>) {
        if let Some(start) = self.change_start.take()
            && start.text != editing.text.to_string()
        {
            self.history.record(start);
        }
    }

    /// `u` and `Ctrl-R`: `step` is `History::undo` or `History::redo`.
    fn walk_history(
        &mut self,
        count: usize,
        editing: &mut Editing<'_>,
        step: fn(&mut History, &str) -> Option<(String, usize)>,
    ) {
        for _ in 0..count {
            let current = editing.text.to_string();
            let Some((text, cursor)) = step(&mut self.history, &current) else {
                break;
            };
            editing.text = Text::new(&text);
            editing.cursor = editing.text.index_of_byte(cursor);
        }
        self.mode = Mode::Normal;
    }

    fn repeat(&mut self, count: Option<usize>, editing: &mut Editing<'_>) {
        let Some(change) = self.last_change.clone() else {
            return;
        };
        let mut command = change.command;
        if count.is_some() {
            command.count = count;
        }
        if let Some(extent) = change.extent {
            self.select_extent(extent, editing);
        }
        self.execute(command, editing);
        if self.mode.is_typing() {
            for key in change.typed {
                self.typed_key(key, editing);
            }
            self.finish_typing(editing);
        }
    }

    // Operators.

    fn operate(
        &mut self,
        operator: Operator,
        target: Target,
        parsed: Parsed,
        editing: &mut Editing<'_>,
    ) -> bool {
        let Some(selected) = self.target(operator, target, parsed, editing) else {
            return false;
        };
        if self.mode.is_visual() {
            self.mode = Mode::Normal;
        }
        // Vim starts an operator from the start of its text (a line's start for whole
        // lines), and that is where `u` puts the cursor back.
        if let Some(start) = &mut self.change_start {
            start.cursor = editing.text.byte(selected.range.start);
        }
        let register = parsed.register;
        match operator {
            Operator::Delete => self.delete(&selected, register, delete_size(target), editing),
            Operator::Change => {
                self.change_text(&selected, register, delete_size(target), editing);
                self.start_typing(parsed, 1, false, editing);
            }
            Operator::Yank => self.yank(&selected, register, editing),
            Operator::ShiftRight | Operator::ShiftLeft => {
                let lines = lines_of(&editing.text, &selected.range);
                let first = lines.start;
                edit::shift_lines(&mut editing.text, lines, operator == Operator::ShiftRight);
                editing.cursor = editing
                    .text
                    .first_non_blank(editing.text.start_of_line(first));
            }
            Operator::Lower | Operator::Upper | Operator::ToggleCase => {
                let case = match operator {
                    Operator::Lower => Case::Lower,
                    Operator::Upper => Case::Upper,
                    _ => Case::Toggle,
                };
                edit::change_case(&mut editing.text, selected.range.clone(), case);
                editing.cursor = selected.range.start;
            }
            Operator::Comment => return comment(&selected, editing),
        }
        true
    }

    /// The text an operator works on.
    fn target(
        &mut self,
        operator: Operator,
        target: Target,
        parsed: Parsed,
        editing: &Editing<'_>,
    ) -> Option<Selected> {
        let (text, cursor) = (&editing.text, editing.cursor);
        match target {
            Target::Motion(motion) => {
                let moved = self.motion_target(motion, parsed.count, editing, Some(operator))?;
                Some(operator_range(text, cursor, moved))
            }
            Target::Object { object, around } => text_object::select(
                object,
                text,
                cursor,
                around,
                parsed.count1(),
                &editing.statements,
            ),
            Target::Lines => lines_from(text, cursor, parsed.count1()),
            Target::Selection => Some(self.selected(text, cursor)),
        }
    }

    /// Where a motion goes for an operator. `cw` on a word changes to its end, as `ce`, not
    /// to the next word.
    fn operator_motion(
        &self,
        operator: Operator,
        motion: Motion,
        count: Option<usize>,
        editing: &Editing<'_>,
    ) -> Option<Moved> {
        let (text, from) = (&editing.text, editing.cursor);
        if let (Operator::Change, Motion::WordForward { big }) = (operator, motion)
            && text.class(from, big) != text::Class::Blank
        {
            let mut at = from;
            let count = count.unwrap_or(1).max(1);
            return motion::end_word(text, &mut at, count, big, true, false).then_some(Moved {
                to: at,
                reach: Reach::Inclusive,
            });
        }
        motion::apply(motion, text, from, count, &self.context(editing, true))
    }

    fn delete(
        &mut self,
        selected: &Selected,
        register: Option<char>,
        size: DeleteSize,
        editing: &mut Editing<'_>,
    ) {
        if selected.range.is_empty() {
            return;
        }
        let clipboard = editing
            .registers
            .delete(register, yanked(&editing.text, selected), size);
        editing.yank_requests(clipboard);
        let mut range = selected.range.clone();
        let text = &mut editing.text;
        // The last line has no line break of its own: the one before it goes with it.
        if selected.linewise
            && range.end == text.len()
            && !text.is_newline(range.end.saturating_sub(1))
            && range.start > 0
        {
            range.start -= 1;
        }
        text.replace(range.clone(), "");
        editing.cursor = if selected.linewise {
            text.first_non_blank(range.start.min(text.len()))
        } else {
            range.start
        };
    }

    /// `c`: the text goes as with `d`, except that whole lines leave one empty line to type in.
    fn change_text(
        &mut self,
        selected: &Selected,
        register: Option<char>,
        size: DeleteSize,
        editing: &mut Editing<'_>,
    ) {
        let clipboard = editing
            .registers
            .delete(register, yanked(&editing.text, selected), size);
        editing.yank_requests(clipboard);
        let mut range = selected.range.clone();
        if selected.linewise
            && editing.text.is_newline(range.end.saturating_sub(1))
            && range.end > range.start
        {
            range.end -= 1;
        }
        editing.text.replace(range.clone(), "");
        editing.cursor = range.start;
    }

    fn yank(&mut self, selected: &Selected, register: Option<char>, editing: &mut Editing<'_>) {
        if selected.range.is_empty() {
            return;
        }
        let clipboard = editing
            .registers
            .yank(register, yanked(&editing.text, selected));
        editing.yank_requests(clipboard);
        let text = &editing.text;
        editing.cursor = if selected.linewise {
            let first = text.line_start(selected.range.start);
            if first < text.line_start(editing.cursor) {
                text.at_column(first, text.column(editing.cursor))
            } else {
                editing.cursor
            }
        } else {
            selected.range.start
        };
    }

    // Edits.

    fn edit(&mut self, edit: Edit, parsed: Parsed, editing: &mut Editing<'_>) -> bool {
        let count = parsed.count1();
        if self.mode.is_visual() {
            return self.visual_edit(edit, parsed, editing);
        }
        let (text, at) = (&mut editing.text, editing.cursor);
        let moved = match edit {
            Edit::ReplaceChar(with) => edit::replace_chars(text, at, count, with),
            Edit::ToggleCase => {
                let end = (at + count).min(text.line_end(at));
                (end > at).then(|| {
                    edit::change_case(text, at..end, Case::Toggle);
                    end.min(text.last_column(at))
                })
            }
            Edit::Join { spaces } => edit::join(text, at, count, spaces),
            Edit::Put(put) => {
                let host = editing.host;
                let Some(yanked) = editing.registers.get(parsed.register, || host.clipboard())
                else {
                    return false;
                };
                Some(edit::put(text, at, &yanked, count, put))
            }
            Edit::Add { subtract } => {
                let delta = i64::try_from(count).unwrap_or(i64::MAX);
                edit::add_to_number(text, at, if subtract { -delta } else { delta })
            }
        };
        if let Some(cursor) = moved {
            editing.cursor = cursor;
        }
        moved.is_some()
    }

    fn visual_edit(&mut self, edit: Edit, parsed: Parsed, editing: &mut Editing<'_>) -> bool {
        let selected = self.selected(&editing.text, editing.cursor);
        self.mode = Mode::Normal;
        let range = selected.range.clone();
        let text = &mut editing.text;
        match edit {
            Edit::ReplaceChar(with) => {
                let replaced: String = text
                    .chars(range.clone())
                    .iter()
                    .map(|&c| if c == '\n' { c } else { with })
                    .collect();
                text.replace(range.clone(), &replaced);
                editing.cursor = range.start;
            }
            Edit::Join { spaces } => {
                let lines = lines_of(text, &range);
                let count = lines.len().max(2);
                let start = text.start_of_line(lines.start);
                if let Some(cursor) = edit::join(text, start, count, spaces) {
                    editing.cursor = cursor;
                }
            }
            Edit::Put(put) => {
                let host = editing.host;
                let register = editing.registers.get(parsed.register, || host.clipboard());
                let Some(register) = register else {
                    return false;
                };
                // Vim's `P` in visual mode keeps the register; `p` swaps the selection into it.
                if put.side == Side::After {
                    let clipboard = editing.registers.delete(
                        None,
                        yanked(&editing.text, &selected),
                        DeleteSize::Small,
                    );
                    editing.yank_requests(clipboard);
                }
                self.replace_selection(&selected, &register, editing);
            }
            Edit::ToggleCase | Edit::Add { .. } => return false,
        }
        true
    }

    /// Visual `p`: the selection gives way to the register's text, lines staying lines.
    fn replace_selection(&mut self, selected: &Selected, put: &Yanked, editing: &mut Editing<'_>) {
        let text = &mut editing.text;
        let mut range = selected.range.clone();
        let with = match (selected.linewise, put.linewise) {
            (true, true) | (false, false) => put.text.clone(),
            (true, false) => format!("{}\n", put.text),
            (false, true) => format!("\n{}", put.text),
        };
        if selected.linewise
            && range.end == text.len()
            && !text.is_newline(range.end.saturating_sub(1))
        {
            range.end = text.len();
        }
        text.replace(range.clone(), &with);
        editing.cursor = if put.linewise {
            let first = if selected.linewise {
                range.start
            } else {
                range.start + 1
            };
            text.first_non_blank(first.min(text.len()))
        } else {
            range.start + put.text.chars().count().saturating_sub(1)
        };
    }

    // Insert and replace mode.

    fn enter_insert(&mut self, entry: Entry, parsed: Parsed, editing: &mut Editing<'_>) {
        let text = &mut editing.text;
        let at = editing.cursor;
        let opens_lines = matches!(entry, Entry::Below | Entry::Above);
        editing.cursor = match entry {
            Entry::Before => at,
            Entry::After => (at + 1).min(text.line_end(at)),
            Entry::LineStart => {
                let first = text.first_non_blank(at);
                if text.class(first, false) == text::Class::Blank {
                    text.line_end(at)
                } else {
                    first
                }
            }
            Entry::LineEnd => text.line_end(at),
            Entry::Below => {
                let end = text.line_end(at);
                text.replace(end..end, "\n");
                end + 1
            }
            Entry::Above => {
                let start = text.line_start(at);
                text.replace(start..start, "\n");
                start
            }
            Entry::LastInsert => self
                .last_insert
                .map_or(at, |byte| text.index_of_byte(byte).min(text.len())),
        };
        self.start_typing(parsed, parsed.count1(), opens_lines, editing);
    }

    fn start_typing(
        &mut self,
        command: Parsed,
        count: usize,
        opens_lines: bool,
        editing: &Editing<'_>,
    ) {
        self.insertion = Some(Insertion {
            command,
            count,
            opens_lines,
            typed: Vec::new(),
            recording: true,
            started_at: editing.cursor,
            replaced: Vec::new(),
            command_from_line_end: None,
        });
        self.mode = Mode::Insert;
    }

    fn insert_key(&mut self, key: VimKey, editing: &mut Editing<'_>) {
        if self.awaiting_register {
            self.awaiting_register = false;
            self.insert_register(key, editing);
            return;
        }
        match key {
            VimKey::Esc => self.finish_typing(editing),
            VimKey::Ctrl('r') => self.awaiting_register = true,
            VimKey::Ctrl('o') => {
                if let Some(insertion) = &mut self.insertion
                    && insertion.recording
                {
                    insertion.recording = false;
                    self.last_change = Some(Repeatable {
                        command: insertion.command,
                        typed: insertion.typed.clone(),
                        extent: None,
                    });
                }
                let text = &editing.text;
                let at_line_end = editing.cursor == text.line_end(editing.cursor)
                    && !text.line_is_empty(editing.cursor);
                if at_line_end {
                    editing.cursor -= 1;
                }
                if let Some(insertion) = &mut self.insertion {
                    insertion.command_from_line_end =
                        at_line_end.then(|| text.line_of(editing.cursor));
                }
                self.end_change(editing);
                self.mode = Mode::InsertCommand;
            }
            _ => self.typed_key(key, editing),
        }
    }

    /// `Ctrl-R` and a register's name: its text typed in, as if typed, so `.` repeats it.
    fn insert_register(&mut self, name: VimKey, editing: &mut Editing<'_>) {
        let VimKey::Char(name) = name else {
            return;
        };
        let host = editing.host;
        let Some(yanked) = editing.registers.get(Some(name), || host.clipboard()) else {
            return;
        };
        for c in yanked.text.chars() {
            self.typed_key(
                if c == '\n' {
                    VimKey::Enter
                } else {
                    VimKey::Char(c)
                },
                editing,
            );
        }
    }

    fn typed_key(&mut self, key: VimKey, editing: &mut Editing<'_>) {
        let replace = self.mode == Mode::Replace;
        let Some(insertion) = &mut self.insertion else {
            return;
        };
        if insertion.recording {
            insertion.typed.push(key);
        }
        let replaced = replace.then_some(&mut insertion.replaced);
        let typing = Typing {
            started_at: insertion.started_at,
            replaced,
        };
        editing.cursor = type_key(&mut editing.text, editing.cursor, key, typing);
    }

    /// Back to insert mode after `Ctrl-O`'s command. The cursor goes past the line's last
    /// character if the command was typed there and left it on that line, or if it went to
    /// the line's end (`$`).
    fn resume_typing(&mut self, editing: &mut Editing<'_>) {
        self.mode = Mode::Insert;
        self.begin_change(editing);
        let text = &editing.text;
        let at = editing.cursor;
        let on_last_char = !text.line_is_empty(at) && at == text.last_column(at);
        let from_line_end = self
            .insertion
            .as_ref()
            .and_then(|insertion| insertion.command_from_line_end)
            == Some(text.line_of(at));
        if on_last_char && (from_line_end || self.want_column > text.column(at)) {
            editing.cursor += 1;
        }
    }

    /// Esc in insert or replace mode: the count's repeats, and back to normal mode.
    fn finish_typing(&mut self, editing: &mut Editing<'_>) {
        if let Some(insertion) = self.insertion.take() {
            for _ in 1..insertion.count {
                if insertion.opens_lines {
                    let end = editing.text.line_end(editing.cursor);
                    editing.text.replace(end..end, "\n");
                    editing.cursor = end + 1;
                }
                for &key in &insertion.typed {
                    let typing = Typing {
                        started_at: insertion.started_at,
                        replaced: None,
                    };
                    editing.cursor = type_key(&mut editing.text, editing.cursor, key, typing);
                }
            }
            if insertion.recording {
                self.last_change = Some(Repeatable {
                    command: insertion.command,
                    typed: insertion.typed,
                    extent: None,
                });
            }
        }
        self.last_insert = Some(editing.text.byte(editing.cursor));
        if editing.cursor > editing.text.line_start(editing.cursor) {
            editing.cursor -= 1;
        }
        self.want_column = editing.text.column(editing.cursor);
        self.mode = Mode::Normal;
        self.awaiting_register = false;
        self.end_change(editing);
    }

    // Visual mode.

    fn toggle_visual(&mut self, linewise: bool, editing: &Editing<'_>) {
        let mode = if linewise {
            Mode::VisualLine
        } else {
            Mode::Visual
        };
        if self.mode == mode {
            self.mode = Mode::Normal;
            return;
        }
        if !self.mode.is_visual() {
            self.visual_anchor = editing.text.byte(editing.cursor);
        }
        self.mode = mode;
    }

    fn selected(&self, text: &Text, cursor: usize) -> Selected {
        let anchor = text.index_of_byte(self.visual_anchor).min(text.len());
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        if self.mode == Mode::VisualLine {
            return Selected {
                range: text.lines_range(start, end),
                linewise: true,
            };
        }
        // After `$` the selection takes the line break too.
        let end = if self.want_column == usize::MAX && end == cursor {
            text.line_end(cursor)
        } else {
            end
        };
        Selected {
            range: start..(end + 1).min(text.len()),
            linewise: false,
        }
    }

    /// `viw` and the other objects in visual mode: the selection becomes the object.
    fn select(&mut self, selected: &Selected, editing: &mut Editing<'_>) {
        if selected.range.is_empty() {
            return;
        }
        if selected.linewise {
            self.mode = Mode::VisualLine;
        }
        self.visual_anchor = editing.text.byte(selected.range.start);
        editing.cursor = selected.range.end - 1;
    }

    /// How much the selection covers, for `.` to repeat a visual change over.
    fn extent(&self, editing: &Editing<'_>) -> Option<Extent> {
        if !self.mode.is_visual() {
            return None;
        }
        let text = &editing.text;
        let anchor = text.index_of_byte(self.visual_anchor);
        let (start, end) = (anchor.min(editing.cursor), anchor.max(editing.cursor));
        let lines = text.line_of(end) - text.line_of(start) + 1;
        Some(Extent {
            linewise: self.mode == Mode::VisualLine,
            lines,
            last: if lines == 1 {
                end - start + 1
            } else {
                text.column(end)
            },
        })
    }

    fn select_extent(&mut self, extent: Extent, editing: &mut Editing<'_>) {
        let text = &editing.text;
        let start = editing.cursor;
        let last_line = (text.line_of(start) + extent.lines - 1).min(text.line_count() - 1);
        let end = if extent.lines == 1 {
            (start + extent.last - 1).min(text.last_column(start))
        } else {
            text.at_column(text.start_of_line(last_line), extent.last)
        };
        self.visual_anchor = text.byte(start);
        editing.cursor = if extent.linewise {
            text.start_of_line(last_line)
        } else {
            end
        };
        self.mode = if extent.linewise {
            Mode::VisualLine
        } else {
            Mode::Visual
        };
    }

    // Scrolling.

    fn scroll(&mut self, scroll: Scroll, count: usize, editing: &mut Editing<'_>) {
        let host = editing.host;
        let visible = host.visible_lines.max(1);
        let (lines, moves_cursor) = match scroll {
            Scroll::CursorCenter | Scroll::CursorTop | Scroll::CursorBottom => {
                let to = match scroll {
                    Scroll::CursorCenter => ScrollTo::Center,
                    Scroll::CursorTop => ScrollTo::Top,
                    _ => ScrollTo::Bottom,
                };
                editing.requests.push(Request::ScrollCursor(to));
                return;
            }
            Scroll::LinesDown => (signed(count), false),
            Scroll::LinesUp => (-signed(count), false),
            Scroll::HalfPageDown => (signed((visible / 2).max(1)), true),
            Scroll::HalfPageUp => (-signed((visible / 2).max(1)), true),
            Scroll::PageDown => (signed(visible.saturating_sub(2).max(1)), true),
            Scroll::PageUp => (-signed(visible.saturating_sub(2).max(1)), true),
        };
        editing.requests.push(Request::ScrollLines(lines));
        let text = &editing.text;
        let line = text.line_of(editing.cursor);
        let last = text.line_count() - 1;
        let target = if moves_cursor {
            line.saturating_add_signed(lines).min(last)
        } else {
            // The cursor stays, unless the scroll takes its line out of view.
            let first = host
                .first_visible_line
                .saturating_add_signed(lines)
                .min(last);
            let last_shown = (first + visible - 1).min(last);
            line.clamp(first, last_shown)
        };
        if target != line {
            editing.cursor = if moves_cursor {
                text.first_non_blank(text.start_of_line(target))
            } else {
                text.at_column(text.start_of_line(target), self.want_column)
            };
        }
    }
}

fn signed(lines: usize) -> isize {
    isize::try_from(lines).unwrap_or(isize::MAX)
}

fn comment(selected: &Selected, editing: &mut Editing<'_>) -> bool {
    let Some(marker) = editing.host.line_comment else {
        return false;
    };
    let text = &editing.text;
    let first_line = text.line_of(selected.range.start);
    let lines = text.lines_range(
        selected.range.start,
        selected
            .range
            .end
            .saturating_sub(1)
            .max(selected.range.start),
    );
    let bytes = text.byte(lines.start)..text.byte(lines.end);
    let Some((commented, _)) = toggle_line_comment(&text.to_string(), bytes, marker) else {
        return false;
    };
    editing.text = Text::new(&commented);
    editing.cursor = editing
        .text
        .first_non_blank(editing.text.start_of_line(first_line));
    true
}

fn is_repeatable(command: Command) -> bool {
    !matches!(
        command,
        Command::Operate {
            operator: Operator::Yank,
            ..
        }
    )
}

/// `j`, `k` and the scrolling keys keep the column the cursor aims for.
fn keeps_wanted_column(command: Command) -> bool {
    matches!(
        command,
        Command::Move(Motion::Up | Motion::Down)
            | Command::Scroll(
                Scroll::LinesDown
                    | Scroll::LinesUp
                    | Scroll::CursorCenter
                    | Scroll::CursorTop
                    | Scroll::CursorBottom
            )
            | Command::Visual { .. }
            | Command::Line(_)
            | Command::Pane(_)
            | Command::Cancel
    )
}
