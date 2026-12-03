//! Vim's registers: the unnamed one, `0` for the last yank, `1` to `9` for deletes of whole
//! lines (shifted down at each), `-` for smaller deletes, `a` to `z` (`A` to `Z` append), `_`
//! that keeps nothing, and `+` and `*`, which are the system clipboard the host reads and
//! writes.

use std::collections::HashMap;

/// Text a register holds, and whether it is whole lines (then it ends with a line break).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Yanked {
    pub text: String,
    pub linewise: bool,
}

impl Yanked {
    /// Text from the clipboard: whole lines when it ends with a line break, as Vim takes text
    /// other programs put there.
    fn from_clipboard(text: String) -> Self {
        Self {
            linewise: text.ends_with('\n'),
            text,
        }
    }
}

const UNNAMED: char = '"';
const LAST_YANK: char = '0';
const SMALL_DELETE: char = '-';
const BLACK_HOLE: char = '_';

/// Whether `name` is a register `"x` may name.
pub fn is_register(name: char) -> bool {
    name.is_ascii_alphanumeric() || matches!(name, UNNAMED | SMALL_DELETE | BLACK_HOLE | '+' | '*')
}

fn is_clipboard(name: char) -> bool {
    matches!(name, '+' | '*')
}

/// Every editor's registers: Vim shares them between its buffers, so a yank in one console
/// puts in another.
#[derive(Debug, Clone, Default)]
pub struct Registers {
    held: HashMap<char, Yanked>,
    /// The unnamed register is the clipboard, as with Vim's `clipboard=unnamedplus`.
    system_clipboard: bool,
}

/// Whether a delete goes to the numbered registers: whole lines or more than one line, and
/// the motions Vim always counts as big (`%`, `(`, `)`, `{`, `}`, `n`, `N`, `/`, `?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteSize {
    Small,
    Big,
}

impl Registers {
    pub fn set_system_clipboard(&mut self, system_clipboard: bool) {
        self.system_clipboard = system_clipboard;
    }

    /// What `name` (or the unnamed register) holds; `read_clipboard` reads the system
    /// clipboard, for `+` and `*`.
    pub fn get(
        &self,
        name: Option<char>,
        read_clipboard: impl FnOnce() -> Option<String>,
    ) -> Option<Yanked> {
        let name = self.resolve(name);
        if is_clipboard(name) {
            return read_clipboard().map(Yanked::from_clipboard);
        }
        self.held.get(&name.to_ascii_lowercase()).cloned()
    }

    /// Keeps a yank; returns the text for the clipboard when it goes there.
    pub fn yank(&mut self, name: Option<char>, yanked: Yanked) -> Option<String> {
        let name = self.resolve(name);
        match name {
            BLACK_HOLE => None,
            UNNAMED => {
                self.held.insert(LAST_YANK, yanked.clone());
                self.set_unnamed(yanked);
                None
            }
            _ => self.store(name, yanked),
        }
    }

    /// Keeps deleted text; returns the text for the clipboard when it goes there.
    pub fn delete(
        &mut self,
        name: Option<char>,
        yanked: Yanked,
        size: DeleteSize,
    ) -> Option<String> {
        let name = self.resolve(name);
        if name == BLACK_HOLE {
            return None;
        }
        let big = size == DeleteSize::Big || yanked.linewise || yanked.text.contains('\n');
        if big {
            for number in (1..9u8).rev() {
                let from = char::from(b'0' + number);
                let to = char::from(b'0' + number + 1);
                if let Some(held) = self.held.remove(&from) {
                    self.held.insert(to, held);
                }
            }
            self.held.insert('1', yanked.clone());
        }
        if name != UNNAMED {
            return self.store(name, yanked);
        }
        if !big {
            self.held.insert(SMALL_DELETE, yanked.clone());
        }
        self.set_unnamed(yanked);
        None
    }

    /// A named or clipboard register, which the unnamed one then points at.
    fn store(&mut self, name: char, yanked: Yanked) -> Option<String> {
        if is_clipboard(name) {
            let text = yanked.text.clone();
            self.set_unnamed(yanked);
            return Some(text);
        }
        let key = name.to_ascii_lowercase();
        let stored = match self.held.get(&key) {
            Some(held) if name.is_ascii_uppercase() => append(held, &yanked),
            _ => yanked,
        };
        self.held.insert(key, stored.clone());
        self.set_unnamed(stored);
        None
    }

    fn set_unnamed(&mut self, yanked: Yanked) {
        self.held.insert(UNNAMED, yanked);
    }

    fn resolve(&self, name: Option<char>) -> char {
        match name {
            None | Some(UNNAMED) if self.system_clipboard => '+',
            None => UNNAMED,
            Some(name) => name,
        }
    }
}

/// Appending to a register: lines appended to lines stay lines, and text appended to lines
/// or lines to text become lines, as in Vim.
fn append(held: &Yanked, more: &Yanked) -> Yanked {
    if !held.linewise && !more.linewise {
        return Yanked {
            text: format!("{}{}", held.text, more.text),
            linewise: false,
        };
    }
    let mut text = held.text.clone();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&more.text);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Yanked {
        text,
        linewise: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Yanked {
        Yanked {
            text: text.to_owned(),
            linewise: false,
        }
    }

    fn lines(text: &str) -> Yanked {
        Yanked {
            text: text.to_owned(),
            linewise: true,
        }
    }

    #[test]
    fn yanks_and_deletes_go_where_vim_puts_them() {
        let mut registers = Registers::default();
        registers.yank(None, chars("word"));
        registers.delete(None, lines("one\n"), DeleteSize::Small);
        registers.delete(None, lines("two\n"), DeleteSize::Small);
        registers.delete(None, chars("x"), DeleteSize::Small);
        registers.delete(None, chars("("), DeleteSize::Big);
        let get = |name| registers.get(Some(name), || None).map(|yanked| yanked.text);
        assert_eq!(get('0').as_deref(), Some("word"));
        assert_eq!(get('1').as_deref(), Some("("));
        assert_eq!(get('2').as_deref(), Some("two\n"));
        assert_eq!(get('3').as_deref(), Some("one\n"));
        assert_eq!(get('-').as_deref(), Some("x"));
        assert_eq!(get('"').as_deref(), Some("("));
    }

    #[test]
    fn named_registers_append_and_the_black_hole_keeps_nothing() {
        let mut registers = Registers::default();
        registers.yank(Some('a'), chars("ab"));
        registers.yank(Some('A'), chars("cd"));
        assert_eq!(registers.get(Some('a'), || None), Some(chars("abcd")));
        registers.yank(Some('A'), lines("ef\n"));
        assert_eq!(registers.get(Some('a'), || None), Some(lines("abcd\nef\n")));
        registers.delete(Some('_'), chars("gone"), DeleteSize::Small);
        assert_eq!(registers.get(None, || None), Some(lines("abcd\nef\n")));
    }

    #[test]
    fn the_clipboard_registers_are_the_hosts() {
        let mut registers = Registers::default();
        assert_eq!(
            registers.yank(Some('+'), chars("out")),
            Some("out".to_owned())
        );
        assert_eq!(
            registers.get(Some('*'), || Some("in\n".to_owned())),
            Some(lines("in\n"))
        );
        assert_eq!(registers.yank(None, chars("kept")), None);

        let mut shared = Registers::default();
        shared.set_system_clipboard(true);
        assert_eq!(shared.yank(None, chars("out")), Some("out".to_owned()));
        assert_eq!(
            shared.get(None, || Some("in".to_owned())),
            Some(chars("in"))
        );
    }
}
