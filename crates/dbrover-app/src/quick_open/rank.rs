//! Ordering Quick open's rows: how well each matches, then what was picked lately, then the
//! kind of row.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::index::{Entry, Kind, PickKey};
use crate::code_editor::fuzzy::match_quality;

/// More would be a list nobody scrolls; typing narrows it.
pub const MAX_ROWS: usize = 50;
/// How many picks are remembered: as many as the list shows.
const MAX_PICKED: usize = MAX_ROWS;

/// The rows picked lately, most recent first. Saved with the window's layout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedLately {
    picked: VecDeque<PickKey>,
}

impl PickedLately {
    pub fn record(&mut self, entry: &Entry) {
        let key = entry.pick_key();
        self.picked.retain(|picked| *picked != key);
        self.picked.push_front(key);
        self.picked.truncate(MAX_PICKED);
    }

    /// How recently the row was picked: 0 for the latest, `None` if not lately.
    fn rank(&self, entry: &Entry) -> Option<usize> {
        let key = entry.pick_key();
        self.picked.iter().position(|picked| *picked == key)
    }
}

/// The rows matching `text`, best first, at most [`MAX_ROWS`]: names starting with the text,
/// then names its letters appear in with each skip at the start of a word, the tighter first;
/// among equal matches, what was picked lately, then by [`Kind`], then in the order given.
///
/// With no text, the open tabs come first, then what was picked lately.
pub fn rank(entries: Vec<Entry>, text: &str, picked: &PickedLately) -> Vec<Entry> {
    let text = text.trim();
    if text.is_empty() {
        return unfiltered(entries, picked);
    }
    let mut scored: Vec<(usize, usize, Kind, usize, Entry)> = entries
        .into_iter()
        .enumerate()
        .filter_map(|(order, entry)| {
            let quality = quality(&entry, text)?;
            let recency = picked.rank(&entry).unwrap_or(usize::MAX);
            Some((quality, recency, entry.kind(), order, entry))
        })
        .collect();
    scored.sort_by_key(|(quality, recency, kind, order, _)| (*quality, *recency, *kind, *order));
    scored
        .into_iter()
        .map(|(.., entry)| entry)
        .take(MAX_ROWS)
        .collect()
}

/// How well the row matches `text`, as [`match_quality`] says. A text with a dot matches a
/// catalog object's schema (or database) before the dot and its name after it: `pub.ord` for
/// `public.orders`.
fn quality(entry: &Entry, text: &str) -> Option<usize> {
    if let (Some((container_text, name_text)), Some(container)) =
        (text.rsplit_once('.'), entry.container.as_deref())
    {
        return Some(
            match_quality(container, container_text)? + match_quality(&entry.label, name_text)?,
        );
    }
    match_quality(&entry.label, text)
}

