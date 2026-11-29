//! How a Redshift data source signs in with AWS IAM (C7b, `docs/cloud-data.md`): which cluster
//! or workgroup Redshift's credentials API is asked about, and as whom. Nothing here is secret;
//! the user and password Redshift hands out are asked for on every connection and kept nowhere.
//!
//! It is written in the data source's AWS sign-in, flat, as
//! `cloud_sign_in = { provider = "aws", redshift = { cluster = "analytics", user = "database-user", groups = ["readers"] } }`,
//! and read into types where only the combinations Redshift takes can be held.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::AwsSignInKind;
use crate::placeholder::{PlaceholderError, Setting, Variables, expand};

/// A Redshift data source's AWS sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RedshiftSettings", into = "RedshiftSettings")]
pub struct RedshiftSignIn {
    /// The cluster or workgroup to ask for credentials; `None` to read it from the host, which
    /// a tunnel, a private endpoint or a custom domain doesn't name.
    pub target: Option<RedshiftTarget>,
    pub user: RedshiftUser,
    /// An address instead of AWS's own for Redshift's API: a VPC endpoint, or a test server.
    pub endpoint: String,
    /// Made-up keys for a test server, which takes any; written only then.
    pub credentials: AwsSignInKind,
    /// How statements reach Redshift (C7f).
    pub through: RedshiftRoute,
}

/// How a Redshift data source's statements reach it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RedshiftRoute {
    /// PostgreSQL's protocol, to the host and port, signed in with the user and password
    /// Redshift's credentials API hands out.
    #[default]
    Network,
    /// The Redshift Data API, over AWS's HTTPS with the AWS sign-in alone: for a cluster in a
    /// private network that only a tunnel would reach otherwise. Its host and port are unused
    /// but to read the cluster or workgroup from.
    DataApi,
}

/// What Redshift's credentials API is asked about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RedshiftTarget {
    /// A provisioned cluster, by its identifier.
    Cluster(String),
    /// A Redshift Serverless workgroup, by its name.
    Workgroup(String),
}

/// Whom a provisioned cluster signs in as.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum RedshiftUser {
    /// The caller's IAM identity, mapped one to one to a database user
    /// (`GetClusterCredentialsWithIAM`, or Serverless's `GetCredentials`).
    #[default]
    IamIdentity,
    /// The data source's own database user (`GetClusterCredentials`), for clusters whose
    /// grants are on database users and groups. Provisioned clusters only.
    DatabaseUser {
        /// Whether Redshift creates the user when it doesn't exist.
        create: bool,
        /// The groups the user joins for the connection, in lower case as Redshift keeps them.
        groups: Vec<String>,
    },
}

/// The cluster or workgroup a sign-in asks about, and the region its host names, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedshiftEndpoint {
    pub target: RedshiftTarget,
    /// The region in the host's name, used when the sign-in names none.
    pub region: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RedshiftSignInError {
    #[error(
        "the host {host} doesn't name a Redshift cluster or workgroup; name the cluster or the \
         workgroup in the data source's AWS IAM sign-in"
    )]
    NoTarget { host: String },
    #[error(
        "Redshift Serverless signs in only as the IAM identity; the workgroup {workgroup} can't \
         sign in as a database user"
    )]
    ServerlessDatabaseUser { workgroup: String },
}

/// Why a Redshift sign-in's settings can't be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RedshiftSettingsError {
    #[error("a Redshift sign-in names a cluster or a workgroup, not both")]
    ClusterAndWorkgroup,
    #[error("a Redshift sign-in's groups and create_user are for signing in as a database user")]
    DatabaseUserSettingsWithoutDatabaseUser,
    #[error(transparent)]
    Serverless(#[from] RedshiftSignInError),
}

