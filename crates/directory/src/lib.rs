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
//! - `lib`: the door, the messages read by `wire` (`soft-directory.4`'s
//!   end of a link that sends what does not decode), the lookups;
//! - `table`: the projects, the links, the names and the entries, each
//!   entry on two chains, its announcer's link's and its name's (or its
//!   project's machines'), so a link's end, a withdrawal and a lookup each
//!   walk only what they touch; the rules (`soft-directory.4`, `.11`,
//!   `.12`), a link's cap and the silence of a link, by a wheel of beats;
//! - `index`: the hash indexes, keyed by the caller's seed;
//! - `takeover`: the waits of a server that would take the host's place
//!   (`soft-directory.6`), drawn by `io` and the world alike.
//!
//! Rules this crate keeps, as flow does: no `std`, no `unsafe`, no I/O; it
//! depends on `wire` and `rule` only; no floats, no `std` hashed
//! container, no machine-sized type named in any file. Nothing reads a
//! clock: time comes as [`Input::Tick`], the host's beat. `tests/rules.rs`
//! reads the source and fails if a rule is broken.

#![no_std]

extern crate alloc;

mod index;
mod table;
mod takeover;

use alloc::vec::Vec;

use wire::frame::{ANNOUNCE, CAP, LOOKUP, PING, WITHDRAW};
use wire::link_heal::{self, Link, Machine};
use wire::num::{ix, ix64, len64};
use wire::Refused;

use index::{Keys, NONE};
use table::Table;
pub use takeover::{Takeover, TAKEOVER_FROM, TAKEOVER_MOST, TAKEOVER_SPAN};

/// A link to this directory, as the host numbers it.
pub type LinkNo = u32;

/// One input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// A link to the directory is up: its caller's `HELLO`, of role 3,
    /// named `project`. Every message on the link is that project's. An
    /// `Up` for a link number already up starts it afresh: the old link
    /// ends first, as at a `Down`.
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
/// first and keeps their capacity, so in steady state they stop growing.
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

/// The entries one link may hold (`soft-directory.4`, V5-83): an
/// announcement that would add one more is passed over and counted.
pub const MAX_ENTRIES: u32 = 4096;

/// A listing is gathered on the stack, in a list of 8 or of 64 (whichever
/// holds it, so the common short listing clears 8 places and not 64), or
/// past 64 in a list of its own.
const FEW: u32 = 8;
const MORE: u32 = 64;

/// The bytes a listing's items may take: a frame's cap (`links.4`) less
/// the message's head, the lookup's number, the kind and the count.
const LISTING_ROOM: u64 = CAP as u64 - 32;
/// The bytes a listed machine takes beside its address and its hashes, and
/// more than an address takes beside its text.
const BESIDE: u64 = 40;

/// What the table holds, for health.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub links: u64,
    pub projects: u64,
    pub names: u64,
    pub resources: u64,
    pub machines: u64,
    /// Announcements passed over for their link's [`MAX_ENTRIES`].
    pub passed: u64,
    pub beat: u64,
}

