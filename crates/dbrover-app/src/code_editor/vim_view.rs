//! The editor's side of Vim mode (W21i, `docs/editor-ergonomics.md`): each frame, before the
//! `TextEdit` draws, its keys go to the machine and the machine's cursor or visual selection
//! becomes egui's; after it draws, a pointer's move goes back to the machine, the machine's
//! requests are done, and Vim's block cursor is painted.

use std::ops::Range;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::{TextEditOutput, TextEditState};
use egui::{Align, Id, Rect, Ui, vec2};

use super::CodeEditor;
use super::view::char_index;
use super::vim::{Buffer, Host, Mode, OwnerRequest, Registers, Request, ScrollTo, Vim, VimKey};
use super::vim_input::keys_for;

/// What Vim mode needs of the editor's language.
#[derive(Clone, Copy)]
pub struct VimLanguage<'a> {
    /// Splits the text into its statements' byte ranges, for `is`, `as`, `(` and `)`.
    pub statements: &'a dyn Fn(&str) -> Vec<Range<usize>>,
    /// The line comment marker, for `gc`; `None` leaves `gc` doing nothing.
    pub line_comment: Option<&'a str>,
}

/// One editor's Vim mode between frames.
#[derive(Debug)]
pub(super) struct VimEditor {
    machine: Vim,
    /// The cursor as the machine has it, a byte offset. egui's own cursor differs in visual
    /// mode, where its selection ends past the character the cursor is on.
    cursor: usize,
    /// The lines shown last frame, for `H`, `M`, `L` and the scrolling keys.
    first_visible_line: usize,
    visible_lines: usize,
    /// What `:w`, `:q` and `Ctrl-W` asked of the editor's owner, until it takes them.
    owner_requests: Vec<OwnerRequest>,
}

impl VimEditor {
    pub(super) fn new(cursor: usize) -> Self {
        Self {
            machine: Vim::default(),
            cursor,
            first_visible_line: 0,
            visible_lines: 0,
            owner_requests: Vec::new(),
        }
    }

    pub(super) fn take_owner_requests(&mut self) -> Vec<OwnerRequest> {
        std::mem::take(&mut self.owner_requests)
    }

    /// The last search's matches, while Vim highlights them.
    pub(super) fn search_matches(&self, text: &str) -> Vec<Range<usize>> {
        self.machine.search_matches(text)
    }

    pub(super) fn mode(&self) -> Mode {
        self.machine.mode()
    }

    pub(super) fn pending(&self) -> String {
        self.machine.pending()
    }

    /// The text was replaced from outside the editor: one `u` takes it back.
    pub(super) fn record(&mut self, before: String, after: &str, cursor: usize) {
        let before = Buffer {
            text: before,
            cursor: self.cursor,
        };
        let after = Buffer {
            text: after.to_owned(),
            cursor,
        };
        self.machine.record(&before, &after);
        self.cursor = cursor;
    }

    /// The cursor was moved from outside the editor.
    pub(super) fn put_cursor(&mut self, cursor: usize) {
        self.cursor = cursor;
    }
}

/// What the keys did this frame, for after the `TextEdit` drew.
pub(super) struct Frame {
    /// egui's cursor as set before drawing: a different one after is the pointer's.
    range: CCursorRange,
    changed: bool,
    pressed: bool,
    requests: Vec<Request>,
}

/// The registers every editor shares, kept in egui's memory between keys.
fn registers_id() -> Id {
    Id::new("vim_registers")
}

/// Hands the frame's keys to the machine, and puts egui's cursor where the machine has it.
pub(super) fn before_show(
    ui: &Ui,
    editor: &mut CodeEditor,
    id: Id,
    language: VimLanguage<'_>,
    system_clipboard: bool,
) -> Frame {
    let vim = editor
        .vim
        .get_or_insert_with(|| VimEditor::new(editor.selection.end));
    vim.cursor = char_boundary(&editor.text, vim.cursor);
    let keys = if ui.memory(|memory| memory.has_focus(id)) {
        take_keys(ui, vim.mode())
    } else {
        Vec::new()
    };
    let mut changed = false;
    let mut requests = Vec::new();
    if !keys.is_empty() {
        let mut registers: Registers = ui
            .data_mut(|data| data.remove_temp(registers_id()))
            .unwrap_or_default();
        registers.set_system_clipboard(system_clipboard);
        let before = editor.text.clone();
        requests = vim.run(&keys, &mut editor.text, language, &mut registers);
        changed = editor.text != before;
        ui.data_mut(|data| data.insert_temp(registers_id(), registers));
    }
    Frame {
        range: show_cursor(ui, editor, id),
        changed,
        pressed: !keys.is_empty(),
        requests,
    }
}

