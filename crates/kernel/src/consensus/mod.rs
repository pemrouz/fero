//! Node's Raft drive (spec/SHELL.md 2.6): the only files of the kernel
//! that name the `raft` crate (1.2).
//!
//! Node keeps one copy a group, by its [`Dials`]: a `RawNode` in
//! etcd's async storage writes, over Node's storage type (`log.rs`). Node
//! never calls `advance`. After each step that touched a copy it drains
//! the copy's `Ready`s and hands Node what a copy says as the door's
//! facts:
//! - a message to a peer becomes its verb (`verbs.rs`), sent on that
//!   peer's member link;
//! - a `MsgStorageAppend` puts its entries and hard state into the log and
//!   hands their rows out, to the journal; its answers wait until the
//!   durable mark reaches the last row needing a flush handed out so far,
//!   then an answer to Raft itself steps back in and each other goes out;
//! - a `MsgStorageApply` gives its entries to apply, and its answer steps
//!   back in once Node has applied them.

pub(crate) mod hush;
pub(crate) mod log;
mod peers;
pub(crate) mod ping;
pub(crate) mod verbs;

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use raft::raftpb as pb;
use raft::{Error, RawNode, StateType};
use rule::rule;
use wire::num::{ix, ix64, len64};
use wire::tape::Group;

use self::hush::{Hush, In};
use self::log::Log;
use crate::input::Entry;
use crate::members::{Machines, Numbers};
use crate::quiet::{Quiet, NEVER};

/// The dials of Node's own Raft (spec/SHELL.md 2.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A Raft tick's length in milliseconds of the steady clock: 50 in the
    /// shell, 1 under a test world.
    pub tick_ms: u64,
    /// The most bytes of committed entries one `Ready` hands out.
    pub committed_per_ready: u64,
    /// The most bytes in flight to one follower.
    pub inflight_bytes: u64,
    /// The most bytes of entries not yet committed.
    pub uncommitted: u64,
    /// The most bytes of batches a copy keeps in memory above its floor:
    /// past it the floor rises above the slowest voter's match, never
    /// above the applied index.
    pub memory_cap: u64,
    /// How long a member link may go with no frame before Node sends it a
    /// `PING`, in milliseconds (`link-pings.1`).
    pub ping_ms: u64,
    /// The longest a member link goes with no `PING`, whatever else went,
    /// in milliseconds.
    pub ping_most_ms: u64,
    /// The number of the first row this Node hands out in this life, its
    /// own numbers counting on from it (spec/SHELL.md 2.15): under
    /// `Threads::One` the life's first chain number (1 for a new dir; a
    /// boot gives the next one), so its own numbers are its chain numbers;
    /// under `Threads::Group` 1, the journal thread giving each row its
    /// chain number.
    pub first_chain: u64,
    /// Whether the journal held rows at boot: a life that began on such a
    /// journal restores each resource's copies from it at its open, as a
    /// reopen in one life does (spec/SHELL.md 5.1). Every maker under
    /// `Threads::One` sets it to `first_chain > 1`.
    pub held: bool,
    /// A test's transfer: a group and a server, by its place in `hosts`; a
    /// copy that gains that group of any resource transfers it there at
    /// once, once that host is a voter (spec/HEAL.md 2.1). The
    /// group [`Dials::EVERY_GROUP`] names every group (spec/SHELL.md 5.5,
    /// "The server pins": both groups' leaders on one server).
    pub transfer: Option<(u16, u32)>,
    /// Whether Node pings every member link that is up, whether or not it
    /// holds a group (`link-pings.1`; spec/SHELL.md 2.2): on in the shell,
    /// so a member link does not fall silent before the first open; off
    /// under the world, whose lines it would move.
    pub ping_idle: bool,
}

impl Dials {
    /// The transfer's group that names every group.
    pub const EVERY_GROUP: u16 = u16::MAX;
}

impl Default for Dials {
    /// The shell's first values.
    fn default() -> Dials {
        Dials {
            tick_ms: 50,
            committed_per_ready: 64 << 10,
            inflight_bytes: 8 << 20,
            uncommitted: 16 << 20,
            memory_cap: 64 << 20,
            ping_ms: 100,
            ping_most_ms: 1_000,
            first_chain: 1,
            held: false,
            transfer: None,
            ping_idle: false,
        }
    }
}

/// How many turns a Raft tick has under `Threads::Group`: with the shell's
/// dials one each 5 ms, as often as it ticks.
const TURNS: u32 = 10;

/// How many copies a turn holds before the next one takes any
/// (spec/SHELL.md 2.15).
const TURN_FILL: u64 = 32;

/// An election timeout, in Raft ticks; a heartbeat is one.
const ELECTION_TICK: u64 = 10;

/// FNV-1a 64's start.
const FNV_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// The most bytes of entries in one `APPEND` (SHAPES 1's batch cap).
const MAX_SIZE_PER_MSG: u64 = 1 << 20;

/// The most `APPEND`s in flight to one follower.
const MAX_INFLIGHT_MSGS: i64 = 256;

/// One row Node hands the journal (spec/SHELL.md 2.6): its chain number,
/// its group, and what it holds. Its bytes are the journal's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its chain number.
    pub chain: u64,
    /// Its group.
    pub group: Group,
    /// What it holds.
    pub body: RowBody,
}

/// What a journal row holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowBody {
    /// An entry: its index, its term and its batch, empty for Raft's own
    /// entry at a new term.
    Entry {
        /// Its index.
        index: u64,
        /// Its term.
        term: u64,
        /// Its batch.
        batch: Vec<u8>,
    },
    /// The log from `from` on is cut: the entries after it replace a tail.
    Cut {
        /// The first index cut.
        from: u64,
    },
    /// The hard state.
    Hard {
        /// The term.
        term: u64,
        /// The vote, by Raft id; 0 for none.
        vote: u64,
        /// The commit index.
        commit: u64,
    },
}

impl Row {
    /// Its bytes in the journal: SHAPES 6.3's head, then its body (an
    /// entry's head and batch, a cut's 16 bytes, a hard state's 24). What
    /// `io` writes, and what Node spends of a thread's free space
    /// (spec/HEAL.md 2.11).
    #[must_use]
    pub fn bytes(&self) -> u64 {
        u64::from(wire::journal::ROW_HEAD)
            + match &self.body {
                RowBody::Entry { batch, .. } => u64::from(wire::journal::ENTRY_HEAD) + len64(batch),
                RowBody::Cut { .. } => 16,
                RowBody::Hard { .. } => 24,
            }
    }
}

/// R12's list (SHAPES 10.4, kind 1; spec/SHELL.md 5.1): for each type 1
/// entry of the `APPEND`s of the frame `bytes`, in the frame's order, the
/// next of `rows` that is that entry's row, of its group, index, term and
/// batch, written into `list` as a read-back's chain numbers
/// ([`wire::tape::put_chains`]'s form). How many, or 0 when an entry has
/// no such row, or the frame holds no batch or does not read. With `only`,
/// a rising list of places, the `APPEND`s among the messages it names
/// alone (kind 25; spec/SHELL.md 2.15).
pub(crate) fn rows_of_frame(bytes: &[u8], rows: &[Row], only: Option<&[u8]>, list: &mut Vec<u8>) -> u64 {
    let Ok(f) = wire::frame::read(bytes, wire::frame::CAP) else { return 0 };
    let mut rest = rows.iter();
    let (mut count, mut last) = (0u64, 0u64);
    let mut places = only.map(|l| wire::tape::rising(l).peekable());
    let mut named = |place: u64| {
        places.as_mut().is_none_or(|p| {
            while p.next_if(|&n| n < place).is_some() {}
            p.next_if_eq(&place).is_some()
        })
    };
    let listed = (0u64..).zip(f.messages()).filter(|(place, _)| named(*place)).map(|(_, m)| m);
    for m in listed.filter(|m| m.verb == wire::frame::APPEND) {
        let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
            return 0;
        };
        let group = a.fields.head.group;
        for e in a.entries() {
            let Some(batch) = e.data.batch() else { continue };
            let row = rest.find(|r| {
                r.group == group
                    && matches!(&r.body, RowBody::Entry { index, term, batch: b }
                        if *index == e.index && *term == e.term && b.as_slice() == batch)
            });
            let Some(row) = row else { return 0 };
            if count == 0 {
                wire::num::put_u64(list, row.chain);
            } else {
                wire::num::put_varint(list, row.chain - last);
            }
            (count, last) = (count + 1, row.chain);
        }
    }
    count
}