impl RedshiftSignIn {
    /// The cluster or workgroup this sign-in asks about, for a server at `host`.
    ///
    /// # Errors
    ///
    /// [`RedshiftSignInError`] when neither the sign-in nor the host names one, or a workgroup
    /// would sign in as a database user.
    pub fn endpoint(&self, host: &str) -> Result<RedshiftEndpoint, RedshiftSignInError> {
        let from_host = RedshiftEndpoint::of_host(host);
        let endpoint = match (&self.target, from_host) {
            (Some(target), from_host) => RedshiftEndpoint {
                target: target.clone(),
                region: from_host.and_then(|endpoint| endpoint.region),
            },
            (None, Some(from_host)) => from_host,
            (None, None) => {
                return Err(RedshiftSignInError::NoTarget {
                    host: host.to_owned(),
                });
            }
        };
        check_serverless_user(&endpoint.target, &self.user)?;
        Ok(endpoint)
    }

    pub(crate) fn resolve(&self, variables: &dyn Variables) -> Result<Self, PlaceholderError> {
        let text = |text: &str, setting| {
            expand(text, variables).map_err(PlaceholderError::in_setting(setting))
        };
        Ok(Self {
            target: match &self.target {
                Some(RedshiftTarget::Cluster(cluster)) => {
                    Some(RedshiftTarget::Cluster(text(cluster, Setting::Cluster)?))
                }
                Some(RedshiftTarget::Workgroup(workgroup)) => Some(RedshiftTarget::Workgroup(
                    text(workgroup, Setting::Workgroup)?,
                )),
                None => None,
            },
            user: self.user.clone(),
            endpoint: text(&self.endpoint, Setting::Endpoint)?,
            credentials: self.credentials,
            through: self.through,
        })
    }
}

