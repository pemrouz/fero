//! `flow`: the server's half of the live link (client DESIGN 2.10).
//!
//! A server sends each group's committed batches to the subscriptions that
//! hold them. A subscription in **state mode**, from a client over a link,
//! gets a picture (`SNAP`) when it needs one, then each later batch as a run
//! of a `DELTA`: of the whole resource, or, on a partition's link, of the
//! batch's records of that partition. One in **log mode**, from a reader in the server's own
//! process over the local link, gets each later batch whole, in offset
//! order, as a value Node hands up, and no picture; one over a remote link
//! (selector 4) gets a `SNAP` of no row, then its records from its start
//! as `DELTA`s. `END` ends any of them.
//!
//! One [`Links`] serves every group of a server process. Node owns it and
//! feeds it inside its own step, so a replay makes every message again. Its
//! door is the kernel's shape: [`Links::step`] takes one [`Input`] and gives
//! [`Effects`] in buffers Node owns; [`Links::seal`] ends Node's step with
//! one frame for each remote link that has messages waiting.
//!
//! - `lib`: the door, the groups and the subscriptions: a `SUB`'s checks
//!   (`subscribe.1`, `.2`, `.4`, `.5`, `.7`) and where it joins, a
//!   subscriber's `END` (`subscribe.27`), a link down, bytes sent;
//! - `ring`: a group's last batches under a byte cap, with each slot's
//!   floor;
//! - `delta`: an applied batch walked once for the slots it touched
//!   (`positions.1`) and handed to every subscriber of its group
//!   (`subscribe.6`), and the `DELTA` each subscriber gets a round, its runs'
//!   records shared (`subscribe.32`), its time steps its own
//!   (`subscribe.41`), and its length known as each run joins it;
//! - `part`: a partition's records of a batch, copied once for every
//!   subscriber of the partition, and the run a subscriber gets of a
//!   batch;
//! - `log`: a log reader below the ring, fed the log's entries below it
//!   by Node (`LogFrom`, `Past`), then joined to the ring;
//! - `reader`: a log reader over a remote link (spec/LOG.md): where its
//!   start lies, its end, its own credit;
//! - `snap`: the picture, written from Node's walk of a group's rows as
//!   they stood at its start, across steps while its link has room
//!   (`subscribe.31`), cut into parts under a cap (`subscribe.37`); a
//!   one-time read ends after it (`subscribe.28`), and the picture names
//!   the place its rows are good at (`subscribe.3`);
//! - `queue`: each remote link's send queue under a byte cap
//!   (`subscribe.31`), and the round's frames, in which a remote
//!   subscription's runs are taken from the ring as its link takes bytes;
//! - `effect`: what a call gives back.
//!
//! Rules this crate keeps, as the kernel does: no `std`, no `unsafe`, no
//! I/O; it depends on `wire` and `rule` only; no hashed containers, no
//! floats, and no machine-sized type named in any file: a position comes
//! from `wire`'s number bridge. Nothing reads a clock: a batch's writer time
//! is its own. `tests/rules.rs` reads the source and fails if a rule is
//! broken.

#![no_std]

extern crate alloc;

pub(crate) mod delta;
pub mod effect;
mod log;
mod part;
mod queue;
mod reader;
mod ring;
mod snap;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

use rule::rule;
use wire::flow::{At, Until, BAD_CURSOR, LOG, LOG_READ, ONE_READ, PARTITION, RETRY, STATE, WHOLE};
use wire::num::{ix, len64};
use wire::slot::SLOTS;
use wire::value::Keys;
use wire::{Refused, Version};

pub use effect::{Ask, Cause, Effect, Effects, Piece, Records, Span};
pub use snap::{Picture, Took, PART_HEAD};

use queue::{Item, Link};
use ring::Ring;

/// The epoch of every version in slice 1: a record's version is its slot
/// sequence under epoch 0 (`row-version.1`), so a cursor of another epoch
/// is not this server's.
pub const EPOCH: u32 = 0;

/// The ring's byte cap, a dial: 4 MiB, a guess (client DESIGN 2.10). It
/// counts what the ring keeps: each batch's bytes and the charges below.
pub const RING_CAP: u64 = 4 << 20;
/// What the ring's cap counts for each batch beside its bytes: its entry,
/// the entry's two counts, its place in the ring and 16 bytes of the
/// allocator's own for each of its four blocks, as a 64-bit build lays
/// them out. A fixed number, so the ring drops the same
/// batches on every machine.
pub const ENTRY_COST: u64 = 256;
/// What the ring's cap counts for each slot a batch touched.
pub const TOUCHED_COST: u64 = 16;
/// What the ring's cap counts for each part beside its records' and its
/// partition's bytes: the part, its two counts, its place in its batch's
/// list and 16 bytes for each of its three blocks.
pub const PART_COST: u64 = 160;
/// A remote link's send queue's byte cap, a dial: 8 MiB, a guess. It holds
/// any batch whole, 1 MiB at most (`links.4`): one that no empty link could
/// hold would end its subscription at every try.
pub const QUEUE_CAP: u64 = 8 << 20;
/// A picture's part is cut once its rows pass this many bytes, a dial.
pub const PART_CAP: u64 = 1 << 20;
/// The bytes of flow's messages a frame takes, a dial: half the 4 MiB a
/// frame may hold (`wire::frame::CAP`), so Node's own messages fit beside
/// them. A message larger still goes alone.
pub const FRAME_BUDGET: u64 = 2 << 20;
/// The most bytes any message flow makes may hold, a fixed number: 2 MiB,
/// half the 4 MiB a frame may hold (`wire::frame::CAP`), so a frame stays
/// under its cap with Node's own messages beside flow's (SHAPES question
/// 27; client DESIGN 2.10). [`Links::new`] lowers the dials to keep it.
pub const MESSAGE_CAP: u64 = (wire::frame::CAP / 2) as u64;
/// The room a message's head is given under [`MESSAGE_CAP`]: 64 KiB. A
/// picture's place or a `DELTA`'s slots touched name 4,096 slots at most,
/// each in 12 bytes at most, and the rest of a head is a few bytes.
pub const HEAD_ROOM: u64 = 64 << 10;
/// The bytes of `Past` Node feeds a log reader a step, a dial: 1 MiB, a
/// guess. Flow does not hold Node to it; Node reads it with
/// [`Links::dials`], so a long log does not hold one step.
pub const PAST_CAP: u64 = 1 << 20;

