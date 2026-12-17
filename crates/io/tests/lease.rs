//! The lease table (spec/SHELL.md 5.3; 2.4, "As built at H2"): each row of
//! `tests/common/rows.rs` with every rule on. `tests/plants.rs` runs the
//! same rows with each rule switched off in turn.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn the_lease_table() {
    let mut red = Vec::new();
    for (name, row) in common::rows::ROWS {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
