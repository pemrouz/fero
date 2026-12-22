//! Repair from a peer, the kernel's half (spec/HEAL.md 2.12, step G13's
//! kernel half), every row with every rule on. Its rows are in
//! `repairs/rows.rs`, so that `repair_plants.rs` can run them with one rule
//! switched off.

extern crate alloc;

mod repairs;

/// Every row, with HEAL 7.3 item 15's seam off, the default, and on.
#[test]
fn every_row_is_green() {
    let mut red = Vec::new();
    for by_term in [false, true] {
        repairs::set_by_term(by_term);
        for (name, row) in repairs::rows::ROWS {
            if let Err(why) = row() {
                red.push(format!("{name}, the seam {}: {why}", if by_term { "on" } else { "off" }));
            }
        }
    }
    repairs::set_by_term(false);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
