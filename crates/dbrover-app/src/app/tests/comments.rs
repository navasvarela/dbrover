//! Toggle comment (W21b), driven through the whole app against SQLite.

use super::*;

/// A few frames for a key to take effect. Not `run()`: the console saving itself keeps the UI
/// repainting.
fn settle(harness: &mut Harness<'_, DbRoverApp>) {
    harness.run_steps(3);
}

#[test]
fn the_comment_key_toggles_the_lines_in_one_undo_step_each() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    let text = "SELECT 1;\n  SELECT 2;";
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text(text);
    settle(&mut harness);

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "SELECT 1;\n  -- SELECT 2;");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "-- SELECT 1;\n--   -- SELECT 2;");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "SELECT 1;\n  -- SELECT 2;");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    step_until(&mut harness, "one undo taking one toggle back", |harness| {
        editor_text(harness) == "-- SELECT 1;\n--   -- SELECT 2;"
    });
}
