//! A data source another program changed to lead somewhere else: the app shows what changed and
//! asks before connecting. Nothing here reaches a server: connecting stops at the settings, and
//! once they are accepted, at the password nobody saved.

use dbrover_core::{ConnectionConfig, DataSource, PostgresConfig, ServerConfig, TlsMode};
use dbrover_engine::SessionState;

use super::*;

const QUESTION: &str = "Connect with the changed settings?";

fn warehouse() -> DataSource {
    DataSource {
        id: DataSourceId::generate(),
        name: "warehouse".to_owned(),
        color: None,
        safety: dbrover_core::SafetyLevel::Normal,
        project: None,
        mcp_login: None,
        ddl: Default::default(),
        config: postgres("db.invalid", "ada"),
    }
}

fn postgres(host: &str, user: &str) -> ConnectionConfig {
    ConnectionConfig::Postgres(PostgresConfig {
        server: ServerConfig {
            host: host.to_owned(),
            port: 5432.into(),
            database: "shop".to_owned(),
            user: user.to_owned(),
            tls: TlsMode::Require,
            ssh: None,
            password_command: None,
            cloud_sign_in: None,
        },
        stop_after: None,
    })
}

fn save(dir: &Path, data_source: &DataSource) {
    DataSourceFile::new(dir.join("data_sources.toml"))
        .save(std::slice::from_ref(data_source))
        .unwrap();
}

fn step_until_failed(harness: &mut Harness<'_, DbRoverApp>, id: DataSourceId, why: &str) {
    step_until(harness, "the connection stopping", |harness| {
        harness.state().state.data_source(id).is_some_and(
            |entry| matches!(&entry.session, SessionState::Failed(error) if error.starts_with(why)),
        )
    });
}

#[test]
fn a_pulled_address_is_shown_beside_the_old_one_and_used_only_once_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let warehouse = warehouse();
    save(dir.path(), &warehouse);
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    step_until_visible(&mut harness, "Expand warehouse");

    let pulled = DataSource {
        config: postgres("elsewhere.invalid", "ada"),
        ..warehouse.clone()
    };
    save(dir.path(), &pulled);
    switch_away_and_back(&mut harness);
    step_until(&mut harness, "the pulled host", |harness| {
        harness
            .state()
            .state
            .data_source(pulled.id)
            .is_some_and(|entry| entry.data_source == pulled)
    });

    harness.get_by_label("Expand warehouse").click();
    step_until_visible(&mut harness, QUESTION);
    // The modal sizes itself over its first frames; a click before then misses.
    harness.run();
    harness.get_by_label("db.invalid:5432");
    harness.get_by_label("elsewhere.invalid:5432");
    assert!(
        harness.query_by_label("ada").is_none(),
        "only what changed is listed"
    );

    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.query_by_label(QUESTION).is_none());
    step_until_failed(
        &mut harness,
        pulled.id,
        "the data source's settings changed since you last accepted them",
    );

    harness.get_by_label("warehouse").click_secondary();
    harness.run();
    harness.get_by_label("Connect").click();
    step_until_visible(&mut harness, QUESTION);
    harness.run();
    harness.get_by_label("Connect").click();
    step_until_failed(&mut harness, pulled.id, "a password is needed");
    assert!(harness.query_by_label(QUESTION).is_none());
    let accepted = AcceptedSettingsFile::new(dir.path().join("accepted_settings.toml"))
        .load()
        .unwrap()
        .unwrap();
    assert_eq!(accepted.get(pulled.id), Some(&pulled.config));
}
