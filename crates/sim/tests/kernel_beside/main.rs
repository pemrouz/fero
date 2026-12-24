//! The kernel held to the plain model, step by step, on seeded runs.
//!
//! Each seed runs two copies of one group. Each copy is kept twice: by the
//! kernel's path, and by a plain model of its own (`plain.rs`), given the
//! same inputs. One copy leads at a time, or none. Each step draws one thing
//! to do (`run.rs`, `draws.rs`):
//! - the leader judges a few asks in one kernel step, the model one at a
//!   time: new writes, copies, gaps, stale guards, bad shapes, removes of
//!   nothing, paths through arrays, bytes and inherited names, floors
//!   raised, and in some runs calls;
//! - the leader seals its batch, with a clock that now and then goes back,
//!   and the batch is appended, or dropped, named for a transfer to the other
//!   copy or for no leader; now and then the leader judges more asks between
//!   the seal and the append or the drop, which the world never does;
//! - the follower takes the leader's log, cut first where its own differs;
//! - what both logs hold commits, up to an entry of the leader's term, and
//!   each copy applies part or all of it;
//! - the leader loses, and then a copy, either one, gains in the next term;
//! - a copy's server crashes, and a new copy is made from its log and
//!   applies it again.
//!
//! Beside these a copy takes at drawn times, and something listens to its
//! rows, or comes or goes. In the runs with hand-ins the test stands in for
//! each server's main thread: it keeps the calls a copy handed up and hands
//! in turns of them, now and then for a call that ended before or that no
//! copy took.
//!
//! After each step the two must agree on the judgements, the answers and
//! their order, the batch byte for byte, the log end, the applied rows and
//! tables, and what they counted; on what a take tells, in its order; and
//! on the rows as a read between takes shows them, which is as the last take
//! left them (`copy.rs`). The one order that is free: at a commit, a
//! drop or a loss the running calls' own answers, which come after those
//! that waited, are compared as a set, since the kernel gives them in the
//! order taken (crates/kernel/DESIGN.md 2.7). The test keeps its own list of
//! the calls that run, and holds both to it: which asks are refused `retry`
//! (`stream-numbers.16`), which hand-ins are late, what a take hands up.
//!
//! Each test names the kinds it must see, and fails if one never came.
//! `switches.rs` holds which rules of the kernel the runs hold.
//! It names no `wire` or `kernel` item: it reaches the kernel through its
//! path in the simulator.

extern crate alloc;

mod copy;
mod draws;
mod plain;
mod run;
mod switches;

use alloc::collections::BTreeMap;

use draws::How;
use run::Run;
use switches::rule_off;

/// Set in the copy of this test binary that runs as the control.
const CONTROL: &str = "KERNEL_BESIDE_CONTROL";

fn control() -> bool {
    std::env::var_os(CONTROL).is_some()
}

/// How many of each kind the runs saw, summed over seeds.
#[derive(Default, Debug)]
pub struct Seen(BTreeMap<&'static str, u64>);

impl Seen {
    pub fn add(&mut self, kind: &'static str, n: usize) {
        *self.0.entry(kind).or_default() += u64::try_from(n).unwrap();
    }

    pub fn saw(&mut self, kind: &'static str, yes: bool) {
        self.add(kind, usize::from(yes));
    }

    fn count(&self, kind: &str) -> u64 {
        self.0.get(kind).copied().unwrap_or(0)
    }

    fn wants(&self, kinds: &[&str]) {
        for kind in kinds {
            assert!(self.count(kind) > 0, "no {kind} came: {self:#?}");
        }
    }
}

/// The runs on few keys, so that writes meet often: of writes alone, with
/// calls that nothing hands in for, and with hand-ins too.
const WRITES_ALONE: How = How { rows: None, writers: 3, most: 6, stays: 1, calls: false, hands: false };
const CALLS_ALONE: How = How { most: 5, calls: true, ..WRITES_ALONE };
const CALLS_AND_HANDS: How = How { most: 4, hands: true, ..CALLS_ALONE };

/// Runs each of `seeds` for `steps` steps.
fn run(seeds: u64, steps: u32, how: How) -> Seen {
    let mut seen = Seen::default();
    for seed in 1..=seeds {
        let mut r = Run::new(seed, how, &mut seen);
        for step in 0..steps {
            r.at = format!("seed {seed}, step {step}");
            r.step();
        }
        r.ends();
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
        seen.wants(&["an ask behind a live call that the control judged"]);
        return;
    }
    seen.wants(&[
        "a write refused retry",
        "a call refused retry",
        "a copy of an ask refused retry, refused again",
        "an ask refused retry, then taken",
    ]);
}

#[test]
fn writes() {
    let seen = run(400, 160, WRITES_ALONE);
    seen.wants(&WRITES);
    seen.wants(&TAKES);
    seen.wants(&REFUSALS);
}

/// Steps of up to 64 asks on 1,200 keys: a step's new keys fill tables of
/// the key index past the 4 keys each of its 64 starts with, so the judge
/// takes room for them before it finds them, and finds each again in the
/// same step. Its leaders mostly stay, or no log end would grow so far. Its
/// 40 writers fill the stream table past the 8 streams it starts with room
/// for.
#[test]
fn many_keys_and_streams() {
    let seen = run(8, 200, How { rows: Some(400), writers: 40, most: 64, stays: 12, ..WRITES_ALONE });
    seen.wants(&["a write taken", "a step of several asks", "an apply behind the asks judged"]);
    seen.wants(&[
        "a gain with records to fold",
        "a log end of more than 256 keys",
        "a log end of more than 32 streams",
    ]);
    seen.wants(&TAKES);
}

#[test]
fn calls() {
    let seen = run(300, 160, CALLS_ALONE);
    seen.wants(&WRITES);
    seen.wants(&TAKES);
    seen.wants(&REFUSALS);
    seen.wants(&CALLS);
    wants_retry(&seen);
    let left = seen.count("a call taken") - seen.count("a call handed up");
    assert!(left > 0, "no call left before a take handed it up: {seen:#?}");
}

#[test]
fn hand_ins() {
    let seen = run(300, 240, CALLS_AND_HANDS);
    seen.wants(&WRITES);
    seen.wants(&TAKES);
    seen.wants(&REFUSALS);
    seen.wants(&CALLS);
    seen.wants(&HANDS);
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
