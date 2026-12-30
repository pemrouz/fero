//! The table of machines (spec/HEAL.md 2.1): who this server knows, by
//! peer id, and who is gone.
//!
//! A **machine** is one server process with its own dir. Its **peer id**,
//! the id Raft names it by, is a hash of its member name and its dir's
//! disk id ([`peer_id`]; SHAPES 2), so a server whose dir was wiped comes
//! back as a new peer and never as the copy it replaced
//! (`raft-config.15`). A machine's **server number** is its place in the
//! table. A row never leaves the table, so a number never names two
//! machines in a life, and a peer id is never read as two machines. The
//! machines `hosts` names whose peer ids the caller gives are the first
//! rows, in `hosts`' order, this server's among them, so a server's
//! numbers are its place in `hosts` (HEAL 2.1, "The table's rows").
//!
//! The table is pure state: each input is a method, time comes in as a
//! number (Node's steady clock, in milliseconds), and what changed goes
//! out in [`Fx`], buffers the caller owns. With a kernel thread for each
//! group, each thread's Node keeps a table of its own, fed only by inputs
//! that already reach every thread (HEAL 2.1, "Where it runs").
//!
//! Its inputs:
//! - [`Machines::up`]: a member link up, with its peer's member name and
//!   disk id from its `HELLO`;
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
//! Node keeps one (`node.rs`, `machines.rs`): links, frames, pings and
//! ticks feed it. The members record (G5), the listings (G7) and the dials
//! (G8) wait for their callers.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use rule::rule;
use wire::link_heal::List;
use wire::num::{ix, len32};
use wire::slot::fnv1a64;
use wire::system::Members;

/// `PING`'s flag bit 0: the sender is draining (SHAPES 7.3).
pub const DRAINING: u8 = wire::link::DRAINING;
/// `PING`'s flag bit 1: the sender is retiring.
pub const RETIRING: u8 = wire::link::RETIRING;
/// `PING`'s flag bit 2: the sender's disk is short (HEAL 2.11).
pub const FULL: u8 = wire::link::FULL;
/// `PING`'s flag bit 3: the sender is stopping and has no call left
/// (HEAL 2.7).
pub const DRAINED: u8 = wire::link::DRAINED;
/// The four flags a `PING` says of its sender.
pub const SAYS: u8 = DRAINING | RETIRING | FULL | DRAINED;

/// What a reader of a row says if the number names none: the caller's
/// fault, since every number the table hands out names a row for good.
const ROW: &str = "kernel: a server number the table of machines gave";

/// A machine's peer id (spec/DISK.md 2.9): the first eight bytes of a
/// hash of its disk id, its root's id, alone: FNV-1a 64 over the id's 16
/// bytes. A root wiped is a new peer; a root at a new address is the same
/// one.
#[must_use]
pub fn peer_id(disk: &[u8; 16]) -> u64 {
    fnv1a64(disk)
}

/// Who a machine is: its member name and its disk id, which makes its
/// peer id.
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
    /// When it was last heard from, in milliseconds of the steady clock:
    /// its silence counts from this. A row a members record or a listing
    /// made counts it from its making.
    pub heard: u64,
    /// When a frame of it last came over a link, in milliseconds of the
    /// steady clock; none until its first frame, a `HELLO` among them. A
    /// pick reads it: only a machine this server's own link has reached
    /// within `evict.after` (`healing-self.16`, HEAL 2.5).
    pub reached: Option<u64>,
    /// What its last `PING` said of it: [`DRAINING`], [`RETIRING`],
    /// [`FULL`] and [`DRAINED`].
    pub says: u8,
    /// Whether it is gone to this server: silent past `evict.after`.
    pub gone: bool,
    /// When its pings first said [`FULL`], while they still say it; none
    /// once a ping does not (HEAL 2.11, F-20).
    pub full: Option<u64>,
    /// Whether its pings have said full past `evict.after`, so healing
    /// counts it gone (`full::gone`): found at a tick and told once, as
    /// [`Change::Full`]; cleared with [`Machine::full`].
    pub full_past: bool,
    /// When this side last asked to dial it, while no link has come.
    pub dialled: Option<u64>,
    /// The copies it holds, as a directory last listed it.
    pub copies: u64,
    /// Its room, the share of its disk free in 256ths, as a directory last
    /// listed it.
    pub room: u8,
}

