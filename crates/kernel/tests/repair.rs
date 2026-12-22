//! Repair from a peer, the kernel's half (spec/HEAL.md 2.12, step G13's
//! kernel half), every row with every rule on. Its rows are in
//! `repairs/rows.rs`, so that `repair_plants.rs` can run them with one rule
//! switched off.

extern crate alloc;

mod repairs;

#[test]
#[ignore = "the rows come before the code: the door gives nothing yet"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in repairs::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
