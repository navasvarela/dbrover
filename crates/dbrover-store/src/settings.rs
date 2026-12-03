//! `settings.toml`: preferences that aren't key bindings, such as how SQL is formatted. The
//! app's Settings window writes it; it can also be edited by hand.

use std::io;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dbrover_core::{ByteSize, KeptInGrid};
use serde::{Deserialize, Serialize};

use crate::file_version::{
    CheckedWrite, FileVersion, Snapshot, read_versioned, write_if_unchanged,
};
use crate::in_place::{Header, InPlaceError, edit_in_place};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub format: FormatSettings,
    pub lint: LintSettings,
    pub updates: UpdateSettings,
    pub history: HistorySettings,
    pub reports: ReportSettings,
    pub explorer: ExplorerSettings,
    pub activity: ActivitySettings,
    pub data_search: DataSearchSettings,
    pub dumps: DumpSettings,
    pub grid: GridSettings,
    pub value_panel: ValuePanelSettings,
    pub editor: EditorSettings,
}

/// How the code editors take keys and number lines (W21i, `docs/editor-ergonomics.md`). Each
/// key is written only when it is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EditorSettings {
    /// The editors take Vim's keys: normal, insert and visual mode.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub vim: bool,
    /// Vim's unnamed register is the system clipboard, as with Vim's `clipboard=unnamedplus`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub vim_system_clipboard: bool,
    /// The line numbers count from the cursor's line, as with Vim's `relativenumber`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub relative_line_numbers: bool,
}

/// What a result's grid holds (W19, `docs/value-viewers.md`). Each key is written only when it
/// differs from DbRover's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GridSettings {
    /// How much of each binary value a cell keeps. Unset for DbRover's default,
    /// [`KeptInGrid::DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_in_grid: Option<ByteSize>,
    /// How much of a longer value the value panel reads again by its row's key. Unset for
    /// DbRover's default, [`GridSettings::DEFAULT_READ_FOR_PANEL`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_for_panel: Option<ByteSize>,
}

impl GridSettings {
    /// 64 MiB: a large photo or document whole, while a page of a hex view stays a page.
    pub const DEFAULT_READ_FOR_PANEL: ByteSize = ByteSize(64 << 20);

    pub fn read_for_panel(self) -> usize {
        let size = self.read_for_panel.unwrap_or(Self::DEFAULT_READ_FOR_PANEL);
        usize::try_from(size.0).unwrap_or(usize::MAX)
    }

    pub fn kept_in_grid(self) -> KeptInGrid {
        self.kept_in_grid
            .and_then(|size| usize::try_from(size.0).ok())
            .map_or(KeptInGrid::DEFAULT, KeptInGrid::new)
    }
}

/// The value panel's map (W19g, `docs/value-viewers.md`, "The basemap, when asked").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ValuePanelSettings {
    /// What the map draws behind geographic shapes; nothing unless chosen.
    #[serde(skip_serializing_if = "MapBackground::is_none")]
    pub map_background: MapBackground,
}

/// What the value panel's map draws behind geographic shapes. Any choice but [`None`] fetches
/// tiles from a server, which learns which part of the world is looked at.
///
/// [`None`]: MapBackground::None
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapBackground {
    /// Plain axes: nothing is fetched.
    #[default]
    None,
    /// OpenStreetMap's standard tiles, with their attribution.
    #[serde(rename = "openstreetmap")]
    OpenStreetMap,
    /// A tile server of one's own: a URL with `{z}`, `{x}` and `{y}`, and the attribution its
    /// terms ask for.
    TileServer { url: String, attribution: String },
}

impl MapBackground {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// How the SQL formatter writes statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FormatSettings {
    pub keyword_case: KeywordCase,
    /// Spaces per indentation level.
    pub indent_width: u8,
}

impl Default for FormatSettings {
    fn default() -> Self {
        Self {
            keyword_case: KeywordCase::Upper,
            indent_width: 4,
        }
    }
}