/// A read-back Node asks of the journal (spec/SHELL.md 2.6, "Read-backs"):
/// the entries of a group from `first` to `last`, for a voter that waits
/// on entries below the floor. The reader may give only the top part,
/// whole entries that end at `last`. Of the answer's first entry only its
/// term is kept, unless it is index 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Back {
    /// The group.
    pub group: Group,
    /// The voter that waits, by its server number.
    pub voter: u32,
    /// The first index to read: the voter's next index less one, and
    /// never 0, which no row holds.
    pub first: u64,
    /// The last: the floor.
    pub last: u64,
}

/// One copy of a group, as its Raft and Node know it
/// ([`crate::Node::copy`]): a view for tests and worlds (spec/SHELL.md
/// 5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyView {
    /// Its Raft's term.
    pub term: u64,
    /// The leader its Raft knows, by server number; none for none.
    pub leader: Option<u32>,
    /// Whether it leads.
    pub leads: bool,
    /// Its Raft's commit index.
    pub commit: u64,
    /// The last index Node was given to apply.
    pub applied: u64,
    /// The term and leader Node was last told (fact 8's).
    pub told: (u64, Option<u32>),
}

/// A reopen's restore Node asks of the journal (spec/SHELL.md 2.6): every
/// row up to chain number `last`, the last Node handed out, read as boot
/// reads, once the durable mark reaches it. The answer is tape kind 6's
/// pieces, in chain order.
///
/// Under `Threads::Group` (spec/SHELL.md 2.15) it names the one group of
/// the resource the thread holds, and `last` is how many rows that group
/// handed out in this life: the reader gives the group's rows to the chain
/// number of its row `last`, in pieces that tile chain numbers. For a
/// thread that holds one group that is the thread's own number of its last
/// row; a thread that holds more numbers the others' rows too
/// (spec/SHELL.md 2.15), and its caller asks the reader once every row the
/// thread handed out before the restore is durable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restore {
    /// The resource whose copies the rows restore.
    pub resource: [u8; 16],
    /// The last row to read: a chain number under `Threads::One`, the
    /// group's own count of its rows in this life under `Threads::Group`.
    pub last: u64,
    /// The group whose rows a thread restores under `Threads::Group`;
    /// none under `Threads::One`, whose restore reads every row.
    pub group: Option<u16>,
}

/// A restore under way: its resource (none once a close dropped it, its
/// pieces still taken and passed over), the last chain number it reads,
/// the next chain number a piece must start at (none before the first),
/// and each group's state so far.
#[derive(Debug)]
struct Restoring {
    resource: Option<[u8; 16]>,
    last: u64,
    next: Option<u64>,
    groups: [Replay; 2],
    /// Which groups this Node holds: both under `Threads::One`, one under
    /// `Threads::Group` (spec/SHELL.md 2.15).
    held: [bool; 2],
    /// Under `Threads::Group`, the group restored: `last` is then an own
    /// number, and each piece holds that group's rows alone.
    group: Option<u16>,
}

/// One group's state as its rows replay: the hard state (the commit the
/// highest any row gave), the last entry applied and its term, and the
/// entries above it.
#[derive(Debug, Default)]
struct Replay {
    term: u64,
    vote: u64,
    commit: u64,
    applied: u64,
    applied_term: u64,
    tail: VecDeque<Owned>,
    /// Whether a row held an entry with a batch.
    batch: bool,
}

/// An entry a copy hands Node: its index, its term and its bytes, the
/// entry's shared handle (none for an entry with no bytes), so no byte is
/// copied (spec/SHELL.md 2.6, CP1's cuts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owned {
    pub(crate) index: u64,
    pub(crate) term: u64,
    pub(crate) data: Option<pb::Data>,
}

impl Owned {
    /// As the door takes it.
    pub(crate) fn entry(&self) -> Entry<'_> {
        Entry { index: self.index, term: self.term, data: self.data.as_deref().unwrap_or(&[]) }
    }

    /// The mark of the link's strict read its batch carries, if one was
    /// made (a member's batch; spec/SHELL.md 2.6).
    pub(crate) fn mark(&self) -> Option<wire::batch::Checked> {
        self.data.as_ref().and_then(verbs::mark)
    }

    /// A tail, as the door takes it.
    pub(crate) fn tail(t: &[Owned]) -> Vec<Entry<'_>> {
        t.iter().map(Owned::entry).collect()
    }
}

/// What a copy says, as the door's facts, its entries owned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Appended { index: u64, term: u64 },
    Committed { index: u64 },
    Apply(Owned),
    Gained { term: u64, tail: Vec<Owned> },
    Lost,
    Dropped { target: Option<u32>, tail: Vec<Owned> },
    Cut { from: u64 },
    Leader { term: u64, leader: Option<u32> },
    Read { index: u64, point: u64 },
}

/// With the tally: one thing a step of Node did, in the order Node did it, for the world's `after-lapse` monitor (spec/SHELL.md
/// 5.1). Kept only once the world asks ([`crate::Node::keep_done`]).
#[cfg(feature = "tally")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// Node sealed a batch of the group and handed it to its copy.
    Sealed { group: ([u8; 16], u16), batch: Vec<u8> },
    /// Node applied the group's entry at `index`.
    Applied { group: ([u8; 16], u16), index: u64 },
    /// Node took the copy's gain of the lead in `term`.
    Gained { group: ([u8; 16], u16), term: u64 },
}

/// One copy of one group.
#[derive(Debug)]
struct Copy {
    node: RawNode<Log>,
    log: Log,
    /// The term this copy leads in, as Node was told; none while it does
    /// not lead.
    lt: Option<u64>,
    /// The term and leader Node was last told.
    known: (u64, Option<u32>),
    /// The commit index Node was last told.
    commit: u64,
    /// The last index Node was given to apply.
    applied: u64,
    /// Whether a batch proposed has not shown in the log yet.
    proposed: bool,
    /// Whether it applied a batch, or its restored log held one.
    batched: bool,
    /// Whether it is in [`Drive::stirred`]: its floor may have moved.
    stirred: bool,
    /// With the tally: what its last floor read ([`Copy::reads`]).
    #[cfg(feature = "tally")]
    floored: u64,
    /// While it leads: each voter's last match index, kept while the
    /// voter is down, by Raft id.
    matches: BTreeMap<u64, u64>,
    /// While it leads: each voter whose read-backs are pinned, by Raft
    /// id; the pin goes once its match passes the floor it was first asked
    /// at, or once Node has not seen it recently active for more than an
    /// election timeout (spec/SHELL.md 2.6).
    pins: BTreeMap<u64, Pin>,
    /// The Raft ticks Node has given this copy.
    ticks: u64,
    /// Each voter's read in flight, by Raft id, named by its last index:
    /// at most one a voter, ended by an answer that ends there.
    asked: BTreeMap<u64, u64>,
    /// Its quiet state (spec/HEAL.md 2.9); the turn it takes its Raft tick
    /// in, none while quiet; the due last put in the drive's heap; and the
    /// read indexes Raft has not answered (quiet's busy): Node's asks with
    /// no read state yet, and on a leader its followers' with no answer.
    quiet: Quiet,
    turn: Option<u32>,
    due: u64,
    reading: u32,
}

