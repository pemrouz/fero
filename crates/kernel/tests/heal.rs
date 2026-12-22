//! Growth, healing and the hand-back (spec/HEAL.md 2.4, 2.5 and 2.6, steps
//! G5's later part, G8's and G9's kernel halves), every row with every
//! rule on. Its rows are in `heals/rows.rs` and `heals/backs.rs`, so that
//! `heal_plants.rs` can run them with one rule switched off.

extern crate alloc;

mod heals;

/// The red rows of a table.
fn red(rows: &[(&str, heals::Row)]) -> Vec<String> {
    rows.iter().filter_map(|(name, row)| row().err().map(|why| format!("{name}: {why}"))).collect()
}

#[test]
fn every_row_is_green() {
    let red = red(heals::rows::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

/// The hand-back's rows (HEAL 2.6), ignored until its code lands: on the
/// door every row is red.
#[test]
#[ignore = "heal.rs's hand-back is a door until its code lands"]
fn every_hand_back_row_is_green() {
    let red = red(heals::backs::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
