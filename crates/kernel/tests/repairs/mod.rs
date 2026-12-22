//! Repair's rows (spec/HEAL.md 2.12, step G13's kernel half): each row a
//! few inputs to one `kernel::repair::Repair` and what it must give, and
//! rows that run a small group of copies, each a plain Raft stand-in with
//! its `Repair` beside it, as Node will wire them (`world.rs`). A row
//! returns `Err` naming what it found when the copy gives something else,
//! so a planted mistake can be told by the rows it turns red
//! (`tests/repair_plants.rs`).
//!
//! Every `REPAIR` and `REPAIRED` a row hands in is written by `wire`'s
//! writer and read back by its reader, and every batch is a real one,
//! sealed by `wire::batch`, so its checksum is the one `wire` checks.

#![allow(dead_code)]

pub mod rows;
pub mod world;

use core::cell::Cell;

use kernel::repair::{Facts, Fx, Opts, Repair, Unsure};

use wire::marks::Mark;
use wire::raft_heal::{self, Head, Message, Verb};
use wire::tape::Group;

/// `election.ms`, in milliseconds: the shell's 10 ticks of 50 ms.
pub const E: u64 = 500;
/// The steady clock at each row's start.
pub const T0: u64 = 7_000_000;
/// This copy's peer id, two other voters' and a learner's.
pub const ME: u64 = 11;
pub const B: u64 = 22;
pub const C: u64 = 33;
pub const D: u64 = 44;
/// The term every row's group is at.
pub const TERM: u64 = 3;

/// The group every row's messages and batches name.
pub const GROUP: Group = Group { resource: [7; 16], group: 1 };

std::thread_local! {
    /// The seam the rows run with (HEAL 7.3 item 15, `Opts::by_term`): the
    /// runner runs every row with it off, the default, and again on.
    static BY_TERM: Cell<bool> = const { Cell::new(false) };
}

/// Sets the seam the rows that follow run with.
pub fn set_by_term(on: bool) {
    BY_TERM.with(|c| c.set(on));
}

/// The dials every row runs with: `election.ms`, and the seam as set.
pub fn opts() -> Opts {
    Opts { by_term: BY_TERM.with(Cell::get), ..Opts::new(E) }
}

/// A copy of `ME` among the voters `ME`, `B` and `C` and the learner `D`,
/// holding no mark.
pub fn copy() -> (Repair, Fx) {
    copy_with(opts())
}

/// As [`copy`], with `opts`.
pub fn copy_with(opts: Opts) -> (Repair, Fx) {
    let mut r = Repair::new(ME, opts);
    r.copies(&[ME, B, C], &[D]);
    (r, Fx::new())
}

/// A mark.
pub const fn mark(index: u64, term: u64) -> Mark {
    Mark { index, term }
}

/// A good batch of `term`, its base offset `base`, sealed by `wire`: its
/// bytes differ for each pair.
pub fn batch(term: u64, base: u64) -> Vec<u8> {
    let mut out = Vec::new();
    wire::batch::begin(&mut out);
    let head = wire::batch::Head { resource: GROUP.resource, group: GROUP.group, term, base, time: 1_000 + base };
    wire::batch::seal(&mut out, &head, 0).expect("a batch seals");
    out
}

/// A slice-2 Raft message from `from` to `to` at `TERM`, as `wire` writes
/// it.
pub fn message(from: u64, to: u64, verb: Verb<'_>) -> Vec<u8> {
    let head = Head { group: GROUP, incarnation: 1, from, to, term: TERM };
    let mut out = Vec::new();
    raft_heal::put(&mut out, &Message { head, verb }).expect("a message is written");
    out
}

/// The message `bytes` holds, as `wire`'s reader reads it.
pub fn read(bytes: &[u8]) -> Message<'_> {
    raft_heal::read(bytes[0], bytes[1], &bytes[6..], wire::raft::MOST).expect("a message reads")
}

/// A `REPAIR` from `from` to `ME`.
pub fn ask(from: u64, index: u64, term: u64) -> Vec<u8> {
    message(from, ME, Verb::Repair { index, term })
}

/// A `REPAIRED` from `from` to `ME`, with `batch`.
pub fn answer(from: u64, index: u64, term: u64, batch: &[u8]) -> Vec<u8> {
    message(from, ME, Verb::Repaired { index, term, batch })
}

/// What a follower's Raft says: it follows `lead` at `TERM`, its commit at
/// 10 of `commit_term`, its flushes covering 10.
pub fn follows(lead: u64, commit_term: u64) -> Facts<'static> {
    Facts { term: TERM, lead, commit: 10, commit_term, flushed: 10, matches: &[] }
}

/// What a follower's Raft says after an append: it follows `B` at `TERM`,
/// its commit at `commit` on an entry of `TERM`, its flushes covering
/// `flushed`.
pub fn caught(commit: u64, flushed: u64) -> Facts<'static> {
    Facts { term: TERM, lead: B, commit, commit_term: TERM, flushed, matches: &[] }
}

/// Boot found the copy unsure, its log's last index `end` after the cut.
pub const fn unsure(end: u64) -> Option<Unsure> {
    Some(Unsure { end, term: TERM })
}

/// What this copy's Raft says as the leader, each other voter's match in
/// `matches` (`B`, then `C`).
pub fn leads(matches: &[u64]) -> Facts<'_> {
    Facts { term: TERM, lead: ME, commit: 10, commit_term: TERM, flushed: 10, matches }
}

/// `Err` naming `what` unless `ok`.
pub fn hold(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// `Err` with both sides when they differ.
pub fn same<X: core::fmt::Debug + PartialEq>(what: &str, got: X, want: X) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: got {got:?}, want {want:?}"))
    }
}

/// The marks a copy holds.
pub fn marks(r: &Repair) -> Vec<Mark> {
    r.marks().collect()
}

/// `Err` unless the copy may vote and stand.
pub fn free(r: &Repair, what: &str) -> Result<(), String> {
    hold(r.votes() && r.stands(), &format!("{what}: votes {} stands {}", r.votes(), r.stands()))
}

/// `Err` unless the copy may neither vote nor stand.
pub fn held(r: &Repair, what: &str) -> Result<(), String> {
    hold(!r.votes() && !r.stands(), &format!("{what}: votes {} stands {}", r.votes(), r.stands()))
}

/// The asks of `fx`, as (peer, index, term).
pub fn asks(fx: &Fx) -> Vec<(u64, u64, u64)> {
    fx.asks.iter().map(|&(p, m)| (p, m.index, m.term)).collect()
}

/// One row: `Ok` when the code gives what the row says.
pub type Row = fn() -> Result<(), String>;