/// A voter's pin on its read-backs.
#[derive(Clone, Copy, Debug)]
struct Pin {
    /// The floor the voter was first asked at.
    at: u64,
    /// The copy's count of Raft ticks when Node last saw the voter
    /// recently active.
    heard: u64,
}

/// An answer that waits for the durable mark.
#[derive(Debug)]
struct Held {
    /// The chain number the mark must reach.
    mark: u64,
    key: Key,
    m: pb::Message,
}

/// A copy's name: its resource id and its group.
pub(crate) type Key = ([u8; 16], u16);

/// Node's copies and what they owe.
#[derive(Debug)]
pub(crate) struct Drive {
    dials: Dials,
    /// Each server's Raft id, by its number: a row of Node's table of
    /// machines each (spec/HEAL.md 2.1); its number by the table's map.
    peers: Vec<u64>,
    numbers: Numbers,
    /// Each copy's voters, by Raft id: the hosts' peer ids, once each is
    /// known; empty before, when a copy starts with none (HEAL 2.1).
    voters: Vec<u64>,
    /// The home group copies that take no voters until their log holds a
    /// batch: on a server not founding, so the founder leads first and its
    /// first entry is the log's first batch (HEAL 2.3, "The first entry").
    gated: Vec<Key>,
    /// The test's transfers owed ([`Dials::transfer`]), each with the tries
    /// it has made, and the home copies that found.
    owed: Vec<(Key, u8)>,
    founding: Vec<Key>,
    /// This server's number.
    me: u32,
    /// The life's tag, the first 8 bytes of its seed, which each read
    /// index's context carries before the point.
    life: [u8; 8],
    /// The seed the copies' random sources are made from.
    seed: [u8; 16],
    copies: BTreeMap<Key, Copy>,
    /// The steady time of the last Raft tick; none before the first `Tick`.
    ticked: Option<u64>,
    /// Which copies take their Raft tick in each of its turns, in key
    /// order: one turn under `Threads::One`, [`TURNS`] under
    /// `Threads::Group` (spec/SHELL.md 2.15).
    turns: Vec<Vec<Key>>,
    /// How many turns have passed since `ticked`.
    passed: u64,
    /// How many entries it gave Node to apply, of every copy: a view
    /// for a server's meter (spec/SHELL.md 2.15).
    given: u64,
    /// The next row's chain number.
    next: u64,
    /// The durable mark: the last chain number a flush covers.
    durable: u64,
    /// The last row needing a flush handed out so far.
    needs: u64,
    held: VecDeque<Held>,
    /// What the copies said since Node last took it, in order.
    pub(crate) said: Vec<(Key, Said)>,
    /// The list Node swaps with [`Drive::said`] to read it, empty, so both
    /// keep their room (CP1's cuts).
    pub(crate) heard: Vec<(Key, Said)>,
    /// Messages to peers, as verbs: each its server number and its length,
    /// its bytes in [`Drive::sent`] one after another. Both lists keep
    /// their room (CP1's cuts).
    pub(crate) sends: Vec<(u32, u32)>,
    /// The bytes of the messages to peers.
    pub(crate) sent: Vec<u8>,
    /// Rows for the journal, and whether one needs a flush.
    pub(crate) rows: Vec<Row>,
    pub(crate) flush: bool,
    /// Answers to applies, stepped back once Node applied the entries.
    applied: Vec<(Key, pb::Message)>,
    /// The list the answers to applies are swapped with as they step back,
    /// so both keep their room.
    stepping: Vec<(Key, pb::Message)>,
    /// The copies a drain has still to drain, kept with its room.
    work: Vec<Key>,
    /// The copies whose answers the durable mark released, kept with its
    /// room.
    touched: Vec<Key>,
    /// The copies drained, or given a read-back, since the last floors:
    /// only their floors can move ([`Drive::floors`]). Each is here once
    /// ([`Copy`]'s `stirred`); the list keeps its room.
    stirred: Vec<Key>,
    /// The `Ready` each copy's `ready_into` fills in turn: its lists keep
    /// their room (CP1's cuts).
    rd: raft::Ready,
    /// What went on each member link, for the pings.
    pub(crate) pings: ping::Pings,
    /// Quiet copies' shared part (spec/HEAL.md 2.9).
    pub(crate) hush: alloc::boxed::Box<Hush>,
    /// The read-backs asked since Node last took them.
    pub(crate) backs: Vec<Back>,
    /// Each resource whose copies handed out a row in this life, with how
    /// many: its reopen restores them from the journal, and under
    /// `Threads::Group`, where a resource has one copy here, the count is
    /// its restore's last ([`Restore`]).
    wrote: BTreeMap<[u8; 16], u64>,
    /// The restores under way, in the order asked.
    restoring: VecDeque<Restoring>,
    /// The restores asked since Node last took them.
    pub(crate) restores: Vec<Restore>,
    /// With the tally: the room the lists above held when Node's settle
    /// began, and how many settles ended with less (a list let go inside
    /// the settle and made again later, which a reading at two step ends
    /// cannot see).
    #[cfg(feature = "tally")]
    pub(crate) before: u64,
    #[cfg(feature = "tally")]
    pub(crate) fell: u64,
    /// With the tally: what the steps did in order, once the world asks.
    #[cfg(feature = "tally")]
    pub(crate) done: Option<Vec<Done>>,
}

/// FNV-1a 64 over `bytes`, from `h`.
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl Copy {
    /// Puts this copy, `key`, among the stirred, once.
    fn stir(&mut self, key: Key, stirred: &mut Vec<Key>) {
        if !self.stirred {
            self.stirred = true;
            stirred.push(key);
        }
    }

    /// All that a floor reads of this copy, hashed, for the check that a
    /// tick passed over no copy whose floor could move.
    #[cfg(feature = "tally")]
    fn reads(&mut self) -> u64 {
        let own = [
            self.node.basic_status().applied,
            self.lt.map_or(0, |t| t + 1),
            self.log.first(),
            self.log.bytes(),
            self.ticks,
            self.asked.values().fold(0, |h, last| fnv(h, &last.to_le_bytes())),
        ];
        let mut h = own.iter().fold(fnv(0, &[]), |h, n| fnv(h, &n.to_le_bytes()));
        self.node.with_progress(|id, _, pr| {
            for n in [id, pr.match_, pr.next, u64::from(pr.recent_active)] {
                h = fnv(h, &n.to_le_bytes());
            }
        });
        h
    }

    /// While a pin stands: each pinned voter Raft counts recently active
    /// was heard at this count of Raft ticks (2.6, "A pin's release,
    /// fixed").
    fn heard(&mut self) {
        if self.pins.is_empty() {
            return;
        }
        let (pins, ticks) = (&mut self.pins, self.ticks);
        self.node.with_progress(|id, _, pr| {
            if pr.recent_active {
                if let Some(pin) = pins.get_mut(&id) {
                    pin.heard = ticks;
                }
            }
        });
    }
}

