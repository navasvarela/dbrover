//! Every setting the tab shows: where it belongs, what it is called, and what a search finds it
//! by. The tab lays them out from this list, so a setting added here shows in its category and
//! in search results alike.

use std::borrow::Cow;

use dbrover_sql::LintRule;

use dbrover_dump::Program;

use super::report_defaults::ReportDefault;
use crate::icons;
use crate::mcp_settings::{self, Permission};

/// A page of the tab made of settings' rows, listed in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    Appearance,
    Editor,
    Grid,
    ValuePanel,
    History,
    Activity,
    DataSearch,
    Dumps,
    Reports,
    Mcp,
    Updates,
    Files,
}

impl Category {
    pub const ALL: [Self; 12] = [
        Self::Appearance,
        Self::Editor,
        Self::Grid,
        Self::ValuePanel,
        Self::History,
        Self::Activity,
        Self::DataSearch,
        Self::Dumps,
        Self::Reports,
        Self::Mcp,
        Self::Updates,
        Self::Files,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
            Self::Grid => "Grid",
            Self::ValuePanel => "Value panel",
            Self::History => "Query history",
            Self::Activity => "Server activity",
            Self::DataSearch => "Data search",
            Self::Dumps => "Dumps",
            Self::Reports => "Reports",
            Self::Mcp => "MCP",
            Self::Updates => "Updates",
            Self::Files => "Files",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Appearance => icons::PALETTE,
            Self::Editor => icons::CODE,
            Self::Grid => icons::TABLE,
            Self::ValuePanel => icons::MAP_TRIFOLD,
            Self::History => icons::CLOCK_COUNTER_CLOCKWISE,
            Self::Activity => icons::PULSE,
            Self::DataSearch => icons::MAGNIFYING_GLASS,
            Self::Dumps => icons::DOWNLOAD_SIMPLE,
            Self::Reports => icons::CLIPBOARD_TEXT,
            Self::Mcp => icons::PLUGS_CONNECTED,
            Self::Updates => icons::ARROWS_CLOCKWISE,
            Self::Files => icons::FOLDER_SIMPLE,
        }
    }

    /// The line under the page's title.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Appearance => "How DbRover looks.",
            Self::Editor => {
                "The keys the editors take, how SQL is formatted, and what the console checks \
                 while you type."
            }
            Self::Grid => "What a result's grid keeps of each value.",
            Self::ValuePanel => "What the value panel's map draws behind shapes.",
            Self::History => "How long the query history keeps what ran.",
            Self::Activity => "How often a Server activity tab reads its server's sessions.",
            Self::DataSearch => "How long Search data spends on each table, and what it reads.",
            Self::Dumps => {
                "The programs Dump and Restore run. Left empty, DbRover finds them where \
                 installers put them."
            }
            Self::Reports => {
                "The limits every report runs under unless its file sets its own, and the runs \
                 kept."
            }
            Self::Mcp => {
                "What MCP clients may do in a project that doesn't say otherwise. Servers \
                 already running keep what they started with."
            }
            Self::Updates => "Whether DbRover looks for a new release.",
            Self::Files => "Where DbRover keeps your settings.",
        }
    }
}

/// Where a setting is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedIn {
    /// `settings.toml`, which Reload reads again after editing it by hand.
    Settings,
    /// `projects.toml`, which DbRover reads again by itself when it changes.
    Projects,
    /// egui's own memory, with the window's layout: the theme.
    WindowLayout,
    /// The data folder, as DbRover quits: the settings folder's choice.
    DataFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Theme,
    /// The editors take Vim's keys (W21i).
    Vim,
    /// Vim's unnamed register is the system clipboard.
    VimSystemClipboard,
    /// The line numbers count from the cursor's line.
    RelativeLineNumbers,
    KeywordCase,
    IndentWidth,
    AskDatabase,
    Lint(LintRule),
    /// How much of each binary value a result's cell keeps (W19).
    KeptInGrid,
    /// How much of a longer value the value panel reads again (W19).
    ReadForPanel,
    /// What the value panel's map draws behind geographic shapes (W19g).
    MapBackground,
    HistoryAge,
    HistoryCount,
    ActivityRefresh,
    SearchTimeLimit,
    SearchRows,
    SearchViews,
    /// A dump program's path, set by hand (W17).
    DumpProgram(Program),
    Report(ReportDefault),
    CheckForUpdates,
    /// What MCP clients may do in a project that doesn't say otherwise.
    McpPermission(Permission),
    McpRowLimit,
    McpTimeout,
    McpSchemas,
    SettingsFolder,
}

