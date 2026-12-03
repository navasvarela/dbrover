//! What Quick open can list, gathered from the app's state into plain rows.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use dbrover_core::{CatalogNode, CatalogPath, DataSourceId, NodeKind, ProjectId};
use dbrover_language::QueryLanguage;
use dbrover_store::{Project, QueryTree, ReportName, home_relative};
use egui::KeyboardShortcut;
use serde::{Deserialize, Serialize};

use super::Opening;
use crate::commands::{AppCommand, CommandState, Entry as MenuEntry, Menu};
use crate::keymap::Keymap;
use crate::query_folders::{Listing, QueryFolder};
use crate::reports::Listed;
use crate::sql_files::RecentFile;
use crate::state::DataSourceEntry;
use crate::workspace::Tab;

/// What a row is, which decides what opening it does and, among equal matches, its place:
/// the variants are in that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    Tab,
    File,
    Report,
    /// A table, view, routine, collection or index of a data source's catalog.
    Object,
    DataSource,
    Project,
    Command,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::File => "file",
            Self::Report => "report",
            Self::Object => "object",
            Self::DataSource => "data source",
            Self::Project => "project",
            Self::Command => "command",
        }
    }
}

/// The catalog objects Quick open lists, as the explorer names them; `None` for the rest.
fn object_label(kind: NodeKind) -> Option<&'static str> {
    match kind {
        NodeKind::Table => Some("table"),
        NodeKind::View => Some("view"),
        NodeKind::MaterializedView => Some("materialized view"),
        NodeKind::Function => Some("function"),
        NodeKind::Procedure => Some("procedure"),
        NodeKind::Collection => Some("collection"),
        NodeKind::SearchIndex => Some("index"),
        _ => None,
    }
}

/// A catalog object in Quick open's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogObject {
    pub data_source: DataSourceId,
    pub path: CatalogPath,
    pub label: &'static str,
    /// **Open data** reads its rows or documents.
    pub opens_data: bool,
    pub has_definition: bool,
}

/// What opening a row acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Tab(Tab),
    File(PathBuf),
    Report(ReportName),
    Object(CatalogObject),
    DataSource(DataSourceId),
    Project(ProjectId),
    Command(AppCommand),
}

impl Target {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Tab(_) => Kind::Tab,
            Self::File(_) => Kind::File,
            Self::Report(_) => Kind::Report,
            Self::Object(_) => Kind::Object,
            Self::DataSource(_) => Kind::DataSource,
            Self::Project(_) => Kind::Project,
            Self::Command(_) => Kind::Command,
        }
    }

    /// What the row's kind column says.
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Object(object) => object.label,
            _ => self.kind().label(),
        }
    }

    /// What ↵, ⌥↵ and ⇧↵ do on the row, for the footer.
    pub fn keys(&self) -> Keys {
        let only = |primary| Keys {
            primary,
            alternate: None,
            shifted: None,
        };
        match self {
            Self::Tab(_) => only("bring to front"),
            Self::File(_) => Keys {
                alternate: Some("open beside"),
                ..only("open")
            },
            Self::Report(_) => only("open"),
            Self::Object(object) => Keys {
                primary: "show in explorer",
                alternate: object.opens_data.then_some("open data"),
                shifted: object.has_definition.then_some("show definition"),
            },
            Self::DataSource(_) => Keys {
                alternate: Some("new console"),
                ..only("show in explorer")
            },
            Self::Project(_) => only("show in explorer"),
            Self::Command(_) => only("run"),
        }
    }
}

/// What each key does on a row; `None` where the key does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub primary: &'static str,
    pub alternate: Option<&'static str>,
    pub shifted: Option<&'static str>,
}

impl Keys {
    /// What `opening` does on the row, if anything.
    pub fn of(self, opening: Opening) -> Option<&'static str> {
        match opening {
            Opening::Primary => Some(self.primary),
            Opening::Alternate => self.alternate,
            Opening::Shifted => self.shifted,
        }
    }
}

