//! Which rules of the kernel the runs hold: each id its source marks is
//! switched off, and the runs go red for `RED`, the kernel's design's 4.1,
//! and for no other.
//!
//! The switch is one for the process, so each id runs in a copy of this test
//! binary (`rule::copy`). It runs a few seeds and stops at the first step
//! where the kernel and the plain model part, or where the kernel stops
//! itself. That is one short copy for each id, about 170.
//!
//! The other ids stay green: Node's and the healing's stand above a group,
//! and the rest need what no step here draws, such as an op or a ttl.
//! `crates/sim-run/tests/kernel.rs` names each, and says why and where it
//! bites.

use alloc::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::{env, thread};

use rule::copy::{again, OFF};
use rule::plants::marked;
use sim::beside::{run, Kind, Seen};

/// The ids of the kernel's design's 4.1, in its order.
#[rustfmt::skip]
const RED: [&str; 39] = [
    "writer-judging.1", "judged-writes.4", "fold-all.2", "slot-sequence.1", "stream-numbers.4", "stream-numbers.5",
    "stream-numbers.6", "stream-numbers.7", "stream-numbers.8", "stream-numbers.9", "client-sessions.7",
    "judged-writes.1", "judged-writes.6", "record-key.1", "writer-time.3", "batch-checksum.1", "writer-judging.2",
    "writer-judging.10", "writer-judging.3", "writer-judging.5", "writer-judging.11", "row-store.1", "row-store.2",
    "row-store.9", "fold-all.1", "row-version.1", "row-store.3", "row-store.4", "shape-rule.1", "shape-rule.2",
    "shape-rule.3", "stream-numbers.12", "stream-numbers.13", "writer-judging.9", "stream-numbers.16",
    "writer-judging.6", "method-steps.2", "method-steps.4", "method-steps.5",
];

/// How many copies run at once.
const AT_ONCE: usize = 4;

/// The rule this copy of the test binary runs without, if any.
fn rule_off() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| env::var(OFF).ok()).as_deref()
}

/// The test a copy runs, by its name.
const COPY: &str = "switches::the_runs_of_a_copy";

#[test]
fn the_runs_of_a_copy() {
    let Some(id) = rule_off() else { return };
    let kind = Kind::named("steps").expect("a kind of run");
    for seed in 1..=16 {
        run(kind, seed, Some(id), &mut Seen::default());
    }
}

#[test]
fn the_rules_that_turn_the_runs_red() {
    let ids = marked(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src"));
    let left = Mutex::new(ids.iter());
    let red = Mutex::new(BTreeSet::new());
    thread::scope(|s| {
        for _ in 0..AT_ONCE {
            s.spawn(|| loop {
                let Some(id) = left.lock().unwrap().next() else { return };
                let (passed, text) = again(&[COPY], &[(OFF, id)]);
                assert!(passed || text.contains(" 1 failed;"), "the copy with {id} off did not run:\n{text}");
                if !passed {
                    red.lock().unwrap().insert(id.as_str());
                }
            });
        }
    });
    assert_eq!(red.into_inner().unwrap(), BTreeSet::from(RED), "the ids that turn the runs red");
}
