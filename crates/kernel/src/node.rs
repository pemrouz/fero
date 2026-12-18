//! Node: a server's kernel state above its groups (server/DESIGN.md 2.5,
//! as built at S3a and S3b).
//!
//! [`Node::step`] is the one way in. It puts the input on the tape whole
//! first (`input-recorder.1`), then runs Node's code, then folds the
//! step's effects into the tape's digest (spec/RECORDER.md 2.1).
//!
//! Node's code: the links and the frames (`link.rs`); the routing of asks
//! and the answers out (`route.rs`); the relays (`relay.rs`); the line's
//! calls (`line.rs`); `flow`, the live link's server half, which Node owns
//! and feeds since S3f (`live.rs`); and here, the Raft facts into groups,
//! the seal at each step's end and the wake. An input whose code is not
//! built yet panics after its record, naming the step that builds it, as
//! the door does.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::Member;
use wire::num::ix;
use wire::slot::fnv1a64;
use wire::tape::{Event, Group as TapeGroup};

use crate::chunks::Chunks;
use crate::consensus::{Back, Consensus, Drive, Restore, Row, Said};
use crate::effect::Effects;
use crate::fresh::Point;
use crate::group::Group;
use crate::input::{Entry, GroupOpts, Input};
use crate::line::LineCall;
use crate::link::{self, Asks, Links};
use crate::live::{Feed, FlowFault, Out};
use crate::relay::Relays;
use crate::sessions::Sessions;
use crate::tape::Tape;
use crate::time::Readings;

/// What Node is, given once when it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeOpts<'a> {
    /// The project's name, which a peer's `HELLO` must name.
    pub project: &'a str,
    /// This server's member id.
    pub member: [u8; 16],
    /// 16 bytes for this life's `HELLO` nonces: under a world the life's
    /// seed, in 1b bytes the shell reads from a random source once a life.
    pub seed: [u8; 16],
    /// The cluster's servers, in the order of their server numbers: a
    /// server's number is its place here, the number a `moved` and a
    /// `Dropped` target name. This server's member id is among them. In 1a
    /// every server holds every group (server/DESIGN.md 2.4).
    pub members: &'a [Member<'a>],
    /// `flow`'s dials (server/DESIGN.md 2.11, as built at S3f): the world
    /// gives `flow::Dials::default()`; a test gives smaller caps.
    pub dials: flow::Dials,
    /// How long a fresh point may wait for its read indexes, in
    /// milliseconds of the steady clock (server/DESIGN.md 2.13, as built at
    /// S5c): the world gives 20, two election timeouts.
    pub fresh_ms: u64,
    /// How long a lease in `#sessions` lasts past its writer time, and how
    /// long a new leader of a `#sessions` group waits before its first
    /// lapse, in milliseconds (server/DESIGN.md 2.12, S5b's pick 4): the
    /// world gives 1,500, its clients' span, and 10, its Raft's election
    /// timeout.
    pub session_ms: u64,
    pub election_ms: u64,
    /// Who drives the groups' Raft (spec/SHELL.md 2.6, as built at H4b):
    /// the world, outside Node, stepping its facts in (`Outside`, 1a's
    /// door, which the world and every test before H4b give), or Node's
    /// own copies (`Inside`).
    pub consensus: Consensus,
}

/// One input to Node, through [`Node::step`]. Each is one tape event
/// (SHAPES 10.4).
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
    /// Tape 4: the durable mark, under `Inside` (spec/SHELL.md 2.6, as
    /// built at H4b): the last chain number of the rows Node handed out
    /// that a flush covers.
    Durable {
        /// The chain number.
        chain: u64,
    },
    /// Tape 21, form 4: a read-back's answer, under `Inside` (spec/SHELL.md
    /// 2.6, as built at H4b): a group's entries from `first` on, each with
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
    /// Tape 6: one piece of a reopen's restore, under `Inside`
    /// (spec/SHELL.md 2.6, "H4b's review fixes"): every row of the journal
    /// from chain number `first` to `last`, as the journal holds them;
    /// `end` on the restore's last piece. Boot's input at H6.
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
    /// Tape 18: a Raft fact about one group, 1a's stand-in for Raft in Node.
    Raft {
        /// The group's resource id.
        resource: [u8; 16],
        /// The group's number in its resource.
        group: u16,
        /// The fact.
        fact: Fact<'a>,
    },
    /// Tape 8, 11 to 15, 19 and 22: a call over the line.
    Line(LineCall<'a>),
    /// Tape 23: go on, under `Inside` with the apply's piece on
    /// (spec/SHELL.md 2.8, "The hop's cuts, before H8"): the step before
    /// said [`NodeOut::more`], and this one steps Raft's answers to the
    /// applies held, so the copies hand out their next piece, and applies
    /// it. With nothing held it does nothing.
    GoOn,
    /// Tape 21: a read of a group's log for a local reader below the ring,
    /// from outside the kernel (server/DESIGN.md 2.11, as built at S3f).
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
    /// slot's position at the cut below it, as `(slot, sequence)`, the
    /// slots rising and each below 4,096; none when the log was never cut.
    From {
        /// The log's first kept index.
        first: u64,
        /// The cut's positions.
        cut: &'a [(u16, u64)],
    },
    /// One committed entry (`Past`): its index, its bytes (empty for
    /// Raft's own entry at a new term) and its batch's chain number in the
    /// stand-in journal, any number when it holds none.
    Past {
        /// The entry's index.
        index: u64,
        /// Its bytes.
        batch: &'a [u8],
        /// Its batch's chain number.
        chain: u64,
    },
}

