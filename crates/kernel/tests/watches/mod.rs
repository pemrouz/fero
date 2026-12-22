//! The watchdog's rows (spec/HEAL.md 2.8, step G12's kernel half): each
//! row a few inputs to the front's judge (`kernel::watch::Watch`), to a
//! thread's verdict (`Told`) or to a leader's heal told it, and what must
//! come out. A row returns `Err` naming what it found when something else
//! comes out, so a planted mistake can be told by the rows it turns red
//! (`tests/watch_plants.rs`).
//!
//! The hand-away's rows run on healing's worlds (`heals`, HEAL 2.5 and
//! 2.6): a group, its record, its machines and its followers' answers,
//! written in words, its leader's `Heal` told the verdict through a `Told`
//! as Node will tell it.
//!
//! Apart from the rows, [`world`] runs servers drawn at random, each a
//! front, its main thread and its kernel threads, with groups led and
//! followed by a plain Raft stand-in, and holds the page's properties on
//! every run, read from the world's own truth, never from what a `Told`
//! says.

#![allow(dead_code)]

pub mod rows;
pub mod world;

use kernel::watch::{Told, Verdict};

pub use crate::heals::{hold, same, Row};

/// The watchdog's wait W, in milliseconds (HEAL 2.8).
pub const WAIT: u64 = 2_000;

/// A time to start a row's clock at.
pub const T: u64 = 1_000_000;

/// A thread told `v`.
#[must_use]
pub fn told(v: Verdict) -> Told {
    let mut t = Told::new();
    t.told(v);
    t
}
