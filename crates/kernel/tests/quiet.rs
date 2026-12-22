//! Quiet groups' kernel half (spec/HEAL.md 2.9, step G11's kernel half),
//! every row with every rule on. Its rows are in `quiets/rows.rs`, so that
//! `quiet_plants.rs` can run them with one rule switched off.

mod quiets;

#[test]
#[ignore = "the rows come before the code: `quiet.rs` is its door alone"]
fn every_row_is_green() {
    let mut red = Vec::new();
    for (name, row) in quiets::rows::ROWS {
        if let Err(why) = row() {
            red.push(format!("{name}: {why}"));
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
