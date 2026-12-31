//! The model of methods that act alone (spec/STEPS.md 6), by its reading:
//! each step the model keeps ran as if nothing else did, and each of the ten
//! planted mistakes is caught.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::beside::alone::alone;
use sim::beside::Seen;
use sim::beside::Wrong;

/// The first of `n` seeds that is red with `wrong`, and its text.
fn first_red(n: u64, wrong: Wrong) -> Option<(u64, String)> {
    (1..=n).find_map(|seed| {
        let e = catch_unwind(AssertUnwindSafe(|| alone(seed, Some(wrong), &mut Seen::default()))).err()?;
        let text = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| (*s).to_owned()));
        Some((seed, text.unwrap_or_default()))
    })
}

#[test]
fn steps_act_alone() {
    let mut seen = Seen::default();
    for seed in 1..=1000 {
        alone(seed, None, &mut seen);
    }
    for kind in [
        "a step kept",
        "a step kept that wrote nothing",
        "a step kept after a clash",
        "a step let go behind one that did not end",
        "a step refused conflict",
        "a step's answer checked",
        "a step's write refused",
        "a late question",
        "a call answered unknown",
        "a drop",
        "a loss",
    ] {
        assert!(seen.count(kind) > 0, "{kind}, never: {seen:?}");
    }
}

#[test]
fn each_planted_mistake_is_caught() {
    use Wrong::{Behind, Dropped, Early, GoesOn, Late, Marked, NewRow, Refusal, Stay, Unchecked};
    let (alone, order) = ("a step did not act alone", "steps kept out of the order taken");
    let needless = "a clash with nothing changed";
    for (wrong, says) in [
        (Unchecked, alone),
        (NewRow, alone),
        (Refusal, alone),
        (Early, "an answer left before the log end it was judged on committed"),
        (GoesOn, order),
        (Stay, needless),
        (Late, "a call answered twice"),
        (Dropped, alone),
        (Marked, needless),
        (Behind, alone),
    ] {
        let (seed, text) = first_red(100, wrong).unwrap_or_else(|| panic!("{wrong:?}: no seed of 100 is red"));
        assert!(text.contains(says), "{wrong:?}, seed {seed}: {text}");
    }
}
