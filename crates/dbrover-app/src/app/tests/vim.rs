//! Vim mode in a console's editor (W21i), driven through the whole app against SQLite.

use super::*;

/// A few frames for a key to take effect. Not `run()`: the console saving itself keeps the UI
/// repainting.
fn settle(harness: &mut Harness<'_, DbRoverApp>) {
    harness.run_steps(3);
}

fn turn_vim_on(dir: &Path) {
    std::fs::write(dir.join("settings.toml"), "[editor]\nvim = true\n").unwrap();
}

fn press(harness: &mut Harness<'_, DbRoverApp>, keys: &str) {
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text(keys);
    settle(harness);
}

#[test]
fn types_in_insert_mode_and_edits_in_normal_mode_with_one_undo_per_change() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    turn_vim_on(dir.path());
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    harness.get_by_label("NORMAL");

    press(&mut harness, "x");
    assert_eq!(editor_text(&harness), "", "normal mode types nothing");
    // The `;` closes the completion list, which Esc would close first.
    press(&mut harness, "iSELECT 1 FROM orders;");
    harness.get_by_label("INSERT");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    harness.get_by_label("NORMAL");

    // Esc left insert mode and kept the keyboard: `0dw` still reaches the editor.
    press(&mut harness, "0d");
    harness.get_by_label("d");
    press(&mut harness, "w");
    assert_eq!(editor_text(&harness), "1 FROM orders;");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "SELECT 1 FROM orders;");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut harness);
    assert_eq!(
        editor_text(&harness),
        "",
        "what insert mode typed is one step"
    );
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "SELECT 1 FROM orders;");
}

#[test]
fn undo_while_typing_leaves_insert_mode_and_takes_the_typing_back() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    turn_vim_on(dir.path());
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);

    press(&mut harness, "iSELECT 1");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut harness);
    assert_eq!(editor_text(&harness), "");
    harness.get_by_label("NORMAL");
}

#[test]
fn the_code_menu_turns_vim_mode_on_and_saves_it() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    assert!(harness.query_by_label("NORMAL").is_none());

    harness.get_by_label("Code").click();
    harness.run_steps(2);
    harness.get_by_label("Vim mode").click();
    step_until(&mut harness, "the settings file", |_| {
        std::fs::read_to_string(dir.path().join("settings.toml"))
            .is_ok_and(|text| text.contains("[editor]\nvim = true\n"))
    });
    // The toolbar is drawn before the editor, which starts Vim mode.
    step_until(&mut harness, "the mode line", |harness| {
        harness.query_by_label("NORMAL").is_some()
    });
}

#[test]
fn esc_closes_the_completion_list_first_and_leaves_insert_mode_second() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    turn_vim_on(dir.path());
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);

    press(&mut harness, "iSELECT * FROM ord");
    step_until_visible(&mut harness, "orders");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    assert!(
        harness.query_by_label("orders").is_none(),
        "the list closed"
    );
    harness.get_by_label("INSERT");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    harness.get_by_label("NORMAL");
    press(&mut harness, "x");
    assert_eq!(
        editor_text(&harness),
        "SELECT * FROM or",
        "normal mode doesn't open the list"
    );
    assert!(harness.query_by_label("orders").is_none());
}
