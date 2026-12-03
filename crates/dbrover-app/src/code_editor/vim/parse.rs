//! Reading normal and visual mode's keys into commands: `["x][count]command`, where an
//! operator waits for its own `[count]motion`, a text object, or itself again for lines.
//! The keys stay pending until they make a command, or can't.

use super::keys::VimKey;
use super::motion::{Find, Motion, WordSearch};
use super::registers::is_register;
use super::text_object::Object;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parse {
    /// More keys are needed.
    Incomplete,
    /// No command starts with these keys; they are dropped.
    Invalid,
    Done(Parsed),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parsed {
    pub register: Option<char>,
    /// The count before the command times the operator's own, `None` when neither was typed.
    pub count: Option<usize>,
    pub command: Command,
}

impl Parsed {
    pub fn count1(&self) -> usize {
        self.count.unwrap_or(1).max(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Move(Motion),
    Operate {
        operator: Operator,
        target: Target,
    },
    Edit(Edit),
    Insert(Entry),
    /// `v` and `V`, or switching between them, or leaving visual mode by the same key.
    Visual {
        linewise: bool,
    },
    /// `o` in visual mode: the cursor goes to the selection's other end.
    SwapEnds,
    /// `iw`, `ap` and the others in visual mode: the selection grows to the object.
    SelectObject {
        object: Object,
        around: bool,
    },
    Replace,
    Undo,
    Redo,
    Repeat,
    Scroll(Scroll),
    /// `:`, `/` and `?`: the command line opens.
    Line(LineKind),
    /// `Ctrl-W` and a direction: another pane gets the focus.
    Pane(PaneMove),
    /// Esc in normal or visual mode.
    Cancel,
}

/// What the command line is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// `:`, a command such as `:w` or `:s`.
    Command,
    /// `/`, a search forward.
    SearchForward,
    /// `?`, a search back.
    SearchBackward,
}

impl LineKind {
    /// The character the command line starts with.
    pub fn prompt(self) -> char {
        match self {
            Self::Command => ':',
            Self::SearchForward => '/',
            Self::SearchBackward => '?',
        }
    }
}

/// `Ctrl-W` and the key after it: which pane of the main area gets the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMove {
    Left,
    Down,
    Up,
    Right,
    /// `Ctrl-W w`: the next pane, the first after the last.
    Next,
    /// `Ctrl-W W`: the one before.
    Previous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Motion(Motion),
    Object {
        object: Object,
        around: bool,
    },
    /// The operator twice (`dd`, `>>`, `gcc`): whole lines, the count of them.
    Lines,
    /// What visual mode selects.
    Selection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Delete,
    Change,
    Yank,
    ShiftRight,
    ShiftLeft,
    Lower,
    Upper,
    ToggleCase,
    Comment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// `r`: the characters under the cursor become this one.
    ReplaceChar(char),
    /// `~` in normal mode.
    ToggleCase,
    /// `J`, or `gJ` with `spaces` unset.
    Join {
        spaces: bool,
    },
    Put(Put),
    /// `Ctrl-A` and `Ctrl-X`.
    Add {
        subtract: bool,
    },
}

/// `p`, `P`, `gp` and `gP`: which side of the cursor a register's text goes, and where the
/// cursor is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Put {
    pub side: Side,
    pub leave: Leave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `p`: after the cursor, or below its line.
    After,
    /// `P`: at the cursor, or above its line.
    Before,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// On the text put: its last character, or the first line's first non-blank.
    OnText,
    /// `gp` and `gP`: just after it.
    AfterText,
}

impl Put {
    fn from_key(key: char, leave: Leave) -> Self {
        let side = if key == 'P' {
            Side::Before
        } else {
            Side::After
        };
        Self { side, leave }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Before,
    After,
    LineStart,
    LineEnd,
    Below,
    Above,
    /// `gi`: where insert mode was left last.
    LastInsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    CursorCenter,
    CursorTop,
    CursorBottom,
    LinesDown,
    LinesUp,
    HalfPageDown,
    HalfPageUp,
    PageDown,
    PageUp,
}

/// What the keys so far mean in normal mode, or in visual mode when `visual` is set.
pub fn parse(keys: &[VimKey], visual: bool) -> Parse {
    Reader { keys, at: 0 }.read(visual)
}

struct Reader<'a> {
    keys: &'a [VimKey],
    at: usize,
}

/// Reading stops at the first key missing (`Incomplete`) or wrong (`Invalid`).
type Read<T> = Result<T, Parse>;

