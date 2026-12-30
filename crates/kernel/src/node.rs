//! Node: a server's kernel state above its groups (server/DESIGN.md 2.5).
//!
//! [`Node::step`] is the one way in. It puts the input on the tape whole
//! first (`input-recorder.1`), then runs Node's code, then folds the
//! step's effects into the tape's digest (spec/RECORDER.md 2.1).
//!
//! Node's code: the links and the frames (`link.rs`); the routing of asks
//! and the answers out (`route.rs`); the relays (`relay.rs`); the line's
//! calls (`line.rs`); `flow`, the live link's server half (`live.rs`); the
//! groups' Raft (`consensus/`); and here, the Raft facts into groups, the
//! seal at each step's end and the wake.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::Member;
use wire::num::{ix, len64};
use wire::slot::{SLOTS, SPLIT};
use wire::tape::{Event, Group as TapeGroup, Hand};

use crate::chunks::Chunks;
use crate::consensus::{Back, Dials, Drive, Restore, Row, Said};
use crate::effect::Effects;
use crate::fresh::Point;
use crate::group::Group;
use crate::index::Key;
use crate::input::{Entry, GroupOpts, Input};
use crate::line::LineCall;
use crate::link::{self, Asks, Links};
use crate::live::{Feed, FlowFault, Hold, Out, WALK_BYTES, WALK_PLACES};
use crate::relay::Relays;
use crate::sessions::Sessions;
use crate::tape::Tape;
use crate::time::Readings;

/// How a process lays its groups on kernel threads (spec/SHELL.md 2.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Threads {
    /// Every group on this one Node.
    One,
    /// This Node is one kernel thread of a process that runs a thread a
    /// group: `thread`, its number in the life, 0 the front's, which holds
    /// no group. It opens a group only by form 10 of tape kind 23, and its
    /// resource then holds that one group alone.
    Group {
        /// The thread's number in the life.
        thread: u64,
    },
}

/// What Node is, given once when it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeOpts<'a> {
    /// The project's name, which a peer's `HELLO` must name.
    pub project: &'a str,
    /// This server's member id.
    pub member: [u8; 16],
    /// This server's disk id, its dir's incarnation (SHAPES 6.2 field 6).
    pub disk: [u8; 16],
    /// 16 bytes for this life's `HELLO` nonces: under a world the life's
    /// seed, in 1b bytes the shell reads from a random source once a life.
    pub seed: [u8; 16],
    /// The life's key for its key indexes (DESIGN 7.2), each group's by its
    /// [`Key::group`]: a server's random source gives it once a life, apart
    /// from `seed`, which a peer may learn; the world and tests give [`Key::FIXED`].
    pub index_key: Key,
    /// The machines `hosts` names, this server's member id among them, in
    /// order: each its member id, its address, and its peer id, 0 when the
    /// caller does not know it, so its first `HELLO` makes it (spec/HEAL.md
    /// 2.1, "The table's rows"). Those with a peer id are the first rows
    /// of the table of machines, so a server's number is its place here,
    /// the number a `moved` and a `Dropped` target name. Their peer ids are
    /// every copy's voters until a members record names them (G5).
    pub members: &'a [Member<'a>],
    /// The disk id each of `members` runs on, in its order, where the
    /// caller knows it: the world makes every dir, and `io` keeps each
    /// one a `HELLO` gave (HEAL 2.1). A member with none, or past the
    /// list, gives its own in its first `HELLO`.
    pub disks: &'a [Option<[u8; 16]>],
    /// `flow`'s dials (server/DESIGN.md 2.11): the world gives
    /// `flow::Dials::default()`; a test gives smaller caps.
    pub dials: flow::Dials,
    /// How long a fresh point may wait for its read indexes, in
    /// milliseconds of the steady clock (server/DESIGN.md 2.13): the world
    /// gives 20, two election timeouts.
    pub fresh_ms: u64,
    /// How long a lease in `#sessions` lasts past its writer time, and how
    /// long a new leader of a `#sessions` group waits before its first
    /// lapse, in milliseconds (server/DESIGN.md 2.12): the world gives
    /// 1,500, its clients' span, and 10, its Raft's election timeout.
    pub session_ms: u64,
    pub election_ms: u64,
    /// Node's own Raft copies and their dials (spec/SHELL.md 2.6).
    pub consensus: Dials,
    /// Whether this Node holds every group or is one thread's.
    pub threads: Threads,
    /// The resource id files the dir held at boot (spec/HEAL.md 2.3,
    /// "Wired in Node and `io`"): a name whose id is held opens at once,
    /// and on the front and the one Node a check of one not open is
    /// answered `retry`, not `wrong-cluster` (2.13, "An open that comes too
    /// early"). A home group copy that does not found reads its gate here.
    pub ids: &'a [crate::found::Known<'a>],
    /// Whether the settings name one box (`found::one_box`): only then may
    /// an opener found through the store.
    pub one_box: bool,
}

/// One input to Node, through [`Node::step`]. Each is one tape event (SHAPES 10.4).
#[derive(Debug, PartialEq, Eq)]
pub enum NodeIn<'a> {
    /// Tape 9: a link up, with the peer's `HELLO` body.
    LinkUp {
        /// The link's number. A life never numbers two links alike.
        link: u32,
        /// The peer's `HELLO` body, as it came.
        hello: &'a [u8],
    },
    /// Tape 10: a link down.
    LinkDown {
        /// The link's number.
        link: u32,
    },
    /// Tape 1: a frame received, whole: one frame by its length field.
    Frame {
        /// The link's number.
        link: u32,
        /// The frame's bytes.
        bytes: &'a [u8],
    },
    /// Tape 20: bytes a link sent.
    Sent {
        /// The link's number.
        link: u32,
        /// How many bytes the network took.
        count: u64,
    },
    /// Tape 3: a tick, both clocks; in 1a both are world time.
    Tick {
        /// The steady clock, in nanoseconds.
        steady_ns: u64,
        /// The wall clock, in milliseconds since 1970.
        wall_ms: u64,
    },
    /// Tape 4: the durable mark (spec/SHELL.md 2.6): the
    /// last chain number of the rows Node handed out that a flush covers.
    Durable {
        /// The chain number.
        chain: u64,
    },
    /// Tape 26: the disk's free space as `io` read it, posted to this thread (spec/HEAL.md 2.11), with the
    /// bytes of this thread's rows written since its last post, the reserve's size, the count of the disk's
    /// threads that hold groups, and the disk's snapshot room.
    Free { free: u64, written: u64, reserve: u64, threads: u32, room: u64 },
    /// Tape 5: the store's answer to open `resource`'s ask of `form`
    /// (`opens::WRITE`, `CREATE` or `KEEP`), naming the id written,
    /// stored or kept (spec/HEAL.md 2.3).
    Store { resource: u64, form: u8, id: [u8; 16] },
    /// Tape 21, form 4: a read-back's answer (spec/SHELL.md 2.6): a group's entries from `first` on, each with
    /// its bytes and its row's chain number; of the first, only its term is
    /// kept.
    Back {
        /// The group.
        group: TapeGroup,
        /// The first entry's index.
        first: u64,
        /// The entries, at least one, their indexes rising by one.
        entries: &'a [Entry<'a>],
        /// Each entry's row, by its chain number, strictly rising.
        chains: &'a [u64],
    },
    /// Tape 6: one piece of a reopen's restore (spec/SHELL.md 2.6): every row of the journal from chain number
    /// `first` to `last`, as the journal holds them; `end` on the
    /// restore's last piece.
    Boot {
        /// The piece's first chain number.
        first: u64,
        /// Its last; never below `first`.
        last: u64,
        /// Whether it is the restore's last piece.
        end: bool,
        /// Each row from `first` to `last`, in chain order.
        rows: &'a [Row],
    },
    /// Tape 8, 11 to 15, 19 and 22: a call over the line.
    Line(LineCall<'a>),
    /// Tape 23: a hand-off, under `Threads::Group` alone (spec/SHELL.md
    /// 2.15).
    Hand(Hand<'a>),
    /// Tape 24: the front thread's record of a line call, which it steps
    /// as its record and nothing more: the call, its input in the tape's
    /// shape, and for a take the threads it gathered from (a rising list).
    Called {
        /// The call, 1 to 9.
        call: u8,
        /// Its input.
        input: &'a [u8],
        /// For a take, its threads.
        threads: &'a [u8],
    },
    /// Tape 25: a frame of which this thread takes only the messages at
    /// the places `list` names (a rising list), under `Threads::Group`. The
    /// tape keeps those messages alone. One that does not read is stepped
    /// and recorded as [`NodeIn::Frame`]: none of it is taken.
    Part {
        /// The link's number.
        link: u32,
        /// The places, as the tape writes them.
        list: &'a [u8],
        /// The frame, whole.
        bytes: &'a [u8],
    },
    /// Tape 25 as a tape holds it, for a replay: the messages taken, with
    /// the same effects as the [`NodeIn::Part`] that wrote it.
    Taken {
        /// The link's number.
        link: u32,
        /// The places the messages had, as the tape writes them.
        list: &'a [u8],
        /// How many messages the frame held.
        of: u64,
        /// The frame's header, then the messages taken.
        part: &'a [u8],
    },
    /// Tape 21: a read of a group's log for a local reader below the ring,
    /// from outside the kernel (server/DESIGN.md 2.11).
    Log {
        /// The reader's local link.
        link: u32,
        /// The reader's sub number.
        sub: u64,
        /// What the log gave.
        read: LogRead<'a>,
    },
}

/// What a group's log gives a reader below the ring (SHAPES 10.4's kind
/// 21): where the log starts, or one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogRead<'a> {
    /// Where the log starts (`LogFrom`): its first kept index, and each
    /// slot's last change below it, as `(slot, sequence)`, the slots
    /// rising and each below 4,096; none when the log was never cut.
    From {
        /// The log's first kept index.
        first: u64,
        /// The cut's places.
        cut: &'a [(u16, u64)],
    },
    /// One committed entry (`Past`): its index, its bytes (empty for
    /// Raft's own entry at a new term) and its batch's chain number in the
    /// journal, any number when it holds none.
    Past {
        /// The entry's index.
        index: u64,
        /// Its bytes.
        batch: &'a [u8],
        /// Its batch's chain number.
        chain: u64,
    },
}

