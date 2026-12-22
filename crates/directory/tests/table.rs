//! The directory's table (spec/HEAL.md 5.1, "the crate's table"), every row
//! with every rule on. Its rows are in `common/rows.rs`, so that
//! `plants.rs` can run them with one rule switched off.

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
