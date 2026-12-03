//! The machine's keys, case by case. Each case is the text before with `|` where the cursor
//! is, the keys in Vim's notation, and the text after. When `DBROVER_TEST_VIM` names a Vim
//! (`vim`, or a path to one), every case Vim can run is run through it too, and must leave
//! the same text and cursor: the cases are then a check of this module against Vim itself,
//! not against what its author believed Vim does.

use std::ops::Range;
use std::path::Path;
use std::process::Command;

use super::keys::parse_keys;
use super::*;

const CURSOR: char = '|';
const VIM_ENV: &str = "DBROVER_TEST_VIM";

struct Case {
    before: &'static str,
    keys: &'static str,
    after: &'static str,
    /// Vim can run this case: unset for what DbRover does its own way (statements, `gc`, the
    /// screen) or what Vim can't be fed headless.
    in_vim: bool,
}

const fn vim(before: &'static str, keys: &'static str, after: &'static str) -> Case {
    Case {
        before,
        keys,
        after,
        in_vim: true,
    }
}

const fn ours(before: &'static str, keys: &'static str, after: &'static str) -> Case {
    Case {
        before,
        keys,
        after,
        in_vim: false,
    }
}

const MOTIONS: &[Case] = &[
    vim("|one two", "w", "one |two"),
    vim("|one two", "3l", "one| two"),
    vim("one |two", "0", "|one two"),
    vim("  |one", "^", "  |one"),
    vim("|one two", "$", "one tw|o"),
    vim("|one.two three", "w", "one|.two three"),
    vim("|one.two three", "W", "one.two |three"),
    vim("one two |three", "b", "one |two three"),
    vim("one two |three", "2b", "|one two three"),
    vim("|one two", "e", "on|e two"),
    vim("one two |three", "ge", "one tw|o three"),
    vim("|a\n\nb", "w", "a\n|\nb"),
    vim("|a\n\nb", "2w", "a\n\n|b"),
    vim("|abc\nd\nefgh", "$jj", "abc\nd\nefg|h"),
    vim("ab|cd\n\nefgh", "jj", "abcd\n\nef|gh"),
    vim("|a\nb\nc", "G", "a\nb\n|c"),
    vim("a\nb\n|c", "gg", "|a\nb\nc"),
    vim("|a\n  b\nc", "2G", "a\n  |b\nc"),
    vim("|a(b, c)", "%", "a(b, c|)"),
    vim("a(b, c|)", "%", "a|(b, c)"),
    vim("|a, b, c", "f,", "a|, b, c"),
    vim("|a, b, c", "2f,", "a, b|, c"),
    vim("|a, b, c", "t,;", "a, |b, c"),
    vim("a, b, |c", "F,", "a, b|, c"),
    vim("|a, b, c, d", "2f,,", "a|, b, c, d"),
    vim("|a\nb\n\nc", "}", "a\nb\n|\nc"),
    vim("a\nb\n\n|c", "{", "a\nb\n|\nc"),
    vim("|a\n  b", "+", "a\n  |b"),
    vim("a\n  |b", "-", "|a\n  b"),
    ours("|select 1; select 2;", ")", "select 1; |select 2;"),
    ours("select 1; select |2;", "(", "select 1; |select 2;"),
];

