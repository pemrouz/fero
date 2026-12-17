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

/// The power-cut sweep, the journal table's heavy row (SHELL 2.5, "H3's
/// review fixes").
#[test]
fn the_power_cut_sweep() {
    for (name, row) in common::jrows::HEAVY_ROWS {
        if let Err(why) = row() {
            panic!("{name}: {why}");
        }
    }
}