/// The dials, each a guess the build may tune.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    pub ring_cap: u64,
    pub queue_cap: u64,
    pub part_cap: u64,
    pub frame_budget: u64,
    pub past_cap: u64,
}

impl Default for Dials {
    fn default() -> Dials {
        Dials {
            ring_cap: RING_CAP,
            queue_cap: QUEUE_CAP,
            part_cap: PART_CAP,
            frame_budget: FRAME_BUDGET,
            past_cap: PAST_CAP,
        }
    }
}

/// A link: Node's number for it, and whether it is the local link, the
/// readers in the server's own process (call 3, the server page's E9). Flow
/// gives a local link values, not frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LinkId {
    pub no: u32,
    pub local: bool,
}

/// A group of a resource this process holds: Node's number for the
/// resource, and the group's number in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupNo {
    pub res: u32,
    pub group: u16,
}

/// An entry of a group's ring: the group, and the entry's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RingAt {
    pub group: GroupNo,
    pub n: u64,
}

/// What a group is, given once before its first input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupOpts {
    /// The resource's id, as a `SUB` names it (SHAPES 7.6 field 2).
    pub resource: [u8; 16],
    /// How many slots the resource's partitions hash into, as the kernel's
    /// `GroupOpts::slots`: a power of two, at most 4,096, the wire's
    /// count.
    pub slots: u32,
}

