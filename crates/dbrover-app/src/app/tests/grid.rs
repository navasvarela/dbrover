//! Power in the grid (W5), driven through the whole app against SQLite.

use egui_kittest::kittest::NodeT;

use super::*;

/// The orders as the database has them, by id.
fn orders(dir: &Path) -> Vec<(i64, String)> {
    let connection = rusqlite::Connection::open(dir.join("shop.db")).unwrap();
    let mut statement = connection
        .prepare("SELECT id, customer FROM orders ORDER BY id")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// The grid's filter field, by its hint, while the database sorts and filters.
fn grid_filter<'a>(harness: &'a Harness<'_, DbRoverApp>) -> egui_kittest::Node<'a> {
    harness.get_by(|node| {
        node.role() == Role::TextInput && node.placeholder() == Some("Filter every row, then Enter")
    })
}

/// Waits until a submit has been answered: the pending changes and "Saving…" are gone.
fn wait_for_submit(harness: &mut Harness<'_, DbRoverApp>) {
    step_until(harness, "the changes being saved", |harness| {
        harness.query_by_label_contains("changed cell").is_none()
            && harness.query_by_label_contains("new row").is_none()
            && harness.query_by_label("Saving…").is_none()
    });
}

#[test]
fn adds_edits_and_deletes_rows_in_one_submit() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT NOT NULL DEFAULT 'walk-in');
         INSERT INTO orders VALUES (1, 'ada'), (2, 'bob');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "2 rows");
    rename_ada(&mut harness);

    harness.get_by_label("bob").click_secondary();
    harness.run();
    harness.get_by_label("Delete row").click();
    harness.run();
    harness.get_by_label("Add row").click();
    harness.run();
    harness.get_by_label("1 changed cell · 1 new row · 1 deleted row");
    // The new row's id has no default but SQLite numbers it; its customer has one.
    harness.get_by_label("DEFAULT").click_secondary();
    harness.run();
    harness.get_by_label("Edit value").click();
    harness.run();
    harness
        .get_by(|node| node.role() == Role::TextInput && node.is_focused())
        .type_text("cy");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(harness.query_by_label("DEFAULT").is_none());

    harness.get_by_label("Submit").click();
    wait_for_submit(&mut harness);
    // Adding a row runs the statement again, so the id SQLite gave it shows: the deleted
    // row's, since the delete ran first.
    step_until(&mut harness, "the statement running again", |harness| {
        harness.query_by_label("cy").is_some() && harness.query_by_label("bob").is_none()
    });
    assert_eq!(
        orders(dir.path()),
        [(1, "Ada Lovelace".to_owned()), (2, "cy".to_owned())]
    );
}

#[test]
fn a_failed_submit_names_the_new_row_and_keeps_every_change() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT NOT NULL);
         INSERT INTO orders VALUES (1, 'ada');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");
    rename_ada(&mut harness);
    harness.get_by_label("Add row").click();
    harness.run();

    // The customer column has no default and refuses NULL.
    harness.get_by_label("Submit").click();
    step_until_visible(&mut harness, "New row 1: NOT NULL constraint failed");
    harness.get_by_label("1 changed cell · 1 new row");
    assert_eq!(orders(dir.path()), [(1, "ada".to_owned())]);

    harness.get_by_label("Revert").click();
    harness.run();
    assert!(harness.query_by_label("Add row").is_some());
    assert!(harness.query_by_label_contains("new row").is_none());
}

/// From an order to its customer through the key's link, then from the customer back to their
/// orders through Referencing rows: each opens in a new console.
#[test]
fn follows_a_foreign_key_to_its_row_and_back_to_the_rows_that_refer_to_it() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT);
         CREATE TABLE orders (id INTEGER PRIMARY KEY,
             customer_id INTEGER REFERENCES customers (id));
         INSERT INTO customers VALUES (7, 'ada'), (8, 'bob');
         INSERT INTO orders VALUES (10, 8), (11, 7), (12, 8);",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "3 rows");
    // Add row shows once the table is described, and with it its keys.
    step_until_visible(&mut harness, "Add row");

    harness.get_by_label("7").click_secondary();
    harness.run();
    harness.get_by_label("Open customers row").click();
    step_until_visible(&mut harness, "ada");
    harness.get_by_label_contains("1 rows");
    assert!(harness.query_by_label("bob").is_none());
    step_until_visible(&mut harness, "Add row");

    harness.get_by_label("ada").click_secondary();
    harness.run();
    harness.get_by_label_contains("Referencing rows").click();
    harness.run();
    harness.get_by_label("orders.customer_id").click();
    step_until_visible(&mut harness, "11");
    harness.get_by_label_contains("1 rows");
    assert!(harness.query_by_label("10").is_none());
}

