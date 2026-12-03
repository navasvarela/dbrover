//! Which of egui's input events the Vim mode takes from the editor, and the keys each is.
//! While Vim mode is on the machine does all the typing, so the editor's `TextEdit` gets no
//! key or text event it would act on: only ⌘ shortcuts it has no Vim meaning for, such as ⌘A,
//! reach it.

use egui::{Event, ImeEvent, Key, Modifiers};

use super::vim::{Mode, VimKey};

/// The Vim keys `event` is, or `None` when the editor's `TextEdit` keeps it. An empty list
/// takes the event without a key, so that egui doesn't act on it (⇧→ selecting, say).
pub fn keys_for(event: &Event, mode: Mode) -> Option<Vec<VimKey>> {
    match event {
        Event::Text(text) => Some(typed(text)),
        Event::Ime(ImeEvent::Commit(text)) if is_typing(mode) => Some(typed(text)),
        Event::Ime(_) => Some(Vec::new()),
        Event::Paste(text) => Some(paste(text, mode)),
        Event::Copy => Some(clipboard_operator('y', mode)),
        Event::Cut => Some(clipboard_operator('d', mode)),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => key_keys(*key, *modifiers, mode),
        _ => None,
    }
}

/// Insert and replace mode type into the text, and the command line into itself.
fn is_typing(mode: Mode) -> bool {
    matches!(mode, Mode::Insert | Mode::Replace | Mode::CommandLine)
}

fn is_visual(mode: Mode) -> bool {
    matches!(mode, Mode::Visual | Mode::VisualLine)
}

fn typed(text: &str) -> Vec<VimKey> {
    text.chars()
        .map(|c| {
            if c == '\n' {
                VimKey::Enter
            } else {
                VimKey::Char(c)
            }
        })
        .collect()
}

fn keys(written: &str) -> Vec<VimKey> {
    written.chars().map(VimKey::Char).collect()
}

/// ⌘V types the clipboard's text while typing, and puts it as `"+P` does elsewhere; over a
/// visual selection, as `"+p`, in its place.
fn paste(text: &str, mode: Mode) -> Vec<VimKey> {
    if is_typing(mode) {
        return typed(text);
    }
    keys(if is_visual(mode) { "\"+p" } else { "\"+P" })
}

/// ⌘C and ⌘X yank or delete the visual selection into the clipboard; elsewhere they do
/// nothing, as egui's selection is then empty.
fn clipboard_operator(operator: char, mode: Mode) -> Vec<VimKey> {
    if !is_visual(mode) {
        return Vec::new();
    }
    keys(&format!("\"+{operator}"))
}

/// Undo and redo are `u` and `Ctrl-R` after leaving insert or visual mode, which Esc does.
const UNDO: [VimKey; 2] = [VimKey::Esc, VimKey::Char('u')];
const REDO: [VimKey; 2] = [VimKey::Esc, VimKey::Ctrl('r')];

fn key_keys(key: Key, modifiers: Modifiers, mode: Mode) -> Option<Vec<VimKey>> {
    if (modifiers.command || modifiers.mac_cmd) && key == Key::Z {
        return Some(if modifiers.shift { REDO } else { UNDO }.to_vec());
    }
    if modifiers.mac_cmd {
        // ⌘Y redoes in Mac apps; any other ⌘ key is the editor's or the app's.
        return (key == Key::Y).then(|| REDO.to_vec());
    }
    if modifiers.ctrl {
        return Some(control(key).into_iter().collect());
    }
    Some(plain(key, mode).into_iter().collect())
}

/// Ctrl with a letter is Vim's `Ctrl-` key; `Ctrl-[` is Esc, as in a terminal.
fn control(key: Key) -> Option<VimKey> {
    if key == Key::OpenBracket {
        return Some(VimKey::Esc);
    }
    let name = key.name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), None) if letter.is_ascii_alphabetic() => {
            Some(VimKey::Ctrl(letter.to_ascii_lowercase()))
        }
        _ => None,
    }
}

/// A key without Ctrl or ⌘. Letters and other characters come as text events instead, so
/// their key events give nothing.
fn plain(key: Key, mode: Mode) -> Option<VimKey> {
    let typing = is_typing(mode);
    let vim_key = match key {
        Key::Escape => VimKey::Esc,
        Key::Enter => VimKey::Enter,
        Key::Backspace => VimKey::Backspace,
        Key::Delete => VimKey::Delete,
        Key::ArrowLeft => VimKey::Left,
        Key::ArrowRight => VimKey::Right,
        Key::ArrowUp => VimKey::Up,
        Key::ArrowDown => VimKey::Down,
        Key::Home => VimKey::Home,
        Key::End => VimKey::End,
        Key::Tab if typing => VimKey::Char('\t'),
        Key::PageUp if !typing => VimKey::Ctrl('b'),
        Key::PageDown if !typing => VimKey::Ctrl('f'),
        _ => return None,
    };
    Some(vim_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn takes_every_key_but_the_editors_own_shortcuts() {
        let cases = [
            (Event::Text("dw".to_owned()), Mode::Normal, Some(keys("dw"))),
            (
                press(Key::Escape, Modifiers::NONE),
                Mode::Insert,
                Some(vec![VimKey::Esc]),
            ),
            (
                press(Key::R, Modifiers::CTRL),
                Mode::Normal,
                Some(vec![VimKey::Ctrl('r')]),
            ),
            (
                press(Key::OpenBracket, Modifiers::CTRL),
                Mode::Insert,
                Some(vec![VimKey::Esc]),
            ),
            // The text event carries the letter.
            (
                press(Key::J, Modifiers::NONE),
                Mode::Normal,
                Some(Vec::new()),
            ),
            // ⇧→ would select in egui.
            (
                press(Key::ArrowRight, Modifiers::SHIFT),
                Mode::Normal,
                Some(vec![VimKey::Right]),
            ),
            (press(Key::A, Modifiers::MAC_CMD), Mode::Normal, None),
            (
                press(Key::Z, Modifiers::MAC_CMD),
                Mode::Insert,
                Some(UNDO.to_vec()),
            ),
            (
                press(Key::Z, Modifiers::MAC_CMD | Modifiers::SHIFT),
                Mode::Normal,
                Some(REDO.to_vec()),
            ),
            (
                press(Key::Tab, Modifiers::NONE),
                Mode::Insert,
                Some(vec![VimKey::Char('\t')]),
            ),
            (
                press(Key::Tab, Modifiers::NONE),
                Mode::Normal,
                Some(Vec::new()),
            ),
            (
                Event::Paste("a\nb".to_owned()),
                Mode::Insert,
                Some(vec![VimKey::Char('a'), VimKey::Enter, VimKey::Char('b')]),
            ),
            (
                Event::Paste("x".to_owned()),
                Mode::Normal,
                Some(keys("\"+P")),
            ),
            (
                Event::Paste("a b".to_owned()),
                Mode::CommandLine,
                Some(keys("a b")),
            ),
            (
                press(Key::Tab, Modifiers::NONE),
                Mode::CommandLine,
                Some(keys("\t")),
            ),
            (Event::Copy, Mode::Visual, Some(keys("\"+y"))),
            (Event::Cut, Mode::VisualLine, Some(keys("\"+d"))),
            (Event::Copy, Mode::Normal, Some(Vec::new())),
            (Event::PointerGone, Mode::Normal, None),
        ];
        for (event, mode, expected) in cases {
            assert_eq!(keys_for(&event, mode), expected, "{event:?} in {mode:?}");
        }
    }
}
