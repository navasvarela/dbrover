//! A Redshift data source's AWS IAM settings and time limit, as the dialog offers them (C7g):
//! the cluster or workgroup Redshift's credentials API is asked about, whom it signs in as,
//! and whether statements go over the network or through the Data API.

use dbrover_core::{
    AwsSignInKind, RedshiftEndpoint, RedshiftRoute, RedshiftSignIn, RedshiftSignInError,
    RedshiftTarget, RedshiftUser, TimeLimit,
};

use super::FormError;
use super::time_limit::{Longest, NEW_LIMIT_SECONDS, minutes, parse_minutes};

/// The limit's field in the dialog, which its errors name.
pub const LIMIT_LABEL: &str = "Stop statements after";

/// The longest limit offered: Redshift Serverless stops a running query after 86,399 seconds,
/// a day less a second, so a longer limit would never be reached there.
const LONGEST: Longest = Longest {
    minutes: 24.0 * 60.0,
    said: "a day",
};

/// Whether the cluster or workgroup the form names is provisioned or Serverless.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TargetKind {
    #[default]
    Cluster,
    Workgroup,
}

/// Whom a provisioned cluster signs in as, as the dialog offers it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SignInAs {
    #[default]
    IamIdentity,
    DatabaseUser,
}

/// The Redshift rows of an AWS IAM sign-in, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftFields {
    pub kind: TargetKind,
    /// Empty to read the cluster or workgroup from the host.
    pub name: String,
    pub sign_in_as: SignInAs,
    pub create_user: bool,
    /// Comma-separated.
    pub groups: String,
    pub through: RedshiftRoute,
    /// Kept as the file had them: a VPC endpoint or a test server, which the dialog doesn't
    /// offer.
    endpoint: String,
    credentials: AwsSignInKind,
}

impl RedshiftFields {
    pub fn from_sign_in(sign_in: &RedshiftSignIn) -> Self {
        let (kind, name) = match &sign_in.target {
            Some(RedshiftTarget::Cluster(cluster)) => (TargetKind::Cluster, cluster.clone()),
            Some(RedshiftTarget::Workgroup(workgroup)) => {
                (TargetKind::Workgroup, workgroup.clone())
            }
            None => (TargetKind::Cluster, String::new()),
        };
        let (sign_in_as, create_user, groups) = match &sign_in.user {
            RedshiftUser::IamIdentity => (SignInAs::IamIdentity, false, String::new()),
            RedshiftUser::DatabaseUser { create, groups } => {
                (SignInAs::DatabaseUser, *create, groups.join(", "))
            }
        };
        Self {
            kind,
            name,
            sign_in_as,
            create_user,
            groups,
            through: sign_in.through,
            endpoint: sign_in.endpoint.clone(),
            credentials: sign_in.credentials,
        }
    }

    /// Whether the data source is Serverless: the workgroup it names, or its host's.
    pub fn is_serverless(&self, host: &str) -> bool {
        if !self.name.trim().is_empty() {
            return self.kind == TargetKind::Workgroup;
        }
        matches!(
            RedshiftEndpoint::of_host(host),
            Some(RedshiftEndpoint {
                target: RedshiftTarget::Workgroup(_),
                ..
            })
        )
    }

    /// The sign-in typed, for a server at `host`.
    ///
    /// # Errors
    ///
    /// [`FormError::Redshift`] when neither the form nor the host names a cluster or
    /// workgroup, or a workgroup would sign in as a database user.
    pub fn to_sign_in(&self, host: &str) -> Result<RedshiftSignIn, FormError> {
        let name = self.name.trim().to_owned();
        let empty = name.is_empty();
        let target = (!empty).then_some(match self.kind {
            TargetKind::Cluster => RedshiftTarget::Cluster(name),
            TargetKind::Workgroup => RedshiftTarget::Workgroup(name),
        });
        let user = match self.sign_in_as {
            SignInAs::IamIdentity => RedshiftUser::IamIdentity,
            SignInAs::DatabaseUser => RedshiftUser::DatabaseUser {
                create: self.create_user,
                groups: self
                    .groups
                    .split(',')
                    .map(|group| group.trim().to_ascii_lowercase())
                    .filter(|group| !group.is_empty())
                    .collect(),
            },
        };
        let sign_in = RedshiftSignIn {
            target,
            user,
            endpoint: self.endpoint.clone(),
            credentials: self.credentials,
            through: self.through,
        };
        sign_in.endpoint(host).map_err(FormError::Redshift)?;
        Ok(sign_in)
    }
}