/// With In the database ticked, sorting and filtering run the statement again wrapped, so
/// they cover rows that weren't loaded, and the rows stay editable.
#[test]
fn sorts_and_filters_every_row_in_the_database() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 600)
         INSERT INTO orders SELECT i, 'customer ' || i FROM n;",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "500 rows, more available");
    step_until_visible(&mut harness, "Add row");

    harness.get_by_label("In the database").click();
    harness.run();
    harness.get_by_label("id").click();
    step_until_visible(&mut harness, "id ▲");
    step_until_visible(&mut harness, "Sorted and filtered by the database");
    harness.get_by_label("id ▲").click();
    step_until_visible(&mut harness, "customer 600");

    grid_filter(&harness).focus();
    harness.run();
    grid_filter(&harness).type_text("ER 59");
    harness.key_press(egui::Key::Enter);
    // customer 59 and customer 590 to 599, sorted by id descending.
    step_until_visible(&mut harness, "11 rows");
    harness.get_by_label("customer 599");
    assert!(harness.query_by_label("customer 600").is_none());
    step_until_visible(&mut harness, "Add row");

    harness.get_by_label("In the database").click();
    step_until_visible(&mut harness, "500 rows, more available");
    harness.get_by_label("customer 1");
}

/// Export › All rows runs the statement again and writes every row, not only the 500 loaded;
/// sorted in the database, the file is in the grid's order.
#[test]
fn exports_every_row_not_only_those_loaded() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 600)
         INSERT INTO orders SELECT i, 'customer ' || i FROM n;",
    );
    let export_path = dir.path().join("orders.csv");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = export_path.clone();
    harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
    open_orders(&mut harness, "500 rows, more available");
    step_until_visible(&mut harness, "Add row");
    harness.get_by_label("In the database").click();
    harness.run();
    harness.get_by_label("id").click();
    step_until_visible(&mut harness, "id ▲");
    harness.get_by_label("id ▲").click();
    step_until_visible(&mut harness, "customer 600");

    open_export_dialog(&mut harness, "All rows", None);
    confirm_export(&mut harness);
    step_until_visible(&mut harness, "Exported 600 rows");

    let text = std::fs::read_to_string(&export_path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 601);
    assert_eq!(
        (lines[0], lines[1], lines[600]),
        ("id,customer", "600,customer 600", "1,customer 1")
    );
}

/// Export › Loaded rows offers every format, each saved under its own extension: CSV for
/// Excel starts with a byte order mark, Markdown writes a table, the SQL formats write to the
/// table the grid edits, and Excel and Parquet write their own kinds of file.
#[test]
fn exports_the_loaded_rows_in_other_formats() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'Zoë | Ltd'), (2, NULL);",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (folder, paths) = (dir.path().to_owned(), picked.clone());
    harness.state_mut().pick_export_path = Box::new(move |file, _| {
        let mut paths = paths.lock().unwrap();
        let path = folder.join(format!("orders{}.{}", paths.len(), file.extension));
        paths.push(path.clone());
        Some(path)
    });
    open_orders(&mut harness, "2 rows");
    step_until_visible(&mut harness, "Add row");

    let expected = [
        (
            "CSV for Excel",
            "\u{feff}id,customer\r\n1,Zoë | Ltd\r\n2,\r\n",
        ),
        (
            "Markdown",
            "| id | customer |\n| --- | --- |\n| 1 | Zoë \\| Ltd |\n| 2 | NULL |\n",
        ),
        (
            "SQL INSERT",
            "INSERT INTO \"main\".\"orders\" (\"id\", \"customer\") VALUES (1, 'Zoë | Ltd');\n\
             INSERT INTO \"main\".\"orders\" (\"id\", \"customer\") VALUES (2, NULL);\n",
        ),
        (
            "SQL UPDATE",
            "UPDATE \"main\".\"orders\" SET \"customer\" = 'Zoë | Ltd' WHERE \"id\" = '1';\n\
             UPDATE \"main\".\"orders\" SET \"customer\" = NULL WHERE \"id\" = '2';\n",
        ),
    ];
    for (index, (format, contents)) in expected.into_iter().enumerate() {
        open_export_dialog(&mut harness, "Loaded rows", Some(format));
        confirm_export(&mut harness);
        step_until_visible(&mut harness, &format!("orders{index}."));
        let path = picked.lock().unwrap()[index].clone();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            contents,
            "{format}"
        );
    }
    for (index, (format, magic)) in [("Excel", &b"PK"[..]), ("Parquet", &b"PAR1"[..])]
        .into_iter()
        .enumerate()
    {
        open_export_dialog(&mut harness, "Loaded rows", Some(format));
        confirm_export(&mut harness);
        step_until_visible(&mut harness, &format!("orders{}.", index + 4));
        let file = std::fs::read(&picked.lock().unwrap()[index + 4]).unwrap();
        assert!(
            file.starts_with(magic),
            "{format} starts with its magic number"
        );
    }
    let extensions: Vec<String> = picked
        .lock()
        .unwrap()
        .iter()
        .filter_map(|path| Some(path.extension()?.to_str()?.to_owned()))
        .collect();
    assert_eq!(extensions, ["csv", "md", "sql", "sql", "xlsx", "parquet"]);
}

