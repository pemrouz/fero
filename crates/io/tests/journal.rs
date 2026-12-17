//! The journal table (spec/SHELL.md 5.3; 2.5, "As built at H3"): each row
//! of `tests/common/jrows.rs`'s `JOURNAL_ROWS` with every rule on.
//! `tests/plants.rs` runs the same rows with each rule switched off in
//! turn.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn the_journal_table() {
    let mut red = Vec::new();
    for (name, row) in common::jrows::JOURNAL_ROWS {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
