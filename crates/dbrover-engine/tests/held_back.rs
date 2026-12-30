//! Safety levels and MCP permissions that another program made looser in the settings files: the
//! stricter ones hold until the user agrees.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use common::{TestEngine, sqlite_data_source};
use dbrover_core::{DataSource, ProjectId, SafetyLevel};
use dbrover_engine::{Command, Event, HeldBack, PasswordUpdate, SettingsCheck};
use dbrover_store::{
    AcceptedSettingsFile, DataSourceFile, ImportPlan, McpGrant, McpPermissions, Project,
    ProjectFile, ProjectSlug, Projects,
};

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    /// Writes `data_sources.toml`, as a pull does.
    fn write(&self, data_source: &DataSource) {
        self.data_sources()
            .save(std::slice::from_ref(data_source))
            .unwrap();
    }

    fn data_sources(&self) -> DataSourceFile {
        DataSourceFile::new(self.path().join("data_sources.toml"))
    }

    fn write_projects(&self, projects: &Projects) {
        ProjectFile::new(self.path().join("projects.toml"))
            .save(projects)
            .unwrap();
    }

    fn start(&self) -> TestEngine {
        TestEngine::start(&self.path().join("data_sources.toml"), Arc::default())
    }

    /// What a front end that can't ask, such as `dbrover mcp`, goes by.
    async fn check(&self) -> SettingsCheck {
        let file = AcceptedSettingsFile::new(self.path().join("accepted_settings.toml"));
        SettingsCheck::load(&file).await
    }
}

fn shop(dir: &Folder, safety: SafetyLevel) -> DataSource {
    DataSource {
        safety,
        ..sqlite_data_source(dir.path().join("shop.db"))
    }
}

fn at(data_source: &DataSource, safety: SafetyLevel) -> DataSource {
    DataSource {
        safety,
        ..data_source.clone()
    }
}

fn looser_levels(data_sources: &[&DataSource]) -> Event {
    Event::HeldBack(HeldBack {
        safety: data_sources.iter().map(|ds| (ds.id, ds.safety)).collect(),
        mcp: BTreeMap::new(),
    })
}

fn saving(data_source: &DataSource) -> Command {
    Command::SaveDataSource {
        data_source: data_source.clone(),
        password: PasswordUpdate::Keep,
        ssh_secret: PasswordUpdate::Keep,
    }
}

#[test]
fn a_pulled_level_is_used_at_once_if_stricter_and_once_chosen_if_looser() {
    let dir = Folder::new();
    let normal = shop(&dir, SafetyLevel::Normal);
    let read_only = at(&normal, SafetyLevel::ReadOnly);
    dir.write(&normal);
    let mut engine = dir.start();
    engine.expect_started(vec![normal.clone()]);

    dir.write(&read_only);
    engine.send(Command::LookForOutsideChanges);
    engine.expect(Event::DataSourceSaved(read_only.clone()));

    dir.write(&normal);
    engine.send(Command::LookForOutsideChanges);
    engine.expect(Event::DataSourceSaved(read_only.clone()));
    engine.expect(looser_levels(&[&normal]));
    assert_eq!(
        dir.data_sources().load().unwrap(),
        std::slice::from_ref(&normal),
        "the file is left as it was pulled"
    );

    engine.send(saving(&normal));
    engine.expect(Event::DataSourceSaved(normal.clone()));
    engine.expect(looser_levels(&[]));
    engine.shut_down();
}

#[test]
fn a_level_loosened_while_dbrover_was_closed_is_held_back_too() {
    let dir = Folder::new();
    let careful = shop(&dir, SafetyLevel::Careful);
    dir.write(&careful);
    let mut engine = dir.start();
    engine.expect_started(vec![careful.clone()]);
    engine.shut_down();

    let normal = at(&careful, SafetyLevel::Normal);
    dir.write(&normal);
    let mut engine = dir.start();
    engine.expect_started(vec![careful.clone()]);
    engine.expect(looser_levels(&[&normal]));

    let archive = DataSource {
        name: "archive".to_owned(),
        ..normal.clone()
    };
    engine.send(Command::ApplyImport(ImportPlan {
        projects: Vec::new(),
        data_sources: vec![archive.clone()],
    }));
    engine.expect(Event::DataSourceSaved(at(&archive, SafetyLevel::Careful)));
    engine.expect(Event::ImportApplied(Ok(())));
    engine.shut_down();
}

fn one_project(project: &Project) -> Projects {
    Projects {
        projects: vec![project.clone()],
        ..Projects::default()
    }
}

fn held_back(project: &Project, what: &[&'static str]) -> Event {
    Event::HeldBack(HeldBack {
        safety: BTreeMap::new(),
        mcp: BTreeMap::from([(project.id, what.to_vec())]),
    })
}

fn grant(project: &Project) -> McpGrant {
    one_project(project).mcp_grant(project)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pulled_permission_waits_for_the_user() {
    let dir = Folder::new();
    let mut project = Project::new(
        ProjectId::generate(),
        "Shop".to_owned(),
        ProjectSlug::from_name("Shop"),
    );
    project.mcp_enabled = true;
    let before = project.clone();
    dir.write_projects(&one_project(&project));
    let mut engine = dir.start();
    engine.expect_started_with_projects(one_project(&project), vec![]);

    project.mcp.write = Some(true);
    dir.write_projects(&one_project(&project));
    engine.send(Command::LookForOutsideChanges);
    engine.expect(Event::ProjectSaved(project.clone()));
    engine.expect(held_back(&project, &["write"]));
    let held = dir
        .check()
        .await
        .accepted_mcp_grant(project.id, &grant(&project));
    assert_eq!(held, grant(&before));

    // Other defaults of the user's own take effect, and what was pulled still waits.
    let defaults = McpPermissions {
        reports: true,
        ..McpPermissions::default()
    };
    engine.send(Command::SaveMcpDefaults(defaults.clone()));
    engine.expect(Event::McpDefaultsSaved(defaults.clone()));
    let everything = McpGrant {
        enabled: true,
        permissions: project.mcp.apply_to(&defaults),
    };
    let held = dir
        .check()
        .await
        .accepted_mcp_grant(project.id, &everything);
    assert_eq!(everything.beyond(&held), ["write"]);

    engine.send(Command::SaveProjectMcp {
        id: project.id,
        mcp_enabled: true,
        overrides: project.mcp.clone(),
    });
    engine.expect(Event::ProjectSaved(project.clone()));
    engine.expect(Event::HeldBack(HeldBack::default()));
    let held = dir
        .check()
        .await
        .accepted_mcp_grant(project.id, &everything);
    assert_eq!(held, everything);
    tokio::task::spawn_blocking(move || engine.shut_down())
        .await
        .unwrap();
}

#[test]
fn a_pulled_project_is_off_for_mcp_clients_until_allowed() {
    let dir = Folder::new();
    dir.write_projects(&Projects::default());
    let mut engine = dir.start();
    engine.expect_started(vec![]);

    let mut project = Project::new(
        ProjectId::generate(),
        "Shop".to_owned(),
        ProjectSlug::from_name("Shop"),
    );
    project.mcp_enabled = true;
    dir.write_projects(&one_project(&project));
    engine.send(Command::LookForOutsideChanges);
    engine.expect(Event::ProjectSaved(project.clone()));
    engine.expect(held_back(&project, &["using the project"]));
    engine.shut_down();
}