impl VimEditor {
    /// The keys, one after the other, on `text`; returns what the editor is to do for them.
    fn run(
        &mut self,
        keys: &[VimKey],
        text: &mut String,
        language: VimLanguage<'_>,
        registers: &mut Registers,
    ) -> Vec<Request> {
        let mut buffer = Buffer {
            text: std::mem::take(text),
            cursor: self.cursor,
        };
        let mut requests = Vec::new();
        for key in keys {
            let statements = (language.statements)(&buffer.text);
            let host = Host {
                statements: &statements,
                line_comment: language.line_comment,
                first_visible_line: self.first_visible_line,
                visible_lines: self.visible_lines,
                read_clipboard: Some(read_system_clipboard),
            };
            requests.extend(self.machine.handle(*key, &mut buffer, &host, registers));
        }
        *text = buffer.text;
        self.cursor = buffer.cursor;
        requests
    }
}

/// `cursor`, or the character boundary before it, inside `text`: the text may have changed
/// from outside the editor since the machine left the cursor there.
fn char_boundary(text: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

fn take_keys(ui: &Ui, mode: Mode) -> Vec<VimKey> {
    ui.input_mut(|input| {
        let mut keys = Vec::new();
        input.events.retain(|event| match keys_for(event, mode) {
            Some(taken) => {
                keys.extend(taken);
                false
            }
            None => true,
        });
        keys
    })
}

fn read_system_clipboard() -> Option<String> {
    match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
        Ok(text) => Some(text),
        Err(error) => {
            tracing::debug!(%error, "couldn't read the clipboard for a Vim register");
            None
        }
    }
}

/// Puts egui's cursor, or its selection in visual mode, where the machine has its own, and
/// keeps the editor's selection to match.
fn show_cursor(ui: &Ui, editor: &mut CodeEditor, id: Id) -> CCursorRange {
    let Some(vim) = &editor.vim else {
        return CCursorRange::default();
    };
    let buffer = Buffer {
        text: std::mem::take(&mut editor.text),
        cursor: vim.cursor,
    };
    let selection = vim.machine.selection(&buffer);
    editor.text = buffer.text;
    // egui's primary end is the one the cursor is at.
    let (secondary, primary) = match selection {
        None => (vim.cursor, vim.cursor),
        Some(range) if vim.cursor < vim.machine.visual_anchor() => (range.end, range.start),
        Some(range) => (range.start, range.end),
    };
    let char_at = |offset: usize| CCursor::new(char_index(&editor.text, offset));
    let range = CCursorRange::two(char_at(secondary), char_at(primary));
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
    editor.selection = secondary..primary;
    range
}

/// After the `TextEdit` drew: the pointer's moves, the machine's requests, Vim's cursor, and
/// the lines shown for next frame's keys.
pub(super) fn after_show(
    ui: &Ui,
    editor: &mut CodeEditor,
    output: &mut TextEditOutput,
    frame: Frame,
) {
    let id = output.response.id;
    if let Some(range) = output.cursor_range
        && (range.primary.index != frame.range.primary.index
            || range.secondary.index != frame.range.secondary.index)
    {
        pointer_moved(ui, editor, id, &range);
    }
    if output.response.lost_focus()
        && let Some(vim) = &mut editor.vim
    {
        vim.machine.reset(&Buffer {
            text: editor.text.clone(),
            cursor: vim.cursor,
        });
    }
    if frame.changed {
        output.response.mark_changed();
    }
    let Some(vim) = &mut editor.vim else {
        return;
    };
    let cursor = cursor_rect(&editor.text, vim.cursor, output);
    apply_requests(ui, &frame, output, cursor);
    vim.owner_requests
        .extend(frame.requests.iter().filter_map(|request| match request {
            Request::Owner(owner) => Some(*owner),
            _ => None,
        }));
    if frame.pressed {
        // The command line and the mode line are drawn before the editor takes the keys.
        ui.ctx().request_repaint();
    }
    paint_cursor(ui, vim.mode(), cursor, output.response.has_focus());
    let (first, count) = visible_lines(ui, output);
    vim.first_visible_line = first;
    vim.visible_lines = count;
}

fn pointer_moved(ui: &Ui, editor: &mut CodeEditor, id: Id, range: &CCursorRange) {
    let Some(vim) = &mut editor.vim else {
        return;
    };
    let byte = |cursor: CCursor| byte_of_char(&editor.text, cursor.index.0);
    let selection = byte(range.secondary)..byte(range.primary);
    let mut buffer = Buffer {
        text: std::mem::take(&mut editor.text),
        cursor: vim.cursor,
    };
    vim.machine.pointer_moved(selection, &mut buffer);
    editor.text = buffer.text;
    vim.cursor = buffer.cursor;
    show_cursor(ui, editor, id);
    ui.ctx().request_repaint();
}

