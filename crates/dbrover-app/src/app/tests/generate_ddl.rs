//! Generate DDL… (W20) through the whole app against SQLite: the tab opened from the
//! explorer, a column unticked and remembered as a rule, and Copy DDL following the rule.

use super::*;

/// How many text editors hold `text`: the preview, or a console's.
fn editors_showing(harness: &Harness<'_, DbRoverApp>, text: &str) -> usize {
    let holds = egui_kittest::kittest::By::new().predicate(move |node| {
        node.role() == Role::MultilineTextInput
            && node.value().is_some_and(|value| value.contains(text))
    });
    harness.query_all(holds).count()
}

fn menu_on(harness: &mut Harness<'_, DbRoverApp>, node: &str, item: &str) {
    harness.get_by_label(node).click_secondary();
    harness.run_steps(2);
    harness.get_by_label(item).click();
    harness.run();
}

#[test]
fn leaves_out_a_column_remembers_it_and_copy_ddl_follows() {
    let dir = tempfile::tempdir().unwrap();
    let shop = save_shop(
        dir.path(),
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, total REAL, _loaded_at TEXT);
         CREATE INDEX orders_loaded ON orders (_loaded_at);",
    );
    let (_layer, feed) = log_console::pipeline();
    let mut harness = start_app(dir.path(), feed);
    for expand in ["Expand shop", "Expand main", "Expand tables"] {
        step_until_visible(&mut harness, expand);
        harness.get_by_label(expand).click();
    }
    step_until_visible(&mut harness, "orders");

    menu_on(&mut harness, "orders", "Generate DDL\u{2026}");
    step_until(&mut harness, "the tables read", |harness| {
        harness.state().generate.states() == ["1 tables"]
    });
    harness.run();
    assert_eq!(
        editors_showing(&harness, "CREATE TABLE main.orders"),
        1,
        "{:?}",
        harness.state().generate.states()
    );
    assert_eq!(editors_showing(&harness, "_loaded_at TEXT"), 1);
    assert_eq!(editors_showing(&harness, "CREATE INDEX orders_loaded"), 1);

    harness.get_by_label("_loaded_at").click();
    harness.run();
    assert_eq!(editors_showing(&harness, "_loaded_at"), 0, "unticked");
    assert_eq!(editors_showing(&harness, "total REAL"), 1);

    harness.get_by_label("Remember these columns").click();
    step_until(&mut harness, "the rule saved", |harness| {
        harness
            .state()
            .state
            .data_source(shop.id)
            .is_some_and(|entry| entry.data_source.ddl.leave_out == ["orders._loaded_at"])
    });
    harness.run();
    assert_eq!(
        editors_showing(&harness, "_loaded_at"),
        0,
        "now by the rule"
    );

    menu_on(&mut harness, "orders", "Copy DDL");
    step_until(&mut harness, "Copy DDL's notice", |harness| {
        harness.state().ddl_notice.is_some()
    });
    assert_eq!(
        harness.state().ddl_notice,
        Some(Ok(
            "Copied the DDL of orders, without 1 column (shop's rules)".to_owned()
        ))
    );
}
