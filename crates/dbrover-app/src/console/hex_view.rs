//! The value panel's hex view (W19c, `docs/value-viewers.md`, "The hex view"): an offset of
//! eight hexadecimal digits, the bytes in two groups of eight, and the same bytes as text.
//! Only the rows on screen are laid out, so 64 MiB costs what 1 KB does.

use std::ops::RangeInclusive;

use egui::{Color32, Label, RichText, ScrollArea, Sense, TextEdit, Ui};

/// Bytes a row holds when the panel is wide enough, and when it isn't: the view never scrolls
/// sideways.
const WIDE_ROW: usize = 16;
const NARROW_ROW: usize = 8;

/// Characters a wide row takes: the offset and its gap (10), 16 bytes of two digits and a space
/// (48), the gap between the groups (1), another gap (2), and 16 characters of text.
const WIDE_ROW_CHARS: f32 = 10.0 + 48.0 + 1.0 + 2.0 + 16.0;

/// What the hex view keeps between frames: the selection, and what **Go to…** was given.
#[derive(Debug, Default)]
pub struct HexState {
    /// The byte a selection started at and the one it reaches now, in either order.
    selection: Option<(usize, usize)>,
    /// A drag across the bytes is selecting.
    dragging: bool,
    goto: String,
    goto_error: Option<String>,
    /// The row to scroll to on the next frame, after **Go to…**.
    scroll_to_row: Option<usize>,
}

impl HexState {
    /// The selected bytes' offsets, first to last.
    pub fn selected(&self) -> Option<RangeInclusive<usize>> {
        self.selection
            .map(|(anchor, end)| anchor.min(end)..=anchor.max(end))
    }

    fn select(&mut self, byte: usize, extend: bool) {
        self.selection = match (self.selection, extend) {
            (Some((anchor, _)), true) => Some((anchor, byte)),
            _ => Some((byte, byte)),
        };
    }

    /// Jumps to the offset typed into **Go to…**, in hexadecimal (`0x1f`, `1f`) or decimal.
    fn go_to(&mut self, length: usize, row_bytes: usize) {
        match parse_offset(&self.goto) {
            Some(offset) if offset < length => {
                self.goto_error = None;
                self.selection = Some((offset, offset));
                self.scroll_to_row = Some(offset / row_bytes);
            }
            Some(_) => self.goto_error = Some(format!("Past the last byte, 0x{:X}", length - 1)),
            None => self.goto_error = Some("An offset, such as 0x1F0 or 496".to_owned()),
        }
    }
}

/// An offset as typed: `0x…` or with a hex letter is hexadecimal, digits alone are decimal.
fn parse_offset(text: &str) -> Option<usize> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return usize::from_str_radix(hex, 16).ok();
    }
    if text
        .chars()
        .any(|c| c.is_ascii_hexdigit() && !c.is_ascii_digit())
    {
        return usize::from_str_radix(text, 16).ok();
    }
    text.parse().ok()
}

/// A byte as the text column shows it: printable ASCII as itself, anything else as `.`.
fn shown_as_text(byte: u8) -> char {
    if byte.is_ascii_graphic() || byte == b' ' {
        char::from(byte)
    } else {
        '.'
    }
}

/// Draws the rows of `bytes` that are on screen, and the line saying what is selected.
pub fn show(ui: &mut Ui, bytes: &[u8], state: &mut HexState) {
    let char_width = ui
        .fonts_mut(|fonts| fonts.glyph_width(&egui::TextStyle::Monospace.resolve(ui.style()), '0'));
    let row_bytes = if ui.available_width() >= WIDE_ROW_CHARS * char_width {
        WIDE_ROW
    } else {
        NARROW_ROW
    };
    selection_line(ui, bytes.len(), row_bytes, state);
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let rows = bytes.len().div_ceil(row_bytes);
    let mut area = ScrollArea::vertical().auto_shrink(false);
    if let Some(row) = state.scroll_to_row.take() {
        let spacing = ui.spacing().item_spacing.y;
        // A row's height as `show_rows` lays them out, so the row lands at the top.
        #[allow(clippy::cast_precision_loss)]
        let offset = row as f32 * (row_height + spacing);
        area = area.vertical_scroll_offset(offset);
    }
    area.show_rows(ui, row_height, rows, |ui, shown| {
        for row in shown {
            hex_row(ui, bytes, row * row_bytes, row_bytes, state);
        }
    });
    if !ui.input(|input| input.pointer.primary_down()) {
        state.dragging = false;
    }
}