impl Setting {
    /// Every setting, in the order the pages show them.
    pub fn all() -> Vec<Self> {
        let mut settings = vec![
            Self::Theme,
            Self::Vim,
            Self::VimSystemClipboard,
            Self::RelativeLineNumbers,
            Self::KeywordCase,
            Self::IndentWidth,
            Self::AskDatabase,
        ];
        settings.extend(LintRule::ALL.into_iter().map(Self::Lint));
        settings.extend([
            Self::KeptInGrid,
            Self::ReadForPanel,
            Self::MapBackground,
            Self::HistoryAge,
            Self::HistoryCount,
            Self::ActivityRefresh,
            Self::SearchTimeLimit,
            Self::SearchRows,
            Self::SearchViews,
        ]);
        settings.extend(Program::ALL.into_iter().map(Self::DumpProgram));
        settings.extend(ReportDefault::ALL.into_iter().map(Self::Report));
        settings.extend(Permission::ALL.into_iter().map(Self::McpPermission));
        settings.extend([
            Self::McpRowLimit,
            Self::McpTimeout,
            Self::McpSchemas,
            Self::CheckForUpdates,
            Self::SettingsFolder,
        ]);
        settings
    }

    /// Where a change to it is written, which the page names at its foot.
    pub fn saved_in(self) -> SavedIn {
        match self {
            Self::Theme => SavedIn::WindowLayout,
            Self::McpPermission(_) | Self::McpRowLimit | Self::McpTimeout | Self::McpSchemas => {
                SavedIn::Projects
            }
            Self::SettingsFolder => SavedIn::DataFolder,
            _ => SavedIn::Settings,
        }
    }

    pub fn category(self) -> Category {
        match self {
            Self::Theme => Category::Appearance,
            Self::Vim
            | Self::VimSystemClipboard
            | Self::RelativeLineNumbers
            | Self::KeywordCase
            | Self::IndentWidth
            | Self::AskDatabase
            | Self::Lint(_) => Category::Editor,
            Self::KeptInGrid | Self::ReadForPanel => Category::Grid,
            Self::MapBackground => Category::ValuePanel,
            Self::HistoryAge | Self::HistoryCount => Category::History,
            Self::ActivityRefresh => Category::Activity,
            Self::SearchTimeLimit | Self::SearchRows | Self::SearchViews => Category::DataSearch,
            Self::DumpProgram(_) => Category::Dumps,
            Self::Report(_) => Category::Reports,
            Self::McpPermission(_) | Self::McpRowLimit | Self::McpTimeout | Self::McpSchemas => {
                Category::Mcp
            }
            Self::CheckForUpdates => Category::Updates,
            Self::SettingsFolder => Category::Files,
        }
    }

