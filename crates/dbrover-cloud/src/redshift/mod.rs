//! Redshift's credentials API (C7b, `docs/cloud-data.md`): a database user and a password that
//! lasts 15 minutes, asked for with the sign-in's AWS credentials, which the PostgreSQL driver
//! then signs in with. A provisioned cluster answers as the caller's IAM identity
//! (`GetClusterCredentialsWithIAM`) or as a database user it names (`GetClusterCredentials`);
//! a Serverless workgroup only as the IAM identity (`GetCredentials`).

use aws_sdk_redshift::error::{DisplayErrorContext, ProvideErrorMetadata, SdkError};
use dbrover_core::{Password, RedshiftTarget, RedshiftUser};

use crate::aws::SdkConfig;

/// How long a password is asked to last, in seconds: the shortest Redshift gives, and its
/// default. A connection opened with it stays open after it expires (*to check* live), as an
/// RDS token's does, and the next connection asks again.
const PASSWORD_LIFETIME_SECONDS: i32 = 900;

/// What a sign-in asks Redshift for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedshiftDatabase<'a> {
    pub target: &'a RedshiftTarget,
    pub user: &'a RedshiftUser,
    /// The data source's database user, named to `GetClusterCredentials`; unused otherwise.
    pub database_user: &'a str,
    /// The database the connection opens, which the credentials are for.
    pub database: &'a str,
}

/// The user and password Redshift handed out. `Debug` never prints the password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedshiftLogin {
    /// `IAM:<user>` or `IAMR:<role>` as the IAM identity, `IAM:<user>` or `IAMA:<user>` as a
    /// database user (`IAMA:` when Redshift created it).
    pub user: String,
    pub password: Password,
}

#[derive(Debug, thiserror::Error)]
pub enum RedshiftError {
    /// Redshift's or the SDK's own words.
    #[error("Redshift gave no credentials: {0}")]
    Refused(String),
    #[error("Redshift's answer had no {0}")]
    Incomplete(&'static str),
}

/// Both SDK crates' errors: they share smithy's `SdkError` and its metadata.
impl<E, R> From<SdkError<E, R>> for RedshiftError
where
    E: ProvideErrorMetadata + std::error::Error + 'static,
    R: std::fmt::Debug,
{
    fn from(error: SdkError<E, R>) -> Self {
        let message = match error.as_service_error() {
            Some(service) => match (service.code(), service.message()) {
                (Some(code), Some(message)) => format!("{code}: {message}"),
                (Some(code), None) => code.to_owned(),
                _ => DisplayErrorContext(&error).to_string(),
            },
            None => DisplayErrorContext(&error).to_string(),
        };
        Self::Refused(message)
    }
}

/// The user and password for `database`, asked for with `config`'s credentials and region.
///
/// # Errors
///
/// [`RedshiftError`] with Redshift's reason when it gives none.
pub async fn login(
    config: &SdkConfig,
    database: &RedshiftDatabase<'_>,
) -> Result<RedshiftLogin, RedshiftError> {
    match (database.target, database.user) {
        (RedshiftTarget::Cluster(cluster), RedshiftUser::IamIdentity) => {
            let answer = aws_sdk_redshift::Client::new(config)
                .get_cluster_credentials_with_iam()
                .cluster_identifier(cluster)
                .db_name(database.database)
                .duration_seconds(PASSWORD_LIFETIME_SECONDS)
                .send()
                .await?;
            answered(answer.db_user(), answer.db_password())
        }
        (RedshiftTarget::Cluster(cluster), RedshiftUser::DatabaseUser { create, groups }) => {
            let answer = aws_sdk_redshift::Client::new(config)
                .get_cluster_credentials()
                .cluster_identifier(cluster)
                .db_user(database.database_user)
                .db_name(database.database)
                .auto_create(*create)
                .set_db_groups((!groups.is_empty()).then(|| groups.clone()))
                .duration_seconds(PASSWORD_LIFETIME_SECONDS)
                .send()
                .await?;
            answered(answer.db_user(), answer.db_password())
        }
        (RedshiftTarget::Workgroup(workgroup), _) => {
            let answer = aws_sdk_redshiftserverless::Client::new(config)
                .get_credentials()
                .workgroup_name(workgroup)
                .db_name(database.database)
                .duration_seconds(PASSWORD_LIFETIME_SECONDS)
                .send()
                .await?;
            answered(answer.db_user(), answer.db_password())
        }
    }
}

fn answered(user: Option<&str>, password: Option<&str>) -> Result<RedshiftLogin, RedshiftError> {
    Ok(RedshiftLogin {
        user: user
            .filter(|user| !user.is_empty())
            .ok_or(RedshiftError::Incomplete("user"))?
            .to_owned(),
        password: Password::new(password.ok_or(RedshiftError::Incomplete("password"))?),
    })
}

#[cfg(test)]
mod tests;