/// For rows of no one table, UPDATE is greyed out and INSERT asks for the table's name.
#[test]
fn asks_which_table_to_insert_rows_of_no_one_table_into() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'a');",
    );
    let export_path = dir.path().join("copy.sql");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = export_path.clone();
    harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
    open_console(&mut harness);
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text("SELECT a.id, b.customer FROM orders a JOIN orders b USING (id)");
    harness.run();
    harness.get_by_label("Run").click();
    step_until_visible(&mut harness, "Read-only");

    open_export_dialog(&mut harness, "Loaded rows", None);
    assert!(
        harness
            .get_by_label("SQL UPDATE")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("SQL INSERT").click();
    harness.run();
    harness.get_by_label_contains("Name the table to insert into");
    let export = harness.get_all_by_label("Export…").last().unwrap();
    assert!(export.accesskit_node().is_disabled());

    let table = harness.get_by_role_and_label(Role::TextInput, "Table");
    table.click();
    harness.run();
    harness
        .get_by_role_and_label(Role::TextInput, "Table")
        .type_text("archive");
    harness.run();
    confirm_export(&mut harness);
    step_until_visible(&mut harness, "copy.sql");
    assert_eq!(
        std::fs::read_to_string(&export_path).unwrap(),
        "INSERT INTO \"archive\" (\"id\", \"customer\") VALUES (1, 'a');\n"
    );
}

/// The dialog starts from the format and options used last, CSV for Excel shown by name.
#[test]
fn remembers_the_format_and_options_used_last() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'a;b');",
    );
    let export_path = dir.path().join("orders.csv");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = export_path.clone();
    harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
    open_orders(&mut harness, "1 row");

    open_export_dialog(&mut harness, "Loaded rows", Some("CSV for Excel"));
    harness.get_by_label("Semicolon").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::CheckBox, "Header with the column names")
        .click();
    harness.run();
    confirm_export(&mut harness);
    step_until_visible(&mut harness, "Exported 1 rows");
    assert_eq!(
        std::fs::read_to_string(&export_path).unwrap(),
        "\u{feff}1;\"a;b\"\r\n"
    );

    open_export_dialog(&mut harness, "Loaded rows", None);
    for shown in ["CSV", "Semicolon"] {
        assert!(is_chosen(&harness, shown), "{shown} is chosen");
    }
    assert_eq!(
        harness.state().export_choices.format,
        dbrover_export::ExportFormat::Csv
    );
    assert!(!harness.state().export_choices.options.csv.header);
}

/// Copy as ›, Copy with headers (⇧⌘C) and Copy row, from the cell menu and the keys; the
/// selected columns of the selected rows, as ⌘C copies them.
#[test]
fn copies_the_selected_cells_in_other_formats() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'Zoë | Ltd'), (2, 'tab' || char(9) || 'quote\"');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "2 rows");
    step_until_visible(&mut harness, "Add row");

    let copy_as = |harness: &mut Harness<'_, DbRoverApp>, cell: &str, format: &str| {
        harness.get_by_label(cell).click_secondary();
        harness.run();
        harness.get_by_label("Copy as ⏵").click();
        harness.run();
        harness.get_by_label(format).click();
        harness.step();
        copied(harness)
    };
    assert_eq!(
        copy_as(&mut harness, "Zoë | Ltd", "Markdown").as_deref(),
        Some("| customer |\n| --- |\n| Zoë \\| Ltd |\n")
    );
    harness.run();

    // The row number comes first, then the id cell.
    harness.get_all_by_label("1").last().unwrap().click();
    harness.run();
    harness
        .get_by_label("Zoë | Ltd")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run();
    assert_eq!(
        copy_as(&mut harness, "Zoë | Ltd", "SQL INSERT").as_deref(),
        Some("INSERT INTO \"main\".\"orders\" (\"id\", \"customer\") VALUES (1, 'Zoë | Ltd');\n")
    );
    harness.run();

    // The press alone, in a frame of its own: a frame for its release would replace the
    // output the copy is in.
    harness.event(egui::Event::Key {
        key: egui::Key::C,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    });
    harness.step();
    assert_eq!(
        copied(&harness).as_deref(),
        Some("id\tcustomer\n1\tZoë | Ltd\n")
    );
    harness.run();

    harness.get_by_label("tab\tquote\"").click_secondary();
    harness.run();
    harness.get_by_label("Copy row").click();
    harness.step();
    assert_eq!(copied(&harness).as_deref(), Some("2\t\"tab\tquote\"\"\""));
}

/// The arrows move the selection from the clicked cell, ⇧ with an arrow extends it, and the
/// copy keys copy what the keys selected (W21c). A click in the editor takes the keys back.
#[test]
fn the_arrows_move_and_extend_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'ada'), (2, 'bob'), (3, 'cy');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "3 rows");
    step_until_visible(&mut harness, "Add row");

    harness.get_by_label("ada").click();
    harness.run();
    for (modifiers, key) in [
        (egui::Modifiers::NONE, egui::Key::ArrowDown),
        (egui::Modifiers::NONE, egui::Key::ArrowDown),
        (egui::Modifiers::SHIFT, egui::Key::ArrowLeft),
    ] {
        harness.key_press_modifiers(modifiers, key);
        harness.run();
    }
    let copy_with_headers = |harness: &mut Harness<'_, DbRoverApp>| {
        // The press alone, in a frame of its own: a frame for its release would replace the
        // output the copy is in.
        harness.event(egui::Event::Key {
            key: egui::Key::C,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        });
        harness.step();
        let copied = copied(harness);
        harness.run();
        copied
    };
    assert_eq!(
        copy_with_headers(&mut harness).as_deref(),
        Some("id\tcustomer\n3\tcy\n")
    );

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::ArrowUp,
    );
    harness.run();
    assert_eq!(
        copy_with_headers(&mut harness).as_deref(),
        Some("id\tcustomer\n1\tada\n2\tbob\n3\tcy\n")
    );

    harness.get_by_role(Role::MultilineTextInput).click();
    harness.run();
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    assert_eq!(copy_with_headers(&mut harness), None);
}

