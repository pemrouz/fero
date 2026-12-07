//! The F-flow event table, every row with every rule on (client DESIGN
//! 5.3). Its rows are in `common/rows.rs`, so that `plants.rs` can run them
//! with one rule switched off.

extern crate alloc;

mod common;

#[test]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in common::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