/// A Raft fact (SHAPES 10.4's kind 18). An entry whose bytes are not empty
/// holds a batch; an empty one is Raft's own entry at a new term. `first`
/// is the stand-in journal's chain number of the fact's first batch: its
/// batches are the rows from `first` on, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact<'a> {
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
        /// Its batch's chain number; any number when it holds none.
        first: u64,
    },
    /// This copy leads in `term`, with the log past the applied index.
    Gained {
        /// The term.
        term: u64,
        /// The tail.
        tail: &'a [Entry<'a>],
        /// The chain number of the tail's first batch.
        first: u64,
    },
    /// This copy no longer leads.
    Lost,
    /// Raft dropped the batch just sealed; the tail that remains.
    Dropped {
        /// The server a leader transfer goes to, if Raft names one.
        target: Option<u32>,
        /// The tail.
        tail: &'a [Entry<'a>],
        /// The chain number of the tail's first batch.
        first: u64,
    },
    /// The log from index `from` on is cut.
    Cut {
        /// The first index cut.
        from: u64,
    },
    /// The leader this copy's Raft now knows, and the term (SHAPES 10.4's
    /// fact code 8), given whenever either changes. It stays in Node: no
    /// group's door takes it (server/DESIGN.md 2.5, "The leader known").
    Leader {
        /// The term.
        term: u64,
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
    /// Under `Inside`, the rows for the journal, in chain number order
    /// (spec/SHELL.md 2.6, as built at H4b).
    pub rows: Vec<Row>,
    /// Under `Inside`, whether a row of this step needs a flush.
    pub flush: bool,
    /// Under `Inside`, the read-backs asked of the journal.
    pub backs: Vec<Back>,
    /// Under `Inside`, the restores asked of the journal, one a reopen of
    /// a resource whose copies handed out a row in this life
    /// (spec/SHELL.md 2.6, "H4b's review fixes").
    pub restores: Vec<Restore>,
    /// Under `Inside` with the apply's piece on, whether an apply waits
    /// in pieces: the caller steps [`NodeIn::GoOn`] next, after any line
    /// call that waits (spec/SHELL.md 2.8, "The hop's cuts, before H8").
    pub more: bool,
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
        self.more = false;
    }
}

/// Every server group's slot count: SHAPES 2's 4,096 (server/DESIGN.md
/// 2.4).
pub(crate) const SLOTS: u32 = 4096;

/// Where a resource's two groups split its slots: group 0 holds the slots
/// below, group 1 the rest (server/DESIGN.md 2.4).
pub(crate) const SPLIT: u32 = 2048;

/// Bit 31 of a link's number inside Node: a local link, the line's, whose
/// answers go up as kind 9 items, not on a socket (server/DESIGN.md 2.10,
/// as built at S5a). A socket's link is numbered below it.
pub(crate) const LOCAL: u32 = 1 << 31;

/// One server of the cluster, as Node keeps it.
#[derive(Debug)]
pub(crate) struct Server {
    /// Its peer id.
    pub(crate) peer: u64,
    /// Its member id.
    pub(crate) id: [u8; 16],
    /// Its address.
    pub(crate) address: String,
}

/// One group of an open resource, and what Node keeps beside it.
#[derive(Debug)]
pub(crate) struct Held {
    /// The group.
    pub(crate) g: Group,
    /// The term this copy leads in, from `Gained` to `Lost`.
    pub(crate) term: Option<u64>,
    /// Whether a sealed batch waits for its `Appended`.
    pub(crate) waits: bool,
    /// The last commit index Raft gave.
    pub(crate) commit: Option<u64>,
    /// Whether an apply made a notice since the last take.
    pub(crate) made: bool,
    /// The server known to lead the group, by its number.
    pub(crate) leader: Option<u32>,
    /// Who leads next, as said since the gain, by a `Dropped`'s target or
    /// a leader fact: the leader known once this copy loses.
    pub(crate) target: Option<u32>,
    /// Whether a leader fact has come for the group in this life: from
    /// then on Raft's word wins over a relayed one.
    pub(crate) heard: bool,
    /// The last term a `Gained` or a leader fact gave; a leader fact's
    /// term never falls below it.
    pub(crate) raft_term: Option<u64>,
    /// The index the life's first `Committed` named: once it is applied,
    /// `flow` is told the group is loaded.
    pub(crate) loads: Option<u64>,
    /// Whether `flow` was told so.
    pub(crate) loaded: bool,
}

/// One open resource: its id, its name, its two groups over one `Chunks`,
/// and whether its kind 10 item was queued.
#[derive(Debug)]
pub(crate) struct Resource {
    pub(crate) id: [u8; 16],
    pub(crate) name: String,
    pub(crate) chunks: Chunks,
    pub(crate) groups: [Held; 2],
    pub(crate) opened: bool,
}