/// What a copy said, as Node's door takes it: the drive's word of a
/// group (spec/SHELL.md 5.1). An entry whose bytes are not empty holds a
/// batch; an empty one is Raft's own entry at a new term.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fact<'a> {
    /// Entries appended to this copy's log, up to this index and term.
    Appended {
        /// The last index appended.
        index: u64,
        /// Its term.
        term: u64,
    },
    /// The commit index moved.
    Committed {
        /// The new commit index.
        index: u64,
    },
    /// The next committed entry, to apply.
    Apply {
        /// The entry.
        entry: Entry<'a>,
    },
    /// This copy leads in `term`, with the log past the applied index.
    Gained {
        /// The term.
        term: u64,
        /// The tail.
        tail: &'a [Entry<'a>],
    },
    /// This copy no longer leads.
    Lost,
    /// Raft dropped the batch just sealed; the tail that remains.
    Dropped {
        /// The server a leader transfer goes to, if Raft names one.
        target: Option<u32>,
        /// The tail.
        tail: &'a [Entry<'a>],
    },
    /// The log from index `from` on is cut.
    Cut {
        /// The first index cut.
        from: u64,
    },
    /// The leader this copy's Raft now knows (SHAPES 10.4's fact code 8),
    /// given whenever it or Raft's term changes. It stays in Node: no
    /// group's door takes it (server/DESIGN.md 2.5, "The leader known").
    Leader {
        /// The leader, by its server number; `None` for none.
        leader: Option<u32>,
    },
    /// A read index Raft gave this copy for a fresh point (SHAPES 10.4's
    /// fact code 9; server/DESIGN.md 2.13). It stays in Node, as the leader
    /// known does.
    Read {
        /// The read index.
        index: u64,
        /// The fresh point it answers.
        point: u64,
    },
}

/// What a step hands out, in buffers the caller owns and Node clears.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NodeOut {
    /// Whole frames to send, by link.
    pub frames: Vec<(u32, Vec<u8>)>,
    /// Links to close, each with its code (SHAPES 11.7).
    pub closed: Vec<(u32, u8)>,
    /// Batches to propose to a group's Raft: its resource id, its number
    /// and the batch.
    pub proposals: Vec<([u8; 16], u16, Vec<u8>)>,
    /// Read indexes to ask of a group's Raft, for a fresh point: its
    /// resource id, its number and the point (server/DESIGN.md 2.13).
    pub reads: Vec<([u8; 16], u16, u64)>,
    /// For a line call, the bytes it filled in its buffer.
    pub line: u64,
    /// Whether the main thread is given a turn.
    pub wake: bool,
    /// The rows for the journal, in chain number order
    /// (spec/SHELL.md 2.6).
    pub rows: Vec<Row>,
    /// Whether a row of this step needs a flush.
    pub flush: bool,
    /// The read-backs asked of the journal.
    pub backs: Vec<Back>,
    /// The restores asked of the journal, one a reopen of
    /// a resource whose copies handed out a row in this life
    /// (spec/SHELL.md 2.6).
    pub restores: Vec<Restore>,
    /// The groups whose folders the journal looks at for this step's fresh
    /// reads (spec/DISK.md 2.5); any at all are answered by one `Durable`
    /// of the thread's last mark again, once each look passed.
    pub looks: Vec<wire::tape::Group>,
    /// The store asks (spec/HEAL.md 2.3), each answered by a `Store`.
    pub stores: Vec<crate::opens::StoreAsk>,
    /// Under `Threads::Group`, each hand-off this step made: where it goes
    /// and its kind 23 body, its form first (spec/SHELL.md 2.15). Under
    /// `Threads::One` none.
    pub hands: Vec<(HandTo, Vec<u8>)>,
    /// Under `Threads::Group`, at form 12, every item gathered, in this
    /// thread's own pick 16 order, and each kind 7 and 8 entry's start in
    /// them: the thread's part for the hub's merge.
    pub items: Vec<u8>,
    pub cuts: Vec<u64>,
}

/// Where a hand-off goes (spec/SHELL.md 2.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandTo {
    /// Group `group` of resource `resource`'s thread (forms 1, 5, 6, 8).
    Group {
        /// The resource's number.
        resource: u64,
        /// The group.
        group: u16,
    },
    /// Every thread but the other group of resource `resource`'s, `group`
    /// being the sender's (forms 2 and 7). Where threads are shared, that
    /// group's thread too, since it may hold another resource's group: every
    /// thread but the sender (spec/SHELL.md 2.15).
    Others {
        /// The resource's number.
        resource: u64,
        /// The sender's group.
        group: u16,
    },
    /// `io` itself (form 3, a thread's acknowledgement of form 2; form 9,
    /// a thread's answer to it).
    Io,
}

impl NodeOut {
    /// Empties every buffer and keeps its room.
    pub fn clear(&mut self) {
        self.frames.clear();
        self.closed.clear();
        self.proposals.clear();
        self.reads.clear();
        self.line = 0;
        self.wake = false;
        self.rows.clear();
        self.flush = false;
        self.backs.clear();
        self.restores.clear();
        self.looks.clear();
        self.stores.clear();
        self.hands.clear();
        self.items.clear();
        self.cuts.clear();
    }
}

/// Bit 31 of a link's number inside Node: a local link, the line's, whose
/// answers go up as kind 9 items, not on a socket (server/DESIGN.md 2.10).
/// A socket's link is numbered below it.
pub(crate) const LOCAL: u32 = 1 << 31;

/// What a reader of Node's drive says if it found none: Node always has
/// one, out of it only while a step's end steps what the copies said.
pub(crate) const IN: &str = "kernel: Node's drive is out only inside a step's end";

/// What a reader of a resource's group says if this Node does not hold
/// it: under `Threads::One` it holds both, and under `Threads::Group` the
/// hub hands a thread only its own group's work (spec/SHELL.md 2.15).
pub(crate) const HELD: &str = "kernel: a group this Node holds";

/// One group of an open resource, and what Node keeps beside it.
#[derive(Debug)]
pub(crate) struct Held {
    /// The group.
    pub(crate) g: Group,
    /// The term this copy leads in, from `Gained` to `Lost`.
    pub(crate) term: Option<u64>,
    /// Whether a sealed batch waits for its `Appended`.
    pub(crate) waits: bool,
    /// Raft dropped a batch: when the wait of what it put back ends, in
    /// steady milliseconds ([`Held::again`]).
    pub(crate) dropped: Option<u64>,
    /// The last commit index Raft gave.
    pub(crate) commit: Option<u64>,
    /// Whether the group's window owes the next take a notice or a
    /// read-again item, as the last apply left it.
    pub(crate) owes: bool,
    /// The server known to lead the group, by its number.
    pub(crate) leader: Option<u32>,
    /// Who leads next, as said since the gain, by a `Dropped`'s target or
    /// a leader fact: the leader known once this copy loses.
    pub(crate) target: Option<u32>,
    /// The index the life's first `Committed` named: once it is applied,
    /// `flow` is told the group is loaded.
    pub(crate) loads: Option<u64>,
    /// Whether `flow` was told so.
    pub(crate) loaded: bool,
    /// Under `Threads::Group`: the last term a leader-known word named,
    /// and the term and leader last handed to the other group's thread
    /// as form 1.
    pub(crate) heard: u64,
    pub(crate) told: Option<(u64, Option<u32>)>,
}

/// One open resource: its id, its name, its two groups over one `Chunks`,
/// and whether its kind 10 item was queued.
#[derive(Debug)]
pub(crate) struct Resource {
    pub(crate) id: [u8; 16],
    pub(crate) name: String,
    pub(crate) chunks: Chunks,
    pub(crate) groups: [Option<Held>; 2],
    pub(crate) opened: bool,
    /// Under `Threads::Group`, what this thread knows of the other group,
    /// by its hand-offs.
    pub(crate) other: Other,
    /// Its founding, on the home group's Node; the home tables its system
    /// records fill (spec/HEAL.md 2.3).
    pub(crate) founds: crate::opens::Founds,
    pub(crate) homes: Option<alloc::boxed::Box<crate::opens::Homes>>,
    /// Ready at a wake: its kind 10 stays owed to the next take, though a
    /// commit comes before its apply in between (`main-wake.1`).
    pub(crate) woke: bool,
    /// Set while another server start holds the table (`lost.rs`).
    pub(crate) lost: Option<crate::lost::Lost>,
}

