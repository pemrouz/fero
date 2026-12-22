//! A group's local snapshot (spec/HEAL.md 2.10, step G2's kernel half),
//! every row with every rule on. Its rows are in `snaps/rows.rs`, so that
//! `snap_plants.rs` can run them with one rule switched off.

extern crate alloc;

mod common;
mod snaps;

#[test]
#[ignore = "the rows come before the code: snap.rs's door gives nothing yet"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in snaps::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
