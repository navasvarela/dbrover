//! Redshift's credentials API against exchanges written from its API references and replayed
//! on this machine (`docs/cloud-data.md`, Testing C7 without an account). What they don't show,
//! listed in `exchanges/README.md`, waits for the live check.

use dbrover_core::{RedshiftTarget, RedshiftUser};

use super::*;
use crate::aws::{AwsCredentials, AwsSignIn};
use crate::replay::Replay;

async fn config(replay: &Replay) -> SdkConfig {
    AwsSignIn {
        credentials: AwsCredentials::LocalEmulator,
        region: Some("eu-west-1".to_owned()),
        endpoint: Some(replay.endpoint.clone()),
    }
    .sdk_config()
    .await
    .unwrap()
}

async fn login_with(
    file: &str,
    target: RedshiftTarget,
    user: RedshiftUser,
) -> (Result<RedshiftLogin, RedshiftError>, Replay) {
    let replay = Replay::start(file).await;
    let database = RedshiftDatabase {
        target: &target,
        user: &user,
        database_user: "analyst",
        database: "dev",
    };
    let login = login(&config(&replay).await, &database).await;
    (login, replay)
}

#[tokio::test]
async fn each_sign_in_asks_its_own_call_and_hands_its_user_and_password_on() {
    let cluster = || RedshiftTarget::Cluster("examplecluster".to_owned());
    for (file, target, user, expected_user) in [
        (
            include_str!("exchanges/iam-identity.json"),
            cluster(),
            RedshiftUser::IamIdentity,
            "IAMR:analytics-reader",
        ),
        (
            include_str!("exchanges/database-user.json"),
            cluster(),
            RedshiftUser::DatabaseUser {
                create: true,
                groups: vec!["readers".to_owned(), "reporting".to_owned()],
            },
            "IAMA:analyst",
        ),
        (
            include_str!("exchanges/serverless.json"),
            RedshiftTarget::Workgroup("default-workgroup".to_owned()),
            RedshiftUser::IamIdentity,
            "IAMR:analytics-reader",
        ),
    ] {
        let (login, replay) = login_with(file, target, user).await;
        let login = login.unwrap();
        assert_eq!(login.user, expected_user);
        assert_eq!(login.password.expose(), "EXAMPLEpassword+1");
        let shown = format!("{login:?}");
        assert!(!shown.contains("EXAMPLEpassword"), "{shown}");
        replay.finish();
    }
}

#[tokio::test]
async fn a_refusal_says_redshifts_reason() {
    let (login, replay) = login_with(
        include_str!("exchanges/refused.json"),
        RedshiftTarget::Cluster("nowhere".to_owned()),
        RedshiftUser::IamIdentity,
    )
    .await;
    let error = login.unwrap_err().to_string();
    assert!(
        error.contains("ClusterNotFound") && error.contains("nowhere not found"),
        "{error}"
    );
    replay.finish();
}