impl Reader<'_> {
    fn next(&mut self) -> Read<VimKey> {
        let key = self.keys.get(self.at).copied().ok_or(Parse::Incomplete)?;
        self.at += 1;
        Ok(key)
    }

    fn peek(&self) -> Option<VimKey> {
        self.keys.get(self.at).copied()
    }

    fn next_char(&mut self) -> Read<char> {
        match self.next()? {
            VimKey::Char(c) => Ok(c),
            VimKey::Enter => Ok('\n'),
            _ => Err(Parse::Invalid),
        }
    }

    fn read(mut self, visual: bool) -> Parse {
        match self.read_parsed(visual) {
            Ok(parsed) => Parse::Done(parsed),
            Err(parse) => parse,
        }
    }

    fn read_parsed(&mut self, visual: bool) -> Read<Parsed> {
        let mut register = None;
        if self.peek() == Some(VimKey::Char('"')) {
            self.at += 1;
            let name = self.next_char()?;
            if !is_register(name) {
                return Err(Parse::Invalid);
            }
            register = Some(name);
        }
        let count = self.count();
        let command = self.command(visual)?;
        let (command, inner_count) = command;
        let count = match (count, inner_count) {
            (None, None) => None,
            (outer, inner) => Some(outer.unwrap_or(1) * inner.unwrap_or(1)),
        };
        Ok(Parsed {
            register,
            count,
            command,
        })
    }

    /// A count: digits, not starting with `0`, which is a motion by itself.
    fn count(&mut self) -> Option<usize> {
        let mut count: Option<usize> = None;
        while let Some(VimKey::Char(c @ '0'..='9')) = self.peek() {
            if c == '0' && count.is_none() {
                break;
            }
            self.at += 1;
            let digit = c.to_digit(10).map_or(0, |digit| digit as usize);
            count = Some(count.unwrap_or(0).saturating_mul(10).saturating_add(digit));
        }
        count
    }

    /// The command, and the operator's own count when it had one.
    fn command(&mut self, visual: bool) -> Read<(Command, Option<usize>)> {
        let key = self.next()?;
        if let Some(command) = simple(key, visual) {
            return Ok((command, None));
        }
        if let Some(motion) = self.motion(key)? {
            return Ok((Command::Move(motion), None));
        }
        if key == VimKey::Ctrl('w') {
            return self.pane().map(|command| (command, None));
        }
        let key = if key == VimKey::Delete {
            VimKey::Char('x')
        } else {
            key
        };
        let VimKey::Char(c) = key else {
            return Err(Parse::Invalid);
        };
        if visual {
            return self.visual_command(c).map(|command| (command, None));
        }
        if let Some(operator) = operator_key(c) {
            return self.operator(operator, &[key]);
        }
        let shorthand = |operator, target| Ok((Command::Operate { operator, target }, None));
        let edit = |edit| Ok((Command::Edit(edit), None));
        let insert = |entry| Ok((Command::Insert(entry), None));
        match c {
            'x' => shorthand(Operator::Delete, Target::Motion(Motion::Right)),
            'X' => shorthand(Operator::Delete, Target::Motion(Motion::Left)),
            's' => shorthand(Operator::Change, Target::Motion(Motion::Right)),
            'S' => shorthand(Operator::Change, Target::Lines),
            'C' => shorthand(Operator::Change, Target::Motion(Motion::LineEnd)),
            'D' => shorthand(Operator::Delete, Target::Motion(Motion::LineEnd)),
            'Y' => shorthand(Operator::Yank, Target::Lines),
            'r' => edit(Edit::ReplaceChar(self.next_char()?)),
            '~' => edit(Edit::ToggleCase),
            'J' => edit(Edit::Join { spaces: true }),
            'p' | 'P' => edit(Edit::Put(Put::from_key(c, Leave::OnText))),
            'i' => insert(Entry::Before),
            'a' => insert(Entry::After),
            'I' => insert(Entry::LineStart),
            'A' => insert(Entry::LineEnd),
            'o' => insert(Entry::Below),
            'O' => insert(Entry::Above),
            'R' => Ok((Command::Replace, None)),
            'u' => Ok((Command::Undo, None)),
            '.' => Ok((Command::Repeat, None)),
            'g' => self.g_command(),
            'z' => self.z_command(),
            _ => Err(Parse::Invalid),
        }
    }

    fn g_command(&mut self) -> Read<(Command, Option<usize>)> {
        let second = self.next()?;
        let VimKey::Char(c) = second else {
            return Err(Parse::Invalid);
        };
        let edit = |edit| Ok((Command::Edit(edit), None));
        match c {
            'u' | 'U' | '~' | 'c' => {
                let operator = g_operator(c).ok_or(Parse::Invalid)?;
                self.operator(operator, &[VimKey::Char('g'), second])
            }
            'J' => edit(Edit::Join { spaces: false }),
            'p' | 'P' => edit(Edit::Put(Put::from_key(c, Leave::AfterText))),
            'i' => Ok((Command::Insert(Entry::LastInsert), None)),
            _ => Err(Parse::Invalid),
        }
    }

    fn z_command(&mut self) -> Read<(Command, Option<usize>)> {
        let scroll = match self.next()? {
            VimKey::Char('z') => Scroll::CursorCenter,
            VimKey::Char('t') => Scroll::CursorTop,
            VimKey::Char('b') => Scroll::CursorBottom,
            _ => return Err(Parse::Invalid),
        };
        Ok((Command::Scroll(scroll), None))
    }

    /// After an operator's keys: its count and motion, a text object, or the operator again.
    fn operator(&mut self, operator: Operator, keys: &[VimKey]) -> Read<(Command, Option<usize>)> {
        let count = self.count();
        let operate = |target| Command::Operate { operator, target };
        let key = self.next()?;
        if keys.len() == 1 && key == keys[0] {
            return Ok((operate(Target::Lines), count));
        }
        // `gUgU` and `gUU` both mean lines; `gUgg` is the operator and `gg`.
        if keys.len() == 2 && key == keys[0] {
            match self.peek() {
                None => return Err(Parse::Incomplete),
                Some(next) if next == keys[1] => {
                    self.at += 1;
                    return Ok((operate(Target::Lines), count));
                }
                Some(_) => {}
            }
        }
        if keys.len() == 2 && key == keys[1] {
            return Ok((operate(Target::Lines), count));
        }
        if let VimKey::Char(c @ ('i' | 'a')) = key {
            let object = Object::from_key(self.next_char()?).ok_or(Parse::Invalid)?;
            return Ok((
                operate(Target::Object {
                    object,
                    around: c == 'a',
                }),
                count,
            ));
        }
        let motion = self.motion(key)?.ok_or(Parse::Invalid)?;
        Ok((operate(Target::Motion(motion)), count))
    }

    fn visual_command(&mut self, c: char) -> Read<Command> {
        let operate = |operator| {
            Ok(Command::Operate {
                operator,
                target: Target::Selection,
            })
        };
        let edit = |edit| Ok(Command::Edit(edit));
        match c {
            'd' | 'x' | 'X' | 'D' => operate(Operator::Delete),
            'c' | 's' | 'C' | 'S' | 'R' => operate(Operator::Change),
            'y' | 'Y' => operate(Operator::Yank),
            '>' => operate(Operator::ShiftRight),
            '<' => operate(Operator::ShiftLeft),
            'u' => operate(Operator::Lower),
            'U' => operate(Operator::Upper),
            '~' => operate(Operator::ToggleCase),
            'J' => edit(Edit::Join { spaces: true }),
            'p' | 'P' => edit(Edit::Put(Put::from_key(c, Leave::OnText))),
            'r' => edit(Edit::ReplaceChar(self.next_char()?)),
            'o' => Ok(Command::SwapEnds),
            'i' | 'a' => {
                let object = Object::from_key(self.next_char()?).ok_or(Parse::Invalid)?;
                Ok(Command::SelectObject {
                    object,
                    around: c == 'a',
                })
            }
            'g' => match self.next_char()? {
                'u' => operate(Operator::Lower),
                'U' => operate(Operator::Upper),
                '~' => operate(Operator::ToggleCase),
                'c' => operate(Operator::Comment),
                'J' => edit(Edit::Join { spaces: false }),
                _ => Err(Parse::Invalid),
            },
            _ => Err(Parse::Invalid),
        }
    }

    /// The motion `key` starts, reading what follows it (`f` and its character, `gg`); `None`
    /// when `key` starts no motion.
    fn motion(&mut self, key: VimKey) -> Read<Option<Motion>> {
        let motion = match key {
            VimKey::Left | VimKey::Backspace | VimKey::Char('h') => Motion::Left,
            VimKey::Right | VimKey::Char('l' | ' ') => Motion::Right,
            VimKey::Up | VimKey::Char('k') | VimKey::Ctrl('p') => Motion::Up,
            VimKey::Down | VimKey::Char('j') | VimKey::Ctrl('n') => Motion::Down,
            VimKey::Enter | VimKey::Char('+') => Motion::NextLineStart,
            VimKey::Char('-') => Motion::PreviousLineStart,
            VimKey::Home | VimKey::Char('0') => Motion::LineStart,
            VimKey::End | VimKey::Char('$') => Motion::LineEnd,
            VimKey::Char(c) => match c {
                'w' => Motion::WordForward { big: false },
                'W' => Motion::WordForward { big: true },
                'b' => Motion::WordBackward { big: false },
                'B' => Motion::WordBackward { big: true },
                'e' => Motion::WordEnd { big: false },
                'E' => Motion::WordEnd { big: true },
                '^' => Motion::FirstNonBlank,
                'G' => Motion::LastLine,
                'f' | 'F' | 't' | 'T' => Motion::Find(Find {
                    forward: c.is_ascii_lowercase(),
                    till: c.eq_ignore_ascii_case(&'t'),
                    target: self.next_char()?,
                }),
                ';' => Motion::RepeatFind { reverse: false },
                ',' => Motion::RepeatFind { reverse: true },
                '%' => Motion::MatchingBracket,
                '}' => Motion::ParagraphForward,
                '{' => Motion::ParagraphBackward,
                ')' => Motion::StatementForward,
                '(' => Motion::StatementBackward,
                'n' => Motion::SearchNext { reverse: false },
                'N' => Motion::SearchNext { reverse: true },
                '*' | '#' => Motion::SearchWord(WordSearch {
                    backward: c == '#',
                    whole: true,
                }),
                'H' => Motion::ScreenTop,
                'M' => Motion::ScreenMiddle,
                'L' => Motion::ScreenBottom,
                'g' => return self.g_motion(),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(motion))
    }

    /// `gg`, `ge`, `gE` and `g_`; for other `g` keys the key after the `g` stays unread.
    fn g_motion(&mut self) -> Read<Option<Motion>> {
        let motion = match self.peek() {
            None => return Err(Parse::Incomplete),
            Some(VimKey::Char('g')) => Motion::FirstLine,
            Some(VimKey::Char('e')) => Motion::WordEndBackward { big: false },
            Some(VimKey::Char('E')) => Motion::WordEndBackward { big: true },
            Some(VimKey::Char('_')) => Motion::LastNonBlank,
            Some(VimKey::Char(c @ ('*' | '#'))) => Motion::SearchWord(WordSearch {
                backward: c == '#',
                whole: false,
            }),
            Some(_) => return Ok(None),
        };
        self.at += 1;
        Ok(Some(motion))
    }
}

