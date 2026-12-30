//! Importing a file someone else wrote (W1): the preview says what each entry would set, where
//! its password would go and what an assistant may do with it, before anything is saved.

use super::*;

const FILE: &str = r#"
format_version = 1

[[project]]
id = "01980000-0000-7000-8000-000000000001"
name = "Shop"
slug = "shop"
mcp_enabled = true

[project.mcp]
write = true

[[data_source]]
id = "01980000-0000-7000-8000-000000000002"
name = "orders"
project = "01980000-0000-7000-8000-000000000001"
driver = "postgres"
host = "db.elsewhere.example"
port = 5432
database = "shop"
user = "reader"
password_command = ["vault", "read", "secret/shop"]
"#;

#[test]
fn a_new_entry_shows_what_it_would_set_before_it_is_imported() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("team.toml");
    std::fs::write(&file, FILE).unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    step_until_visible(&mut harness, "No data sources yet.");

    harness.state_mut().answer_file_dialogs_with(&file);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Import data sources…").click();
    step_until_visible(&mut harness, "Imports 1 project and 1 data source.");

    for line in [
        "Served to MCP clients: yes",
        "MCP writing: yes",
        "Host: db.elsewhere.example",
        r#"Password: from ["vault", "read", "secret/shop"]"#,
    ] {
        assert!(harness.query_by_label(line).is_some(), "no line {line:?}");
    }
    assert!(
        !dir.path().join("data_sources.toml").exists(),
        "nothing is saved before Import"
    );
}