const OPERATORS: &[Case] = &[
    vim("|one two", "dw", "|two"),
    vim("one |two", "dw", "one| "),
    vim("|one two\nthree", "d2w", "|\nthree"),
    vim("|one two", "cwx<Esc>", "|x two"),
    vim("|one two", "cWx<Esc>", "|x two"),
    vim("o|ne two", "cex<Esc>", "o|x two"),
    vim("|one two", "de", "| two"),
    vim("one t|wo", "db", "one |wo"),
    vim("|one two", "d$", "|"),
    vim("on|e two", "D", "o|n"),
    vim("on|e two", "Cx<Esc>", "on|x"),
    vim("|a\nb\nc", "dd", "|b\nc"),
    vim("a\nb\n|c", "dd", "a\n|b"),
    vim("|a\nb\nc", "2dd", "|c"),
    vim("|a\nb\nc", "dj", "|c"),
    vim("a\n|b\nc", "dk", "|c"),
    vim("|a\nb", "3dd", "|"),
    vim("a\n  |b\nc", "ccx<Esc>", "a\n|x\nc"),
    vim("|a\nb", "Sx<Esc>", "|x\nb"),
    vim("|abc", "sx<Esc>", "|xbc"),
    vim("|abc", "3x", "|"),
    vim("a|bc", "X", "|bc"),
    vim("|a\nb\n\nc", "d}", "|\nc"),
    vim("x |a\nb\n\nc", "d}", "x| \n\nc"),
    vim("f(|a, b)", "dt)", "f(|)"),
    vim("f(|a, b)", "df,", "f(| b)"),
    vim("f(a, |b)", "dF(", "f|b)"),
    vim("a|bc", "d0", "|bc"),
    vim("|a\nb\nc", "dG", "|"),
    vim("a\n|b\nc", "dgg", "|c"),
    vim("|one\ntwo", "yyjp", "one\ntwo\n|one"),
    vim("|one\ntwo", "yyP", "|one\none\ntwo"),
    vim("|one two", "ywP", "one| one two"),
    vim("one |two", "yb$p", "one twoone| "),
    vim("|one two", "y$", "|one two"),
    vim("a\n|b", "yk", "|a\nb"),
    vim("|a\n    b", ">>", "    |a\n    b"),
    vim("|      a", "<<", "  |a"),
    vim("|a\nb\nc", "2>>", "    |a\n    b\nc"),
    vim("|a\nb\nc", ">j", "    |a\n    b\nc"),
    vim("|one two", "gUw", "|ONE two"),
    vim("|one two", "gUU", "|ONE TWO"),
    vim("|One", "g~~", "|oNE"),
    vim("|ONE two", "guiw", "|one two"),
    vim("|ab", "~", "A|b"),
    vim("|ab", "3~", "A|B"),
    vim("a\n|\nb", "dw", "a\n|b"),
    vim("a\n|\nb", "sx<Esc>", "a\n|x\nb"),
    vim("a\n|\nb", "x", "a\n|\nb"),
    vim("|a  b", "cwx<Esc>", "|x  b"),
    vim("a|  b", "cwx<Esc>", "a|xb"),
    vim("|one two three", "d3iw", "| three"),
    vim("o|ne two", "gUU", "|ONE TWO"),
    vim("o|ne\ntwo", ">>", "    |one\ntwo"),
    vim("a\n|b\nc\n\nd", "yipP", "|a\nb\nc\na\nb\nc\n\nd"),
    vim("|a", "dd", "|"),
    vim("|  a", "ccx<Esc>", "|x"),
    vim("|ab\ncd\nef", "2Cx<Esc>", "|x\nef"),
    ours("|a\nb", "gcj", "|-- a\n-- b"),
    ours("  |-- a", "gcc", "  |a"),
];

const OBJECTS: &[Case] = &[
    vim("one t|wo three", "diw", "one | three"),
    vim("one t|wo three", "daw", "one |three"),
    vim("one two t|hree", "daw", "one tw|o"),
    vim("one t|wo three", "d2aw", "on|e"),
    vim("a.b t|wo", "diW", "a.b| "),
    vim("x = \"a |b\" y", "di\"", "x = \"|\" y"),
    vim("x = \"a |b\" y", "da\"", "x = |y"),
    vim("|x = 'a b'", "ci'z<Esc>", "x = '|z'"),
    vim("f(a, (|b), c)", "di(", "f(a, (|), c)"),
    vim("f(a, (|b), c)", "d2i(", "f(|)"),
    vim("f(a, (|b), c)", "da(", "f(a, |, c)"),
    vim("f(\n    |a\n)", "di(", "f(\n|)"),
    vim("[1, |2]", "ci]x<Esc>", "[|x]"),
    vim("a\n|b\n\nc", "dip", "|\nc"),
    vim("a\n|b\n\nc", "dap", "|c"),
    vim("a\n\n|c\nd", "dap", "|a"),
    ours("select |1; select 2;", "dis", "| select 2;"),
    ours("select |1; select 2;", "das", "|select 2;"),
    ours("select 1;\n\nselect |2;", "das", "select 1|;"),
];

