//! Quick open (W21f, `docs/editor-ergonomics.md`): one box, ⌘P, that finds open tabs, files,
//! reports, data sources and projects by a few letters of their names, and after a `>` the
//! menus' commands (⇧⌘P). What the rows are is [`index`]'s; their order is [`rank`]'s; this
//! module draws the box and says what was picked. Opening it is the app's.

mod index;
mod rank;
mod server_search;

use std::time::{Duration, Instant};

use dbrover_core::{CatalogMatches, CatalogNode, CatalogSearch, DataSourceId};

use egui::{
    Align, Align2, Area, Frame, Id, Key, KeyboardShortcut, Label, Layout, Modifiers, Order,
    RichText, ScrollArea, Sense, Shape, TextEdit, Ui, vec2,
};

pub use index::{Entry, Hint, Sources, Target, commands, index};
pub use rank::PickedLately;
pub use server_search::Next;
use server_search::ServerSearch;

/// Where eframe keeps what was picked lately, beside the window's layout.
pub const STORAGE_KEY: &str = "quick_open_picked";

/// Where the box sits: under the window's top strip, and as wide as a long path.
const OFFSET_FROM_TOP: f32 = 48.0;
const WIDTH: f32 = 620.0;
const LIST_HEIGHT: f32 = 380.0;
/// What starts a search of the commands, as in VS Code's command palette.
const COMMANDS_PREFIX: char = '>';

/// What the box searches, from what was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Search {
    /// Tabs, files, reports, data sources and projects.
    Everything,
    /// The menus' commands, after a `>`.
    Commands,
}

/// Which key opened a row: ↵; ⌥↵ for the row's other way (beside, its data, a new console);
/// or ⇧↵ for an object's definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    Primary,
    Alternate,
    Shifted,
}

/// A row the box was asked to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub target: Target,
    pub opening: Opening,
}

#[derive(Debug, Default)]
pub struct QuickOpen {
    open: Option<OpenBox>,
    picked: PickedLately,
    servers: ServerSearch,
}

#[derive(Debug, Default)]
struct OpenBox {
    text: String,
    highlighted: usize,
    /// The highlighted row moved with the keys, so the list scrolls to it once.
    scroll_to_highlighted: bool,
}

/// What the keys of a frame ask of the box besides moving its highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Open(usize, Opening),
    Close,
}

impl OpenBox {
    /// Moves the highlight over `row_count` rows as the keys ask, and returns whether they
    /// also asked to open the highlighted row or to close the box.
    fn answer(&mut self, keys: &[BoxKey], row_count: usize) -> Option<Answer> {
        let last_row = row_count.saturating_sub(1);
        self.highlighted = self.highlighted.min(last_row);
        let mut answer = None;
        for key in keys {
            match key {
                BoxKey::Up => {
                    self.highlighted = self.highlighted.saturating_sub(1);
                    self.scroll_to_highlighted = true;
                }
                BoxKey::Down => {
                    self.highlighted = (self.highlighted + 1).min(last_row);
                    self.scroll_to_highlighted = true;
                }
                BoxKey::Open(opening) => answer = Some(Answer::Open(self.highlighted, *opening)),
                BoxKey::Close => return Some(Answer::Close),
            }
        }
        answer
    }
}

/// The keys the box answers before the text field sees them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxKey {
    Up,
    Down,
    Open(Opening),
    Close,
}

impl QuickOpen {
    pub fn new(picked: PickedLately) -> Self {
        Self {
            picked,
            ..Self::default()
        }
    }

    pub fn picked_lately(&self) -> &PickedLately {
        &self.picked
    }