/// What changed in one row, or for the hosts with no row, told once a
/// change.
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
    /// Its pings have said full past `evict.after`: healing counts it gone
    /// (HEAL 2.11).
    Full(u32),
    /// The hosts `hosts` names that have no row yet are gone: silent past
    /// `evict.after` from the first tick.
    Unheard,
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
    /// Its disk id makes a peer id of 0, Raft's "none".
    PeerZero,
    /// Its peer id names a row of another name or disk id: one peer id
    /// would be read as two machines.
    TwoMachines,
    /// It names this server's own member name, whatever its disk id.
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
/// id. Its home records keep it (`home.rs`).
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

/// A machine `hosts` names: its member name and its address, with its
/// peer id and disk id when the caller knows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host<'a> {
    /// Its member name.
    pub name: [u8; 16],
    /// Its address, as `hosts` writes it.
    pub address: &'a str,
    /// Its peer id, which makes its row at once, at its place in
    /// `hosts`; 0 when not known, so its row is made at its first `HELLO`.
    pub peer: u64,
    /// Its dir's disk id; none when not known, so its row takes its first
    /// `HELLO`'s.
    pub disk: Option<[u8; 16]>,
}

/// One machine `hosts` names, as the table keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hosted {
    name: [u8; 16],
    address: String,
    /// Its row, once one is made.
    row: Option<u32>,
}

/// What the table is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts<'a> {
    /// This server's member name and disk id.
    pub me: Who,
    /// This server's address.
    pub address: &'a str,
    /// The machines `hosts` names, in its order, this server among them;
    /// none when the directory is used.
    pub hosts: &'a [Host<'a>],
    /// `evict.after`, in milliseconds: a machine silent longer is gone.
    pub evict_ms: u64,
    /// How long a dial may take before it is asked again, in
    /// milliseconds.
    pub dial_ms: u64,
}

/// Each row's number by its peer id: the one map from a peer id to a
/// server number, the table's, which Node's drive reads through a share
/// of it ([`Numbers::share`]). A clone is a map of its own, as a clone of
/// the table is a table of its own.
#[derive(Debug, Default)]
pub(crate) struct Numbers(Rc<RefCell<BTreeMap<u64, u32>>>);

impl Clone for Numbers {
    fn clone(&self) -> Numbers {
        Numbers(Rc::new(RefCell::new(self.0.borrow().clone())))
    }
}

impl Numbers {
    /// A share of this map: it holds each row the table makes, at once.
    pub(crate) fn share(&self) -> Numbers {
        Numbers(Rc::clone(&self.0))
    }

    /// The number of the row of peer id `peer`, if one is known.
    pub(crate) fn get(&self, peer: u64) -> Option<u32> {
        self.0.borrow().get(&peer).copied()
    }

    fn insert(&self, peer: u64, n: u32) {
        self.0.borrow_mut().insert(peer, n);
    }

    /// How many rows it numbers.
    #[cfg(feature = "tally")]
    fn len(&self) -> u64 {
        u64::try_from(self.0.borrow().len()).unwrap_or(u64::MAX)
    }
}

