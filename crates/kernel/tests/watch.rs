//! The watchdog (spec/HEAL.md 2.8, step G12's kernel half), every row with
//! every rule on. Its rows are in `watches/rows.rs`, so that
//! `watch_plants.rs` can run them with one rule switched off; the
//! hand-away's run on healing's worlds (`heals/`).

extern crate alloc;

mod heals;
mod watches;

/// The red rows of a table.
fn red(rows: &[(&str, watches::Row)]) -> Vec<String> {
    rows.iter().filter_map(|(name, row)| row().err().map(|why| format!("{name}: {why}"))).collect()
}

#[test]
#[ignore = "the rows come before the code: on the door they are red"]
fn every_row_is_green() {
    let red = red(watches::rows::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