impl Resource {
    /// Whether both groups are held and applied and the kind 10 item is not
    /// queued yet (`open.2`'s Rust half).
    pub(crate) fn ready(&self) -> bool {
        !self.opened && self.groups.iter().all(|h| h.commit.is_some_and(|c| h.g.applied() >= c))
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
    pub(crate) seed: [u8; 16],
    pub(crate) links: Links,
    /// The cluster, in server number order.
    pub(crate) cluster: Vec<Server>,
    /// The cluster's server numbers in rising peer id: the order of a
    /// group's members in a resource check's answer (SHAPES 7.5 field 12).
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
    /// The items gathered at a take, and how many of their bytes went.
    pub(crate) items: Vec<u8>,
    pub(crate) handed: u64,
    /// Where each entry of a gathered kind 7 or kind 8 item starts in
    /// `items`, in order, so a take whose first item is one of them and
    /// does not fit can give it in parts (spec/SHELL.md 2.8, "A resource's
    /// notices told in parts"). Kept with its room.
    pub(crate) cuts: Vec<u64>,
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
    /// The items of kinds 1 and 11 waiting for a take, in the order made.
    pub(crate) local: Vec<u8>,
    /// The kind 9 items waiting for a take, the answers to own asks, in the
    /// order made (since S5a).
    pub(crate) answered: Vec<u8>,
    /// The kind 9 items in `answered` that answer a run's handed-in
    /// write: its resource, and where it starts and ends there, in order.
    pub(crate) hand_marks: Vec<(u64, u64, u64)>,
    /// Each call judged at a group this copy leads and not yet handed up
    /// nor answered: its resource and its whole `ASK` message, by its link
    /// and ask number (since S7a).
    pub(crate) ups: BTreeMap<(u32, u64), (u64, Vec<u8>)>,
    /// The calls a take handed out of their groups that wait to go up as
    /// kind 2, each its resource, its link, its ask number and its
    /// message, in the order taken: they go once their resource's kind 10
    /// has gone, and an answer that leaves first takes one out (since
    /// S7a).
    pub(crate) going: Vec<(u64, u32, u64, Vec<u8>)>,
    /// Each root call taken and not yet answered: its resource, and
    /// whether its answer owes field 12, by its link and ask number. No
    /// group holds it; its end comes as a hand-in of group "none" (since
    /// S7b).
    pub(crate) roots: BTreeMap<(u32, u64), (u64, bool)>,
    /// N18's off form alone: batches to copy at the take, by their place.
    pub(crate) later: Vec<(u64, flow::RingAt)>,
    /// What each link was handed, and where `flow`'s bytes lie in it.
    pub(crate) outs: BTreeMap<u32, Out>,
    /// The open fresh points, by number; the next number, from 1; the
    /// points ended and not yet gathered by a take, in the order they
    /// ended, each its resource's number, its own and whether it was
    /// reached; and how long a point may wait (since S5c).
    pub(crate) points: BTreeMap<u64, Point>,
    pub(crate) point_next: u64,
    pub(crate) ended: Vec<(u64, u64, bool)>,
    pub(crate) fresh_ms: u64,
    /// Under `Inside`, Node's own Raft: a copy a group (since H4b).
    pub(crate) drive: Option<Drive>,
    /// Under `Inside`, each member's last clock reading (since H4b).
    pub(crate) readings: Readings,
    /// `#sessions`' leader half: the lease tables, the lapse writer and
    /// the sessions lapsed (since S5b).
    pub(crate) sessions: Sessions,
}

impl Node {
    /// A new Node, with no link up and no resource open.
    ///
    /// # Panics
    /// When `o.members` does not hold this server's member id, or holds a
    /// member id or a peer id twice.
    #[must_use]
    pub fn new(o: &NodeOpts<'_>) -> Node {
        let cluster: Vec<Server> =
            o.members.iter().map(|m| Server { peer: m.peer, id: m.id, address: String::from(m.address) }).collect();
        let count = u32::try_from(cluster.len()).expect("kernel: a cluster of fewer than 2^32 servers");
        let me = (0..count)
            .find(|&n| cluster[ix(n)].id == o.member)
            .expect("kernel: NodeOpts.members holds this server's member id (server/DESIGN.md 2.5)");
        let mut by_peer: Vec<u32> = (0..count).collect();
        by_peer.sort_by_key(|&n| cluster[ix(n)].peer);
        for (k, pair) in by_peer.windows(2).enumerate() {
            let (a, b) = (&cluster[ix(pair[0])], &cluster[ix(pair[1])]);
            assert!(a.peer != b.peer, "kernel: two servers of the cluster share peer id {} ({k})", a.peer);
        }
        for (k, s) in cluster.iter().enumerate() {
            assert!(
                cluster.iter().skip(k + 1).all(|t| t.id != s.id),
                "kernel: two servers of the cluster share a member id"
            );
        }
        let mut links = Links::default();
        let drive = match o.consensus {
            Consensus::Outside => None,
            Consensus::Inside(dials) => {
                links.inside(cluster[ix(me)].peer, cluster.iter().map(|s| (s.id, s.peer)).collect());
                Some(Drive::new(dials, cluster.iter().map(|s| s.peer).collect(), me, o.seed))
            }
        };
        Node {
            project: String::from(o.project),
            member: o.member,
            seed: o.seed,
            links,
            cluster,
            by_peer,
            me,
            now: 0,
            ticked: false,
            wall: 0,
            resources: BTreeMap::new(),
            ids: BTreeMap::new(),
            names: BTreeMap::new(),
            next: 1,
            fx: Effects::new(),
            relays: Relays::default(),
            sending: BTreeMap::new(),
            leads: Vec::new(),
            items: Vec::new(),
            handed: 0,
            cuts: Vec::new(),
            taken: true,
            msg: Vec::new(),
            check: Vec::new(),
            keys: wire::Keys::new(),
            flow: flow::Links::new(o.dials),
            ffx: flow::Effects::new(),
            feeds: BTreeMap::new(),
            faults: Vec::new(),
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
        }
    }

    /// Steps on a frame from `link` with the parts the link thread read it
    /// into (`links.8`; spec/SHELL.md 2.2, "As built at H6"): as
    /// [`Node::step`] on `NodeIn::Frame`, but Node walks the parts lent for
    /// the step and reads no frame itself. The tape holds the frame, as for
    /// any frame; a replay reads its parts again with the same function.
    /// Parts that hold no message, which a link thread gives for a frame it
    /// did not read, leave the frame to Node's own read. `parts` comes back
    /// as it went in.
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

