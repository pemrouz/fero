//! Founding, the kernel's half (spec/HEAL.md 2.3, "As built in the
//! kernel"; step G5's founding parts), every row with every rule on. Its
//! rows are in `founds/rows.rs`, so that `found_plants.rs` can run them
//! with one rule switched off.

extern crate alloc;

mod founds;

#[test]
#[ignore = "the rows before the code: the door gives nothing yet"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in founds::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
