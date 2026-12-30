//! A database password from a cloud account (C0d, `docs/cloud-data.md`): an RDS IAM token, a
//! Google Cloud token or an Entra ID token, fetched on every connection from the sign-in
//! already on the machine, and never written anywhere. On Redshift, the user too: Redshift's
//! credentials API names the database user the password is for (C7b).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use dbrover_cloud::TokenCache;
use dbrover_cloud::aws::{AwsCredentials, AwsError, AwsSignIn};
use dbrover_cloud::entra::{EntraError, EntraResource, EntraSignIn, EntraTool};
use dbrover_cloud::google::{GoogleError, GoogleSignIn, GoogleTokenUse};
use dbrover_cloud::rds::{self, RdsDatabase};
use dbrover_cloud::redshift::{self, RedshiftDatabase, RedshiftError};
use dbrover_core::{
    AzureTool, CloudSignIn, DriverError, DriverKind, Password, RedshiftSignIn, RedshiftSignInError,
    ServerConfig, TlsMode, is_this_computer,
};

use crate::environment::ProcessEnvironment;

#[derive(Debug, thiserror::Error)]
pub enum CloudSignInError {
    #[error(
        "the data source has both a password command and a cloud sign-in; keep one of them in \
         its settings"
    )]
    Both,
    #[error(
        "a cloud sign-in sends its token to the server, so it needs TLS that can't fall back to \
         plain text: set TLS to require or verify-full"
    )]
    NeedsTls,
    #[error(
        "{} has no sign-in with a cloud account; take cloud_sign_in out of the data source's \
         settings",
        .0.display_name()
    )]
    NotOnThisEngine(DriverKind),
    #[error(transparent)]
    Aws(#[from] AwsError),
    #[error(transparent)]
    Redshift(#[from] RedshiftError),
    #[error(transparent)]
    RedshiftTarget(#[from] RedshiftSignInError),
    #[error(transparent)]
    Google(#[from] GoogleError),
    #[error(transparent)]
    Entra(#[from] EntraError),
    #[error(transparent)]
    Driver(#[from] DriverError),
}

/// What a token is cached for: Entra ID hands out a token per resource.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TokenKey {
    sign_in: CloudSignIn,
    resource: Option<EntraResource>,
}

/// The tokens fetched for each sign-in, kept for the app's lifetime so that every console
/// opened in a row doesn't run `az` or ask Google again.
///
/// Process-wide rather than passed to every place that opens a connection: a token depends
/// only on the sign-in's settings, as the CLIs' own caches do, and the MCP server, the
/// connection test and sessions all open connections through `open::open`.
static TOKENS: LazyLock<Mutex<HashMap<TokenKey, Arc<TokenCache>>>> = LazyLock::new(Mutex::default);

fn cache_for(key: TokenKey) -> Arc<TokenCache> {
    let mut tokens = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
    tokens.entry(key).or_default().clone()
}

/// What a cloud sign-in gives a connection: its password and, on Redshift, the database user
/// the password is for, in place of the data source's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatabaseLogin {
    pub(crate) user: Option<String>,
    pub(crate) password: Password,
}

/// The login `sign_in` gives for `server`, on an engine of `driver`.
///
/// # Errors
///
/// Before anything is asked for, [`CloudSignInError::NotOnThisEngine`] when no service of the
/// engine takes the provider's tokens, and [`CloudSignInError::NeedsTls`] when the token could
/// cross the network in plain text; otherwise [`CloudSignInError`] with the provider's reason
/// when no token can be had.
pub(crate) async fn login(
    sign_in: &CloudSignIn,
    server: &ServerConfig,
    driver: DriverKind,
) -> Result<DatabaseLogin, CloudSignInError> {
    if !driver.cloud_providers().contains(&sign_in.provider()) {
        return Err(CloudSignInError::NotOnThisEngine(driver));
    }
    if !is_this_computer(&server.host) && !always_encrypts(&server.tls, driver) {
        return Err(CloudSignInError::NeedsTls);
    }
    if let (
        CloudSignIn::Aws {
            profile, region, ..
        },
        Some(redshift),
    ) = (sign_in, sign_in.redshift(driver, &server.host))
    {
        return redshift_login(&redshift, profile, region, server).await;
    }
    Ok(DatabaseLogin {
        user: None,
        password: password(sign_in, server, driver).await?,
    })
}

/// Whether `driver` sends a password over TLS or not at all, whatever the server says it can do.
fn always_encrypts(tls: &TlsMode, driver: DriverKind) -> bool {
    match tls {
        TlsMode::Disable => false,
        // SQL Server's `prefer` differs from `require` in name only: `tiberius` gives up on a
        // server that won't encrypt.
        TlsMode::Prefer => driver == DriverKind::SqlServer,
        TlsMode::Require | TlsMode::VerifyFull { .. } => true,
    }
}

/// A user and password from Redshift's credentials API, asked for on every connection: they
/// last 15 minutes, and a connection opened with them outlives them.
async fn redshift_login(
    redshift: &RedshiftSignIn,
    profile: &str,
    region: &str,
    server: &ServerConfig,
) -> Result<DatabaseLogin, CloudSignInError> {
    let endpoint = redshift.endpoint(&server.host)?;
    let region = match (region, &endpoint.region) {
        ("", Some(from_host)) => from_host,
        (region, _) => region,
    };
    let aws = AwsSignIn::from_settings(redshift.credentials, profile, region, &redshift.endpoint);
    let config = aws.sdk_config().await?;
    let database = RedshiftDatabase {
        target: &endpoint.target,
        user: &redshift.user,
        database_user: &server.user,
        database: &server.database,
    };
    let login = redshift::login(&config, &database).await?;
    Ok(DatabaseLogin {
        user: Some(login.user),
        password: login.password,
    })
}

/// The password `sign_in` gives for `server` as the data source's own user.
async fn password(
    sign_in: &CloudSignIn,
    server: &ServerConfig,
    driver: DriverKind,
) -> Result<Password, CloudSignInError> {
    let token = match sign_in {
        CloudSignIn::Aws {
            profile, region, ..
        } => {
            let aws = AwsSignIn {
                credentials: match profile.as_str() {
                    "" => AwsCredentials::DefaultChain,
                    profile => AwsCredentials::Profile(profile.to_owned()),
                },
                region: Some(region.clone()).filter(|region| !region.is_empty()),
                endpoint: None,
            };
            let config = aws.sdk_config().await?;
            let database = RdsDatabase {
                host: &server.host,
                port: server.port_number()?,
                user: &server.user,
            };
            // Made on the machine in microseconds, from credentials AWS's SDK caches itself.
            rds::auth_token(&config, &database).await?
        }
        CloudSignIn::Google { credentials_file } => {
            let google = GoogleSignIn {
                credentials_file: credentials_file.clone(),
            };
            google
                .cached_token(GoogleTokenUse::DatabaseLogin, &ProcessEnvironment)
                .await?
        }
        CloudSignIn::Entra { tool, tenant } => {
            let entra = EntraSignIn {
                tool: match tool {
                    AzureTool::AzureCli => EntraTool::AzureCli,
                    AzureTool::AzureDeveloperCli => EntraTool::AzureDeveloperCli,
                },
                tenant: Some(tenant.clone()).filter(|tenant| !tenant.is_empty()),
            };
            let resource = match driver {
                DriverKind::SqlServer => EntraResource::AzureSql,
                _ => EntraResource::AzureDatabase,
            };
            let key = TokenKey {
                sign_in: sign_in.clone(),
                resource: Some(resource),
            };
            cache_for(key)
                .token(|| async { Ok::<_, CloudSignInError>(entra.token(resource).await?) })
                .await?
        }
    };
    Ok(token.secret)
}

#[cfg(test)]
mod tests {
    use dbrover_core::CloudProvider;

    use super::*;

    /// Refused before a token is asked for, so nothing here signs in to anything.
    #[tokio::test]
    async fn an_engine_no_cloud_account_signs_in_to_gets_no_token() {
        let server = ServerConfig {
            host: "cache.example.com".to_owned(),
            port: 6379.into(),
            database: "0".to_owned(),
            user: "ada".to_owned(),
            tls: TlsMode::Require,
            ssh: None,
            password_command: None,
            cloud_sign_in: None,
        };
        for (driver, provider) in [
            (DriverKind::Redis, CloudProvider::Google),
            (DriverKind::ClickHouse, CloudProvider::Entra),
            (DriverKind::SqlServer, CloudProvider::Google),
        ] {
            let refused = login(&provider.default_sign_in(), &server, driver).await;
            assert!(
                matches!(refused, Err(CloudSignInError::NotOnThisEngine(named)) if named == driver),
                "{driver:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_tls_mode_that_can_fall_back_to_plain_text_doesnt_always_encrypt() {
        let verified = TlsMode::VerifyFull { ca_file: None };
        for (tls, postgres, sql_server) in [
            (TlsMode::Disable, false, false),
            (TlsMode::Prefer, false, true),
            (TlsMode::Require, true, true),
            (verified, true, true),
        ] {
            assert_eq!(
                always_encrypts(&tls, DriverKind::Postgres),
                postgres,
                "{tls:?}"
            );
            assert_eq!(
                always_encrypts(&tls, DriverKind::Mysql),
                postgres,
                "{tls:?}"
            );
            assert_eq!(
                always_encrypts(&tls, DriverKind::SqlServer),
                sql_server,
                "{tls:?}"
            );
        }
    }
}