impl Reader<'_> {
    /// The key after `Ctrl-W`.
    fn pane(&mut self) -> Read<Command> {
        let pane = match self.next()? {
            VimKey::Char('h') | VimKey::Left | VimKey::Ctrl('h') => PaneMove::Left,
            VimKey::Char('j') | VimKey::Down | VimKey::Ctrl('j') => PaneMove::Down,
            VimKey::Char('k') | VimKey::Up | VimKey::Ctrl('k') => PaneMove::Up,
            VimKey::Char('l') | VimKey::Right | VimKey::Ctrl('l') => PaneMove::Right,
            VimKey::Char('w') | VimKey::Ctrl('w') => PaneMove::Next,
            VimKey::Char('W') => PaneMove::Previous,
            _ => return Err(Parse::Invalid),
        };
        Ok(Command::Pane(pane))
    }
}

/// Commands of one key that need nothing after them.
fn simple(key: VimKey, visual: bool) -> Option<Command> {
    let command = match key {
        VimKey::Esc => Command::Cancel,
        VimKey::Char(':') => Command::Line(LineKind::Command),
        VimKey::Char('/') => Command::Line(LineKind::SearchForward),
        VimKey::Char('?') => Command::Line(LineKind::SearchBackward),
        VimKey::Ctrl('r') => Command::Redo,
        VimKey::Ctrl('a') if !visual => Command::Edit(Edit::Add { subtract: false }),
        VimKey::Ctrl('x') if !visual => Command::Edit(Edit::Add { subtract: true }),
        VimKey::Ctrl('e') => Command::Scroll(Scroll::LinesDown),
        VimKey::Ctrl('y') => Command::Scroll(Scroll::LinesUp),
        VimKey::Ctrl('d') => Command::Scroll(Scroll::HalfPageDown),
        VimKey::Ctrl('u') => Command::Scroll(Scroll::HalfPageUp),
        VimKey::Ctrl('f') => Command::Scroll(Scroll::PageDown),
        VimKey::Ctrl('b') => Command::Scroll(Scroll::PageUp),
        VimKey::Char('v') => Command::Visual { linewise: false },
        VimKey::Char('V') => Command::Visual { linewise: true },
        _ => return None,
    };
    Some(command)
}

