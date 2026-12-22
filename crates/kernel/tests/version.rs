//! Settings, versions and the fold version (spec/HEAL.md 2.14, step G10's
//! kernel half), every row with every rule on. Its rows are in
//! `versions/rows.rs`, so that `version_plants.rs` can run them with one
//! rule switched off.

extern crate alloc;

mod heals;
mod versions;

/// The red rows of a table.
fn red(rows: &[(&str, versions::Row)]) -> Vec<String> {
    rows.iter().filter_map(|(name, row)| row().err().map(|why| format!("{name}: {why}"))).collect()
}

#[test]
#[ignore = "the code comes in the next commit"]
fn every_row_is_green() {
    let red = red(versions::rows::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
