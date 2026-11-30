//! A `CREATE TABLE` the server stores, split into its parts with the dialect's lexer so that
//! generated DDL can leave some out and keep everything else exactly as the server wrote it.
//!
//! The statement is cut in three: the head up to and including the column list's `(`, the
//! items of the list at its top-level commas, and the tail from the list's `)` on (the
//! table's options). Joining the three back with commas gives the statement byte for byte,
//! which is what lets every edit leave untouched text as it was. Anything the splitter doesn't
//! recognise is refused, never guessed: the table is then copied as stored.

use std::collections::BTreeSet;
use std::ops::Range;

use dbrover_core::ColumnKind;

use super::names::{identifier, identifiers};
use crate::{Dialect, Token, TokenKind, tokenize};

/// A stored statement, split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoredStatement {
    pub head: String,
    pub items: Vec<Item>,
    pub tail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    /// As written, with the whitespace before it and after it.
    pub text: String,
    pub kind: ItemKind,
    /// The columns it names, lowercased: a column's own name isn't among them, a key's are
    /// those it is on, a foreign key's those before `REFERENCES`.
    pub names: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ItemKind {
    Column(String),
    PrimaryKey,
    Unique,
    /// A check, or an exclusion constraint.
    Check,
    ForeignKey,
    /// An index that isn't a constraint: MySQL's `KEY`, ClickHouse's data-skipping `INDEX`
    /// and `PROJECTION`.
    Index,
    /// MariaDB's and SQL Server's `PERIOD FOR SYSTEM_TIME`.
    Period,
}

/// Why a statement can't be split, which the tab shows for the table.
pub(super) type Refusal = &'static str;

impl StoredStatement {
    pub(super) fn split(sql: &str, dialect: Dialect) -> Result<Self, Refusal> {
        let tokens = tokenize(sql, dialect);
        let open = tokens
            .iter()
            .position(|token| text(sql, token) == "(")
            .ok_or("it has no column list")?;
        let head_words = words(sql, &tokens[..open]);
        if !head_words.iter().any(|word| word == "table") {
            return Err("it isn't a CREATE TABLE");
        }
        if head_words.iter().any(|word| word == "as" || word == "like") {
            return Err("it copies another table or a query");
        }
        let mut depth = 0usize;
        let mut cuts = vec![tokens[open].range.end];
        let mut close = None;
        for (index, token) in tokens.iter().enumerate().skip(open) {
            match text(sql, token) {
                "(" => depth += 1,
                ")" => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(index);
                        break;
                    }
                }
                "," if depth == 1 => cuts.push(token.range.start),
                _ => {}
            }
        }
        let close = close.ok_or("its parentheses don't close")?;
        let close_at = tokens[close].range.start;
        let tail = &sql[close_at..];
        if words(sql, &tokens[close..])
            .iter()
            .any(|word| word == "select")
        {
            return Err("it copies a query");
        }
        let mut items = Vec::new();
        for (index, &start) in cuts.iter().enumerate() {
            // Each item after the first starts after its comma.
            let start = if index == 0 { start } else { start + 1 };
            let end = cuts.get(index + 1).copied().unwrap_or(close_at);
            items.push(Item::read(&sql[start..end], dialect)?);
        }
        Ok(Self {
            head: sql[..tokens[open].range.end].to_owned(),
            items,
            tail: tail.to_owned(),
        })
    }

    /// The statement again, with the items left.
    pub(super) fn join(&self) -> String {
        let items: Vec<&str> = self.items.iter().map(|item| item.text.as_str()).collect();
        format!("{}{}{}", self.head, items.join(","), self.tail)
    }

    /// Keeps the items `keep` says to, moving the whitespace before the first item and after
    /// the last onto whichever items are now first and last, so the layout stays the server's.
    pub(super) fn retain(&mut self, mut keep: impl FnMut(&Item) -> bool) {
        let (Some(first), Some(last)) = (self.items.first(), self.items.last()) else {
            return;
        };
        let leading = leading_space(&first.text).to_owned();
        let trailing = trailing_space(&last.text).to_owned();
        self.items.retain(|item| keep(item));
        if let Some(first) = self.items.first_mut() {
            let rest = first.text[leading_space(&first.text).len()..].to_owned();
            first.text = format!("{leading}{rest}");
        }
        if let Some(last) = self.items.last_mut() {
            let kept = last.text.len() - trailing_space(&last.text).len();
            last.text = format!("{}{trailing}", &last.text[..kept]);
        }
    }

    /// The head with the table's name replaced by `name`, and `IF NOT EXISTS` after `TABLE`
    /// if asked; `None` when the name isn't one DbRover can find.
    pub(super) fn rename_head(
        &self,
        name: &str,
        if_not_exists: bool,
        dialect: Dialect,
    ) -> Option<String> {
        let tokens = tokenize(&self.head, dialect);
        let table = tokens
            .iter()
            .position(|token| text(&self.head, token).eq_ignore_ascii_case("table"))?;
        let mut first = table + 1;
        let meaningful: Vec<usize> = (first..tokens.len())
            .filter(|&index| !tokens[index].kind.is_trivia())
            .collect();
        let has_if = meaningful.len() >= 3
            && ["if", "not", "exists"]
                .iter()
                .zip(&meaningful)
                .all(|(word, &index)| text(&self.head, &tokens[index]).eq_ignore_ascii_case(word));
        if has_if {
            first = meaningful[2] + 1;
        }
        let name_tokens: Vec<usize> = (first..tokens.len() - 1)
            .filter(|&index| !tokens[index].kind.is_trivia())
            .collect();
        let (&start, &end) = (name_tokens.first()?, name_tokens.last()?);
        let plain = name_tokens.iter().all(|&index| {
            identifier(&self.head, &tokens[index], dialect).is_some()
                || text(&self.head, &tokens[index]) == "."
        });
        if !plain {
            return None;
        }
        let mut head = String::new();
        head.push_str(&self.head[..tokens[table].range.end]);
        head.push_str(&self.head[tokens[table].range.end..tokens[start].range.start]);
        if if_not_exists && !has_if {
            head.push_str("IF NOT EXISTS ");
        }
        head.push_str(name);
        head.push_str(&self.head[tokens[end].range.end..]);
        Some(head)
    }
}

