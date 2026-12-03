//! What Quick open can list, gathered from the app's state into plain rows.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use dbrover_core::{DataSourceId, ProjectId};
use dbrover_store::{Project, QueryTree, ReportName, home_relative};
use serde::{Deserialize, Serialize};

use egui::KeyboardShortcut;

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
            Self::DataSource => "data source",
            Self::Project => "project",
            Self::Command => "command",
        }
    }
}

/// What opening a row acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Tab(Tab),
    File(PathBuf),
    Report(ReportName),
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
            Self::DataSource(_) => Kind::DataSource,
            Self::Project(_) => Kind::Project,
            Self::Command(_) => Kind::Command,
        }
    }

    /// What ↵ and ⌥↵ do on the row, for the footer; `None` where the key does nothing.
    pub fn keys(&self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Tab(_) => ("bring to front", None),
            Self::File(_) => ("open", Some("open beside")),
            Self::Report(_) => ("open", None),
            Self::DataSource(_) => ("show in explorer", Some("new console")),
            Self::Project(_) => ("show in explorer", None),
            Self::Command(_) => ("run", None),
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
    /// This machine's home folder, shown as `~` in the files' folders.
    pub home: Option<&'a Path>,
}

/// Every row Quick open can list besides commands: tabs, the query folders' files and the
/// recent files (each file once), reports, data sources and projects.
pub fn index(sources: Sources<'_>) -> Vec<Entry> {
    let tabs = sources.tabs.into_iter().map(|(tab, title)| Entry {
        label: title,
        detail: String::new(),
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
        hint: None,
        target: Target::Report(listed.name.clone()),
    });
    let data_sources = sources.data_sources.iter().map(|entry| Entry {
        label: entry.data_source.name.clone(),
        detail: entry.data_source.config.driver().display_name().to_owned(),
        hint: None,
        target: Target::DataSource(entry.data_source.id),
    });
    let projects = sources.projects.iter().map(|project| Entry {
        label: project.name.clone(),
        detail: Kind::Project.label().to_owned(),
        hint: None,
        target: Target::Project(project.id),
    });
    tabs.chain(files)
        .chain(reports)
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
        hint: None,
        target: Target::File(path),
    }
}
