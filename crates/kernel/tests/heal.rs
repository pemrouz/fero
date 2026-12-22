//! Growth and healing (spec/HEAL.md 2.4 and 2.5, steps G5's later part and
//! G8's kernel half), every row with every rule on. Its rows are in
//! `heals/rows.rs`, so that `heal_plants.rs` can run them with one rule
//! switched off.

extern crate alloc;

mod heals;

#[test]
#[ignore = "the rows come before the code: heal.rs is a door until its code lands"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in heals::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