impl Drive {
    /// A drive for this server, each row of the table of machines `t` a
    /// server, in a life with `seed`, with no voters yet.
    ///
    /// # Panics
    /// When a Raft id is 0, which Raft takes for none: the caller's fault.
    pub(crate) fn new(dials: Dials, t: &Machines, seed: [u8; 16], grouped: bool) -> Drive {
        let peers: Vec<u64> = t.rows().map(|(_, m)| m.peer).collect();
        assert!(peers.iter().all(|&p| p != 0), "kernel: a peer id of 0 is the caller's fault (2.6)");
        let mut life = [0; 8];
        life.copy_from_slice(&seed[..8]);
        let hush = Hush::new(&dials);
        Drive {
            dials,
            peers,
            numbers: t.numbers(),
            voters: Vec::new(),
            gated: Vec::new(),
            owed: Vec::new(),
            founding: Vec::new(),
            me: t.me(),
            life,
            seed,
            copies: BTreeMap::new(),
            ticked: None,
            turns: vec![Vec::new(); ix(if grouped { TURNS } else { 1 })],
            passed: 0,
            given: 0,
            next: dials.first_chain,
            durable: dials.first_chain.saturating_sub(1),
            needs: 0,
            held: VecDeque::new(),
            said: Vec::new(),
            heard: Vec::new(),
            sends: Vec::new(),
            sent: Vec::new(),
            rows: Vec::new(),
            flush: false,
            applied: Vec::new(),
            stepping: Vec::new(),
            work: Vec::new(),
            touched: Vec::new(),
            stirred: Vec::new(),
            rd: raft::Ready::default(),
            pings: ping::Pings::default(),
            hush,
            backs: Vec::new(),
            wrote: BTreeMap::new(),
            restoring: VecDeque::new(),
            restores: Vec::new(),
            #[cfg(feature = "tally")]
            before: 0,
            #[cfg(feature = "tally")]
            fell: 0,
            #[cfg(feature = "tally")]
            done: None,
        }
    }

