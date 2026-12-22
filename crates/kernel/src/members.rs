//! The table of machines (spec/HEAL.md 2.1, step G4's kernel half): who
//! this server knows, by peer id, and who is gone.
//!
//! A **machine** is one server process with its own dir. Its **peer id**,
//! the id Raft names it by, is a hash of its member name and its dir's
//! disk id ([`peer_id`]; SHAPES 2), so a server whose dir was wiped comes
//! back as a new peer and never as the copy it replaced
//! (`raft-config.15`). A machine's **server number** is its place in the
//! table. A row never leaves the table, so a number never names two
//! machines in a life, and a peer id is never read as two machines.
//!
//! The table is pure state: each input is a method, time comes in as a
//! number (Node's steady clock, in milliseconds), and what changed goes
//! out in [`Fx`], buffers the caller owns. With a kernel thread for each
//! group, each thread's Node keeps a table of its own, fed only by inputs
//! that already reach every thread (HEAL 2.1, "Where it runs").
//!
//! Its inputs:
//! - [`Machines::up`]: a member link up, with its peer's member name and
//!   disk id from its `HELLO`, and whether this side dialled it;
//! - [`Machines::down`]: that link down;
//! - [`Machines::frame`], [`Machines::ping`]: a frame from a peer, and a
//!   `PING` in it with what the peer says of itself (draining, retiring,
//!   full, drained). These two run once a frame, on the hot path: each is
//!   a few stores to one row, found by its number, with no heap call;
//! - [`Machines::tick`]: the clock. A peer silent past `evict.after` is
//!   gone (`link-pings.3`); the check walks the rows only once the
//!   earliest a row could be due has passed;
//! - [`Machines::members`]: a resource's members record (SHAPES 8, code
//!   5) as its home log holds it;
//! - [`Machines::listing`]: a directory's listing of machines;
//! - [`Machines::reach`]: a group's leader needs a link to a machine, so a
//!   dial is asked, once a dial's time (HEAL 2.5, "Who dials").
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6), with what `wire`'s second half owes:
//! `HELLO`'s disk id (SHAPES 7.3 field 7), read there and taken here as a
//! plain input, and `PING`'s bits 2 and 3 ([`FULL`], [`DRAINED`]).

use alloc::string::String;
use alloc::vec::Vec;

use wire::link_heal::List;
use wire::num::{ix, len32};
use wire::system::Members;

/// `PING`'s flag bit 0: the sender is draining (SHAPES 7.3).
pub const DRAINING: u8 = wire::link::DRAINING;
/// `PING`'s flag bit 1: the sender is retiring.
pub const RETIRING: u8 = wire::link::RETIRING;
/// `PING`'s flag bit 2: the sender's disk is too full to take entries
/// (HEAL 2.11). Drawn in SHAPES 7.3; `wire`'s reader of a `PING` reads it
/// with its second half.
pub const FULL: u8 = 1 << 2;
/// `PING`'s flag bit 3: the sender is stopping and has no call left
/// (HEAL 2.7). As [`FULL`].
pub const DRAINED: u8 = 1 << 3;
/// The four flags a `PING` says of its sender.
pub const SAYS: u8 = DRAINING | RETIRING | FULL | DRAINED;

/// A machine's peer id (SHAPES 2, slice 2's draft): FNV-1a 64 over its
/// member name's 16 bytes, then its disk id's 16 bytes.
#[must_use]
pub fn peer_id(name: &[u8; 16], disk: &[u8; 16]) -> u64 {
    let _ = (name, disk);
    0
}

/// Who a machine is: its member name and its disk id, which make its peer
/// id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Who {
    /// Its member name (SHAPES 7.3 `HELLO` field 5).
    pub name: [u8; 16],
    /// Its dir's disk id (SHAPES 6.2 field 6, 7.3 `HELLO` field 7).
    pub disk: [u8; 16],
}

/// One machine, a row of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    /// Its peer id.
    pub peer: u64,
    /// Its name and disk id; none while only a directory's listing has
    /// named it, by its peer id.
    pub who: Option<Who>,
    /// The address to dial it at; empty while none is known.
    pub address: String,
    /// Its member link, while one is up.
    pub link: Option<u32>,
    /// Whether this side dialled `link`.
    pub here: bool,
    /// When it was last heard from, in milliseconds of the steady clock.
    pub heard: u64,
    /// What its last `PING` said of it: [`DRAINING`], [`RETIRING`],
    /// [`FULL`] and [`DRAINED`].
    pub says: u8,
    /// Whether it is gone to this server: silent past `evict.after`.
    pub gone: bool,
    /// When this side last asked to dial it, while no link has come.
    pub dialled: Option<u64>,
    /// The copies it holds, as a directory last listed it.
    pub copies: u64,
    /// Its room, the share of its disk free in 256ths, as a directory last
    /// listed it.
    pub room: u8,
}

/// What changed in one row, told once a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A row was made: a machine this server did not know.
    Made(u32),
    /// The machine is gone: silent past `evict.after`.
    Gone(u32),
    /// The machine answered again after it was gone.
    Back(u32),
    /// Its `PING`'s flags changed.
    Said(u32),
}

/// What the table's inputs give, in buffers the caller owns and clears.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fx {
    /// Each change, in the order it came.
    pub changes: Vec<Change>,
    /// Each machine to dial, by its number: its row holds the address.
    pub dials: Vec<u32>,
    /// Each link to close (`ended`): one of two links to one machine.
    pub closed: Vec<u32>,
}

impl Fx {
    /// Empty effects.
    #[must_use]
    pub fn new() -> Fx {
        Fx::default()
    }