/// The table of machines: the rows `hosts` numbers, then this server's
/// own if it is not among them, then each machine in the order it was
/// first known.
#[derive(Clone, Debug)]
pub struct Machines {
    rows: Vec<Machine>,
    /// This server's own row.
    me: u32,
    /// Each row's number, by its peer id.
    numbers: Numbers,
    /// The machines `hosts` names, in its order.
    hosts: Vec<Hosted>,
    /// `evict.after` and a dial's time, in milliseconds.
    evict: u64,
    dial: u64,
    /// Whether a tick has come: a row made before the first counts its
    /// silence from it.
    clocked: bool,
    /// No row that is not gone falls due before this: the time its
    /// silence passes `evict.after`. A tick before it walks nothing.
    soonest: u64,
    /// A host `hosts` names with no row yet is silent from the first tick
    /// too: the time past which it is gone, `u64::MAX` before that tick,
    /// and 0 once told (HEAL 2.5, "Counting machines").
    unheard: u64,
    /// The rows the tick's walks have looked at, in all: with the `tally`
    /// feature only, so a test can hold that a tick at rest looks at none.
    #[cfg(feature = "tally")]
    looked: u64,
}

impl Machines {
    /// A table that holds the rows `hosts` numbers, in its order, and this
    /// server's own: the row of its name whose disk id is not known or is
    /// its own, else one after them, its peer id its disk id's, in its
    /// name's place in `hosts` when that has no row.
    ///
    /// # Panics
    /// When this server's disk id makes a peer id of 0, which its
    /// open refuses first (`config`, SHAPES 2).
    #[must_use]
    pub fn new(o: &Opts<'_>) -> Machines {
        let mut t = Machines {
            rows: Vec::new(),
            me: 0,
            numbers: Numbers::default(),
            hosts: Vec::new(),
            evict: o.evict_ms,
            dial: o.dial_ms,
            clocked: false,
            soonest: u64::MAX,
            unheard: u64::MAX,
            #[cfg(feature = "tally")]
            looked: 0,
        };
        let mut me = None;
        for h in o.hosts {
            let row = (h.peer != 0).then(|| {
                let mine = h.name == o.me.name && h.disk.is_none_or(|d| d == o.me.disk);
                let who = if mine { Some(o.me) } else { h.disk.map(|disk| Who { name: h.name, disk }) };
                let n = t.row(h.peer, who, String::from(h.address), 0);
                if mine {
                    me = Some(n);
                }
                n
            });
            t.hosts.push(Hosted { name: h.name, address: String::from(h.address), row });
        }
        t.me = match me {
            Some(n) => n,
            None => {
                let peer = peer_id(&o.me.disk);
                assert!(peer != 0, "kernel: a peer id of 0 is refused at the open (SHAPES 2)");
                let n = t.row(peer, Some(o.me), String::from(o.address), 0);
                // A host of this name given no peer id is this row.
                if let Some(h) = t.hosts.iter_mut().find(|h| h.name == o.me.name && h.row.is_none()) {
                    h.row = Some(n);
                }
                n
            }
        };
        t
    }

