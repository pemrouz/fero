//! The table of machines (spec/HEAL.md 2.1, step G4's kernel half), every
//! row with every rule on. Its rows are in `machines/rows.rs`, so that
//! `members_plants.rs` can run them with one rule switched off.

mod machines;

#[test]
#[ignore = "the table's rows, before the table's code: red on its door"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in machines::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