/// The other group of a resource, as its thread's hand-offs tell it
/// (spec/SHELL.md 2.15's forms).
#[derive(Debug, Default)]
pub(crate) struct Other {
    /// Form 1: its term and the leader it knows.
    pub(crate) leader: Option<(u64, Option<u32>)>,
    /// Form 5, on the home thread: group 1's leader and row count, once it
    /// is held and applied.
    pub(crate) half: Option<(Option<u32>, u64)>,
    /// On group 1's thread: whether it handed form 5.
    pub(crate) halved: bool,
}

impl Resource {
    /// Whether every group this Node holds is held and applied and the
    /// kind 10 item is not queued yet (`open.2`'s Rust half). Under
    /// `Threads::Group` only the home thread gives kind 10, once group 1's
    /// half has come too (form 5).
    pub(crate) fn ready(&self) -> bool {
        let applied = self.groups.iter().flatten().all(|h| h.commit.is_some_and(|c| h.g.applied() >= c));
        let both = match &self.groups {
            [Some(_), Some(_)] => true,
            [Some(_), None] => self.other.half.is_some(),
            _ => false,
        };
        !self.opened && (self.woke || (applied && both && self.founds == crate::opens::Founds::No))
    }

    /// Whether a change a group here applied waits for a gather.
    pub(crate) fn ungathered(&self) -> bool {
        self.groups.iter().flatten().any(|h| h.owes)
    }

    /// Whether this Node holds group `group`.
    pub(crate) fn holds(&self, group: u16) -> bool {
        self.groups.get(ix(u32::from(group))).is_some_and(Option::is_some)
    }
}

/// A leadership event, waiting for the next take's kind 3 item.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lead {
    pub(crate) resource: u64,
    pub(crate) group: u16,
    pub(crate) gained: bool,
    pub(crate) term: u64,
}

/// A server's kernel state above its groups.
#[derive(Debug)]
pub struct Node {
    pub(crate) project: String,
    pub(crate) member: [u8; 16],
    pub(crate) disk: [u8; 16],
    pub(crate) seed: [u8; 16],
    /// `NodeOpts.index_key`.
    pub(crate) index_key: Key,
    pub(crate) links: Links,
    /// The table of machines (spec/HEAL.md 2.1; `machines.rs`), and what
    /// its inputs gave in the step.
    pub(crate) machines: crate::members::Machines,
    pub(crate) mfx: crate::members::Fx,
    /// Each led group's heal (`grow.rs`).
    pub(crate) grow: crate::grow::Grow,
    /// The server numbers of the hosts with a row, in rising peer id: a
    /// group's members in a resource check's answer (SHAPES 7.5 field 12;
    /// HEAL 2.1).
    pub(crate) by_peer: Vec<u32>,
    /// This server's number.
    pub(crate) me: u32,
    /// The last tick's steady clock, in milliseconds; 0 before the first.
    pub(crate) now: u64,
    /// Whether a `Tick` has come in this life.
    pub(crate) ticked: bool,
    /// The last tick's wall clock, in milliseconds since 1970.
    pub(crate) wall: u64,
    /// The open resources, by number.
    pub(crate) resources: BTreeMap<u64, Resource>,
    /// Their numbers by id, and by name.
    pub(crate) ids: BTreeMap<[u8; 16], u64>,
    pub(crate) names: BTreeMap<String, u64>,
    /// The ids the dir held, and the opens that wait for one (`opens.rs`).
    pub(crate) opens: crate::opens::Opens,
    /// The next resource number: from 1, never used twice in a life.
    pub(crate) next: u64,
    /// One step's effects, reused.
    pub(crate) fx: Effects,
    /// The relays: the copies forwarded and waiting for their answer.
    pub(crate) relays: Relays,
    /// This step's messages, by link: a frame begun for each.
    pub(crate) sending: BTreeMap<u32, Vec<u8>>,
    /// Leadership events since the last gathering.
    pub(crate) leads: Vec<Lead>,
    /// The items gathered at a take, how many of their bytes went, and
    /// where each entry of a gathered kind 7 or kind 8 item starts, so a
    /// take whose first item is one of them and does not fit can give it
    /// in parts (spec/SHELL.md 2.8). Kept with its room.
    pub(crate) list: crate::hub::List,
    /// The numbers of the open resources the step touched: only these can
    /// owe a seal or a hand-off at its end. Of those touched since the last
    /// gather: only these can owe the main thread an item. Of those the
    /// last gather took, until form 25. Each rises and holds a number once,
    /// and keeps its room, so a resource left alone costs nothing.
    pub(crate) touched: Vec<u64>,
    pub(crate) owing: Vec<u64>,
    pub(crate) closed: Vec<u64>,
    /// Whether the next step's end seals nothing, as the loop asked
    /// ([`Node::hold`]); its touched groups stay for the step after it.
    hold: bool,
    /// The wakes: each an end and the resource whose group holds it, the
    /// least first. A seal of a group this copy leads that owes one (an end
    /// went below its others, its heap was built, or its wake passed)
    /// pushes its earliest end, and each step's end, before its seals,
    /// notes touched each resource whose wake is below its writer time, so
    /// a group that takes no write still seals, and its rows expire, once
    /// an end passes (spec/SURFACE.md 5.13, "A quiet group"). A wake whose
    /// end moved costs one empty seal. Past `wakes_room` pairs, the heap
    /// keeps each resource's least alone.
    pub(crate) wakes: BinaryHeap<core::cmp::Reverse<(u64, u64)>>,
    pub(crate) wakes_room: u64,
    /// Whether the main thread has taken since the last wake.
    pub(crate) taken: bool,
    /// Room for one message, and for a check's answer.
    pub(crate) msg: Vec<u8>,
    pub(crate) check: Vec<u8>,
    /// The room the strict reads keep a wide object's keys in.
    pub(crate) keys: wire::Keys,
    /// The live link's server half, and its effects, reused.
    pub(crate) flow: flow::Links,
    pub(crate) ffx: flow::Effects,
    /// The feeds of the log, by local link and sub number.
    pub(crate) feeds: BTreeMap<(u32, u64), Feed>,
    /// The faults `flow` gave.
    pub(crate) faults: Vec<FlowFault>,
    /// The pictures walked across steps, by link and sub number; the
    /// places this step's walks have visited and the bytes of rows they
    /// wrote, against the bound; and the picture walked last, after which
    /// a step's end starts (client/DESIGN.md 2.10, "A picture across
    /// steps").
    pub(crate) holds: BTreeMap<(flow::LinkId, u64), Hold>,
    pub(crate) walked: (u32, u64),
    pub(crate) walk_after: Option<(flow::LinkId, u64)>,
    /// The items of kinds 1 and 11 waiting for a take, in the order made.
    pub(crate) local: Vec<u8>,
    /// The kind 9 items waiting for a take, the answers to own asks, in the
    /// order made.
    pub(crate) answered: Vec<u8>,
    /// The kind 9 items in `answered` that answer a run's handed-in
    /// write: its resource, and where it starts and ends there, in order.
    pub(crate) hand_marks: Vec<(u64, u64, u64)>,
    /// Each call judged at a group this copy leads and not yet handed up
    /// nor answered: its resource and its whole `ASK` message, by its link
    /// and ask number.
    pub(crate) ups: BTreeMap<(u32, u64), (u64, Vec<u8>)>,
    /// The calls a take handed out of their groups that wait to go up as
    /// kind 2, each its resource, its link, its ask number and its
    /// message, in the order taken: they go once their resource's kind 10
    /// has gone, and an answer that leaves first takes one out.
    pub(crate) going: Vec<(u64, u32, u64, Vec<u8>)>,
    /// Each root call taken and not yet answered: its resource, and
    /// whether its answer owes field 12, by its link and ask number. No
    /// group holds it; its end comes as a hand-in of group "none".
    pub(crate) roots: BTreeMap<(u32, u64), (u64, bool)>,
    /// N18's off form alone: batches to copy at the take, by their place.
    pub(crate) later: Vec<(u64, flow::RingAt)>,
    /// What each link was handed, and where `flow`'s bytes lie in it.
    pub(crate) outs: BTreeMap<u32, Out>,
    /// The open fresh points, by number; the next number, from 1; the
    /// points ended and not yet gathered by a take, in the order they
    /// ended, each its resource's number, its own and whether it was
    /// reached; and how long a point may wait.
    pub(crate) points: BTreeMap<u64, Point>,
    pub(crate) point_next: u64,
    pub(crate) ended: Vec<(u64, u64, bool)>,
    pub(crate) fresh_ms: u64,
    /// Node's own Raft: a copy a group. It is out of Node only while a
    /// step's end steps what the copies said ([`Node::settle`],
    /// [`Node::seal_full`]), so every other reader finds it ([`IN`]).
    pub(crate) drive: Option<Drive>,
    /// Each member's last clock reading.
    pub(crate) readings: Readings,
    /// `#sessions`' leader half: the lease tables, the lapse writer and
    /// the sessions lapsed.
    pub(crate) sessions: Sessions,
    /// The thread's free space (spec/HEAL.md 2.11; `space.rs`).
    pub(crate) gauge: crate::space::Gauge,
    /// Under `Threads::Group`, this thread's number; none under `One`.
    pub(crate) thread: Option<u64>,
    /// The hand-offs made since the step began, for `NodeOut::hands`.
    pub(crate) handing: Vec<(HandTo, Vec<u8>)>,
    /// Under `Threads::Group`: each fresh point's halves, by its number,
    /// with its resource's number, so a close drops them (on the home
    /// thread); the lapse's two phases (`crate::handoff`).
    pub(crate) halves: BTreeMap<u64, (u64, [Option<bool>; 2])>,
    /// On group 1's thread: the points whose half was reached and not yet
    /// handed home, each with its resource's number.
    pub(crate) reached: Vec<(u64, u64)>,
    pub(crate) lapse: crate::handoff::Lapse,
}

