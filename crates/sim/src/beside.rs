//! The kernel held to the plain model, step by step, on seeded runs.
//!
//! Each seed runs two copies of one group. Each copy is kept twice: by the
//! kernel (`kernel_copy.rs`), and by a plain model of its own (`plain.rs`),
//! given the same inputs. One copy leads at a time, or none. Each step draws one thing
//! to do (`run.rs`, `draws.rs`):
//! - the leader judges a few asks in one kernel step, the model one at a
//!   time: new writes, copies, gaps, stale guards, bad shapes, removes of
//!   nothing, paths through arrays, bytes and inherited names, floors
//!   raised, and in some runs calls;
//! - the leader seals its batch, with a clock that now and then goes back,
//!   and the batch is appended, or dropped, named for a transfer to the other
//!   copy or for no leader; now and then the leader judges more asks between
//!   the seal and the append or the drop, which the full world never does;
//! - the follower takes the leader's log, cut first where its own differs;
//! - what both logs hold commits, up to an entry of the leader's term, and
//!   each copy applies part or all of it;
//! - the leader loses, and then a copy, either one, gains in the next term;
//! - a copy's server crashes, and a new copy is made from its log and
//!   applies it again.
//!
//! Beside these a copy takes at drawn times, and something listens to its
//! rows, or comes or goes. In the runs with steps the run stands in for each
//! server's main thread: it keeps the calls a copy handed up and asks
//! questions of their steps, now and then of a call that ended before or that
//! no copy took.
//!
//! After each step the two must agree on the judgements, the answers and
//! their order, the batch byte for byte, the log end, the applied rows and
//! tables, and what they counted; on what a take tells, in its order; and
//! on the rows as a read between takes shows them, which is as the last take
//! left them (`copy.rs`). The one order that is free: at a commit, a
//! drop or a loss the running calls' own answers, which come after those
//! that waited, are compared as a set, since the kernel gives them in the
//! order taken (crates/kernel/DESIGN.md 2.7). The run keeps its own list of
//! the calls that run, and holds both to it: which asks are refused `retry`
//! (`stream-numbers.16`), which questions are late, what a take hands up.
//!
//! A run also hashes what the kernel gave, in the order it gave it: so the
//! native build and the WASM build of a seed can be held to each other
//! (`crates/wasm/compare.sh`), and a machine-sized number in the kernel's
//! state shows.
//!
//! `tests/kernel_beside/` runs the kinds and says what each must see.

use alloc::collections::BTreeMap;
use alloc::format;

pub mod alone;
mod checked;
pub mod codes;
mod copy;
mod draws;
mod kernel_copy;
mod plain;
mod record;
mod run;
pub mod shapes;
mod state;
pub mod steps;
mod tree;

pub use state::Wrong;

use draws::How;
use run::Run;

/// One kind of run: its name, its steps, and how it draws.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub name: &'static str,
    pub steps: u32,
    how: How,
}

/// The runs on few keys, so that writes meet often: of writes alone, with
/// calls that nothing runs, and with their steps too.
const WRITES: How = How { rows: None, writers: 3, most: 6, stays: 1, calls: false, steps: false };
const CALLS: How = How { most: 5, calls: true, ..WRITES };
const STEPS: How = How { most: 4, steps: true, ..CALLS };

/// Steps of up to 64 asks on 1,200 keys: a step's new keys fill tables of
/// the key index past the 4 keys each of its 64 starts with, so the judge
/// takes room for them before it finds them, and finds each again in the
/// same step. Its leaders mostly stay, or no log end would grow so far. Its
/// 40 writers fill the stream table past the 8 streams it starts with room
/// for.
const MANY: How = How { rows: Some(400), writers: 40, most: 64, stays: 12, ..WRITES };

pub const KINDS: [Kind; 4] = [
    Kind { name: "writes", steps: 160, how: WRITES },
    Kind { name: "many", steps: 200, how: MANY },
    Kind { name: "calls", steps: 160, how: CALLS },
    Kind { name: "steps", steps: 240, how: STEPS },
];

impl Kind {
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Kind> {
        KINDS.iter().find(|k| k.name == name)
    }
}

/// How many of each kind of thing the runs saw, summed over seeds.
#[derive(Default, Debug)]
pub struct Seen(BTreeMap<&'static str, u64>);

impl Seen {
    fn add(&mut self, kind: &'static str, n: impl TryInto<u64>) {
        *self.0.entry(kind).or_default() += n.try_into().ok().expect("a count fits 64 bits");
    }

    fn saw(&mut self, kind: &'static str, yes: bool) {
        self.add(kind, u64::from(yes));
    }

    #[must_use]
    pub fn count(&self, kind: &str) -> u64 {
        self.0.get(kind).copied().unwrap_or(0)
    }
}

/// Runs seed `seed` of `kind` to its end, and gives its hash. The kernel
/// runs without the rule `off`, if one is named.
///
/// # Panics
/// When the kernel and the plain model part, naming the seed, the step and
/// what differs.
pub fn run(kind: &Kind, seed: u64, off: Option<&'static str>, seen: &mut Seen) -> u64 {
    match off {
        Some(id) => rule::switch_off(id),
        None => rule::switch_all_on(),
    }
    let mut r = Run::new(seed, kind.how, seen);
    for step in 0..kind.steps {
        r.at = format!("seed {seed}, step {step}");
        r.step();
    }
    r.ends()
}