/// What the console checks while typing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LintSettings {
    /// Ids of the lint rules switched off. Kept as written; the app reports ids it doesn't
    /// know.
    pub disabled: Vec<String>,
    /// Whether a connected console asks its database to prepare (never run) its statements.
    pub ask_database: bool,
}

impl Default for LintSettings {
    fn default() -> Self {
        Self {
            disabled: Vec::new(),
            ask_database: true,
        }
    }
}

/// Whether DbRover looks for newer releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateSettings {
    /// Ask GitHub for the newest release once each time DbRover starts. Help › Check for
    /// updates works either way.
    pub check_on_start: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check_on_start: true,
        }
    }
}

/// How long the query history keeps statements. Both limits apply when both are set; with
/// neither, as by default, nothing is ever deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistorySettings {
    /// Statements older than this many days go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age_days: Option<NonZeroU32>,
    /// Only the newest this many statements of each data source stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_per_data_source: Option<NonZeroU32>,
}

/// How a Server activity tab refreshes (W15, `docs/server-activity.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ActivitySettings {
    /// Seconds between reads in a newly opened tab; 0 opens it paused. Unset for DbRover's
    /// default, [`ActivitySettings::DEFAULT_REFRESH_SECONDS`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_seconds: Option<u32>,
}

impl ActivitySettings {
    /// Quick enough to watch a lock clear, slow enough that watching costs the server little.
    pub const DEFAULT_REFRESH_SECONDS: u32 = 5;

    /// How often a new tab reads; `None` when it opens paused.
    pub fn refresh(self) -> Option<std::time::Duration> {
        let seconds = self
            .refresh_seconds
            .unwrap_or(Self::DEFAULT_REFRESH_SECONDS);
        (seconds > 0).then(|| std::time::Duration::from_secs(u64::from(seconds)))
    }
}

/// What a data search starts with (W16, `docs/data-search.md`). Each key is written only when
/// it differs from DbRover's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DataSearchSettings {
    /// How long one table may take, in seconds; 0 for no limit. Unset for DbRover's default,
    /// [`DataSearchSettings::DEFAULT_TABLE_SECONDS`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_seconds: Option<u32>,
    /// The most rows shown from one table. Unset for DbRover's default,
    /// [`DataSearchSettings::DEFAULT_ROWS_PER_TABLE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_per_table: Option<NonZeroU32>,
    /// Whether a new search reads views too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub include_views: bool,
}

impl DataSearchSettings {
    /// Long enough for an indexed or small table on a busy server, short enough that a table
    /// read whole from disk is left for a Retry rather than holding up the rest.
    pub const DEFAULT_TABLE_SECONDS: u32 = 15;
    /// Enough to see what a table holds; few enough that a search of a thousand tables stays
    /// small in memory.
    pub const DEFAULT_ROWS_PER_TABLE: u32 = 100;
    /// The most rows per table the setting allows, to keep a search's results in memory.
    pub const MAX_ROWS_PER_TABLE: u32 = 1_000;

    /// Seconds one table may take; `None` for no limit.
    pub fn table_limit_seconds(self) -> Option<u32> {
        let seconds = self.table_seconds.unwrap_or(Self::DEFAULT_TABLE_SECONDS);
        (seconds > 0).then_some(seconds)
    }

    /// The rows shown per table, within the allowed range.
    pub fn rows(self) -> u32 {
        self.rows_per_table
            .map_or(Self::DEFAULT_ROWS_PER_TABLE, NonZeroU32::get)
            .min(Self::MAX_ROWS_PER_TABLE)
    }
}

/// Dump and restore (W17, `docs/dump-restore.md`): the programs set by hand, which win over
/// every copy DbRover finds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DumpSettings {
    /// A program's path by its key (`pg_dump`, `pg_restore`, `psql`, `mysqldump`, `mysql`,
    /// `mariadb_dump`, `mariadb`), as `[dumps.programs]` writes it. A path runs only once it
    /// is trusted, so a copied or synced settings folder brings no program that runs.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub programs: std::collections::BTreeMap<String, std::path::PathBuf>,
}

