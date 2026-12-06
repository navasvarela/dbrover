//! Renders every screen for a design review rather than for the manual: the manual's scenes
//! and the screens it has no picture of, each in both themes, in the manual's window and in a
//! narrow one. Ignored by default, because it needs a GPU adapter and writes many files:
//!
//! ```text
//! cargo test -p dbrover-app design_review_screenshots -- --ignored
//! ```
//!
//! Pictures go to `target/design-review`, or `DBROVER_SCREENSHOTS_DIR` when set, as
//! `<scene>-<light|dark>.png` and `<scene>-narrow-<light|dark>.png`.
//! `DBROVER_SCREENSHOTS_ONLY` names the scenes to render, as for the manual. A scene that fails,
//! say because a button it clicks doesn't fit the narrow window, is reported and skipped: that
//! is itself something a review wants to know.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use egui::{Theme, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::{
    Fixture, FixtureSources, SCENES, Scene, has_servers_for, open_settings_page, render_scene,
    theme_name, whole_window,
};
use crate::app::DbRoverApp;

/// About half a 1440-point laptop screen, as when DbRover shares it with an editor: the width
/// where truncated labels and wrapped toolbars show first.
const NARROW_WINDOW: Vec2 = Vec2::new(860.0, 640.0);

/// A scene that only opens a page of the Settings tab.
macro_rules! settings_page {
    ($name:literal, $page:literal) => {
        Scene {
            name: $name,
            data_sources: FixtureSources::Shop,
            play: |harness, _| open_settings_page(harness, $page),
            keeps_pointer: false,
            region: whole_window,
            needs: &[],
        }
    };
}

/// A scene that opens a menu of the menu bar.
macro_rules! menu {
    ($name:literal, $title:literal) => {
        Scene {
            name: $name,
            data_sources: FixtureSources::Shop,
            play: |harness, _| {
                harness.get_by_label($title).click();
                harness.run_ok();
            },
            keeps_pointer: false,
            region: whole_window,
            needs: &[],
        }
    };
}

/// The screens the manual has no picture of.
const REVIEW_SCENES: &[Scene] = &[
    Scene {
        name: "settings-appearance",
        data_sources: FixtureSources::Shop,
        play: open_settings,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    settings_page!("settings-grid", "Grid"),
    settings_page!("settings-value-panel", "Value panel"),
    settings_page!("settings-history", "Query history"),
    settings_page!("settings-activity", "Server activity"),
    settings_page!("settings-data-search", "Data search"),
    settings_page!("settings-dumps", "Dumps"),
    settings_page!("settings-reports", "Reports"),
    settings_page!("settings-updates", "Updates"),
    settings_page!("settings-exports", "Exports"),
    Scene {
        name: "settings-search",
        data_sources: FixtureSources::Shop,
        play: settings_search,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    menu!("menu-file", "File"),
    menu!("menu-view", "View"),
    menu!("menu-code", "Code"),
    menu!("menu-actions", "Actions"),
    menu!("menu-help", "Help"),
    Scene {
        name: "data-source-menu",
        data_sources: FixtureSources::Shop,
        play: |harness, _| {
            harness.get_by_label("shop").click_secondary();
            harness.run_ok();
        },
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "delete-data-source",
        data_sources: FixtureSources::Shop,
        play: delete_data_source,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
    Scene {
        name: "about",
        data_sources: FixtureSources::Shop,
        play: about,
        keeps_pointer: false,
        region: whole_window,
        needs: &[],
    },
];

/// View › Settings…, which opens on Appearance.
fn open_settings(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.get_by_label("View").click();
    harness.run_ok();
    harness.get_by_label_contains("Settings…").click();
    harness.run_ok();
}

/// A search across the pages for a word several of them have.
fn settings_search(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    open_settings_page(harness, "Editor");
    let field = "Search settings";
    harness.get_by_label(field).focus();
    harness.run_ok();
    harness.get_by_label(field).type_text("limit");
    harness.run_ok();
}

fn delete_data_source(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.get_by_label("shop").click_secondary();
    harness.run_ok();
    harness.get_by_label("Delete…").click();
    harness.run_ok();
    harness.run_ok();
}

fn about(harness: &mut Harness<'static, DbRoverApp>, _: &Fixture) {
    harness.get_by_label("Help").click();
    harness.run_ok();
    harness.get_by_label("About DbRover").click();
    harness.run_ok();
    harness.run_ok();
}

#[test]
#[ignore = "needs a GPU adapter and writes many files; run with --ignored"]
fn design_review_screenshots() {
    let out_dir = std::env::var_os("DBROVER_SCREENSHOTS_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-review"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&out_dir).unwrap();
    let only = std::env::var("DBROVER_SCREENSHOTS_ONLY").ok();
    let wanted = |scene: &&Scene| {
        only.as_deref()
            .is_none_or(|names| names.split(',').any(|name| name.trim() == scene.name))
    };
    let mut failed = Vec::new();
    for scene in SCENES
        .iter()
        .chain(REVIEW_SCENES)
        .filter(|scene| has_servers_for(scene))
        .filter(wanted)
    {
        for (suffix, window) in [("", scene.window()), ("-narrow", NARROW_WINDOW)] {
            for theme in [Theme::Light, Theme::Dark] {
                let name = format!("{}{suffix}-{}", scene.name, theme_name(theme));
                let rendered = catch_unwind(AssertUnwindSafe(|| {
                    render_scene(scene, theme, window, scene.region)
                }));
                match rendered {
                    Ok(image) => {
                        let path = out_dir.join(format!("{name}.png"));
                        image.save(&path).unwrap();
                        println!("wrote {}", path.display());
                    }
                    Err(_) => failed.push(name),
                }
            }
        }
    }
    if !failed.is_empty() {
        println!("failed: {}", failed.join(", "));
    }
}