impl Item {
    fn read(text_: &str, dialect: Dialect) -> Result<Self, Refusal> {
        let tokens = tokenize(text_, dialect);
        let meaningful: Vec<&Token> = tokens
            .iter()
            .filter(|token| !token.kind.is_trivia())
            .collect();
        let first = meaningful.first().ok_or("it has an empty definition")?;
        let word = |index: usize| {
            meaningful
                .get(index)
                .map(|token| text(text_, token).to_ascii_lowercase())
                .unwrap_or_default()
        };
        // `CONSTRAINT name` comes before a named constraint's kind.
        let at = if word(0) == "constraint" { 2 } else { 0 };
        let kind = match (word(at).as_str(), word(at + 1).as_str()) {
            ("primary", "key") => Some(ItemKind::PrimaryKey),
            ("foreign", "key") => Some(ItemKind::ForeignKey),
            ("unique", _) => Some(ItemKind::Unique),
            ("exclude", _) => Some(ItemKind::Check),
            ("check", _) if at == 2 || word(1) == "(" => Some(ItemKind::Check),
            ("period", "for") => Some(ItemKind::Period),
            // `SHOW CREATE TABLE` quotes every column's name, so a bare `KEY` starts an index.
            ("key" | "index" | "fulltext" | "spatial", _)
                if dialect == Dialect::Mysql && first.kind == TokenKind::Word =>
            {
                Some(ItemKind::Index)
            }
            ("index" | "projection", _) if dialect == Dialect::ClickHouse => Some(ItemKind::Index),
            _ => None,
        };
        let kind = match kind {
            Some(kind) => kind,
            None => {
                let name = identifier(text_, first, dialect)
                    .ok_or("a definition starts with neither a column nor a key")?;
                ItemKind::Column(name)
            }
        };
        let names = item_names(text_, &tokens, &kind, dialect);
        Ok(Self {
            text: text_.to_owned(),
            kind,
            names,
        })
    }