/// Export data… on a table writes every row on the explorer's connection; the dialog shows the
/// table's columns once described, and closes once the export starts, which the status bar
/// follows.
#[test]
fn exports_a_table_from_the_explorer() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT);
         INSERT INTO orders VALUES (1, 'a'), (2, NULL);",
    );
    let export_path = dir.path().join("orders.csv");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = export_path.clone();
    harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
    for expand in ["Expand shop", "Expand main", "Expand tables"] {
        step_until_visible(&mut harness, expand);
        harness.get_by_label(expand).click();
    }
    step_until_visible(&mut harness, "Expand orders");
    harness.get_by_label("orders").click_secondary();
    harness.run();
    harness.get_by_label("Export data…").click();
    harness.run();
    step_until_visible(&mut harness, "id,customer");

    confirm_export(&mut harness);
    assert!(harness.state().export_dialog.is_none());
    step_until_visible(&mut harness, "Exported 2 rows");
    assert_eq!(
        std::fs::read_to_string(&export_path).unwrap(),
        "id,customer\r\n1,a\r\n2,\r\n"
    );
}

/// Run to file (⌥⌘↵) asks for the format and file, then the statement's parameters, and writes
/// its rows without loading the grid, which says where they went.
#[test]
fn runs_a_statement_straight_to_a_file() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY);
         INSERT INTO orders VALUES (1), (2), (3);",
    );
    let export_path = dir.path().join("big.jsonl");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = export_path.clone();
    harness.state_mut().pick_export_path = Box::new(move |_, _| Some(picked.clone()));
    open_console(&mut harness);
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text("SELECT id FROM orders WHERE id >= :min ORDER BY id");
    // Steps rather than `run`: the console's checks of what was typed keep it repainting.
    harness.run_steps(2);

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        egui::Key::Enter,
    );
    step_until_visible(&mut harness, "Run to file");
    harness.run_steps(2);
    harness.get_by_label("JSON Lines").click();
    harness.run();
    confirm_export(&mut harness);
    step_until_visible(&mut harness, "Parameter values");
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, ":min")
        .type_text("2");
    harness.run();
    harness.key_press(egui::Key::Enter);
    step_until_visible(&mut harness, "Exported 2 rows to");

    assert_eq!(
        std::fs::read_to_string(&export_path).unwrap(),
        "{\"id\":\"2\"}\n{\"id\":\"3\"}\n"
    );
    assert!(
        harness.query_by_label("Add row").is_none(),
        "the grid didn't load the rows"
    );
}

/// Saves `shop` with an orders table at `safety`, starts the app, and opens Import CSV… on
/// the table with `csv` as the file.
fn import_csv_into_orders(
    dir: &Path,
    safety: dbrover_core::SafetyLevel,
    csv: &str,
) -> Harness<'static, DbRoverApp> {
    let shop = save_shop(
        dir,
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT NOT NULL, qty INTEGER,
             note TEXT DEFAULT 'none');
         INSERT INTO orders VALUES (1, 'ada', 1, 'first');",
    );
    DataSourceFile::new(dir.join("data_sources.toml"))
        .save(&[dbrover_core::DataSource { safety, ..shop }])
        .unwrap();
    let file = dir.join("orders.csv");
    std::fs::write(&file, csv).unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir, feed);
    harness.state_mut().pick_csv_file = Box::new(move || Some(file.clone()));
    expand_shop_tables(&mut harness, "orders");
    harness.get_by_label("orders").click_secondary();
    harness.run();
    harness.get_by_label("Import CSV…").click();
    step_until_visible(&mut harness, "Source of customer");
    // The dialog settles where it is centred before a pointer can find its buttons.
    harness.run();
    harness
}

/// The file's columns are matched to the table's by header name, a value that doesn't fit
/// its column is flagged, and Import inserts the rows, the unmatched column at its default.
#[test]
fn imports_a_csv_file_matching_its_columns_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = import_csv_into_orders(
        dir.path(),
        dbrover_core::SafetyLevel::Normal,
        "Customer,ID,Qty\r\nbob,2,3\r\n\"cy, jr\",3,lots\r\n",
    );
    harness.get_by_label("Import into main.orders");
    harness.get_by(|node| {
        node.role() == Role::ComboBox
            && node.label().as_deref() == Some("Source of id")
            && node.value().as_deref() == Some("ID")
    });
    harness.get_by_label_contains("Line 3, qty: \u{201c}lots\u{201d} isn't a whole number");

    harness.get_by_label("Import").click();
    harness.run();
    assert!(harness.query_by_label("Import into main.orders").is_none());
    step_until_visible(&mut harness, "Imported 2 rows into main.orders");
    let connection = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    let imported: Vec<(i64, String, String)> = connection
        .prepare("SELECT id, customer, note FROM orders WHERE id > 1 ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        imported,
        [
            (2, "bob".to_owned(), "none".to_owned()),
            (3, "cy, jr".to_owned(), "none".to_owned())
        ]
    );
}