/// A limit as the field shows it: empty for none.
pub fn limit_text(limit: Option<TimeLimit>) -> String {
    limit.map(minutes).unwrap_or_default()
}

/// What a new data source's field shows until it is typed in: ten minutes on Serverless,
/// where a statement's time is its bill, and none on a provisioned cluster, whose nodes bill
/// by the hour whatever runs (C7's answers).
pub fn new_limit_text(serverless: bool) -> String {
    match serverless {
        true => limit_text(TimeLimit::from_seconds(NEW_LIMIT_SECONDS)),
        false => String::new(),
    }
}

/// The limit typed, in minutes; empty for none.
///
/// # Errors
///
/// [`FormError::InvalidTimeLimit`] for text that isn't a number of minutes up to a day.
pub fn parse_limit(typed: &str) -> Result<Option<TimeLimit>, FormError> {
    match typed.trim() {
        "" => Ok(None),
        typed => parse_minutes(typed, LONGEST)
            .map(Some)
            .ok_or(FormError::InvalidTimeLimit(LIMIT_LABEL, LONGEST.said)),
    }
}

impl From<RedshiftSignInError> for FormError {
    fn from(error: RedshiftSignInError) -> Self {
        Self::Redshift(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLUSTER_HOST: &str = "examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com";
    const WORKGROUP_HOST: &str =
        "default-workgroup.123456789012.us-east-1.redshift-serverless.amazonaws.com";

    #[test]
    fn a_database_users_groups_are_read_in_lower_case_and_read_back() {
        let fields = RedshiftFields {
            name: " analytics ".to_owned(),
            sign_in_as: SignInAs::DatabaseUser,
            create_user: true,
            groups: "Readers, , reporting".to_owned(),
            ..RedshiftFields::default()
        };
        let sign_in = fields.to_sign_in("localhost").unwrap();
        assert_eq!(
            sign_in,
            RedshiftSignIn {
                target: Some(RedshiftTarget::Cluster("analytics".to_owned())),
                user: RedshiftUser::DatabaseUser {
                    create: true,
                    groups: vec!["readers".to_owned(), "reporting".to_owned()],
                },
                ..RedshiftSignIn::default()
            }
        );
        let read_back = RedshiftFields::from_sign_in(&sign_in);
        assert_eq!(read_back.groups, "readers, reporting");
        assert_eq!(read_back.name, "analytics");
    }

    #[test]
    fn a_host_that_names_nothing_needs_a_name_and_serverless_its_iam_identity() {
        let unnamed = RedshiftFields::default();
        assert!(unnamed.to_sign_in(CLUSTER_HOST).is_ok());
        assert!(matches!(
            unnamed.to_sign_in("localhost"),
            Err(FormError::Redshift(RedshiftSignInError::NoTarget { .. }))
        ));
        let database_user = RedshiftFields {
            sign_in_as: SignInAs::DatabaseUser,
            ..RedshiftFields::default()
        };
        assert!(matches!(
            database_user.to_sign_in(WORKGROUP_HOST),
            Err(FormError::Redshift(
                RedshiftSignInError::ServerlessDatabaseUser { .. }
            ))
        ));
    }

    #[test]
    fn serverless_starts_with_ten_minutes_and_a_cluster_with_no_limit() {
        let from_host = RedshiftFields::default();
        assert!(from_host.is_serverless(WORKGROUP_HOST));
        assert!(!from_host.is_serverless(CLUSTER_HOST));
        let named = RedshiftFields {
            kind: TargetKind::Workgroup,
            name: "wg".to_owned(),
            ..RedshiftFields::default()
        };
        assert!(named.is_serverless("localhost"));
        assert_eq!(new_limit_text(true), "10");
        assert_eq!(new_limit_text(false), "");
        assert_eq!(parse_limit("10").unwrap(), TimeLimit::from_seconds(600));
        assert_eq!(parse_limit(" ").unwrap(), None);
        assert!(parse_limit("2000").is_err());
    }
}