/// One row of Quick open's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What is matched against the typed text.
    pub label: String,
    /// Where it is, beside the label: a folder, a data source, a menu.
    pub detail: String,
    /// The schema or database a catalog object is in, which a text with a dot names
    /// (`pub.ord`).
    pub container: Option<String>,
    pub hint: Option<Hint>,
    pub target: Target,
}

impl Entry {
    pub fn kind(&self) -> Kind {
        self.target.kind()
    }

    /// How the row is remembered among those picked lately: by what it shows, which outlives
    /// the tab or the console behind it.
    pub fn pick_key(&self) -> PickKey {
        PickKey {
            kind: self.kind(),
            label: self.label.clone(),
            detail: self.detail.clone(),
        }
    }
}

/// What a row shows at its right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    OpenTab,
    Shortcut(KeyboardShortcut),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PickKey {
    kind: Kind,
    label: String,
    detail: String,
}

/// What Quick open lists besides commands.
pub struct Sources<'a> {
    /// The open tabs, each with its title, in the dock's order.
    pub tabs: Vec<(Tab, String)>,
    pub query_folders: &'a [QueryFolder],
    pub recent_files: &'a [RecentFile],
    pub reports: &'a [Listed],
    pub data_sources: &'a [DataSourceEntry],
    pub projects: &'a [Project],
    /// What the servers found for the text typed, beside what the explorer has loaded.
    pub found_on_server: Vec<(DataSourceId, &'a CatalogNode)>,
    /// This machine's home folder, shown as `~` in the files' folders.
    pub home: Option<&'a Path>,
}

/// Every row Quick open can list besides commands: tabs, the query folders' files and the
/// recent files (each file once), reports, catalog objects, data sources and projects.
pub fn index(sources: Sources<'_>) -> Vec<Entry> {
    let tabs = sources.tabs.into_iter().map(|(tab, title)| Entry {
        label: title,
        detail: String::new(),
        container: None,
        hint: Some(Hint::OpenTab),
        target: Target::Tab(tab),
    });
    let mut files_seen = HashSet::new();
    let folder_files = sources
        .query_folders
        .iter()
        .filter_map(|folder| match folder.listing() {
            Listing::Read(tree) => Some(tree),
            Listing::Reading | Listing::Failed(_) => None,
        })
        .flat_map(files_in);
    let recent_files = sources
        .recent_files
        .iter()
        .map(|recent| recent.path.clone());
    let files = folder_files
        .chain(recent_files)
        .filter(|path| files_seen.insert(path.clone()))
        .map(|path| file_entry(path, sources.home));
    let reports = sources.reports.iter().map(|listed| Entry {
        label: listed.title().to_owned(),
        detail: listed.name.to_string(),
        container: None,
        hint: None,
        target: Target::Report(listed.name.clone()),
    });
    let objects = objects(sources.data_sources, sources.found_on_server);
    let data_sources = sources.data_sources.iter().map(|entry| Entry {
        label: entry.data_source.name.clone(),
        detail: entry.data_source.config.driver().display_name().to_owned(),
        container: None,
        hint: None,
        target: Target::DataSource(entry.data_source.id),
    });
    let projects = sources.projects.iter().map(|project| Entry {
        label: project.name.clone(),
        detail: Kind::Project.label().to_owned(),
        container: None,
        hint: None,
        target: Target::Project(project.id),
    });
    tabs.chain(files)
        .chain(reports)
        .chain(objects)
        .chain(data_sources)
        .chain(projects)
        .collect()
}

/// Every command of the menus that can run now, with the menus it is in as its detail and
/// its key as its hint. A file of **Open recent** is left to the files.
pub fn commands(menus: &[Menu], state: &CommandState, keymap: &Keymap) -> Vec<Entry> {
    let mut found = Vec::new();
    for menu in menus {
        commands_in(&menu.entries, menu.title, state, keymap, &mut found);
    }
    found
}

