//! The kernel held to the plain model on seeded runs (`sim::beside`): each
//! kind of run is green, and each must see the things its list names, or the
//! test fails. `switches.rs` holds which rules of the kernel the runs hold.
//! It names no `wire` or `kernel` item: it reaches the kernel through its
//! path in the simulator.

extern crate alloc;

mod switches;

use sim::beside::{run, Kind, Seen, With};

/// Set in the copy of this test binary that runs as the control.
const CONTROL: &str = "KERNEL_BESIDE_CONTROL";

fn control() -> bool {
    std::env::var_os(CONTROL).is_some()
}

/// Each of `kinds` came.
fn wants(seen: &Seen, kinds: &[&str]) {
    for kind in kinds {
        assert!(seen.count(kind) > 0, "no {kind} came: {seen:#?}");
    }
}

/// Runs seeds 1 to `seeds` of the kind named `name`.
fn runs(name: &str, seeds: u64) -> Seen {
    let kind = Kind::named(name).expect("a kind of run");
    let mut seen = Seen::default();
    for seed in 1..=seeds {
        run(kind, seed, With { off: None, control: control() }, &mut seen);
    }
    seen
}

/// What every run must see.
const WRITES: [&str; 18] = [
    "a write taken",
    "a field set right after one on its row",
    "a remove of nothing",
    "a copy of a write",
    "a repeat answered skipped",
    "a step of several asks",
    "an answer that waited",
    "an ask judged between a seal and its append",
    "an ask judged between a seal and its drop",
    "a seal given a clock below the last writer time",
    "a drop naming a target",
    "a drop naming no leader",
    "a cut of the copy's own entries",
    "a gain with records to fold",
    "a gain of a copy that led before",
    "a loss with answers waiting",
    "an apply behind the asks judged",
    "an apply from bytes on a leader",
];

/// What every run must see of restarts, takes and reads.
const TAKES: [&str; 14] = [
    "a restart of the leader",
    "a restart of a copy that follows",
    "a restart that applied records again",
    "a restart that applied less than was committed",
    "an apply behind the commit after a restart",
    "a gain of a copy that restarted, with records to fold",
    "a notice of a row changed",
    "a notice of a row removed",
    "a notice with the row's bytes",
    "a notice with no bytes, as nothing listened",
    "a take of two records on one row",
    "a row told to read again",
    "a read of a row changed since the take",
    "a read of a row made since the take",
];

/// What a run on few keys must see too.
const REFUSALS: [&str; 18] = [
    "a write refused gap",
    "a conflict, first sent",
    "a conflict, sent again and logged",
    "absent-row, first sent",
    "absent-row, sent again and logged",
    "a bad shape, first sent",
    "a bad shape, sent again and logged",
    "a step __proto__, first sent",
    "a step __proto__, sent again and logged",
    "a remove that would leave a hole, first sent",
    "a remove that would leave a hole, sent again and logged",
    "a step by an inherited name, left out",
    "an array a write made longer",
    "bytes spread by a write below them",
    "a notice of a row left as it was",
    "a row told to read again that was made and removed",
    "a log end ahead of the applied facts",
    "a key only the overlay held",
];

/// What a run with calls must see too.
const CALLS: [&str; 9] = [
    "a call taken",
    "a call handed up",
    "a call refused gap",
    "a copy of a call that waits",
    "a copy of a call told at once",
    "a running call answered unknown at a loss",
    "a running call answered unknown at a drop",
    "a copy of a call answered unknown at a drop",
    "a call that stayed through a drop",
];

/// What a run with hand-ins must see too.
const HANDS: [&str; 21] = [
    "a hand-in judged",
    "a handed-in write taken",
    "a handed-in remove of nothing",
    "a handed-in write by an inherited name, left out",
    "a handed-in write refused at once",
    "a handed-in write refused, its answer waiting",
    "a late hand-in on a copy that does not lead",
    "a late hand-in for a call that ended",
    "a late hand-in for a call no copy took",
    "a call answered in its hand-in's step",
    "a call answered at a commit",
    "a commit that answered two calls",
    "a call that threw",
    "a hand-in after the handler's end",
    "a second end",
    "a handed-in write answered unknown at a loss",
    "a handed-in write answered unknown at a drop",
    "an ended call answered unknown at a loss",
    "an ended call answered unknown at a drop",
    "an ended call that stayed through a drop",
    "an apply from tail rows",
];

/// What a run with calls must see of `stream-numbers.16`; the control
/// refuses no ask so.
fn wants_retry(seen: &Seen) {
    if control() {
        wants(seen, &["an ask behind a live call that the control judged"]);
        return;
    }
    wants(
        seen,
        &[
            "a write refused retry",
            "a call refused retry",
            "a copy of an ask refused retry, refused again",
            "an ask refused retry, then taken",
        ],
    );
}

#[test]
fn writes() {
    let seen = runs("writes", 400);
    wants(&seen, &WRITES);
    wants(&seen, &TAKES);
    wants(&seen, &REFUSALS);
}

#[test]
fn many_keys_and_streams() {
    let seen = runs("many", 8);
    wants(&seen, &["a write taken", "a step of several asks", "an apply behind the asks judged"]);
    wants(
        &seen,
        &["a gain with records to fold", "a log end of more than 256 keys", "a log end of more than 32 streams"],
    );
    wants(&seen, &TAKES);
}

#[test]
fn calls() {
    let seen = runs("calls", 300);
    wants(&seen, &WRITES);
    wants(&seen, &TAKES);
    wants(&seen, &REFUSALS);
    wants(&seen, &CALLS);
    wants_retry(&seen);
    let left = seen.count("a call taken") - seen.count("a call handed up");
    assert!(left > 0, "no call left before a take handed it up: {seen:#?}");
}

#[test]
fn hand_ins() {
    let seen = runs("hands", 300);
    wants(&seen, &WRITES);
    wants(&seen, &TAKES);
    wants(&seen, &REFUSALS);
    wants(&seen, &CALLS);
    wants(&seen, &HANDS);
    wants_retry(&seen);
}

#[test]
fn the_runs_with_calls_agree_as_the_control_too() {
    if control() {
        return;
    }
    for name in ["calls", "hand_ins"] {
        let (passed, text) = rule::copy::again(&[name], &[(CONTROL, "1")]);
        assert!(passed, "{name} as the control:\n{text}");
    }
}