impl Node {
    /// A new Node, with no link up and no resource open.
    ///
    /// # Panics
    /// When `o.members` does not hold this server's member id, or holds a
    /// member id or a peer id twice.
    #[must_use]
    pub fn new(o: &NodeOpts<'_>) -> Node {
        assert!(
            o.members.iter().any(|m| m.id == o.member),
            "kernel: NodeOpts.members holds this server's member id (server/DESIGN.md 2.5)"
        );
        for (k, s) in o.members.iter().enumerate() {
            for t in o.members.iter().skip(k + 1) {
                assert!(t.id != s.id, "kernel: two servers of the cluster share a member id");
                assert!(s.peer == 0 || t.peer != s.peer, "kernel: two servers of the cluster share peer id {}", s.peer);
            }
        }
        let count = u32::try_from(o.members.len()).expect("kernel: a cluster of fewer than 2^32 servers");
        let machines = crate::machines::table(o);
        let me = machines.me();
        let mut links = Links::default();
        let dials = o.consensus;
        links.know(machines.get(me).expect(IN).peer);
        let drive = Some(Drive::new(dials, &machines, o.seed, matches!(o.threads, Threads::Group { .. })));
        let mut node = Node {
            project: String::from(o.project),
            member: o.member,
            disk: o.disk,
            seed: o.seed,
            index_key: o.index_key,
            links,
            machines,
            mfx: crate::members::Fx::new(),
            grow: crate::grow::Grow::new(&o.consensus),
            by_peer: Vec::new(),
            me,
            now: 0,
            ticked: false,
            wall: 0,
            resources: BTreeMap::new(),
            ids: BTreeMap::new(),
            names: BTreeMap::new(),
            opens: crate::opens::Opens::new(
                o.ids,
                o.one_box,
                !matches!(o.threads, Threads::Group { thread } if thread != 0),
            ),
            next: 1,
            fx: Effects::new(),
            relays: Relays::default(),
            sending: BTreeMap::new(),
            leads: Vec::new(),
            list: crate::hub::List::default(),
            touched: Vec::new(),
            owing: Vec::new(),
            closed: Vec::new(),
            hold: false,
            wakes: BinaryHeap::new(),
            wakes_room: WAKES_ROOM,
            taken: true,
            msg: Vec::new(),
            check: Vec::new(),
            keys: wire::Keys::new(),
            flow: flow::Links::new(o.dials),
            ffx: flow::Effects::new(),
            feeds: BTreeMap::new(),
            faults: Vec::new(),
            holds: BTreeMap::new(),
            walked: (0, 0),
            walk_after: None,
            local: Vec::new(),
            answered: Vec::new(),
            hand_marks: Vec::new(),
            ups: BTreeMap::new(),
            going: Vec::new(),
            roots: BTreeMap::new(),
            later: Vec::new(),
            outs: BTreeMap::new(),
            points: BTreeMap::new(),
            point_next: 1,
            ended: Vec::new(),
            fresh_ms: o.fresh_ms,
            drive,
            readings: Readings::new(count),
            sessions: Sessions::new(&o.seed, o.session_ms, o.election_ms),
            gauge: crate::space::Gauge::default(),
            thread: match o.threads {
                Threads::One => None,
                Threads::Group { thread } => Some(thread),
            },
            handing: Vec::new(),
            halves: BTreeMap::new(),
            reached: Vec::new(),
            lapse: crate::handoff::Lapse::default(),
        };
        node.machines_known();
        node
    }

    /// Steps on a frame from `link` with the parts the link thread read it
    /// into (`links.8`; spec/SHELL.md 2.2): as [`Node::step`] on
    /// `NodeIn::Frame`, but Node walks the parts lent for the step and
    /// reads no frame itself. The tape holds the frame, as for any frame;
    /// a replay reads its parts again with the same function. Parts that
    /// hold no message, which a link thread gives for a frame it did not
    /// read, leave the frame to Node's own read. `parts` comes back as it
    /// went in.
    ///
    /// # Panics
    /// As [`Node::step`] on `NodeIn::Frame`.
    pub fn step_frame(
        &mut self,
        link: u32,
        bytes: &[u8],
        parts: &mut wire::parts::Parts,
        tape: &mut Tape,
        out: &mut NodeOut,
    ) {
        self.links.lend_parts(parts);
        self.step(NodeIn::Frame { link, bytes }, tape, out);
        self.links.give_parts_back(parts);
    }

    /// Steps on a frame from `link` of which this thread takes the
    /// messages at the places `list` names (tape kind 25; spec/SHELL.md
    /// 2.15), with the parts the link thread read it into: as
    /// [`Node::step`] on `NodeIn::Part`, but Node walks the parts lent for
    /// the step and reads no frame itself, as [`Node::step_frame`] does for
    /// a whole frame. The tape holds the messages taken and the list, as for
    /// any kind 25; a replay reads their parts again with the same function.
    /// Parts that hold no message leave the frame to Node's own read.
    /// `parts` comes back as it went in.
    ///
    /// # Panics
    /// As [`Node::step`] on `NodeIn::Part`.
    pub fn step_part(
        &mut self,
        link: u32,
        list: &[u8],
        bytes: &[u8],
        parts: &mut wire::parts::Parts,
        tape: &mut Tape,
        out: &mut NodeOut,
    ) {
        self.links.lend_parts(parts);
        self.step(NodeIn::Part { link, list, bytes }, tape, out);
        self.links.give_parts_back(parts);
    }

    /// The loop holds the next step's seal (spec/SHELL.md 2.2): that
    /// step's end seals nothing, and the step after it seals what both
    /// touched. It goes on the tape first (kind 27), so a replay seals
    /// where the life did. The loop holds only with the next input in
    /// hand, so a held seal never waits for one that has not come.
    pub fn hold(&mut self, tape: &mut Tape) {
        tape.put(&Event::Held);
        self.hold = true;
    }

    /// Steps on one input: records it, runs it, folds its effects.
    ///
    /// # Panics
    /// On a `Frame` or a `Part` whose bytes are not one frame by their length, or
    /// whose link has bit 31 set (that bit marks kind 1's pointer form on
    /// the tape), a call 3 whose message is not one `SUB` or `END` by its
    /// length, or a log's cut whose slots do not rise below 4,096, before
    /// its record: the tape could not read it. After its record, on a
    /// caller's fault (server/DESIGN.md 2.5): a `LinkUp` for a link that
    /// is up; a read, a listen or a close of a resource not open; a take
    /// too small for the next item; a call 3 that names a
    /// link other than local link 0, or whose message does not read; a
    /// `LinkUp` whose link has bit 31 set; a call 1 whose buffer does not
    /// read as own asks on local link 0. On an input whose code is not
    /// built yet, after its record, naming its step.
    pub fn step(&mut self, input: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut) {
        out.clear();
        let mut input = input;
        if let NodeIn::Frame { link, bytes } | NodeIn::Part { link, bytes, .. } = &input {
            assert!(
                link & wire::tape::POINTED == 0,
                "kernel: a Frame on link {link}, with bit 31 set, is the caller's fault: only Node's local links \
                 have it, and they take no frames (SHAPES 10.4, kind 1)"
            );
            assert!(
                one_frame(bytes),
                "kernel: a Frame that is not one frame by its length field (SHAPES 7.1 field 4) is the caller's \
                 fault (server/DESIGN.md 2.5)"
            );
        }
        if let NodeIn::Line(LineCall::Sub { message, .. }) = &input {
            assert!(
                one_message(message),
                "kernel: a call 3 that is not one SUB or END message by its length (SHAPES 7.2) is the caller's \
                 fault (server/DESIGN.md 2.11)"
            );
        }
        if let NodeIn::Back { first, entries, chains, .. } = &input {
            assert!(
                !entries.is_empty()
                    && entries.len() == chains.len()
                    && (*first..).zip(entries.iter()).all(|(i, e)| e.index == i)
                    && chains.windows(2).all(|w| w[0] < w[1]),
                "kernel: a read-back whose entries are none, do not follow from its first, or whose chain numbers \
                 do not rise one each is the caller's fault (spec/SHELL.md 2.6)"
            );
        }
        if let NodeIn::Boot { first, last, end, rows } = &input {
            // Under `Threads::Group` a restore's piece holds only the
            // thread's group's rows in its range of chain numbers (spec/
            // SHELL.md 2.15): rising, inside it.
            let whole = if self.thread.is_none() {
                len64(rows) + first == last + 1 && (*first..).zip(rows.iter()).all(|(c, r)| r.chain == c)
            } else {
                rows.windows(2).all(|w| w[0].chain < w[1].chain)
                    && rows.iter().all(|r| (*first..=*last).contains(&r.chain))
            };
            // A take that read no row gives one empty last piece, its
            // last one below its first (spec/DISK.md 2.3 step 5).
            assert!(
                (first <= last || *end && rows.is_empty()) && whole,
                "kernel: a boot's piece whose rows are not every chain number from its first to its last, or under \
                 `group` not its group's rows rising inside them, is the caller's fault (spec/SHELL.md 2.6)"
            );
        }
        if let NodeIn::Log { read: LogRead::From { cut, .. }, .. } = &input {
            assert!(
                cut.windows(2).all(|w| w[0].0 < w[1].0) && cut.iter().all(|c| c.0 < SLOTS),
                "kernel: a log's cut whose slots do not rise below 4,096 is the caller's fault (server/DESIGN.md 2.11)"
            );
        }
        // A frame in part that does not read has no message to take, so it
        // is an input as a whole frame is (SHAPES 10.4, "A frame in part").
        if let NodeIn::Part { link, bytes, .. } = input {
            if !self.links.reads(link, bytes) {
                input = NodeIn::Frame { link, bytes };
            }
        }
        // `input-recorder.1`: the input is recorded before Node steps on
        // it. Off, it is recorded after, and not at all if the step panics.
        let early = rule!(
            "input-recorder.1",
            {
                tape.record(&input);
                true
            },
            off = false
        );
        self.run(&mut input, out);
        if !early {
            tape.record(&input);
        }
        if let NodeIn::Frame { link, .. } | NodeIn::Part { link, .. } | NodeIn::Taken { link, .. } = &input {
            if self.links.role(*link) == Some(wire::link::Role::Member) {
                // `input-recorder.3`, its third site: a member frame's
                // batches by the own numbers of the rows the step wrote,
                // a frame taken in part, kind 25's, among them. Off, their
                // bytes stay.
                if rule!("input-recorder.3", true, off = false) {
                    let places = match &input {
                        NodeIn::Part { list, .. } | NodeIn::Taken { list, .. } => list,
                        _ => &[][..],
                    };
                    tape.point(places, &out.rows);
                }
            }
        }
        let filled = match &input {
            NodeIn::Line(call) => call.filled(out.line),
            _ => &[],
        };
        tape.seen(out, filled);
    }