    /// The table a foreign key points at, as written (its last name part), and its columns,
    /// lowercased.
    pub(super) fn reference(&self, dialect: Dialect) -> Option<(String, BTreeSet<String>)> {
        if self.kind != ItemKind::ForeignKey {
            return None;
        }
        let tokens = tokenize(&self.text, dialect);
        let at = tokens
            .iter()
            .position(|token| text(&self.text, token).eq_ignore_ascii_case("references"))?;
        let open = tokens
            .iter()
            .skip(at)
            .position(|token| text(&self.text, token) == "(")
            .map(|offset| at + offset)?;
        let table = tokens[at + 1..open]
            .iter()
            .rev()
            .find_map(|token| identifier(&self.text, token, dialect))?;
        let close = tokens
            .iter()
            .skip(open)
            .position(|token| text(&self.text, token) == ")")
            .map(|offset| open + offset)?;
        let columns = tokens[open..close]
            .iter()
            .filter_map(|token| identifier(&self.text, token, dialect))
            .map(|name| name.to_lowercase())
            .collect();
        Some((table, columns))
    }

    /// The key without `names` (lowercased) in its column list, each with the comma before or
    /// after it: MariaDB adds a system-versioned table's `row_end` to its primary key itself.
    pub(super) fn without_columns(&self, names: &BTreeSet<String>, dialect: Dialect) -> String {
        let tokens = tokenize(&self.text, dialect);
        let mut drop = vec![false; tokens.len()];
        let mut depth = 0usize;
        for (index, token) in tokens.iter().enumerate() {
            match text(&self.text, token) {
                "(" => depth += 1,
                ")" => depth = depth.saturating_sub(1),
                _ if depth == 1 => {
                    let named = identifier(&self.text, token, dialect)
                        .is_some_and(|name| names.contains(&name.to_lowercase()));
                    if named {
                        drop[index] = true;
                        // The comma after it, or else the one before it.
                        let after = (index + 1..tokens.len())
                            .find(|&next| !tokens[next].kind.is_trivia())
                            .filter(|&next| text(&self.text, &tokens[next]) == ",");
                        let before = (0..index)
                            .rev()
                            .find(|&previous| !tokens[previous].kind.is_trivia())
                            .filter(|&previous| text(&self.text, &tokens[previous]) == ",");
                        if let Some(comma) = after.or(before) {
                            drop[comma] = true;
                        }
                    }
                }
                _ => {}
            }
        }
        tokens
            .iter()
            .zip(drop)
            .filter(|(_, dropped)| !dropped)
            .map(|(token, _)| text(&self.text, token))
            .collect()
    }

    /// The kinds a column's definition says it is of: computed for `[GENERATED ALWAYS] AS (…)`
    /// (not `AS IDENTITY` or `AS ROW START`), and on ClickHouse hidden and computed for
    /// `MATERIALIZED` and `ALIAS`, hidden for `EPHEMERAL`. Read at the definition's top level,
    /// so a `CAST(… AS …)` in a default doesn't count.
    pub(super) fn stated_kinds(&self, dialect: Dialect) -> BTreeSet<ColumnKind> {
        let mut kinds = BTreeSet::new();
        if !matches!(self.kind, ItemKind::Column(_)) {
            return kinds;
        }
        let tokens = tokenize(&self.text, dialect);
        let top: Vec<String> = {
            let mut depth = 0usize;
            let mut words = Vec::new();
            for token in tokens.iter().filter(|token| !token.kind.is_trivia()) {
                let word = text(&self.text, token).to_ascii_uppercase();
                match word.as_str() {
                    "(" => {
                        if depth == 0 {
                            words.push(word.clone());
                        }
                        depth += 1;
                    }
                    ")" => depth = depth.saturating_sub(1),
                    _ if depth == 0 => words.push(word),
                    _ => {}
                }
            }
            words
        };
        if top.windows(2).any(|pair| pair[0] == "AS" && pair[1] == "(") {
            kinds.insert(ColumnKind::Computed);
        }
        if dialect == Dialect::ClickHouse {
            if top
                .iter()
                .any(|word| word == "MATERIALIZED" || word == "ALIAS")
            {
                kinds.insert(ColumnKind::Hidden);
                kinds.insert(ColumnKind::Computed);
            }
            if top.iter().any(|word| word == "EPHEMERAL") {
                kinds.insert(ColumnKind::Hidden);
            }
        }
        kinds
    }