fn check_serverless_user(
    target: &RedshiftTarget,
    user: &RedshiftUser,
) -> Result<(), RedshiftSignInError> {
    match (target, user) {
        (RedshiftTarget::Workgroup(workgroup), RedshiftUser::DatabaseUser { .. }) => {
            Err(RedshiftSignInError::ServerlessDatabaseUser {
                workgroup: workgroup.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// The endings of a provisioned cluster's and a workgroup's hosts.
const CLUSTER_SUFFIXES: [&str; 2] = [".redshift.amazonaws.com", ".redshift.amazonaws.com.cn"];
const WORKGROUP_SUFFIXES: [&str; 2] = [
    ".redshift-serverless.amazonaws.com",
    ".redshift-serverless.amazonaws.com.cn",
];

impl RedshiftEndpoint {
    /// The cluster or workgroup a Redshift host names, with its region:
    /// `<cluster>.<id>.<region>.redshift.amazonaws.com` and
    /// `<workgroup>.<account>.<region>.redshift-serverless.amazonaws.com`. A host with more or
    /// fewer names before the ending (a VPC endpoint's) names neither.
    pub fn of_host(host: &str) -> Option<Self> {
        let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
        let ending = |suffixes: &[&str]| {
            suffixes
                .iter()
                .find_map(|suffix| host.strip_suffix(suffix).map(str::to_owned))
        };
        let (start, target): (String, fn(String) -> RedshiftTarget) =
            match (ending(&WORKGROUP_SUFFIXES), ending(&CLUSTER_SUFFIXES)) {
                (Some(start), _) => (start, RedshiftTarget::Workgroup),
                (None, Some(start)) => (start, RedshiftTarget::Cluster),
                (None, None) => return None,
            };
        let labels: Vec<&str> = start.split('.').collect();
        let [name, _id, region] = labels[..] else {
            return None;
        };
        (!name.is_empty() && !region.is_empty()).then(|| Self {
            target: target(name.to_owned()),
            region: Some(region.to_owned()),
        })
    }
}

impl fmt::Display for RedshiftTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cluster(cluster) => write!(f, "the cluster {cluster}"),
            Self::Workgroup(workgroup) => write!(f, "the workgroup {workgroup}"),
        }
    }
}

/// Whom a sign-in names in its file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SignInAs {
    #[default]
    IamIdentity,
    DatabaseUser,
}

/// [`RedshiftSignIn`] as `data_sources.toml` writes it: flat, each key written only when set.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RedshiftSettings {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    cluster: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    workgroup: String,
    #[serde(default, skip_serializing_if = "is_default")]
    user: SignInAs,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    create_user: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    endpoint: String,
    #[serde(default, skip_serializing_if = "AwsSignInKind::is_profile")]
    credentials: AwsSignInKind,
    #[serde(default, skip_serializing_if = "is_default")]
    connect_through: RedshiftRoute,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl TryFrom<RedshiftSettings> for RedshiftSignIn {
    type Error = RedshiftSettingsError;

    fn try_from(settings: RedshiftSettings) -> Result<Self, Self::Error> {
        let target = match (settings.cluster, settings.workgroup) {
            (cluster, workgroup) if !cluster.is_empty() && !workgroup.is_empty() => {
                return Err(RedshiftSettingsError::ClusterAndWorkgroup);
            }
            (cluster, _) if !cluster.is_empty() => Some(RedshiftTarget::Cluster(cluster)),
            (_, workgroup) if !workgroup.is_empty() => Some(RedshiftTarget::Workgroup(workgroup)),
            _ => None,
        };
        let user = match settings.user {
            SignInAs::DatabaseUser => RedshiftUser::DatabaseUser {
                create: settings.create_user,
                groups: settings.groups,
            },
            SignInAs::IamIdentity if settings.create_user || !settings.groups.is_empty() => {
                return Err(RedshiftSettingsError::DatabaseUserSettingsWithoutDatabaseUser);
            }
            SignInAs::IamIdentity => RedshiftUser::IamIdentity,
        };
        if let Some(target) = &target {
            check_serverless_user(target, &user)?;
        }
        Ok(Self {
            target,
            user,
            endpoint: settings.endpoint,
            credentials: settings.credentials,
            through: settings.connect_through,
        })
    }
}

impl From<RedshiftSignIn> for RedshiftSettings {
    fn from(sign_in: RedshiftSignIn) -> Self {
        let (cluster, workgroup) = match sign_in.target {
            Some(RedshiftTarget::Cluster(cluster)) => (cluster, String::new()),
            Some(RedshiftTarget::Workgroup(workgroup)) => (String::new(), workgroup),
            None => (String::new(), String::new()),
        };
        let (user, create_user, groups) = match sign_in.user {
            RedshiftUser::IamIdentity => (SignInAs::IamIdentity, false, Vec::new()),
            RedshiftUser::DatabaseUser { create, groups } => {
                (SignInAs::DatabaseUser, create, groups)
            }
        };
        Self {
            cluster,
            workgroup,
            user,
            create_user,
            groups,
            endpoint: sign_in.endpoint,
            credentials: sign_in.credentials,
            connect_through: sign_in.through,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Holder {
        redshift: RedshiftSignIn,
    }

    fn cluster(name: &str) -> Option<RedshiftTarget> {
        Some(RedshiftTarget::Cluster(name.to_owned()))
    }

    #[test]
    fn a_sign_in_writes_only_what_was_set() {
        for (sign_in, written) in [
            (RedshiftSignIn::default(), "redshift = {}"),
            (
                RedshiftSignIn {
                    target: Some(RedshiftTarget::Workgroup("default-workgroup".into())),
                    ..RedshiftSignIn::default()
                },
                r#"redshift = { workgroup = "default-workgroup" }"#,
            ),
            (
                RedshiftSignIn {
                    target: cluster("analytics"),
                    user: RedshiftUser::DatabaseUser {
                        create: true,
                        groups: vec!["readers".into()],
                    },
                    ..RedshiftSignIn::default()
                },
                r#"redshift = { cluster = "analytics", user = "database-user", create_user = true, groups = ["readers"] }"#,
            ),
            (
                RedshiftSignIn {
                    endpoint: "http://127.0.0.1:4566".into(),
                    credentials: AwsSignInKind::LocalEmulator,
                    ..RedshiftSignIn::default()
                },
                r#"redshift = { endpoint = "http://127.0.0.1:4566", credentials = "local-emulator" }"#,
            ),
            (
                RedshiftSignIn {
                    through: RedshiftRoute::DataApi,
                    ..RedshiftSignIn::default()
                },
                r#"redshift = { connect_through = "data-api" }"#,
            ),
        ] {
            let holder = Holder { redshift: sign_in };
            let parsed: Holder = toml::from_str(written).unwrap();
            assert_eq!(parsed, holder, "{written}");
            let text = toml::to_string(&holder).unwrap();
            assert_eq!(toml::from_str::<Holder>(&text).unwrap(), holder, "{text}");
        }
    }

    #[test]
    fn settings_redshift_wouldnt_take_are_refused() {
        for (written, expected) in [
            (
                r#"redshift = { cluster = "a", workgroup = "b" }"#,
                "a cluster or a workgroup, not both",
            ),
            (
                r#"redshift = { groups = ["readers"] }"#,
                "for signing in as a database user",
            ),
            (
                r#"redshift = { workgroup = "w", user = "database-user" }"#,
                "only as the IAM identity",
            ),
            (r#"redshift = { clutser = "a" }"#, "unknown field"),
        ] {
            let error = toml::from_str::<Holder>(written).unwrap_err();
            assert!(error.to_string().contains(expected), "{written}: {error}");
        }
    }

    #[test]
    fn a_host_names_its_cluster_or_workgroup_and_region() {
        let workgroup = |name: &str| Some(RedshiftTarget::Workgroup(name.to_owned()));
        for (host, expected) in [
            (
                "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com",
                cluster("examplecluster").map(|target| (target, "eu-west-1")),
            ),
            (
                "ExampleCluster.abc123xyz.cn-north-1.redshift.amazonaws.com.cn.",
                cluster("examplecluster").map(|target| (target, "cn-north-1")),
            ),
            (
                "default-workgroup.123456789012.us-east-1.redshift-serverless.amazonaws.com",
                workgroup("default-workgroup").map(|target| (target, "us-east-1")),
            ),
            ("localhost", None),
            ("vpce-1.cluster.abc.eu-west-1.redshift.amazonaws.com", None),
            ("abc.eu-west-1.redshift.amazonaws.com", None),
        ] {
            let found = RedshiftEndpoint::of_host(host);
            let expected = expected.map(|(target, region)| RedshiftEndpoint {
                target,
                region: Some(region.to_owned()),
            });
            assert_eq!(found, expected, "{host}");
        }
    }

    #[test]
    fn the_sign_ins_own_target_wins_and_the_host_gives_its_region() {
        let host = "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com";
        let named = RedshiftSignIn {
            target: cluster("other"),
            ..RedshiftSignIn::default()
        };
        assert_eq!(
            named.endpoint(host),
            Ok(RedshiftEndpoint {
                target: RedshiftTarget::Cluster("other".into()),
                region: Some("eu-west-1".into()),
            })
        );
        assert_eq!(
            named.endpoint("127.0.0.1").map(|endpoint| endpoint.region),
            Ok(None)
        );
    }

    #[test]
    fn a_host_that_names_nothing_needs_a_cluster_and_serverless_needs_its_iam_identity() {
        let unnamed = RedshiftSignIn::default();
        let error = unnamed.endpoint("localhost").unwrap_err();
        assert!(error.to_string().contains("name the cluster"), "{error}");

        let database_user = RedshiftSignIn {
            user: RedshiftUser::DatabaseUser {
                create: false,
                groups: Vec::new(),
            },
            ..RedshiftSignIn::default()
        };
        let serverless = "wg.123456789012.us-east-1.redshift-serverless.amazonaws.com";
        assert_eq!(
            database_user.endpoint(serverless),
            Err(RedshiftSignInError::ServerlessDatabaseUser {
                workgroup: "wg".into()
            })
        );
    }
}
