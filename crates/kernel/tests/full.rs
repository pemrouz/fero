//! A full disk (spec/HEAL.md 2.11, step G3's kernel half and G13's full
//! follower), every row with every rule on. Its rows are in `fulls/`, so
//! that `full_plants.rs` can run them with one rule switched off; the full
//! follower's run on healing's worlds (`heals/`).

extern crate alloc;

mod common;
mod fulls;
mod heals;

/// The red rows of a table.
fn red(rows: &[(&str, fulls::Row)]) -> Vec<String> {
    rows.iter().filter_map(|(name, row)| row().err().map(|why| format!("{name}: {why}"))).collect()
}

#[test]
#[ignore = "the code comes in the next commit"]
fn every_refusal_row_is_green() {
    let red = red(fulls::rows::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

#[test]
#[ignore = "the code comes in the next commit"]
fn every_full_follower_row_is_green() {
    let red = red(fulls::follow::ROWS);
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

/// Property 1 over three seeds of 200 drawn runs of 60 inputs, each case
/// reached.
#[test]
#[ignore = "the code comes in the next commit"]
fn no_data_write_is_taken_while_short() {
    for seed in [11, 12, 13] {
        let seen = fulls::props::refusal(seed, 200, 60).unwrap_or_else(|why| panic!("{why}"));
        assert!(
            seen.refused > 0
                && seen.kept > 0
                && seen.retaken > 0
                && seen.hands_refused > 0
                && seen.wholes_refused > 0
                && seen.batches_refused > 0,
            "seed {seed}: every case reached: {seen:?}"
        );
    }
}

/// Property 2 over three seeds of 300 drawn worlds of 60 inputs.
#[test]
#[ignore = "the code comes in the next commit"]
fn healing_never_promotes_a_full_follower() {
    for seed in [21, 22, 23] {
        let seen = fulls::props::healing(seed, 300, 60).unwrap_or_else(|why| panic!("{why}"));
        assert!(
            seen.full_learner > 0 && seen.full_gone > 0 && seen.removed_full > 0 && seen.promoted > 0,
            "seed {seed}: every case reached: {seen:?}"
        );
    }
}