/// What the explorer lists besides data sources.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExplorerSettings {
    /// Folders of `.sql` files listed under **Query folders**, in the order added. Folders
    /// under the home folder are written as `~/…` ([`crate::home_relative`]), so a synced
    /// settings folder brings the list to another machine; one missing there is still listed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub query_folders: Vec<PathBuf>,
}

/// The defaults of every report's limits, which a report's file overrides key by key, and how
/// many runs of each report the history keeps (`docs/reporting.md`, "Settings › Reports").
/// Each is `None` until changed, for DbRover's own default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReportSettings {
    /// The rows a source may return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rows: Option<NonZeroU64>,
    /// The bytes of values a source may return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<ByteSize>,
    /// How long a source's statements may run.
    #[serde(skip_serializing_if = "Option::is_none", with = "written_duration")]
    pub source_timeout: Option<Duration>,
    /// The memory the run's DuckDB holds before it spills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_limit: Option<ByteSize>,
    /// What the run's DuckDB may spill to disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_temp_size: Option<ByteSize>,
    /// The threads the run's DuckDB runs on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threads: Option<NonZeroU32>,
    /// How long the combine query may run.
    #[serde(skip_serializing_if = "Option::is_none", with = "written_duration")]
    pub combine_timeout: Option<Duration>,
    /// The bytes of values an output may write.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_size: Option<ByteSize>,
    /// How long a whole run may take.
    #[serde(skip_serializing_if = "Option::is_none", with = "written_duration")]
    pub run_timeout: Option<Duration>,
    /// The most disk a run's folders may hold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_disk: Option<ByteSize>,
    /// How long a run may go without progress before it is stopped as stuck.
    #[serde(skip_serializing_if = "Option::is_none", with = "written_duration")]
    pub stall_timeout: Option<Duration>,
    /// What a stopped run must have read to keep its work folder, so it can resume.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumable_above: Option<ByteSize>,
    /// The most every kept work folder may hold together, past which the oldest go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_runs_total: Option<ByteSize>,
    /// Whether a long run keeps the machine from sleeping; `None` for yes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_awake: Option<bool>,
    /// Where each run's work folder goes, its DuckDB's file and what DuckDB spills, instead of
    /// the data folder's `report-runs`: a roomier disk, say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_folder: Option<PathBuf>,
    /// How many runs of each report the history keeps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_kept: Option<NonZeroU32>,
}

/// A duration as a report file writes one, `"10m"` or `"1h 30m"`, so `[reports]` reads like the
/// keys it sets defaults for. Zero is refused: no time limit means anything at zero.
mod written_duration {
    use std::time::Duration;

