//! Which rules of the kernel the runs hold: each id its source marks is
//! switched off, and the runs go red for those the leader-path world's
//! plants name, and for no other.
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
use sim::beside::{run, Kind, Seen, With};
use sim::lead::KERNEL_PLANTS_CALLS;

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
    let kind = Kind::named("hands").expect("a kind of run");
    for seed in 1..=16 {
        run(kind, seed, With { off: Some(id), control: false }, &mut Seen::default());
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
    let want = KERNEL_PLANTS_CALLS.iter().map(|p| p.id).collect();
    assert_eq!(red.into_inner().unwrap(), want, "the ids that turn the runs red");
}