    /// Takes a frame ([`Links::frame`]) and hands on what it brought.
    fn frame(&mut self, link: u32, bytes: &[u8], only: Option<&[u8]>, cut: bool, out: &mut NodeOut) {
        self.links.frame(link, bytes, only, cut, out);
        self.heard_on(link);
        self.route(out);
        self.verbs_in();
        self.clocks_in();
    }

    /// Node's code for one input, then the step's end: the seal, the frames
    /// out and the wake.
    fn run(&mut self, input: &mut NodeIn<'_>, out: &mut NodeOut) {
        let held = core::mem::take(&mut self.hold);
        self.links.clear();
        self.walked = (0, 0);
        let mut take = false;
        match input {
            NodeIn::LinkUp { link, hello } => {
                self.links.up(*link, hello, &self.project, (&mut self.machines, self.now, &mut self.mfx), out);
                // Only a row the up made is news to the drive and the voters.
                if self.machines.count() > self.drive.as_ref().expect(IN).servers() {
                    self.machines_known();
                }
                self.member_up(*link, out);
                self.words_up(*link, hello);
                if self.links.role(*link) == Some(wire::link::Role::Directory) {
                    self.directory_up(*link, out);
                }
            }
            NodeIn::LinkDown { link } => {
                self.links.down(*link);
                self.gone(*link);
                // Under `Threads::Group` a root call of a link gone goes:
                // the hub no longer routes its end here (spec/SHELL.md
                // 2.15).
                if self.thread.is_some() {
                    self.roots.retain(|&(l, _), _| l != *link);
                }
                self.drive.as_mut().expect(IN).pings.gone(*link);
            }
            NodeIn::Frame { link, bytes } => self.frame(*link, bytes, None, false, out),
            NodeIn::Part { link, list, bytes } => self.frame(*link, bytes, Some(list), false, out),
            NodeIn::Taken { link, part, .. } => self.frame(*link, part, None, true, out),
            NodeIn::Sent { link, count } => self.sent(*link, *count),
            NodeIn::Tick { steady_ns, wall_ms } => {
                self.now = *steady_ns / 1_000_000;
                self.wall = *wall_ms;
                // A deadline made before the first tick of a life counts
                // from it (server/DESIGN.md 2.5, "The relays").
                if !self.ticked {
                    self.ticked = true;
                    self.relays.clocked(self.now);
                    self.sessions_clocked();
                }
                self.deadlines(out);
                self.fresh_deadlines();
                self.lapse_writer(out);
                self.drive.as_mut().expect(IN).tick(self.now);
                self.grow.tick = true;
                self.holders();
                self.machines.tick(self.now, &mut self.mfx);
                self.pings(out);
                self.directory_pings(out);
            }
            NodeIn::Back { group, first, entries, .. } => {
                self.drive.as_mut().expect(IN).back((group.resource, group.group), *first, entries);
            }
            NodeIn::Durable { chain } => self.drive.as_mut().expect(IN).durable(*chain),
            post @ NodeIn::Free { .. } => self.posted(post),
            NodeIn::Store { resource, form, id } => self.stored(*resource, *form, *id, out),
            NodeIn::Boot { first, last, end, rows } => self.drive.as_mut().expect(IN).boot(*first, *last, *end, rows),
            NodeIn::Line(call) => {
                take = matches!(call, LineCall::Take(_));
                self.call(call, out);
            }
            NodeIn::Log { link, sub, read } => self.log(*link, *sub, read),
            NodeIn::Hand(h) => {
                // A gather is a thread's take: the wake waits for it.
                take = matches!(h, Hand::Gather);
                self.hand_off(h, out);
            }
            NodeIn::Called { call, input, .. } => {
                assert!(
                    self.thread == Some(0),
                    "kernel: a line call's record (tape kind 24) is the front thread's alone (spec/SHELL.md 2.15)"
                );
                self.called(*call, input, out);
            }
        }
        self.machines_changed();
        self.machines_out(out);
        if self.links.fell() {
            self.leader_gone(out);
        }
        let clock = self.writer_clock();
        self.woken(clock);
        if !held {
            self.seal(clock, out);
        }
        self.settle(clock, out);
        self.spend(out);
        self.lost_lead(out);
        self.flush(out);
        let d = self.drive.as_mut().expect(IN);
        for (link, _) in &out.frames {
            if matches!(self.links.role(*link), Some(wire::link::Role::Member | wire::link::Role::Directory)) {
                d.pings.went(*link, self.now);
            }
        }
        for (link, _) in &out.closed {
            d.pings.gone(*link);
        }
        self.relays.ended(&self.links);
        self.handed_off(out);
        self.wake(take, out);
        #[cfg(feature = "tally")]
        self.none_missed(clock);
        if !held {
            self.touched_end();
        }
    }

    /// Notes touched each resource whose wake is below `clock`, the step's
    /// writer time, so the step's end seals its groups and makes their
    /// expiry records (spec/SURFACE.md 5.13, "A quiet group"). The wake goes,
    /// and each group's seal owes the earliest end it leaves as its next
    /// one. A resource closed since is passed over.
    #[inline]
    fn woken(&mut self, clock: u64) {
        while let Some(&core::cmp::Reverse((end, number))) = self.wakes.peek() {
            if end >= clock {
                return;
            }
            self.wakes.pop();
            let Some(r) = self.resources.get_mut(&number) else { continue };
            for h in r.groups.iter_mut().flatten() {
                h.g.owe_wake();
            }
            self.touch(number);
        }
    }

    /// Group `h` of resource `number` just sealed, and owes Node its
    /// earliest end: that end is a wake now. Out of the seal's loop, since
    /// only a group whose rows have an end reaches it, so a plain write's
    /// seal keeps its code as it was. Past `room` pairs (a wake whose end
    /// moved stays until it is popped), the heap keeps each resource's
    /// least wake alone, which is enough: a wake that passes makes every
    /// group of its resource owe its own again ([`Node::woken`]).
    #[cold]
    #[inline(never)]
    fn wake_push(wakes: &mut BinaryHeap<core::cmp::Reverse<(u64, u64)>>, room: &mut u64, h: &mut Held, number: u64) {
        let Some(end) = h.g.take_wake() else { return };
        wakes.push(core::cmp::Reverse((end, number)));
        if len64(wakes.as_slice()) > *room {
            let mut pairs = core::mem::take(wakes).into_vec();
            pairs.sort_unstable_by_key(|&core::cmp::Reverse((end, number))| (number, end));
            pairs.dedup_by_key(|&mut core::cmp::Reverse((_, number))| number);
            *room = 2 * len64(&pairs) + WAKES_ROOM;
            *wakes = BinaryHeap::from(pairs);
        }
    }

    /// Notes that something of resource `number` may have moved: every way
    /// into a group's state calls it, and so do the hand-offs and calls
    /// that move what [`Resource::ready`] reads. The step's end and the
    /// next gather look at the resources noted and no others.
    pub(crate) fn touch(&mut self, number: u64) {
        for list in [&mut self.touched, &mut self.owing] {
            note(list, number);
        }
    }