    /// A member link up: its peer's member name and disk id, from its
    /// `HELLO`. Gives the machine's
    /// number, a new row's for a machine not known, with the change.
    ///
    /// When the machine already has a link up, the one of the two with
    /// the lower number is closed, named in `fx.closed`.
    ///
    /// # Errors
    /// [`Refused::PeerZero`] when the disk id makes a peer id of 0;
    /// [`Refused::Me`] when it names this server's own member name,
    /// whatever its disk id, as `io`'s slice-1 check refuses this server
    /// itself; [`Refused::TwoMachines`] when the peer id it makes names a
    /// row of another disk id, or this server's own row under another
    /// name. Nothing changes then. A known disk under another name takes
    /// its row (`disk-incarnation.2`).
    pub fn up(&mut self, link: u32, who: Who, now: u64, fx: &mut Fx) -> Result<u32, Refused> {
        let peer = peer_id(&who.disk);
        if peer == 0 {
            return Err(Refused::PeerZero);
        }
        let mine = self.rows[ix(self.me)].who.map(|me| me.name);
        if mine == Some(who.name) {
            return Err(Refused::Me);
        }
        let host = self.hosts.iter().position(|h| h.name == who.name);
        // A row `hosts` numbered whose disk id is not known yet takes
        // this one's; one whose disk id is this one's is its row.
        let hosted = host.and_then(|k| self.hosts[k].row).filter(|&n| self.rows[ix(n)].who.is_none_or(|w| w == who));
        let n = match self.numbers.get(peer).or(hosted) {
            Some(n) => {
                // A root at a new address is the same peer (spec/DISK.md
                // 2.9): at the address `hosts` gives its new name, if any.
                // This server's own disk under another name is another
                // server on its root: two machines.
                if self.fill(n, who, n != self.me)? {
                    self.rows[ix(n)].address = host.map_or(String::new(), |k| self.hosts[k].address.clone());
                }
                n
            }
            // `raft-config.15`: a `HELLO` that names a known machine with
            // another disk id finds no row by its peer id, so it is a new
            // peer, never the old one. Off, it is read as the old one: the
            // row of its member name.
            None => {
                let old = rule!(
                    "raft-config.15",
                    None,
                    off = (0u32..)
                        .zip(&self.rows)
                        .find(|(_, m)| m.who.is_some_and(|w| w.name == who.name))
                        .map(|(n, _)| n)
                );
                match old {
                    Some(n) => n,
                    None => {
                        let address = host.map_or(String::new(), |k| self.hosts[k].address.clone());
                        let n = self.make(peer, Some(who), address, now, fx);
                        if let Some(h) = host.map(|k| &mut self.hosts[k]).filter(|h| h.row.is_none()) {
                            h.row = Some(n);
                        }
                        n
                    }
                }
            }
        };
        let m = &mut self.rows[ix(n)];
        m.dialled = None;
        match m.link {
            Some(old) if old != link => {
                // `links.1`: two machines keep one link (HEAL 2.1, "Two links
                // to one machine"): the higher number, which every kernel
                // thread reads the same, as the order of two ups can differ
                // from thread to thread. Off, the two stay side by side.
                let keep_new = rule!("links.1", Some(link > old), off = None);
                if keep_new == Some(false) {
                    fx.closed.push(link);
                } else {
                    if keep_new == Some(true) {
                        fx.closed.push(old);
                    }
                    m.link = Some(link);
                }
            }
            _ => m.link = Some(link),
        }
        // A `HELLO` is a frame from the peer.
        self.frame(n, now, fx);
        Ok(n)
    }

    /// The link `link` of machine `n` is down. A link that is not its
    /// link changes nothing. Its silence counts on from its last frame.
    ///
    /// # Panics
    /// When `n` names no row: the caller's fault.
    pub fn down(&mut self, n: u32, link: u32) {
        let m = self.rows.get_mut(ix(n)).expect(ROW);
        if m.link == Some(link) {
            m.link = None;
        }
    }

    /// A frame from machine `n`, of any verb: a sign of life
    /// (`link-pings.2`). Once a frame, on the hot path: no heap call.
    ///
    /// # Panics
    /// When `n` names no row: the caller's fault.
    #[inline]
    pub fn frame(&mut self, n: u32, now: u64, fx: &mut Fx) {
        // `link-pings.2`: any frame from a peer counts as a sign of life,
        // not only a ping. Off, only a `PING` does.
        rule!("link-pings.2", {
            let m = self.rows.get_mut(ix(n)).expect(ROW);
            heard(m, n, now, &mut self.soonest, self.evict, fx);
        });
    }