    /// Opens the box, empty or with the `>` of the commands already typed.
    pub fn open(&mut self, search: Search) {
        let text = match search {
            Search::Everything => String::new(),
            Search::Commands => COMMANDS_PREFIX.to_string(),
        };
        self.open = Some(OpenBox {
            text,
            ..OpenBox::default()
        });
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Follows what is typed for the servers' catalogs: once typing pauses, the searches to
    /// send to the `connected` data sources. Nothing is searched while the box is closed or
    /// lists commands.
    pub fn follow_servers(
        &mut self,
        connected: &[DataSourceId],
        now: Instant,
        pause: Duration,
    ) -> Next {
        let typed = match &self.open {
            Some(open) => match split_text(&open.text) {
                (Search::Everything, text) => text,
                (Search::Commands, _) => "",
            },
            None => "",
        };
        self.servers.follow(typed, connected, now, pause)
    }

    /// Records the answer to a search of a server's catalog, if it was Quick open's.
    pub fn searched(
        &mut self,
        id: DataSourceId,
        search: &CatalogSearch,
        result: &Result<Option<CatalogMatches>, String>,
    ) {
        self.servers.searched(id, search, result);
    }

    /// What the servers found for the text typed.
    pub fn found_on_server(&self) -> Vec<(DataSourceId, &CatalogNode)> {
        self.servers.found()
    }

    pub fn searched_on_server(&self, id: DataSourceId) -> bool {
        self.servers.searched_on_server(id)
    }

    /// Whether the open box has something typed to match, besides a `>`.
    pub fn has_text(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| !split_text(&open.text).1.trim().is_empty())
    }

    /// What the open box is searching, so the caller gathers only those rows; `None` while it
    /// is closed.
    pub fn search(&self) -> Option<Search> {
        let open = self.open.as_ref()?;
        Some(split_text(&open.text).0)
    }

    /// Draws the box over everything, if it is open, listing `entries` as ranked for what is
    /// typed, with `note` under them, and returns the row ↵, ⌥↵, ⇧↵ or a click opened. The box
    /// closes on opening a row, on Esc, and on a click outside it.
    pub fn show(&mut self, ctx: &egui::Context, entries: Vec<Entry>, note: &str) -> Option<Picked> {
        let open = self.open.as_mut()?;
        let (_, query) = split_text(&open.text);
        let rows = rank::rank(entries, query, &self.picked);
        let keyed = match open.answer(&take_keys(ctx), rows.len()) {
            Some(Answer::Close) => {
                self.open = None;
                return None;
            }
            Some(Answer::Open(index, opening)) => Some((index, opening)),
            None => None,
        };

        let area = Area::new(Id::new("quick_open"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, vec2(0.0, OFFSET_FROM_TOP))
            .show(ctx, |ui| {
                Frame::popup(ui.style())
                    .show(ui, |ui| draw(ui, open, &rows, note))
                    .inner
            });
        if area.response.clicked_elsewhere() {
            self.open = None;
            return None;
        }

        let clicked = area.inner.map(|index| (index, Opening::Primary));
        let (index, opening) = clicked.or(keyed)?;
        let entry = rows.get(index)?;
        entry.target.keys().of(opening)?;
        self.picked.record(entry);
        self.open = None;
        Some(Picked {
            target: entry.target.clone(),
            opening,
        })
    }
}

/// The box's text as what it searches and the text to match: `>` and what follows it is a
/// search of the commands.
fn split_text(text: &str) -> (Search, &str) {
    match text.strip_prefix(COMMANDS_PREFIX) {
        Some(rest) => (Search::Commands, rest),
        None => (Search::Everything, text),
    }
}

/// Takes the keys the box answers out of this frame's input, so the text field doesn't move
/// its cursor with the arrows and ↵ doesn't reach anything behind the box. ⌥↵ and ⇧↵ are taken
/// before ↵, which would otherwise match them too.
fn take_keys(ctx: &egui::Context) -> Vec<BoxKey> {
    let answered = [
        (Modifiers::NONE, Key::ArrowUp, BoxKey::Up),
        (Modifiers::NONE, Key::ArrowDown, BoxKey::Down),
        (Modifiers::ALT, Key::Enter, BoxKey::Open(Opening::Alternate)),
        (Modifiers::SHIFT, Key::Enter, BoxKey::Open(Opening::Shifted)),
        (Modifiers::NONE, Key::Enter, BoxKey::Open(Opening::Primary)),
        (Modifiers::NONE, Key::Escape, BoxKey::Close),
    ];
    ctx.input_mut(|input| {
        answered
            .into_iter()
            .filter(|(modifiers, key, _)| input.consume_key(*modifiers, *key))
            .map(|(.., answer)| answer)
            .collect()
    })
}

/// Draws the text field, the rows and the footer. Returns the row clicked.
fn draw(ui: &mut Ui, open: &mut OpenBox, rows: &[Entry], note: &str) -> Option<usize> {
    ui.set_width(WIDTH);
    let field = ui.add(
        TextEdit::singleline(&mut open.text)
            .hint_text("Go to a tab, file or data source; > for commands")
            .desired_width(f32::INFINITY),
    );
    field.request_focus();
    if field.changed() {
        open.highlighted = 0;
    }
    let mut clicked = None;
    ScrollArea::vertical()
        .max_height(LIST_HEIGHT)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if rows.is_empty() {
                ui.weak("Nothing matches.");
            }
            for (index, entry) in rows.iter().enumerate() {
                let highlighted = index == open.highlighted;
                let response = row(ui, index, entry, highlighted);
                if highlighted && open.scroll_to_highlighted {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    clicked = Some(index);
                }
            }
        });
    open.scroll_to_highlighted = false;
    ui.separator();
    footer(ui, rows.get(open.highlighted));
    if !note.is_empty() {
        ui.weak(note);
    }
    clicked
}