const INSERTS: &[Case] = &[
    vim("|bc", "ia<Esc>", "|abc"),
    vim("|ac", "ab<Esc>", "a|bc"),
    vim("  b|c", "Ia<Esc>", "  |abc"),
    vim("a|b", "Ac<Esc>", "ab|c"),
    vim("|a\nc", "ob<Esc>", "a\n|b\nc"),
    vim("a\n|c", "Ob<Esc>", "a\n|b\nc"),
    vim("|a", "3ix<Esc>", "xx|xa"),
    vim("|a", "2ox<Esc>", "a\nx\n|x"),
    vim("|a", "ib<CR>c<Esc>", "b\n|ca"),
    vim("|", "iabc<BS><Esc>", "a|b"),
    vim("a\n|b", "i<BS><Esc>", "|ab"),
    vim("|", "ione two<C-w><Esc>", "one| "),
    vim("a|bc", "i<Del><Esc>", "|ac"),
    vim("a|bc", "<Del>", "a|c"),
    vim("|", "ione two  <C-w><Esc>", "one| "),
    vim("ab|", "A cd<C-u><Esc>", "a|b"),
    vim("|abcd", "Rxy<Esc>", "x|ycd"),
    vim("|ab", "Rxyz<Esc>", "xy|z"),
    vim("|abc", "Rxy<BS><BS><Esc>", "|abc"),
    vim("|one two", "yiwA <C-r>\"<Esc>", "one two on|e"),
    vim("|ab", "ix<C-o>$y<Esc>", "xab|y"),
    vim("|ab", "ix<Esc>gi<Right>y<Esc>", "xa|yb"),
    vim("|   ", "Ix<Esc>", "   |x"),
    vim("a\n|b", "Ox<Esc>", "a\n|x\nb"),
    vim("a\n|b", "ox<Esc>", "a\nb\n|x"),
    vim("|ab", "a<CR><Esc>", "a\n|b"),
];

const EDITS: &[Case] = &[
    vim("|abc", "rx", "|xbc"),
    vim("|abc", "3rx", "xx|x"),
    vim("|abc", "4rx", "|abc"),
    vim("a|bc", "r<CR>", "a\n|c"),
    vim("|a\n  b", "J", "a| b"),
    vim("|a\nb\nc", "3J", "a b| c"),
    vim("|a\n  b", "gJ", "a|  b"),
    vim("|x 41 y", "<C-a>", "x 4|2 y"),
    vim("|x 41 y", "5<C-x>", "x 3|6 y"),
    vim("x |-1", "2<C-a>", "x |1"),
    vim("|ab", "xp", "b|a"),
    vim("|ab", "x2P", "a|ab"),
    vim("|ab", "xgp", "b|a"),
    vim("|a\nb", "ddgP", "a\n|b"),
    vim("|a\nb", "yjGp", "a\nb\n|a\nb"),
    vim("a\n|b", "yyp", "a\nb\n|b"),
    vim("|ab\ncd", "vjy$p", "ab|ab\nc\ncd"),
    vim("|ab\ncd", "vjyP", "|ab\ncab\ncd"),
    vim("41 |x", "<C-a>", "41 |x"),
    vim("|abc", "x.", "|c"),
    vim("|", "x", "|"),
    vim("|a \nb", "J", "a |b"),
    vim("|a\n)", "J", "a|)"),
];