    /// A `PING` from machine `n`, with its flags: a sign of life, and what
    /// it says of itself, told when it changes. Once a `PING`, on the hot
    /// path: no heap call.
    ///
    /// # Panics
    /// When `n` names no row: the caller's fault.
    #[inline]
    pub fn ping(&mut self, n: u32, flags: u8, now: u64, fx: &mut Fx) {
        let m = self.rows.get_mut(ix(n)).expect(ROW);
        heard(m, n, now, &mut self.soonest, self.evict, fx);
        let says = flags & SAYS;
        if m.says != says {
            m.says = says;
            // HEAL 2.11: when it first said full, kept while it says so;
            // the tick looks again once `evict.after` has passed.
            if says & FULL == 0 {
                m.full = None;
                m.full_past = false;
            } else if m.full.is_none() {
                m.full = Some(now);
                self.soonest = self.soonest.min(now.saturating_add(self.evict));
            }
            fx.changes.push(Change::Said(n));
        }
    }

    /// The clock, in milliseconds of the steady clock. Each machine
    /// silent past `evict.after` is gone, told once. The first tick of a
    /// life starts every row's silence: a row made before it counts from
    /// it, and a frame before it counts as reached at it.
    #[inline]
    pub fn tick(&mut self, now: u64, fx: &mut Fx) {
        // At rest no row falls due: the walk is not made.
        if self.clocked && now <= self.soonest {
            return;
        }
        self.walk(now, fx);
    }

    /// The walk of [`Machines::tick`], out of line so the step at rest
    /// pays only the look.
    #[inline(never)]
    fn walk(&mut self, now: u64, fx: &mut Fx) {
        if !self.clocked {
            self.clocked = true;
            for m in &mut self.rows {
                m.heard = m.heard.max(now);
                m.reached = m.reached.map(|at| at.max(now));
                m.full = m.full.map(|at| at.max(now));
            }
            self.soonest = now.saturating_add(self.evict);
            self.unheard = self.soonest;
            return;
        }
        let mut soonest = u64::MAX;
        // This server's own row is never gone.
        let me = self.me;
        for (n, m) in (0u32..).zip(self.rows.iter_mut()).filter(|(n, _)| *n != me) {
            #[cfg(feature = "tally")]
            {
                self.looked += 1;
            }
            // HEAL 2.11: full past `evict.after`, whether silent or not.
            if let (Some(at), false) = (m.full, m.full_past) {
                if crate::full::gone(m, now, self.evict) {
                    m.full_past = true;
                    fx.changes.push(Change::Full(n));
                } else {
                    soonest = soonest.min(at.saturating_add(self.evict));
                }
            }
            if m.gone {
                continue;
            }
            let due = m.heard.saturating_add(self.evict);
            if now > due {
                // `link-pings.3`: a peer silent past `evict.after` is gone
                // to this member. Off, none is.
                rule!("link-pings.3", {
                    m.gone = true;
                    fx.changes.push(Change::Gone(n));
                });
            }
            if !m.gone {
                soonest = soonest.min(due);
            }
        }
        if self.unheard != 0 && self.hosts.iter().any(|h| h.row.is_none()) {
            if now > self.unheard {
                // `link-pings.3`: the hosts no frame reached are gone too.
                // Off, they never are.
                rule!("link-pings.3", {
                    self.unheard = 0;
                    fx.changes.push(Change::Unheard);
                });
            }
            if self.unheard != 0 {
                soonest = soonest.min(self.unheard);
            }
        }
        self.soonest = soonest;
    }

    /// A group's leader needs a link to machine `n` (HEAL 2.5, "Who
    /// dials"): a dial is asked, in `fx.dials`, unless its link is up, a
    /// dial asked within a dial's time waits, or no address is known.
    /// Either side may dial.
    ///
    /// # Panics
    /// When `n` names no row: the caller's fault.
    pub fn reach(&mut self, n: u32, now: u64, fx: &mut Fx) {
        let dial = self.dial;
        let m = self.rows.get_mut(ix(n)).expect(ROW);
        let waits = m.dialled.is_some_and(|at| now < at.saturating_add(dial));
        if n == self.me || m.link.is_some() || m.address.is_empty() || waits {
            return;
        }
        m.dialled = Some(now);
        fx.dials.push(n);
    }

