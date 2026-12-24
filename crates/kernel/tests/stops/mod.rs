//! The clean stop's rows (spec/HEAL.md 2.7): each row a few inputs to the
//! front's stop (`kernel::stop::Stop`), to a group's part (`free`,
//! `carried`, `writes`, `Going`) or to a leader's heal told of a stop or a
//! leave, and what must come out. A row returns `Err` naming what it found
//! when something else comes out, so a planted mistake can be told by the
//! rows it turns red (`tests/stop.rs`).
//!
//! The leader's rows run on healing's worlds (`heals`, HEAL 2.5): a group,
//! its record, its machines and its followers' answers, written in words.
//!
//! Apart from the rows, [`world`] runs a few machines and groups drawn at
//! random through stops, drains, cut links and crashes, each group's
//! leader a `Heal` and each leaver's group a `Going`, and holds the page's
//! properties on every run, read from the world's own truth.

#![allow(dead_code)]

pub mod rows;
pub mod world;

use kernel::members::Machines;
use kernel::stop::{Dials, Kind};

use crate::heals::{peer, Built, Got, NOW, W};
pub use rule::plants::{hold, same, Table};

/// `leave.ms` in the rows, in milliseconds.
pub const LEAVE: u64 = 20_000;

/// A leave's dials at the leader: `leave.ms` [`LEAVE`].
pub const DIALS: Dials = Dials { leave_ms: LEAVE };

/// World `w` built, its leader told that this server stops with `kind`,
/// its calls at the group ended.
#[must_use]
pub fn stopping(w: &W, kind: Kind) -> Built {
    let mut b = w.build();
    b.heal.stopping(Some(kind));
    b.heal.calls(false);
    b
}

/// World `w` built, its leader holding `leaver`'s ask, which came `age`
/// ago, under [`DIALS`].
#[must_use]
pub fn asked(w: &W, leaver: u8, age: u64) -> Built {
    let mut b = w.build();
    b.heal.leave(peer(leaver), NOW - age, &DIALS);
    b
}

/// Machine `x`'s number in `machines`, as Node gives a group's leader and
/// voters to `stop::free`, `carried` and `keeps`: row 0 is this server,
/// and a machine with no row is `u32::MAX`.
#[must_use]
pub fn row(machines: &Machines, x: u8) -> u32 {
    machines.server(peer(x)).unwrap_or(u32::MAX)
}

/// The numbers of machines `of` in `machines`, as [`row`] gives each.
#[must_use]
pub fn rows(machines: &Machines, of: &[u8]) -> Vec<u32> {
    of.iter().map(|&x| row(machines, x)).collect()
}

/// A step at [`NOW`] and the yes it gave, in letters.
pub fn step_yes(b: &mut Built) -> (Got, Option<(u8, u64)>) {
    let got = b.step(NOW);
    let yes = b.heal.yes().map(|(p, i)| (crate::heals::letter(p), i));
    (got, yes)
}
