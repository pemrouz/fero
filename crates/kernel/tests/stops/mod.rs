//! The clean stop's rows (spec/HEAL.md 2.7, step G10's kernel half): each
//! row a few inputs to the front's stop (`kernel::stop::Stop`), to a
//! group's part (`free`, `carried`, `writes`, `Going`) or to a leader's
//! heal told of a stop or a leave, and what must come out. A row returns
//! `Err` naming what it found when something else comes out, so a planted
//! mistake can be told by the rows it turns red (`tests/stop_plants.rs`).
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

use kernel::stop::{Dials, Kind};

pub use crate::heals::{hold, same, Row};
use crate::heals::{peer, Built, Got, NOW, W};

/// `leave.ms` in the rows, in milliseconds.
pub const LEAVE: u64 = 20_000;

/// A leave's dials at the leader: `leave.ms` [`LEAVE`], the seam `by`.
#[must_use]
pub fn dials(by_answer: bool) -> Dials {
    Dials { leave_ms: LEAVE, by_answer }
}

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
/// ago, under dials `d`.
#[must_use]
pub fn asked(w: &W, leaver: u8, age: u64, d: Dials) -> Built {
    let mut b = w.build();
    b.heal.stop_dials(d);
    b.heal.leave(peer(leaver), NOW - age);
    b
}

/// A step at [`NOW`] and the yes it gave, in letters.
pub fn step_yes(b: &mut Built) -> (Got, Option<(u8, u64)>) {
    let got = b.step(NOW);
    let yes = b.heal.yes().map(|(p, i)| (crate::heals::letter(p), i));
    (got, yes)
}