fn commands_in(
    entries: &[MenuEntry],
    path: &str,
    state: &CommandState,
    keymap: &Keymap,
    found: &mut Vec<Entry>,
) {
    for entry in entries {
        match entry {
            MenuEntry::Command(AppCommand::OpenRecent(_)) => {}
            MenuEntry::Command(command) if command.enabled(state) => found.push(Entry {
                label: command.label().into_owned(),
                detail: path.to_owned(),
                container: None,
                hint: command
                    .shortcuts(keymap)
                    .first()
                    .copied()
                    .map(Hint::Shortcut),
                target: Target::Command(command.clone()),
            }),
            MenuEntry::Submenu(menu) => {
                let path = format!("{path} \u{203a} {}", menu.title);
                commands_in(&menu.entries, &path, state, keymap, found);
            }
            MenuEntry::Command(_)
            | MenuEntry::Edit(_)
            | MenuEntry::System(_)
            | MenuEntry::Separator
            | MenuEntry::Note(_) => {}
        }
    }
}

fn files_in(tree: &QueryTree) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = tree.files.iter().map(|file| file.path.clone()).collect();
    for folder in &tree.folders {
        paths.extend(files_in(&folder.tree));
    }
    paths
}

fn file_entry(path: PathBuf, home: Option<&Path>) -> Entry {
    let label = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let detail = path
        .parent()
        .map(|folder| home_relative(folder, home).display().to_string())
        .unwrap_or_default();
    Entry {
        label,
        detail,
        container: None,
        hint: None,
        target: Target::File(path),
    }
}

/// The catalog objects every data source's explorer has loaded, and those the servers found,
/// each once, sorted by name so equal matches keep a steady order. System objects are left out,
/// as the explorer hides them.
fn objects(
    data_sources: &[DataSourceEntry],
    found_on_server: Vec<(DataSourceId, &CatalogNode)>,
) -> Vec<Entry> {
    let loaded = data_sources.iter().flat_map(|entry| {
        entry
            .catalog
            .loaded_nodes()
            .map(|node| (entry.data_source.id, node))
    });
    let mut seen = HashSet::new();
    let mut objects: Vec<Entry> = loaded
        .chain(found_on_server)
        .filter(|(_, node)| !node.system)
        .filter(|(id, node)| seen.insert((*id, node.path.clone())))
        .filter_map(|(id, node)| {
            let entry = data_sources
                .iter()
                .find(|entry| entry.data_source.id == id)?;
            object_entry(entry, node)
        })
        .collect();
    objects.sort_by(|a, b| (&a.label, &a.detail).cmp(&(&b.label, &b.detail)));
    objects
}

fn object_entry(source: &DataSourceEntry, node: &CatalogNode) -> Option<Entry> {
    let kind = node.kind()?;
    let label = object_label(kind)?;
    let language = QueryLanguage::from(source.data_source.config.driver());
    let holds_rows = matches!(
        kind,
        NodeKind::Table | NodeKind::View | NodeKind::MaterializedView
    ) && language.dialect().is_some();
    let read_whole = matches!(kind, NodeKind::Collection | NodeKind::SearchIndex)
        || language.read_all(&node.path).is_some();
    let segments = node.path.segments();
    let above = segments.split_last().map_or(&[][..], |(_, above)| above);
    let places = above
        .iter()
        .filter(|segment| !matches!(segment.kind, NodeKind::Folder(_)))
        .map(|segment| segment.name.as_str());
    let detail = std::iter::once(source.data_source.name.as_str())
        .chain(places)
        .collect::<Vec<_>>()
        .join(" \u{203a} ");
    let container = above
        .iter()
        .rev()
        .find(|segment| matches!(segment.kind, NodeKind::Schema | NodeKind::Database))
        .map(|segment| segment.name.clone());
    Some(Entry {
        label: node.label.clone(),
        detail,
        container,
        hint: None,
        target: Target::Object(CatalogObject {
            data_source: source.data_source.id,
            path: node.path.clone(),
            label,
            opens_data: holds_rows || read_whole,
            has_definition: node.has_definition,
        }),
    })
}