/// The line above the rows: where the selection starts and how long it is, and **Go to…**.
fn selection_line(ui: &mut Ui, length: usize, row_bytes: usize, state: &mut HexState) {
    ui.horizontal(|ui| {
        match state.selected() {
            Some(selected) => {
                let count = selected.end() - selected.start() + 1;
                let plural = if count == 1 { "byte" } else { "bytes" };
                ui.label(format!(
                    "Offset 0x{:X}, {count} {plural} selected",
                    selected.start()
                ));
            }
            None => {
                ui.weak("Click a byte, Shift-click to select up to another");
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go = ui.button("Go to");
            let field = ui.add(
                TextEdit::singleline(&mut state.goto)
                    .hint_text("Offset")
                    .desired_width(80.0),
            );
            let entered =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if go.clicked() || entered {
                state.go_to(length, row_bytes);
            }
        });
    });
    if let Some(error) = &state.goto_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}

fn hex_row(ui: &mut Ui, bytes: &[u8], start: usize, row_bytes: usize, state: &mut HexState) {
    let end = (start + row_bytes).min(bytes.len());
    let Some(slice) = bytes.get(start..end) else {
        return;
    };
    let selected = state.selected();
    let highlight = ui.visuals().selection.bg_fill;
    let is_selected = |offset: usize| {
        selected
            .as_ref()
            .is_some_and(|range| range.contains(&offset))
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add(
            Label::new(RichText::new(format!("{start:08X}  ")).monospace().weak())
                .selectable(false),
        );
        for (index, byte) in slice.iter().enumerate() {
            let offset = start + index;
            let gap = if index + 1 == row_bytes / 2 {
                "  "
            } else {
                " "
            };
            let cell = byte_cell(ui, &format!("{byte:02X}"), is_selected(offset), highlight);
            follow_pointer(ui, &cell, offset, state);
            ui.add(Label::new(RichText::new(gap).monospace()).selectable(false));
        }
        let missing = row_bytes - slice.len();
        if missing > 0 {
            let padding = " ".repeat(missing * 3 + usize::from(slice.len() < row_bytes / 2));
            ui.add(Label::new(RichText::new(padding).monospace()).selectable(false));
        }
        ui.add(Label::new(RichText::new(" ").monospace()).selectable(false));
        for (index, byte) in slice.iter().enumerate() {
            let offset = start + index;
            let cell = byte_cell(
                ui,
                &shown_as_text(*byte).to_string(),
                is_selected(offset),
                highlight,
            );
            follow_pointer(ui, &cell, offset, state);
        }
    });
}

fn byte_cell(ui: &mut Ui, text: &str, selected: bool, highlight: Color32) -> egui::Response {
    let mut text = RichText::new(text).monospace();
    if selected {
        text = text.background_color(highlight);
    }
    ui.add(
        Label::new(text)
            .selectable(false)
            .sense(Sense::click_and_drag()),
    )
}

/// Selects from a click, extends from a Shift-click, and follows a drag across the bytes.
fn follow_pointer(ui: &Ui, cell: &egui::Response, offset: usize, state: &mut HexState) {
    let shift = ui.input(|input| input.modifiers.shift);
    if cell.drag_started() {
        state.dragging = true;
        state.select(offset, shift);
    } else if cell.clicked() {
        state.select(offset, shift);
    } else if state.dragging && cell.contains_pointer() {
        state.select(offset, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_offset_in_hex_or_decimal() {
        for (text, offset) in [
            ("0x1F0", Some(0x1f0)),
            ("1f0", Some(0x1f0)),
            ("496", Some(496)),
            (" 16 ", Some(16)),
            ("0xZZ", None),
            ("", None),
        ] {
            assert_eq!(parse_offset(text), offset, "{text:?}");
        }
    }

    #[test]
    fn selects_extends_and_goes_to_an_offset() {
        let mut state = HexState::default();
        state.select(20, false);
        state.select(4, true);
        assert_eq!(state.selected(), Some(4..=20));
        state.select(7, false);
        assert_eq!(state.selected(), Some(7..=7));

        state.goto = "0x20".to_owned();
        state.go_to(100, WIDE_ROW);
        assert_eq!(state.selected(), Some(32..=32));
        assert_eq!(state.scroll_to_row, Some(2));
        state.goto = "0x200".to_owned();
        state.go_to(100, WIDE_ROW);
        assert_eq!(
            state.goto_error.as_deref(),
            Some("Past the last byte, 0x63")
        );
    }
}