/// A careful data source asks first; a row the database refuses rolls everything back, and
/// the status bar names its line.
#[test]
fn a_failed_import_names_its_line_and_imports_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = import_csv_into_orders(
        dir.path(),
        dbrover_core::SafetyLevel::Careful,
        "id,customer\n2,bob\n1,again\n",
    );
    harness.get_by_label("Import").click();
    harness.run();
    harness.get_by_label_contains("\u{201c}shop\u{201d} is careful: this inserts the file's rows");
    harness.get_by_label("Import").click();

    step_until_visible(&mut harness, "Line 3: UNIQUE constraint failed: orders.id");
    harness.get_by_label_contains("Nothing was imported into main.orders.");
    let count: i64 = rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM orders", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

/// A JSON value opens as a tree (N0b): an object or array folds and unfolds, numbers stay as
/// written, and each line copies its value or its path.
#[test]
fn opens_a_json_value_as_a_tree_and_copies_a_path() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, detail TEXT);
           INSERT INTO orders VALUES
             (1, '{"items": [{"sku": "a-1", "qty": 2}, {"sku": "b-2", "qty": 1.10}], "gift": true}');"#,
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");

    harness
        .get_by_label_contains(r#"{"items": [{"sku""#)
        .click();
    harness.run();
    harness.key_press(egui::Key::Space);
    harness.run();
    harness.get_by_label("Value of detail");
    harness.get_by_label("[2 items]");
    assert!(
        harness.query_by_label("b-2").is_none(),
        "items starts folded"
    );

    harness.get_by_label("items").click();
    harness.run();
    harness
        .get_all_by_label("{2 fields}")
        .last()
        .unwrap()
        .click();
    harness.run();
    harness.get_by_label("b-2");

    let copy = |harness: &mut Harness<'_, DbRoverApp>, line: &str, item: &str| {
        harness.get_by_label(line).click_secondary();
        harness.run();
        harness.get_by_label(item).click();
        harness.step();
        let text = copied(harness);
        harness.run();
        text
    };
    assert_eq!(
        copy(&mut harness, "1.10", "Copy path").as_deref(),
        Some("items[1].qty")
    );
    assert_eq!(
        copy(&mut harness, "1.10", "Copy value").as_deref(),
        Some("1.10")
    );
    assert_eq!(
        copy(&mut harness, "b-2", "Copy all").as_deref(),
        Some(r#"{"items":[{"sku":"a-1","qty":2},{"sku":"b-2","qty":1.10}],"gift":true}"#)
    );
}

/// A blob kept in the grid is named by its first bytes in the value panel, and one longer than
/// the grid keeps is named in its cell and in the panel, with its size (W19b).
#[test]
fn the_value_panel_names_a_blob_by_its_first_bytes() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);
           INSERT INTO orders VALUES (1, x'89504e470d0a1a0a');"#,
    );
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
    jpeg.resize(100_004, 0);
    rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .execute("INSERT INTO orders VALUES (2, ?1)", [jpeg])
        .unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "2 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("x'89504e470d0a1a0a'").click();
    harness.run();
    harness.get_by_label("Value of photo");
    harness.get_by_label("PNG image, 8 bytes");

    harness.get_by_label("<JPEG image, 100.0 KB>").click();
    harness.run();
    harness.get_by_label("JPEG image, 100.0 KB, longer than the grid keeps");
}

/// W19c: bytes show in the hex view, with the offset, each byte and the bytes as text. A click
/// and a Shift-click select bytes, which Copy as copies; Show as › Text decodes them; Save…
/// writes the value whole.
#[test]
fn shows_bytes_in_the_hex_view_and_copies_and_saves_them() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);
           INSERT INTO orders VALUES (1, x'89504e470d0a1a0a');"#,
    );
    let saved = dir.path().join("photo-1.png");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let answer = saved.clone();
    harness.state_mut().pick_value_path = Box::new(move |name| {
        assert_eq!(name, "photo-1.png");
        Some(answer.clone())
    });
    open_orders(&mut harness, "1 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("x'89504e470d0a1a0a'").click();
    harness.run();
    // The bytes start like a PNG, so the panel tries to draw them first.
    show_as(&harness, "Image").click();
    harness.run();
    harness.get_by_label("Hex").click();
    harness.run();
    harness.get_by_label("00000000  ");

    harness.get_by_label("50").click();
    harness.run();
    harness
        .get_by_label("47")
        .click_modifiers(egui::Modifiers::SHIFT);
    harness.run();
    harness.get_by_label("Offset 0x1, 3 bytes selected");
    harness.get_by_label("Copy as").click();
    harness.run();
    harness.get_by_label("As hex").click();
    harness.step();
    assert_eq!(copied(&harness).as_deref(), Some("50 4E 47"));
    harness.run();

    harness.get_by_label("Save…").click();
    step_until(&mut harness, "the value to be saved", |harness| {
        harness
            .query_by_label_contains("Saved the value to")
            .is_some()
    });
    assert_eq!(
        std::fs::read(&saved).unwrap(),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );

    show_as(&harness, "Hex").click();
    harness.run();
    harness.get_by_label("Text").click();
    harness.run();
    harness.get_by_label("1 byte isn't valid UTF-8, shown as \u{fffd}.");
}