    /// The item without its `COMMENT '…'`, where it has one.
    pub(super) fn without_comment(&self, dialect: Dialect) -> String {
        without_comment(&self.text, dialect)
    }
}

/// The columns an item names, by its kind; see [`Item::names`].
fn item_names(sql: &str, tokens: &[Token], kind: &ItemKind, dialect: Dialect) -> BTreeSet<String> {
    let lowered = |range: &[Token]| -> BTreeSet<String> {
        range
            .iter()
            .filter_map(|token| identifier(sql, token, dialect))
            .map(|name| name.to_lowercase())
            .collect()
    };
    match kind {
        // A column's own name is its first identifier; what follows may name others (a
        // generated column's expression).
        ItemKind::Column(_) => {
            let first = tokens
                .iter()
                .position(|token| !token.kind.is_trivia())
                .unwrap_or(0);
            lowered(&tokens[first + 1..])
        }
        // A key's columns are inside its parentheses, a foreign key's up to `REFERENCES`.
        ItemKind::PrimaryKey | ItemKind::Unique | ItemKind::ForeignKey | ItemKind::Period => {
            let end = tokens
                .iter()
                .position(|token| sql[token.range.clone()].eq_ignore_ascii_case("references"))
                .unwrap_or(tokens.len());
            inside_parentheses(sql, &tokens[..end], dialect)
        }
        ItemKind::Index if dialect == Dialect::ClickHouse => {
            // `INDEX name expression TYPE … GRANULARITY n`: the expression's names.
            let meaningful: Vec<usize> = (0..tokens.len())
                .filter(|&i| !tokens[i].kind.is_trivia())
                .collect();
            let start = meaningful.get(2).copied().unwrap_or(tokens.len());
            let end = tokens
                .iter()
                .position(|token| sql[token.range.clone()].eq_ignore_ascii_case("type"))
                .unwrap_or(tokens.len());
            lowered(&tokens[start.min(end)..end])
        }
        ItemKind::Index => inside_parentheses(sql, tokens, dialect),
        ItemKind::Check => {
            let named = identifiers(sql, dialect);
            // Leave out the constraint's own name, the identifier after `CONSTRAINT`.
            let meaningful: Vec<&Token> = tokens
                .iter()
                .filter(|token| !token.kind.is_trivia())
                .collect();
            match meaningful.first() {
                Some(first) if sql[first.range.clone()].eq_ignore_ascii_case("constraint") => {
                    let own = meaningful
                        .get(1)
                        .and_then(|token| identifier(sql, token, dialect));
                    named
                        .into_iter()
                        .filter(|name| {
                            Some(name) != own.as_ref().map(|own| own.to_lowercase()).as_ref()
                        })
                        .collect()
                }
                _ => named,
            }
        }
    }
}

fn inside_parentheses(sql: &str, tokens: &[Token], dialect: Dialect) -> BTreeSet<String> {
    let mut depth = 0usize;
    let mut names = BTreeSet::new();
    for token in tokens {
        match &sql[token.range.clone()] {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth > 0 => {
                if let Some(name) = identifier(sql, token, dialect) {
                    names.insert(name.to_lowercase());
                }
            }
            _ => {}
        }
    }
    names
}