    /// A resource's members record (SHAPES 8, code 5), the whole table as
    /// its home log holds it: a row made or filled for each member, and
    /// `roll` made again from it. A removed member stays in the roll,
    /// marked. A member whose peer id is 0 or is not its disk id's, or
    /// whose peer id names a row of another name or disk id, is not taken,
    /// so a peer id never names two machines: gives how many.
    pub fn members(&mut self, record: &Members<'_>, roll: &mut Roll, now: u64, fx: &mut Fx) -> u32 {
        roll.members.clear();
        let mut refused = 0;
        for m in record.iter() {
            let who = Who { name: m.name, disk: m.disk };
            if m.peer == 0 || peer_id(&m.disk) != m.peer {
                refused += 1;
                continue;
            }
            let n = match self.numbers.get(m.peer) {
                Some(n) => {
                    if self.fill(n, who, false).is_err() {
                        refused += 1;
                        continue;
                    }
                    self.address(n, m.address);
                    n
                }
                None => self.make(m.peer, Some(who), String::from(m.address), now, fx),
            };
            roll.members.push(Member { peer: m.peer, server: n, removed: m.gone });
        }
        refused
    }

    /// A directory's listing of machines (SHAPES 7.3 `LISTING` kind 2): a
    /// row made for each peer id not known, and each row's address and
    /// load taken from it. A peer id of 0, and this server's own, are
    /// passed over.
    pub fn listing(&mut self, machines: &List<'_>, now: u64, fx: &mut Fx) {
        for l in machines.machines().filter(|l| l.peer != 0) {
            let n = match self.numbers.get(l.peer) {
                Some(n) if n == self.me => continue,
                Some(n) => {
                    self.address(n, l.address);
                    n
                }
                None => self.make(l.peer, None, String::from(l.address), now, fx),
            };
            let m = &mut self.rows[ix(n)];
            m.copies = l.copies;
            m.room = l.room;
        }
    }

    /// Machine `n`'s row, if `n` names one.
    #[must_use]
    pub fn get(&self, n: u32) -> Option<&Machine> {
        self.rows.get(ix(n))
    }

    /// The number of the machine of peer id `peer`, if one is known.
    #[must_use]
    pub fn server(&self, peer: u64) -> Option<u32> {
        self.numbers.get(peer)
    }

    /// A share of the map from each row's peer id to its number, for
    /// Node's drive.
    pub(crate) fn numbers(&self) -> Numbers {
        self.numbers.share()
    }

    /// The number and the row of the machine of peer id `peer`, if one is
    /// known.
    #[must_use]
    pub fn by_peer(&self, peer: u64) -> Option<(u32, &Machine)> {
        let n = self.server(peer)?;
        self.get(n).map(|m| (n, m))
    }

    /// This server's own row's number.
    #[must_use]
    pub fn me(&self) -> u32 {
        self.me
    }

