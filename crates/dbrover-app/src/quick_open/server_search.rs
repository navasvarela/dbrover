//! Quick open's search of the connected servers' catalogs (W21g): once typing pauses, each
//! connected data source whose driver searches its catalog is asked for the objects whose
//! names contain the text, as the explorer's filter asks for **Found on the server**. Kept
//! apart from the explorer's own search, so typing in one never replaces what the other found.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use dbrover_core::{CatalogMatches, CatalogNode, CatalogSearch, DataSourceId};

#[derive(Debug, Default)]
pub struct ServerSearch {
    typed: String,
    /// When `typed` last changed, until the pause after it has passed.
    changed_at: Option<Instant>,
    sources: HashMap<DataSourceId, SourceSearch>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SourceSearch {
    Searching(String),
    Found {
        text: String,
        matches: CatalogMatches,
    },
    Failed {
        text: String,
    },
    /// The driver can't search its catalog; it isn't asked again.
    Unsupported,
}

/// What to do after following the text typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Typing hasn't paused long enough yet: look again after this long.
    Wait(Duration),
    /// Send these searches, if any.
    Send(Vec<(DataSourceId, CatalogSearch)>),
}

impl ServerSearch {
    /// Follows what is typed in the box (empty while it is closed or lists commands). Once it
    /// has stayed the same for `pause`, returns the searches to send to the `connected` data
    /// sources that haven't been asked for it yet.
    pub fn follow(
        &mut self,
        typed: &str,
        connected: &[DataSourceId],
        now: Instant,
        pause: Duration,
    ) -> Next {
        let typed = typed.trim();
        if typed != self.typed {
            typed.clone_into(&mut self.typed);
            self.changed_at = Some(now);
        }
        if let Some(changed) = self.changed_at {
            let left = pause.saturating_sub(now.duration_since(changed));
            if !left.is_zero() {
                return Next::Wait(left);
            }
            self.changed_at = None;
        }
        if self.typed.is_empty() {
            return Next::Send(Vec::new());
        }
        let wanted: Vec<DataSourceId> = connected
            .iter()
            .copied()
            .filter(|id| self.needs_asking(*id))
            .collect();
        let searches = wanted
            .into_iter()
            .map(|id| {
                self.sources
                    .insert(id, SourceSearch::Searching(self.typed.clone()));
                (id, CatalogSearch::new(self.typed.clone()))
            })
            .collect();
        Next::Send(searches)
    }

    fn needs_asking(&self, id: DataSourceId) -> bool {
        match self.sources.get(&id) {
            None => true,
            Some(SourceSearch::Unsupported) => false,
            Some(
                SourceSearch::Searching(text)
                | SourceSearch::Found { text, .. }
                | SourceSearch::Failed { text },
            ) => *text != self.typed,
        }
    }

    /// Records a search's answer, unless it is no longer the one waited for: the text changed
    /// since, or it was the explorer's.
    pub fn searched(
        &mut self,
        id: DataSourceId,
        search: &CatalogSearch,
        result: &Result<Option<CatalogMatches>, String>,
    ) {
        if self.sources.get(&id) != Some(&SourceSearch::Searching(search.text.clone())) {
            return;
        }
        let text = search.text.clone();
        let answer = match result {
            Ok(Some(matches)) => SourceSearch::Found {
                text,
                matches: matches.clone(),
            },
            Ok(None) => SourceSearch::Unsupported,
            Err(_) => SourceSearch::Failed { text },
        };
        self.sources.insert(id, answer);
    }

    /// What the servers found for the text typed now.
    pub fn found(&self) -> Vec<(DataSourceId, &CatalogNode)> {
        self.sources
            .iter()
            .filter_map(|(id, search)| match search {
                SourceSearch::Found { text, matches } if *text == self.typed => {
                    Some(matches.nodes.iter().map(move |node| (*id, node)))
                }
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Whether the data source's server was searched, or is being searched, for the text typed
    /// now.
    pub fn searched_on_server(&self, id: DataSourceId) -> bool {
        match self.sources.get(&id) {
            Some(SourceSearch::Searching(text) | SourceSearch::Found { text, .. }) => {
                *text == self.typed
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use dbrover_core::{CatalogPath, NodeKind};

    use super::*;

    const PAUSE: Duration = Duration::from_millis(300);

    fn table(name: &str) -> CatalogNode {
        CatalogNode {
            path: CatalogPath::root().child(NodeKind::Table, name),
            label: name.to_owned(),
            detail: None,
            has_children: true,
            has_definition: true,
            system: false,
        }
    }

    fn sent(next: Next) -> Vec<(DataSourceId, String)> {
        match next {
            Next::Send(searches) => searches
                .into_iter()
                .map(|(id, search)| (id, search.text))
                .collect(),
            Next::Wait(left) => panic!("waited {left:?} instead of sending"),
        }
    }

    #[test]
    fn asks_each_connected_server_once_typing_pauses_and_keeps_only_current_answers() {
        let (shop, warehouse) = (DataSourceId::generate(), DataSourceId::generate());
        let mut search = ServerSearch::default();
        let start = Instant::now();
        let connected = [shop, warehouse];

        assert_eq!(
            search.follow("ord", &connected, start, PAUSE),
            Next::Wait(PAUSE)
        );
        let later = start + PAUSE;
        let mut asked = sent(search.follow("ord", &connected, later, PAUSE));
        asked.sort();
        let mut expected = vec![(shop, "ord".to_owned()), (warehouse, "ord".to_owned())];
        expected.sort();
        assert_eq!(asked, expected);
        assert!(
            sent(search.follow("ord", &connected, later, PAUSE)).is_empty(),
            "asked once"
        );
        assert!(search.searched_on_server(shop));

        search.searched(
            shop,
            &CatalogSearch::new("ord"),
            &Ok(Some(matches(&["orders"]))),
        );
        search.searched(warehouse, &CatalogSearch::new("ord"), &Ok(None));
        assert_eq!(labels(&search), ["orders"]);
        assert!(!search.searched_on_server(warehouse));

        // A new text: the old answer no longer counts, and the server that can't search isn't
        // asked again.
        let typed_again = later + PAUSE;
        assert!(matches!(
            search.follow("cust", &connected, typed_again, PAUSE),
            Next::Wait(_)
        ));
        assert!(labels(&search).is_empty());
        let asked = sent(search.follow("cust", &connected, typed_again + PAUSE, PAUSE));
        assert_eq!(asked, [(shop, "cust".to_owned())]);
        search.searched(
            shop,
            &CatalogSearch::new("ord"),
            &Ok(Some(matches(&["orders"]))),
        );
        assert!(labels(&search).is_empty(), "a late answer is ignored");
    }

    #[test]
    fn an_empty_text_asks_nothing() {
        let mut search = ServerSearch::default();
        let now = Instant::now();
        assert!(sent(search.follow("  ", &[DataSourceId::generate()], now, PAUSE)).is_empty());
    }

    fn matches(names: &[&str]) -> CatalogMatches {
        CatalogMatches {
            nodes: names.iter().map(|name| table(name)).collect(),
            more: false,
        }
    }

    fn labels(search: &ServerSearch) -> Vec<&str> {
        search
            .found()
            .into_iter()
            .map(|(_, node)| node.label.as_str())
            .collect()
    }
}