fn without_comment(sql: &str, dialect: Dialect) -> String {
    let tokens = tokenize(sql, dialect);
    let Some(at) = tokens.iter().position(|token| {
        token.kind == TokenKind::Word && sql[token.range.clone()].eq_ignore_ascii_case("comment")
    }) else {
        return sql.to_owned();
    };
    let mut end = at + 1;
    while let Some(token) = tokens.get(end) {
        if token.kind.is_trivia() || &sql[token.range.clone()] == "=" {
            end += 1;
        } else {
            break;
        }
    }
    let Some(string) = tokens
        .get(end)
        .filter(|token| token.kind == TokenKind::String)
    else {
        return sql.to_owned();
    };
    let mut start = at;
    while start > 0 && tokens[start - 1].kind == TokenKind::Whitespace {
        start -= 1;
    }
    format!(
        "{}{}",
        &sql[..tokens[start].range.start],
        &sql[string.range.end..]
    )
}

/// A clause of the table's options after the column list, by what it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OptionKind {
    /// Kept whatever the parts say: ClickHouse's `ENGINE`, `ORDER BY`, `PRIMARY KEY` and
    /// `SAMPLE BY`.
    Required,
    Storage,
    /// MySQL's `AUTO_INCREMENT=`: the counter's next value, storage that a new table
    /// shouldn't inherit unless storage options are asked for.
    Counter,
    Comment,
    Partitioning,
    /// MariaDB's `WITH SYSTEM VERSIONING`, which goes with the period columns.
    Versioning,
}

/// The tail's clauses, by byte range in the tail, where the dialect's tail is understood;
/// `Ok(vec![])` where DbRover leaves it as it is (SQLite, DuckDB).
pub(super) fn tail_options(
    tail: &str,
    dialect: Dialect,
) -> Result<Vec<(Range<usize>, OptionKind)>, Refusal> {
    match dialect {
        Dialect::Mysql => mysql_options(tail),
        Dialect::ClickHouse => Ok(clickhouse_options(tail)),
        _ => Ok(Vec::new()),
    }
}

/// MySQL's and MariaDB's `ENGINE=InnoDB DEFAULT CHARSET=… COMMENT='…'` and then, in a
/// versioned comment or not, `PARTITION BY …` to the end.
fn mysql_options(tail: &str) -> Result<Vec<(Range<usize>, OptionKind)>, Refusal> {
    let tokens = tokenize(tail, Dialect::Mysql);
    let mut options = Vec::new();
    // Skip the `)` that closes the column list.
    let mut index = 1;
    while let Some(token) = tokens.get(index) {
        let token_text = &tail[token.range.clone()];
        if token.kind == TokenKind::Whitespace || token.kind == TokenKind::Semicolon {
            index += 1;
            continue;
        }
        let is_partition = (token.kind == TokenKind::BlockComment
            && token_text.to_ascii_uppercase().contains("PARTITION BY"))
            || (token.kind == TokenKind::Word && token_text.eq_ignore_ascii_case("partition"));
        if is_partition {
            let end = tokens
                .iter()
                .rposition(|token| {
                    token.kind != TokenKind::Semicolon && token.kind != TokenKind::Whitespace
                })
                .map(|last| tokens[last].range.end)
                .unwrap_or(tail.len());
            options.push((token.range.start..end, OptionKind::Partitioning));
            return Ok(options);
        }
        if token.kind == TokenKind::BlockComment {
            // `/*!50100 TABLESPACE … */` and the like.
            options.push((token.range.clone(), OptionKind::Storage));
            index += 1;
            continue;
        }
        if token.kind != TokenKind::Word {
            return Err("its table options aren't in a form DbRover reads");
        }
        let start = token.range.start;
        let first_word = token_text.to_ascii_uppercase();
        if first_word == "WITH" {
            // MariaDB's `WITH SYSTEM VERSIONING`, three words and no `=`.
            let words: Vec<&Token> = tokens[index..]
                .iter()
                .filter(|token| !token.kind.is_trivia())
                .take(3)
                .collect();
            let spelled: Vec<String> = words
                .iter()
                .map(|token| tail[token.range.clone()].to_ascii_uppercase())
                .collect();
            if spelled != ["WITH", "SYSTEM", "VERSIONING"] {
                return Err("its table options aren't in a form DbRover reads");
            }
            let end = words[2].range.end;
            options.push((start..end, OptionKind::Versioning));
            index = tokens
                .iter()
                .position(|token| token.range.start >= end)
                .unwrap_or(tokens.len());
            continue;
        }
        // Words up to `=`, then one value.
        while let Some(token) = tokens.get(index) {
            if &tail[token.range.clone()] == "=" {
                break;
            }
            if token.kind != TokenKind::Word && token.kind != TokenKind::Whitespace {
                return Err("its table options aren't in a form DbRover reads");
            }
            index += 1;
        }
        index += 1;
        while tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::Whitespace)
        {
            index += 1;
        }
        let value = tokens
            .get(index)
            .ok_or("its table options aren't in a form DbRover reads")?;
        let kind = match first_word.as_str() {
            "COMMENT" => OptionKind::Comment,
            "AUTO_INCREMENT" => OptionKind::Counter,
            _ => OptionKind::Storage,
        };
        options.push((start..value.range.end, kind));
        index += 1;
    }
    Ok(options)
}

