//! Split panes (W21e), driven through the whole app against SQLite.

use super::*;

/// The main area's panes, each as the consoles it holds.
fn console_panes(harness: &Harness<'_, DbRoverApp>) -> Vec<Vec<ConsoleKey>> {
    let dock = &harness.state().dock;
    let tree = dock.main_surface();
    tree.iter()
        .filter_map(|node| node.tabs())
        .map(|tabs| {
            tabs.iter()
                .filter_map(|tab| match tab {
                    Tab::QueryConsole(key) => Some(key.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .filter(|consoles| !consoles.is_empty())
        .collect()
}

fn focused_console(harness: &mut Harness<'_, DbRoverApp>) -> Option<ConsoleKey> {
    harness.state_mut().focused_console()
}

#[test]
fn split_right_opens_a_console_beside_and_the_number_keys_move_between_panes() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    let first = focused_console(&mut harness).expect("the new console has the focus");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Backslash);
    step_until(&mut harness, "a second pane with a console", |harness| {
        console_panes(harness).len() == 2
    });
    let second = focused_console(&mut harness).expect("the split's console has the focus");
    assert_ne!(first, second);
    assert_eq!(second.data_source, first.data_source);
    assert_eq!(console_panes(&harness)[1], std::slice::from_ref(&second));

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num1);
    harness.run();
    assert_eq!(focused_console(&mut harness).as_ref(), Some(&first));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num2);
    harness.run();
    assert_eq!(focused_console(&mut harness), Some(second));
}