fn unfiltered(entries: Vec<Entry>, picked: &PickedLately) -> Vec<Entry> {
    let (tabs, others): (Vec<Entry>, Vec<Entry>) = entries
        .into_iter()
        .partition(|entry| entry.kind() == Kind::Tab);
    let mut lately: Vec<(usize, Entry)> = others
        .into_iter()
        .filter_map(|entry| Some((picked.rank(&entry)?, entry)))
        .collect();
    lately.sort_by_key(|(recency, _)| *recency);
    tabs.into_iter()
        .chain(lately.into_iter().map(|(_, entry)| entry))
        .take(MAX_ROWS)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use dbrover_core::{CatalogPath, DataSourceId};

    use super::*;
    use crate::commands::AppCommand;
    use crate::quick_open::index::{CatalogObject, Target};
    use crate::workspace::Tab;

    fn entry(target: Target, label: &str) -> Entry {
        Entry {
            label: label.to_owned(),
            detail: String::new(),
            container: None,
            hint: None,
            target,
        }
    }

    fn file(label: &str) -> Entry {
        entry(Target::File(PathBuf::from(label)), label)
    }

    fn data_source(label: &str) -> Entry {
        entry(Target::DataSource(DataSourceId::generate()), label)
    }

    fn tab(label: &str) -> Entry {
        entry(Target::Tab(Tab::Welcome), label)
    }

    fn labels(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.label.as_str()).collect()
    }

    #[test]
    fn matches_rank_by_quality_then_picks_then_kind() {
        let entries = || {
            vec![
                data_source("orders"),
                file("order_items.sql"),
                file("o_items.sql"),
                tab("Orders console"),
                file("customers.sql"),
            ]
        };
        let none = PickedLately::default();
        let cases: [(&str, &[&str], &str); 4] = [
            (
                "ord",
                &["Orders console", "order_items.sql", "orders"],
                "prefixes, a tab before a file before a data source",
            ),
            (
                "oi",
                &["o_items.sql", "order_items.sql"],
                "fewer letters skipped first",
            ),
            (
                "  ord ",
                &["Orders console", "order_items.sql", "orders"],
                "spaces around are ignored",
            ),
            ("rders", &[], "the first letter starts the name"),
        ];
        for (text, expected, why) in cases {
            assert_eq!(labels(&rank(entries(), text, &none)), expected, "{why}");
        }
        let mut picked = PickedLately::default();
        picked.record(&data_source("orders"));
        assert_eq!(
            labels(&rank(entries(), "ord", &picked)),
            ["orders", "Orders console", "order_items.sql"],
            "a recent pick wins among equal matches",
        );
    }

    #[test]
    fn a_dot_matches_an_objects_schema_and_its_name() {
        let object = |schema: &str, name: &str| Entry {
            container: Some(schema.to_owned()),
            ..entry(
                Target::Object(CatalogObject {
                    data_source: DataSourceId::generate(),
                    path: CatalogPath::root(),
                    label: "table",
                    opens_data: true,
                    has_definition: true,
                }),
                name,
            )
        };
        let entries = || {
            vec![
                object("public", "orders"),
                object("audit", "orders"),
                object("public", "customers"),
                file("orders.sql"),
            ]
        };
        let none = PickedLately::default();
        let ranked = rank(entries(), "pub.ord", &none);
        assert_eq!(labels(&ranked), ["orders"]);
        assert_eq!(ranked[0].container.as_deref(), Some("public"));
        assert_eq!(
            labels(&rank(entries(), "ord", &none)),
            ["orders.sql", "orders", "orders"]
        );
        assert_eq!(
            labels(&rank(entries(), "orders.sql", &none)),
            ["orders.sql"],
            "a file's dot is part of its name"
        );
    }

    #[test]
    fn an_empty_box_lists_the_tabs_then_the_picks() {
        let entries = || {
            vec![
                file("a.sql"),
                tab("Console 1"),
                file("b.sql"),
                data_source("shop"),
                tab("Console 2"),
            ]
        };
        let mut picked = PickedLately::default();
        picked.record(&file("a.sql"));
        picked.record(&data_source("shop"));
        assert_eq!(
            labels(&rank(entries(), "", &picked)),
            ["Console 1", "Console 2", "shop", "a.sql"]
        );
    }

    #[test]
    fn the_list_and_the_picks_are_bounded() {
        let many = |count: usize| (0..count).map(|n| file(&format!("q{n}.sql"))).collect();
        assert_eq!(
            rank(many(80), "q", &PickedLately::default()).len(),
            MAX_ROWS
        );
        let mut picked = PickedLately::default();
        for entry in many(80).iter() {
            picked.record(entry);
        }
        picked.record(&file("q0.sql"));
        assert_eq!(picked.picked.len(), MAX_PICKED);
        assert_eq!(rank(many(80), "", &picked)[0].label, "q0.sql");
    }

    #[test]
    fn picking_a_command_again_moves_it_to_the_front() {
        let command = |label: &str| entry(Target::Command(AppCommand::Format), label);
        let mut picked = PickedLately::default();
        picked.record(&command("Format SQL"));
        picked.record(&file("a.sql"));
        picked.record(&command("Format SQL"));
        assert_eq!(picked.rank(&command("Format SQL")), Some(0));
        assert_eq!(picked.rank(&file("a.sql")), Some(1));
    }
}