/// ClickHouse writes each clause of `SHOW CREATE TABLE` on a line of its own, starting with
/// its keyword; a clause runs to the next one.
fn clickhouse_options(tail: &str) -> Vec<(Range<usize>, OptionKind)> {
    let tokens = tokenize(tail, Dialect::ClickHouse);
    let mut starts: Vec<(usize, OptionKind)> = Vec::new();
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(1) {
        let word = tail[token.range.clone()].to_ascii_uppercase();
        match word.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > 0 || token.kind != TokenKind::Word {
            continue;
        }
        let next = tokens[index + 1..]
            .iter()
            .find(|token| !token.kind.is_trivia())
            .map(|token| tail[token.range.clone()].to_ascii_uppercase())
            .unwrap_or_default();
        let kind = match (word.as_str(), next.as_str()) {
            ("ENGINE", "=") => OptionKind::Required,
            ("ORDER" | "SAMPLE", "BY") | ("PRIMARY", "KEY") => OptionKind::Required,
            ("PARTITION", "BY") => OptionKind::Partitioning,
            ("TTL", _) | ("SETTINGS", _) => OptionKind::Storage,
            ("COMMENT", _) => OptionKind::Comment,
            _ => continue,
        };
        let line_start = tail[..token.range.start]
            .rfind('\n')
            .map(|at| at + 1)
            .unwrap_or(token.range.start);
        // Only a keyword that starts its line starts a clause: an expression may use the
        // same words (`ORDER BY` inside a projection is in parentheses already).
        if tail[line_start..token.range.start].trim().is_empty() {
            starts.push((token.range.start, kind));
        }
    }
    let end = tail.trim_end().trim_end_matches(';').trim_end().len();
    starts
        .iter()
        .enumerate()
        .map(|(index, &(start, kind))| {
            let stop = starts
                .get(index + 1)
                .map(|&(next, _)| tail[..next].trim_end().len())
                .unwrap_or(end);
            (start..stop, kind)
        })
        .collect()
}

/// The tail without the clauses in `drop`, each with the whitespace before it.
pub(super) fn tail_without(tail: &str, drop: &[Range<usize>]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for range in drop {
        let start = tail[..range.start].trim_end().len().max(at);
        out.push_str(&tail[at..start]);
        at = range.end;
    }
    out.push_str(&tail[at..]);
    out
}

fn text<'a>(sql: &'a str, token: &Token) -> &'a str {
    &sql[token.range.clone()]
}

fn words(sql: &str, tokens: &[Token]) -> Vec<String> {
    tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Word)
        .map(|token| text(sql, token).to_ascii_lowercase())
        .collect()
}

fn leading_space(text: &str) -> &str {
    &text[..text.len() - text.trim_start().len()]
}

fn trailing_space(text: &str) -> &str {
    &text[text.trim_end().len()..]
}