    /// Empties every buffer, keeping its room.
    pub fn clear(&mut self) {
        self.changes.clear();
        self.dials.clear();
        self.closed.clear();
    }

    /// The room its buffers hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.changes) + cap(&self.dials) + cap(&self.closed)
    }
}

/// Why a `HELLO` is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its name and disk id make a peer id of 0, Raft's "none".
    PeerZero,
    /// Its peer id names a row of another name or disk id: one peer id
    /// would be read as two machines.
    TwoMachines,
    /// It names this server itself.
    Me,
}

/// One member of a resource, as its members record last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its peer id.
    pub peer: u64,
    /// Its server number in this table.
    pub server: u32,
    /// Whether the record marks it gone: removed from the resource. A
    /// removed member stays, so its peer id is never another's.
    pub removed: bool,
}

/// A resource's members, as its members record last said, rising by peer
/// id. Its home records keep it (`home.rs`, G5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roll {
    members: Vec<Member>,
}

impl Roll {
    /// No members.
    #[must_use]
    pub fn new() -> Roll {
        Roll::default()
    }

    /// Its members, rising by peer id.
    #[must_use]
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// The member of peer id `peer`, if the record names it.
    #[must_use]
    pub fn get(&self, peer: u64) -> Option<&Member> {
        self.members.binary_search_by_key(&peer, |m| m.peer).ok().map(|k| &self.members[k])
    }

    /// The room its list holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.members)
    }
}

/// A machine `hosts` names: its member name and its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host<'a> {
    /// Its member name.
    pub name: [u8; 16],
    /// Its address, as `hosts` writes it.
    pub address: &'a str,
}

/// What the table is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts<'a> {
    /// This server's member name and disk id.
    pub me: Who,
    /// This server's address.
    pub address: &'a str,
    /// The machines `hosts` names, with no disk id yet; none when the
    /// directory is used.
    pub hosts: &'a [Host<'a>],
    /// `evict.after`, in milliseconds: a machine silent longer is gone.
    pub evict_ms: u64,
    /// How long a dial may take before it is asked again, in
    /// milliseconds.
    pub dial_ms: u64,
}

/// The table of machines: this server's own row first, then each machine
/// in the order it was first known.
#[derive(Clone, Debug)]
pub struct Machines {
    rows: Vec<Machine>,
    /// `evict.after` and a dial's time, in milliseconds.
    evict: u64,
    dial: u64,
}

impl Machines {
    /// A table that holds this server alone. The door: it holds nothing
    /// yet, and the code that keeps rows comes next.
    #[must_use]
    pub fn new(o: &Opts<'_>) -> Machines {
        Machines { rows: Vec::new(), evict: o.evict_ms, dial: o.dial_ms }
    }

    /// A member link up: its peer's member name and disk id, from its
    /// `HELLO`, and whether this side dialled it. Gives the machine's
    /// number.
    ///
    /// # Errors
    /// [`Refused::PeerZero`] when the name and disk id make a peer id of
    /// 0; [`Refused::TwoMachines`] when the peer id they make names a row
    /// of another name or disk id; [`Refused::Me`] when it is this
    /// server's own row. Nothing changes then.
    pub fn up(&mut self, link: u32, here: bool, who: Who, now: u64, fx: &mut Fx) -> Result<u32, Refused> {
        let _ = (link, here, who, now, fx);
        Err(Refused::PeerZero)
    }

    /// The link `link` of machine `n` is down.
    pub fn down(&mut self, n: u32, link: u32) {
        let _ = (n, link);
    }

    /// A frame from machine `n`, of any verb: a sign of life.
    #[inline]
    pub fn frame(&mut self, n: u32, now: u64, fx: &mut Fx) {
        let _ = (n, now, fx);
    }

    /// A `PING` from machine `n`, with its flags.
    #[inline]
    pub fn ping(&mut self, n: u32, flags: u8, now: u64, fx: &mut Fx) {
        let _ = (n, flags, now, fx);
    }

    /// The clock, in milliseconds of the steady clock.
    pub fn tick(&mut self, now: u64, fx: &mut Fx) {
        let _ = (now, fx, self.evict);
    }

    /// A group's leader needs a link to machine `n`.
    pub fn reach(&mut self, n: u32, now: u64, fx: &mut Fx) {
        let _ = (n, now, fx, self.dial);
    }

    /// A resource's members record (SHAPES 8, code 5).
    pub fn members(&mut self, record: &Members<'_>, roll: &mut Roll, now: u64, fx: &mut Fx) -> u32 {
        let _ = (record, now, fx);
        roll.members.clear();
        0
    }

    /// A directory's listing of machines (SHAPES 7.3 `LISTING` kind 2).
    pub fn listing(&mut self, machines: &List<'_>, now: u64, fx: &mut Fx) {
        let _ = (machines, now, fx);
    }

    /// Machine `n`'s row, if `n` names one.
    #[must_use]
    pub fn get(&self, n: u32) -> Option<&Machine> {
        self.rows.get(ix(n))
    }

    /// The number of the machine of peer id `peer`, if one is known.
    #[must_use]
    pub fn server(&self, peer: u64) -> Option<u32> {
        self.rows().find(|(_, m)| m.peer == peer).map(|(n, _)| n)
    }

    /// How many machines the table holds, this server's own row among
    /// them.
    #[must_use]
    pub fn count(&self) -> u32 {
        len32(&self.rows).expect("kernel: fewer than 2^32 machines")
    }

    /// Every row, by number.
    pub fn rows(&self) -> impl Iterator<Item = (u32, &Machine)> {
        (0u32..).zip(self.rows.iter())
    }

    /// The room the table holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.rows)
    }
}