    /// With the tally: a resource the step did not touch owes nothing at
    /// its end, a row past its end below `clock` or a lapsed session's tied
    /// rows among it, and one not touched since the last gather owes the
    /// main thread nothing. The world and the tests run it at every step.
    #[cfg(feature = "tally")]
    fn none_missed(&self, clock: u64) {
        for (n, r) in &self.resources {
            for h in r.groups.iter().flatten() {
                if self.touched.binary_search(n).is_err() {
                    let now = (h.heard.max(h.term.unwrap_or(0)), h.leader);
                    let owed = h.g.opts().group == 1 && !r.other.halved && !r.untaken();
                    let half = owed && h.commit.is_some_and(|c| h.g.applied() >= c);
                    assert!(
                        h.term.is_none() || h.waits || h.g.unsealed() == 0,
                        "kernel: resource {n} has records to seal, and the step did not note it"
                    );
                    assert!(
                        h.term.is_none() || h.waits || (h.g.next_end().is_none_or(|e| e >= clock) && !h.g.ties_wait()),
                        "kernel: resource {n} holds a row past its end or a lapsed session's tied rows unnoted"
                    );
                    assert!(
                        self.thread.is_none() || (h.told == Some(now) && !half),
                        "kernel: resource {n} owes a hand-off, and the step did not note it"
                    );
                }
                let owes = h.owes || r.ready() || h.g.fresh_calls() > 0 || h.g.window.asked();
                assert!(
                    !owes || self.owing.binary_search(n).is_ok(),
                    "kernel: resource {n} owes the main thread an item, and no step since the last take noted it"
                );
            }
        }
    }

    /// What a copy said, as a fact into its group (server/DESIGN.md 2.5,
    /// "Raft facts into groups").
    pub(crate) fn fact(&mut self, d: Option<&Drive>, id: &[u8; 16], group: u16, fact: &Fact<'_>, out: &mut NodeOut) {
        self.fact_marked(d, id, group, fact, None, out);
    }

    /// The same, an apply's batch with the mark of the link's strict read
    /// of it, if one was made: the group opens it by the mark
    /// (`Input::Opened`, `batch-checksum.1`).
    pub(crate) fn fact_marked(
        &mut self,
        d: Option<&Drive>,
        id: &[u8; 16],
        group: u16,
        fact: &Fact<'_>,
        mark: Option<wire::batch::Checked>,
        out: &mut NodeOut,
    ) {
        // The drive holds copies of open resources alone, and closes them
        // with their resource.
        let number = *self.ids.get(id).expect("kernel: a copy's word names an open resource");
        // Under `Threads::Group`, an entry of `#sessions` that lapses
        // sessions waits for every other thread to hold their attempts
        // (`crate::handoff`).
        if matches!(*fact, Fact::Apply { entry } if self.keep_for_lapse(number, group, entry, mark)) {
            return;
        }
        // A picture of the group held: the rows the entry changes are saved
        // first, and the entry is read once here (`live.rs`).
        let mark = match *fact {
            Fact::Apply { entry, .. } => self.hold_copies(number, group, entry.data, mark),
            _ => mark,
        };
        let me = self.me;
        self.touch(number);
        let r = self.resources.get_mut(&number).expect("kernel: an id names an open resource");
        let h = r.groups[ix(u32::from(group))].as_mut().expect(HELD);
        let fx = &mut self.fx;
        match *fact {
            Fact::Appended { index, term } => {
                h.g.step(&mut r.chunks, Input::Appended { index, term }, fx);
                h.waits = false;
            }
            Fact::Committed { index } => {
                h.g.step(&mut r.chunks, Input::Committed { index }, fx);
                h.commit = Some(index);
                h.dropped = h.dropped.map(|_| 0);
                h.loads.get_or_insert(index);
            }
            Fact::Apply { entry, .. } => {
                let input = match mark {
                    Some(mark) => Input::Opened(entry, mark),
                    None => Input::Apply(entry),
                };
                h.g.step(&mut r.chunks, input, fx);
                // A window whose rows were all made and removed owes no take
                // (spec/SURFACE.md 5.15).
                h.owes = h.g.window.owes();
            }
            Fact::Gained { term, tail, .. } => {
                h.g.step(&mut r.chunks, Input::Gained { term, tail }, fx);
                h.term = Some(term);
                h.waits = false;
                h.leader = Some(me);
                h.target = None;
                self.leads.push(Lead { resource: number, group, gained: true, term });
            }
            Fact::Lost => {
                let term = h.term.take().unwrap_or(0);
                h.g.step(&mut r.chunks, Input::Lost, fx);
                h.waits = false;
                h.leader = h.target.take();
                self.leads.push(Lead { resource: number, group, gained: false, term });
            }
            // A drop on a group that leads in no term is of a batch sealed
            // in the step that lost the lead: the loss, told first,
            // answered its writes `unknown` (DESIGN 2.7).
            Fact::Dropped { target, tail, .. } => {
                if h.term.is_some() {
                    h.g.step(&mut r.chunks, Input::Dropped { target, tail }, fx);
                    h.target = target.or(h.target);
                    h.dropped = Some(self.now.saturating_add(crate::route::DROPPED_MS));
                }
                h.waits = false;
            }
            Fact::Cut { from } => h.g.step(&mut r.chunks, Input::Cut { from }, fx),
            Fact::Read { .. } => {}
            Fact::Leader { leader } => {
                // While this copy leads it stays the leader known until its
                // `Lost`; Raft's word is who leads next, the later word of
                // it and a `Dropped`'s target, none when it names this
                // server. Otherwise it is the leader known.
                if h.term.is_some() {
                    h.target = leader.filter(|&l| l != me);
                } else {
                    h.leader = leader;
                }
            }
        }
        self.founded(number, group, fact, out);
        self.grow_fact((*id, group), fact);
        let mut lapsed = Vec::new();
        match *fact {
            Fact::Apply { entry, .. } => {
                // `flow` opens the batch by the mark of the apply's read or
                // open; from tail rows there is none, and it reads them,
                // unless a held picture's copies read them first.
                let checked = self.fx.checked.or(mark);
                self.applied(number, group, entry.data, entry.index, checked);
                self.reach(number, group);
                lapsed = self.sessions_applied(number, group, entry.data);
            }
            Fact::Read { index, point } => self.read_index(number, group, index, point),
            Fact::Committed { .. } => self.load(number, group),
            Fact::Gained { .. } => self.sessions_lead(number, group, true),
            Fact::Lost => {
                self.sessions_lead(number, group, false);
                if self.lapse.held.iter().any(|h| h.0 == number) && !self.lapse.lost.contains(&number) {
                    self.lapse.lost.push(number);
                }
            }
            _ => {}
        }
        self.answers(number, group, d, out);
        // A lapse applied in `#sessions` is fed to every other group once
        // the apply's answers have gone.
        for session in lapsed {
            self.feed(session);
        }
    }

    /// The time a batch sealed now is stamped with: the leader's writer
    /// time (`kernel/src/time.rs`).
    pub(crate) fn writer_clock(&mut self) -> u64 {
        self.readings.median(self.wall, self.now)
    }

    /// At the step's end, each touched group this copy leads that may seal
    /// ([`Held::again`]) seals its open batch, stamped with `clock`, the
    /// writer time ([`Node::writer_clock`]); a batch goes to Raft. Any other
    /// group sealed at the end of the step that wrote it, or still waits.
    fn seal(&mut self, clock: u64, out: &mut NodeOut) {
        for number in &self.touched {
            let Some(r) = self.resources.get_mut(number) else { continue };
            for h in r.groups.iter_mut().flatten() {
                if !h.again() {
                    continue;
                }
                h.g.step(&mut r.chunks, Input::Seal { clock }, &mut self.fx);
                if h.g.owes_wake() {
                    Node::wake_push(&mut self.wakes, &mut self.wakes_room, h, *number);
                }
                if !self.fx.batch.is_empty() {
                    let o = h.g.opts();
                    // The sealed buffer goes to Raft, which keeps it; the
                    // next seal swaps this one in as a group's open batch,
                    // made once with the room of the batch just sealed, so
                    // a batch's buffer is one heap call and does not grow
                    // from nothing (spec/SHELL.md 2.6).
                    let next = Vec::with_capacity(self.fx.batch.len());
                    let batch = core::mem::replace(&mut self.fx.batch, next);
                    out.proposals.push((o.resource, o.group, batch));
                    h.waits = true;
                }
            }
        }
    }