/// One input, through [`Links::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// The fold holds every committed entry it has (at the open, or after a
    /// restart's replay): the index of the last one applied, 0 for none, the
    /// group's slots, rising, and each one's applied sequence, from the
    /// kernel's `Group::table`. The index may be past every `Applied`: a
    /// save loaded gives none. Nothing is served before it (`subscribe.1`,
    /// `subscribe.4`).
    Loaded { group: GroupNo, applied: u64, slots: &'a [u16], seqs: &'a [u64] },
    /// The fold, which held nothing, begins to take a save's rows, which
    /// come in no `Applied`: every subscription of the group ends `retry`,
    /// and nothing is served until `Loaded` comes again.
    Unloaded { group: GroupNo },
    /// A `SUB`, read strictly, for a group Node holds.
    Sub { link: LinkId, group: GroupNo, sub: wire::flow::Sub<'a> },
    /// A subscriber's `END`.
    End { link: LinkId, sub: u64 },
    /// The fold applied a committed entry: its bytes (empty for Raft's own
    /// entry at a new term) and its index, rising. A replay's entries come
    /// so too. With `checked`, the mark the kernel's strict read of these
    /// bytes gave (`wire::batch::read`), flow opens the batch and does not
    /// read it again; with none, it reads it.
    Applied { group: GroupNo, batch: &'a [u8], applied: u64, checked: Option<wire::batch::Checked> },
    /// The network took this many bytes of flow's frames on the link: the
    /// bytes of the frames' pieces ([`Effects::frame_len`]), not Node's own
    /// messages beside them.
    Sent { link: LinkId, bytes: u64 },
    /// The link is gone.
    Down { link: LinkId },
    /// After [`Effect::NeedLog`], at once: where the group's log starts,
    /// its first kept index, and each slot's last change below it, none
    /// when the log was never cut. Node gives it again at each
    /// `NeedLog`.
    LogFrom { link: LinkId, sub: u64, first: u64, slots: &'a [u16], seqs: &'a [u64] },
    /// One committed entry of the group's log below the ring, for a reader
    /// that needs it: its bytes (empty for Raft's own entry at a new term)
    /// and its index. Node feeds every index from `LogFrom`'s first up to
    /// the latest `NeedLog`'s `to`, oldest first.
    Past { link: LinkId, sub: u64, batch: &'a [u8], applied: u64 },
    /// Tape form 13: the link's thread holds a frame of it, past its
    /// credit (spec/SURFACE.md 5.19 pick 4). A paused link is framed
    /// nothing, but for its `END`s once it is cut (`queue`).
    Paused { link: LinkId },
    /// Tape form 14: the link's thread holds nothing of it again. Its
    /// runs go on from the ring, and each subscription that skipped takes
    /// a fresh picture ([`Effect::NeedPicture`]).
    Go { link: LinkId },
    /// A log reader's own `CREDIT`, its sub not 0 (spec/LOG.md pick 8):
    /// its first is the reader's window, each later one frees bytes.
    Credit { link: LinkId, sub: u64, bytes: u64 },
    /// The group's rows stand still here from now on: the server at `to`
    /// serves them (spec/DISK.md 2.6), or, `dropped`, its table is being
    /// dropped (spec/DROP.md 2). Each remote subscription of it ends with
    /// `code`, `moved` there; a local one stays, with the rows it has.
    Over { group: GroupNo, code: u8, to: Option<&'a str> },
    /// A remote link's `SUB`, numbered `sub`, of such a group: it ends with
    /// `code`.
    SubOver { link: LinkId, sub: u64, group: GroupNo, code: u8, to: Option<&'a str> },
    /// The group is held here no more, its remote subscriptions ended
    /// (`Over`): its ring and its local ones go, and nothing is told.
    Gone { group: GroupNo },
}

/// Counts the counted pins read (client DESIGN 5.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Applied batches that joined a ring.
    pub batches: u64,
    /// Records parts built: a CRC worked out over a batch's records, or
    /// over a partition's records of a batch, once for every subscriber
    /// that shares them (CL4).
    pub parts: u64,
    /// The most any link's queue ever held, in bytes (CL5).
    pub peak: u64,
    /// Batches walked again for their parts: a subscriber needed a
    /// partition's part of a batch last walked before the partition's hold
    /// began, and that walk built the part of every partition held then,
    /// so subscribers that join together share one walk (client DESIGN
    /// 2.10).
    pub walks: u64,
    /// Pictures that waited for their link's room at least once (client
    /// DESIGN 2.10, "A picture across steps").
    pub waited: u64,
    /// Applied batches flow read itself, given no mark: each a checksum
    /// flow ran (`batch-checksum.1`: each receiver checks a batch once, so
    /// a batch Node read already comes with its mark).
    pub reads: u64,
}

/// Where a subscription stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Waiting for Node's walk of its picture.
    Picture,
    /// A log reader below the ring, fed the log's entries below it.
    Log,
    /// Getting each batch.
    Live,
    /// Live on a paused link when the ring dropped a batch it was owed
    /// (`subscribe.34`): owed nothing, its runs gone, it takes a fresh
    /// picture at form 14.
    Skipped,
    /// Ended: its queue drains, its `END` last, then it is gone.
    Ending,
}

/// One subscription.
#[derive(Debug)]
pub(crate) struct Sub {
    pub(crate) group: GroupNo,
    pub(crate) mode: u8,
    pub(crate) selector: u8,
    /// For a partition's link or a one-time read: the partition's step,
    /// as its bytes.
    pub(crate) key: Vec<u8>,
    /// The key of the rows it reads, as a row-key list's bytes
    /// (SHAPES 5.1, its count first): a partition's, of one step, or one
    /// row's in a room, of two; empty for every row.
    pub(crate) of: Vec<u8>,
    /// For a partition's link or a one-time read: the partition's slot.
    pub(crate) key_slot: u16,
    pub(crate) state: State,
    /// The writer time of the last run sent on it.
    pub(crate) last_time: Option<u64>,
    /// Live on a remote link: its place in its group's ring, the next
    /// batch it is owed.
    pub(crate) next: u64,
    /// What waits to go, in order: remote links only.
    pub(crate) queue: VecDeque<Item>,
    /// Reading the log below the ring: its feed.
    pub(crate) feed: Option<log::Feed>,
    /// Waiting for its picture: the picture's state.
    pub(crate) pic: Option<snap::Pic>,
    /// Whether it is listed in [`Links::due`].
    pub(crate) due: bool,
    /// It resumed from its place and asked for the word, not sent yet: it
    /// goes once it is owed nothing more (`queue`).
    pub(crate) word: bool,
    /// A log reader on a remote link (`reader.rs`).
    pub(crate) read: Option<alloc::boxed::Box<reader::Read>>,
}

impl Sub {
    /// Lists the subscription, `at` its place in the links' table, among
    /// those the next seal looks at. A subscription on the local link is
    /// never framed, so it is never listed.
    pub(crate) fn note(&mut self, at: (LinkId, u64), due: &mut Vec<(LinkId, u64)>) {
        if !self.due && !at.0.local {
            self.due = true;
            due.push(at);
        }
    }

    /// A partition's link's partition, by first step, and its slot.
    pub(crate) fn part(&self) -> Option<(&[u8], u16)> {
        (self.selector == PARTITION).then_some((self.key.as_slice(), self.key_slot))
    }

    /// It moves to `state`, but from `Picture`: a reader below a row
    /// looks for its start while its first `SNAP` is written, and that
    /// picture's end moves it on (`snap.rs`).
    pub(crate) fn set(&mut self, state: State) {
        if self.state != State::Picture {
            self.state = state;
        }
    }
}

/// One group of a resource.
#[derive(Debug)]
pub(crate) struct Group {
    pub(crate) opts: GroupOpts,
    pub(crate) mask: u16,
    pub(crate) loaded: bool,
    /// A batch did not read: the group serves no more.
    pub(crate) broken: bool,
    /// Whether each slot is the group's, from `Loaded`.
    pub(crate) owned: Vec<bool>,
    /// The group's slots, rising.
    pub(crate) slots: Vec<u16>,
    /// Each slot's last sequence the fold applied, as flow knows it.
    pub(crate) seen: Vec<u64>,
    /// Each slot's floor (see `ring`).
    pub(crate) floor: Vec<u64>,
    /// Each slot's last change the ring may not hold (see `ring`).
    pub(crate) lost: Vec<u64>,
    pub(crate) ring: Ring,
    /// Its subscriptions, in order.
    pub(crate) members: BTreeSet<(LinkId, u64)>,
    /// The index of the last entry applied.
    pub(crate) applied: Option<u64>,
    /// The partitions its members hold, by first step.
    pub(crate) held: BTreeMap<Vec<u8>, Held>,
    /// How many holds of a partition have begun: a partition comes to be
    /// held when its first member joins, and again after its last leaves.
    pub(crate) holds: u64,
    /// Batches walked again for their parts.
    pub(crate) walks: Cell<u64>,
}

/// A partition some members of a group hold.
#[derive(Debug)]
pub(crate) struct Held {
    /// Its slot.
    pub(crate) slot: u16,
    /// How many members hold it.
    pub(crate) subs: u64,
    /// The number of this hold, the group's count of holds when it began:
    /// a walk of a batch made since builds the partition's part.
    pub(crate) hold: u64,
}

impl Group {
    fn new(opts: GroupOpts) -> Group {
        let n = ix(opts.slots);
        Group {
            opts,
            mask: u16::try_from(opts.slots.saturating_sub(1)).unwrap_or(u16::MAX),
            loaded: false,
            broken: false,
            owned: vec![false; n],
            slots: Vec::new(),
            seen: vec![0; n],
            floor: vec![0; n],
            lost: vec![0; n],
            ring: Ring::new(),
            members: BTreeSet::new(),
            applied: None,
            held: BTreeMap::new(),
            holds: 0,
            walks: Cell::new(0),
        }
    }

    /// Whether `slot` is the group's.
    pub(crate) fn owns(&self, slot: u16) -> bool {
        self.owned.get(ix(u32::from(slot))).copied().unwrap_or(false)
    }

    /// The slot's last applied sequence, as flow knows it.
    pub(crate) fn seen(&self, slot: u16) -> u64 {
        self.seen.get(ix(u32::from(slot))).copied().unwrap_or(0)
    }

    /// A subscription joins the members; a partition's link holds its
    /// partition, a new hold if no member held it.
    pub(crate) fn join(&mut self, at: (LinkId, u64), part: Option<(&[u8], u16)>) {
        if !self.members.insert(at) {
            return;
        }
        if let Some((key, slot)) = part {
            let next = self.holds + 1;
            let h = self.held.entry(key.to_vec()).or_insert(Held { slot, subs: 0, hold: next });
            if h.hold == next {
                self.holds = next;
            }
            h.subs += 1;
        }
    }

    /// A subscription leaves the members; its partition is held while
    /// another member holds it.
    pub(crate) fn leave(&mut self, at: (LinkId, u64), part: Option<&[u8]>) {
        if !self.members.remove(&at) {
            return;
        }
        let Some(key) = part else { return };
        let Some(h) = self.held.get_mut(key) else { return };
        h.subs = h.subs.saturating_sub(1);
        if h.subs == 0 {
            self.held.remove(key);
        }
    }

    /// Whether a walk of a batch made when `walked` holds had begun built
    /// the part of the partition `key`: it is held, by a hold begun by
    /// then.
    pub(crate) fn covers(&self, key: &[u8], walked: u64) -> bool {
        self.held.get(key).is_some_and(|h| h.hold <= walked)
    }

    /// The last entry applied, as a place names it: index 0 before any.
    pub(crate) fn entry(&self) -> Option<Version> {
        Version::new(EPOCH, self.applied.unwrap_or(0)).ok()
    }

    /// The slot's floor.
    pub(crate) fn floor(&self, slot: u16) -> u64 {
        self.floor.get(ix(u32::from(slot))).copied().unwrap_or(0)
    }

    /// The slot's last change the ring may not hold.
    pub(crate) fn lost(&self, slot: u16) -> u64 {
        self.lost.get(ix(u32::from(slot))).copied().unwrap_or(0)
    }

    /// The fold took records of the slot, up to `seq`, that flow never saw:
    /// any may be a change.
    pub(crate) fn unseen(&mut self, slot: u16, seq: u64) {
        for list in [&mut self.floor, &mut self.lost] {
            if let Some(p) = list.get_mut(ix(u32::from(slot))) {
                *p = (*p).max(seq);
            }
        }
    }

    /// The log index a reader below the ring is fed up to: the ring's first
    /// entry's, or one past the last index applied when the ring holds
    /// none, or 0 when none was.
    pub(crate) fn log_to(&self) -> u64 {
        self.ring.first_index().unwrap_or_else(|| self.applied.map_or(0, |a| a.saturating_add(1)))
    }
}

/// The server's half of every live link of one process.
#[derive(Debug)]
pub struct Links {
    pub(crate) dials: Dials,
    pub(crate) groups: BTreeMap<GroupNo, Group>,
    pub(crate) subs: BTreeMap<(LinkId, u64), Sub>,
    pub(crate) links: BTreeMap<LinkId, Link>,
    /// How many links are paused. While none is, a batch's steps look no
    /// link up for it, so a link with no credit costs what it did.
    pub(crate) pauses: u32,
    /// How many log readers on remote links it serves: the seal frames
    /// them apart while there are any (`reader.rs`).
    pub(crate) readers: u32,
    /// The subscriptions the next seal looks at: every one with something
    /// to frame, its last bytes to go before it does, or its link's close
    /// to follow, is listed, so a seal's work does not rise with the
    /// subscriptions that have nothing to send. An entry may be stale: a
    /// subscription gone, or with nothing left to send, is passed.
    pub(crate) due: Vec<(LinkId, u64)>,
    /// The pictures whose last part waits for room, for the next seal; an
    /// entry may be stale here too.
    pub(crate) ends: Vec<(LinkId, u64)>,
    /// The room a batch's read keeps a wide object's keys in.
    pub(crate) keys: Keys,
    /// Scratch: a walk's records, each its slot, its sequence and whether it
    /// is a change.
    pub(crate) scratch: Vec<(u16, u64, bool)>,
    /// Scratch: a cursor's sequence for each slot.
    pub(crate) cursor: Vec<u64>,
    /// Scratch: a group's members, as a batch hands them its entry.
    pub(crate) members: Vec<(LinkId, u64)>,
    /// The places' `DELTA`s the seal under way keeps.
    pub(crate) places: Vec<delta::Place>,
    pub(crate) counts: Counts,
}

impl Default for Links {
    fn default() -> Links {
        Links::new(Dials::default())
    }
}

impl Links {
    /// No group yet, with these dials: a frame budget above
    /// [`MESSAGE_CAP`] is lowered to it, and a part cap above it less
    /// [`HEAD_ROOM`] to that, so no message passes it.
    #[must_use]
    pub fn new(dials: Dials) -> Links {
        let frame_budget = dials.frame_budget.min(MESSAGE_CAP);
        let part_cap = dials.part_cap.min(MESSAGE_CAP - HEAD_ROOM);
        Links {
            dials: Dials { frame_budget, part_cap, ..dials },
            groups: BTreeMap::new(),
            subs: BTreeMap::new(),
            links: BTreeMap::new(),
            pauses: 0,
            readers: 0,
            due: Vec::new(),
            ends: Vec::new(),
            keys: Keys::new(),
            scratch: Vec::new(),
            cursor: Vec::new(),
            members: Vec::new(),
            places: Vec::new(),
            counts: Counts::default(),
        }
    }

    /// Makes a group, before its first input; a group already made stays
    /// as it is.
    ///
    /// # Errors
    /// [`Refused::BadSlot`] when `opts.slots` is not a power of two from 1
    /// to 4,096: a resource's slots on the wire are below 4,096 (SHAPES 2,
    /// `wire::slot::SLOTS`), so a reader refuses any slot past them.
    pub fn group(&mut self, no: GroupNo, opts: GroupOpts) -> Result<(), Refused> {
        if !opts.slots.is_power_of_two() || opts.slots > u32::from(SLOTS) {
            return Err(Refused::BadSlot);
        }
        self.groups.entry(no).or_insert_with(|| Group::new(opts));
        Ok(())
    }

    /// The dials it was made with: Node reads `past_cap` here.
    #[must_use]
    pub fn dials(&self) -> Dials {
        self.dials
    }

    /// The counts the counted pins read.
    #[must_use]
    pub fn counts(&self) -> Counts {
        Counts { walks: self.groups.values().map(|g| g.walks.get()).sum(), ..self.counts }
    }

    /// How many partitions' parts the batch at `at` keeps, and what the
    /// ring's cap counts for them, while its ring holds it: a gauge of what
    /// the parts add to the ring.
    #[must_use]
    pub fn parts(&self, at: RingAt) -> (u64, u64) {
        self.groups.get(&at.group).and_then(|g| g.ring.get(at.n)).map_or((0, 0), |e| {
            let parts = e.parts.borrow();
            (len64(&parts), parts.iter().map(|p| p.cost()).sum())
        })
    }

    /// The bytes of the batch at `at`, while its ring holds it: what Node
    /// copies into a kind 1 item for a [`Effect::Batch`].
    #[must_use]
    pub fn batch(&self, at: RingAt) -> Option<&[u8]> {
        Some(&self.groups.get(&at.group)?.ring.get(at.n)?.batch)
    }

    /// The batch of a group's log entry `index`, while its ring holds it.
    #[must_use]
    pub fn entry(&self, group: GroupNo, index: u64) -> Option<&[u8]> {
        let ring = &self.groups.get(&group)?.ring;
        ring.get(ring.at_index(index)).filter(|e| e.index == index).map(|e| &e.batch[..])
    }

    /// Each slot's floor in a group's ring, for the group's slots: the
    /// oldest place still kept.
    #[must_use]
    pub fn floors(&self, group: GroupNo) -> Vec<(u16, u64)> {
        self.groups.get(&group).map_or_else(Vec::new, |g| g.slots.iter().map(|&s| (s, g.floor(s))).collect())
    }

    /// How many batches a group's ring holds, and what its cap counts of
    /// them.
    #[must_use]
    pub fn ring(&self, group: GroupNo) -> (u64, u64) {
        self.groups.get(&group).map_or((0, 0), |g| (g.ring.len(), g.ring.bytes()))
    }

    /// How many subscriptions a group serves: live ones, those waiting for
    /// a picture, and log readers fed the log below the ring.
    #[must_use]
    pub fn members(&self, group: GroupNo) -> u64 {
        self.groups.get(&group).map_or(0, |g| u64::try_from(g.members.len()).unwrap_or(u64::MAX))
    }

    /// Whether a subscription is there, in any state.
    #[must_use]
    pub fn has(&self, link: LinkId, sub: u64) -> bool {
        self.subs.contains_key(&(link, sub))
    }

    /// Whether a link is paused: form 13 came, and no form 14 since.
    #[must_use]
    pub fn paused(&self, link: LinkId) -> bool {
        self.links.get(&link).is_some_and(|l| l.paused)
    }

    /// The bytes waiting on a remote link: queued and sent but not taken.
    #[must_use]
    pub fn waiting(&self, link: LinkId) -> u64 {
        self.links.get(&link).map_or(0, Link::held)
    }

    /// One input. It clears `fx` first.
    pub fn step(&mut self, input: Input<'_>, fx: &mut Effects) {
        fx.clear();
        match input {
            Input::Loaded { group, applied, slots, seqs } => self.loaded(group, applied, slots, seqs),
            Input::Unloaded { group } => self.unload(group, fx),
            Input::Sub { link, group, sub } => self.sub(link, group, &sub, fx),
            Input::End { link, sub } => {
                // The subscription is dropped from its group and nothing
                // more goes on it, its waiting messages with it. Off, it
                // stays and goes on getting batches.
                rule!("subscribe.27", {
                    self.drop_sub(link, sub);
                });
            }
            Input::Applied { group, batch, applied, checked } => self.applied(group, batch, applied, checked, fx),
            Input::Sent { link, bytes } => self.sent(link, bytes),
            Input::Down { link } => self.down(link),
            Input::LogFrom { link, sub, first, slots, seqs } => self.log_from(link, sub, first, slots, seqs, fx),
            Input::Past { link, sub, batch, applied } => self.past(link, sub, batch, applied, fx),
            Input::Paused { link } => {
                let l = self.links.entry(link).or_default();
                if !l.paused {
                    l.paused = true;
                    self.pauses += 1;
                }
            }
            Input::Go { link } => self.go(link, fx),
            Input::Credit { link, sub, bytes } => self.credit(link, sub, bytes),
            Input::Over { group, code, to } => {
                let of = |(at, s): (&(LinkId, u64), &Sub)| {
                    (s.group == group && !at.0.local && s.state != State::Ending).then_some(*at)
                };
                let subs: Vec<(LinkId, u64)> = self.subs.iter().filter_map(of).collect();
                for (link, sub) in subs {
                    self.over(link, sub, group, code, to);
                }
            }
            Input::SubOver { link, sub, group, code, to } => self.over(link, sub, group, code, to),
            Input::Gone { group } => {
                for (link, sub) in self.groups.remove(&group).map(|g| g.members).unwrap_or_default() {
                    self.drop_sub(link, sub);
                }
            }
        }
    }

    /// Remote subscription `sub` ends with `code`, one live under its
    /// number dropped. A link past its cap takes no `END` but its own.
    fn over(&mut self, link: LinkId, sub: u64, group: GroupNo, code: u8, to: Option<&str>) {
        if self.links.get(&link).is_some_and(|l| l.closing) {
            return;
        }
        self.drop_sub(link, sub);
        self.ending(link, sub, group);
        self.queue_end(link, sub, code, to, None);
    }

    /// Form 14: the link is framed again, and each subscription of it that
    /// skipped takes a fresh picture. Out of line, so the steps a batch
    /// takes are built as they were before pacing.
    #[inline(never)]
    fn go(&mut self, link: LinkId, fx: &mut Effects) {
        let Some(l) = self.links.get_mut(&link) else { return };
        if l.paused {
            l.paused = false;
            self.pauses -= 1;
        }
        let at = (link, 0)..=(link, u64::MAX);
        let skipped: Vec<u64> =
            self.subs.range(at).filter(|(_, s)| s.state == State::Skipped).map(|(&(_, s), _)| s).collect();
        for sub in skipped {
            self.need_picture(link, sub, fx);
        }
    }

    /// The fold is loaded: its last entry applied, the group's slots and
    /// each one's applied sequence. A slot whose sequence is past the last one flow saw had
    /// records applied that the ring never held, so its floor rises to it.
    fn loaded(&mut self, no: GroupNo, applied: u64, slots: &[u16], seqs: &[u64]) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        g.applied = g.applied.max((applied > 0).then_some(applied));
        g.owned.fill(false);
        g.slots.clear();
        for (&slot, &seq) in slots.iter().zip(seqs) {
            let at = ix(u32::from(slot));
            let (Some(owned), Some(seen)) = (g.owned.get_mut(at), g.seen.get_mut(at)) else { continue };
            if !core::mem::replace(owned, true) {
                g.slots.push(slot);
            }
            if core::mem::replace(seen, seq) < seq {
                g.unseen(slot, seq);
            }
        }
        g.slots.sort_unstable();
        g.loaded = true;
    }

    /// A `SUB`. Its checks, in order: a `SUB` naming another resource, a
    /// mode the link does not take (the local link takes log mode but not
    /// selector 4; a remote one, state mode or selector 4), or a cursor of
    /// another epoch ends `bad-cursor`; a group not loaded ends `retry`, since its slots
    /// are not known yet; a cursor slot not the group's, a partition not
    /// the group's (a partition's link or a one-time read), or a partition's
    /// cursor slot that is not the partition's, ends `bad-cursor`; a fold
    /// behind the cursor in some slot ends `retry`. Then it joins: see
    /// [`Links::join`].
    fn sub(&mut self, link: LinkId, no: GroupNo, s: &wire::flow::Sub<'_>, fx: &mut Effects) {
        // A link past its cap takes no new subscription; the `END
        // backpressure` waiting on a number it names still goes.
        if self.links.get(&link).is_some_and(|l| l.closing) {
            return;
        }
        // A number already live on the link names a new subscription: the
        // old one is dropped, with no `END`.
        self.drop_sub(link, s.sub);
        let Some(g) = self.groups.get(&no) else { return self.retry(link, s.sub, no, fx) };
        let log = s.mode == LOG;
        let reads = s.selector == LOG_READ;
        // A log reader over a link: its lens's partition, if it has one.
        let body = s.log.and_then(|b| b.read().ok());
        let lens = body.map(|b| b.rows).filter(|r| r.left() > 0);
        // Every slot its reader names: its place's, or, beside the root's end
        // at now too, what it has seen.
        let seen = match body.map(|b| b.end) {
            Some(Until::Place(At::Slots(p))) if lens.is_none() => Some(p),
            _ => None,
        };
        let named = || s.cursor.into_iter().chain(seen.into_iter().flatten());
        let key = if reads { lens } else { s.key };
        let key_slot = key.and_then(|k| k.slot(g.mask)).unwrap_or(0);
        // Its runs are its lens's partition's, as a partition's link gets
        // them. Off, every batch goes whole.
        let selector = match (reads, lens.is_some()) {
            (true, has) if rule!("log-reader.6", has, off = false) => PARTITION,
            (true, _) => WHOLE,
            _ => s.selector,
        };
        let bad = s.resource != g.opts.resource
            || (log && !reads) != link.local
            || !(s.mode == STATE || log)
            || named().map(|c| c.1).chain(s.at.map(|p| p.at)).any(|v| v.epoch() != EPOCH);
        if bad {
            return self.end_new(link, s.sub, no, BAD_CURSOR, None, fx);
        }
        let unloaded = !g.loaded || g.broken;
        // A server serves only from a fold it has loaded: a picture
        // (`subscribe.1`), and records in log mode (`subscribe.4`). Off, the
        // subscription is served all the same.
        let wait =
            if log { rule!("subscribe.4", unloaded, off = false) } else { rule!("subscribe.1", unloaded, off = false) };
        if wait {
            return self.retry(link, s.sub, no, fx);
        }
        // The group's slots are known once it is loaded. A partition's
        // cursor names the partition's slot alone.
        if named().any(|(slot, _)| !g.owns(slot))
            || (selector != WHOLE && !g.owns(key_slot))
            || (selector == PARTITION && s.cursor.into_iter().any(|(slot, _)| slot != key_slot))
        {
            return self.end_new(link, s.sub, no, BAD_CURSOR, None, fx);
        }
        let behind = named().any(|(slot, v)| v.seq() > g.seen(slot))
            || s.at.is_some_and(|p| p.at.seq() > g.applied.unwrap_or(0));
        // Only once the fold has reached the cursor in every slot, or its
        // entry: a picture (`subscribe.2`), and records, which go only up to
        // the fold (`subscribe.5`). Off, it is served from where the fold is.
        let wait =
            if log { rule!("subscribe.5", behind, off = false) } else { rule!("subscribe.2", behind, off = false) };
        if wait {
            return self.retry(link, s.sub, no, fx);
        }
        let of = key.map_or_else(Vec::new, |k| k.bytes().to_vec());
        // The partition, as its key's first step: a read or a reader's lens
        // may name a row at depth 2.
        let key = key.and_then(|k| part::first_step(k.bytes())).map_or_else(Vec::new, <[u8]>::to_vec);
        let sub = Sub {
            group: no,
            mode: s.mode,
            selector,
            key,
            of,
            key_slot,
            state: State::Live,
            last_time: None,
            next: 0,
            queue: VecDeque::new(),
            feed: None,
            pic: None,
            due: false,
            word: s.word,
            read: None,
        };
        self.subs.insert((link, s.sub), sub);
        if !link.local {
            self.links.entry(link).or_default();
        }
        if reads {
            return self.read_start(link, s.sub, no, s, fx);
        }
        self.join(link, no, s, fx);
    }

    /// Where a subscription that passed its checks joins. The cursor's
    /// sequences are set out by slot, a slot it leaves out at 0.
    ///
    /// - State mode: a one-time read, an empty cursor, or a cursor below
    ///   the ring's floor in the partition's slot, needs a picture
    ///   ([`Effect::NeedPicture`]), whose place and place in the ring are
    ///   taken now, the ring's end, so it gets every batch applied after
    ///   it, after its last part; else it joins at the ring's first batch
    ///   with a record past the cursor in that slot and gets every batch
    ///   from there. A whole resource's link joins at the entry after its
    ///   place `at`, or needs a picture when the ring starts past it.
    /// - Log mode: an empty cursor joins at the ring's end, from now; a
    ///   cursor at or above the last change the ring dropped in every slot
    ///   joins as above, since a dropped outcome or bare mark is nothing
    ///   missed; else it is fed the log below the ring
    ///   ([`Effect::NeedLog`], `log`).
    fn join(&mut self, link: LinkId, no: GroupNo, s: &wire::flow::Sub<'_>, fx: &mut Effects) {
        let (sub, at, cursor) = (s.sub, s.at, s.cursor);
        let Some(g) = self.groups.get(&no) else { return };
        let Some(s) = self.subs.get(&(link, sub)) else { return };
        let log = s.mode == LOG;
        // From now is from the entry after the last one applied.
        let now = (log && cursor.left() == 0).then(|| g.applied.map_or(0, |a| a.saturating_add(1)));
        if let Some(next) = at.map(|p| p.next()).or(now).filter(|&next| log || next >= g.log_to()) {
            return self.begin(link, sub, next, None, fx);
        }
        if s.selector == ONE_READ || cursor.left() == 0 {
            return self.need_picture(link, sub, fx);
        }
        // A partition's link reads its own slot alone: every other slot
        // stands past any batch.
        let own = (s.selector == PARTITION).then_some(s.key_slot);
        let rest = if own.is_some() { u64::MAX } else { 0 };
        by_slot(&mut self.cursor, g.opts.slots, rest, cursor.map(|(slot, v)| (slot, v.seq())));
        let kept = |slot| if log { g.lost(slot) } else { g.floor(slot) };
        let is_below = |slot: u16| self.cursor.get(ix(u32::from(slot))).is_some_and(|&c| c < kept(slot));
        let below = own.map_or_else(|| g.slots.iter().any(|&slot| is_below(slot)), is_below);
        if below && !log {
            return self.need_picture(link, sub, fx);
        }
        if below {
            return self.need_log(link, sub, no, cursor, false, fx);
        }
        let from = g.ring.first_past(g.ring.first(), &self.cursor);
        if let (Some(g), Some(s)) = (self.groups.get_mut(&no), self.subs.get(&(link, sub))) {
            g.join((link, sub), s.part());
        }
        self.catch_up(link, sub, no, from, fx);
    }

    /// A subscription begins at the entry at `index`: in the ring, or, a log
    /// reader below it, fed the log from there. `q` is a row's reader's
    /// place before it, in its slot.
    pub(crate) fn begin(&mut self, link: LinkId, sub: u64, index: u64, q: Option<u64>, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let Some(g) = self.groups.get_mut(&no) else { return };
        g.join((link, sub), s.part());
        let to = g.log_to();
        if index >= to {
            s.set(State::Live);
            let from = g.ring.at_index(index);
            return self.catch_up(link, sub, no, from, fx);
        }
        s.set(State::Log);
        let cursor = q.map(|q| (s.key_slot, q)).into_iter().collect();
        let from = index.max(1);
        s.feed = Some(log::Feed { to, next: None, started: true, cursor, from, earliest: false });
        fx.list.push(Effect::NeedLog { link, sub, group: no, to, ask: Ask::From(from) });
    }

    /// A subscription's picture is taken now: its place, and its place in
    /// its group's ring, the ring's end, so it gets every batch applied
    /// after it, after its last part. It is one of its group's members.
    pub(crate) fn need_picture(&mut self, link: LinkId, sub: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get_mut(&s.group) else { return };
        let pic = snap::Pic::new(snap::place_now(g, s.selector == WHOLE, s.key_slot));
        g.join((link, sub), s.part());
        // A picture says all the word would.
        (s.state, s.next, s.pic, s.word) = (State::Picture, g.ring.end(), Some(pic), false);
        fx.list.push(Effect::NeedPicture { link, sub, group: s.group });
    }

    /// Ends a subscription that cannot be served yet with `retry`, and the
    /// subscriber goes elsewhere with its cursor. Off, it is dropped with no
    /// `END`.
    pub(crate) fn retry(&mut self, link: LinkId, sub: u64, no: GroupNo, fx: &mut Effects) {
        self.drop_sub(link, sub);
        rule!("subscribe.7", {
            self.end_new(link, sub, no, RETRY, None, fx);
        });
    }

    /// Drops a subscription and what waits on it, with no `END`.
    pub(crate) fn drop_sub(&mut self, link: LinkId, sub: u64) {
        let Some(s) = self.subs.remove(&(link, sub)) else { return };
        self.readers -= u32::from(s.read.is_some());
        if let Some(g) = self.groups.get_mut(&s.group) {
            g.leave((link, sub), s.part().map(|p| p.0));
        }
        if let Some(l) = self.links.get_mut(&link) {
            let kept = s.pic.as_ref().map_or(0, snap::Pic::kept);
            l.queued = l.queued.saturating_sub(s.queue.iter().map(Item::cost).sum::<u64>() + kept);
            l.kept = l.kept.saturating_sub(kept);
            l.writing = l.writing.saturating_sub(s.pic.as_ref().map_or(0, snap::Pic::writing));
        }
    }

    /// The link is gone: its subscriptions and its queue with it.
    fn down(&mut self, link: LinkId) {
        let subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
        for sub in subs {
            self.drop_sub(link, sub);
        }
        self.unlink(link);
    }

    /// A link's entry goes, and its pause with it. Out of line, so a
    /// frame is built as it was before pacing.
    #[inline(never)]
    pub(crate) fn unlink(&mut self, link: LinkId) {
        if self.links.remove(&link).is_some_and(|l| l.paused) {
            self.pauses -= 1;
        }
    }
}

/// Sets a cursor's sequences out by slot in `out`, each slot it leaves out
/// at `rest`.
pub(crate) fn by_slot(out: &mut Vec<u64>, slots: u32, rest: u64, cursor: impl Iterator<Item = (u16, u64)>) {
    out.clear();
    out.resize(ix(slots), rest);
    for (slot, seq) in cursor {
        out.get_mut(ix(u32::from(slot))).into_iter().for_each(|c| *c = seq);
    }
}

#[cfg(test)]
mod tests {
    use super::{Effects, Input, LinkId, Links};

    /// The count of paused links that lets a batch's steps skip the
    /// lookup stays the links that are: a second form 13 counts once, a
    /// form 14 for a link not paused takes nothing, and a link that goes
    /// while paused, down or cut (both through `unlink`), takes its pause
    /// with it.
    #[test]
    fn the_paused_links_are_counted() {
        let (a, b) = (LinkId { no: 1, local: false }, LinkId { no: 2, local: false });
        let mut l = Links::default();
        let mut fx = Effects::new();
        let count = |l: &Links| u32::try_from(l.links.values().filter(|k| k.paused).count()).unwrap();
        for (input, now) in [
            (Input::Paused { link: a }, 1),
            (Input::Paused { link: a }, 1),
            (Input::Go { link: b }, 1),
            (Input::Paused { link: b }, 2),
            (Input::Go { link: a }, 1),
            (Input::Go { link: a }, 1),
            (Input::Down { link: b }, 0),
            (Input::Paused { link: a }, 1),
        ] {
            l.step(input, &mut fx);
            assert_eq!((l.pauses, count(&l)), (now, now));
        }
        l.unlink(a);
        assert_eq!(l.pauses, 0, "a link cut while paused");
    }
}
