//! Quick open (W21f), driven through the whole app against SQLite.

use super::*;

/// Opens Quick open with `modifiers` and P, and types `text` into it.
fn quick_open(harness: &mut Harness<'_, DbRoverApp>, modifiers: egui::Modifiers, text: &str) {
    harness.key_press_modifiers(modifiers, egui::Key::P);
    harness.run_steps(2);
    assert!(harness.state().quick_open.is_open());
    harness.event(egui::Event::Text(text.to_owned()));
    harness.run_steps(2);
}

fn pick(harness: &mut Harness<'_, DbRoverApp>) {
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!(!harness.state().quick_open.is_open());
}

#[test]
fn quick_open_runs_commands_and_goes_to_data_sources_and_tabs() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(dir.path(), "CREATE TABLE orders (id INTEGER PRIMARY KEY)");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    let first = harness
        .state_mut()
        .focused_console()
        .expect("the new console has the focus");

    quick_open(
        &mut harness,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        "split right",
    );
    pick(&mut harness);
    step_until(&mut harness, "a second pane", |harness| {
        workspace::pane_count(&harness.state().dock) == 2
    });
    let second = harness
        .state_mut()
        .focused_console()
        .expect("the split's console has the focus");
    assert_ne!(second, first);

    let shop = harness.state().state.data_sources.entries()[0]
        .data_source
        .id;
    // The consoles' tabs, "shop" and "shop (2)", match as well and rank before the data
    // source.
    quick_open(&mut harness, egui::Modifiers::COMMAND, "shop");
    harness.key_press(egui::Key::ArrowDown);
    harness.key_press(egui::Key::ArrowDown);
    pick(&mut harness);
    assert_eq!(
        harness.state().explorer_options.selected,
        Some((shop, CatalogPath::root()))
    );

    // "shop (2)": the first console's "shop", and the data source picked last, don't match it.
    let title = harness.state().consoles.by_key()[&second].tab_title();
    quick_open(&mut harness, egui::Modifiers::COMMAND, &title);
    pick(&mut harness);
    assert_eq!(harness.state_mut().focused_console(), Some(second));

    quick_open(
        &mut harness,
        egui::Modifiers::COMMAND,
        "nothing is called this",
    );
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().quick_open.is_open());
}

#[test]
fn quick_open_finds_tables_and_views_and_opens_them_three_ways() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE order_items (id INTEGER PRIMARY KEY);
         CREATE TABLE orders (id INTEGER PRIMARY KEY);
         CREATE VIEW orders_with_items AS SELECT o.id FROM orders o JOIN order_items i;",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    for expand in ["Expand shop", "Expand main", "Expand tables"] {
        step_until_visible(&mut harness, expand);
        harness.get_by_label(expand).click();
    }
    step_until_visible(&mut harness, "order_items");
    harness.get_by_label("Collapse tables").click();
    harness.run_steps(2);

    // ↵ selects the table in the explorer, opening the folder it is in.
    quick_open(&mut harness, egui::Modifiers::COMMAND, "ordit");
    pick(&mut harness);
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
    step_until_visible(&mut harness, "order_items");

    // ⌥↵ opens its data in a console.
    quick_open(&mut harness, egui::Modifiers::COMMAND, "ordit");
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
    step_until(&mut harness, "a console reading the table", |harness| {
        harness
            .state()
            .consoles
            .open_consoles()
            .any(|console| console.text().contains("order_items"))
    });

    // The view's folder was never loaded: the server search finds it, and ⇧↵ shows its
    // definition.
    quick_open(&mut harness, egui::Modifiers::COMMAND, "orders_with");
    step_until(
        &mut harness,
        "the server search finding the view",
        |harness| !harness.state().quick_open.found_on_server().is_empty(),
    );
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    step_until(&mut harness, "the view's definition", |harness| {
        harness
            .state()
            .dock
            .iter_all_tabs()
            .any(|(_, tab)| matches!(tab, Tab::Definition(_)))
    });
}
