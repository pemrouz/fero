//! The model of a check of the app's own on each write (spec/RULES.md 5), by
//! its reading, and each of its six planted mistakes caught.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::beside::alone::checked;
use sim::beside::Seen;
use sim::beside::Wrong;

#[test]
fn each_write_lands_on_the_row_its_check_saw() {
    let mut seen = Seen::default();
    for seed in 1..=300 {
        checked(seed, None, &mut seen);
    }
    for kind in [
        "a write that waits for its check",
        "a write that needs no check",
        "a write logged with no check",
        "a look for many writes",
        "a clash of checked writes",
        "a checked write judged",
        "a write its check refused",
        "a refusal checked",
        "a line a loss ends",
        "a step kept",
        "a drop",
        "a loss",
    ] {
        assert!(seen.count(kind) > 0, "{kind}, never: {seen:?}");
    }
}

#[test]
fn each_planted_mistake_is_caught() {
    use Wrong::{Applied, Blind, Past, Soon, Stale, Twice};
    let (row, no) = ("a write landed on a row its check refuses", "a refusal its check does not give");
    let twice = "a write landed twice or out of order";
    for (wrong, says) in [
        (Blind, [row, no]),
        (Past, [row, no]),
        (Twice, [twice, twice]),
        (Stale, [row, no]),
        (Applied, [row, no]),
        (Soon, ["a refusal left before the row it read had committed"; 2]),
    ] {
        let red = (1..=100).find_map(|seed| {
            let e = catch_unwind(AssertUnwindSafe(|| checked(seed, Some(wrong), &mut Seen::default()))).err()?;
            Some((seed, e.downcast_ref::<String>().cloned().unwrap_or_default()))
        });
        let (seed, text) = red.unwrap_or_else(|| panic!("{wrong:?}: no seed of 100 is red"));
        assert!(says.iter().any(|s| text.contains(s)), "{wrong:?}, seed {seed}: {text}");
    }
}