const VISUAL: &[Case] = &[
    vim("|one two", "vlld", "| two"),
    vim("one |two", "vbd", "|wo"),
    vim("|a\nb\nc", "Vjd", "|c"),
    vim("|one two", "veyP", "on|eone two"),
    vim("|one two", "vlc<Esc>", "|e two"),
    vim("|one two", "veU", "|ONE two"),
    vim("|one two", "lvllohd", "|two"),
    vim("o|ne two", "viwd", "| two"),
    vim("|a\nb\n\nc", "vipd", "|\nc"),
    vim("|a\nb", "Vj>", "    |a\n    b"),
    vim("|abc", "vlrx", "|xxc"),
    vim("|a\nb\nc", "VjJ", "a| b\nc"),
    vim("|one two", "yiwwviwp", "one on|e"),
    vim("|abc", "v<Esc>x", "|bc"),
    vim("|ab\ncd", "v$d", "|cd"),
    vim("(|a)", "di(", "(|)"),
    vim("|(a)", "di(", "(|)"),
    vim("|x = \"a\"", "ci\"y<Esc>", "x = \"|y\""),
    vim("|ab\ncd", "vjy", "|ab\ncd"),
    ours("|a\nb", "Vjgc", "|-- a\n-- b"),
];

const REPEATS_AND_UNDO: &[Case] = &[
    vim("|a b c", "dw.", "|c"),
    vim("|a b c d", "dw2.", "|d"),
    vim("|a b c", "cwx<Esc>w.", "x |x c"),
    vim("|a\nb", "Ax<Esc>j.", "ax\nb|x"),
    vim("|a", "3ix<Esc>.", "xxxx|xxa"),
    vim("|abcdef", "vlldl.", "|d"),
    vim("|a\nb\nc\nd", "Vjdj.", "|c"),
    vim("|one two", "dwu", "|one two"),
    vim("|one two", "dwdwuu", "|one two"),
    vim("|one two", "dwu<C-r>", "|two"),
    vim("|abc", "ix<Esc>u", "|abc"),
    vim("a\n|b", "ddu", "a\n|b"),
    vim("|ab", "x<C-r>", "|b"),
    vim("|a\nb", "ox<Esc>u", "|a\nb"),
    vim("a|b\ncd", "ddu", "|ab\ncd"),
    vim("one t|wo", "dbu", "one |two"),
    vim("o|ne two", "xu", "o|ne two"),
    vim("|a\nb\nc", "Vj>j.", "    a\n        |b\n    c"),
];

const REGISTERS: &[Case] = &[
    vim("|one two", "\"ayiww\"ap", "one ton|ewo"),
    vim("|one two", "\"ayiw\"Ayiw$\"ap", "one twooneon|e"),
    vim("|a\nb", "ddxp", "|b"),
    vim("|one two", "yiwdw\"0P", "on|etwo"),
    vim("|a\nb\nc", "dddd\"2p", "c\n|a"),
    vim("|a b", "dwx\"-p", "|b"),
    vim("|ab", "\"_xp", "|b"),
];

/// The cases' text and cursor: the text without the `|`, and the `|`'s byte offset.
const SEARCHES: &[Case] = &[
    vim("|one two one", "/one<CR>", "one two |one"),
    vim("|a b a b a", "/b<CR>n", "a b a |b a"),
    vim("a b a b |a", "/b<CR>", "a |b a b a"),
    vim("|a b a b a", "?b<CR>", "a b a |b a"),
    vim("a b |a b a", "?b<CR>n", "a b a |b a"),
    vim("|a b a b a", "/b<CR>N", "a b a |b a"),
    vim("|x Order", "/order<CR>", "x |Order"),
    vim("|x order Order", "/Order<CR>", "x order |Order"),
    vim("|x ab", "/a.<CR>", "x |ab"),
    vim("|a b a", "/b<CR>0/<CR>", "a |b a"),
    vim("|one two one", "*", "one two |one"),
    vim("|one oneself one", "*", "one oneself |one"),
    vim("|one oneself one", "g*", "one |oneself one"),
    vim("o|ne two one", "#", "one two |one"),
    vim("one two |one", "#", "|one two one"),
    vim("| one x one", "*", " one x |one"),
    vim("|a b a b a", "*n", "a b a b |a"),
    vim("a b a b |a", "#n", "|a b a b a"),
    vim("|One one", "*", "One |one"),
    vim("|one two one", "/two<CR>0dn", "|two one"),
    vim("|a b c", "v/c<CR>d", "|"),
    vim("|a b\nc b", "/b<CR>jN", "a |b\nc b"),
];