    /// Since the leader's seal at 1 MiB (`links.4`'s batch half;
    /// spec/SHELL.md 2.6): the door said an item does not fit what is left
    /// of group `group`'s open batch, which holds records
    /// ([`crate::Effects::full`]). The group seals it now, and the batch
    /// goes to Raft and takes its place in the same step: the copy takes
    /// the proposal, and what the copy says of it, its `Appended` or its
    /// `Dropped`, is stepped at once, as the step's end steps it, so the
    /// group may seal again.
    ///
    /// # Panics
    /// When the group leads in no term, its batch before waits, or its
    /// open batch holds no record: the door says full of none of these.
    pub(crate) fn seal_full(&mut self, number: u64, group: u16, out: &mut NodeOut) {
        let clock = self.writer_clock();
        let r = self.resources.get_mut(&number).expect("kernel: a resource routed to is open");
        let h = r.groups[ix(u32::from(group))].as_mut().expect(HELD);
        assert!(
            h.term.is_some() && !h.waits,
            "kernel: the door said a batch is full on a group that leads in no term or whose batch before waits"
        );
        h.g.step(&mut r.chunks, Input::Seal { clock }, &mut self.fx);
        assert!(!self.fx.batch.is_empty(), "kernel: the door said a batch is full that holds no record");
        let o = h.g.opts();
        let key = (o.resource, o.group);
        let next = Vec::with_capacity(self.fx.batch.len());
        let batch = core::mem::replace(&mut self.fx.batch, next);
        h.waits = true;
        let mut d = self.drive.take().expect(IN);
        let before = d.said.len();
        d.propose(key, batch);
        // What the copy said of it, stepped with the drive out, as the
        // step's end steps what the copies said.
        let mut said = core::mem::take(&mut d.heard);
        said.extend(d.said.drain(before..));
        #[cfg(feature = "tally")]
        d.taken(&said);
        for ((resource, group), s) in &said {
            self.said(Some(&d), resource, *group, s, out);
        }
        said.clear();
        d.heard = said;
        self.drive = Some(d);
        let waits = self.resources[&number].groups[ix(u32::from(group))].as_ref().expect(HELD).waits;
        assert!(!waits, "kernel: a batch proposed takes its place, or is dropped, in the same step");
    }

    /// The step's end before the frames go: the batches sealed and the
    /// read indexes asked go into their copies, and what the copies say
    /// comes back as the door's facts, until none is left;
    /// then their messages go to their members' links, and their rows out
    /// (spec/SHELL.md 2.6). The seals in its loop are stamped with
    /// `clock`, the step's writer time, read while the drive was in Node:
    /// with the drive out, Node would read its own wall clock and not the
    /// median (`writer-time.2`).
    fn settle(&mut self, clock: u64, out: &mut NodeOut) {
        let mut d = self.drive.take().expect(IN);
        #[cfg(feature = "tally")]
        d.sample_begin();
        loop {
            for (resource, group, batch) in out.proposals.drain(..) {
                d.propose((resource, group), batch);
            }
            for (resource, group, point) in out.reads.drain(..) {
                d.read_index((resource, group), point);
            }
            d.made();
            // What the copies said, swapped with the drive's spare list,
            // so both keep their room (CP1's cuts).
            let mut said = core::mem::take(&mut d.heard);
            core::mem::swap(&mut said, &mut d.said);
            #[cfg(feature = "tally")]
            d.taken(&said);
            let quiet = said.is_empty() && !d.applied();
            for ((resource, group), s) in &said {
                self.said(Some(&d), resource, *group, s, out);
            }
            said.clear();
            d.heard = said;
            if !self.heals_step(&mut d, out) && quiet {
                break;
            }
            self.seal(clock, out);
        }
        // Each `QUIET` after the step's Raft messages, so a leader's last
        // heartbeat goes before its "quiet at" (`quiet-groups.3`).
        if !rule!("quiet-groups.3", true, off = false) {
            self.quiet_out(&mut d, out);
        }
        let mut at = 0;
        for &(to, len) in &d.sends {
            let msg = &d.sent[at..at + ix(len)];
            at += ix(len);
            if let Some(link) = self.link_of(to) {
                self.send(link, msg, out);
            }
        }
        d.sends.clear();
        d.sent.clear();
        self.quiet_out(&mut d, out);
        out.rows.append(&mut d.rows);
        out.flush |= core::mem::take(&mut d.flush);
        out.backs.append(&mut d.backs);
        out.restores.append(&mut d.restores);
        d.looks_out(&mut out.looks);
        #[cfg(feature = "tally")]
        d.sample_end();
        self.drive = Some(d);
    }

    /// What a copy said, stepped as the door's fact.
    fn said(&mut self, d: Option<&Drive>, resource: &[u8; 16], group: u16, s: &Said, out: &mut NodeOut) {
        let entry = crate::consensus::Owned::entry;
        let tail = crate::consensus::Owned::tail;
        match s {
            Said::Appended { index, term } => {
                self.fact(d, resource, group, &Fact::Appended { index: *index, term: *term }, out);
            }
            Said::Committed { index } => self.fact(d, resource, group, &Fact::Committed { index: *index }, out),
            Said::Apply(e) => {
                self.fact_marked(d, resource, group, &Fact::Apply { entry: entry(e) }, e.mark(), out);
            }
            // A gain's or a drop's tail starts past the entries Raft gave
            // to apply; a `#sessions` copy that keeps some for a lapse
            // folds them ahead of it (`crate::handoff`).
            Said::Gained { term, tail: t } => {
                let kept = self.kept_of(resource, group);
                let t = crate::handoff::ahead(&kept, tail(t));
                self.fact(d, resource, group, &Fact::Gained { term: *term, tail: &t }, out);
                self.kept_back(kept);
            }
            Said::Lost => self.fact(d, resource, group, &Fact::Lost, out),
            Said::Dropped { target, tail: t } => {
                let kept = self.kept_of(resource, group);
                let t = crate::handoff::ahead(&kept, tail(t));
                self.fact(d, resource, group, &Fact::Dropped { target: *target, tail: &t }, out);
                self.kept_back(kept);
            }
            Said::Cut { from } => self.fact(d, resource, group, &Fact::Cut { from: *from }, out),
            Said::Leader { term, leader } => {
                // `fact` below notes the resource touched.
                let r = self.ids.get(resource).and_then(|n| self.resources.get_mut(n));
                if let Some(r) = r {
                    r.lost = None;
                    r.groups[ix(u32::from(group))].as_mut().expect(HELD).heard = *term;
                }
                self.fact(d, resource, group, &Fact::Leader { leader: *leader }, out);
            }
            Said::Read { index, point } => {
                self.fact(d, resource, group, &Fact::Read { index: *index, point: *point }, out);
            }
            Said::Changed { .. } | Said::Unchanged | Said::Config => self.grow_said((*resource, group), s),
        }
    }

    /// The clocks the last frame's `PING`s read, each kept with the
    /// steady time it came (`writer-time.1`).
    fn clocks_in(&mut self) {
        for &(n, clock, flags) in self.links.pings() {
            self.readings.came(n, clock, self.now);
            self.machines.ping(n, flags, self.now, &mut self.mfx);
        }
    }

    /// The Raft verbs the last frame brought from a member,
    /// each into its copy. One for a resource not open here, or a group
    /// past 1, is dropped: a peer may open a resource first (spec/SHELL.md
    /// 2.6).
    fn verbs_in(&mut self) {
        let d = self.drive.as_mut().expect(IN);
        let mut marks = self.links.marks().iter();
        for (verb, flags, body) in self.links.verbs() {
            if verb == wire::frame::QUIET {
                d.quiet_take(flags, body);
                continue;
            }
            let (g, m) = crate::consensus::verbs::read(verb, flags, body, &mut marks)
                .expect("kernel: a verb the link's read took reads again");
            if let Some(term) = d.term((g.resource, g.group)).filter(|_| g.group < 2) {
                self.grow.answer((g.resource, g.group), crate::consensus::answers(&m, term), self.now);
                d.step((g.resource, g.group), m);
            }
        }
    }

    /// Whether Node holds an item for the main thread: one gathered and
    /// not taken, a leadership event, a notice since the last take, an
    /// answer to an own ask, a resource held and applied, or a call to go
    /// up whose resource's kind 10 has gone or goes at the next take.
    fn holds(&self) -> bool {
        let known = |n: &u64| self.resources.get(n).is_some_and(|r| r.opened || r.ready());
        !self.list.is_empty()
            || !self.leads.is_empty()
            || !self.local.is_empty()
            || !self.answered.is_empty()
            || !self.ended.is_empty()
            || !self.later.is_empty()
            || !self.opens.named.is_empty()
            || !self.opens.said.is_empty()
            || self.going.iter().any(|g| known(&g.0))
            || self.owing.iter().filter_map(|n| self.resources.get(n).map(|r| (n, r))).any(|(n, r)| {
                r.ready() || r.ungathered() || (known(n) && r.groups.iter().flatten().any(|h| h.g.fresh_calls() > 0))
            })
    }

    /// `main-wake.1`, the Rust half: at the end of every step but a take,
    /// the main thread is woken when Node holds an item and the main thread
    /// has taken since the last wake. A take marks that it has taken.
    fn wake(&mut self, take: bool, out: &mut NodeOut) {
        if take {
            self.taken = true;
            return;
        }
        // Off, a wake at every step that holds an item (N7).
        let taken = rule!("main-wake.1", self.taken, off = true);
        if taken && self.holds() {
            for n in &self.owing {
                if let Some(r) = self.resources.get_mut(n) {
                    r.woke |= r.ready();
                }
            }
            out.wake = true;
            self.taken = false;
        }
    }

    /// Writes into `out` Node's `HELLO` for `link`, one whole frame, which
    /// the link layer sends first when the link opens, before it hands Node
    /// the `LinkUp` (server/DESIGN.md 2.11). A view, not on the tape.
    pub fn hello(&self, link: u32, out: &mut Vec<u8>) {
        link::hello(&self.project, self.member, self.disk, &self.seed, link, out);
    }