    /// The peer ids of the machines `hosts` names, in its order, once each
    /// has a row; none before.
    pub fn hosts(&self) -> Option<impl Iterator<Item = u64> + '_> {
        let rows = &self.rows;
        self.hosts
            .iter()
            .all(|h| h.row.is_some())
            .then(|| self.hosts.iter().filter_map(|h| h.row).map(|n| rows[ix(n)].peer))
    }

    /// Whether a member of `name` may link: `hosts` names it, or names
    /// none (HEAL 2.1, "The table's rows").
    #[must_use]
    pub fn named(&self, name: &[u8; 16]) -> bool {
        self.hosts.is_empty() || self.hosts.iter().any(|h| h.name == *name)
    }

    /// How many machines `hosts` names that have no row yet, none of them
    /// heard, while they are not gone (HEAL 2.5, "Counting machines").
    #[must_use]
    pub fn unheard(&self) -> u64 {
        if self.unheard == 0 {
            return 0;
        }
        self.hosts.iter().map(|h| u64::from(h.row.is_none())).sum()
    }

    /// The rows of the machines `hosts` names that have one, in its order.
    pub fn hosts_rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.hosts.iter().filter_map(|h| h.row)
    }

    /// The place in `hosts` of the machine row `n` holds; none for a row
    /// `hosts` does not name, such as a wiped dir's new peer.
    #[must_use]
    pub fn place(&self, n: u32) -> Option<u32> {
        (0u32..).zip(&self.hosts).find(|(_, h)| h.row == Some(n)).map(|(k, _)| k)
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

    /// The rows the tick's walks have looked at since the table was made.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn looked(&self) -> u64 {
        self.looked
    }

    /// The room the table holds, in bytes: its rows and their addresses,
    /// and its maps, counted by entry.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::{cap, size};
        let addresses: u64 = self.rows.iter().map(|m| u64::try_from(m.address.capacity()).unwrap_or(u64::MAX)).sum();
        let hosts: u64 = self.hosts.iter().map(|h| u64::try_from(h.address.capacity()).unwrap_or(u64::MAX)).sum();
        cap(&self.rows) + addresses + hosts + self.numbers.len() * size::<(u64, u32)>() + cap(&self.hosts)
    }

    /// A new row, its silence counted from `now`, told as made.
    fn make(&mut self, peer: u64, who: Option<Who>, address: String, now: u64, fx: &mut Fx) -> u32 {
        let n = self.row(peer, who, address, now);
        self.soonest = self.soonest.min(now.saturating_add(self.evict));
        fx.changes.push(Change::Made(n));
        n
    }

    /// A new row, heard from at `now`.
    fn row(&mut self, peer: u64, who: Option<Who>, address: String, now: u64) -> u32 {
        let n = self.count();
        self.rows.push(Machine {
            peer,
            who,
            address,
            link: None,
            heard: now,
            reached: None,
            says: 0,
            gone: false,
            full: None,
            full_past: false,
            dialled: None,
            copies: 0,
            room: 0,
        });
        self.numbers.insert(peer, n);
        n
    }

    /// Row `n`, found by its peer id, is `who`: a row a listing made
    /// learns it; one that knows another is refused, but where `moves`, one
    /// that knows its disk under another name takes the new name, and
    /// gives true.
    fn fill(&mut self, n: u32, who: Who, moves: bool) -> Result<bool, Refused> {
        let m = &mut self.rows[ix(n)];
        let moved = m.who.is_some_and(|w| w.disk == who.disk && w.name != who.name);
        match m.who {
            Some(w) if w == who => return Ok(false),
            // `disk-incarnation.2`: the peer id is the root's id alone, so
            // a known disk under another name is that root at another
            // address. Off, it is refused as two machines.
            Some(_) if !(moves && rule!("disk-incarnation.2", moved, off = false)) => return Err(Refused::TwoMachines),
            _ => m.who = Some(who),
        }
        Ok(moved)
    }

    /// Row `n`'s address is `address`, unless that is empty. Its room is
    /// kept.
    fn address(&mut self, n: u32, address: &str) {
        let m = &mut self.rows[ix(n)];
        if !address.is_empty() && m.address != address {
            m.address.clear();
            m.address.push_str(address);
        }
    }
}

/// A frame of machine `n`, row `m`, came at `now`: it is heard from and
/// reached; a gone mark clears, and no row that is not gone falls due
/// before `soonest` then.
#[inline]
fn heard(m: &mut Machine, n: u32, now: u64, soonest: &mut u64, evict: u64, fx: &mut Fx) {
    m.heard = m.heard.max(now);
    m.reached = Some(m.reached.map_or(now, |at| at.max(now)));
    if m.gone {
        // `link-pings.4`: a peer's gone mark clears as soon as the peer
        // answers again. Off, it stays gone.
        rule!("link-pings.4", {
            m.gone = false;
            *soonest = (*soonest).min(m.heard.saturating_add(evict));
            fx.changes.push(Change::Back(n));
        });
    }
}
