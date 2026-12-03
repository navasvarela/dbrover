//! The editor ergonomics milestone's exit (W21, `docs/editor-ergonomics.md`), driven through the
//! whole app against SQLite.

use super::*;

/// A few frames for a key to take effect. Not `run()`: the console saving itself keeps the UI
/// repainting.
fn settle(harness: &mut Harness<'_, DbRoverApp>) {
    harness.run_steps(3);
}

/// The editor of the `pane`th console, counting from 0 in the order the panes are drawn.
fn editor<'h>(harness: &'h Harness<'_, DbRoverApp>, pane: usize) -> egui_kittest::Node<'h> {
    harness
        .get_all_by_role(Role::MultilineTextInput)
        .nth(pane)
        .expect("the console's editor")
}

fn text_of(harness: &Harness<'_, DbRoverApp>, pane: usize) -> String {
    editor(harness, pane).value().unwrap_or_default()
}

fn keys(harness: &mut Harness<'_, DbRoverApp>, pane: usize, typed: &str) {
    editor(harness, pane).type_text(typed);
    settle(harness);
}

fn press(harness: &mut Harness<'_, DbRoverApp>, modifiers: egui::Modifiers, key: egui::Key) {
    harness.key_press_modifiers(modifiers, key);
    settle(harness);
}

/// Esc twice: the first closes a completion list if one is open, the second leaves insert mode.
fn escape(harness: &mut Harness<'_, DbRoverApp>) {
    press(harness, egui::Modifiers::NONE, egui::Key::Escape);
    press(harness, egui::Modifiers::NONE, egui::Key::Escape);
}

/// ⌘C, read in the frame the copy happens in: a frame for the key's release would replace
/// the output it is in. egui-winit turns ⌘C into a copy event, which is what the grid reads.
fn copy(harness: &mut Harness<'_, DbRoverApp>) -> Option<String> {
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = copied(harness);
    settle(harness);
    copied
}

fn quick_open(harness: &mut Harness<'_, DbRoverApp>, text: &str) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::P);
    harness.run_steps(2);
    harness.event(egui::Event::Text(text.to_owned()));
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    settle(harness);
}

fn toggle_vim(harness: &mut Harness<'_, DbRoverApp>) {
    harness.get_by_label("Code").click();
    harness.run_steps(2);
    harness.get_by_label("Vim mode").click();
    settle(harness);
}