fn row(ui: &mut Ui, index: usize, entry: &Entry, highlighted: bool) -> egui::Response {
    let background = ui.painter().add(Shape::Noop);
    let inner = ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.add_sized(
            vec2(80.0, ui.spacing().interact_size.y),
            Label::new(RichText::new(entry.target.kind_label()).weak()).selectable(false),
        );
        ui.add(Label::new(&entry.label).selectable(false).truncate());
        ui.add(
            Label::new(RichText::new(&entry.detail).weak())
                .selectable(false)
                .truncate(),
        );
        if let Some(hint) = entry.hint {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(hint_text(ui, hint)).weak()).selectable(false));
            });
        }
    });
    let rect = inner.response.rect;
    let response = ui.interact(
        rect,
        ui.id().with(("quick_open_row", index)),
        Sense::click(),
    );
    if highlighted || response.hovered() {
        let fill = if highlighted {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.hovered.weak_bg_fill
        };
        ui.painter().set(
            background,
            Shape::rect_filled(rect, ui.visuals().widgets.hovered.corner_radius, fill),
        );
    }
    response
}

fn hint_text(ui: &Ui, hint: Hint) -> String {
    match hint {
        Hint::OpenTab => "open tab".to_owned(),
        Hint::Shortcut(shortcut) => ui.ctx().format_shortcut(&shortcut),
    }
}

/// What ↵, ⌥↵ and ⇧↵ do on the highlighted row.
fn footer(ui: &mut Ui, highlighted: Option<&Entry>) {
    let keys = highlighted.map(|entry| entry.target.keys());
    let openings = [
        (Opening::Primary, Modifiers::NONE),
        (Opening::Alternate, Modifiers::ALT),
        (Opening::Shifted, Modifiers::SHIFT),
    ];
    let mut parts: Vec<String> = openings
        .into_iter()
        .filter_map(|(opening, modifiers)| {
            let what = keys?.of(opening)?;
            let key = ui
                .ctx()
                .format_shortcut(&KeyboardShortcut::new(modifiers, Key::Enter));
            Some(format!("{key} {what}"))
        })
        .collect();
    parts.push("Esc closes".to_owned());
    ui.weak(parts.join("    "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_move_the_highlight_within_the_rows_and_open_or_close() {
        use BoxKey::{Close, Down, Open, Up};
        let cases: [(&[BoxKey], usize, usize, Option<Answer>); 5] = [
            (&[Down, Down, Up], 3, 1, None),
            (&[Down, Down, Down, Down], 3, 2, None),
            (&[Up], 3, 0, None),
            (
                &[Down, Open(Opening::Alternate)],
                3,
                1,
                Some(Answer::Open(1, Opening::Alternate)),
            ),
            (&[Down, Close], 3, 1, Some(Answer::Close)),
        ];
        for (keys, rows, highlighted, answer) in cases {
            let mut open = OpenBox::default();
            assert_eq!(open.answer(keys, rows), answer, "{keys:?}");
            assert_eq!(open.highlighted, highlighted, "{keys:?}");
        }
        let mut open = OpenBox {
            highlighted: 7,
            ..OpenBox::default()
        };
        assert_eq!(open.answer(&[], 2), None);
        assert_eq!(open.highlighted, 1, "a shorter list pulls the highlight up");
    }
}
