//! Which columns generated DDL leaves out, and what the catalog says about a column beyond its
//! type: the kinds of column an engine marks, a computed column's expression, its comment.
//! See `docs/ddl-generation.md` (W20).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::TableName;

/// A kind of column the engine itself marks, which a rule can leave out as a whole. A column
/// may be of several kinds, or of none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnKind {
    /// Left out of `SELECT *`: MySQL's and MariaDB's `INVISIBLE`, SQL Server's `HIDDEN`,
    /// ClickHouse's `MATERIALIZED`, `ALIAS` and `EPHEMERAL`.
    Hidden,
    /// Filled in by the engine for its own use: period, ledger and graph columns, MySQL's
    /// generated invisible primary key.
    System,
    /// An expression of the row: generated, computed and alias columns.
    Computed,
}

impl ColumnKind {
    pub const ALL: [Self; 3] = [Self::Hidden, Self::System, Self::Computed];

    /// How the rules dialog names the kind.
    pub fn label(self) -> &'static str {
        match self {
            Self::Hidden => "Hidden by the engine",
            Self::System => "Maintained by the system",
            Self::Computed => "Computed from other columns",
        }
    }
}

/// The columns a data source's generated DDL leaves out, written in `data_sources.toml` as
/// `[data_source.ddl]`. Empty, the default, leaves out nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DdlRules {
    /// Name patterns: `*` for any run of characters, `?` for one, ignoring case. A pattern
    /// with a dot matches `table.column`, each side a pattern of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leave_out: Vec<String>,
    /// Patterns of the same form that win over every other rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub leave_out_kinds: BTreeSet<ColumnKind>,
}

/// The rule that leaves a column out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleMatch {
    /// A `leave_out` pattern, as written.
    Name(String),
    Kind(ColumnKind),
}

impl std::fmt::Display for RuleMatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Name(pattern) => write!(f, "rule: name {pattern}"),
            Self::Kind(kind) => write!(f, "rule: {}", kind.label().to_lowercase()),
        }
    }
}

impl DdlRules {
    /// Whether no rule leaves anything out: a `keep` list alone keeps nothing that wasn't kept.
    pub fn is_empty(&self) -> bool {
        self.leave_out.is_empty() && self.leave_out_kinds.is_empty()
    }

    /// Whether there is nothing to write, `keep` included, for `skip_serializing_if`.
    pub fn is_empty_rules(&self) -> bool {
        self.is_empty() && self.keep.is_empty()
    }

    /// The rule that leaves `table.column` out, if one does and no `keep` pattern saves it.
    /// Name patterns are tried before kinds, in the order they are written.
    pub fn leaves_out(
        &self,
        table: &str,
        column: &str,
        kinds: &BTreeSet<ColumnKind>,
    ) -> Option<RuleMatch> {
        if self
            .keep
            .iter()
            .any(|pattern| pattern_matches(pattern, table, column))
        {
            return None;
        }
        if let Some(pattern) = self
            .leave_out
            .iter()
            .find(|pattern| pattern_matches(pattern, table, column))
        {
            return Some(RuleMatch::Name(pattern.clone()));
        }
        self.leave_out_kinds
            .iter()
            .find(|kind| kinds.contains(kind))
            .map(|kind| RuleMatch::Kind(*kind))
    }
}

/// Whether `pattern` matches the column: with a dot, the part before it matches the table
/// and the part after it the column; without one, it matches the column of any table.
fn pattern_matches(pattern: &str, table: &str, column: &str) -> bool {
    let pattern = pattern.trim();
    match pattern.split_once('.') {
        Some((table_pattern, column_pattern)) => {
            glob_matches(table_pattern, table) && glob_matches(column_pattern, column)
        }
        None => glob_matches(pattern, column),
    }
}