const COMMAND_LINES: &[Case] = &[
    vim("|a\nb\nc", ":3<CR>", "a\nb\n|c"),
    vim("|a\n  b\nc", ":2<CR>", "a\n  |b\nc"),
    vim("a\nb\n|c", ":0<CR>", "|a\nb\nc"),
    vim("|a\nb\nc", ":$<CR>", "a\nb\n|c"),
    vim("|a\nb\nc", ":9<CR>", "|a\nb\nc"),
    vim("|a\nb\nc", ":3<BS>2<CR>", "a\n|b\nc"),
    vim("|a\nb\nc", ":xyz<C-u>3<CR>", "a\nb\n|c"),
    vim("|a\nb\nc", ":3<C-w>2<CR>", "a\n|b\nc"),
    vim("|a a\na a", ":s/a/b/<CR>", "|b a\na a"),
    vim("|a a\na a", ":s/a/b/g<CR>", "|b b\na a"),
    vim("|a a\na a", ":%s/a/b/<CR>", "b a\n|b a"),
    vim("|a\n  a\na", ":1,2s/a/b<CR>", "b\n  |b\na"),
    vim("|a\n a a\na", ":2s/a/b/g<CR>", "a\n |b b\na"),
    vim("  |x a\nx a\nx a", "Vj:s/x/y/<CR>", "  y a\n|y a\nx a"),
    vim("|a A", ":s/A/b/<CR>", "|a b"),
    vim("|a A", ":s/a/b/g<CR>", "|b b"),
    vim("|a A", ":s/A/b/i<CR>", "|b A"),
    vim("|x a a", "/a<CR>:s//b/<CR>", "|x b a"),
    vim("|x a a", ":s#a#b/c#<CR>", "|x b/c a"),
    vim("|a a\na a", ":%s/a/b/g<CR>u", "|a a\na a"),
    ours("|a\nb", ":2<Esc>", "|a\nb"),
    ours("|a b", "/z<CR>", "|a b"),
    ours("|a b", ":s/z/y/<CR>", "|a b"),
];

fn split_cursor(marked: &str) -> (String, usize) {
    let cursor = marked.find(CURSOR).unwrap_or(0);
    (marked.replacen(CURSOR, "", 1), cursor)
}

fn mark_cursor(buffer: &Buffer) -> String {
    let mut marked = buffer.text.clone();
    marked.insert(buffer.cursor.min(marked.len()), CURSOR);
    marked
}

/// Statements end at each `;`, from the first non-blank after the one before: enough of
/// DbRover's own splitting for the tests.
fn statements(text: &str) -> Vec<Range<usize>> {
    let mut statements = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices() {
        if start.is_none() && !c.is_whitespace() {
            start = Some(at);
        }
        if c == ';'
            && let Some(begin) = start.take()
        {
            statements.push(begin..at + 1);
        }
    }
    statements
}

fn run(before: &str, keys: &str) -> (Buffer, Vim) {
    let (text, cursor) = split_cursor(before);
    let mut buffer = Buffer { text, cursor };
    let mut machine = Vim::default();
    let mut registers = Registers::default();
    for key in parse_keys(keys) {
        let statements = statements(&buffer.text);
        let host = Host {
            statements: &statements,
            line_comment: Some("--"),
            first_visible_line: 0,
            visible_lines: 20,
            read_clipboard: None,
        };
        machine.handle(key, &mut buffer, &host, &mut registers);
    }
    (buffer, machine)
}

