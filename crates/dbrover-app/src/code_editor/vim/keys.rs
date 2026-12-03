//! The keys Vim reads: the characters typed, and by name only Esc, Enter, Backspace, the
//! arrows, Home, End and Ctrl with a letter.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VimKey {
    Char(char),
    Esc,
    Enter,
    Backspace,
    /// The Delete key, which deletes forward: `x` outside insert mode.
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    /// Ctrl with a letter, the letter in lower case.
    Ctrl(char),
}

/// Reads keys written as Vim's manual writes them: `d2w`, `ciwfoo<Esc>`, `<C-r>`, for the
/// tests' cases.
#[cfg(test)]
pub fn parse_keys(written: &str) -> Vec<VimKey> {
    let mut keys = Vec::new();
    let mut rest = written;
    while let Some(first) = rest.chars().next() {
        if first == '<'
            && let Some(end) = rest.find('>')
            && let Some(key) = named(&rest[1..end])
        {
            keys.push(key);
            rest = &rest[end + 1..];
            continue;
        }
        keys.push(VimKey::Char(first));
        rest = &rest[first.len_utf8()..];
    }
    keys
}

#[cfg(test)]
fn named(name: &str) -> Option<VimKey> {
    let lower = name.to_ascii_lowercase();
    let key = match lower.as_str() {
        "esc" => VimKey::Esc,
        "cr" | "enter" => VimKey::Enter,
        "bs" => VimKey::Backspace,
        "del" => VimKey::Delete,
        "left" => VimKey::Left,
        "right" => VimKey::Right,
        "up" => VimKey::Up,
        "down" => VimKey::Down,
        "home" => VimKey::Home,
        "end" => VimKey::End,
        "lt" => VimKey::Char('<'),
        _ => {
            let letter = lower.strip_prefix("c-")?;
            let mut chars = letter.chars();
            let (Some(letter), None) = (chars.next(), chars.next()) else {
                return None;
            };
            VimKey::Ctrl(letter)
        }
    };
    Some(key)
}

/// Writes keys back as Vim's manual does, for the mode line's pending keys and for running
/// the tests' cases through Vim itself.
impl fmt::Display for VimKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char('<') => f.write_str("<lt>"),
            Self::Char(c) => write!(f, "{c}"),
            Self::Esc => f.write_str("<Esc>"),
            Self::Enter => f.write_str("<CR>"),
            Self::Backspace => f.write_str("<BS>"),
            Self::Delete => f.write_str("<Del>"),
            Self::Left => f.write_str("<Left>"),
            Self::Right => f.write_str("<Right>"),
            Self::Up => f.write_str("<Up>"),
            Self::Down => f.write_str("<Down>"),
            Self::Home => f.write_str("<Home>"),
            Self::End => f.write_str("<End>"),
            Self::Ctrl(c) => write!(f, "<C-{c}>"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_vims_notation() {
        let keys = parse_keys("ci(x<Esc><C-r><lt>a<Bogus>");
        assert_eq!(
            keys,
            [
                VimKey::Char('c'),
                VimKey::Char('i'),
                VimKey::Char('('),
                VimKey::Char('x'),
                VimKey::Esc,
                VimKey::Ctrl('r'),
                VimKey::Char('<'),
                VimKey::Char('a'),
                VimKey::Char('<'),
                VimKey::Char('B'),
                VimKey::Char('o'),
                VimKey::Char('g'),
                VimKey::Char('u'),
                VimKey::Char('s'),
                VimKey::Char('>'),
            ]
        );
        let written: String = parse_keys("d2w<Esc><C-a><lt>")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(written, "d2w<Esc><C-a><lt>");
    }
}