/// What an entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named<'a> {
    /// A resource held: its name, the id it was announced with and the
    /// address to dial.
    Resource { name: &'a str, id: [u8; 16], address: &'a str },
    /// A machine.
    Machine(Machine<'a>),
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
#[derive(Debug)]
pub struct Directory {
    t: Table,
}

impl Directory {
    /// An empty table. `seed` keys the hash of its indexes, so a name
    /// cannot be picked to slow them; nothing it gives depends on it.
    #[must_use]
    pub fn new(seed: u64) -> Directory {
        Directory { t: Table::new(Keys::new(seed)) }
    }

    /// Takes one input; clears `fx` first.
    pub fn step(&mut self, input: Input<'_>, fx: &mut Effects) {
        fx.clear();
        match input {
            Input::Up { link, project } => self.t.up(link, project),
            Input::Down { link } => {
                if let Some(l) = self.t.link_of(link) {
                    self.t.close(l);
                }
            }
            Input::Message { link, verb, flags, body } => {
                if let Some(l) = self.t.link_of(link) {
                    self.t.hear(l);
                    self.message(l, link, verb, flags, body, fx);
                }
            }
            Input::Tick => self.t.tick(fx),
        }
    }

    /// One message on link slot `l`, read by `wire`.
    fn message(&mut self, l: u32, link: LinkNo, verb: u8, flags: u8, body: &[u8], fx: &mut Effects) {
        let read = match verb {
            PING => wire::link::ping(flags, body).map(|_| None),
            ANNOUNCE | WITHDRAW | LOOKUP => link_heal::read(verb, flags, body).map(Some),
            _ => return self.t.end(l, Why::Verb(verb), fx),
        };
        match read {
            Err(e) => self.t.end(l, Why::Bad(e), fx),
            Ok(None) => {}
            Ok(Some(m)) => match m {
                Link::AnnounceResource { name, id, address } => self.t.announce(l, name, id, address),
                Link::AnnounceMachine(m) => self.t.announce_machine(l, &m),
                Link::WithdrawResource(name) => self.t.withdraw(l, name),
                Link::WithdrawMachine => self.t.withdraw_machine(l),
                Link::LookupResource { number, name } => self.lookup(link, l, number, name, fx),
                Link::LookupMachines { number } => self.lookup_machines(link, l, number, fx),
                // `read` gives these only for their own verbs, ended above.
                Link::ListingAddresses { .. } | Link::ListingMachines { .. } | Link::Hint(_) => {
                    self.t.end(l, Why::Verb(verb), fx);
                }
            },
        }
    }

    /// A `LISTING` of the addresses of `name` in the link's project, in
    /// the order announced, sent on the link. A name with none, or not
    /// known, is listed with none (`soft-directory.10`: the asker asks
    /// again).
    fn lookup(&self, link: LinkNo, l: u32, number: u64, name: &str, fx: &mut Effects) {
        let (n, addresses) = self.t.addresses(l, name);
        let addresses = fitting(addresses, |a| len64(a.as_bytes()));
        let at = len64(&fx.bytes);
        let put = gathered(n, addresses, "", |list| link_heal::put_listing_addresses(&mut fx.bytes, number, list));
        sent(fx, link, at, put);
    }

    /// A `LISTING` of the machines of the link's project, in the order
    /// announced, sent on the link.
    fn lookup_machines(&self, link: LinkNo, l: u32, number: u64, fx: &mut Effects) {
        const BLANK: Machine<'_> = Machine { peer: 0, address: "", copies: 0, room: 0, hashes: &[] };
        let (n, machines) = self.t.machines(l);
        let machines = fitting(machines, |m| len64(m.address.as_bytes()) + len64(m.hashes));
        let at = len64(&fx.bytes);
        let put = gathered(n, machines, BLANK, |list| link_heal::put_listing_machines(&mut fx.bytes, number, list));
        sent(fx, link, at, put);
    }

    /// What the table holds.
    #[must_use]
    pub fn counts(&self) -> Counts {
        self.t.counts()
    }

    /// Every entry, resources and machines, in the table's order.
    pub fn entries(&self) -> impl Iterator<Item = View<'_>> {
        self.t.views()
    }

    /// The room the table's buffers hold, in items: a heap call that grows
    /// one shows here. The effects' room is the caller's to read.
    #[must_use]
    pub fn room(&self) -> u64 {
        self.t.room()
    }
}

/// The `n` items `items` gives, gathered in a list on the stack of [`FEW`]
/// or [`MORE`] places, or past that in one on the heap, handed to `put`.
fn gathered<T: Copy, R>(n: u32, items: impl Iterator<Item = T>, blank: T, put: impl FnOnce(&[T]) -> R) -> R {
    fn fill<T: Copy>(list: &mut [T], items: impl Iterator<Item = T>) -> &[T] {
        let k = list.iter_mut().zip(items).map(|(place, item)| *place = item).count();
        &list[..k]
    }
    if n <= FEW {
        put(fill(&mut [blank; ix(FEW)], items))
    } else if n <= MORE {
        put(fill(&mut [blank; ix(MORE)], items))
    } else {
        put(&items.collect::<Vec<T>>())
    }
}

/// `items` but those their listing has no room for, each of `size` bytes,
/// the longest left out first. A listing goes in a frame of its own, and
/// its asker refuses one past the cap; and a long address that took the
/// room would hide each one announced after it.
fn fitting<T>(items: impl Iterator<Item = T> + Clone, size: impl Fn(&T) -> u64) -> impl Iterator<Item = T> {
    let takes = move |item: &T| size(item) + BESIDE;
    // The size from which not every item fits, and the room those of that
    // size have, the shorter ones placed.
    let (mut most, mut room) = (u64::MAX, LISTING_ROOM);
    if items.clone().map(|item| takes(&item)).sum::<u64>() > LISTING_ROOM {
        let mut sizes: Vec<u64> = items.clone().map(|item| takes(&item)).collect();
        sizes.sort_unstable();
        let mut left = LISTING_ROOM;
        for s in sizes {
            if s != most {
                (most, room) = (s, left);
            }
            let Some(l) = left.checked_sub(s) else { break };
            left = l;
        }
    }
    items.filter(move |item| {
        let s = takes(item);
        if s != most {
            return s < most;
        }
        let left = room.checked_sub(s);
        room = left.unwrap_or(room);
        left.is_some()
    })
}

/// Notes a message written at `at` as sent on `link`. `wire` refuses only
/// a message past 4 GiB, which no listing is.
fn sent(fx: &mut Effects, link: LinkNo, at: u64, put: Result<(), Refused>) {
    match put {
        Ok(()) => fx.list.push(Effect::Send { link, bytes: Span { at, len: len64(&fx.bytes) - at } }),
        Err(_) => fx.bytes.truncate(ix64(at)),
    }
}

/// Whether a slot number names a slot.
const fn is(slot: u32) -> bool {
    slot != NONE
}