fn check(cases: &[Case]) {
    let vim = std::env::var(VIM_ENV).ok().filter(|vim| !vim.is_empty());
    let mut failures = Vec::new();
    for case in cases {
        let (buffer, machine) = run(case.before, case.keys);
        let ours = mark_cursor(&buffer);
        if ours != case.after || machine.mode() != Mode::Normal {
            failures.push(format!(
                "{:?} {:?}: expected {:?}, got {:?} in {:?}",
                case.before,
                case.keys,
                case.after,
                ours,
                machine.mode()
            ));
        }
        if let Some(vim) = vim.as_deref().filter(|_| case.in_vim) {
            let theirs = run_in_vim(vim, case.before, case.keys);
            if theirs != case.after {
                failures.push(format!(
                    "{:?} {:?}: Vim leaves {:?}, the case expects {:?}",
                    case.before, case.keys, theirs, case.after
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The text and cursor Vim leaves after the keys, run headless with the editor's settings:
/// four-space indents, Backspace over everything, one space after a join, decimal numbers.
fn run_in_vim(vim: &str, before: &str, keys: &str) -> String {
    let directory = tempfile::tempdir().expect("a temporary directory for Vim's files");
    let (text, cursor) = split_cursor(before);
    let file = directory.path().join("text");
    let position = directory.path().join("position");
    std::fs::write(&file, format!("{text}\n")).expect("the text for Vim");
    let line = text[..cursor].matches('\n').count() + 1;
    let column = cursor - text[..cursor].rfind('\n').map_or(0, |newline| newline + 1) + 1;
    let script = directory.path().join("script.vim");
    let commands = [
        "set shiftwidth=4 expandtab backspace=indent,eol,start nojoinspaces nrformats= \
         ignorecase smartcase"
            .to_owned(),
        format!("call cursor({line}, {column})"),
        // `silent` keeps `:{n}` from printing its line.
        format!("exe \"silent normal! {}\"", vim_string(keys)),
        format!(
            "call writefile([line('.'), col('.')], '{}')",
            position.display()
        ),
        "wq".to_owned(),
    ];
    std::fs::write(&script, commands.join("\n")).expect("the script for Vim");
    let status = Command::new(vim)
        .args(["-Nu", "NONE", "-i", "NONE", "-n", "-es", "-S"])
        .arg(&script)
        .arg(&file)
        .stdin(std::process::Stdio::null())
        .status()
        .expect("Vim runs");
    assert!(
        status.success() || position.exists(),
        "Vim failed on {before:?} {keys:?}"
    );
    vim_result(&file, &position)
}

fn vim_result(file: &Path, position: &Path) -> String {
    let written = std::fs::read_to_string(file).expect("Vim's text");
    let text = written.strip_suffix('\n').unwrap_or(&written).to_owned();
    let position = std::fs::read_to_string(position).expect("Vim's cursor");
    let mut numbers = position
        .lines()
        .map(|n| n.parse::<usize>().expect("a number"));
    let (line, column) = (numbers.next().unwrap_or(1), numbers.next().unwrap_or(1));
    let line_start: usize = text
        .split('\n')
        .take(line - 1)
        .map(|line| line.len() + 1)
        .sum();
    let cursor = (line_start + column - 1).min(text.len());
    mark_cursor(&Buffer { text, cursor })
}

/// Keys as a Vim string in double quotes: `<Esc>` becomes `\<Esc>`.
fn vim_string(keys: &str) -> String {
    parse_keys(keys)
        .iter()
        .map(|key| match key {
            VimKey::Char('"') => "\\\"".to_owned(),
            VimKey::Char('\\') => "\\\\".to_owned(),
            VimKey::Char(c) => c.to_string(),
            named => format!("\\{named}"),
        })
        .collect()
}

#[test]
fn motions() {
    check(MOTIONS);
}

#[test]
fn operators() {
    check(OPERATORS);
}

#[test]
fn text_objects() {
    check(OBJECTS);
}

#[test]
fn insert_and_replace_mode() {
    check(INSERTS);
}

#[test]
fn edits() {
    check(EDITS);
}

#[test]
fn visual_mode() {
    check(VISUAL);
}

#[test]
fn repeat_and_undo() {
    check(REPEATS_AND_UNDO);
}

#[test]
fn registers() {
    check(REGISTERS);
}

#[test]
fn the_clipboard_registers_ask_the_host() {
    let mut buffer = Buffer {
        text: "one two".to_owned(),
        cursor: 0,
    };
    let mut machine = Vim::default();
    let mut registers = Registers::default();
    let host = Host {
        read_clipboard: Some(|| Some("pasted".to_owned())),
        ..Host::default()
    };
    let mut requests = Vec::new();
    for key in parse_keys("\"+yiw$\"+p") {
        requests.extend(machine.handle(key, &mut buffer, &host, &mut registers));
    }
    assert_eq!(requests, [Request::SetClipboard("one".to_owned())]);
    assert_eq!(mark_cursor(&buffer), "one twopaste|d");
}

#[test]
fn modes_and_pending_keys() {
    let (_, machine) = run("|ab", "2d");
    assert_eq!(machine.pending(), "2d");
    assert_eq!(machine.mode(), Mode::Normal);
    let (buffer, machine) = run("|ab", "vl");
    assert_eq!(machine.mode(), Mode::Visual);
    assert_eq!(machine.selection(&buffer), Some(0..2));
    let (_, machine) = run("|ab", "Rx");
    assert_eq!(machine.mode(), Mode::Replace);
    let (_, machine) = run("|ab", "i<C-o>");
    assert_eq!(machine.mode(), Mode::InsertCommand);
}

#[test]
fn scrolling_asks_the_host_and_keeps_the_cursor_in_view() {
    let text: String = (0..60).map(|line| format!("line {line}\n")).collect();
    let mut buffer = Buffer { text, cursor: 0 };
    let mut machine = Vim::default();
    let mut registers = Registers::default();
    let host = Host {
        visible_lines: 20,
        ..Host::default()
    };
    let requests = machine.handle(VimKey::Ctrl('d'), &mut buffer, &host, &mut registers);
    assert_eq!(requests, [Request::ScrollLines(10)]);
    assert_eq!(buffer.cursor, "line 0\n".len() * 10);
    let requests = machine.handle(VimKey::Ctrl('e'), &mut buffer, &host, &mut registers);
    assert_eq!(requests, [Request::ScrollLines(1)]);
    let requests = machine.handle(VimKey::Char('z'), &mut buffer, &host, &mut registers);
    assert!(requests.is_empty());
    let requests = machine.handle(VimKey::Char('t'), &mut buffer, &host, &mut registers);
    assert_eq!(requests, [Request::ScrollCursor(ScrollTo::Top)]);
}

#[test]
fn reset_leaves_the_text_and_the_registers_can_share_the_clipboard() {
    let mut buffer = Buffer {
        text: "one".to_owned(),
        cursor: 0,
    };
    let mut machine = Vim::default();
    let mut registers = Registers::default();
    let host = Host::default();
    for key in parse_keys("ix") {
        machine.handle(key, &mut buffer, &host, &mut registers);
    }
    machine.reset(&buffer);
    assert_eq!(
        (machine.mode(), buffer.text.as_str()),
        (Mode::Normal, "xone")
    );
    registers.set_system_clipboard(true);
    let requests = machine.handle(VimKey::Char('x'), &mut buffer, &host, &mut registers);
    assert_eq!(requests, [Request::SetClipboard("o".to_owned())]);
    for _ in 0..2 {
        machine.handle(VimKey::Char('u'), &mut buffer, &host, &mut registers);
    }
    assert_eq!(
        buffer.text, "one",
        "what was typed before the reset is one step"
    );
}

#[test]
fn a_change_from_outside_is_one_step_for_undo() {
    let mut buffer = Buffer {
        text: "one".to_owned(),
        cursor: 0,
    };
    let mut machine = Vim::default();
    let mut registers = Registers::default();
    let host = Host::default();
    let mut press = |keys: &str, buffer: &mut Buffer, machine: &mut Vim| {
        for key in parse_keys(keys) {
            machine.handle(key, buffer, &host, &mut registers);
        }
    };
    press("Atwo", &mut buffer, &mut machine);
    let before = buffer.clone();
    buffer = Buffer {
        text: "ONETWO".to_owned(),
        cursor: 6,
    };
    machine.record(&before, &buffer);
    press("!<Esc>", &mut buffer, &mut machine);
    assert_eq!(buffer.text, "ONETWO!");
    press("u", &mut buffer, &mut machine);
    assert_eq!(buffer.text, "ONETWO");
    press("u", &mut buffer, &mut machine);
    assert_eq!(buffer.text, "onetwo");
    press("u", &mut buffer, &mut machine);
    assert_eq!(buffer.text, "one");
}

#[test]
fn the_pointer_selects_in_visual_mode_and_clicks_leave_it() {
    let mut buffer = Buffer {
        text: "one two\n".to_owned(),
        cursor: 0,
    };
    let mut machine = Vim::default();
    machine.pointer_moved(4..7, &mut buffer);
    assert_eq!(machine.mode(), Mode::Visual);
    assert_eq!(machine.selection(&buffer), Some(4..7));
    let backwards = Range { start: 7, end: 4 };
    machine.pointer_moved(backwards, &mut buffer);
    assert_eq!(machine.selection(&buffer), Some(4..7), "dragged backwards");
    machine.pointer_moved(7..7, &mut buffer);
    assert_eq!(machine.mode(), Mode::Normal);
    assert_eq!(
        buffer.cursor, 6,
        "a click past the line's end lands on its last character"
    );
}

#[test]
fn searches() {
    check(SEARCHES);
}

#[test]
fn command_lines() {
    check(COMMAND_LINES);
}

#[test]
fn the_command_line_shows_what_is_typed_and_what_went_wrong() {
    let (_, machine) = run("|a b", ":s/a");
    assert_eq!(machine.mode(), Mode::CommandLine);
    assert_eq!(machine.command_line().as_deref(), Some(":s/a"));
    let (_, machine) = run("|a b", "vj:");
    assert_eq!(machine.command_line().as_deref(), Some(":'<,'>"));
    let (_, machine) = run("|a b", "/z<CR>");
    assert_eq!(machine.message(), Some("Pattern not found: z"));
    let (_, machine) = run("|a b", ":nope<CR>");
    assert_eq!(machine.message(), Some("Not an editor command: nope"));
    let (_, machine) = run("|a b", "n");
    assert_eq!(machine.message(), Some("No previous regular expression"));
    let (mut buffer, mut machine) = run("|a b", ":s");
    machine.pointer_moved(2..2, &mut buffer);
    assert_eq!(machine.mode(), Mode::Normal, "a click closes the line");
}

#[test]
fn searches_are_highlighted_until_noh() {
    let (buffer, machine) = run("|a b a", "/a<CR>");
    assert_eq!(machine.search_matches(&buffer.text), vec![0..1, 4..5]);
    let (buffer, machine) = run("|a b a", "/a<CR>:noh<CR>");
    assert!(machine.search_matches(&buffer.text).is_empty());
    let (buffer, machine) = run("|a b a", "/a<CR>:noh<CR>n");
    assert_eq!(machine.search_matches(&buffer.text).len(), 2);
}

#[test]
fn write_quit_and_ctrl_w_ask_the_editors_owner() {
    let cases = [
        (":w<CR>", OwnerRequest::Save),
        (":q<CR>", OwnerRequest::Close { discard: false }),
        (":q!<CR>", OwnerRequest::Close { discard: true }),
        (":wq<CR>", OwnerRequest::SaveAndClose),
        (":x<CR>", OwnerRequest::SaveAndClose),
        ("<C-w>l", OwnerRequest::FocusPane(PaneMove::Right)),
        ("<C-w><C-w>", OwnerRequest::FocusPane(PaneMove::Next)),
        ("<C-w>W", OwnerRequest::FocusPane(PaneMove::Previous)),
    ];
    for (keys, expected) in cases {
        let (text, cursor) = split_cursor("|a");
        let mut buffer = Buffer { text, cursor };
        let mut machine = Vim::default();
        let mut registers = Registers::default();
        let requests: Vec<Request> = parse_keys(keys)
            .into_iter()
            .flat_map(|key| machine.handle(key, &mut buffer, &Host::default(), &mut registers))
            .collect();
        assert_eq!(requests, [Request::Owner(expected)], "{keys}");
        assert_eq!(machine.mode(), Mode::Normal, "{keys}");
    }
}
