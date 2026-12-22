//! A kernel thread a group on real queues and sockets (spec/SHELL.md 2.15
//! item 7; as built at HT4, pick 17, and at HT5, pick 11): the rows of
//! `common/grows.rs` and, for the line's calls and the lapse's two phases,
//! `common/calls.rs`, each named by its row's number on the page. `IO_GROUP_ROW=<name>` runs
//! that row alone, and `IO_GROUP_OFF=<id>` runs with that rule off, to see
//! a row's bite by hand (`tests/plants.rs` sees each in turn).

mod common;

#[test]
fn the_rows_under_group() {
    let mut red = Vec::new();
    let only = std::env::var("IO_GROUP_ROW").ok();
    if let Ok(id) = std::env::var("IO_GROUP_OFF") {
        rule::switch_off(&id);
    }
    for (name, row) in common::grows::GROUP_ROWS.iter().chain(common::calls::CALL_ROWS) {
        if only.as_deref().is_some_and(|o| o != *name) {
            continue;
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
