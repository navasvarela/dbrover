//! Secrets in Redis's commands, which aren't SQL: words apart, and no word that says which of
//! them is the password.

use std::ops::Range;

/// The passwords in `command`, or none when it isn't a command that takes one.
pub(super) fn secrets_in_command(command: &str) -> Vec<Range<usize>> {
    let command = Command {
        text: command,
        words: words(command),
    };
    if command.is(0, "auth") {
        command.auth()
    } else if command.is(0, "acl") && command.is(1, "setuser") {
        command.user_rules()
    } else if command.is(0, "config") && command.is(1, "set") {
        command.settings_from(2)
    } else if command.is(0, "sentinel") && command.is(1, "set") {
        // The settings come after the master's name.
        command.settings_from(3)
    } else if command.is(0, "hello") || command.is(0, "migrate") {
        command.auth_options()
    } else {
        Vec::new()
    }
}

struct Command<'a> {
    text: &'a str,
    words: Vec<Range<usize>>,
}

impl Command<'_> {
    fn is(&self, at: usize, name: &str) -> bool {
        self.words
            .get(at)
            .is_some_and(|word| self.text[word.clone()].eq_ignore_ascii_case(name))
    }

    /// Of `AUTH password` or `AUTH user password`.
    fn auth(&self) -> Vec<Range<usize>> {
        let user = usize::from(self.words.len() == 3);
        self.words.iter().skip(1 + user).cloned().collect()
    }

    /// Of `ACL SETUSER user rule …`.
    fn user_rules(&self) -> Vec<Range<usize>> {
        self.words
            .iter()
            .skip(3)
            .filter_map(|rule| password_rule(self.text, rule))
            .collect()
    }

    /// Of `setting value …`, from the word at `first`.
    fn settings_from(&self, first: usize) -> Vec<Range<usize>> {
        self.words
            .get(first..)
            .unwrap_or_default()
            .as_chunks()
            .0
            .iter()
            .filter(|[setting, _]| holds_password(&self.text[setting.clone()]))
            .map(|[_, value]| value.clone())
            .collect()
    }

    /// Of `HELLO 3 AUTH user password`, `MIGRATE … AUTH password` and `… AUTH2 user password`.
    fn auth_options(&self) -> Vec<Range<usize>> {
        (1..self.words.len())
            .filter_map(|at| {
                let has_user = self.is(at, "auth2") || self.is(0, "hello");
                let is_option = self.is(at, "auth2") || self.is(at, "auth");
                self.words
                    .get(at + 1 + usize::from(has_user))
                    .filter(|_| is_option)
                    .cloned()
            })
            .collect()
    }
}

/// Whether `setting` is `requirepass`, `masterauth`, `auth-pass`, `tls-key-file-pass`…
fn holds_password(setting: &str) -> bool {
    let setting = setting.to_ascii_lowercase();
    setting.contains("pass") || setting == "masterauth"
}

/// The password in a rule of `ACL SETUSER`: `>password` adds it and `<password` removes it, and
/// `#hash` and `!hash` do so by its hash.
fn password_rule(command: &str, rule: &Range<usize>) -> Option<Range<usize>> {
    let text = &command[rule.clone()];
    let quote = usize::from(text.starts_with(['"', '\'']));
    text[quote..]
        .starts_with(['>', '<', '#', '!'])
        .then(|| rule.start + quote + 1..rule.end - quote.min(usize::from(ends_quoted(text))))
}

/// Whether the quote that opens `word` is closed at its end.
fn ends_quoted(word: &str) -> bool {
    word.len() > 1 && word.chars().next() == word.chars().next_back()
}

/// The command's words, a quoted one with its quotes.
fn words(command: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in command.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c.is_whitespace() => words.extend(start.take().map(|start| start..at)),
            None => {
                if start.is_none() {
                    start = Some(at);
                    quote = Some(c).filter(|c| matches!(c, '"' | '\''));
                }
            }
        }
    }
    words.extend(start.map(|start| start..command.len()));
    words
}