/// A PNG of `width` × `height` opaque pixels, as a test's fixture.
fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// W19d: an image column shows the picture first, with its size in pixels, and copies it as
/// an image; Load from file… sets the cell to a file's bytes, which Submit writes as a blob.
#[test]
fn shows_an_image_and_loads_a_file_into_its_cell() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);",
    );
    rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .execute("INSERT INTO orders VALUES (1, ?1)", [png(3, 2)])
        .unwrap();
    let file = dir.path().join("new.bin");
    std::fs::write(&file, [1, 2, 3]).unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let picked = file.clone();
    harness.state_mut().pick_value_file = Box::new(move || Some(picked.clone()));
    open_orders(&mut harness, "1 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label_contains("x'89504e47").click();
    step_until_visible(&mut harness, "3 × 2 pixels");
    show_as(&harness, "Image");
    harness.get_by_label("Copy as").click();
    harness.run();
    harness.get_by_label("As an image").click();
    harness.step();
    let copied_image = harness.output().platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyImage(image) if image.size == [3, 2]),
    );
    assert!(copied_image, "the image is on the clipboard");
    harness.run();

    harness.get_by_label("Load from file…").click();
    harness.run();
    harness.get_by_label("Loaded 3 bytes into photo; Submit writes it");
    harness.get_by_label("Submit").click();
    wait_for_submit(&mut harness);
    let photo: Vec<u8> = rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .query_row("SELECT photo FROM orders WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(photo, [1, 2, 3]);
}

/// W19e: a geometry, in a GeoPackage blob or as WKT text, is named under the column's name
/// and shown as EWKT or GeoJSON, with its bytes in the hex view.
#[test]
fn shows_a_geometry_as_ewkt_and_geojson() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, location BLOB, area TEXT);",
    );
    let mut geopackage = b"GP\x00\x01".to_vec();
    geopackage.extend(4326_i32.to_le_bytes());
    geopackage.extend([1, 1, 0, 0, 0]);
    geopackage.extend(2.35_f64.to_le_bytes());
    geopackage.extend(48.85_f64.to_le_bytes());
    rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .execute(
            "INSERT INTO orders VALUES (1, ?1, 'POLYGON((0 0, 4 0, 4 4, 0 0))')",
            [geopackage],
        )
        .unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label_contains("x'47500001").click();
    harness.run();
    harness.get_by_label("Point, SRID 4326, 1 point");
    show_as(&harness, "Map").click();
    harness.run();
    harness.get_by_label("Geometry").click();
    harness.run();
    harness.get_by_label("Read from GeoPackage geometry");
    assert!(
        harness
            .query_all_by_value("SRID=4326;POINT (2.35 48.85)")
            .next()
            .is_some()
    );
    harness.get_by_label("GeoJSON").click();
    harness.run();
    assert!(
        harness
            .query_all_by_value(
                "{\n  \"type\": \"Point\",\n  \"coordinates\": [\n    2.35,\n    48.85\n  ]\n}"
            )
            .next()
            .is_some()
    );

    harness
        .get_by_label("POLYGON((0 0, 4 0, 4 4, 0 0))")
        .click();
    harness.run();
    harness.get_by_label("Polygon, 1 ring, 4 points");
    show_as(&harness, "Map").click();
    harness.run();
    harness.get_by_label("Geometry").click();
    harness.run();
    assert!(
        harness
            .query_all_by_value("POLYGON ((0 0, 4 0, 4 4, 0 0))")
            .next()
            .is_some()
    );
}

/// W19f: a geometry shows on a map first; Map of column draws the column's shapes in the
/// loaded rows, and a geographic shape with a latitude past ±90 says it may be swapped.
#[test]
fn draws_a_geometry_and_its_column_on_a_map() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, area TEXT);\
         INSERT INTO orders VALUES\
           (1, 'POLYGON((0 0, 4 0, 4 4, 0 0))'),\
           (2, 'POINT(1 1)'),\
           (3, 'SRID=4326;POINT(2.35 148.85)');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "3 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness
        .get_by_label("POLYGON((0 0, 4 0, 4 4, 0 0))")
        .click();
    harness.run();
    show_as(&harness, "Map");
    harness.get_by_label("Fit");
    harness.get_by_label("Map of column").click();
    harness.run();
    harness.get_by_label("The column's shapes in 3 loaded rows");
    harness.get_by_label("Latitude 148.85, longitude 2.35? The coordinates may be swapped.");

    // Down the column, the map stays the column's.
    harness.get_by_label("POINT(1 1)").click();
    harness.run();
    harness.get_by_label("The column's shapes in 3 loaded rows");
}

/// W19f: a JSON field holding GeoJSON shows on a map from the tree's menu.
#[test]
fn shows_a_json_fields_geojson_on_a_map() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, detail TEXT);
           INSERT INTO orders VALUES
             (1, '{"name": "depot", "where": {"type": "Point", "coordinates": [2.35, 48.85]}}');"#,
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");

    harness.get_by_label_contains(r#"{"name": "depot""#).click();
    harness.run();
    harness.key_press(egui::Key::Space);
    harness.run();
    harness.get_by_label("where").click_secondary();
    harness.run();
    harness.get_by_label("Show on map").click();
    harness.run();
    harness.get_by_label("Back to the tree").click();
    harness.run();
    harness.get_by_label("where");
}