fn byte_of_char(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(byte, _)| byte)
}

fn apply_requests(ui: &Ui, frame: &Frame, output: &TextEditOutput, cursor: Rect) {
    let row_height = output.galley.rows.first().map_or(0.0, |row| row.height());
    let mut scrolled = false;
    for request in &frame.requests {
        match request {
            Request::SetClipboard(text) => ui.ctx().copy_text(text.clone()),
            Request::ScrollLines(lines) => {
                ui.scroll_with_delta(vec2(0.0, -(*lines as f32) * row_height));
                scrolled = true;
            }
            Request::ScrollCursor(to) => {
                let align = match to {
                    ScrollTo::Top => Align::Min,
                    ScrollTo::Center => Align::Center,
                    ScrollTo::Bottom => Align::Max,
                };
                ui.scroll_to_rect(cursor, Some(align));
                scrolled = true;
            }
            Request::Owner(_) => {}
        }
    }
    if frame.pressed && !scrolled {
        ui.scroll_to_rect(cursor, None);
    }
}

/// Where Vim's cursor is drawn: over the character at `cursor`, or a space's width past the
/// line's end.
fn cursor_rect(text: &str, cursor: usize, output: &TextEditOutput) -> Rect {
    let galley = &output.galley;
    let index = char_index(text, cursor);
    let left = galley.pos_from_cursor(CCursor::new(index));
    let right = galley.pos_from_cursor(CCursor::new(index + 1));
    let on_char = text[cursor.min(text.len())..]
        .chars()
        .next()
        .is_some_and(|c| c != '\n');
    let width = if on_char && right.min.y == left.min.y {
        right.min.x - left.min.x
    } else {
        left.height() / 2.0
    };
    Rect::from_min_size(left.min, vec2(width.max(1.0), left.height()))
        .translate(output.galley_pos.to_vec2())
}

/// A block over the character in normal and visual mode, a bar under it in replace mode;
/// insert mode keeps egui's own cursor. Outlined while the editor doesn't have the keyboard.
fn paint_cursor(ui: &Ui, mode: Mode, rect: Rect, focused: bool) {
    if mode == Mode::Insert {
        return;
    }
    let color = ui.visuals().text_cursor.stroke.color;
    let rect = if mode == Mode::Replace {
        Rect::from_min_max(rect.left_bottom() - vec2(0.0, 2.0), rect.right_bottom())
    } else {
        rect
    };
    let painter = ui.painter();
    if focused {
        painter.rect_filled(rect, 0.0, color.gamma_multiply(0.5));
    } else {
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
    }
}

/// The first row inside the scroll area's view, and how many rows fit in it. A row is a
/// line, as code isn't wrapped often.
fn visible_lines(ui: &Ui, output: &TextEditOutput) -> (usize, usize) {
    let clip = ui.clip_rect();
    let top = output.galley_pos.y;
    let rows = &output.galley.rows;
    let first = rows
        .iter()
        .position(|row| top + row.max_y() > clip.top())
        .unwrap_or(0);
    let count = rows[first..]
        .iter()
        .take_while(|row| top + row.max_y() <= clip.bottom())
        .count();
    (first, count.max(1))
}

/// Vim mode's command line while it is open, or what the last command said went wrong, in a
/// row where the find bar opens. Nothing otherwise.
pub fn command_line(ui: &mut Ui, editor: &CodeEditor) {
    let Some(vim) = &editor.vim else {
        return;
    };
    if let Some(line) = vim.machine.command_line() {
        ui.horizontal(|ui| ui.label(egui::RichText::new(line).monospace()));
    } else if let Some(message) = vim.machine.message() {
        let color = ui.visuals().error_fg_color;
        ui.horizontal(|ui| ui.colored_label(color, egui::RichText::new(message).monospace()));
    }
}

/// Vim mode's mode line: the mode, and the keys of a command not finished yet, as Vim's
/// `showmode` and `showcmd` show them. Nothing while Vim mode is off.
pub fn mode_line(ui: &mut Ui, editor: &CodeEditor) {
    let Some((mode, pending)) = editor.vim_status() else {
        return;
    };
    ui.label(egui::RichText::new(mode.name()).monospace().strong());
    if !pending.is_empty() {
        ui.weak(egui::RichText::new(pending).monospace());
    }
}
