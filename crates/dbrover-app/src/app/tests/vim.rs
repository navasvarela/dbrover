//! Vim mode in a console's editor (W21i), driven through the whole app against SQLite.

use super::*;

use super::files::{open_from_the_menu, start_with_file};

/// A few frames for a key to take effect. Not `run()`: the console saving itself keeps the UI
/// repainting.
fn settle(harness: &mut Harness<'_, DbRoverApp>) {
    harness.run_steps(3);
}

fn turn_vim_on(dir: &Path) {
    std::fs::write(dir.join("settings.toml"), "[editor]\nvim = true\n").unwrap();
}

fn enter(harness: &mut Harness<'_, DbRoverApp>) {
    harness.key_press(egui::Key::Enter);
    settle(harness);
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

#[test]
fn a_search_goes_to_the_next_match_and_n_to_the_one_after() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    turn_vim_on(dir.path());
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);

    // The `;` closes the completion list, which Esc would close first.
    press(&mut harness, "iorder order order;");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    press(&mut harness, "0/order");
    harness.get_by_label("/order");
    enter(&mut harness);
    assert!(
        harness.query_by_label("/order").is_none(),
        "the line closed"
    );
    press(&mut harness, "nx");
    assert_eq!(editor_text(&harness), "order order rder;");

    press(&mut harness, ":nope");
    enter(&mut harness);
    harness.get_by_label("Not an editor command: nope");
}

#[test]
fn colon_w_saves_a_file_console() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.sql");
    std::fs::write(&file, "select 41;").unwrap();
    turn_vim_on(dir.path());
    let mut harness = start_with_file(dir.path(), &file);
    open_from_the_menu(&mut harness);
    harness.get_by_role(Role::MultilineTextInput).focus();
    settle(&mut harness);

    press(&mut harness, "A -- mine");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    press(&mut harness, ":w");
    enter(&mut harness);
    step_until(&mut harness, "the file being saved", |_| {
        std::fs::read_to_string(&file).is_ok_and(|text| text == "select 41; -- mine")
    });
}

#[test]
fn ctrl_w_moves_between_panes() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    turn_vim_on(dir.path());
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    let first = harness.state_mut().focused_console();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Backslash);
    step_until(&mut harness, "a second console", |harness| {
        harness.state().open_consoles().count() == 2
    });
    let second = harness.state_mut().focused_console();
    assert_ne!(first, second);

    // The second pane's editor is drawn after the first's.
    harness
        .get_all_by_role(Role::MultilineTextInput)
        .nth(1)
        .expect("the second pane's editor")
        .focus();
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::W);
    harness
        .get_all_by_role(Role::MultilineTextInput)
        .nth(1)
        .expect("the second pane's editor")
        .type_text("h");
    settle(&mut harness);
    assert_eq!(harness.state_mut().focused_console(), first);
}