    /// Steps on one input: records it, runs it, folds its effects.
    ///
    /// # Panics
    /// On a `Frame` whose bytes are not one frame by their length field, or
    /// whose link has bit 31 set (since H4c: that bit marks kind 1's pointer
    /// form on the tape), a call 3 whose message is not one `SUB` or `END` by its length, or a
    /// log's cut whose slots do not rise below 4,096, before its record:
    /// the tape could not read it. After its record, on
    /// a caller's fault (server/DESIGN.md 2.5): a `LinkUp` for a link that
    /// is up; a read, a listen or a close of a resource not open; a Raft
    /// fact for a group not open, or one the kernel's door refuses; a
    /// leader fact naming a server past the cluster's list, or whose term
    /// falls; a take too small for the next item; a call 3 that names a
    /// link other than local link 0, or whose message does not read; a
    /// `LinkUp` whose link has bit 31 set; a call 1 whose buffer does not
    /// read as own asks on local link 0. On an input whose code is not
    /// built yet, after its record, naming its step.
    pub fn step(&mut self, input: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut) {
        out.clear();
        let mut input = input;
        if let NodeIn::Frame { link, bytes } = &input {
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
        if let NodeIn::Boot { first, last, rows, .. } = &input {
            assert!(
                first <= last
                    && wire::num::len64(rows) == last - first + 1
                    && (*first..).zip(rows.iter()).all(|(c, r)| r.chain == c),
                "kernel: a boot's piece whose rows are not every chain number from its first to its last is the \
                 caller's fault (spec/SHELL.md 2.6)"
            );
        }
        if let NodeIn::Log { read: LogRead::From { cut, .. }, .. } = &input {
            assert!(
                cut.windows(2).all(|w| w[0].0 < w[1].0) && cut.iter().all(|c| u32::from(c.0) < SLOTS),
                "kernel: a log's cut whose slots do not rise below 4,096 is the caller's fault (server/DESIGN.md 2.11)"
            );
        }
        // `input-recorder.1`: the input is recorded before Node steps on
        // it. Off, it is recorded after, and not at all if the step panics.
        let early = rule!(
            "input-recorder.1",
            {
                record(&input, tape);
                true
            },
            off = false
        );
        self.run(&mut input, out);
        if !early {
            record(&input, tape);
        }
        if let NodeIn::Frame { link, bytes } = &input {
            if self.drive.is_some() && self.links.role(*link) == Some(wire::link::Role::Member) {
                // `input-recorder.3`, its third site: a member frame's
                // batches by the rows the step wrote (R12). Off, the frame
                // stays whole.
                if rule!("input-recorder.3", true, off = false) {
                    tape.point(*link, bytes, &out.rows);
                }
            }
        }
        let filled = match &input {
            NodeIn::Line(call) => call.filled(out.line),
            _ => &[],
        };
        tape.seen(out, filled);
    }

    /// Node's code for one input, then the step's end: the seal, the frames
    /// out and the wake.
    fn run(&mut self, input: &mut NodeIn<'_>, out: &mut NodeOut) {
        self.links.clear();
        let mut take = false;
        let line = matches!(input, NodeIn::Line(_));
        match input {
            NodeIn::LinkUp { link, hello } => {
                self.links.up(*link, hello, &self.project, out);
                self.ping_up(*link, out);
            }
            NodeIn::LinkDown { link } => {
                self.links.down(*link);
                self.gone(*link);
                if let Some(d) = self.drive.as_mut() {
                    d.pings.gone(*link);
                }
            }
            NodeIn::Frame { link, bytes } => {
                self.links.frame(*link, bytes, out);
                self.route(out);
                self.verbs_in();
                self.clocks_in();
            }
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
                if let Some(d) = self.drive.as_mut() {
                    d.tick(self.now);
                }
                self.pings(out);
            }
            NodeIn::Back { group, first, entries, .. } => {
                let d = self
                    .drive
                    .as_mut()
                    .expect("kernel: a read-back under Outside is the caller's fault (spec/SHELL.md 2.6)");
                d.back((group.resource, group.group), *first, entries);
            }
            NodeIn::Durable { chain } => self
                .drive
                .as_mut()
                .expect("kernel: a durable mark under Outside is the caller's fault (spec/SHELL.md 2.6)")
                .durable(*chain),
            NodeIn::Boot { first, last, end, rows } => self
                .drive
                .as_mut()
                .expect("kernel: a boot's piece under Outside is the caller's fault (spec/SHELL.md 2.6)")
                .boot(*first, *last, *end, rows),
            NodeIn::Raft { resource, group, fact } => {
                assert!(
                    self.drive.is_none(),
                    "kernel: a Raft fact under Inside is the caller's fault: Node drives its own Raft (spec/SHELL.md \
                     2.6)"
                );
                self.fact(resource, *group, fact, out);
            }
            NodeIn::Line(call) => {
                take = matches!(call, LineCall::Take(_));
                self.call(call, out);
            }
            NodeIn::Log { link, sub, read } => self.log(*link, *sub, read),
            // Its work is the settle's: the answers held go back in.
            NodeIn::GoOn => {}
        }
        let clock = self.writer_clock();
        self.seal(clock, out);
        self.settle(clock, line, out);
        self.flush(out);
        if let Some(d) = self.drive.as_mut() {
            for (link, _) in &out.frames {
                if self.links.role(*link) == Some(wire::link::Role::Member) {
                    d.pings.went(*link, self.now);
                }
            }
            for (link, _) in &out.closed {
                d.pings.gone(*link);
            }
        }
        self.relays.ended(&self.links);
        self.wake(take, out);
    }

    /// A Raft fact into its group (server/DESIGN.md 2.5, "Raft facts into
    /// groups").
    fn fact(&mut self, id: &[u8; 16], group: u16, fact: &Fact<'_>, out: &mut NodeOut) {
        self.fact_marked(id, group, fact, None, out);
    }

