//! `directory`: the soft directory (spec/HEAL.md 2.13).
//!
//! A table, kept in memory, of who holds which resource: each entry a
//! project, a resource's name and an address, made by an announcement and
//! dropped with its announcer's link; and each machine with its room and
//! code hashes. It decides nothing: a client checks every address it is
//! given against the resource itself.
//!
//! One [`Directory`] is one directory host's table. `io`'s directory host
//! runs it on a thread of its own and the world runs it inside the
//! simulator, so its door is the kernel's shape: [`Directory::step`] takes
//! one [`Input`] and gives [`Effects`] in buffers the caller owns.
//!
//! This first form is the door alone, written with the crate's table
//! (`tests/common/rows.rs`) before the code: every step gives nothing.

#![no_std]

extern crate alloc;

use alloc::vec::Vec;

use wire::num::{ix64, len64};
use wire::Refused;

/// A link to this directory, as the host numbers it.
pub type LinkNo = u32;

/// One input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// A link to the directory is up: its caller's `HELLO`, of role 3,
    /// named `project`. Every message on the link is that project's.
    Up { link: LinkNo, project: &'a str },
    /// A link closed.
    Down { link: LinkNo },
    /// One message that came on a link, as the frame's walk gave it.
    Message { link: LinkNo, verb: u8, flags: u8, body: &'a [u8] },
    /// One of the host's beats.
    Tick,
}

/// Why the directory ends a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nothing came on it for [`SILENT_BEATS`] beats (`soft-directory.4`).
    Silent,
    /// A message on it did not decode.
    Bad(Refused),
    /// A verb a directory link does not carry (SHAPES 7.3).
    Verb(u8),
}

/// One effect, in the order the step made them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Send one message, whole, on the link: a `LISTING`, its bytes in
    /// [`Effects::bytes`].
    Send { link: LinkNo, bytes: Span },
    /// End the link. The table has already dropped it and every entry it
    /// made; the host closes it, and its later messages and its `Down` are
    /// passed over.
    End { link: LinkNo, why: Why },
}

/// Where some bytes sit in [`Effects::bytes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub at: u64,
    pub len: u64,
}

/// What a step gives back, in buffers the caller owns. A step clears them
/// first and keeps their capacity.
#[derive(Debug, Default)]
pub struct Effects {
    pub list: Vec<Effect>,
    pub bytes: Vec<u8>,
}

impl Effects {
    #[must_use]
    pub fn new() -> Effects {
        Effects::default()
    }

    /// Empties both lists, keeping their room.
    pub fn clear(&mut self) {
        self.list.clear();
        self.bytes.clear();
    }

    /// The bytes of a span.
    #[must_use]
    pub fn of(&self, s: Span) -> &[u8] {
        let end = s.at.saturating_add(s.len).min(len64(&self.bytes));
        self.bytes.get(ix64(s.at)..ix64(end)).unwrap_or(&[])
    }
}

/// The beats of silence after which a link and its entries go
/// (`soft-directory.4`).
pub const SILENT_BEATS: u64 = 20;

/// What the table holds, for health.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub links: u64,
    pub projects: u64,
    pub names: u64,
    pub resources: u64,
    pub machines: u64,
    pub beat: u64,
}

/// What an entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named<'a> {
    /// A resource held: its name, the id it was announced with and the
    /// address to dial.
    Resource { name: &'a str, id: [u8; 16], address: &'a str },
    /// A machine.
    Machine(wire::link_heal::Machine<'a>),
}

/// One entry of the table, as health and the tests read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View<'a> {
    pub project: &'a str,
    pub named: Named<'a>,
    /// Its announcer's link.
    pub link: Option<LinkNo>,
}

/// One directory host's table.
#[derive(Debug, Default)]
pub struct Directory {
    beat: u64,
}

impl Directory {
    /// An empty table. `seed` keys the hash of its indexes, so a name
    /// cannot be picked to slow them; nothing it gives depends on it.
    #[must_use]
    pub fn new(seed: u64) -> Directory {
        let _ = seed;
        Directory { beat: 0 }
    }

    /// Takes one input; clears `fx` first.
    pub fn step(&mut self, input: Input<'_>, fx: &mut Effects) {
        fx.clear();
        if input == Input::Tick {
            self.beat += 1;
        }
    }

    /// What the table holds.
    #[must_use]
    pub fn counts(&self) -> Counts {
        Counts { beat: self.beat, ..Counts::default() }
    }

    /// Every entry, resources and machines.
    pub fn entries(&self) -> impl Iterator<Item = View<'_>> {
        core::iter::empty()
    }

    /// The bytes of room the table's buffers hold: a heap call that grows
    /// one shows here.
    #[must_use]
    pub fn room(&self) -> u64 {
        0
    }
}