/// W19g: with a tile server chosen, a WGS 84 shape is drawn over its tiles with its
/// attribution, the tiles coming from the engine; a shape in another system stays on plain
/// axes and says why. With none chosen, as in every other test, no tile is asked for: the
/// tests' tile source fails on any server but its own.
#[test]
fn draws_geographic_shapes_over_the_chosen_tiles() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        format!(
            "[value_panel.map_background.tile_server]\n\
             url = \"{}{{z}}/{{x}}/{{y}}.png\"\nattribution = \"© Test tiles\"\n",
            crate::test_support::FAKE_TILE_HOST
        ),
    )
    .unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, area TEXT);\
         INSERT INTO orders VALUES\
           (1, 'SRID=4326;POLYGON((2.33 48.85, 2.36 48.85, 2.36 48.87, 2.33 48.85))'),\
           (2, 'SRID=27700;POINT(530000 180000)');",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "2 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label_contains("SRID=4326;POLYGON").click();
    harness.run();
    show_as(&harness, "Map");
    step_until_visible(&mut harness, "© Test tiles");

    harness.get_by_label_contains("SRID=27700").click();
    harness.run();
    harness.get_by_label(
        "SRID 27700 isn't placed on the map; DbRover converts only between WGS 84 and Web \
         Mercator.",
    );
}

/// The milestone's exit (`docs/value-viewers.md`), on SQLite: a product's photo shows as a
/// picture with its format and size, Save… writes the same bytes, and Show as › Hex shows them
/// with offsets; a 5 MB blob in a keyed table is read when shown, and one in a join says why it
/// can't be (`says_why_a_long_value_of_a_join_cant_be_read_again`); a geometry in SRID 4326 is drawn on axes in longitude and latitude, written as
/// EWKT and GeoJSON, and Map of column selects a row when its shape is clicked; PostGIS's hex
/// EWKB, as recorded from 3.5, shows the same way; and with no map background, no tile is
/// asked for. The servers' part, MySQL's polygon and PostgreSQL's `bytea` read by key, is in
/// the engine's tests (`reads_each_servers_geometries`,
/// `reads_a_long_binary_value_by_its_rows_key_on_each_server`).
#[test]
fn w19_exit() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB, area TEXT);",
    );
    let photo = png(64, 48);
    let mut big = vec![0x1f, 0x8b, 0x08];
    big.resize(5_000_000, 7);
    let connection = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    for (id, value, area) in [
        (
            1,
            photo.clone(),
            "SRID=4326;POLYGON((2.30 48.80, 2.33 48.80, 2.33 48.83, 2.30 48.83, 2.30 48.80))",
        ),
        (
            2,
            big,
            "SRID=4326;POLYGON((2.335 48.80, 2.40 48.80, 2.40 48.85, 2.335 48.80))",
        ),
        (
            3,
            Vec::new(),
            "0101000020E6100000CDCCCCCCCCCC0240CDCCCCCCCC6C4840",
        ),
    ] {
        connection
            .execute(
                "INSERT INTO orders VALUES (?1, ?2, ?3)",
                rusqlite::params![id, value, area],
            )
            .unwrap();
    }
    let saved = dir.path().join("photo.png");
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    let answer = saved.clone();
    harness.state_mut().pick_value_path = Box::new(move |_| Some(answer.clone()));
    open_orders(&mut harness, "3 rows");

    // The photo: drawn, saved byte for byte, then its bytes with offsets.
    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label_contains("x'89504e47").click();
    step_until_visible(&mut harness, "64 × 48 pixels");
    harness.get_by_label_contains("PNG image, ");
    harness.get_by_label("Save…").click();
    step_until(&mut harness, "the photo to be saved", |harness| {
        harness
            .query_by_label_contains("Saved the value to")
            .is_some()
    });
    assert_eq!(std::fs::read(&saved).unwrap(), photo);
    show_as(&harness, "Image").click();
    harness.run();
    harness.get_by_label("Hex").click();
    harness.run();
    harness.get_by_label("00000000  ");

    // The 5 MB blob: named in its cell, read by its key when shown.
    harness.get_by_label("<gzip data, 5.0 MB>").click();
    step_until_visible(&mut harness, "00000000  ");
    harness.get_by_label("1F");

    // A geometry on axes in longitude and latitude, as EWKT and GeoJSON.
    harness
        .get_by_label_contains("SRID=4326;POLYGON((2.30")
        .click();
    harness.run();
    harness.get_by_label("Polygon, SRID 4326, 1 ring, 5 points");
    show_as(&harness, "Map");
    harness.get_by_label("Map of column").click();
    harness.run();
    harness.get_by_label("The column's shapes in 3 loaded rows");
    assert!(
        crate::map_tiles::take_wanted(&harness.ctx).is_empty(),
        "no tile asked for without a map background"
    );

    // A click right of the middle, on the second polygon, which fills the right half of what
    // the map shows, selects its row.
    let map = harness.get_by_label("Map").rect();
    let inner = egui::Rect::from_min_max(
        map.min + egui::vec2(52.0, 0.0),
        map.max - egui::vec2(0.0, 18.0),
    );
    let target = inner.center() + egui::vec2(inner.width() * 0.2, 0.0);
    harness.hover_at(target);
    harness.drag_at(target);
    harness.drop_at(target);
    harness.run();
    harness.get_by_label("Polygon, SRID 4326, 1 ring, 4 points");

    show_as(&harness, "Map").click();
    harness.run();
    harness.get_by_label("Geometry").click();
    harness.run();
    assert!(
        harness
            .query_all_by_value("SRID=4326;POLYGON ((2.335 48.8, 2.4 48.8, 2.4 48.85, 2.335 48.8))")
            .next()
            .is_some()
    );
    harness.get_by_label("GeoJSON").click();
    harness.run();
    let geojson = egui_kittest::kittest::By::new().predicate(|node| {
        node.value()
            .is_some_and(|value| value.contains("\"Polygon\""))
    });
    assert!(harness.query_all(geojson).next().is_some());

    // PostGIS's hex EWKB, as PostGIS 3.5 wrote it.
    harness
        .get_by_label("0101000020E6100000CDCCCCCCCCCC0240CDCCCCCCCC6C4840")
        .click();
    harness.run();
    harness.get_by_label("Point, SRID 4326, 1 point");
}