    /// The last step's asks, each its link, its flags and its body in its
    /// legal form (`links.5`), in the order they came. A view.
    #[must_use]
    pub fn asks(&self) -> Asks<'_> {
        self.links.asks()
    }

    /// The number of the open resource of `name`, if one is. A view.
    #[must_use]
    pub fn resource(&self, name: &str) -> Option<u64> {
        self.names.get(name).copied()
    }

    /// The open resource whose id is `id`, but one lost that waits for its
    /// folder (`lost.rs`): a restore of it that finds the folder not held
    /// says it is lost. A view.
    #[must_use]
    pub fn held(&self, id: &[u8; 16]) -> Option<u64> {
        self.ids.get(id).copied().filter(|n| self.resources[n].lost.as_ref().is_none_or(|l| l.holder().is_none()))
    }

    /// Whether the copy that asked read-back `b` still waits for it: one
    /// that a close or a loss of its table took waits for nothing. A view.
    #[must_use]
    pub fn reads_back(&self, b: &Back) -> bool {
        self.drive.as_ref().expect(IN).reads_back(b)
    }

    /// The id an open resource opened with, by its number. A view.
    #[must_use]
    pub fn id(&self, resource: u64) -> Option<[u8; 16]> {
        self.resources.get(&resource).map(|r| r.id)
    }

    /// The live link's server half. A view, for tests and the world's
    /// monitors.
    #[must_use]
    pub fn flow(&self) -> &flow::Links {
        &self.flow
    }

    /// Each feed of the log Node keeps for a local reader below the ring,
    /// by its link and sub number: what the world gives next is a
    /// `LogFrom` when one is owed, and else each `Past` from the feed's
    /// next index up to its `to` (server/DESIGN.md 2.11). A view.
    pub fn feeds(&self) -> impl Iterator<Item = &Feed> {
        self.feeds.values()
    }

    /// The pictures held across steps, and the rows their holds have
    /// saved before an apply changed them (client/DESIGN.md 2.10, "A
    /// picture across steps"). A view, for tests.
    #[must_use]
    pub fn pictures(&self) -> (u32, u32) {
        let saved = self.holds.values().map(|h| h.saved()).sum();
        (u32::try_from(self.holds.len()).unwrap_or(u32::MAX), saved)
    }

    /// Under `Threads::Group`, on a resource's home thread: how many fresh
    /// points wait for a half (spec/SHELL.md 2.15). A view, for tests.
    #[must_use]
    pub fn halves(&self) -> u64 {
        u64::try_from(self.halves.len()).unwrap_or(u64::MAX)
    }

    /// The places the last step's walks of pictures visited and the bytes
    /// of rows they wrote, against the bound (client/DESIGN.md 2.10, "A
    /// picture across steps"). A view, for tests.
    #[must_use]
    pub fn walked(&self) -> (u32, u64) {
        self.walked
    }

    /// Whether a held picture's walk stopped at the last step's bound and
    /// goes on at the next step: the shell then steps at once, in place of
    /// waiting for its next input (client/DESIGN.md 2.10, "A picture
    /// across steps"). A walk that waits for room asks for no step: the
    /// bytes on its link's way bring a `Sent`. A view of Node's state, so
    /// no tape byte moves.
    #[must_use]
    pub fn walk_owed(&self) -> bool {
        !self.holds.is_empty() && (self.walked.0 >= WALK_PLACES || self.walked.1 >= WALK_BYTES)
    }

    /// The faults `flow` gave in this life, in order. A view.
    #[must_use]
    pub fn faults(&self) -> &[FlowFault] {
        &self.faults
    }

    /// The links the pings keep, in order: a view, for tests.
    #[must_use]
    pub fn ping_links(&self) -> Vec<u32> {
        self.drive.as_ref().expect(IN).pings.kept().collect()
    }

    /// The first index a group's copy holds whole and its last, by the
    /// resource's number. A view, for tests.
    #[must_use]
    pub fn kept(&self, resource: u64, group: u16) -> Option<(u64, u64)> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref().expect(IN).kept((id, group))
    }

    /// A group's copy as its Raft and Node know it, by the resource's
    /// number. A view, for tests and the world's monitors (spec/SHELL.md
    /// 5.1).
    #[must_use]
    pub fn copy(&self, resource: u64, group: u16) -> Option<crate::consensus::CopyView> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref().expect(IN).view((id, group))
    }

    /// How many Raft ticks the copy of a group took since its resource
    /// opened, by the resource's number. A view, for tests.
    #[must_use]
    pub fn raft_ticks(&self, resource: u64, group: u16) -> Option<u64> {
        self.drive.as_ref().expect(IN).ticks((self.resources.get(&resource)?.id, group))
    }

    /// Every copy up, by its group's resource id and number, in that
    /// order, each as [`Node::copy`] gives it. A view, for tests and
    /// replays (spec/SHELL.md 5.1).
    pub fn copies(&self) -> impl Iterator<Item = (([u8; 16], u16), crate::consensus::CopyView)> + '_ {
        self.drive.as_ref().expect(IN).views()
    }

    /// How many log entries this Node applied, of every group it holds. A
    /// view, for a server's meter (spec/SHELL.md 2.15).
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.drive.as_ref().expect(IN).given()
    }

    /// A group of an open resource, by the resource's number. A view, for
    /// tests and the world's monitors.
    #[must_use]
    pub fn group(&self, resource: u64, group: u16) -> Option<(&Group, &Chunks)> {
        let r = self.resources.get(&resource)?;
        r.groups.get(ix(u32::from(group))).and_then(Option::as_ref).map(|h| (&h.g, &r.chunks))
    }

    /// The room of Node's buffers that go round, when the
    /// tally is built, for CP1's check with whole batches through Raft
    /// (`tests/alloc.rs`; spec/SHELL.md 2.6), in three sums: the groups'
    /// (each but its open batch's, whose buffer goes to Raft at each seal
    /// while Node makes the next one, the batch's one heap call, and but
    /// its long rows' buffers); the groups' long rows' buffers, apart,
    /// since their warm-up holds for one draw (kernel DESIGN 7.2); and
    /// Node's own: the effects' lists but the batch, and the drive's
    /// lists.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> (u64, u64, u64) {
        use crate::tally::cap;
        let (mut groups, mut big) = (0, 0);
        for r in self.resources.values() {
            for h in r.groups.iter().flatten() {
                let room = h.g.room();
                groups += room.steady() - room.open - room.big;
                big += room.big;
            }
        }
        let fx = &self.fx;
        let own = cap(&fx.answers)
            + cap(&fx.notices)
            + cap(&fx.arena)
            + cap(&fx.before)
            + cap(&fx.again)
            + cap(&fx.calls)
            + cap(&fx.hands)
            + cap(&fx.ends)
            + cap(&fx.results)
            + cap(&fx.judged);
        (groups, big, own + self.drive.as_ref().expect(IN).room())
    }

    /// The settles that ended with less room in the drive's
    /// lists than they began with: a list let go and made again
    /// (`tests/alloc.rs`'s check through Raft). With the tally built.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn fell(&self) -> u64 {
        self.drive.as_ref().expect(IN).fell
    }
}

/// Puts `number` in a rising list that holds each number once.
pub(crate) fn note(list: &mut Vec<u64>, number: u64) {
    if let Err(at) = list.binary_search(&number) {
        list.insert(at, number);
    }
}

/// The pairs Node's heap of wakes holds past twice its resources' least
/// wakes before it keeps those alone ([`Node::wake_push`]).
const WAKES_ROOM: u64 = 64;

/// A resource's group `group`, made: 4,096 slots, its half of them held,
/// its key index keyed by the life's key `key` ([`Key::group`]).
pub(crate) fn made(id: [u8; 16], group: u16, key: &Key) -> Held {
    let half = u32::from(SPLIT);
    let held = (u32::from(group) * half, half);
    let o = GroupOpts { resource: id, group, slots: u32::from(SLOTS), held, key: key.group(&id, group) };
    Held {
        g: Group::new(&o),
        term: None,
        waits: false,
        dropped: None,
        commit: None,
        owes: false,
        leader: None,
        target: None,
        loads: None,
        loaded: false,
        heard: 0,
        told: None,
    }
}

/// Whether `message` is one `SUB` or `END` message by SHAPES 7.2's length
/// field, the form a tape's local subscription event takes.
fn one_message(message: &[u8]) -> bool {
    match message {
        &[verb, _, a, b, c, d, ..] if verb == wire::frame::SUB || verb == wire::frame::END => {
            u64::from(u32::from_le_bytes([a, b, c, d])) + u64::from(wire::frame::MESSAGE_HEAD) == len64(message)
        }
        _ => false,
    }
}

/// Whether `bytes` are one frame by SHAPES 7.1's length field, the form a
/// tape's frame event takes: 12 header bytes, then as many as field 4 says.
fn one_frame(bytes: &[u8]) -> bool {
    match bytes.get(4..8) {
        Some(&[a, b, c, d]) => {
            u64::from(u32::from_le_bytes([a, b, c, d])) + u64::from(wire::frame::HEAD) == len64(bytes)
        }
        _ => false,
    }
}
