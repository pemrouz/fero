//! Quiet groups' rows (spec/HEAL.md 2.9, step G11's kernel half): each row
//! a few inputs to one `kernel::quiet::Quiet` and what it must give, and
//! rows that run one group of three voters, each a plain Raft stand-in
//! with its `Quiet` beside it, as Node will wrap them (`three.rs`). A row
//! returns `Err` naming what it found when the copy gives something else,
//! so a planted mistake can be told by the rows it turns red
//! (`tests/quiet_plants.rs`).
//!
//! A `QUIET` a row hands in is a `wire::raft_heal::Message` as `wire`'s
//! reader gives it; the three voters' frames are written by `wire`'s
//! writer and read back by its reader.

#![allow(dead_code)]

pub mod rows;
pub mod three;

use kernel::quiet::{Facts, Fx, Quiet, State};
use wire::raft_heal::{Head, Message, Quiet as Said, Verb};
use wire::tape::Group;

/// `election.ms`, in milliseconds: the shell's 10 ticks of 50 ms.
pub const E: u64 = 500;
/// The steady clock at each row's start.
pub const T0: u64 = 7_000_000;
/// This copy's peer id, and four other voters'.
pub const ME: u64 = 11;
pub const B: u64 = 22;
pub const C: u64 = 33;
pub const D: u64 = 44;
pub const F: u64 = 55;
/// The term every row's leader leads in, and its commit index.
pub const TERM: u64 = 3;
pub const AT: u64 = 10;

/// The group every row's frames name.
pub const GROUP: Group = Group { resource: [7; 16], group: 1 };

/// A copy of `me` whose other voters are `others`, awake.
pub fn copy(me: u64, others: &[u64]) -> (Quiet, Fx) {
    let mut q = Quiet::new(me, E);
    q.voters(others);
    (q, Fx::new())
}

/// What the leader's Raft says: it leads at `TERM`, its log all
/// committed at `commit`, with each other voter's match.
pub fn leads(commit: u64, matches: &[u64]) -> Facts<'_> {
    Facts { term: TERM, lead: ME, commit, last: commit, last_term: TERM, busy: false, matches }
}

/// What a follower's Raft says: it follows `leader` at `TERM`, its log
/// ending at `last`, of `TERM`.
pub fn follows(leader: u64, last: u64) -> Facts<'static> {
    Facts { term: TERM, lead: leader, commit: last, last, last_term: TERM, busy: false, matches: &[] }
}

/// A `QUIET` from `from` at `term`, to this copy.
pub fn said(from: u64, term: u64, q: Said) -> Message<'static> {
    Message { head: Head { group: GROUP, incarnation: 1, from, to: ME, term }, verb: Verb::Quiet(q) }
}

/// Every voter's ping time `at`.
pub fn pinged(at: u64) -> [Option<u64>; 2] {
    [Some(at), Some(at)]
}

/// This copy leading B and C, gone quiet at its second tick at `T0`, its
/// voters' ping times `pings` then; `fx` cleared. `Err` if it did not go
/// quiet.
pub fn quiet_leader(pings: &[Option<u64>]) -> Result<(Quiet, Fx), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &[AT, AT]);
    q.tick(T0 - 50, &f, pings, &mut fx);
    q.tick(T0, &f, pings, &mut fx);
    if q.ticks() {
        return Err(format!("the leader did not go quiet at its second idle tick: {:?}", q.state()));
    }
    fx.clear();
    Ok((q, fx))
}

/// This copy following B, gone quiet by B's "quiet at" `AT` at `T0`,
/// B's ping time `T0`; `fx` cleared. `Err` if it did not go quiet.
pub fn quiet_follower() -> Result<(Quiet, Fx), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT), &pinged(T0), &mut fx);
    if q.ticks() {
        return Err(format!("the follower did not go quiet at the leader's \"quiet at\": {:?}", q.state()));
    }
    fx.clear();
    Ok((q, fx))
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

/// `Err` unless the copy is awake.
pub fn awake(q: &Quiet, what: &str) -> Result<(), String> {
    hold(q.ticks() && matches!(q.state(), State::Awake { .. }), &format!("{what}: {:?}", q.state()))
}

/// `Err` unless the copy is quiet.
pub fn asleep(q: &Quiet, what: &str) -> Result<(), String> {
    hold(!q.ticks() && matches!(q.state(), State::Quiet { .. }), &format!("{what}: {:?}", q.state()))
}

/// One row: `Ok` when the code gives what the row says.
pub type Row = fn() -> Result<(), String>;
