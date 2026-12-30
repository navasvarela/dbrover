//! What a project lets MCP clients do, compared with what its user agreed to on this computer.
//! See [`crate::AcceptedSettings`], which keeps the latter.

use serde::{Deserialize, Serialize};

use crate::projects::{McpPermissions, SchemaScope};

/// Whether MCP clients may use a project, and what they may do there. The default is a new
/// project's: not at all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpGrant {
    pub enabled: bool,
    pub permissions: McpPermissions,
}

impl McpGrant {
    /// Only what both this and `other` allow. Two lists of schemas with none in common allow
    /// nothing, so the project is then off.
    pub fn strictest(&self, other: &Self) -> Self {
        let (ours, theirs) = (&self.permissions, &other.permissions);
        let schemas = in_both(&ours.schemas, &theirs.schemas);
        Self {
            enabled: self.enabled && other.enabled && schemas.is_some(),
            permissions: McpPermissions {
                read: ours.read && theirs.read,
                write: ours.write && theirs.write,
                schema: ours.schema && theirs.schema,
                admin: ours.admin && theirs.admin,
                reports: ours.reports && theirs.reports,
                activity: ours.activity && theirs.activity,
                max_rows: ours.max_rows.min(theirs.max_rows),
                statement_timeout: ours.statement_timeout.min(theirs.statement_timeout),
                schemas: schemas.unwrap_or_else(|| ours.schemas.clone()),
            },
        }
    }

    /// This grant with whatever differs between `before` and `now` as it is in `now`: a change
    /// the user made, without anything else that was already waiting for them.
    pub fn with_change(&self, before: &Self, now: &Self) -> Self {
        let ours = &self.permissions;
        let (old, new) = (&before.permissions, &now.permissions);
        Self {
            enabled: changed(&self.enabled, &before.enabled, &now.enabled),
            permissions: McpPermissions {
                read: changed(&ours.read, &old.read, &new.read),
                write: changed(&ours.write, &old.write, &new.write),
                schema: changed(&ours.schema, &old.schema, &new.schema),
                admin: changed(&ours.admin, &old.admin, &new.admin),
                reports: changed(&ours.reports, &old.reports, &new.reports),
                activity: changed(&ours.activity, &old.activity, &new.activity),
                max_rows: changed(&ours.max_rows, &old.max_rows, &new.max_rows),
                statement_timeout: changed(
                    &ours.statement_timeout,
                    &old.statement_timeout,
                    &new.statement_timeout,
                ),
                schemas: changed(&ours.schemas, &old.schemas, &new.schemas),
            },
        }
    }

    /// What this allows that `held`, the [`strictest`](Self::strictest) of it and another,
    /// doesn't, in words for the user. Empty for a project that is off, which allows nothing.
    pub fn beyond(&self, held: &Self) -> Vec<&'static str> {
        if !self.enabled {
            return Vec::new();
        }
        let (ours, held_to) = (&self.permissions, &held.permissions);
        [
            ("using the project", !held.enabled),
            ("read", ours.read != held_to.read),
            ("write", ours.write != held_to.write),
            ("schema", ours.schema != held_to.schema),
            ("admin", ours.admin != held_to.admin),
            ("reports", ours.reports != held_to.reports),
            ("activity", ours.activity != held_to.activity),
            ("more rows", ours.max_rows != held_to.max_rows),
            (
                "a longer timeout",
                ours.statement_timeout != held_to.statement_timeout,
            ),
            ("more schemas", ours.schemas != held_to.schemas),
        ]
        .into_iter()
        .filter_map(|(name, held_back)| held_back.then_some(name))
        .collect()
    }
}

fn changed<T: PartialEq + Clone>(ours: &T, before: &T, now: &T) -> T {
    if before == now { ours } else { now }.clone()
}

/// The schemas in both scopes; `None` when there are none, which a [`SchemaScope`] can't say.
fn in_both(ours: &SchemaScope, theirs: &SchemaScope) -> Option<SchemaScope> {
    match (ours, theirs) {
        (SchemaScope::All, scope) | (scope, SchemaScope::All) => Some(scope.clone()),
        (SchemaScope::Only(schemas), theirs) => {
            let common: Vec<String> = schemas
                .iter()
                .filter(|schema| theirs.allows(schema))
                .cloned()
                .collect();
            (!common.is_empty()).then_some(SchemaScope::Only(common))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;

    fn only(schemas: &[&str]) -> SchemaScope {
        SchemaScope::Only(schemas.iter().map(|&schema| schema.to_owned()).collect())
    }

    fn on(permissions: McpPermissions) -> McpGrant {
        McpGrant {
            enabled: true,
            permissions,
        }
    }

    /// One project's settings, each looser than the default in one way.
    fn looser() -> [(McpPermissions, &'static str); 7] {
        let own = McpPermissions::default;
        [
            (
                McpPermissions {
                    write: true,
                    ..own()
                },
                "write",
            ),
            (
                McpPermissions {
                    schema: true,
                    ..own()
                },
                "schema",
            ),
            (
                McpPermissions {
                    admin: true,
                    ..own()
                },
                "admin",
            ),
            (
                McpPermissions {
                    reports: true,
                    ..own()
                },
                "reports",
            ),
            (
                McpPermissions {
                    activity: true,
                    ..own()
                },
                "activity",
            ),
            (
                McpPermissions {
                    max_rows: NonZeroU32::MAX,
                    ..own()
                },
                "more rows",
            ),
            (
                McpPermissions {
                    statement_timeout: "10m".to_owned().try_into().unwrap(),
                    ..own()
                },
                "a longer timeout",
            ),
        ]
    }

    #[test]
    fn whatever_is_looser_is_held_back_and_named() {
        let accepted = on(McpPermissions::default());
        for (permissions, name) in looser() {
            let grant = on(permissions);
            let held = grant.strictest(&accepted);
            assert_eq!(held, accepted, "{name}");
            assert_eq!(accepted.strictest(&grant), accepted, "{name}");
            assert_eq!(grant.beyond(&held), [name]);
            assert!(accepted.beyond(&accepted.strictest(&grant)).is_empty());
        }
    }

    #[test]
    fn a_project_switched_on_is_held_off() {
        let grant = on(McpPermissions::default());
        let held = grant.strictest(&McpGrant::default());
        assert!(!held.enabled);
        assert_eq!(grant.beyond(&held), ["using the project"]);
        let off = McpGrant::default();
        assert!(off.beyond(&off).is_empty());
    }

    #[test]
    fn only_schemas_in_both_lists_are_allowed() {
        let scoped = |schemas| {
            on(McpPermissions {
                schemas,
                ..McpPermissions::default()
            })
        };
        let everything = scoped(SchemaScope::All);
        let two = scoped(only(&["public", "sales"]));
        let other_two = scoped(only(&["sales", "hr"]));
        assert_eq!(everything.strictest(&two), two);
        assert_eq!(two.strictest(&everything), two);
        assert_eq!(two.strictest(&other_two), scoped(only(&["sales"])));
        assert_eq!(everything.beyond(&two), ["more schemas"]);
        assert!(!two.strictest(&scoped(only(&["hr"]))).enabled);
    }

    #[test]
    fn a_change_of_the_users_takes_nothing_else_along() {
        let accepted = on(McpPermissions::default());
        let pulled = McpPermissions {
            write: true,
            ..McpPermissions::default()
        };
        let edited = McpPermissions {
            reports: true,
            ..pulled.clone()
        };
        assert_eq!(
            accepted.with_change(&on(pulled), &on(edited)),
            on(McpPermissions {
                reports: true,
                ..McpPermissions::default()
            })
        );
    }
}