    /// The room of the drive's lists that go round, for CP1's check
    /// through Raft (`tests/alloc.rs`; spec/SHELL.md 2.6): what the copies
    /// said and its spare, the messages to peers and their bytes, the
    /// rows, the answers held, the answers to applies and their spare, the
    /// drain's lists, the read-backs and restores asked, the kept
    /// `Ready`'s messages, entries and read states, and each copy's list
    /// of batch sizes.
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        let copies: u64 = self.copies.values().map(|c| c.log.room()).sum();
        self.lists() + copies
    }

    /// The room of the drive's own lists, the copies' logs apart.
    #[cfg(feature = "tally")]
    fn lists(&self) -> u64 {
        use crate::tally::cap;
        let rd = &self.rd;
        cap(&self.said)
            + cap(&self.heard)
            + cap(&self.sends)
            + cap(&self.sent)
            + cap(&self.rows)
            + cap(&self.held)
            + cap(&self.applied)
            + cap(&self.stepping)
            + cap(&self.work)
            + cap(&self.touched)
            + cap(&self.stirred)
            + cap(&self.backs)
            + cap(&self.restores)
            + cap(&rd.messages)
            + cap(&rd.entries)
            + cap(&rd.read_states)
    }

    /// When Node's settle begins: the room the drive's lists hold now.
    #[cfg(feature = "tally")]
    pub(crate) fn sample_begin(&mut self) {
        self.before = self.lists();
    }

    /// When Node's settle ends: the drive's lists must hold at least the
    /// room they held when it began. One that let a list go and made it
    /// again shows as less here, where `room` at two step ends shows the
    /// same number each time (spec/SHELL.md 2.6).
    #[cfg(feature = "tally")]
    pub(crate) fn sample_end(&mut self) {
        if self.lists() < self.before {
            self.fell += 1;
        }
    }

    /// With the tally: Node took `said` from the copies and steps it now,
    /// in this order; each apply and each gain in it is kept, once the
    /// world asks.
    #[cfg(feature = "tally")]
    pub(crate) fn taken(&mut self, said: &[(Key, Said)]) {
        let Some(done) = &mut self.done else { return };
        for (key, s) in said {
            match s {
                Said::Apply(e) => done.push(Done::Applied { group: *key, index: e.index }),
                Said::Gained { term, .. } => done.push(Done::Gained { group: *key, term: *term }),
                _ => {}
            }
        }
    }

    /// The dials.
    pub(crate) const fn dials(&self) -> &Dials {
        &self.dials
    }

    /// Whether any copy is here: a member shares a group with this server
    /// only then, as every server holds every group in slice 1.
    pub(crate) fn any(&self) -> bool {
        !self.copies.is_empty()
    }

    /// The server a copy's Raft hands its leadership to, while a transfer
    /// runs (`raft-leader-transfer.2`, read by Node's route).
    pub(crate) fn transferee(&self, key: Key) -> Option<u32> {
        let c = self.copies.get(&key)?;
        self.server(c.node.basic_status().lead_transferee)
    }

    /// Whether a copy of `key` is here.
    pub(crate) fn holds(&self, key: Key) -> bool {
        self.copies.contains_key(&key)
    }

    /// A copy of each group of a resource starts, on an empty log whose
    /// voters are the hosts', none until each is known ([`Drive::voters`]):
    /// Node is told the leader known (term 0, none) and the commit index (0).
    /// A resource whose copies handed out a row in this life starts from
    /// the journal instead: a restore is asked, and its copies start at
    /// its last piece (spec/SHELL.md 2.6); so does every resource in a life
    /// that began on a journal holding rows (5.1). Only `group` starts, under `Threads::Group`;
    /// both, under `Threads::One`, which names none. With `gate`, the home
    /// group's copy takes no voters until its log holds a batch; with
    /// `founds`, it founds the resource.
    pub(crate) fn open(&mut self, resource: [u8; 16], group: Option<u16>, (gate, founds): (bool, bool)) {
        let held = group.map_or([true, true], |g| [g == 0, g == 1]);
        if gate && held[0] && !self.gated.contains(&(resource, 0)) {
            self.gated.push((resource, 0));
        }
        if founds && held[0] && !self.founding.contains(&(resource, 0)) {
            self.founding.push((resource, 0));
        }
        if self.dials.held || self.wrote.contains_key(&resource) {
            let wrote = self.wrote.get(&resource).copied().unwrap_or(0);
            let last = if group.is_some() { wrote } else { self.next - 1 };
            let groups = [Replay::default(), Replay::default()];
            self.restoring.push_back(Restoring { resource: Some(resource), last, next: None, groups, held, group });
            self.restores.push(Restore { resource, last, group });
            return;
        }
        for group in (0..2u16).filter(|&g| held[ix(u32::from(g))]) {
            let key = (resource, group);
            let voters = if self.gated.contains(&key) { &[][..] } else { &self.voters };
            self.start(key, Log::new(voters), 0);
            self.said.push((key, Said::Leader { term: 0, leader: None }));
            self.said.push((key, Said::Committed { index: 0 }));
        }
    }

    /// A copy of `key` starts on `log`, applied to `applied`.
    fn start(&mut self, key: Key, log: Log, applied: u64) {
        let seed = fnv(fnv(fnv(FNV_BASIS, &self.seed), &key.0), &key.1.to_le_bytes());
        let mut c = raft::seeded::config(self.id(), log.clone(), seed);
        c.election_tick = 10;
        c.heartbeat_tick = 1;
        c.applied = applied;
        c.async_storage_writes = true;
        c.max_size_per_msg = MAX_SIZE_PER_MSG;
        c.max_committed_size_per_ready = self.dials.committed_per_ready;
        c.max_uncommitted_entries_size = self.dials.uncommitted;
        c.max_inflight_msgs = MAX_INFLIGHT_MSGS;
        c.max_inflight_bytes = self.dials.inflight_bytes;
        c.check_quorum = true;
        c.pre_vote = true;
        c.read_only_option = raft::ReadOnlyOption::ReadOnlySafe;
        // Off, or a write a follower forwards would be appended without
        // the judge seeing it.
        c.disable_proposal_forwarding = true;
        let node = RawNode::new(c).expect("kernel: a copy's settings are valid");
        let st = node.basic_status();
        let copy = Copy {
            node,
            log,
            lt: None,
            known: (st.hard_state.get_term(), None),
            commit: st.hard_state.get_commit(),
            applied,
            proposed: false,
            batched: false,
            // Its log may hold what a floor lets go: the next tick looks.
            stirred: true,
            #[cfg(feature = "tally")]
            floored: 0,
            matches: BTreeMap::new(),
            pins: BTreeMap::new(),
            ticks: 0,
            asked: BTreeMap::new(),
            quiet: self.hush.quiet(self.id()),
            turn: None,
            due: NEVER,
            reading: 0,
        };
        self.stirred.push(key);
        self.copies.insert(key, copy);
        self.take_turn(key);
    }

    /// One piece of a restore's rows (tape kind 6): every row from chain
    /// `first` to `last`, `end` on the last piece. Node takes the rows of
    /// the groups the restore is for and passes over the rest: a hard
    /// state's row gives the term and the vote, and the commit is the
    /// highest any row gave; a cut drops the entries from its index on; an
    /// entry is added. Each entry up to the commit known so far is applied,
    /// and only those above it are kept. At the last piece each copy starts
    /// with its hard state, applied at the last entry applied, its storage
    /// from just after it; then its group hears the leader known (the hard
    /// state's term, none) and the commit.
    ///
    /// # Panics
    /// The caller's fault: a piece with no restore waiting, one that does
    /// not start where the last ended, a last piece that does not end at
    /// the restore's last chain number, and rows no copy could have handed
    /// out (an entry that does not follow, a cut at or below the commit).
    pub(crate) fn boot(&mut self, first: u64, last: u64, end: bool, rows: &[Row]) {
        let r = self.restoring.front_mut().expect(
            "kernel: a boot's piece with no restore waiting is the caller's fault until H6 builds boot (spec/SHELL.md \
             2.6)",
        );
        // Under `Threads::Group` the restore's last is a group's own count, which
        // no piece's chain number is held to.
        let ends = r.group.is_some() || (last <= r.last && (!end || last == r.last));
        assert!(
            r.next.is_none_or(|n| n == first) && ends,
            "kernel: a restore's piece from {first} to {last} that does not follow the last, or ends past or short of \
             its last chain number {}, is the caller's fault (spec/SHELL.md 2.6)",
            r.last
        );
        r.next = Some(last + 1);
        let resource = r.resource;
        let held = r.held;
        for row in rows.iter().filter(|row| {
            Some(row.group.resource) == resource && row.group.group < 2 && held[ix(u32::from(row.group.group))]
        }) {
            let key = (row.group.resource, row.group.group);
            let g = &mut r.groups[ix(u32::from(row.group.group))];
            match &row.body {
                RowBody::Hard { term, vote, commit } => {
                    g.term = *term;
                    g.vote = *vote;
                    g.commit = g.commit.max(*commit);
                }
                RowBody::Cut { from } => {
                    assert!(
                        *from > g.commit,
                        "kernel: a cut row at {from}, at or below the commit, is the journal's fault"
                    );
                    g.tail.retain(|e| e.index < *from);
                }
                RowBody::Entry { index, term, batch } => {
                    g.batch |= !batch.is_empty();
                    let at = g.tail.back().map_or(g.applied, |e| e.index);
                    assert_eq!(*index, at + 1, "kernel: a restore's entry rows follow each other, after a cut");
                    let data = (!batch.is_empty()).then(|| pb::Data::from(batch.clone()));
                    g.tail.push_back(Owned { index: *index, term: *term, data });
                }
            }
            while g.tail.front().is_some_and(|e| e.index <= g.commit) {
                let Some(e) = g.tail.pop_front() else { break };
                g.applied = e.index;
                g.applied_term = e.term;
                self.said.push((key, Said::Apply(e)));
            }
        }
        if !end {
            return;
        }
        let Some(r) = self.restoring.pop_front() else { return };
        let Some(resource) = r.resource else { return };
        for (group, g) in (0u16..).zip(r.groups).filter(|(g, _)| r.held[ix(u32::from(*g))]) {
            let key = (resource, group);
            let tail: Vec<pb::Entry> = g
                .tail
                .iter()
                .map(|e| pb::Entry { term: Some(e.term), index: Some(e.index), r#type: None, data: e.data.clone() })
                .collect();
            let hard = pb::HardState { term: Some(g.term), vote: Some(g.vote), commit: Some(g.commit) };
            // A log that holds a batch holds its first entry: its gate is open.
            if g.batch {
                self.gated.retain(|k| *k != key);
            }
            let voters = if self.gated.contains(&key) { &[][..] } else { &self.voters };
            let log = Log::restored(voters, (g.applied, g.applied_term), hard, &tail);
            self.start(key, log, g.applied);
            if let Some(c) = self.copies.get_mut(&key) {
                c.batched = g.batch;
            }
            self.said.push((key, Said::Leader { term: g.term, leader: None }));
            self.said.push((key, Said::Committed { index: g.commit }));
            self.drain(key);
        }
    }

    /// A resource's copies go, with the answers they owe.
    pub(crate) fn close(&mut self, resource: [u8; 16]) {
        self.copies.retain(|k, _| k.0 != resource);
        self.gated.retain(|k| k.0 != resource);
        self.owed.retain(|o| o.0 .0 != resource);
        self.founding.retain(|k| k.0 != resource);
        for t in &mut self.turns {
            t.retain(|k| k.0 != resource);
        }
        for r in self.restoring.iter_mut().filter(|r| r.resource == Some(resource)) {
            r.resource = None;
        }
        self.held.retain(|h| h.key.0 != resource);
        self.applied.retain(|a| a.0 .0 != resource);
        self.said.retain(|s| s.0 .0 != resource);
        self.quiet_close(resource);
    }

    /// A tick at steady time `now` (milliseconds): each copy takes one Raft
    /// tick for each time its turn came round since the last, once each
    /// whole `tick_ms`, at most an election timeout's worth; the life's
    /// first `Tick` gives none. Then the floor of each copy stirred, as at
    /// every tick after the first.
    ///
    /// The first turn falls at each whole `tick_ms`, the others evenly
    /// between, so a thread's many copies do not all take their Raft tick
    /// in one step, which every other input would wait for (spec/SHELL.md
    /// 2.15).
    pub(crate) fn tick(&mut self, now: u64) {
        self.quiet_now(now);
        let Some(last) = self.ticked else {
            self.ticked = Some(now);
            return;
        };
        let len = self.dials.tick_ms.max(1);
        let n = now.saturating_sub(last) / len;
        let turns = len64(&self.turns);
        // Turns since `last`: turn t falls at each one that leaves t over
        // the count of turns; `before` of them passed at ticks before.
        // A time before the last tick's passes none.
        let before = self.passed;
        let by = (now.saturating_sub(last) * turns / len).max(before);
        if n > ELECTION_TICK {
            (self.ticked, self.passed) = (Some(now), 0);
        } else {
            (self.ticked, self.passed) = (Some(last + n * len), by - n * turns);
        }
        // A quiet copy whose due has passed takes its look first.
        self.looks();
        for t in 0..turns {
            let round = |upto: u64| (upto + turns - t) / turns;
            let due = if n > ELECTION_TICK { ELECTION_TICK } else { (round(by) - round(before)).min(ELECTION_TICK) };
            if due == 0 {
                continue;
            }
            let keys = core::mem::take(&mut self.turns[ix64(t)]);
            for &key in &keys {
                if let Some(c) = self.copies.get_mut(&key) {
                    for _ in 0..due {
                        // Raft clears a voter's recent activity only
                        // inside a tick, so a look before each one misses
                        // no answer.
                        c.heard();
                        c.node.tick();
                        c.ticks += 1;
                    }
                }
                self.drain(key);
                self.feed(key, In::Tick(due));
            }
            self.turns[ix64(t)] = keys;
        }
        // What the quiet copies made, and their turns, before the floors.
        self.made();
        // The floor at every tick, whether or not a Raft tick went by.
        self.floors();
    }

    /// At a tick, each copy's floor, and the read-backs its voters wait on
    /// (spec/SHELL.md 2.6, "The log in memory" and "Read-backs").
    ///
    /// The floor is the lowest of the copy's applied index and, on a
    /// leader, each voter's match (a voter that is down keeps its last).
    /// Past the memory cap it rises above the slowest match, never above
    /// the applied index nor above a pinned voter's next index less one.
    /// A leader asks a read-back for each voter the port counts recently
    /// active whose next index less one is below the floor and which has
    /// no read in flight: from that index, never from 0, up to the floor.
    /// The voter is pinned at the floor it was first asked at, until its
    /// match passes it, or until, at a floor where it is not recently
    /// active, Node has not seen it so for more than an election timeout
    /// of Raft ticks: the first floor after the check at which Raft itself
    /// counts it not active (2.6, "A pin's release, fixed"). A copy that
    /// stops leading lets every pin go.
    ///
    /// Only the copies stirred since the last floors are looked at, in key
    /// order: all a floor reads moves in a drain, which every message,
    /// proposal and Raft tick ends in, or in a read-back's answer. So a
    /// quiet copy costs this nothing between two Raft ticks.
    fn floors(&mut self) {
        let me = self.id();
        let cap = self.dials.memory_cap;
        let mut keys = core::mem::take(&mut self.stirred);
        // A copy closed and opened again since may be here twice.
        keys.sort_unstable();
        keys.dedup();
        for &key in &keys {
            let Some(c) = self.copies.get_mut(&key) else { continue };
            c.stirred = false;
            let applied = c.node.basic_status().applied;
            let mut progress = Vec::new();
            if c.lt.is_some() {
                c.node.with_progress(|id, _, pr| {
                    if id != me {
                        progress.push((id, pr.match_, pr.next, pr.recent_active));
                    }
                });
            } else {
                c.matches.clear();
                c.pins.clear();
            }
            let mut pinned = u64::MAX;
            for &(id, m, next, active) in &progress {
                let kept = c.matches.entry(id).or_insert(m);
                *kept = (*kept).max(m);
                if let Some(pin) = c.pins.get_mut(&id) {
                    if active {
                        pin.heard = c.ticks;
                    }
                    if m >= pin.at || c.ticks - pin.heard > ELECTION_TICK {
                        c.pins.remove(&id);
                    }
                }
                if c.pins.contains_key(&id) {
                    pinned = pinned.min(next.saturating_sub(1));
                }
            }
            let slowest = c.matches.values().copied().min().unwrap_or(u64::MAX);
            let mut floor = applied.min(slowest).min(pinned).max(c.log.first() - 1);
            let top = applied.min(pinned);
            let mut kept = c.log.bytes();
            let at = c.log.first();
            for i in at..=floor {
                kept -= c.log.bytes_at(i);
            }
            while floor < top && kept > cap {
                floor += 1;
                kept -= c.log.bytes_at(floor);
            }
            c.log.raise(floor);
            let floor = c.log.first() - 1;
            for &(id, _, next, active) in &progress {
                if !active || next.saturating_sub(1) >= floor || c.asked.contains_key(&id) {
                    continue;
                }
                let Some(voter) = peers::number(&self.numbers, &self.peers, id) else {
                    continue;
                };
                let first = next.saturating_sub(1).max(1);
                c.asked.insert(id, floor);
                c.pins.entry(id).or_insert(Pin { at: floor, heard: c.ticks });
                let group = Group { resource: key.0, group: key.1 };
                self.backs.push(Back { group, voter, first, last: floor });
            }
        }
        #[cfg(feature = "tally")]
        for (key, c) in &mut self.copies {
            let now = c.reads();
            if keys.binary_search(key).is_ok() {
                c.floored = now;
            }
            assert!(c.floored == now, "kernel: the floor of {key:?} may move, and nothing noted its copy");
        }
        keys.clear();
        self.stirred = keys;
    }

    /// A read-back's answer: the entries of `key` from `first` on. It ends
    /// the read in flight whose last index it ends at, taken or not. When
    /// it reaches the floor and adds entries below it, they go in below
    /// the floor, which falls to `first`: of that entry only its term is
    /// kept, but an answer from index 1 is kept whole, over the log's
    /// start (index 0, term 0). An answer for a copy that is gone, or one
    /// that does not reach the floor or adds nothing below it, changes
    /// nothing; the next tick asks again for what a voter still lacks.
    pub(crate) fn back(&mut self, key: Key, first: u64, entries: &[Entry<'_>]) {
        let Some(c) = self.copies.get_mut(&key) else { return };
        let Some(head) = entries.first() else { return };
        let last = first + len64(entries) - 1;
        c.asked.retain(|_, l| *l != last);
        c.stir(key, &mut self.stirred);
        let floor = c.log.first() - 1;
        let base = if first == 1 { (0, 0) } else { (first, head.term) };
        if base.0 >= floor || last < floor {
            return;
        }
        let es: Vec<pb::Entry> = entries
            .iter()
            .map(|e| pb::Entry {
                term: Some(e.term),
                index: Some(e.index),
                r#type: None,
                data: (!e.data.is_empty()).then(|| pb::Data::from(e.data.to_vec())),
            })
            .collect();
        c.log.below(base, &es);
    }

    /// The first index a copy holds whole, and its last: a view for tests.
    pub(crate) fn kept(&self, key: Key) -> Option<(u64, u64)> {
        self.copies.get(&key).map(|c| (c.log.first(), c.log.last()))
    }

    /// A copy as its Raft and Node know it: a view for tests and worlds.
    pub(crate) fn view(&self, key: Key) -> Option<CopyView> {
        let c = self.copies.get(&key)?;
        let st = c.node.basic_status();
        Some(CopyView {
            term: st.hard_state.get_term(),
            leader: self.server(st.soft_state.lead),
            leads: st.soft_state.raft_state == StateType::StateLeader,
            commit: st.hard_state.get_commit(),
            applied: c.applied,
            told: c.known,
        })
    }

    /// How many entries it gave Node to apply, of every copy.
    pub(crate) const fn given(&self) -> u64 {
        self.given
    }

    /// How many Raft ticks a copy took since it opened.
    pub(crate) fn ticks(&self, key: Key) -> Option<u64> {
        self.copies.get(&key).map(|c| c.ticks)
    }

    /// Every copy as [`Drive::view`] gives it, in key order: a view for
    /// tests and replays.
    pub(crate) fn views(&self) -> impl Iterator<Item = (Key, CopyView)> + '_ {
        self.copies.keys().filter_map(|k| self.view(*k).map(|v| (*k, v)))
    }

    /// The durable mark: the chain number of the last row a flush covers
    /// (call 4's journal row, SHAPES 10.5).
    pub(crate) fn durable_mark(&self) -> u64 {
        self.durable
    }

    /// The batches the copy `key` holds whole in its log, for the judge
    /// through the door (DESIGN 2.5); none for a copy not here.
    pub(crate) fn held(&self, key: Key) -> Option<log::View<'_>> {
        self.copies.get(&key).map(|c| c.log.view())
    }

    /// A batch Node sealed for a group: Raft takes it, or drops it, which
    /// Node hears as `Dropped` with Raft's transfer target and the tail
    /// past the applied index.
    pub(crate) fn propose(&mut self, key: Key, batch: Vec<u8>) {
        #[cfg(feature = "tally")]
        if let Some(done) = &mut self.done {
            done.push(Done::Sealed { group: key, batch: batch.clone() });
        }
        self.feed(key, In::Write);
        let Some(c) = self.copies.get_mut(&key) else { return };
        match c.node.propose(Some(batch)) {
            Ok(()) => c.proposed = true,
            Err(Error::ProposalDropped) => {
                let t = c.node.basic_status().lead_transferee;
                let tail = owned(&c.log.from(c.applied + 1));
                let target = self.server(t);
                self.said.push((key, Said::Dropped { target, tail }));
            }
            Err(e) => panic!("kernel: a proposal failed: {e:?}"),
        }
        self.drain(key);
    }

    /// A read index for fresh point `point`: its context is the life's tag,
    /// then the point.
    pub(crate) fn read_index(&mut self, key: Key, point: u64) {
        self.feed(key, In::Write);
        let Some(c) = self.copies.get_mut(&key) else { return };
        c.reading += 1;
        let mut ctx = Vec::with_capacity(16);
        ctx.extend_from_slice(&self.life);
        ctx.extend_from_slice(&point.to_le_bytes());
        c.node.read_index(Some(ctx));
        self.drain(key);
    }

    /// A Raft message from a peer about `group`. One for a group with no
    /// copy here is dropped: a peer may open a resource first. A message
    /// Raft refuses is dropped, as etcd's loop drops it.
    pub(crate) fn step(&mut self, key: Key, m: pb::Message) {
        if self.unasked(&m) {
            return;
        }
        self.quiet_steps(key, &m);
        let Some(c) = self.copies.get_mut(&key) else { return };
        // A follower's read index keeps a leader busy until Raft answers it
        // (spec/HEAL.md 2.9, "What Node does").
        if m.get_type() == pb::MsgReadIndex && c.lt.is_some() {
            c.reading += 1;
        }
        let _ = c.node.step(m);
        self.drain(key);
    }

    /// The durable mark reached chain number `chain`: each answer it was
    /// waiting for goes, in order.
    ///
    /// # Panics
    /// When the mark falls, or names a row not handed out: the caller's
    /// fault.
    pub(crate) fn durable(&mut self, chain: u64) {
        assert!(
            chain >= self.durable && chain < self.next,
            "kernel: a durable mark of {chain}, below the last ({}) or past the last row handed out ({}), is the \
             caller's fault (spec/SHELL.md 2.6)",
            self.durable,
            self.next.saturating_sub(1)
        );
        self.durable = chain;
        let mut touched = core::mem::take(&mut self.touched);
        self.release(&mut touched, None);
        for &key in &touched {
            self.drain(key);
        }
        touched.clear();
        self.touched = touched;
    }

    /// Every answer whose mark the durable mark reached, in order: an
    /// answer to Raft itself steps back in, each other goes to its peer.
    /// Each copy stepped, but `but`, is added to `touched` once, to drain.
    fn release(&mut self, touched: &mut Vec<Key>, but: Option<Key>) {
        let id = self.id();
        while self.held.front().is_some_and(|h| h.mark <= self.durable) {
            let Some(h) = self.held.pop_front() else { break };
            if h.m.get_to() == id {
                if let Some(c) = self.copies.get_mut(&h.key) {
                    let _ = c.node.step(h.m);
                    if Some(h.key) != but && !touched.contains(&h.key) {
                        touched.push(h.key);
                    }
                }
            } else {
                self.send(h.key, &h.m, true);
            }
        }
    }

    /// The answers to the applies Node made since the last call step back
    /// in. Gives whether there were any.
    pub(crate) fn applied(&mut self) -> bool {
        if self.applied.is_empty() {
            return false;
        }
        // A drain below may add answers: they go to the other list.
        let mut now = core::mem::take(&mut self.stepping);
        core::mem::swap(&mut now, &mut self.applied);
        for (key, m) in now.drain(..) {
            if let Some(c) = self.copies.get_mut(&key) {
                let _ = c.node.step(m);
            }
            self.drain(key);
        }
        self.stepping = now;
        true
    }

    /// A message to a peer, as its verb; dropped when it names no server
    /// of the cluster or has no verb, or when the copy's `Quiet` drops it,
    /// asked only if the copy may be quiet (`hushed`).
    fn send(&mut self, key: Key, m: &pb::Message, hushed: bool) {
        if m.get_type() == pb::MsgReadIndexResp {
            if let Some(c) = self.copies.get_mut(&key) {
                c.reading = c.reading.saturating_sub(1);
            }
        }
        let Some(to) = self.server(m.get_to()).filter(|_| !hushed || self.quiet_sends(key, m)) else { return };
        let at = self.sent.len();
        if verbs::put(&mut self.sent, Group { resource: key.0, group: key.1 }, m) {
            let len = u32::try_from(self.sent.len() - at).expect("kernel: a verb is shorter than 4 GiB");
            self.sends.push((to, len));
        }
    }

    /// Every `Ready` of a copy, handled as the port asks, and of each copy
    /// an answer released meanwhile stepped.
    fn drain(&mut self, key: Key) {
        let mut work = core::mem::take(&mut self.work);
        work.push(key);
        while let Some(key) = work.pop() {
            while self.ready(key) {
                self.release(&mut work, Some(key));
            }
        }
        self.work = work;
    }

    /// One `Ready` of a copy, if it has one, in the door's order of facts.
    fn ready(&mut self, key: Key) -> bool {
        let Some(c) = self.copies.get_mut(&key) else { return false };
        c.stir(key, &mut self.stirred);
        if !c.node.has_ready() {
            return false;
        }
        // The kept `Ready`, out of the drive while its messages are handed
        // on, and back with its room at the end.
        let mut rd = core::mem::take(&mut self.rd);
        c.node.ready_into(&mut rd);
        let st = c.node.basic_status();
        let term = st.hard_state.get_term();
        let leads = st.soft_state.raft_state == StateType::StateLeader;
        if c.lt.is_some() && (!leads || c.lt != Some(term)) {
            c.lt = None;
            c.proposed = false;
            c.reading = 0;
            self.said.push((key, Said::Lost));
        }
        let mut gained = false;
        if leads && c.lt.is_none() {
            let tail = owned(&c.log.from(c.applied + 1));
            self.said.push((key, Said::Gained { term, tail }));
            c.lt = Some(term);
            c.reading = 0;
            gained = true;
        }
        let lead = st.soft_state.lead;
        let leader = self.server(lead);
        let c = self.copies.get_mut(&key).expect("kernel: the copy is here");
        if (term, leader) != c.known {
            c.known = (term, leader);
            self.said.push((key, Said::Leader { term, leader }));
        }
        // A copy awake here stays so through its messages: a send only wakes.
        let hushed = !c.quiet.ticks();
        let mut apply = None;
        for m in rd.messages.drain(..) {
            match m.get_type() {
                pb::MsgStorageAppend => self.append(key, m, rd.must_sync),
                pb::MsgStorageApply => apply = Some(m),
                _ => self.send(key, &m, hushed),
            }
        }
        let c = self.copies.get_mut(&key).expect("kernel: the copy is here");
        let commit = c.node.basic_status().hard_state.get_commit();
        if commit > c.commit {
            c.commit = commit;
            self.said.push((key, Said::Committed { index: commit }));
        }
        if let Some(mut m) = apply {
            for e in &m.entries {
                assert!(e.get_type() == pb::EntryNormal, "kernel: no member change is proposed yet (2.6)");
                assert_eq!(e.get_index(), c.applied + 1, "kernel: committed entries come in order");
                c.applied = e.get_index();
                c.batched |= e.data.as_ref().is_some_and(|d| !d.is_empty());
                self.given += 1;
                self.said.push((key, Said::Apply(own(e))));
            }
            self.applied.extend(m.responses.drain(..).map(|r| (key, r)));
        }
        // Read states after the entries applied, so one already applied
        // is reached at once; one of another life is dropped.
        for rs in &rd.read_states {
            let ctx = rs.request_ctx.as_slice();
            let (Some(life), Some(point)) = (ctx.get(..8), ctx.get(8..16)) else { continue };
            if len64(ctx) != 16 || life != self.life {
                continue;
            }
            let mut p = [0; 8];
            p.copy_from_slice(point);
            if let Some(c) = self.copies.get_mut(&key) {
                c.reading = c.reading.saturating_sub(1);
            }
            self.said.push((key, Said::Read { index: rs.index, point: u64::from_le_bytes(p) }));
        }
        if gained && self.dials.transfer.is_some() {
            self.owed.retain(|o| o.0 != key);
            self.owed.push((key, 0));
        }
        self.transfer(key);
        self.rd = rd;
        true
    }

    /// A test's transfer: a copy that gains the dial's group hands it on,
    /// while it leads and no transfer runs. A home copy that founds waits
    /// for its first batch, since a copy that holds none takes no voters
    /// and cannot take the lead (HEAL 2.3, "The first entry"); each tries
    /// up to three times, as the copy it goes to may not have applied it.
    fn transfer(&mut self, key: Key) {
        let Some(at) = self.owed.iter().position(|o| o.0 == key) else { return };
        let Some((group, to)) = self.dials.transfer else { return };
        // The voters come in `hosts`' order, so its place names the peer.
        let id = self.voters.get(ix(to)).copied();
        let me = self.id();
        let c = self.copies.get_mut(&key).filter(|c| c.lt.is_some());
        let (Some(c), Some(id)) = (c, id) else {
            self.owed.swap_remove(at);
            return;
        };
        if (key.1 != group && group != Dials::EVERY_GROUP) || id == me || self.owed[at].1 >= 3 {
            self.owed.swap_remove(at);
            return;
        }
        if c.node.basic_status().lead_transferee == 0 && (c.batched || !self.founding.contains(&key)) {
            self.owed[at].1 += 1;
            c.node.transfer_leader(id);
        }
    }

    /// A storage append: its rows go out (a cut first if its entries
    /// replace a tail, one row an entry, then the hard state), the log
    /// takes them, and its answers wait for the durable mark.
    fn append(&mut self, key: Key, m: pb::Message, must_sync: bool) {
        assert!(
            m.snapshot.as_ref().is_none_or(|s| s.get_metadata_index() == 0),
            "kernel: the storage gives no snapshot yet, so Raft hands none to save (2.6)"
        );
        let group = Group { resource: key.0, group: key.1 };
        let before = self.next;
        let c = self.copies.get_mut(&key).expect("kernel: the copy is here");
        if let Some(first) = m.entries.first().map(pb::Entry::get_index) {
            // `journal.7`: a follower writes the cut row before the entries
            // that replace its tail (spec/SHELL.md 2.5). Off, it goes
            // after them.
            let cut = (first <= c.log.last()).then_some(first);
            let early = rule!("journal.7", true, off = false);
            if let Some(from) = cut.filter(|_| early) {
                self.rows.push(Row { chain: self.next, group, body: RowBody::Cut { from } });
                self.next += 1;
                self.said.push((key, Said::Cut { from }));
            }
            for e in &m.entries {
                // The row's own bytes, copied from the entry's handle: a row
                // goes to the journal's thread, and a handle (an `Rc`) cannot
                // (spec/SHELL.md 2.6).
                let batch = e.get_data().to_vec();
                let body = RowBody::Entry { index: e.get_index(), term: e.get_term(), batch };
                self.rows.push(Row { chain: self.next, group, body });
                self.next += 1;
            }
            if let Some(from) = cut.filter(|_| !early) {
                self.rows.push(Row { chain: self.next, group, body: RowBody::Cut { from } });
                self.next += 1;
                self.said.push((key, Said::Cut { from }));
            }
            c.log.append(&m.entries);
            if c.proposed {
                let term = c.lt.unwrap_or(0);
                let mine = |e: &&pb::Entry| e.get_term() == term && e.data.as_ref().is_some_and(|d| !d.is_empty());
                if let Some(e) = m.entries.iter().find(mine) {
                    self.said.push((key, Said::Appended { index: e.get_index(), term: e.get_term() }));
                    c.proposed = false;
                }
            }
        }
        // Raft sets the three together, or none (etcd's raft.proto).
        if m.term.is_some() || m.vote.is_some() || m.commit.is_some() {
            let hs = pb::HardState { term: m.term, vote: m.vote, commit: m.commit };
            let body = RowBody::Hard { term: hs.get_term(), vote: hs.get_vote(), commit: hs.get_commit() };
            c.log.hard(hs);
            self.rows.push(Row { chain: self.next, group, body });
            self.next += 1;
        }
        if self.next > before {
            *self.wrote.entry(key.0).or_default() += self.next - before;
        }
        if must_sync && self.next > before {
            self.needs = self.next - 1;
            self.flush = true;
        }
        let mark = self.needs;
        for r in m.responses {
            self.held.push_back(Held { mark, key, m: r });
        }
    }
}

/// With the tally: what Node's steps did in their order,
/// for the world's `after-lapse` monitor (spec/SHELL.md 5.1).
#[cfg(feature = "tally")]
impl crate::Node {
    /// From now on, this life keeps what each step does, in order, for
    /// [`crate::Node::take_done`]. Without it nothing is kept, so a
    /// server's room is as it was.
    pub fn keep_done(&mut self) {
        if let Some(d) = self.drive.as_mut() {
            d.done.get_or_insert_with(Vec::new);
        }
    }

    /// What the steps did since the last take, in the order Node did it:
    /// each batch sealed, each entry applied and each gain taken. Empty
    /// unless [`crate::Node::keep_done`] was asked.
    pub fn take_done(&mut self) -> Vec<Done> {
        self.drive.as_mut().and_then(|d| d.done.as_mut()).map(core::mem::take).unwrap_or_default()
    }
}

/// An entry, its handle shared.
fn own(e: &pb::Entry) -> Owned {
    Owned { index: e.get_index(), term: e.get_term(), data: e.data.clone().filter(|d| !d.is_empty()) }
}

/// Entries, owned.
fn owned(es: &[pb::Entry]) -> Vec<Owned> {
    es.iter().map(own).collect()
}