    use jiff::SignedDuration;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        duration: &Option<Duration>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match duration.map(SignedDuration::try_from) {
            Some(Ok(duration)) => serializer.collect_str(&format_args!("{duration:#}")),
            Some(Err(error)) => Err(serde::ser::Error::custom(error)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Duration>, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse::<SignedDuration>()
            .ok()
            .and_then(|duration| Duration::try_from(duration).ok())
            .filter(|duration| !duration.is_zero())
            .map(Some)
            .ok_or_else(|| {
                serde::de::Error::custom(format!(
                    "{text:?} isn't a duration such as \"30s\" or \"10m\""
                ))
            })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeywordCase {
    #[default]
    Upper,
    Lower,
    /// As typed.
    Preserve,
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not a valid settings file", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("could not write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not write the settings into {}", path.display())]
    Edit {
        path: PathBuf,
        #[source]
        source: InPlaceError,
    },
    /// Another program wrote the file between DbRover reading it and writing it back.
    #[error("{} changed on disk while it was being saved", path.display())]
    ChangedWhileSaving { path: PathBuf },
}

#[derive(Debug, Clone)]
pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The settings in the file; a missing file, or a setting it leaves out, means the
    /// default.
    ///
    /// # Errors
    ///
    /// [`SettingsError::Read`] or [`SettingsError::Parse`] if the file exists but can't be
    /// used.
    pub fn load(&self) -> Result<Settings, SettingsError> {
        self.read().map(|snapshot| snapshot.value)
    }

    /// The settings with the file's version, to [`write_over`](Self::write_over) later.
    ///
    /// # Errors
    ///
    /// As [`load`](Self::load).
    pub fn read(&self) -> Result<Snapshot<Settings>, SettingsError> {
        let read = read_versioned(&self.path).map_err(|source| SettingsError::Read {
            path: self.path.clone(),
            source,
        })?;
        let settings = match &read.text {
            Some(text) => toml::from_str(text).map_err(|source| SettingsError::Parse {
                path: self.path.clone(),
                source,
            })?,
            None => Settings::default(),
        };
        Ok(Snapshot::new(read, settings))
    }

    /// Writes `settings` over the file `read` came from, changing only the settings that
    /// differ from `read`'s, and returns its new version. Comments and order are kept.
    ///
    /// # Errors
    ///
    /// [`SettingsError::ChangedWhileSaving`] if the file is no longer what `read` holds, and
    /// [`SettingsError::Write`] if it can't be written.
    pub fn write_over(
        &self,
        read: &Snapshot<Settings>,
        settings: &Settings,
    ) -> Result<FileVersion, SettingsError> {
        let text = edit_in_place(read.text.as_deref(), &read.value, settings, &Header::NONE)
            .map_err(|source| SettingsError::Edit {
                path: self.path.clone(),
                source,
            })?;
        let written = write_if_unchanged(&self.path, read.version, &text).map_err(|source| {
            SettingsError::Write {
                path: self.path.clone(),
                source,
            }
        })?;
        match written {
            CheckedWrite::Written(version) => Ok(version),
            CheckedWrite::ChangedOnDisk(_) => Err(SettingsError::ChangedWhileSaving {
                path: self.path.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_or_setting_means_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path().join("settings.toml"));
        assert_eq!(file.load().unwrap(), Settings::default());

        std::fs::write(file.path(), "[format]\nkeyword_case = \"lower\"\n").unwrap();

        let settings = file.load().unwrap();
        assert_eq!(settings.format.keyword_case, KeywordCase::Lower);
        assert_eq!(settings.format.indent_width, 4);
        assert!(settings.updates.check_on_start);
        assert_eq!(settings.history, HistorySettings::default());

        std::fs::write(file.path(), "[history]\nmax_per_data_source = 0\n").unwrap();
        assert!(
            matches!(file.load(), Err(SettingsError::Parse { .. })),
            "keeping none of the history is a mistake, not a setting"
        );
    }

    #[test]
    fn reads_the_map_background_as_written_by_hand() {
        let cases = [
            ("", MapBackground::None),
            (
                "[value_panel]\nmap_background = \"openstreetmap\"\n",
                MapBackground::OpenStreetMap,
            ),
            (
                "[value_panel.map_background.tile_server]\n\
                 url = \"https://tiles.example.com/{z}/{x}/{y}.png\"\nattribution = \"© Example\"\n",
                MapBackground::TileServer {
                    url: "https://tiles.example.com/{z}/{x}/{y}.png".to_owned(),
                    attribution: "© Example".to_owned(),
                },
            ),
        ];
        for (text, background) in cases {
            let settings: Settings = toml::from_str(text).unwrap();
            assert_eq!(settings.value_panel.map_background, background, "{text}");
        }
    }

    #[test]
    fn reads_how_much_of_a_binary_value_the_grid_keeps() {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path().join("settings.toml"));
        assert_eq!(
            file.load().unwrap().grid.kept_in_grid(),
            KeptInGrid::DEFAULT
        );

        std::fs::write(file.path(), "[grid]\nkept_in_grid = \"1 MiB\"\n").unwrap();
        assert_eq!(
            file.load().unwrap().grid.kept_in_grid(),
            KeptInGrid::new(1 << 20)
        );
    }

    #[test]
    fn reads_the_reports_defaults_as_a_report_file_writes_them() {
        let cases = [
            ("", Some(ReportSettings::default())),
            (
                "[reports]\nmax_bytes = \"500 MB\"\nrun_timeout = \"1h 30m\"\nthreads = 4\n",
                Some(ReportSettings {
                    max_bytes: Some(ByteSize(500_000_000)),
                    run_timeout: Some(Duration::from_secs(90 * 60)),
                    threads: NonZeroU32::new(4),
                    ..ReportSettings::default()
                }),
            ),
            (
                "[reports]\nmax_size = 1048576\n",
                Some(ReportSettings {
                    max_size: Some(ByteSize(1 << 20)),
                    ..ReportSettings::default()
                }),
            ),
            (
                "[reports]\nmax_disk = \"50 GiB\"\nwork_folder = \"/Volumes/Big/runs\"\n\
                 stall_timeout = \"30m\"\nkeep_awake = false\n",
                Some(ReportSettings {
                    max_disk: Some(ByteSize(50 << 30)),
                    stall_timeout: Some(Duration::from_secs(30 * 60)),
                    keep_awake: Some(false),
                    work_folder: Some(PathBuf::from("/Volumes/Big/runs")),
                    ..ReportSettings::default()
                }),
            ),
            (
                "[reports]\nresumable_above = \"200 MiB\"\nkept_runs_total = \"80 GiB\"\n",
                Some(ReportSettings {
                    resumable_above: Some(ByteSize(200 << 20)),
                    kept_runs_total: Some(ByteSize(80 << 30)),
                    ..ReportSettings::default()
                }),
            ),
            ("[reports]\nmax_disk = \"0 GiB\"\n", None),
            ("[reports]\nmax_rows = 0\n", None),
            ("[reports]\nmemory_limit = \"0 GiB\"\n", None),
            ("[reports]\ncombine_timeout = \"0s\"\n", None),
            ("[reports]\nsource_timeout = \"soon\"\n", None),
            ("[reports]\ntimeout = \"10m\"\n", None),
        ];
        for (text, reports) in cases {
            let read = toml::from_str::<Settings>(text)
                .ok()
                .map(|settings| settings.reports);
            assert_eq!(read, reports, "{text:?}");
        }
    }

    #[test]
    fn saves_and_reads_back_and_rejects_unknown_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path().join("settings.toml"));
        let settings = Settings {
            format: FormatSettings {
                keyword_case: KeywordCase::Preserve,
                indent_width: 2,
            },
            lint: LintSettings {
                disabled: vec!["null-comparison".to_owned()],
                ask_database: false,
            },
            updates: UpdateSettings {
                check_on_start: false,
            },
            history: HistorySettings {
                max_age_days: NonZeroU32::new(90),
                max_per_data_source: None,
            },
            reports: ReportSettings {
                max_rows: NonZeroU64::new(5_000_000),
                memory_limit: Some(ByteSize(4 << 30)),
                source_timeout: Some(Duration::from_secs(45 * 60)),
                runs_kept: NonZeroU32::new(50),
                ..ReportSettings::default()
            },
            explorer: ExplorerSettings {
                query_folders: vec!["~/src/shop/queries".into(), "/srv/queries".into()],
            },
            activity: ActivitySettings {
                refresh_seconds: Some(2),
            },
            data_search: DataSearchSettings {
                table_seconds: Some(0),
                rows_per_table: NonZeroU32::new(50),
                include_views: true,
            },
            dumps: DumpSettings {
                programs: [("pg_dump".to_owned(), "/opt/pg/17/bin/pg_dump".into())]
                    .into_iter()
                    .collect(),
            },
            grid: GridSettings {
                kept_in_grid: Some(ByteSize(1 << 20)),
                read_for_panel: Some(ByteSize(256 << 20)),
            },
            value_panel: ValuePanelSettings {
                map_background: MapBackground::TileServer {
                    url: "https://tiles.example.com/{z}/{x}/{y}.png".to_owned(),
                    attribution: "© Example".to_owned(),
                },
            },
            editor: EditorSettings {
                vim: true,
                vim_system_clipboard: false,
                relative_line_numbers: true,
            },
        };

        let read = file.read().unwrap();
        file.write_over(&read, &settings).unwrap();
        assert_eq!(file.load().unwrap(), settings);
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(
            text.contains("[reports]\nmax_rows = 5000000\nsource_timeout = \"45m\"\n"),
            "{text}"
        );
        assert!(text.contains("memory_limit = \"4 GiB\"\n"), "{text}");
        assert!(text.contains("[activity]\nrefresh_seconds = 2\n"), "{text}");
        assert!(
            text.contains("[editor]\nvim = true\nrelative_line_numbers = true\n"),
            "{text}"
        );
        assert!(
            text.contains("[dumps.programs]\npg_dump = \"/opt/pg/17/bin/pg_dump\"\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "[data_search]\ntable_seconds = 0\nrows_per_table = 50\ninclude_views = true\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "[explorer]\nquery_folders = [\"~/src/shop/queries\", \"/srv/queries\"]\n"
            ),
            "{text}"
        );

        std::fs::write(file.path(), "[format]\nindent = 2\n").unwrap();
        assert!(matches!(file.load(), Err(SettingsError::Parse { .. })));
    }

    #[test]
    fn activity_refreshes_every_five_seconds_unless_set() {
        let every = |seconds| ActivitySettings {
            refresh_seconds: seconds,
        };
        assert_eq!(every(None).refresh(), Some(Duration::from_secs(5)));
        assert_eq!(every(Some(30)).refresh(), Some(Duration::from_secs(30)));
        assert_eq!(every(Some(0)).refresh(), None);
    }

    #[test]
    fn a_data_search_limits_each_table_to_15_s_and_100_rows_unless_set() {
        let defaults = DataSearchSettings::default();
        assert_eq!(defaults.table_limit_seconds(), Some(15));
        assert_eq!(defaults.rows(), 100);
        let set = DataSearchSettings {
            table_seconds: Some(0),
            rows_per_table: NonZeroU32::new(5_000),
            include_views: false,
        };
        assert_eq!(set.table_limit_seconds(), None);
        assert_eq!(set.rows(), 1_000);
    }

    #[test]
    fn a_save_changes_only_the_settings_that_changed() {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path().join("settings.toml"));
        let by_hand = "\
# Shared by the team.
[format]
keyword_case = \"lower\" # our house style
indent_width = 2
";
        std::fs::write(file.path(), by_hand).unwrap();
        let write = |change: &dyn Fn(&mut Settings)| {
            let read = file.read().unwrap();
            let mut settings = read.value.clone();
            change(&mut settings);
            file.write_over(&read, &settings).unwrap();
            std::fs::read_to_string(file.path()).unwrap()
        };

        assert_eq!(
            write(&|settings| settings.format.indent_width = 4),
            by_hand.replace("indent_width = 2", "indent_width = 4")
        );
        assert_eq!(
            write(&|settings| settings.lint.ask_database = false),
            format!(
                "{}\n[lint]\nask_database = false\n",
                by_hand.replace("indent_width = 2", "indent_width = 4")
            )
        );
        let text = write(&|settings| settings.format.keyword_case = KeywordCase::Upper);
        assert!(
            text.contains("keyword_case = \"upper\" # our house style\n"),
            "{text}"
        );
        assert!(text.starts_with("# Shared by the team.\n"), "{text}");
    }
}
