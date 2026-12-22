//! A clean stop, a drain and a leave (spec/HEAL.md 2.7, step G10's kernel
//! half), every row with every rule on. Its rows are in `stops/rows.rs`,
//! so that `stop_plants.rs` can run them with one rule switched off; the
//! leader's run on healing's worlds (`heals/`).

extern crate alloc;

mod heals;
mod stops;

/// The red rows of a table.
fn red(rows: &[(&str, stops::Row)]) -> Vec<String> {
    rows.iter().filter_map(|(name, row)| row().err().map(|why| format!("{name}: {why}"))).collect()
}

#[test]
#[ignore = "the code comes in the next commit"]
fn every_row_is_green() {
    let red = red(stops::rows::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