/// The milestone's exit: toggling comments, the grid's keys, Quick open, split panes, and Vim
/// mode on and off again. That ↓ moves only the grid clicked last, with two consoles side by
/// side, is checked here as far as the clipboard shows it.
#[test]
fn w21_exit() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (customer TEXT, note TEXT);
         INSERT INTO orders VALUES ('ada', 'a1'), ('bob', 'b1'), ('cy', 'c1');
         CREATE TABLE order_items (id INTEGER PRIMARY KEY);",
    );
    let saved = dir.path().join("exit.sql");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let answer = saved.clone();
    harness.state_mut().pick_sql_save_path = Box::new(move |_| Some(answer.clone()));
    open_console(&mut harness);
    let first = harness.state_mut().focused_console();

    // ⌘/ on two selected lines comments them, and gives them back, one undo step each.
    keys(&mut harness, 0, "SELECT 1;\nSELECT 2;");
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::A);
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Slash);
    assert_eq!(text_of(&harness, 0), "-- SELECT 1;\n-- SELECT 2;");
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Slash);
    assert_eq!(text_of(&harness, 0), "SELECT 1;\nSELECT 2;");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    step_until(&mut harness, "one undo taking one toggle back", |harness| {
        text_of(harness, 0) == "-- SELECT 1;\n-- SELECT 2;"
    });

    // A click on a cell, ↓ ↓ ⇧→ selects two cells of the third row, and ⌘C copies them.
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::A);
    keys(&mut harness, 0, "SELECT customer, note FROM orders;");
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Enter);
    step_until_visible(&mut harness, "3 rows");
    harness.get_by_label("ada").click();
    settle(&mut harness);
    press(&mut harness, egui::Modifiers::NONE, egui::Key::ArrowDown);
    press(&mut harness, egui::Modifiers::NONE, egui::Key::ArrowDown);
    press(&mut harness, egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    assert_eq!(
        copy(&mut harness).as_deref().map(str::trim_end),
        Some("cy\tc1")
    );

    // `>format` runs Format SQL on the statement at the cursor.
    editor(&harness, 0).click();
    settle(&mut harness);
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::A);
    keys(&mut harness, 0, "select customer from orders;");
    quick_open(&mut harness, ">format");
    step_until(&mut harness, "the statement formatted", |harness| {
        text_of(harness, 0).starts_with("SELECT")
    });

    // ⌘P `ordit` ↵ selects `order_items` in the explorer, which has loaded the tables.
    for name in ["shop", "main", "tables"] {
        step_until(&mut harness, "the node to expand or collapse", |harness| {
            harness.query_by_label(&format!("Expand {name}")).is_some()
                || harness
                    .query_by_label(&format!("Collapse {name}"))
                    .is_some()
        });
        if let Some(expander) = harness.query_by_label(&format!("Expand {name}")) {
            expander.click();
        }
        settle(&mut harness);
    }
    step_until_visible(&mut harness, "order_items");
    quick_open(&mut harness, "ordit");
    let (_, selected) = harness
        .state()
        .explorer_options
        .selected
        .clone()
        .expect("a node is selected");
    assert_eq!(
        selected.last().map(|segment| segment.name.as_str()),
        Some("order_items")
    );

    // ⌘\ opens a second console on the shop to the right; ⌘1 and ⌘2 move between them.
    editor(&harness, 0).click();
    settle(&mut harness);
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Backslash);
    step_until(&mut harness, "a second console", |harness| {
        harness.state().open_consoles().count() == 2
    });
    let second = harness.state_mut().focused_console();
    assert_ne!(first, second);
    editor(&harness, 1).focus();
    settle(&mut harness);
    keys(&mut harness, 1, "SELECT note FROM orders;");
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Enter);
    step_until(&mut harness, "the second console's rows", |harness| {
        harness.get_all_by_label("a1").count() == 2
    });
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Num1);
    assert_eq!(harness.state_mut().focused_console(), first);
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Num2);
    assert_eq!(harness.state_mut().focused_console(), second);
    // The first console's grid shows `a1` too, to the left of the second's.
    harness
        .get_all_by_label("a1")
        .max_by(|a, b| a.rect().center().x.total_cmp(&b.rect().center().x))
        .expect("the second console's a1")
        .click();
    settle(&mut harness);
    press(&mut harness, egui::Modifiers::NONE, egui::Key::ArrowDown);
    assert_eq!(copy(&mut harness).as_deref().map(str::trim_end), Some("b1"));

    // With Vim mode on: `dap` deletes a statement and its blank line, and `u` brings it back.
    toggle_vim(&mut harness);
    step_until_visible(&mut harness, "NORMAL");
    editor(&harness, 0).focus();
    settle(&mut harness);
    keys(&mut harness, 0, "ggdGiSELECT 1;\n\nSELECT 2;");
    escape(&mut harness);
    keys(&mut harness, 0, "ggdap");
    assert_eq!(text_of(&harness, 0), "SELECT 2;");
    keys(&mut harness, 0, "u");
    assert_eq!(text_of(&harness, 0), "SELECT 1;\n\nSELECT 2;");

    // `.` after `ciwfoo<Esc>` changes the next word too.
    keys(&mut harness, 0, "ggdGione two three");
    escape(&mut harness);
    keys(&mut harness, 0, "0ciwfoo");
    escape(&mut harness);
    keys(&mut harness, 0, "w.");
    assert_eq!(text_of(&harness, 0), "foo foo three");

    // `/order` then `n` goes to the second match.
    keys(&mut harness, 0, "ggdGiorder order order;");
    escape(&mut harness);
    keys(&mut harness, 0, "0/order");
    press(&mut harness, egui::Modifiers::NONE, egui::Key::Enter);
    keys(&mut harness, 0, "nx");
    assert_eq!(text_of(&harness, 0), "order order rder;");

    // ⌘↵ still runs.
    keys(
        &mut harness,
        0,
        "ggdGiSELECT customer FROM orders WHERE note = 'c1';",
    );
    escape(&mut harness);
    press(&mut harness, egui::Modifiers::COMMAND, egui::Key::Enter);
    step_until_visible(&mut harness, "1 row");

    // `:w` saves the console, asking where since it has no file yet.
    keys(&mut harness, 0, ":w");
    press(&mut harness, egui::Modifiers::NONE, egui::Key::Enter);
    step_until(&mut harness, "the console written to its file", |_| {
        std::fs::read_to_string(&saved)
            .is_ok_and(|text| text == "SELECT customer FROM orders WHERE note = 'c1';")
    });

    // With Vim mode off, the editor types and undoes as before.
    toggle_vim(&mut harness);
    step_until(&mut harness, "Vim mode off", |harness| {
        harness.query_by_label("NORMAL").is_none()
    });
    editor(&harness, 0).focus();
    settle(&mut harness);
    let before = text_of(&harness, 0);
    keys(&mut harness, 0, " -- done");
    assert_eq!(text_of(&harness, 0).len(), before.len() + " -- done".len());
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    step_until(&mut harness, "the typing undone", |harness| {
        text_of(harness, 0) == before
    });
}