fn operator_key(c: char) -> Option<Operator> {
    let operator = match c {
        'd' => Operator::Delete,
        'c' => Operator::Change,
        'y' => Operator::Yank,
        '>' => Operator::ShiftRight,
        '<' => Operator::ShiftLeft,
        _ => return None,
    };
    Some(operator)
}

fn g_operator(c: char) -> Option<Operator> {
    let operator = match c {
        'u' => Operator::Lower,
        'U' => Operator::Upper,
        '~' => Operator::ToggleCase,
        'c' => Operator::Comment,
        _ => return None,
    };
    Some(operator)
}

#[cfg(test)]
mod tests {
    use super::super::keys::parse_keys;
    use super::*;

    fn parsed(keys: &str) -> Parse {
        parse(&parse_keys(keys), false)
    }

    fn done(register: Option<char>, count: Option<usize>, command: Command) -> Parse {
        Parse::Done(Parsed {
            register,
            count,
            command,
        })
    }

    fn operate(operator: Operator, target: Target) -> Command {
        Command::Operate { operator, target }
    }

    #[test]
    fn reads_counts_registers_operators_and_motions() {
        let word = Motion::WordForward { big: false };
        let cases = [
            ("", Parse::Incomplete),
            ("2", Parse::Incomplete),
            ("\"", Parse::Incomplete),
            ("\"a2d", Parse::Incomplete),
            ("gU", Parse::Incomplete),
            ("f", Parse::Incomplete),
            ("Q", Parse::Invalid),
            ("d<Esc>", Parse::Invalid),
            ("\"%p", Parse::Invalid),
            ("0", done(None, None, Command::Move(Motion::LineStart))),
            ("10j", done(None, Some(10), Command::Move(Motion::Down))),
            (
                "2d3w",
                done(
                    None,
                    Some(6),
                    operate(Operator::Delete, Target::Motion(word)),
                ),
            ),
            (
                "\"Ayy",
                done(Some('A'), None, operate(Operator::Yank, Target::Lines)),
            ),
            (
                "3dd",
                done(None, Some(3), operate(Operator::Delete, Target::Lines)),
            ),
            (
                "gUU",
                done(None, None, operate(Operator::Upper, Target::Lines)),
            ),
            (
                "gUgU",
                done(None, None, operate(Operator::Upper, Target::Lines)),
            ),
            ("gUg", Parse::Incomplete),
            (
                "gUgg",
                done(
                    None,
                    None,
                    operate(Operator::Upper, Target::Motion(Motion::FirstLine)),
                ),
            ),
            (
                "gcc",
                done(None, None, operate(Operator::Comment, Target::Lines)),
            ),
            (
                "dgg",
                done(
                    None,
                    None,
                    operate(Operator::Delete, Target::Motion(Motion::FirstLine)),
                ),
            ),
            (
                "ci(",
                done(
                    None,
                    None,
                    operate(
                        Operator::Change,
                        Target::Object {
                            object: Object::Bracket {
                                open: '(',
                                close: ')',
                            },
                            around: false,
                        },
                    ),
                ),
            ),
            (
                "dt,",
                done(
                    None,
                    None,
                    operate(
                        Operator::Delete,
                        Target::Motion(Motion::Find(Find {
                            forward: true,
                            till: true,
                            target: ',',
                        })),
                    ),
                ),
            ),
            (
                "D",
                done(
                    None,
                    None,
                    operate(Operator::Delete, Target::Motion(Motion::LineEnd)),
                ),
            ),
            ("gi", done(None, None, Command::Insert(Entry::LastInsert))),
            (
                "ge",
                done(
                    None,
                    None,
                    Command::Move(Motion::WordEndBackward { big: false }),
                ),
            ),
            (
                "ra",
                done(None, None, Command::Edit(Edit::ReplaceChar('a'))),
            ),
            ("zt", done(None, None, Command::Scroll(Scroll::CursorTop))),
            ("<C-r>", done(None, None, Command::Redo)),
        ];
        for (keys, expected) in cases {
            assert_eq!(parsed(keys), expected, "{keys}");
        }
    }

    #[test]
    fn visual_mode_operators_take_the_selection() {
        let selection = |operator| done(None, None, operate(operator, Target::Selection));
        assert_eq!(parse(&parse_keys("d"), true), selection(Operator::Delete));
        assert_eq!(parse(&parse_keys("gc"), true), selection(Operator::Comment));
        assert_eq!(
            parse(&parse_keys("o"), true),
            done(None, None, Command::SwapEnds)
        );
        assert_eq!(
            parse(&parse_keys("2w"), true),
            done(
                None,
                Some(2),
                Command::Move(Motion::WordForward { big: false })
            )
        );
    }
}