/// W19c: a value longer than the grid keeps is read again by its row's key when the panel
/// shows it; in rows that come from no one table with a key, the panel says why it can't be.
#[test]
fn reads_a_long_value_again_by_its_rows_key() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);",
    );
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
    jpeg.resize(100_004, 0);
    rusqlite::Connection::open(dir.path().join("shop.db"))
        .unwrap()
        .execute("INSERT INTO orders VALUES (2, ?1)", [jpeg])
        .unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("<JPEG image, 100.0 KB>").click();
    harness.run();
    show_as(&harness, "Image").click();
    harness.run();
    harness.get_by_label("Hex").click();
    step_until_visible(&mut harness, "00000000  ");
    harness.get_by_label("D8");
    harness.get_by_label("E0");
}

/// W19d: a read-only data source's rows can't be edited, but a long value in them is still
/// read again by its row's key, and Load from file… is offered only where the cell is edited.
#[test]
fn reads_a_long_value_by_its_key_on_a_read_only_data_source() {
    let dir = tempfile::tempdir().unwrap();
    let shop = save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);\
         INSERT INTO orders VALUES (2, zeroblob(100000));",
    );
    DataSourceFile::new(dir.path().join("data_sources.toml"))
        .save(&[dbrover_core::DataSource {
            safety: dbrover_core::SafetyLevel::ReadOnly,
            ..shop
        }])
        .unwrap();
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "1 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("<bytes, 100.0 KB>").click();
    step_until_visible(&mut harness, "00000000  ");
    assert!(
        harness
            .get_by_label("Load from file…")
            .accesskit_node()
            .is_disabled(),
        "a read-only data source's cells aren't set from files"
    );
}

/// W19c: rows that come from no one table with a key can't be read again, and the panel says
/// so for a value longer than the grid keeps.
#[test]
fn says_why_a_long_value_of_a_join_cant_be_read_again() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, photo BLOB);\
         INSERT INTO orders VALUES (2, zeroblob(100000));",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_console(&mut harness);
    harness
        .get_by_role(Role::MultilineTextInput)
        .type_text("SELECT o.photo FROM orders o JOIN orders p ON p.id = o.id");
    harness.run();
    harness.get_by_label("Run all").click();
    step_until_visible(&mut harness, "<bytes, 100.0 KB>");
    step_until_runs_finish(&mut harness);

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("<bytes, 100.0 KB>").click();
    harness.run();
    harness.get_by_label_contains("so it can't be read again");
}

/// The value panel (D8g) opens from the grid's toolbar, follows the selected cell, and closes.
#[test]
fn the_value_panel_follows_the_selected_cell() {
    let dir = tempfile::tempdir().unwrap();
    save_shop(
        dir.path(),
        r#"CREATE TABLE orders (id INTEGER PRIMARY KEY, note TEXT);
           INSERT INTO orders VALUES (1, 'first note'), (2, 'second note');"#,
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    open_orders(&mut harness, "2 rows");

    harness.get_by_label("Value").click();
    harness.run();
    harness.get_by_label("Select a cell to see its whole value here.");

    // The panel's text field, not the grid's cell, which holds the same text.
    let shown = |harness: &Harness<'_, DbRoverApp>, text: &str| {
        let in_panel = egui_kittest::kittest::By::new().predicate(move |node| {
            node.role() == Role::MultilineTextInput && node.value().as_deref() == Some(text)
        });
        harness.query_all(in_panel).next().is_some()
    };
    harness.get_by_label("first note").click();
    harness.run();
    harness.get_by_label("Value of note");
    assert!(shown(&harness, "first note"));
    harness.get_by_label("second note").click();
    harness.run();
    assert!(
        shown(&harness, "second note"),
        "the panel follows the selection"
    );
    assert!(!shown(&harness, "first note"));

    harness.get_by_label("Close the value panel").click();
    harness.run();
    assert!(harness.query_by_label("Value of note").is_none());
}