/// `*` matches any run of characters and `?` any one, ignoring case.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    // The classic two-pointer match with backtracking to the last `*`: linear in practice,
    // and at worst quadratic, for names of a few dozen characters.
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == '?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    p = star_p + 1;
                    t = star_t + 1;
                    star = Some((star_p, star_t + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// What the catalog says about a column besides its type, nullability and default, for
/// generated DDL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnDetail {
    pub name: String,
    pub kinds: BTreeSet<ColumnKind>,
    /// A generated or computed column's expression, where DbRover writes the table's DDL
    /// from the catalog (PostgreSQL, SQL Server).
    pub computed: Option<ComputedColumn>,
    /// A SQL Server period column, `GENERATED ALWAYS AS ROW START` or `END`.
    pub period: Option<PeriodColumn>,
    pub comment: Option<String>,
    /// Why the table can't be created without the column, which keeps it whatever the rules
    /// say: "in the sorting key", "a ledger column".
    pub required: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedColumn {
    /// As the database prints it, without the parentheses around it.
    pub expression: String,
    /// Whether its values are stored (`STORED`, `PERSISTED`) rather than computed when read.
    pub stored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodColumn {
    RowStart,
    RowEnd,
}

/// What the catalog says about a table besides its columns and constraints, written as
/// dialect text where only that dialect has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableOptions {
    pub comment: Option<String>,
    /// PostgreSQL's partition key, as `pg_get_partkeydef` prints it (`RANGE (created_at)`),
    /// and the columns it names.
    pub partition_by: Option<(String, Vec<String>)>,
    /// A PostgreSQL partition's parent and bound (`FOR VALUES FROM (…) TO (…)`).
    pub partition_of: Option<(TableName, String)>,
    /// What follows the column list for storage: PostgreSQL's `WITH (…)` and `TABLESPACE`,
    /// SQL Server's `ON` filegroup.
    pub storage: Option<String>,
    /// PostgreSQL's `UNLOGGED`.
    pub unlogged: bool,
    /// SQL Server's system versioning, by its history table.
    pub system_versioning: Option<TableName>,
}

/// What generated DDL needs about a table beyond `describe_table` and its constraints,
/// from [`Connection::describe_table_detail`](crate::Connection::describe_table_detail).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableDetail {
    /// The columns that are more than ordinary; an ordinary one may be missing.
    pub columns: Vec<ColumnDetail>,
    pub options: TableOptions,
    /// Indexes that aren't constraints, as the catalog writes them.
    pub indexes: Vec<DdlStatement>,
    /// The sequences the columns' defaults use, which a column owns (PostgreSQL's
    /// `serial`).
    pub sequences: Vec<DdlStatement>,
    /// `(view, column)` for each column of the table a view of the same schema reads, where
    /// the catalog records it (PostgreSQL).
    pub read_by: Vec<(String, String)>,
}

/// A statement that belongs with a table, and the table's columns it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DdlStatement {
    pub name: String,
    pub sql: String,
    pub columns: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(list: &[ColumnKind]) -> BTreeSet<ColumnKind> {
        list.iter().copied().collect()
    }

    #[test]
    fn globs_match_ignoring_case() {
        for (pattern, text, expected) in [
            ("_*", "_loaded_at", true),
            ("_*", "loaded_at", false),
            ("__etl_*", "__ETL_batch", true),
            ("tenant_id", "Tenant_ID", true),
            ("tenant_id", "tenant_ids", false),
            ("*_at", "created_at", true),
            ("*_at", "created_by", false),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            ("*", "", true),
            ("a*b*c", "aXXbYYc", true),
            ("a*b*c", "aXXbYY", false),
            ("dbt_valid_*", "dbt_valid_from", true),
        ] {
            assert_eq!(glob_matches(pattern, text), expected, "{pattern} ~ {text}");
        }
    }

    #[test]
    fn a_dotted_pattern_matches_table_and_column() {
        assert!(pattern_matches(
            "orders.legacy_flag",
            "orders",
            "legacy_flag"
        ));
        assert!(!pattern_matches(
            "orders.legacy_flag",
            "customers",
            "legacy_flag"
        ));
        assert!(pattern_matches(
            "*_history.valid_*",
            "orders_history",
            "valid_from"
        ));
        assert!(pattern_matches("tenant_id", "anything", "tenant_id"));
    }

    #[test]
    fn keep_wins_and_names_come_before_kinds() {
        let rules = DdlRules {
            leave_out: vec!["_*".into(), "tenant_id".into()],
            keep: vec!["_id".into()],
            leave_out_kinds: kinds(&[ColumnKind::Hidden]),
        };
        assert_eq!(
            rules.leaves_out("t", "_loaded_at", &kinds(&[ColumnKind::Hidden])),
            Some(RuleMatch::Name("_*".into()))
        );
        assert_eq!(
            rules.leaves_out("t", "_id", &kinds(&[ColumnKind::Hidden])),
            None
        );
        assert_eq!(
            rules.leaves_out("t", "my_row_id", &kinds(&[ColumnKind::Hidden])),
            Some(RuleMatch::Kind(ColumnKind::Hidden))
        );
        assert_eq!(
            rules.leaves_out("t", "total", &kinds(&[ColumnKind::Computed])),
            None
        );
        assert!(DdlRules::default().is_empty());
    }

    #[test]
    fn rules_read_and_write_as_toml() {
        let rules: DdlRules = toml::from_str(
            "leave_out = [\"_*\"]\nkeep = [\"_id\"]\nleave_out_kinds = [\"hidden\", \"system\"]\n",
        )
        .expect("valid rules");
        assert_eq!(
            rules.leave_out_kinds,
            kinds(&[ColumnKind::Hidden, ColumnKind::System])
        );
        let written = toml::to_string(&rules).expect("rules serialise");
        assert_eq!(toml::from_str::<DdlRules>(&written).ok(), Some(rules));
        let unknown = toml::from_str::<DdlRules>("leave_out_kinds = [\"secret\"]\n");
        assert!(unknown.is_err());
        assert_eq!(
            toml::from_str::<DdlRules>("").ok(),
            Some(DdlRules::default())
        );
    }
}