    /// The caption of the card it is in: settings with the same one share a card.
    pub fn section(self) -> &'static str {
        match self {
            Self::Theme => "Colours",
            Self::Vim | Self::VimSystemClipboard => "Vim mode",
            Self::RelativeLineNumbers => "Line numbers",
            Self::KeywordCase | Self::IndentWidth => "SQL formatting",
            Self::AskDatabase | Self::Lint(_) => "Problems while typing",
            Self::KeptInGrid | Self::ReadForPanel => "Binary values",
            Self::MapBackground => "Map",
            Self::HistoryAge | Self::HistoryCount => "Keeping statements",
            Self::ActivityRefresh => "Refreshing",
            Self::SearchTimeLimit | Self::SearchRows | Self::SearchViews => "Each table",
            Self::DumpProgram(_) => "Programs",
            Self::Report(default) => default.section(),
            Self::McpPermission(_) => "What MCP clients may do",
            Self::McpRowLimit | Self::McpTimeout | Self::McpSchemas => "Limits",
            Self::CheckForUpdates => "New releases",
            Self::SettingsFolder => "Location",
        }
    }

    pub fn title(self) -> Cow<'static, str> {
        match self {
            Self::Theme => "Theme".into(),
            Self::Vim => "Use Vim's keys in the editors".into(),
            Self::VimSystemClipboard => "Yank to and put from the system clipboard".into(),
            Self::RelativeLineNumbers => "Number lines from the cursor's line".into(),
            Self::KeywordCase => "Keywords".into(),
            Self::IndentWidth => "Indent".into(),
            Self::AskDatabase => "Ask the database to prepare statements".into(),
            Self::Lint(rule) => rule.description().into(),
            Self::KeptInGrid => "Keep in each cell up to".into(),
            Self::ReadForPanel => "Read for the value panel up to".into(),
            Self::MapBackground => "Map background".into(),
            Self::HistoryAge => "Keep statements for".into(),
            Self::HistoryCount => "Keep per data source".into(),
            Self::ActivityRefresh => "Read a new tab".into(),
            Self::SearchTimeLimit => "Give up on a table after".into(),
            Self::SearchRows => "Rows shown per table".into(),
            Self::SearchViews => "Search views as well as tables".into(),
            Self::DumpProgram(program) => program.name().into(),
            Self::Report(default) => default.title().into(),
            Self::CheckForUpdates => "Check for a new release when DbRover starts".into(),
            Self::McpPermission(permission) => permission.title().into(),
            Self::McpRowLimit => "Row limit".into(),
            Self::McpTimeout => "Statement timeout".into(),
            Self::McpSchemas => "Schemas".into(),
            Self::SettingsFolder => "Settings folder".into(),
        }
    }

    pub fn description(self) -> Option<Cow<'static, str>> {
        let text: Cow<'static, str> = match self {
            Self::Theme => "The View menu switches it too.".into(),
            Self::Vim => {
                "Normal, insert and visual mode, in consoles and reports. Code › Vim mode \
                 switches it too. On Linux and Windows the keymap's Ctrl keys come first: \
                 unbind one in keymap.toml to give it to Vim."
                    .into()
            }
            Self::VimSystemClipboard => {
                "As Vim's clipboard=unnamedplus. \"+ and \"* reach the clipboard either way.".into()
            }
            Self::RelativeLineNumbers => {
                "The cursor's line shows its own number, as with Vim's relativenumber.".into()
            }
            Self::KeywordCase => "How Format SQL writes keywords.".into(),
            Self::IndentWidth => return None,
            Self::AskDatabase => "In connected consoles. Nothing runs.".into(),
            Self::Lint(rule) => format!("Rule {}", rule.id()).into(),
            Self::KeptInGrid => {
                "Longer images and blobs show what they are and their size; the value panel \
                 reads them again by the row's key. Applies to the next run."
                    .into()
            }
            Self::ReadForPanel => {
                "A longer value shows its start, and Save… saves only that.".into()
            }
            Self::MapBackground => {
                "Tiles are fetched from that server for the area on screen, so the server learns \
                 which part of the world you look at. Only WGS 84 and Web Mercator shapes are \
                 placed on it."
                    .into()
            }
            Self::HistoryAge => {
                "Older statements are deleted at start-up and when this changes.".into()
            }
            Self::HistoryCount => return None,
            Self::ActivityRefresh => {
                "Only while the tab is shown. Its toolbar changes it for that tab alone.".into()
            }
            Self::SearchTimeLimit => {
                "A table that takes longer is listed with Retry, and the search goes on.".into()
            }
            Self::SearchRows => "A table with more says so; Open all reads them all.".into(),
            Self::SearchViews => {
                "Views read their tables again, often with joins, so they're left out unless \
                 this is on."
                    .into()
            }
            Self::DumpProgram(Program::PgDump) => {
                "A path typed here is trusted to run; one in a copied or synced settings.toml \
                 runs only once set here again."
                    .into()
            }
            Self::DumpProgram(_) => return None,
            Self::Report(default) => default.description().into(),
            Self::CheckForUpdates => {
                "Asks GitHub once per start. Help › Check for updates works either way.".into()
            }
            Self::McpPermission(permission) => permission.meaning().into(),
            Self::McpRowLimit => mcp_settings::ROW_LIMIT_MEANING.into(),
            Self::McpTimeout => mcp_settings::TIMEOUT_MEANING.into(),
            Self::McpSchemas => mcp_settings::SCHEMAS_MEANING.into(),
            Self::SettingsFolder => {
                "Your data sources, projects, consoles and own files. A change applies when \
                 DbRover restarts."
                    .into()
            }
        };
        Some(text)
    }

    /// Words a search finds the setting by, besides those it shows.
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Theme => &["dark", "light", "system", "colour", "color"],
            Self::Vim => &["vim", "modal", "keys", "keybindings", "normal", "insert"],
            Self::VimSystemClipboard => &["vim", "clipboard", "register", "copy", "paste"],
            Self::RelativeLineNumbers => &["relative", "gutter", "vim", "relativenumber"],
            Self::KeywordCase => &["format", "upper", "lower", "case"],
            Self::IndentWidth => &["format", "spaces", "width"],
            Self::AskDatabase | Self::Lint(_) => &["lint", "check", "warning"],
            Self::MapBackground => &[
                "map",
                "basemap",
                "tiles",
                "openstreetmap",
                "geometry",
                "gis",
                "network",
            ],
            Self::KeptInGrid | Self::ReadForPanel => &[
                "grid", "blob", "bytes", "binary", "image", "bytea", "hex", "limit", "memory",
            ],
            Self::HistoryAge | Self::HistoryCount => &["history", "delete", "limit", "prune"],
            Self::ActivityRefresh => &[
                "activity",
                "sessions",
                "processes",
                "locks",
                "kill",
                "refresh",
                "interval",
            ],
            Self::SearchTimeLimit => &["search", "find", "data", "timeout", "limit"],
            Self::SearchRows => &["search", "find", "data", "rows", "limit"],
            Self::SearchViews => &["search", "find", "data", "views"],
            Self::DumpProgram(_) => &[
                "dump",
                "restore",
                "backup",
                "pg_dump",
                "mysqldump",
                "program",
                "path",
            ],
            Self::Report(_) => &["report", "limit", "default", "guardrail"],
            Self::CheckForUpdates => &["update", "release", "version"],
            Self::McpPermission(_) => &["mcp", "agent", "assistant", "permissions", "allow"],
            Self::McpRowLimit => &["mcp", "agent", "assistant", "rows", "max_rows"],
            Self::McpTimeout => &["mcp", "agent", "assistant", "statement_timeout"],
            Self::McpSchemas => &["mcp", "agent", "assistant", "allow", "list"],
            Self::SettingsFolder => &["folder", "config", "directory", "sync", "dotfiles"],
        }
    }

    /// Whether every word of `query` is in what the setting shows or is found by, ignoring
    /// case.
    pub fn matches(self, query: &str) -> bool {
        super::search::has_every_word(&self.search_text(), query)
    }

    fn search_text(self) -> String {
        let mut parts = vec![
            self.title(),
            self.section().into(),
            self.category().title().into(),
        ];
        parts.extend(self.description());
        parts.extend(self.keywords().iter().map(|&word| Cow::Borrowed(word)));
        if let Self::Report(default) = self {
            parts.push(default.key().into());
        }
        parts.join(" ").to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_settings_by_any_word_they_show_or_are_known_by() {
        let found = |query: &str| -> Vec<Setting> {
            Setting::all()
                .into_iter()
                .filter(|setting| setting.matches(query))
                .collect()
        };

        assert_eq!(found("DARK"), [Setting::Theme]);
        assert_eq!(
            found("vim"),
            [
                Setting::Vim,
                Setting::VimSystemClipboard,
                Setting::RelativeLineNumbers
            ]
        );
        assert_eq!(found("clipboard"), [Setting::VimSystemClipboard]);
        assert_eq!(found("indent"), [Setting::IndentWidth]);
        assert_eq!(
            found("history delete"),
            [Setting::HistoryAge, Setting::HistoryCount]
        );
        assert_eq!(
            found("timeout"),
            [
                Setting::SearchTimeLimit,
                Setting::Report(ReportDefault::SourceTimeout),
                Setting::Report(ReportDefault::CombineTimeout),
                Setting::Report(ReportDefault::RunTimeout),
                Setting::Report(ReportDefault::StallTimeout),
                Setting::McpTimeout
            ]
        );
        assert_eq!(
            found("memory_limit"),
            [Setting::Report(ReportDefault::MemoryLimit)]
        );
        assert!(found("no such setting").is_empty());
        assert_eq!(
            found("").len(),
            Setting::all().len(),
            "an empty query hides none"
        );
    }

    #[test]
    fn every_category_has_a_setting() {
        for category in Category::ALL {
            assert!(
                Setting::all()
                    .iter()
                    .any(|setting| setting.category() == category),
                "{category:?}"
            );
        }
    }
}
