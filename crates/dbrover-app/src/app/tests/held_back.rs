//! Settings another program made looser: the app says what waits, and lets the user agree.

use dbrover_core::{DataSource, ProjectId, SafetyLevel};
use dbrover_engine::HeldBack;
use dbrover_store::{Project, ProjectSlug, Projects};

use super::*;

fn save(dir: &Path, data_source: &DataSource) {
    DataSourceFile::new(dir.join("data_sources.toml"))
        .save(std::slice::from_ref(data_source))
        .unwrap();
}

fn save_projects(dir: &Path, project: &Project) {
    ProjectFile::new(dir.join("projects.toml"))
        .save(&Projects {
            projects: vec![project.clone()],
            ..Projects::default()
        })
        .unwrap();
}

fn step_until_held_back(harness: &mut Harness<'_, DbRoverApp>, what: &str) {
    step_until(harness, what, |harness| {
        harness.state().state.held_back != HeldBack::default()
    });
}

#[test]
fn a_loosened_safety_level_is_said_in_the_dialog_and_chosen_there() {
    let dir = tempfile::tempdir().unwrap();
    let shop = DataSource {
        safety: SafetyLevel::ReadOnly,
        ..save_shop(dir.path(), "CREATE TABLE t (id INTEGER)")
    };
    save(dir.path(), &shop);
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    step_until_visible(&mut harness, "Expand shop");

    save(
        dir.path(),
        &DataSource {
            safety: SafetyLevel::Normal,
            ..shop.clone()
        },
    );
    switch_away_and_back(&mut harness);
    step_until_held_back(&mut harness, "the pulled level being held back");
    let entry = harness.state().state.data_source(shop.id).unwrap();
    assert_eq!(entry.data_source.safety, SafetyLevel::ReadOnly);

    harness.get_by_label("shop").click_secondary();
    harness.run();
    harness.get_by_label("Edit…").click();
    harness.run();
    let note = "data_sources.toml says Normal. DbRover keeps Read-only until you choose another \
                level here.";
    harness.get_by_label(note);
    harness.get_by_label("Normal").click();
    harness.run();
    assert!(harness.query_by_label(note).is_none());
    harness.get_by_label("Save").click();
    step_until(&mut harness, "the chosen level", |harness| {
        let entry = harness.state().state.data_source(shop.id).unwrap();
        entry.data_source.safety == SafetyLevel::Normal
            && harness.state().state.held_back == HeldBack::default()
    });
}

#[test]
fn a_loosened_projects_page_says_so_until_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::new(
        ProjectId::generate(),
        "Analytics".to_owned(),
        ProjectSlug::from_name("Analytics"),
    );
    project.mcp_enabled = true;
    save_projects(dir.path(), &project);
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    step_until_visible(&mut harness, "Collapse Analytics");

    project.mcp.write = Some(true);
    save_projects(dir.path(), &project);
    switch_away_and_back(&mut harness);
    step_until_held_back(&mut harness, "the pulled permission being held back");

    harness.get_by_label("Analytics").click_secondary();
    harness.run();
    harness.get_by_label("Project settings…").click();
    harness.run();
    let note = "projects.toml allows MCP clients more than you agreed to on this computer: \
                write. They can't until you allow it here.";
    harness.get_by_label(note);
    harness.get_by_label("Allow").click();
    step_until(&mut harness, "the permission being allowed", |harness| {
        harness.state().state.held_back == HeldBack::default()
    });
    harness.run();
    assert!(harness.query_by_label(note).is_none());
}