    /// The same, an apply's batch with the mark of the link's strict read
    /// of it, if one was made: the group opens it by the mark
    /// (`Input::Opened`, `batch-checksum.1`).
    fn fact_marked(
        &mut self,
        id: &[u8; 16],
        group: u16,
        fact: &Fact<'_>,
        mark: Option<wire::batch::Checked>,
        out: &mut NodeOut,
    ) {
        let number = *self
            .ids
            .get(id)
            .expect("kernel: a Raft fact for a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        assert!(
            group < 2,
            "kernel: a Raft fact for group {group}; a resource has groups 0 and 1 (server/DESIGN.md 2.4)"
        );
        if let Fact::Dropped { target: Some(t), .. } = fact {
            assert!(
                ix(*t) < self.cluster.len(),
                "kernel: a Dropped whose target {t} is past the cluster's list is the caller's fault"
            );
        }
        if let Fact::Leader { leader: Some(l), .. } = fact {
            assert!(
                ix(*l) < self.cluster.len(),
                "kernel: a leader fact naming server {l}, past the cluster's list, is the caller's fault"
            );
        }
        let me = self.me;
        let r = self.resources.get_mut(&number).expect("kernel: an id names an open resource");
        let h = &mut r.groups[ix(u32::from(group))];
        let fx = &mut self.fx;
        match *fact {
            Fact::Appended { index, term } => {
                h.g.step(&mut r.chunks, Input::Appended { index, term }, fx);
                h.waits = false;
            }
            Fact::Committed { index } => {
                h.g.step(&mut r.chunks, Input::Committed { index }, fx);
                h.commit = Some(index);
                h.loads.get_or_insert(index);
            }
            Fact::Apply { entry, .. } => {
                let input = match mark {
                    Some(mark) => Input::Opened(entry, mark),
                    None => Input::Apply(entry),
                };
                h.g.step(&mut r.chunks, input, fx);
                h.made |= fx.made > 0;
            }
            Fact::Gained { term, tail, .. } => {
                h.g.step(&mut r.chunks, Input::Gained { term, tail }, fx);
                h.term = Some(term);
                h.waits = false;
                h.leader = Some(me);
                h.target = None;
                h.raft_term = h.raft_term.max(Some(term));
                self.leads.push(Lead { resource: number, group, gained: true, term });
            }
            Fact::Lost => {
                let term = h.term.unwrap_or(0);
                h.g.step(&mut r.chunks, Input::Lost, fx);
                h.term = None;
                h.waits = false;
                h.leader = h.target.take();
                self.leads.push(Lead { resource: number, group, gained: false, term });
            }
            Fact::Dropped { target, tail, .. } => {
                h.g.step(&mut r.chunks, Input::Dropped { target, tail }, fx);
                h.waits = false;
                if target.is_some() {
                    h.target = target;
                }
            }
            Fact::Cut { from } => h.g.step(&mut r.chunks, Input::Cut { from }, fx),
            Fact::Read { .. } => {}
            Fact::Leader { term, leader } => {
                assert!(
                    h.raft_term.is_none_or(|t| term >= t),
                    "kernel: a leader fact whose term {term} is below the group's last, {:?}, is the caller's fault: \
                     Raft's term never falls (server/DESIGN.md 2.5)",
                    h.raft_term
                );
                h.raft_term = Some(term);
                h.heard = true;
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
        let mut lapsed = Vec::new();
        match *fact {
            Fact::Apply { entry, .. } => {
                // `flow` opens the batch by the mark of the apply's read or
                // open; from tail rows there is none, and it reads them.
                let checked = self.fx.checked;
                self.applied(number, group, entry.data, entry.index, checked);
                self.reach(number, group);
                lapsed = self.sessions_applied(number, group, entry.data);
            }
            Fact::Read { index, point } => self.read_index(number, group, index, point),
            Fact::Committed { .. } => self.load(number, group),
            Fact::Gained { .. } => self.sessions_lead(number, group, true),
            Fact::Lost => self.sessions_lead(number, group, false),
            _ => {}
        }
        self.answers(number, out);
        // A lapse applied in `#sessions` is fed to every other group once
        // the apply's answers have gone (S5b's pick 8).
        for session in lapsed {
            self.feed(session);
        }
    }

    /// The time a batch sealed now is stamped with. Under `Inside`, the
    /// leader's writer time (`kernel/src/time.rs`); under `Outside`, the
    /// world's, as the tick gave it. Read before the drive is taken out of
    /// Node, whose presence says which.
    fn writer_clock(&mut self) -> u64 {
        if self.drive.is_some() {
            self.readings.median(self.wall, self.now)
        } else {
            self.wall
        }
    }

    /// At the step's end, each group this copy leads whose sealed batch
    /// does not wait for its place seals its open batch, stamped with
    /// `clock`, the writer time ([`Node::writer_clock`]); a batch goes to
    /// Raft.
    fn seal(&mut self, clock: u64, out: &mut NodeOut) {
        for r in self.resources.values_mut() {
            for h in &mut r.groups {
                if h.term.is_none() || h.waits {
                    continue;
                }
                h.g.step(&mut r.chunks, Input::Seal { clock }, &mut self.fx);
                if !self.fx.batch.is_empty() {
                    let o = h.g.opts();
                    // The sealed buffer goes to Raft, which keeps it; the
                    // next seal swaps this one in as a group's open batch,
                    // made once with the room of the batch just sealed, so
                    // a batch's buffer is one heap call and does not grow
                    // from nothing (spec/SHELL.md 2.6, CP1's cuts as built).
                    let next = Vec::with_capacity(self.fx.batch.len());
                    let batch = core::mem::replace(&mut self.fx.batch, next);
                    out.proposals.push((o.resource, o.group, batch));
                    h.waits = true;
                }
            }
        }
    }

    /// Since the leader's seal at 1 MiB (`links.4`'s batch half;
    /// spec/SHELL.md 2.6, "Before H4c's switch"): the door said an item
    /// does not fit what is left of group `group`'s open batch, which holds
    /// records ([`crate::Effects::full`]). The group seals it now, and the
    /// batch goes to Raft. Under `Inside` it takes its place in the same
    /// step: the copy takes the proposal, and what the copy says of it, its
    /// `Appended` or its `Dropped`, is stepped at once, as the step's end
    /// steps it, so the group may seal again. Under `Outside` the batch
    /// goes out with the step's proposals, and its place comes later.
    ///
    /// # Panics
    /// When the group leads in no term, its batch before waits, or its
    /// open batch holds no record: the door says full of none of these.
    pub(crate) fn seal_full(&mut self, number: u64, group: u16, out: &mut NodeOut) {
        let clock = self.writer_clock();
        let r = self.resources.get_mut(&number).expect("kernel: a resource routed to is open");
        let h = &mut r.groups[ix(u32::from(group))];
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
        let Some(mut d) = self.drive.take() else {
            out.proposals.push((key.0, key.1, batch));
            return;
        };
        let before = d.said.len();
        d.propose(key, batch);
        // What the copy said of it, stepped with the drive out, as the
        // step's end steps what the copies said.
        let mut said = core::mem::take(&mut d.heard);
        said.extend(d.said.drain(before..));
        #[cfg(feature = "tally")]
        d.taken(&said);
        for ((resource, group), s) in &said {
            self.said(resource, *group, s, out);
        }
        said.clear();
        d.heard = said;
        self.drive = Some(d);
        let waits = self.resources[&number].groups[ix(u32::from(group))].waits;
        assert!(!waits, "kernel: under Inside a batch proposed takes its place, or is dropped, in the same step");
    }

    /// Under `Inside`, the step's end before the frames go: the batches
    /// sealed and the read indexes asked go into their copies, and what
    /// the copies say comes back as `Outside`'s facts, until none is left;
    /// then their messages go to their members' links, and their rows out
    /// (spec/SHELL.md 2.6, as built at H4b). The seals in its loop are
    /// stamped with `clock`, the step's writer time, read while the drive
    /// was in Node: with the drive out, Node would read its own wall clock
    /// and not the median (`writer-time.2`).
    ///
    /// With the apply's piece on (spec/SHELL.md 2.8, "The hop's cuts,
    /// before H8"), Raft's answers to the applies are held at the step's
    /// end, not stepped back in, while a copy still has committed entries
    /// it has not handed out and the step had entries handed out to it or
    /// is a line call's (`line`): Raft hands out no more until they go
    /// back, so a step applies one piece at most and a line call's none,
    /// and [`NodeOut::more`] says they are held.
    fn settle(&mut self, clock: u64, line: bool, out: &mut NodeOut) {
        let Some(mut d) = self.drive.take() else { return };
        let pieces = d.dials().apply_piece > 0;
        #[cfg(feature = "tally")]
        d.sample_begin();
        loop {
            for (resource, group, batch) in out.proposals.drain(..) {
                d.propose((resource, group), batch);
            }
            for (resource, group, point) in out.reads.drain(..) {
                d.read_index((resource, group), point);
            }
            // What the copies said, swapped with the drive's spare list,
            // so both keep their room (CP1's cuts).
            let mut said = core::mem::take(&mut d.heard);
            core::mem::swap(&mut said, &mut d.said);
            #[cfg(feature = "tally")]
            d.taken(&said);
            let quiet = said.is_empty() && ((pieces && d.holds_answers(line)) || !d.applied());
            for ((resource, group), s) in &said {
                self.said(resource, *group, s, out);
            }
            said.clear();
            d.heard = said;
            if quiet {
                break;
            }
            self.seal(clock, out);
        }
        let mut at = 0;
        for &(to, len) in &d.sends {
            let msg = &d.sent[at..at + ix(len)];
            at += ix(len);
            if let Some(link) = self.links.member(&self.cluster[ix(to)].id) {
                self.send(link, msg, out);
            }
        }
        d.sends.clear();
        d.sent.clear();
        out.rows.append(&mut d.rows);
        out.flush |= core::mem::take(&mut d.flush);
        out.backs.append(&mut d.backs);
        out.restores.append(&mut d.restores);
        out.more = pieces && d.held();
        d.handed = false;
        #[cfg(feature = "tally")]
        d.sample_end();
        self.drive = Some(d);
    }

    /// What a copy said, stepped as `Outside`'s fact.
    fn said(&mut self, resource: &[u8; 16], group: u16, s: &Said, out: &mut NodeOut) {
        let entry = crate::consensus::Owned::entry;
        let tail = crate::consensus::Owned::tail;
        match s {
            Said::Appended { index, term } => {
                self.fact(resource, group, &Fact::Appended { index: *index, term: *term }, out);
            }
            Said::Committed { index } => self.fact(resource, group, &Fact::Committed { index: *index }, out),
            Said::Apply(e) => {
                self.fact_marked(resource, group, &Fact::Apply { entry: entry(e), first: 0 }, e.mark(), out);
            }
            Said::Gained { term, tail: t } => {
                let t = tail(t);
                self.fact(resource, group, &Fact::Gained { term: *term, tail: &t, first: 0 }, out);
            }
            Said::Lost => self.fact(resource, group, &Fact::Lost, out),
            Said::Dropped { target, tail: t } => {
                let t = tail(t);
                self.fact(resource, group, &Fact::Dropped { target: *target, tail: &t, first: 0 }, out);
            }
            Said::Cut { from } => self.fact(resource, group, &Fact::Cut { from: *from }, out),
            Said::Leader { term, leader } => {
                self.fact(resource, group, &Fact::Leader { term: *term, leader: *leader }, out);
            }
            Said::Read { index, point } => {
                self.fact(resource, group, &Fact::Read { index: *index, point: *point }, out);
            }
        }
    }

    /// Under `Inside`, the clocks the last frame's `PING`s read, each
    /// kept with the steady time it came (`writer-time.1`).
    fn clocks_in(&mut self) {
        if self.drive.is_none() {
            return;
        }
        for &(member, clock) in self.links.pings() {
            if let Some(n) = (0u32..).zip(&self.cluster).find(|(_, s)| s.id == member).map(|(n, _)| n) {
                self.readings.came(n, clock, self.now);
            }
        }
    }

    /// Under `Inside`, at a tick, a `PING` to each member whose link is due
    /// one (`link-pings.1`, in `consensus/ping.rs`), carrying this server's
    /// wall clock: while a group is here, or always with
    /// [`crate::Dials::ping_idle`].
    fn pings(&mut self, out: &mut NodeOut) {
        let Some(d) = self.drive.as_mut() else { return };
        if !d.any() && !d.dials().ping_idle {
            return;
        }
        let (ping_ms, most_ms) = (d.dials().ping_ms, d.dials().ping_most_ms);
        let mut due = Vec::new();
        for s in self.cluster.iter().filter(|s| s.id != self.member) {
            if let Some(link) = self.links.member(&s.id) {
                if d.pings.due(link, self.now, ping_ms, most_ms) {
                    due.push(link);
                }
            }
        }
        let mut msg = Vec::new();
        let p = wire::link::Ping { clock: self.wall, draining: false, retiring: false };
        wire::link::put_ping(&mut msg, p).expect("kernel: a PING's body is 8 bytes");
        for link in due {
            self.send(link, &msg, out);
        }
    }

    /// Under `Inside`, a member's link that came up gets a `PING` at once,
    /// its first frame after `HELLO`, carrying this server's wall clock
    /// (`link-pings.1`; spec/SHELL.md 2.6, "H4b's review fixes").
    fn ping_up(&mut self, link: u32, out: &mut NodeOut) {
        let Some(d) = self.drive.as_mut() else { return };
        let member = self.cluster.iter().any(|s| s.id != self.member && self.links.member(&s.id) == Some(link));
        if member && d.pings.up(link, self.now) {
            let mut msg = Vec::new();
            let p = wire::link::Ping { clock: self.wall, draining: false, retiring: false };
            wire::link::put_ping(&mut msg, p).expect("kernel: a PING's body is 8 bytes");
            self.send(link, &msg, out);
        }
    }

    /// Under `Inside`, the Raft verbs the last frame brought from a member,
    /// each into its copy. One for a resource not open here, or a group
    /// past 1, is dropped: a peer may open a resource first (spec/SHELL.md
    /// 2.6, as built at H4b).
    fn verbs_in(&mut self) {
        let Some(d) = self.drive.as_mut() else { return };
        let mut marks = self.links.marks().iter();
        for (verb, flags, body) in self.links.verbs() {
            let (g, m) = crate::consensus::verbs::read(verb, flags, body, &mut marks)
                .expect("kernel: a verb the link's read took reads again");
            if g.group < 2 && d.holds((g.resource, g.group)) {
                d.step((g.resource, g.group), m);
            }
        }
    }

    /// Whether Node holds an item for the main thread: one gathered and
    /// not taken, a leadership event, a notice since the last take, an
    /// answer to an own ask, a resource held and applied, or, since S7a, a
    /// call to go up whose resource's kind 10 has gone or goes at the next
    /// take.
    fn holds(&self) -> bool {
        let known = |n: &u64| self.resources.get(n).is_some_and(|r| r.opened || r.ready());
        wire::num::len64(&self.items) > self.handed
            || !self.leads.is_empty()
            || !self.local.is_empty()
            || !self.answered.is_empty()
            || !self.ended.is_empty()
            || !self.later.is_empty()
            || self.going.iter().any(|g| known(&g.0))
            || self.resources.iter().any(|(n, r)| {
                r.ready()
                    || r.groups.iter().any(|h| h.made)
                    || (known(n) && r.groups.iter().any(|h| h.g.fresh_calls() > 0))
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
            out.wake = true;
            self.taken = false;
        }
    }

    /// Writes into `out` Node's `HELLO` for `link`: one whole frame, which
    /// the link layer sends once, first, when the link opens, before it
    /// hands Node the `LinkUp` (server/DESIGN.md 2.11). A view: it changes
    /// nothing and is not on the tape.
    pub fn hello(&self, link: u32, out: &mut Vec<u8>) {
        link::hello(&self.project, self.member, &self.seed, link, out);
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

    /// The live link's server half. A view, for tests and the world's
    /// monitors.
    #[must_use]
    pub fn flow(&self) -> &flow::Links {
        &self.flow
    }

    /// Each feed of the log Node keeps for a local reader below the ring,
    /// by its link and sub number: what the world gives next is a
    /// `LogFrom` when one is owed, and else each `Past` from the feed's
    /// next index up to its `to` (server/DESIGN.md 2.11, as built at S3f).
    /// A view.
    pub fn feeds(&self) -> impl Iterator<Item = &Feed> {
        self.feeds.values()
    }

    /// The faults `flow` gave in this life, in order. A view.
    #[must_use]
    pub fn faults(&self) -> &[FlowFault] {
        &self.faults
    }

    /// Under `Inside`, the links the pings keep, in order: a view, for
    /// tests.
    #[must_use]
    pub fn ping_links(&self) -> Vec<u32> {
        self.drive.as_ref().map(|d| d.pings.kept().collect()).unwrap_or_default()
    }

    /// Under `Inside`, the first index a group's copy holds whole and its
    /// last, by the resource's number. A view, for tests.
    #[must_use]
    pub fn kept(&self, resource: u64, group: u16) -> Option<(u64, u64)> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref()?.kept((id, group))
    }

    /// Under `Inside`, a group's copy as its Raft and Node know it, by the
    /// resource's number. A view, for tests and the world's monitors
    /// (spec/SHELL.md 5.1, "As built at H4c").
    #[must_use]
    pub fn copy(&self, resource: u64, group: u16) -> Option<crate::consensus::CopyView> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref()?.view((id, group))
    }

    /// Under `Inside`, every copy up, by its group's resource id and
    /// number, in that order, each as [`Node::copy`] gives it. A view, for
    /// tests and replays (spec/SHELL.md 5.1, as built at H4c).
    pub fn copies(&self) -> impl Iterator<Item = (([u8; 16], u16), crate::consensus::CopyView)> + '_ {
        self.drive.iter().flat_map(|d| d.views())
    }

    /// A group of an open resource, by the resource's number. A view, for
    /// tests and the world's monitors.
    #[must_use]
    pub fn group(&self, resource: u64, group: u16) -> Option<(&Group, &Chunks)> {
        let r = self.resources.get(&resource)?;
        r.groups.get(ix(u32::from(group))).map(|h| (&h.g, &r.chunks))
    }

    /// The room of Node's buffers that go round under `Inside`, when the
    /// tally is built, for CP1's check with whole batches through Raft
    /// (`tests/alloc.rs`; spec/SHELL.md 2.6, "Before H4c's switch"), in
    /// three sums: the groups' (each but its open batch's, whose buffer
    /// goes to Raft at each seal while Node makes the next one, the
    /// batch's one heap call, and but its long rows' buffers); the groups'
    /// long rows' buffers, apart, since their warm-up holds for one draw
    /// (kernel DESIGN 7.2); and Node's own: the effects' lists but the
    /// batch, and the drive's lists.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> (u64, u64, u64) {
        use crate::tally::cap;
        let (mut groups, mut big) = (0, 0);
        for r in self.resources.values() {
            for h in &r.groups {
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
        (groups, big, own + self.drive.as_ref().map_or(0, Drive::room))
    }

    /// The settles under `Inside` that ended with less room in the drive's
    /// lists than they began with: a list let go and made again
    /// (`tests/alloc.rs`'s check through Raft). With the tally built.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn fell(&self) -> u64 {
        self.drive.as_ref().map_or(0, |d| d.fell)
    }
}

/// The id of a resource of `name` in `project` (server/DESIGN.md 2.5, call
/// 8): FNV-1a 64 over the project's UTF-8, the byte 0, the name's UTF-8 and
/// the byte 0, then over the same bytes with that last byte 1, each hash
/// low byte first. So the same project and name give the same id on every
/// server and in every life.
#[must_use]
pub fn resource_id(project: &str, name: &str) -> [u8; 16] {
    let mut input = Vec::with_capacity(project.len() + name.len() + 2);
    input.extend_from_slice(project.as_bytes());
    input.push(0);
    input.extend_from_slice(name.as_bytes());
    input.push(0);
    let last = input.len() - 1;
    let mut id = [0; 16];
    for (half, i) in id.chunks_exact_mut(8).zip([0u8, 1]) {
        input[last] = i;
        half.copy_from_slice(&fnv1a64(&input).to_le_bytes());
    }
    id
}

/// A resource's group `group`, made: 4,096 slots, its half of them held.
pub(crate) fn made(id: [u8; 16], group: u16) -> Held {
    let first = u32::from(group) * SPLIT;
    let o = GroupOpts { resource: id, group, slots: SLOTS, held: (first, SPLIT) };
    Held {
        g: Group::new(&o),
        term: None,
        waits: false,
        commit: None,
        made: false,
        leader: None,
        target: None,
        heard: false,
        raft_term: None,
        loads: None,
        loaded: false,
    }
}

/// Puts an input on the tape whole.
fn record(input: &NodeIn<'_>, tape: &mut Tape) {
    match input {
        NodeIn::LinkUp { link, hello } => tape.put(&Event::LinkUp { link: *link, hello }),
        NodeIn::LinkDown { link } => tape.put(&Event::LinkDown { link: *link }),
        NodeIn::Frame { link, bytes } => tape.frame(*link, bytes),
        NodeIn::Sent { link, count } => tape.put(&Event::Sent { link: *link, count: *count }),
        NodeIn::Tick { steady_ns, wall_ms } => tape.put(&Event::Tick { steady_ns: *steady_ns, wall_ms: *wall_ms }),
        NodeIn::Durable { chain } => tape.put(&Event::Fsync { durable: *chain }),
        NodeIn::Boot { first, last, end, .. } => tape.put(&Event::Boot { first: *first, last: *last, end: *end }),
        NodeIn::Back { group, first, entries, chains } => {
            let mut rows = Vec::new();
            wire::tape::put_chains(&mut rows, chains);
            tape.put(&Event::Back { group: *group, first: *first, count: wire::num::len64(entries), rows: &rows });
        }
        NodeIn::Raft { resource, group, fact } => tape.fact(TapeGroup { resource: *resource, group: *group }, fact),
        // `input-recorder.6`: a call over the line is recorded like a
        // frame. Off, it is not recorded.
        NodeIn::Line(call) => rule!("input-recorder.6", {
            tape.put(&call.event());
        }),
        NodeIn::Log { link, sub, read } => tape.log(*link, *sub, read),
        NodeIn::GoOn => tape.put(&Event::GoOn),
    }
}

/// Whether `message` is one `SUB` or `END` message by SHAPES 7.2's length
/// field, the form a tape's local subscription event takes.
fn one_message(message: &[u8]) -> bool {
    match message {
        &[verb, _, a, b, c, d, ..] if verb == wire::frame::SUB || verb == wire::frame::END => {
            u64::from(u32::from_le_bytes([a, b, c, d])) + u64::from(wire::frame::MESSAGE_HEAD)
                == wire::num::len64(message)
        }
        _ => false,
    }
}

/// Whether `bytes` are one frame by SHAPES 7.1's length field, the form a
/// tape's frame event takes: 12 header bytes, then as many as field 4 says.
fn one_frame(bytes: &[u8]) -> bool {
    match bytes.get(4..8) {
        Some(&[a, b, c, d]) => {
            u64::from(u32::from_le_bytes([a, b, c, d])) + u64::from(wire::frame::HEAD) == wire::num::len64(bytes)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::resource_id;

    #[test]
    fn a_resource_id_is_the_same_for_the_same_project_and_name() {
        assert_eq!(resource_id("shop", "orders"), resource_id("shop", "orders"));
        assert_ne!(resource_id("shop", "orders"), resource_id("shop", "order"));
        assert_ne!(resource_id("shop", "orders"), resource_id("shopo", "rders"));
        assert_ne!(resource_id("shop", "orders")[..8], resource_id("shop", "orders")[8..]);
    }

    /// One id's value, worked out apart from this code: FNV-1a 64 of
    /// `shop`, 0, `orders`, 0 is 0xa621_412b_e1e4_f08e, and with the last
    /// byte 1 it is 0xa621_422b_e1e4_f241; each goes low byte first.
    #[test]
    fn a_resource_id_has_the_value_the_page_gives() {
        let want = [0x8e, 0xf0, 0xe4, 0xe1, 0x2b, 0x41, 0x21, 0xa6, 0x41, 0xf2, 0xe4, 0xe1, 0x2b, 0x42, 0x21, 0xa6];
        assert_eq!(resource_id("shop", "orders"), want);
    }
}
