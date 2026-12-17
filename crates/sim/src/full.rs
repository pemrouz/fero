//! The full-stack world (server/DESIGN.md 2.1, as built at S4a): each
//! server runs the kernel's Node, with its groups and `flow`, over a Raft
//! drive ([`crate::full_drive`]); the network carries Node's frames between
//! servers and to clients; a life's start, each server's turn and the
//! clients run outside ([`crate::exec::Outside`]), in JavaScript under
//! WASM, or in the Rust driver of [`crate::full_client`] natively.
//!
//! **Endpoints.** Servers are endpoints 0 up, clients after them. Server
//! `s` has peer id `s + 1`, a member id of 16 bytes each `s + 1`, and the
//! address `s<s>`. The project is `shop`.
//!
//! **Lives.** A server's life is 1 at `reset` and one more at each
//! `restart`; each life has its own seed, Node and tape (`every` 1), whose
//! header holds the life and the member id. Every life's tape is kept until
//! the next `reset`.
//!
//! **Links.** A network message is a Raft message, a dial, a frame or an
//! end. The server dialed sends its own `HELLO` first; a server's end takes
//! the other end's first frame apart, its `HELLO` into `LinkUp` and the
//! rest, if any, as one frame sealed again. Frames reach their end in the
//! order sent. A dial is place 0 of its dialer's direction, so an end the
//! dialer sends before its dial lands waits behind it. A link ends when
//! either side closes it, and at once when one of its messages cannot be
//! delivered, and when its server is cut; each end still open is told. A
//! message the chaos loses ends a client link at once; on a member link it
//! goes again at its sender's next tick, as TCP sends a lost segment again,
//! and the link stays up (spec/SHELL.md 5.1, "Finishing H4c"). When a server crashes, its client
//! links end at once, but a peer hears of a member link's end only after
//! `HALF_OPEN_TICKS`, as a keepalive would, unless a frame of its reaches
//! the server restarted first, which ends it as a reset does. Member links:
//! the lower server of a pair dials the higher at its tick, when both are
//! up, neither is cut and its own end of the pair's link is not open.
//!
//! **Node's inputs** go through one queue a server, so a step's effects
//! (Raft facts above all) are inputs of their own after it. The log feed
//! goes first, until `Dials::past_cap` bytes of `Past` have gone in a row.
//! Before each step the tape keeps room for the step's record, filled with
//! zeros, and the trap table names it; a step whose record outgrows it
//! fails `world`. Once the step is done the row names the whole tape with
//! an empty room, since no step is under way (fixed at R5).
//!
//! **Local readers** (call 3, in log mode) are watched by the `flow`
//! monitor here, since it reads the disks: each batch a take hands one
//! (kind 1) must be a later batch of its group's log on its server's disk;
//! one whose cursor starts every slot at 0 skips none and, at `finish`, has
//! every batch up to its group's applied index.

use crate::exec::{Chaos, Out, World};
use crate::full_disk::{first_applied, flush_ticks, pieces, Disk as Store, Held, Piece, PIECE};
use crate::full_drive::{digest_raft, jitter_seed, Copy, Disks, Made, RaftFact, TailEntry};
use crate::full_journal::{Journal, Rot};
use crate::full_monitor::{Monitor, Role, Seen};
use crate::num::{ix, ix64, len64};
use crate::rng::mix;
use crate::trace::{digest, Trace};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use kernel::flow::Dials;
use kernel::{resource_id, Consensus, Entry, Fact, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, Tape};
use raft::raftpb as pb;
use wire::answer::Member;
use wire::frame;
use wire::tape::{Event, Header};

/// World time at tick 0, in milliseconds since 1970 (server/DESIGN.md 2.2).
pub const START_MS: u64 = 1_700_000_000_000;

/// The project every Node serves.
pub const PROJECT: &str = "shop";

/// The servers' addresses, by server number.
pub const ADDRESSES: [&str; 3] = ["s0", "s1", "s2"];

/// The most servers and clients a configuration has.
pub const MAX_SERVERS: u32 = 3;

/// The trap table's words a server: the tape's address, its length before
/// the step under way, the end of the room kept for that step, and the
/// journal's cell (spec/RECORDER.md 2.5; the fourth since R4).
pub const TRAP_ROW: u32 = 4;
pub const MAX_CLIENTS: u32 = 2;

// This world's trace tags. The executive's are below 0x20, the
// leader-path world's from 0x20; this world's from 0x60.
/// A Node step: server, the input's tape kind, the tape's digest after.
const T_NODE: u8 = 0x60;
/// A batch proposed: server, group, its digest.
const T_PROPOSE: u8 = 0x61;
/// A link made by a dial: its number, the dialer and the endpoint dialed.
const T_DIAL: u8 = 0x62;
/// A line call: server, the call's digest, its result.
const T_CALL: u8 = 0x63;
/// A client's event filed: client, kind, link.
const T_CLIENT_IN: u8 = 0x64;
/// A client's dial, send or close: client, kind, link, digest.
const T_CLIENT_OUT: u8 = 0x65;
/// A copy starts: server, group, the disk's last index.
const T_COPY: u8 = 0x66;
/// A read index asked for a fresh point: server, group, the point (since
/// S5c).
const T_READ: u8 = 0x67;
/// Under `Inside`, the world's disk (spec/SHELL.md 5.1, as built at H4c):
/// a flush starts (server, the last chain number it covers, its ticks), a
/// flush lands (server, that chain number), a restore is answered (server,
/// its last chain number, its pieces), a read-back is answered (server,
/// group, its first index, its entries).
const T_FLUSH: u8 = 0x68;
const T_LANDED: u8 = 0x69;
const T_RESTORE: u8 = 0x6a;
const T_BACK: u8 = 0x6b;

/// How long a Node's fresh point waits, in milliseconds: two election
/// timeouts of 10 ticks of 1 ms (server/DESIGN.md 2.13, as built at S5c).
pub const FRESH_MS: u64 = 20;

/// How long a lease in `#sessions` lasts past its writer time: the span the
/// world's clients take (server/DESIGN.md 2.12, S5b's pick 4).
pub const SESSION_MS: u64 = 1_500;

/// How long a new leader of a `#sessions` group waits before its first
/// lapse: the world's Raft election timeout, 10 ticks of 1 ms.
pub const ELECTION_MS: u64 = 10;

/// The ticks a peer takes to hear its member link's server crashed.
const HALF_OPEN_TICKS: u32 = 20;

/// A take's item kind 1: a batch for a local reader (SHAPES 10.3).
const ITEM_BATCH: u8 = 1;
/// A take's item kind 11: a local reader's end.
const ITEM_ENDED: u8 = 11;
/// SHAPES 10.3's kind 9: the answer to an own ask (since S5a).
const ITEM_ANSWERS: u8 = 9;
/// SHAPES 10.3's kind 12: a fresh point ended (since S5c).
const ITEM_FRESH: u8 = 12;
/// SHAPES 10.3's kind 13, "more": the last item of a take that left items
/// behind (since H4c).
pub(crate) const ITEM_MORE: u8 = 13;

/// One configuration of this world, writes only (server/DESIGN.md 5.1).
#[derive(Clone, Copy, Debug)]
pub struct FullConfig {
    pub name: &'static str,
    pub servers: u32,
    pub clients: u32,
    /// The resources each life's start opens.
    pub resources: &'static [&'static str],
    pub chaos: Chaos,
    /// The most calm ticks the heal waits to settle.
    pub heal_ticks: u32,
    /// Whether client 1 sends the scripted frames once a seed.
    pub scripted: bool,
    /// `flow`'s ring cap, in bytes, unless a dial sets another.
    pub ring_cap: u64,
    /// `flow`'s part cap, link queue cap and frame budget, in bytes (the
    /// client's page 2.21, C9c's pick 9): its own but on `churn`.
    pub part_cap: u64,
    pub queue_cap: u64,
    pub frame_budget: u64,
    /// Whether each life's Node drives its own Raft (`Consensus::Inside`)
    /// over the world's disk, not the world's Raft drive (spec/SHELL.md
    /// 5.1, as built at H4c). Every configuration sets it since H4c's
    /// switch; only tests of `Outside`'s own form clear it, until
    /// `Outside` goes.
    pub inside: bool,
    /// Under `inside`, whether a flush takes one of E-01's one-writer
    /// times, drawn, not one tick (`disk`).
    pub e01: bool,
}

impl FullConfig {
    /// `base`: three servers, two clients, `orders` and `totals`, the
    /// leader-path world's faults, the scripted frames; each life's Node
    /// drives its own Raft over the world's disk (since H4c's switch).
    pub const BASE: FullConfig = FullConfig {
        name: "base",
        servers: 3,
        clients: 2,
        resources: &["orders", "totals"],
        chaos: Chaos {
            ticks: 400,
            crash_per_1000: 20,
            crash_min: 3,
            crash_span: 10,
            cut_per_1000: 20,
            cut_min: 5,
            cut_span: 10,
            loss_per_1000: 50,
            client_loss_per_1000: 20,
            delay_min: 1,
            delay_span: 3,
            write_per_1000: 0,
        },
        heal_ticks: 300,
        scripted: true,
        ring_cap: kernel::flow::RING_CAP,
        part_cap: kernel::flow::PART_CAP,
        queue_cap: kernel::flow::QUEUE_CAP,
        frame_budget: kernel::flow::FRAME_BUDGET,
        inside: true,
        e01: false,
    };

    /// `solo`: one server, one client, `orders`; crashes, no cut, no loss,
    /// one tick of delay.
    pub const SOLO: FullConfig = FullConfig {
        name: "solo",
        servers: 1,
        clients: 1,
        resources: &["orders"],
        chaos: Chaos {
            ticks: 400,
            crash_per_1000: 20,
            crash_min: 3,
            crash_span: 10,
            cut_per_1000: 0,
            cut_min: 1,
            cut_span: 1,
            loss_per_1000: 0,
            client_loss_per_1000: 0,
            delay_min: 1,
            delay_span: 1,
            write_per_1000: 0,
        },
        heal_ticks: 300,
        scripted: false,
        ring_cap: kernel::flow::RING_CAP,
        part_cap: kernel::flow::PART_CAP,
        queue_cap: kernel::flow::QUEUE_CAP,
        frame_budget: kernel::flow::FRAME_BUDGET,
        inside: true,
        e01: false,
    };

    /// `derive`: `base`, where server 0's lives run a deriver outside Rust
    /// (the deriver's page 6.4, R4b's pick 2). `base` keeps its lines, and
    /// its planted copies (RP7, RP8) theirs.
    pub const DERIVE: FullConfig = FullConfig { name: "derive", ..FullConfig::BASE };

    /// `crash`: `derive` with crashes three times as likely, so the
    /// deriver's server dies and comes back in nearly every seed (the
    /// deriver's page, 5.1 and 6.4, R4b's pick 8). Its servers' lives run
    /// the deriver only outside Rust.
    pub const CRASH: FullConfig =
        FullConfig { name: "crash", chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos }, ..FullConfig::BASE };

    /// `two`: `base`, where two servers' lives each run a deriver under
    /// one name outside Rust (the deriver's page, 5.1).
    pub const TWO: FullConfig = FullConfig { name: "two", ..FullConfig::BASE };

    /// `behind`, `cut` and `cut-one`: `derive` with `flow`'s ring at 8 KB,
    /// where the deriver pauses past the ring outside Rust; in the two cut
    /// rows the runner has the world cut the source's log (the deriver's
    /// page 5.1, R4c's picks 2 to 4).
    pub const BEHIND: FullConfig = FullConfig { name: "behind", ring_cap: 8 << 10, ..FullConfig::BASE };
    /// See [`FullConfig::BEHIND`].
    pub const CUT: FullConfig = FullConfig { name: "cut", ring_cap: 8 << 10, ..FullConfig::BASE };
    /// See [`FullConfig::BEHIND`].
    /// `cut-one` crashes as `crash` does, so its lives run records again
    /// (R4c's amendment 1: at `derive`'s rate no write was told
    /// `skipped`).
    pub const CUT_ONE: FullConfig = FullConfig {
        name: "cut-one",
        ring_cap: 8 << 10,
        chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos },
        ..FullConfig::BASE
    };

    /// `methods` (server/DESIGN.md 2.9, as built at S7): `base`'s world
    /// with no scripted frames, where the TypeScript clients call the
    /// methods of `totals`. The Rust driver's clients make no call, so it
    /// runs here as `base` would with no scripted frames.
    pub const METHODS: FullConfig = FullConfig { name: "methods", scripted: false, ..FullConfig::BASE };

    /// `churn` (the client's page 2.18; 2.21, C9c's pick 9 as amended):
    /// `base`'s world with `flow`'s part cap at 24 bytes, above the world's
    /// largest row and below two, so a picture of two rows or more comes in
    /// parts and no row is cut, and its frame budget at 4 KiB, so each
    /// whole picture, its place 8 KB, goes in a frame of its own; and a
    /// 1 KB ring, about two batches, so a client away for longer takes a
    /// picture again on its resume. It keeps
    /// `flow`'s own queue cap: one just above two pictures held a whole for
    /// ever (the page's 7.2 item 22). Its TypeScript clients churn; the Rust
    /// driver's clients run here as on `base`.
    pub const CHURN: FullConfig =
        FullConfig { name: "churn", ring_cap: 1 << 10, part_cap: 24, frame_budget: 4 << 10, ..FullConfig::BASE };

    /// `still` (the recorder page 5.4, as built at R6): `base`'s three servers, one client, `orders`
    /// alone and no chaos at all, for the recorder's counted pins.
    pub const STILL: FullConfig = FullConfig {
        name: "still",
        clients: 1,
        resources: &["orders"],
        chaos: Chaos {
            ticks: 16_000,
            crash_per_1000: 0,
            cut_per_1000: 0,
            loss_per_1000: 0,
            client_loss_per_1000: 0,
            delay_min: 1,
            delay_span: 1,
            ..FullConfig::BASE.chaos
        },
        scripted: false,
        ..FullConfig::BASE
    };

    /// `disk` (spec/SHELL.md 5.1, as built at H4c): `base`'s world, each
    /// flush taking one of E-01's one-writer times, drawn, and crashes
    /// three times as likely, as `crash`, so a crash often finds rows
    /// written and not yet flushed.
    pub const DISK: FullConfig = FullConfig {
        name: "disk",
        chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos },
        e01: true,
        ..FullConfig::BASE
    };

    /// `flow`'s dials as this configuration sets them; the past cap is
    /// always `flow`'s own. A replay makes each Node with them.
    #[must_use]
    pub const fn dials(&self) -> Dials {
        Dials {
            ring_cap: self.ring_cap,
            queue_cap: self.queue_cap,
            part_cap: self.part_cap,
            frame_budget: self.frame_budget,
            past_cap: kernel::flow::PAST_CAP,
        }
    }

    /// The configurations, by name, in the WASM build's order.
    pub const ALL: [&'static str; 12] =
        ["base", "solo", "derive", "crash", "two", "methods", "behind", "cut", "cut-one", "churn", "still", "disk"];

    /// A configuration by its name.
    #[must_use]
    pub fn named(name: &str) -> Option<FullConfig> {
        match name {
            "base" => Some(FullConfig::BASE),
            "solo" => Some(FullConfig::SOLO),
            "derive" => Some(FullConfig::DERIVE),
            "crash" => Some(FullConfig::CRASH),
            "two" => Some(FullConfig::TWO),
            "methods" => Some(FullConfig::METHODS),
            "behind" => Some(FullConfig::BEHIND),
            "cut" => Some(FullConfig::CUT),
            "cut-one" => Some(FullConfig::CUT_ONE),
            "churn" => Some(FullConfig::CHURN),
            "still" => Some(FullConfig::STILL),
            "disk" => Some(FullConfig::DISK),
            _ => None,
        }
    }
}

/// A message on the fake network.
#[derive(Debug)]
pub enum Msg {
    /// A Raft message between two copies of one group.
    Raft { resource: [u8; 16], group: u16, m: Box<pb::Message> },
    /// A dial of a link, from the end that dials.
    Dial { link: u32 },
    /// A frame, at its place in its direction.
    Frame { link: u32, seq: u32, bytes: Vec<u8> },
    /// The end of a link, at its place in its direction.
    Fin { link: u32, seq: u32 },
}

/// What a client is told, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientEvent {
    /// The link is up: the server's `HELLO` came. Its frame follows.
    Up { link: u32 },
    /// The link is down, or the dial failed.
    Down { link: u32 },
    /// A whole frame.
    Frame { link: u32, bytes: Vec<u8> },
}

/// One end of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndAt {
    /// A server's end, by Node's link number; none until the dial comes.
    Server { server: u32, link: Option<u32> },
    /// A client's end, by the client's own link number.
    Client { client: u32, link: u32 },
}

impl EndAt {
    fn endpoint(self) -> u32 {
        match self {
            EndAt::Server { server, .. } => server,
            EndAt::Client { client, .. } => client,
        }
    }
}

/// What travels in one direction of a link.
#[derive(Debug)]
enum Item {
    /// The dial, place 0 of the dialer's direction.
    Dial,
    Frame(Vec<u8>),
    Fin,
}

/// A link of the world. End 0 dialed end 1.
#[derive(Debug)]
struct Link {
    ends: [EndAt; 2],
    member: bool,
    /// The next place to send from each end.
    sent: [u32; 2],
    /// The next place each end takes, and what came early.
    next: [u32; 2],
    early: [BTreeMap<u32, Item>; 2],
    /// Whether each end has taken its first frame.
    opened: [bool; 2],
    /// Whether each end closed the link itself: it takes nothing more and
    /// is not told of the end.
    gone: [bool; 2],
    /// A member link whose server crashed: the tick its peer's end hears
    /// of it, as a socket's keepalive would.
    half: Option<u32>,
}

/// An input for Node, owned, waiting in its server's queue.
#[derive(Debug)]
enum In {
    LinkUp {
        link: u32,
        hello: Vec<u8>,
    },
    LinkDown {
        link: u32,
    },
    Frame {
        link: u32,
        bytes: Vec<u8>,
    },
    Raft {
        resource: [u8; 16],
        group: u16,
        fact: RaftFact,
    },
    LogFrom {
        link: u32,
        sub: u64,
        first: u64,
        cut: Vec<(u16, u64)>,
    },
    Past {
        link: u32,
        sub: u64,
        index: u64,
        batch: Vec<u8>,
        chain: u64,
    },
    /// Under `Inside`: the durable mark, a read-back's answer (each entry
    /// its index, term, batch and chain number) and a restore's piece.
    Durable {
        chain: u64,
    },
    Back {
        group: wire::tape::Group,
        entries: Vec<Held>,
    },
    Boot(Piece),
}

/// One server.
#[derive(Debug, Default)]
struct Srv {
    up: bool,
    life: u32,
    life_seed: u64,
    node: Option<Node>,
    out: NodeOut,
    /// This life's tape is the last.
    tapes: Vec<Tape>,
    /// How much of each life's tape was read out.
    read: Vec<u64>,
    copies: Vec<Copy>,
    /// Node's resource numbers in this life, each its id.
    numbers: BTreeMap<u64, [u8; 16]>,
    next_link: u32,
    /// Node's links, each its world link.
    ends: BTreeMap<u32, u32>,
    /// Node's links given `LinkUp`.
    upped: BTreeSet<u32>,
    /// Bytes handed out on each link since its last `Sent`.
    sent: BTreeMap<u32, u64>,
    queue: VecDeque<In>,
    woke: bool,
    /// The tick the main thread asked to step at, outside Rust: a
    /// deriver's pause ends then (the deriver's page 6.4, R4b's pick 5).
    due: Option<u32>,
    /// Whether Node woke the main thread for the last turn phase 8 gave.
    turn_woke: bool,
    /// Bytes of `Past` given in a row.
    past_run: u64,
    cut_until: u32,
    peers_until: u32,
}

/// One client's side of the world: what it is told, and its links.
#[derive(Debug, Default)]
struct Cli {
    inbox: VecDeque<ClientEvent>,
    links: BTreeMap<u32, u32>,
}

/// What a seed did, for the seed line and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub node_steps: u64,
    pub calls: u64,
    pub crashes: u64,
    pub cuts: u64,
    pub lost: u64,
    /// Gains of the lead: `Outside`'s `Gained` facts; under `Inside`, the
    /// terms of a group a copy was seen leading in after a step.
    pub gains: u64,
    pub drops: u64,
    pub raft_cuts: u64,
    pub links_made: u64,
    pub links_broken: u64,
    pub feeds: u64,
    /// Inputs waiting that went before a feed, its `Past`s past `past_cap`.
    pub paced: u64,
    pub local_batches: u64,
    pub local_ends: u64,
    pub heal: u64,
    /// Crashes of a server whose copy of a `totals` group led with a
    /// marked record on its disk past its commit index (the deriver's R4c
    /// pick 8, count a).
    pub marked_tail_kills: u64,
    /// `Past`s of `orders` given to local readers' feeds (count i of R4c's
    /// pick 8).
    pub pasts: u64,
    /// Fresh points asked, and ended reached and not (server/DESIGN.md
    /// 2.13, as built at S5c, pick 5).
    pub fresh_asked: u64,
    pub fresh_reached: u64,
    pub fresh_not: u64,
    /// Read states dropped as another life's (S5c's review).
    pub fresh_stale: u64,
    /// The most bytes any link's queue held in `flow`, over the lives
    /// that ended (CL5; the client's page 2.21, C9c's pick 9).
    pub flow_peak: u64,
    /// Under `Inside`, the disk's work (spec/SHELL.md 5.1, as built at
    /// H4c): flushes started, rows a crash lost, restores and read-backs
    /// answered.
    pub flushes: u64,
    pub rows_lost: u64,
    pub restores: u64,
    pub backs: u64,
}

/// Why a line call was refused before it was an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The server is down.
    Down,
    /// The bytes are not one tape event of a line call.
    Bytes(String),
}

/// One group's cut of its log by the world (the deriver's R4c pick 4): a
/// reader below the ring is fed from the index after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogCut {
    /// The group's number.
    pub group: u16,
    /// The last index cut.
    pub index: u64,
    /// Each slot's last sequence among the records up to `index`, by slot.
    pub at: Vec<(u16, u64)>,
}

/// The world.
#[derive(Debug)]
pub struct FullWorld {
    cfg: FullConfig,
    seed: u64,
    now: u32,
    servers: Vec<Srv>,
    journals: Vec<Journal>,
    /// Under `Inside`, each server's disk: its flushes and its log views.
    store: Vec<Store>,
    /// `durable`'s plant: the disk posts the durable mark as it writes the
    /// rows, before the flush lands (spec/SHELL.md 5.1, as built at H4c).
    early_mark: bool,
    /// Under `Inside`, a test's memory cap for Node's Raft, in place of the
    /// shell's: a small one makes the leaders ask read-backs.
    memory_cap: Option<u64>,
    /// Under `Inside` (`durable`), each entry any copy applied this seed,
    /// by group and index: its term.
    applied: BTreeMap<(([u8; 16], u16), u64), u64>,
    disks: Disks,
    /// The world's cuts of logs, by resource and group (the deriver's R4c
    /// pick 4).
    cuts: BTreeMap<([u8; 16], u16), LogCut>,
    links: BTreeMap<u32, Link>,
    next_link: u32,
    clients: Vec<Cli>,
    monitor: Monitor,
    pub counters: Counters,
    dials: Dials,
    /// The rule a plant switches off, if any.
    plant: Option<&'static str>,
    /// The trap table: for each server, its tape's address, its length
    /// before the step under way, the end of the room kept for that step's
    /// record, and, since R4, the address of its journal's cell (the
    /// journal's address and length). Made once; its address never moves.
    trap: Vec<u64>,
    /// `every` for each tape begun from here; `None` records nothing
    /// (`Tape::off`; spec/RECORDER.md 5.1, as built at R4).
    every: Option<u32>,
    /// Each local reader in log mode (call 3), by its server and sub, for
    /// the `flow` monitor.
    readers: BTreeMap<(u32, u64), Watch>,
    /// The buffer a take or a read fills: it only grows, and is never
    /// cleared, so a call's room costs nothing until it is filled.
    room: Vec<u8>,
    /// The fault seed's dial: one batch gone bad on a server's disk
    /// (spec/RECORDER.md 2.7, as built at R5).
    rot: Rot,
    /// The `fresh` monitor's record of each fresh point not yet ended, by
    /// its server and number: its resource's number, and a group the
    /// highest commit index on any server's disk at the call (S5c, pick 5).
    fresh: BTreeMap<(u32, u64), (u64, [u64; 2])>,
    /// The member links' messages the chaos lost, each to go again at its
    /// sender's next tick: sender, receiver, message (spec/SHELL.md 5.1,
    /// "Finishing H4c").
    again: Vec<(u32, u32, Msg)>,
}

/// A local reader in log mode the `flow` monitor watches: each batch it
/// gets must be a later batch of its group's log on its server's disk, and
/// none skipped when its cursor starts every slot at 0.
#[derive(Clone, Copy, Debug)]
struct Watch {
    id: [u8; 16],
    group: u16,
    from_zero: bool,
    /// The log index of the last batch it got.
    last: u64,
}

impl FullWorld {
    /// A world of `cfg`, with `flow`'s own dials.
    #[must_use]
    pub fn new(cfg: FullConfig) -> FullWorld {
        assert!(cfg.servers >= 1 && cfg.servers <= MAX_SERVERS && cfg.clients <= MAX_CLIENTS);
        let mut w = FullWorld {
            cfg,
            seed: 0,
            now: 0,
            servers: Vec::new(),
            journals: Vec::new(),
            store: Vec::new(),
            early_mark: false,
            applied: BTreeMap::new(),
            memory_cap: None,
            disks: Disks::default(),
            cuts: BTreeMap::new(),
            links: BTreeMap::new(),
            next_link: 0,
            clients: Vec::new(),
            monitor: Monitor::default(),
            counters: Counters::default(),
            dials: cfg.dials(),
            plant: None,
            trap: vec![0; ix(TRAP_ROW * MAX_SERVERS)],
            every: Some(1),
            readers: BTreeMap::new(),
            room: Vec::new(),
            rot: Rot::default(),
            fresh: BTreeMap::new(),
            again: Vec::new(),
        };
        w.reset(0);
        w
    }

    /// Other dials for `flow`, from the next reset on: a test's small ring.
    pub fn set_dials(&mut self, dials: Dials) {
        self.dials = dials;
    }

    /// The most bytes any link's queue held in `flow` this seed, over every
    /// life of every server, the lives still up among them (CL5).
    #[must_use]
    pub fn flow_peak(&self) -> u64 {
        let up = self.servers.iter().filter_map(|s| s.node.as_ref()).map(|n| n.flow().counts().peak);
        up.fold(self.counters.flow_peak, u64::max)
    }

    /// `flow`'s ring cap in bytes, for the lives to come: a small one has
    /// local readers fed the log below the ring.
    pub fn set_ring_cap(&mut self, cap: u64) {
        self.dials.ring_cap = cap;
    }

    /// The heal's calm ticks, for the seeds to come: the TypeScript clients'
    /// resend span, 1 to 2 s, needs more than the Rust driver's 300
    /// (server/DESIGN.md 2.1, as built at S4b, "The heal's length").
    pub fn set_heal_ticks(&mut self, n: u32) {
        self.cfg.heal_ticks = n;
    }

    /// `durable`'s plant, for the seeds to come: under `Inside`, the disk
    /// posts the durable mark as it writes the rows, before the flush
    /// lands.
    pub fn set_early_mark(&mut self, on: bool) {
        self.early_mark = on;
    }

    /// Under `Inside`, a test's memory cap for Node's Raft, for the lives to
    /// come: a small one makes the leaders ask read-backs.
    pub fn set_memory_cap(&mut self, cap: Option<u64>) {
        self.memory_cap = cap;
    }

    /// Under `Inside`, a server's disk. A view, for tests.
    #[must_use]
    pub fn disk(&self, server: u32) -> &Store {
        &self.store[ix(server)]
    }

    /// Switches one rule off before each Node step, from now on.
    pub fn set_plant(&mut self, plant: Option<&'static str>) {
        self.plant = plant;
    }

    /// The server whose disk has one batch go bad in each seed to come, or
    /// none: the fault seed's dial (spec/RECORDER.md 2.7, as built at R5).
    pub fn set_rot(&mut self, server: Option<u32>) {
        self.rot.set(server);
    }

    #[must_use]
    pub fn config(&self) -> &FullConfig {
        &self.cfg
    }

    /// A server's life.
    #[must_use]
    pub fn life(&self, server: u32) -> u32 {
        self.servers[ix(server)].life
    }

    /// A server's life's seed.
    #[must_use]
    pub fn life_seed(&self, server: u32) -> u64 {
        self.servers[ix(server)].life_seed
    }

    /// A server's Node, while it is up.
    #[must_use]
    pub fn node(&self, server: u32) -> Option<&Node> {
        self.servers[ix(server)].node.as_ref()
    }

    /// World time at the tick that is running, in milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> u64 {
        START_MS + u64::from(self.now)
    }

    /// The monitors' counts.
    #[must_use]
    pub fn monitor_counts(&self) -> crate::full_monitor::Counts {
        self.monitor.counts
    }

    /// `every` for each tape begun from here, `None` for a tape that
    /// records nothing (spec/RECORDER.md 5.1, as built at R4). The
    /// executive's trace moves with it only for `None`: it folds the
    /// running digest, which folds every step whatever `every` is. The seed
    /// line moves with it too, since R5: it folds the tapes (2.7).
    pub fn set_every(&mut self, every: Option<u32>) {
        assert!(every != Some(0), "full: every is 1 or more, or None for no tape");
        self.every = every;
    }

    /// `every` for the tapes begun from here.
    #[must_use]
    pub const fn every(&self) -> Option<u32> {
        self.every
    }

    /// The trap table (spec/RECORDER.md 2.5).
    #[must_use]
    pub fn trap_table(&self) -> &[u64] {
        &self.trap
    }

    /// A life's tape since its last read, which this read moves on.
    pub fn tape_since(&mut self, server: u32, life: u32) -> &[u8] {
        let s = &mut self.servers[ix(server)];
        let k = ix(life.checked_sub(1).expect("lives count from 1"));
        let from = s.read[k];
        let t = &s.tapes[k].buf;
        s.read[k] = len64(t);
        &t[ix64(from)..]
    }

    /// The tick a server's main thread asks to step at, outside Rust, or
    /// none: phase 8 gives it a turn at the first tick at or past it, then
    /// forgets it, as a life's start does (the deriver's page 6.4, R4b's
    /// pick 5).
    pub fn set_due(&mut self, server: u32, due: Option<u32>) {
        self.servers[ix(server)].due = due;
    }

    /// Whether Node woke the main thread of `server` for the last turn
    /// phase 8 gave it; false for a turn that only fell due.
    #[must_use]
    pub fn turn_woke(&self, server: u32) -> bool {
        self.servers[ix(server)].turn_woke
    }

    /// Gives this world's trap table to `other`, and takes `other`'s: the
    /// WASM module keeps one world a configuration, and one table for the
    /// instance, at one address, in the world in use. A `Vec` moved keeps
    /// its heap address.
    pub fn swap_trap(&mut self, other: &mut FullWorld) {
        core::mem::swap(&mut self.trap, &mut other.trap);
    }

    /// A life's whole tape.
    #[must_use]
    pub fn tape(&self, server: u32, life: u32) -> &[u8] {
        &self.servers[ix(server)].tapes[ix(life - 1)].buf
    }

    /// The journal of a server.
    #[must_use]
    pub fn journal(&self, server: u32) -> &Journal {
        &self.journals[ix(server)]
    }

    fn arm(&self) {
        match self.plant {
            Some(id) => rule::switch_off(id),
            None => rule::switch_all_on(),
        }
    }

    /// A new life of `server`: a new seed, Node and tape.
    fn new_life(&mut self, server: u32) {
        let s = &mut self.servers[ix(server)];
        s.life += 1;
        let seed16;
        (s.life_seed, seed16) = life_seed_of(self.seed, server, s.life);
        let members = members(self.cfg.servers);
        // Under `Inside` a life starts one past the last row a flush
        // covered: a crash lost the rest (spec/SHELL.md 5.1, as built at
        // H4c).
        let first = self.store[ix(server)].durable() + 1;
        let consensus = if self.cfg.inside {
            let d = inside_dials(first);
            Consensus::Inside(kernel::Dials { memory_cap: self.memory_cap.unwrap_or(d.memory_cap), ..d })
        } else {
            Consensus::Outside
        };
        let opts = NodeOpts {
            project: PROJECT,
            member: member_id(server),
            seed: seed16,
            members: &members,
            dials: self.dials,
            fresh_ms: FRESH_MS,
            session_ms: SESSION_MS,
            election_ms: ELECTION_MS,
            consensus,
        };
        let mut node = Node::new(&opts);
        if self.cfg.inside {
            // What each step did in its order, for `after-lapse`
            // (spec/SHELL.md 5.1, "Finishing H4c").
            node.keep_done();
        }
        s.node = Some(node);
        // A life numbers its points from 1: the last life's are gone.
        self.fresh.retain(|&(at, _), _| at != server);
        let header = Header { epoch: u64::from(s.life), member: member_id(server) };
        s.tapes.push(self.every.map_or_else(Tape::off, |every| Tape::new(&header, every)));
        if self.cfg.inside {
            self.journals[ix(server)].segment_at(u64::from(s.life), member_id(server), first);
        } else {
            self.journals[ix(server)].segment(u64::from(s.life), member_id(server));
        }
        s.read.push(0);
        s.up = true;
        s.due = None;
        // The trap table names the new life's tape at once, with no step
        // under way: an empty room, so a trap before its first step reads
        // none of the old life's tape as this one's.
        let t = &s.tapes.last().expect("pushed above").buf;
        let (ptr, len) = (crate::num::addr(t.as_ptr()), len64(t));
        let at = ix(TRAP_ROW * server);
        let cell = self.journals[ix(server)].cell();
        self.trap[at..at + 4].copy_from_slice(&[ptr, len, len, cell]);
    }

    // ---- Node's steps ----

    /// One Node step on an input, its record kept in room made first, then
    /// its monitors, then what it handed out.
    fn node_step(&mut self, server: u32, input: NodeIn<'_>, room: u64, out: &mut Out<'_, Msg>) {
        self.arm();
        self.told(server, &input);
        let kind = kind_of(&input);
        let seen = seen(&input);
        let roles: BTreeMap<u32, Role> = {
            let s = &self.servers[ix(server)];
            s.ends
                .iter()
                .filter_map(|(nl, wl)| {
                    self.links.get(wl).map(|l| (*nl, if l.member { Role::Member } else { Role::Client }))
                })
                .collect()
        };
        // Under `Inside`, a member frame's bytes, for the `journal`
        // monitor's check of its pointer form after the step (R12).
        let member_frame = match &input {
            NodeIn::Frame { link, bytes } if self.cfg.inside && roles.get(link) == Some(&Role::Member) => {
                Some(bytes.to_vec())
            }
            _ => None,
        };
        let Srv { node, tapes, out: nout, queue, .. } = &mut self.servers[ix(server)];
        let waiting = !queue.is_empty();
        let tape = tapes.last_mut().expect("a life has a tape");
        let len = len64(&tape.buf);
        tape.buf.reserve(ix64(room));
        for b in tape.buf.spare_capacity_mut().iter_mut().take(ix64(room)) {
            b.write(0);
        }
        let at = ix(TRAP_ROW * server);
        self.trap[at] = crate::num::addr(tape.buf.as_ptr());
        self.trap[at + 1] = len;
        self.trap[at + 2] = len + room;
        let node = node.as_mut().expect("a server up has a Node");
        nout.clear();
        node.step(input, tape, nout);
        if nout.wake {
            self.monitor.woke(server, out.now);
        }
        assert!(
            crate::num::addr(tape.buf.as_ptr()) == self.trap[at] && len64(&tape.buf) <= len + room,
            "monitor: world: server {server}'s tape outgrew the room kept for a step of kind {kind}: {} bytes past {room}",
            len64(&tape.buf) - len
        );
        // The step is done, so no step is under way: the row names the
        // whole tape with an empty room, and a trap in another server's step
        // or in a monitor reads this tape whole, its last digest with it
        // (spec/RECORDER.md 2.5, as fixed at R5).
        let whole = len64(&tape.buf);
        self.trap[at + 1] = whole;
        self.trap[at + 2] = whole;
        out.event();
        self.counters.node_steps += 1;
        out.trace.u8(T_NODE);
        out.trace.varint(u64::from(server));
        out.trace.u8(kind);
        out.trace.u64(tape.digest());
        let role = |l: u32| roles.get(&l).copied();
        self.monitor.step(server, &seen, waiting, nout, node, &role);
        self.handed(server, out);
        if let Some(f) = member_frame {
            self.pointed(server, len, &f);
        }
    }

    /// The `journal` monitor on a member frame's event, after its step and
    /// its rows are written (R12; spec/SHELL.md 5.1, "As built at H4c"): in
    /// its pointer form, the rows its list names are entry rows of the
    /// server's journal, each of the group, index and term of the type 1
    /// entry it stands for, and the frame put back from them is the frame
    /// Node took. Each row it names was handed to Node by an input, so the
    /// fault seed's rot never takes it (5.1, "The fault seed under
    /// `Inside`", as narrowed at step 2's check).
    fn pointed(&mut self, server: u32, at: u64, frame: &[u8]) {
        let tape = self.servers[ix(server)].tapes.last().expect("a life has a tape");
        let mut r = wire::num::Reader::new(&tape.buf[ix64(at)..]);
        let Ok(Event::Pointed { rows, frame: left, .. }) = r.tape_event() else { return };
        self.monitor.counts.pointers += 1;
        for c in wire::tape::chains(rows) {
            self.rot.read(server, c);
        }
        let journal = &self.journals[ix(server)];
        let mut whole = Vec::new();
        let put = wire::tape::put_back(left, rows, |c| journal.batch(c), &mut whole);
        assert!(
            put.is_ok() && whole == frame,
            "monitor: journal: server {server}: a frame in its pointer form does not put back whole from the rows its \
             list names ({put:?})"
        );
        let f = frame::read(frame, frame::CAP).expect("a frame in its pointer form read whole");
        let mut chains = wire::tape::chains(rows);
        for m in f.messages().filter(|m| m.verb == frame::APPEND) {
            let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
                continue;
            };
            let g = a.fields.head.group;
            for e in a.entries().filter(|e| e.batch.is_some()) {
                let c = chains.next().expect("a row for each batch: the frame put back whole");
                let row = journal.row(c).expect("a row named holds an entry: the frame put back whole");
                assert!(
                    (row.resource, row.group, row.index, row.term) == (g.resource, g.group, e.index, e.term),
                    "monitor: journal: server {server}: a frame in its pointer form names chain {c}, index {} of term \
                     {} of group {}, for entry {} of term {} of group {}",
                    row.index,
                    row.term,
                    row.group,
                    e.index,
                    e.term,
                    g.group
                );
            }
        }
    }

    /// What a step handed out: frames, closes, proposals, the wake.
    fn handed(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let s = &mut self.servers[ix(server)];
        let mut o = core::mem::take(&mut s.out);
        if o.wake {
            s.woke = true;
        }
        for (nl, f) in o.frames.drain(..) {
            let s = &mut self.servers[ix(server)];
            let Some(&wl) = s.ends.get(&nl) else { continue };
            *s.sent.entry(nl).or_insert(0) += len64(&f);
            self.send_item(wl, server, Item::Frame(f), out);
        }
        for (nl, _) in o.closed.drain(..) {
            let s = &mut self.servers[ix(server)];
            s.upped.remove(&nl);
            s.sent.remove(&nl);
            if let Some(wl) = s.ends.remove(&nl) {
                self.send_item(wl, server, Item::Fin, out);
                // This end is gone; the link stays until the other end
                // takes the frames and the end.
                if let Some(l) = self.links.get_mut(&wl) {
                    let d = if l.ends[0].endpoint() == server { 0 } else { 1 };
                    l.gone[d] = true;
                }
            }
        }
        for (resource, group, batch) in o.proposals.drain(..) {
            out.trace.u8(T_PROPOSE);
            out.trace.varint(u64::from(server));
            out.trace.varint(u64::from(group));
            out.trace.u64(digest(&batch));
            let mut made = Made::default();
            let s = &mut self.servers[ix(server)];
            let journal = &mut self.journals[ix(server)];
            let c = s
                .copies
                .iter_mut()
                .find(|c| c.group() == (resource, group))
                .expect("a proposal for a group this life opened");
            c.propose(batch, journal, &mut made);
            self.take_made(server, resource, group, made, out);
        }
        // A fresh point's read indexes, after the proposals (S5c, pick 4).
        for (resource, group, point) in o.reads.drain(..) {
            out.trace.u8(T_READ);
            out.trace.varint(u64::from(server));
            out.trace.varint(u64::from(group));
            out.trace.varint(point);
            let mut made = Made::default();
            let s = &mut self.servers[ix(server)];
            let journal = &mut self.journals[ix(server)];
            let c = s
                .copies
                .iter_mut()
                .find(|c| c.group() == (resource, group))
                .expect("a read index for a group this life opened");
            c.read_index(point, journal, &mut made);
            self.take_made(server, resource, group, made, out);
        }
        if self.cfg.inside {
            self.disk_out(server, &mut o, out);
            self.watch_copies(server, &o);
        }
        self.servers[ix(server)].out = o;
    }

    /// Under `Inside`, the monitors that read Node's copies after a step
    /// and the world's write of its rows (`raft`, `after-lapse`).
    fn watch_copies(&mut self, server: u32, o: &NodeOut) {
        let views = self.views(server);
        let done = self.servers[ix(server)].node.as_mut().map(Node::take_done).unwrap_or_default();
        let (store, journal) = (&self.store[ix(server)], &self.journals[ix(server)]);
        let entry = |(id, group): ([u8; 16], u16), index: u64| {
            let &(term, chain) = store.written.get(&(id, group))?.entries.get(&index)?;
            Some((term, journal.batch(chain)?))
        };
        for (key, index, term) in self.monitor.inside(server, &views, &entry, &o.rows, &done) {
            if self.applied.insert((key, index), term).is_none() {
                self.durable(key, index, term);
            }
        }
        self.counters.gains = self.monitor.leads_seen();
    }

    /// `durable` (spec/SHELL.md 5.1, as built at H4c), under `Inside`: an
    /// entry a copy applied, of group `key` at `index` in `term`, is in the
    /// flushed log of a majority of the servers. Checked at each apply,
    /// after each crash, and at the seed's end.
    ///
    /// # Panics
    /// `monitor: durable: ...` when it is not.
    fn durable(&self, key: ([u8; 16], u16), index: u64, term: u64) {
        let held = |d: &Store| d.flushed.get(&key).and_then(|l| l.entries.get(&index)).is_some_and(|e| e.0 == term);
        let n = len64(&self.store.iter().filter(|d| held(d)).collect::<Vec<_>>());
        assert!(
            2 * n > u64::from(self.cfg.servers),
            "monitor: durable: group {} index {index} of term {term}, applied, is in the flushed log of {n} of {} servers",
            key.1,
            self.cfg.servers
        );
    }

    /// Under `Inside`, Node's view of each copy up on `server`, by
    /// resource number and group.
    fn views(&self, server: u32) -> Vec<(([u8; 16], u16), kernel::CopyView)> {
        let s = &self.servers[ix(server)];
        let Some(node) = s.node.as_ref() else { return Vec::new() };
        let mut views = Vec::new();
        for (&number, &id) in &s.numbers {
            for g in 0..2u16 {
                if let Some(c) = node.copy(number, g) {
                    views.push(((id, g), c));
                }
            }
        }
        views
    }

    // ---- the world's disk, under `Inside` ----

    /// What a step handed the disk (spec/SHELL.md 5.1, as built at H4c):
    /// its rows written into the life's segment, a flush asked, its
    /// read-backs answered from the rows written, and its restores waiting
    /// for the mark; each answer into the queue after the step.
    fn disk_out(&mut self, server: u32, o: &mut NodeOut, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        for row in &o.rows {
            self.journals[k].put_node_row(row);
        }
        self.store[k].wrote(&o.rows);
        for r in o.restores.drain(..) {
            self.store[k].restore(r);
        }
        if o.flush || self.store[k].owed() {
            self.start_flush(server, out);
        }
        // `durable`'s plant: the mark as the rows are written.
        if o.flush && self.early_mark {
            let last = self.store[k].last();
            if let Some(chain) = self.store[k].post(last) {
                self.servers[k].queue.push_back(In::Durable { chain });
            }
        }
        for b in o.backs.drain(..) {
            let Some(entries) = self.store[k].back(&b, &self.journals[k]) else { continue };
            out.trace.u8(T_BACK);
            out.trace.varint(u64::from(server));
            out.trace.varint(u64::from(b.group.group));
            out.trace.varint(entries[0].0);
            out.trace.varint(len64(&entries));
            self.counters.backs += 1;
            for e in &entries {
                self.rot.read(server, e.3);
            }
            self.servers[k].queue.push_back(In::Back { group: b.group, entries });
        }
        self.serve_restores(server, out);
    }

    /// A flush asked: one starts, its ticks drawn, when none is under way;
    /// else one more is asked.
    fn start_flush(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let ticks = flush_ticks(self.cfg.e01, self.seed, server, self.store[k].count());
        if let Some(covers) = self.store[k].ask(self.now, ticks) {
            self.counters.flushes += 1;
            out.trace.u8(T_FLUSH);
            out.trace.varint(u64::from(server));
            out.trace.varint(covers);
            out.trace.varint(u64::from(ticks));
        }
    }

    /// At a server's tick, before its `Tick`: the flush under way lands if
    /// its time has come, Node is given the mark, a flush asked meanwhile
    /// starts, and the restores the mark now covers are answered.
    fn land(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let Some(covers) = self.store[k].land(self.now, &self.journals[k]) else { return };
        out.trace.u8(T_LANDED);
        out.trace.varint(u64::from(server));
        out.trace.varint(covers);
        if let Some(chain) = self.store[k].post(covers) {
            self.servers[k].queue.push_back(In::Durable { chain });
        }
        if self.store[k].again() || self.store[k].owed() {
            self.start_flush(server, out);
        }
        self.serve_restores(server, out);
    }

    /// The restores the durable mark covers, answered as `io`'s reader
    /// answers them: every row from chain 1 to the restore's last, in kind
    /// 6's pieces, into the queue.
    fn serve_restores(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        for r in self.store[k].ready() {
            // The fault seed's rot under `Inside`: the first batch a
            // restore applies goes bad as the disk reads it.
            if self.rot.armed(server) {
                let rows = self.journals[k].rows_to(r.last).expect("full: a restore's rows are all in the journal");
                let chain = first_applied(&rows, r.resource, |c| self.rot.unread(c));
                let _ = self.rot.restore(server, chain, &mut self.journals[k]);
                self.rot.read_to(server, r.last);
            }
            let rows = self.journals[k].rows_to(r.last).expect("full: a restore's rows are all in the journal");
            let ps = pieces(rows, PIECE);
            out.trace.u8(T_RESTORE);
            out.trace.varint(u64::from(server));
            out.trace.varint(r.last);
            out.trace.varint(len64(&ps));
            self.counters.restores += 1;
            for p in ps {
                self.servers[k].queue.push_back(In::Boot(p));
            }
        }
    }

    // ---- the logs, on either path ----

    /// The batch of entry `index` of a group's log on `server`, empty for
    /// Raft's own entry: the memory disk's under `Outside`, the journal's as
    /// written under `Inside`.
    fn entry_data(&self, server: u32, id: [u8; 16], group: u16, index: u64) -> Option<Vec<u8>> {
        if self.cfg.inside {
            self.held(server, id, group, index).map(|(_, b, _)| b.to_vec())
        } else {
            self.disks.get(server, id, group)?.entry(index).map(|e| e.data)
        }
    }

    /// Under `Inside`, entry `index` of a group's log on `server` as
    /// written: its term, its batch and its row's chain number.
    fn held(&self, server: u32, id: [u8; 16], group: u16, index: u64) -> Option<(u64, &[u8], u64)> {
        let &(term, chain) = self.store[ix(server)].written.get(&(id, group))?.entries.get(&index)?;
        Some((term, self.journals[ix(server)].batch(chain)?, chain))
    }

    /// The commit index of a group's hard state on `server`'s disk.
    fn hard_commit(&self, server: u32, id: [u8; 16], group: u16) -> Option<u64> {
        if self.cfg.inside {
            self.store[ix(server)].written.get(&(id, group)).map(|l| l.hard.2)
        } else {
            self.disks.get(server, id, group).map(|d| d.hard().1)
        }
    }

    /// Each copy up on `server`, in the order started: its group, the last
    /// index it was given to apply, and whether it leads.
    fn copies_of(&self, server: u32) -> Vec<(([u8; 16], u16), u64, bool)> {
        if !self.cfg.inside {
            let s = &self.servers[ix(server)];
            return s.copies.iter().map(|c| (c.group(), c.applied(), c.leads())).collect();
        }
        self.views(server).into_iter().map(|(g, c)| (g, c.applied, c.leads)).collect()
    }

    /// A drain's sends go on the network, its facts in the queue.
    fn take_made(&mut self, server: u32, resource: [u8; 16], group: u16, made: Made, out: &mut Out<'_, Msg>) {
        for (to, m) in made.sends {
            let d = digest_raft(&resource, group, &m);
            out.send(server, to, d, Msg::Raft { resource, group, m: Box::new(m) });
        }
        self.counters.fresh_stale += made.stale;
        let s = &mut self.servers[ix(server)];
        for fact in made.facts {
            match &fact {
                RaftFact::Gained { .. } => self.counters.gains += 1,
                RaftFact::Dropped { .. } => self.counters.drops += 1,
                RaftFact::Cut { .. } => self.counters.raft_cuts += 1,
                _ => {}
            }
            s.queue.push_back(In::Raft { resource, group, fact });
        }
    }

    /// Steps the server's Node through its queue and the log feed until
    /// both are empty.
    fn pump(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        loop {
            let s = &self.servers[ix(server)];
            if !s.up || s.node.is_none() {
                return;
            }
            let feed = if s.queue.is_empty() || s.past_run < self.dials.past_cap {
                self.feed(server)
            } else {
                // The inputs waiting go first; count it when a feed waits too.
                if self.feed(server).is_some() {
                    self.counters.paced += 1;
                }
                None
            };
            let next = match feed {
                Some(i) => {
                    if let In::Past { batch, .. } = &i {
                        self.servers[ix(server)].past_run += len64(batch);
                        let mut keys = wire::value::Keys::default();
                        let orders = resource_id(PROJECT, "orders");
                        if wire::batch::read(batch, &mut keys).is_ok_and(|b| b.head().resource == orders) {
                            self.counters.pasts += 1;
                        }
                    }
                    self.counters.feeds += 1;
                    i
                }
                None => {
                    let s = &mut self.servers[ix(server)];
                    match s.queue.pop_front() {
                        Some(i) => {
                            s.past_run = 0;
                            i
                        }
                        None => return,
                    }
                }
            };
            self.step_in(server, next, out);
        }
    }

    /// What the log feed gives next, if anything (server/DESIGN.md 2.11):
    /// a `LogFrom` owed, or the next entry below a feed's end.
    fn feed(&self, server: u32) -> Option<In> {
        let s = &self.servers[ix(server)];
        let node = s.node.as_ref()?;
        for f in node.feeds() {
            if f.owed {
                // The world's cut of the group's log, if any (the deriver's R4c pick 4).
                let (first, cut) = s
                    .numbers
                    .get(&f.resource)
                    .and_then(|id| self.cuts.get(&(*id, f.group)))
                    .map_or((1, Vec::new()), |c| (c.index + 1, c.at.clone()));
                return Some(In::LogFrom { link: f.link, sub: f.sub, first, cut });
            }
            let Some(next) = f.next.filter(|n| *n < f.to) else { continue };
            let id = *s.numbers.get(&f.resource).expect("a feed of a resource open");
            if self.cfg.inside {
                let (_, batch, chain) = self
                    .held(server, id, f.group, next)
                    .unwrap_or_else(|| panic!("monitor: world: the log lacks entry {next} below a feed"));
                let chain = if batch.is_empty() { 0 } else { chain };
                return Some(In::Past { link: f.link, sub: f.sub, index: next, batch: batch.to_vec(), chain });
            }
            let disk = self.disks.get(server, id, f.group).expect("a feed of a group with a disk");
            let e =
                disk.entry(next).unwrap_or_else(|| panic!("monitor: world: the log lacks entry {next} below a feed"));
            let chain = if e.data.is_empty() { 0 } else { self.journals[ix(server)].chain_of(id, f.group, next) };
            return Some(In::Past { link: f.link, sub: f.sub, index: next, batch: e.data, chain });
        }
        None
    }

    /// One queued input as Node's.
    fn step_in(&mut self, server: u32, i: In, out: &mut Out<'_, Msg>) {
        match i {
            In::LinkUp { link, hello } => {
                self.node_step(server, NodeIn::LinkUp { link, hello: &hello }, room_for(len64(&hello)), out);
            }
            In::LinkDown { link } => self.node_step(server, NodeIn::LinkDown { link }, 64, out),
            In::Frame { link, bytes } => {
                self.node_step(server, NodeIn::Frame { link, bytes: &bytes }, room_for(len64(&bytes)), out);
            }
            In::Raft { resource, group, fact } => self.fact(server, resource, group, &fact, out),
            In::LogFrom { link, sub, first, cut } => {
                // A cut's positions go on the tape with it: a slot and a sequence each.
                let room = 64 + 16 * u64::try_from(cut.len()).expect("a count fits 64 bits");
                let read = LogRead::From { first, cut: &cut };
                self.node_step(server, NodeIn::Log { link, sub, read }, room, out);
            }
            In::Past { link, sub, index, batch, chain } => {
                if self.cfg.inside && chain != 0 {
                    self.rot.read(server, chain);
                }
                let read = LogRead::Past { index, batch: &batch, chain };
                self.node_step(server, NodeIn::Log { link, sub, read }, 64 + len64(&batch), out);
            }
            In::Durable { chain } => self.node_step(server, NodeIn::Durable { chain }, 64, out),
            In::Back { group, entries } => {
                let es: Vec<Entry<'_>> = entries.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
                let chains: Vec<u64> = entries.iter().map(|e| e.3).collect();
                let first = entries[0].0;
                // The chain numbers go on the tape, each at most 10 bytes.
                let room = 128 + 10 * len64(&chains);
                self.node_step(server, NodeIn::Back { group, first, entries: &es, chains: &chains }, room, out);
            }
            In::Boot(p) => {
                let input = NodeIn::Boot { first: p.first, last: p.last, end: p.end, rows: &p.rows };
                self.node_step(server, input, 128, out);
            }
        }
    }

    /// The `journal` and `leader` monitors, on the input Node is about to
    /// take, as it takes it (server/DESIGN.md 2.1 and 5.2; at S4a's recheck
    /// fixes): each Raft fact in a copy's order, each journal pointer of an
    /// `Apply`, a tail or a `Past`, a `Past`'s group read from Node's own
    /// feed of that reader.
    fn told(&mut self, server: u32, input: &NodeIn<'_>) {
        match input {
            NodeIn::Raft { resource, group, fact } => {
                let at = |first: u64| (*resource, *group, first);
                self.monitor.fact(server, (*resource, *group), fact);
                match fact {
                    Fact::Apply { entry, first } => {
                        self.pointer(server, "an apply", at(*first), core::iter::once((entry.index, entry.data)));
                    }
                    Fact::Gained { tail, first, .. } | Fact::Dropped { tail, first, .. } => {
                        self.pointer(server, "a tail", at(*first), tail.iter().map(|e| (e.index, e.data)));
                    }
                    _ => {}
                }
            }
            NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain } } => {
                let s = &self.servers[ix(server)];
                let feed = s.node.as_ref().and_then(|n| n.feeds().find(|f| f.link == *link && f.sub == *sub));
                let f = feed.unwrap_or_else(|| {
                    panic!("monitor: journal: server {server}: a log read for reader {sub} on link {link}, which Node feeds no log")
                });
                let id = *s.numbers.get(&f.resource).expect("a feed of a resource open");
                let group = f.group;
                self.pointer(server, "a log read", (id, group, *chain), core::iter::once((*index, *batch)));
            }
            _ => {}
        }
    }

    /// The `journal` monitor: a pointer handed Node names the rows the
    /// server's journal holds for the fact's batches (server/DESIGN.md 5.2).
    fn pointer<'a>(
        &mut self,
        server: u32,
        what: &str,
        (resource, group, first): ([u8; 16], u16, u64),
        entries: impl Iterator<Item = (u64, &'a [u8])>,
    ) {
        self.monitor.counts.pointers += 1;
        if let Err(why) = self.journals[ix(server)].names(resource, group, first, entries) {
            panic!("monitor: journal: server {server} group {group}: {what}: {why}");
        }
    }

    /// A Raft fact, as Node's input. The `journal` and `leader` monitors
    /// read it as Node takes it, in [`FullWorld::node_step`].
    fn fact(&mut self, server: u32, resource: [u8; 16], group: u16, f: &RaftFact, out: &mut Out<'_, Msg>) {
        let (fact, room) = match f {
            RaftFact::Appended { index, term } => (Fact::Appended { index: *index, term: *term }, 64),
            RaftFact::Committed { index } => (Fact::Committed { index: *index }, 64),
            RaftFact::Apply { entry, first } => {
                let at = (entry.term, *first, entry.data.as_slice());
                let bad = self.rot.apply(server, (resource, group), at, &mut self.journals[ix(server)]);
                let e = Entry { index: entry.index, term: entry.term, data: bad.as_deref().unwrap_or(&entry.data) };
                let room = 128 + len64(&entry.data);
                self.node_step(server, raft_in(resource, group, Fact::Apply { entry: e, first: *first }), room, out);
                return;
            }
            RaftFact::Gained { term, tail, first } => {
                self.rot.gained(server, resource, group, *term);
                let t = tail_of(tail);
                let room = tail_room(tail);
                self.node_step(
                    server,
                    raft_in(resource, group, Fact::Gained { term: *term, tail: &t, first: *first }),
                    room,
                    out,
                );
                return;
            }
            RaftFact::Lost => (Fact::Lost, 64),
            RaftFact::Dropped { target, tail, first } => {
                let t = tail_of(tail);
                let room = tail_room(tail);
                let fact = Fact::Dropped { target: *target, tail: &t, first: *first };
                self.node_step(server, raft_in(resource, group, fact), room, out);
                return;
            }
            RaftFact::Cut { from } => (Fact::Cut { from: *from }, 64),
            RaftFact::Leader { term, leader } => (Fact::Leader { term: *term, leader: *leader }, 64),
            RaftFact::Read { index, point } => (Fact::Read { index: *index, point: *point }, 64),
        };
        self.node_step(server, raft_in(resource, group, fact), room, out);
    }

    // ---- links ----

    /// Sends an item from `from`'s end of link `wl`, at its place.
    fn send_item(&mut self, wl: u32, from: u32, item: Item, out: &mut Out<'_, Msg>) {
        let Some(l) = self.links.get_mut(&wl) else { return };
        let d = if l.ends[0].endpoint() == from { 0 } else { 1 };
        let to = l.ends[1 - d].endpoint();
        let seq = l.sent[d];
        l.sent[d] += 1;
        match item {
            Item::Frame(bytes) => out.send(from, to, digest(&bytes), Msg::Frame { link: wl, seq, bytes }),
            Item::Fin => out.send(from, to, u64::from(seq), Msg::Fin { link: wl, seq }),
            Item::Dial => out.send(from, to, u64::from(wl), Msg::Dial { link: wl }),
        }
    }

    /// Sends again each message the chaos lost on a member link from
    /// `server`, in the order lost, with its delay and loss drawn again; one
    /// whose link has ended is dropped (spec/SHELL.md 5.1, "Finishing H4c").
    fn send_again(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        if !self.again.iter().any(|(from, _, _)| *from == server) {
            return;
        }
        for (from, to, msg) in core::mem::take(&mut self.again) {
            if from != server {
                self.again.push((from, to, msg));
                continue;
            }
            let (wl, d) = match &msg {
                Msg::Dial { link } => (*link, u64::from(*link)),
                Msg::Frame { link, bytes, .. } => (*link, digest(bytes)),
                Msg::Fin { link, seq } => (*link, u64::from(*seq)),
                Msg::Raft { .. } => continue,
            };
            if self.links.contains_key(&wl) {
                out.send(from, to, d, msg);
            }
        }
    }

    /// Ends a link at once: each end still open is told, a Node's by a
    /// `LinkDown` in its queue, a client's by a down event.
    fn break_link(&mut self, wl: u32) {
        let Some(l) = self.links.remove(&wl) else { return };
        self.counters.links_broken += 1;
        for (e, gone) in l.ends.into_iter().zip(l.gone) {
            if gone {
                continue;
            }
            match e {
                EndAt::Server { server, link: Some(nl) } => {
                    let s = &mut self.servers[ix(server)];
                    s.ends.remove(&nl);
                    s.sent.remove(&nl);
                    if s.upped.remove(&nl) {
                        s.queue.push_back(In::LinkDown { link: nl });
                    }
                }
                EndAt::Server { link: None, .. } => {}
                EndAt::Client { client, link } => {
                    let c = &mut self.clients[ix(client - self.cfg.servers)];
                    if c.links.get(&link) == Some(&wl) {
                        c.links.remove(&link);
                        c.inbox.push_back(ClientEvent::Down { link });
                    }
                }
            }
        }
    }

    /// Breaks every link of a server, or only its member links.
    fn break_links_of(&mut self, server: u32, members_only: bool) {
        let mine: Vec<u32> = self
            .links
            .iter()
            .filter(|(_, l)| (!members_only || l.member) && l.ends.iter().any(|e| e.endpoint() == server))
            .map(|(wl, _)| *wl)
            .collect();
        for wl in mine {
            self.break_link(wl);
        }
    }

    /// An item reached end `r` of link `wl`, in its order.
    fn take_item(&mut self, wl: u32, r: u32, item: Item, out: &mut Out<'_, Msg>) {
        let Some(l) = self.links.get_mut(&wl) else { return };
        if matches!(item, Item::Dial) {
            // Place 0 of the dialer's direction: the end dialed is made,
            // and what the dialer sent after its dial is taken behind it.
            if let EndAt::Server { server, link: None } = l.ends[ix(r)] {
                self.accept(wl, server, out);
            }
            return;
        }
        if l.gone[ix(r)] {
            if matches!(item, Item::Fin) {
                self.links.remove(&wl);
            } else if l.half.is_some() && self.servers[ix(l.ends[ix(r)].endpoint())].up {
                // A frame reached a server that crashed and came back on a
                // link of its old life: the link ends at once, as a reset.
                self.break_link(wl);
            }
            return;
        }
        let end = l.ends[ix(r)];
        let first = !l.opened[ix(r)];
        l.opened[ix(r)] = true;
        match (end, item) {
            (EndAt::Server { server, link: Some(nl) }, Item::Fin) => {
                self.links.remove(&wl);
                let s = &mut self.servers[ix(server)];
                s.ends.remove(&nl);
                s.sent.remove(&nl);
                if s.upped.remove(&nl) {
                    s.queue.push_back(In::LinkDown { link: nl });
                }
            }
            (EndAt::Client { client, link }, Item::Fin) => {
                self.links.remove(&wl);
                let c = &mut self.clients[ix(client - self.cfg.servers)];
                c.links.remove(&link);
                c.inbox.push_back(ClientEvent::Down { link });
                trace_client_in(out, client, 2, link);
            }
            (EndAt::Server { server, link: Some(nl) }, Item::Frame(bytes)) => {
                if first {
                    let Some((hello, rest)) = split_first(&bytes) else {
                        self.break_link(wl);
                        return;
                    };
                    let s = &mut self.servers[ix(server)];
                    s.upped.insert(nl);
                    s.queue.push_back(In::LinkUp { link: nl, hello });
                    if let Some(rest) = rest {
                        s.queue.push_back(In::Frame { link: nl, bytes: rest });
                    }
                    if r == 0 {
                        // The dialer's own `HELLO` goes back.
                        let mut f = Vec::new();
                        s.node.as_ref().expect("a server up has a Node").hello(nl, &mut f);
                        self.send_item(wl, server, Item::Frame(f), out);
                    }
                } else {
                    self.servers[ix(server)].queue.push_back(In::Frame { link: nl, bytes });
                }
            }
            (EndAt::Client { client, link }, Item::Frame(bytes)) => {
                let c = &mut self.clients[ix(client - self.cfg.servers)];
                if first {
                    c.inbox.push_back(ClientEvent::Up { link });
                    trace_client_in(out, client, 1, link);
                }
                c.inbox.push_back(ClientEvent::Frame { link, bytes });
                trace_client_in(out, client, 3, link);
            }
            (EndAt::Server { link: None, .. }, _) | (_, Item::Dial) => {}
        }
    }

    /// A frame or an end came: it is taken in its order, with any that came
    /// early behind it.
    fn arrive(&mut self, wl: u32, to: u32, seq: u32, item: Item, out: &mut Out<'_, Msg>) {
        let Some(l) = self.links.get_mut(&wl) else { return };
        let r: u32 = if l.ends[1].endpoint() == to { 1 } else { 0 };
        l.early[ix(r)].insert(seq, item);
        loop {
            let Some(l) = self.links.get_mut(&wl) else { return };
            let want = l.next[ix(r)];
            let Some(item) = l.early[ix(r)].remove(&want) else { return };
            l.next[ix(r)] = want + 1;
            self.take_item(wl, r, item, out);
        }
    }

    /// The lower server of each pair dials the higher, when both are up,
    /// neither is cut and the pair has no link.
    fn dial_members(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        for peer in server + 1..self.cfg.servers {
            if !self.servers[ix(peer)].up || self.is_cut(server) || self.is_cut(peer) {
                continue;
            }
            // A link counts while this end is open, though its peer's may
            // be gone with a crash it has not heard of yet.
            let linked = self.links.values().any(|l| {
                let mine = l.ends.iter().zip(l.gone).any(|(e, gone)| e.endpoint() == server && !gone);
                l.member && mine && l.ends.iter().any(|e| e.endpoint() == peer)
            });
            if linked {
                continue;
            }
            let s = &mut self.servers[ix(server)];
            let nl = s.next_link;
            s.next_link += 1;
            let wl = self
                .new_link([EndAt::Server { server, link: Some(nl) }, EndAt::Server { server: peer, link: None }], true);
            self.servers[ix(server)].ends.insert(nl, wl);
            out.trace.u8(T_DIAL);
            out.trace.varint(u64::from(wl));
            out.trace.varint(u64::from(server));
            out.trace.varint(u64::from(peer));
            self.send_item(wl, server, Item::Dial, out);
        }
    }

    fn is_cut(&self, server: u32) -> bool {
        let s = &self.servers[ix(server)];
        s.cut_until > self.now || s.peers_until > self.now
    }

    fn new_link(&mut self, ends: [EndAt; 2], member: bool) -> u32 {
        let wl = self.next_link;
        self.next_link += 1;
        self.counters.links_made += 1;
        let early = [BTreeMap::new(), BTreeMap::new()];
        let l =
            Link { ends, member, sent: [0, 0], next: [0, 0], early, opened: [false; 2], gone: [false; 2], half: None };
        self.links.insert(wl, l);
        wl
    }

    /// A dial reached a server: its end is made, and its `HELLO` goes back
    /// first.
    fn accept(&mut self, wl: u32, server: u32, out: &mut Out<'_, Msg>) {
        let Some(l) = self.links.get_mut(&wl) else { return };
        let s = &mut self.servers[ix(server)];
        let nl = s.next_link;
        s.next_link += 1;
        l.ends[1] = EndAt::Server { server, link: Some(nl) };
        s.ends.insert(nl, wl);
        let mut f = Vec::new();
        s.node.as_ref().expect("a server up has a Node").hello(nl, &mut f);
        self.send_item(wl, server, Item::Frame(f), out);
    }

    // ---- the line, for the driver ----

    /// One line call, given as its tape event's bytes (SHAPES 10.4: kind,
    /// length, body, as `world/line.ts` makes the body). Node fills a
    /// buffer of the room a take or a read names, and `buf` ends as the
    /// bytes it filled, and empty for the other calls. Gives the call's
    /// result.
    ///
    /// # Errors
    /// A server down, or bytes that are not one call's event.
    pub fn line(
        &mut self,
        server: u32,
        event: &[u8],
        buf: &mut Vec<u8>,
        out: &mut Out<'_, Msg>,
    ) -> Result<u64, Refusal> {
        if !self.servers[ix(server)].up {
            return Err(Refusal::Down);
        }
        let mut r = wire::num::Reader::new(event);
        let e = r.tape_event().map_err(|b| Refusal::Bytes(format!("{b:?}")))?;
        if !r.is_done() {
            return Err(Refusal::Bytes(String::from("bytes after the event")));
        }
        self.pump(server, out);
        self.counters.calls += 1;
        // The room grows to the largest asked and is never zeroed: Node
        // writes each byte it fills, and only those are copied out.
        let mut fill = core::mem::take(&mut self.room);
        let call = match e {
            Event::HandIn(b) => LineCall::HandIn(b),
            Event::Take { room } => LineCall::Take(grown(&mut fill, room)),
            Event::Sub { link, message } => LineCall::Sub { link, message },
            Event::Drain { room } => LineCall::Drain { room },
            Event::Read { resource, room, form, operands } => {
                LineCall::Read { resource, form, operands, buf: grown(&mut fill, room) }
            }
            Event::Listen { resource, on, fields } => LineCall::Listen { resource, on, fields },
            Event::Open { name, options } => LineCall::Open { name, options },
            Event::Close { resource } => LineCall::Close { resource },
            Event::Fresh { resource } => LineCall::Fresh { resource },
            _ => return Err(Refusal::Bytes(String::from("not a line call"))),
        };
        let fresh = if let LineCall::Fresh { resource } = &call { Some(self.commits(server, *resource)) } else { None };
        let opened = if let LineCall::Open { name, .. } = &call { Some(String::from(*name)) } else { None };
        let closed = if let LineCall::Close { resource } = &call { Some(*resource) } else { None };
        let local = if let LineCall::Sub { message, .. } = &call { Some(message.to_vec()) } else { None };
        let took = matches!(call, LineCall::Take(_));
        let filled = matches!(call, LineCall::Take(_) | LineCall::Read { .. });
        if took {
            self.monitor.took(server);
        }
        self.node_step(server, NodeIn::Line(call), room_for(len64(event)), out);
        let result = self.servers[ix(server)].out.line;
        if let Some(want) = fresh {
            self.counters.fresh_asked += 1;
            let old = self.fresh.insert((server, result), want);
            assert!(old.is_none(), "monitor: fresh: server {server} gave point {result} twice in a life");
        }
        buf.clear();
        if filled {
            buf.extend_from_slice(&fill[..ix64(result)]);
        }
        self.room = fill;
        if let Some(m) = local {
            self.watch(server, &m);
        }
        if took {
            self.taken(server, buf);
        }
        out.trace.u8(T_CALL);
        out.trace.varint(u64::from(server));
        out.trace.u64(digest(event));
        out.trace.varint(result);
        if let Some(name) = opened {
            if !self.servers[ix(server)].numbers.contains_key(&result) {
                self.start_copies(server, result, &name, out);
            }
        }
        if let Some(number) = closed {
            let s = &mut self.servers[ix(server)];
            if let Some(id) = s.numbers.remove(&number) {
                s.copies.retain(|c| c.group().0 != id);
                self.monitor.copies_end(server, id);
            }
        }
        self.pump(server, out);
        Ok(result)
    }

    /// The `fresh` monitor at a call 9 of `server` on resource `number`:
    /// the resource's number, and for each of its groups the highest commit
    /// index on any server's disk, which a reached point's copy must have
    /// applied (server/DESIGN.md 2.13, as built at S5c, pick 5). A resource
    /// not open is Node's to refuse: it gives no groups.
    fn commits(&self, server: u32, number: u64) -> (u64, [u64; 2]) {
        let mut want = [0; 2];
        let Some(&id) = self.servers[ix(server)].numbers.get(&number) else { return (number, want) };
        for (g, w) in (0u16..).zip(&mut want) {
            for s in 0..self.cfg.servers {
                if let Some(commit) = self.hard_commit(s, id, g) {
                    *w = (*w).max(commit);
                }
            }
        }
        (number, want)
    }

    /// The `fresh` monitor at a take's kind 12 item: the point was asked
    /// and not ended before, and, when reached, the server's copy of each
    /// group of its resource has applied what the call saw committed.
    fn fresh_ended(&mut self, server: u32, body: &[u8]) {
        let mut b = wire::num::Reader::new(body);
        let point = b.varint().expect("monitor: fresh: a kind 12 item names its point");
        let state = b.u8().expect("monitor: fresh: a kind 12 item says whether it was reached");
        assert!(
            b.is_done() && state <= 1,
            "monitor: fresh: server {server}'s kind 12 item for point {point} is not one form"
        );
        let (number, want) = self.fresh.remove(&(server, point)).unwrap_or_else(|| {
            panic!("monitor: fresh: server {server} ended point {point}, not asked or ended before")
        });
        if state == 1 {
            self.counters.fresh_not += 1;
            return;
        }
        self.counters.fresh_reached += 1;
        let node = self.servers[ix(server)].node.as_ref().expect("a server that took has a Node");
        for (g, w) in (0u16..).zip(want) {
            let (group, _) = node.group(number, g).unwrap_or_else(|| {
                panic!("monitor: fresh: server {server} reached point {point} of a resource not open")
            });
            assert!(
                group.applied() >= w,
                "monitor: fresh: server {server} reached point {point} with group {g} applied to {}, below the commit \
                 index {w} a copy held at the call",
                group.applied()
            );
        }
    }

    /// Call 3's message: a `SUB` in log mode starts a watch, an `END` ends
    /// one. Node read the message first, so it reads.
    fn watch(&mut self, server: u32, m: &[u8]) {
        let body = &m[ix(frame::MESSAGE_HEAD)..];
        match m[0] {
            frame::SUB => {
                let s = wire::flow::sub(body).expect("a call 3 Node took reads");
                self.readers.remove(&(server, s.sub));
                if s.mode == wire::flow::LOG {
                    let mut cursor = s.cursor;
                    let from_zero = s.cursor.left() > 0 && cursor.all(|(_, v)| v.seq() == 0);
                    let w = Watch { id: s.resource, group: s.group, from_zero, last: 0 };
                    self.readers.insert((server, s.sub), w);
                }
            }
            _ => {
                let e = wire::flow::end(body).expect("a call 3 Node took reads");
                self.readers.remove(&(server, e.sub));
            }
        }
    }

    /// The `flow` monitor on a take's items of kinds 1 and 11: each batch a
    /// local reader gets is a later batch of its group's log on this
    /// server's disk, and one from 0 skips none; an end ends its watch.
    /// And `node-asks` on its kind 9 items, each the answer to an own ask
    /// or, since S7a, to a write a run handed in. And `world` on kind 13:
    /// only last, with no body, after another item (SHAPES 10.3).
    fn taken(&mut self, server: u32, items: &[u8]) {
        let mut r = wire::num::Reader::new(items);
        let mut seen = 0u32;
        while !r.is_done() {
            let kind = r.u8().expect("monitor: flow: a take's item has its kind");
            let len = r.u32().expect("monitor: flow: a take's item has its length");
            let body = r.take(u64::from(len)).expect("monitor: flow: a take's item is whole");
            seen += 1;
            if kind == ITEM_MORE {
                assert!(
                    len == 0 && r.is_done() && seen > 1,
                    "monitor: world: server {server}'s take holds kind 13 with {len} bytes of body, as item {seen}, \
                     {}: only last, with no body, after another item",
                    if r.is_done() { "last" } else { "not last" }
                );
                continue;
            }
            if kind == ITEM_ANSWERS {
                // `node-asks`: the answer to an own ask (since S5a).
                let mut b = wire::num::Reader::new(body);
                let link = b.u32().expect("monitor: node-asks: a kind 9 item names its local link");
                let ask = b.varint().expect("monitor: node-asks: a kind 9 item names its ask");
                let number = b.varint().expect("monitor: node-asks: a kind 9 item names its number in a run");
                self.monitor.took_answer(server, link, ask, number);
                continue;
            }
            if kind == ITEM_FRESH {
                self.fresh_ended(server, body);
                continue;
            }
            if kind != ITEM_BATCH && kind != ITEM_ENDED {
                continue;
            }
            let start = wire::num::Reader::new(body);
            let mut b = start;
            let sub = b.varint().expect("monitor: flow: a local item names its sub");
            if kind == ITEM_ENDED {
                self.readers.remove(&(server, sub));
                self.counters.local_ends += 1;
                continue;
            }
            self.counters.local_batches += 1;
            let w = self.readers.get(&(server, sub)).copied();
            let w =
                w.unwrap_or_else(|| panic!("monitor: flow: server {server} gave a batch to reader {sub}, not open"));
            let id = b.take(16).expect("monitor: flow: a batch item names its resource");
            let group = b.u16().expect("monitor: flow: a batch item names its group");
            assert!(id == w.id && group == w.group, "monitor: flow: reader {sub} got a batch of another group");
            let batch = &body[b.since(start).len()..];
            let mut at = w.last + 1;
            loop {
                let e = self.entry_data(server, w.id, w.group, at).unwrap_or_else(|| {
                    panic!(
                        "monitor: flow: reader {sub} on server {server} got a batch not in its log past index {}",
                        w.last
                    )
                });
                if e == batch {
                    break;
                }
                assert!(
                    e.is_empty() || !w.from_zero,
                    "monitor: flow: reader {sub} on server {server} skipped the batch at index {at}"
                );
                at += 1;
            }
            if let Some(w) = self.readers.get_mut(&(server, sub)) {
                w.last = at;
            }
        }
    }

    /// One line call given as its tape event's kind and body (the WASM
    /// export `full_line`'s form). `filled` ends as the bytes a take or a
    /// read filled, and empty for the other calls.
    ///
    /// # Errors
    /// As [`FullWorld::line`].
    pub fn line_call(
        &mut self,
        server: u32,
        kind: u8,
        body: &[u8],
        filled: &mut Vec<u8>,
        out: &mut Out<'_, Msg>,
    ) -> Result<u64, Refusal> {
        let mut event = Vec::with_capacity(body.len() + 11);
        event.push(kind);
        wire::num::put_varint(&mut event, len64(body));
        event.extend_from_slice(body);
        self.line(server, &event, filled, out)
    }

    /// A resource opened in this life: a copy of each of its two groups.
    fn start_copies(&mut self, server: u32, number: u64, name: &str, out: &mut Out<'_, Msg>) {
        let id = resource_id(PROJECT, name);
        self.servers[ix(server)].numbers.insert(number, id);
        // Under `Inside` Node starts its own copies, from the journal when
        // it holds rows.
        if self.cfg.inside {
            return;
        }
        for group in 0..2u16 {
            let disk = self.disks.of(self.cfg.servers, server, id, group);
            out.trace.u8(T_COPY);
            out.trace.varint(u64::from(server));
            out.trace.varint(u64::from(group));
            out.trace.varint(disk.last());
            self.monitor.copy_starts(server, (id, group), disk.hard());
            let mut made = Made::default();
            let s = &mut self.servers[ix(server)];
            let jitter = jitter_seed(s.life_seed, &id, group);
            let c =
                Copy::start((server, s.life), (id, group), &disk, jitter, &mut self.journals[ix(server)], &mut made);
            s.copies.push(c);
            self.take_made(server, id, group, made, out);
        }
    }

    // ---- clients, for the driver ----

    /// The client's next event, if any.
    pub fn client_next(&mut self, client: u32) -> Option<ClientEvent> {
        self.clients[ix(client - self.cfg.servers)].inbox.pop_front()
    }

    /// The client's next event in the WASM export `full_next`'s form: a
    /// byte for its kind (1 up, 2 down, 3 a frame), its link as a `u32` low
    /// byte first, then a frame's bytes. False, `bytes` empty, when there is
    /// none.
    pub fn client_next_bytes(&mut self, client: u32, bytes: &mut Vec<u8>) -> bool {
        bytes.clear();
        let Some(e) = self.client_next(client) else { return false };
        let (kind, link, frame) = match e {
            ClientEvent::Up { link } => (1, link, Vec::new()),
            ClientEvent::Down { link } => (2, link, Vec::new()),
            ClientEvent::Frame { link, bytes } => (3, link, bytes),
        };
        bytes.push(kind);
        bytes.extend_from_slice(&link.to_le_bytes());
        bytes.extend_from_slice(&frame);
        true
    }

    /// A client dials `address` as its link `link`. An address no server
    /// has fails at once: a down event.
    pub fn client_dial(&mut self, client: u32, link: u32, address: &[u8], out: &mut Out<'_, Msg>) {
        out.trace.u8(T_CLIENT_OUT);
        out.trace.varint(u64::from(client));
        out.trace.u8(1);
        out.trace.varint(u64::from(link));
        out.trace.bytes(address);
        let server = (0..self.cfg.servers).find(|&k| ADDRESSES[ix(k)].as_bytes() == address);
        let c = &mut self.clients[ix(client - self.cfg.servers)];
        let Some(server) = server.filter(|_| !c.links.contains_key(&link)) else {
            c.inbox.push_back(ClientEvent::Down { link });
            return;
        };
        let wl = self.new_link([EndAt::Client { client, link }, EndAt::Server { server, link: None }], false);
        self.clients[ix(client - self.cfg.servers)].links.insert(link, wl);
        out.trace.u8(T_DIAL);
        out.trace.varint(u64::from(wl));
        out.trace.varint(u64::from(client));
        out.trace.varint(u64::from(server));
        self.send_item(wl, client, Item::Dial, out);
    }

    /// A client sends a whole frame on its link; nothing on a link not up.
    pub fn client_send(&mut self, client: u32, link: u32, bytes: &[u8], out: &mut Out<'_, Msg>) {
        out.trace.u8(T_CLIENT_OUT);
        out.trace.varint(u64::from(client));
        out.trace.u8(3);
        out.trace.varint(u64::from(link));
        out.trace.u64(digest(bytes));
        let Some(&wl) = self.clients[ix(client - self.cfg.servers)].links.get(&link) else { return };
        if !self.links.get(&wl).is_some_and(|l| l.opened[0]) {
            return;
        }
        self.send_item(wl, client, Item::Frame(bytes.to_vec()), out);
    }

    /// A client closes its link.
    pub fn client_close(&mut self, client: u32, link: u32, out: &mut Out<'_, Msg>) {
        out.trace.u8(T_CLIENT_OUT);
        out.trace.varint(u64::from(client));
        out.trace.u8(2);
        out.trace.varint(u64::from(link));
        let Some(wl) = self.clients[ix(client - self.cfg.servers)].links.remove(&link) else { return };
        self.send_item(wl, client, Item::Fin, out);
        if let Some(l) = self.links.get_mut(&wl) {
            l.gone[0] = true;
        }
    }

    // ---- the end of a seed ----

    /// Every copy of each group on a server up applied the same last index,
    /// and no server's main thread is owed a turn: a life the heal starts
    /// wakes its main thread, and a lone copy is always at one index, so
    /// without that the heal could end before the turn that takes the
    /// life's kind 10 items (server/DESIGN.md 2.1, "No turn owed at the
    /// end"). Under `Inside`, each group also has a copy that leads and has
    /// applied every entry its log holds (spec/SHELL.md 5.1, as built at
    /// H4c): a copy that restarts knows only the commit its hard state
    /// flushed, and an entry committed past it applies once a leader
    /// commits one of its own term after it, so without that a lone copy
    /// could end the seed below a write told `done`.
    #[must_use]
    pub fn unsettled(&self) -> Option<String> {
        let mut last: BTreeMap<([u8; 16], u16), (u32, u64)> = BTreeMap::new();
        let mut opened = None;
        for k in 0..self.cfg.servers {
            let s = &self.servers[ix(k)];
            if !s.up {
                return Some(format!("server {k} is down"));
            }
            if !s.queue.is_empty() {
                return Some(format!("server {k} has inputs waiting"));
            }
            if s.woke {
                return Some(format!("server {k}'s main thread is owed a turn"));
            }
            if self.cfg.inside && self.store[ix(k)].busy() {
                return Some(format!("server {k}'s disk has a flush or a restore under way"));
            }
            let copies = self.copies_of(k);
            let n = len64(&copies);
            if *opened.get_or_insert(n) != n {
                return Some(format!("server {k} has not opened every resource"));
            }
            for (group, at, _) in copies {
                match last.get(&group) {
                    Some(&(other, a)) if a != at => {
                        return Some(format!("group {}: server {other} applied {a}, server {k} {at}", group.1));
                    }
                    _ => {
                        last.insert(group, (k, at));
                    }
                }
            }
        }
        if self.cfg.inside {
            let mut led = BTreeSet::new();
            for k in 0..self.cfg.servers {
                for (group, v) in self.views(k).into_iter().filter(|c| c.1.leads) {
                    let held = self.store[ix(k)].written.get(&group).and_then(|l| l.entries.keys().last().copied());
                    let held = held.unwrap_or(0);
                    if v.applied < held {
                        return Some(format!(
                            "group {}: its leader, server {k}, applied {} of the {held} entries its log holds",
                            group.1, v.applied
                        ));
                    }
                    led.insert(group);
                }
            }
            if let Some(group) = last.keys().find(|g| !led.contains(*g)) {
                return Some(format!("group {}: no copy leads", group.1));
            }
        }
        None
    }

    /// Each server's copies in words, for a seed that does not settle.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut t = String::new();
        for (k, s) in self.servers.iter().enumerate() {
            t.push_str(&format!("server {k} life {} up {}:\n", s.life, s.up));
            for c in &s.copies {
                t.push_str(&format!("  {:02x?} {}\n", &c.group().0[..2], c.describe()));
            }
            if let Some(node) = s.node.as_ref().filter(|_| self.cfg.inside) {
                for (&number, id) in &s.numbers {
                    for g in 0..2u16 {
                        t.push_str(&format!("  {:02x?} group {g} {:?}\n", &id[..2], node.copy(number, g)));
                    }
                }
                let d = &self.store[k];
                t.push_str(&format!("  disk last {} durable {} busy {}\n", d.last(), d.durable(), d.busy()));
            }
            t.push_str(&format!("  ends {:?} upped {:?} queue {}\n", s.ends, s.upped, s.queue.len()));
        }
        for (k, c) in self.clients.iter().enumerate() {
            t.push_str(&format!("client {k} links {:?} inbox {}\n", c.links, c.inbox.len()));
        }
        for (wl, l) in &self.links {
            t.push_str(&format!(
                "link {wl} {:?} member {} sent {:?} next {:?} opened {:?} gone {:?} early {} {}\n",
                l.ends,
                l.member,
                l.sent,
                l.next,
                l.opened,
                l.gone,
                l.early[0].len(),
                l.early[1].len()
            ));
        }
        t
    }

    /// `finish`: every copy of a group holds the same rows, and each write
    /// a client was told is `done` reads at its version or a later one.
    /// Each acked write is its resource's name, its row key's bytes and
    /// its version.
    pub fn finish(&self, acked: &[(String, Vec<u8>, wire::Version)]) {
        self.monitor.turns_ran();
        for (&(key, index), &term) in &self.applied {
            self.durable(key, index, term);
        }
        let mut rows: BTreeMap<([u8; 16], u16), Rows> = BTreeMap::new();
        for k in 0..self.cfg.servers {
            let s = &self.servers[ix(k)];
            let node = s.node.as_ref().expect("monitor: finish: a server is down");
            for (number, id) in &s.numbers {
                for group in 0..2u16 {
                    let (g, chunks) = node.group(*number, group).expect("an open resource has two groups");
                    let mut mine = BTreeMap::new();
                    g.rows(chunks, &mut |key, v, b| {
                        mine.insert(key.to_vec(), (v, b.to_vec()));
                    });
                    match rows.get(&(*id, group)) {
                        Some(first) => assert!(
                            *first == mine,
                            "monitor: finish: server {k} holds other rows than server 0 in group {group}"
                        ),
                        None => {
                            rows.insert((*id, group), mine);
                        }
                    }
                }
            }
        }
        for (&(k, sub), w) in self.readers.iter().filter(|(_, w)| w.from_zero) {
            let s = &self.servers[ix(k)];
            let number = s.numbers.iter().find(|(_, id)| **id == w.id).map(|(n, _)| *n);
            let number = number.expect("monitor: flow: a reader's resource is open");
            let node = s.node.as_ref().expect("monitor: finish: a server is down");
            let applied = node.group(number, w.group).expect("an open resource has two groups").0.applied();
            let has = |i: u64| self.entry_data(k, w.id, w.group, i).is_some_and(|e| !e.is_empty());
            let last = (1..=applied).rev().find(|&i| has(i)).unwrap_or(0);
            assert!(
                w.last == last,
                "monitor: flow: reader {sub} on server {k} got up to index {} of {last} at the end",
                w.last
            );
        }
        for (name, key, version) in acked {
            let id = resource_id(PROJECT, name);
            let held = rows.iter().filter(|((r, _), _)| *r == id).find_map(|(_, m)| m.get(key));
            let got = held.map(|h| h.0);
            assert!(
                got.is_some_and(|v| v >= *version),
                "monitor: finish: a write told `done` at {version:?} reads {got:?} in {name}"
            );
        }
    }

    /// `flow`, at `finish` with readers on: a server that made its local
    /// readers of resource `name` in this life still holds one of each
    /// group.
    ///
    /// # Panics
    /// `monitor: flow: ...` when it holds none of a group.
    pub fn holds_readers(&self, server: u32, name: &str) {
        let id = resource_id(PROJECT, name);
        for group in 0..2u16 {
            let held = self.readers.iter().any(|(&(k, _), w)| k == server && w.id == id && w.group == group);
            assert!(
                held,
                "monitor: flow: server {server} made its readers of {name} and holds none of group {group} at the end"
            );
        }
    }

    /// The last tick a wake of Node's was owed a turn in a server's life,
    /// if any, at tick `now`: a wake still owed counts as owed at `now`
    /// (`world`).
    #[must_use]
    pub fn last_owed(&self, server: u32, now: u32) -> Option<u32> {
        self.monitor.last_owed(server, now)
    }

    /// The committed log of group `group` of resource `name`, as server 0's
    /// copy applied it, for the client's monitors at a seed's end (client
    /// DESIGN 2.16 pick 3): the bytes of each entry that holds a batch,
    /// from index 1 to the copy's applied index, one after another into
    /// `out`, which is cleared first. Each batch starts with its own length
    /// (SHAPES 5.3 field 1). It reads the world and changes nothing.
    ///
    /// # Errors
    /// What is missing, in words: server 0 down, the resource not open
    /// there, or an entry at or below the applied index its disk lacks.
    pub fn log(&self, name: &str, group: u16, out: &mut Vec<u8>) -> Result<(), String> {
        out.clear();
        let id = resource_id(PROJECT, name);
        let s = &self.servers[0];
        let node = s.node.as_ref().ok_or_else(|| String::from("server 0 is down"))?;
        let number = s.numbers.iter().find(|(_, r)| **r == id).map(|(n, _)| *n);
        let number = number.ok_or_else(|| format!("{name} is not open on server 0"))?;
        let (g, _) = node.group(number, group).ok_or_else(|| format!("{name} has no group {group} on server 0"))?;
        let applied = g.applied();
        if self.hard_commit(0, id, group).is_none() {
            return Err(format!("group {group} of {name} has no disk on server 0"));
        }
        for index in 1..=applied {
            let e = self
                .entry_data(0, id, group, index)
                .ok_or_else(|| format!("group {group} of {name}: server 0's disk lacks index {index}"))?;
            out.extend_from_slice(&e);
        }
        Ok(())
    }

    /// Cuts the log of each group of resource `name` as a reader below the
    /// ring sees it (the deriver's R4c pick 4): at the lowest applied index
    /// over the copies that are up, with each slot's last sequence among
    /// the records up to it. Every `LogFrom` the world gives a feed of the
    /// group from then on names the index after it and those positions;
    /// Raft's log and the disks keep their entries. A group's cut never
    /// moves down. Gives each group's cut: its number, its cut index and
    /// its positions.
    ///
    /// # Errors
    /// What is missing, in words: no copy of the resource up, or an entry
    /// at or below the cut its disk lacks or that does not read.
    pub fn cut_log(&mut self, name: &str) -> Result<Vec<LogCut>, String> {
        let id = resource_id(PROJECT, name);
        let mut low: BTreeMap<u16, (u64, u32)> = BTreeMap::new();
        for server in 0..self.cfg.servers {
            for ((r, g), applied, _) in self.copies_of(server) {
                if r != id {
                    continue;
                }
                let e = low.entry(g).or_insert((applied, server));
                if applied < e.0 {
                    *e = (applied, server);
                }
            }
        }
        if low.is_empty() {
            return Err(format!("no copy of {name} is up"));
        }
        let mut made = Vec::new();
        for (g, (index, server)) in low {
            // A copy back from a crash may have applied less: the cut it had stays.
            if let Some(had) = self.cuts.get(&(id, g)).filter(|c| c.index >= index) {
                made.push(had.clone());
                continue;
            }
            if self.hard_commit(server, id, g).is_none() {
                return Err(format!("group {g} of {name} has no disk"));
            }
            let mut at: BTreeMap<u16, u64> = BTreeMap::new();
            let mut keys = wire::value::Keys::default();
            for i in 1..=index {
                let e = self
                    .entry_data(server, id, g, i)
                    .ok_or_else(|| format!("group {g} of {name}: the disk lacks index {i}"))?;
                if e.is_empty() {
                    continue;
                }
                let b = wire::batch::read(&e, &mut keys)
                    .map_err(|r| format!("group {g} of {name}: index {i} does not read: {r:?}"))?;
                for r in b.records() {
                    if let Some(slot) = record_slot(&r) {
                        at.insert(slot, r.seq);
                    }
                }
            }
            let cut = LogCut { group: g, index, at: at.into_iter().collect() };
            self.cuts.insert((id, g), cut.clone());
            made.push(cut);
        }
        Ok(made)
    }

    /// The committed entries of group `group` of resource `name` from
    /// index `from`, as the copy whose disk holds the highest commit index
    /// has them (the deriver's R4c pick 5): each batch's bytes into `out`,
    /// cleared first. Gives that commit index; entries past it are not
    /// given.
    ///
    /// # Errors
    /// What is missing, in words: no disk of the group, or an entry at or
    /// below the commit index its disk lacks.
    pub fn committed(&self, name: &str, group: u16, from: u64, out: &mut Vec<u8>) -> Result<u64, String> {
        out.clear();
        let id = resource_id(PROJECT, name);
        let mut best: Option<(u64, u32)> = None;
        for server in 0..self.cfg.servers {
            if let Some(commit) = self.hard_commit(server, id, group) {
                if best.is_none_or(|(c, _)| commit > c) {
                    best = Some((commit, server));
                }
            }
        }
        let Some((commit, server)) = best else { return Ok(0) };
        for index in from.max(1)..=commit {
            let e = self
                .entry_data(server, id, group, index)
                .ok_or_else(|| format!("group {group} of {name}: the disk lacks index {index}"))?;
            out.extend_from_slice(&e);
        }
        Ok(commit)
    }

    /// Whether a copy of a `totals` group on `server` leads with a marked
    /// record on its disk past its commit index (count a of R4c's pick 8).
    fn marked_tail(&self, server: u32) -> bool {
        let id = resource_id(PROJECT, "totals");
        let mut keys = wire::value::Keys::default();
        if self.cfg.inside {
            for ((r, g), _, leads) in self.copies_of(server) {
                let Some(log) = self.store[ix(server)].written.get(&(r, g)).filter(|_| r == id && leads) else {
                    continue;
                };
                for &(_, chain) in log.entries.range(log.hard.2 + 1..).map(|e| e.1) {
                    let Some(batch) = self.journals[ix(server)].batch(chain) else { continue };
                    let Ok(b) = wire::batch::read(batch, &mut keys) else { continue };
                    if b.records().any(|r| record_marked(&r)) {
                        return true;
                    }
                }
            }
            return false;
        }
        for c in &self.servers[ix(server)].copies {
            let (r, g) = c.group();
            if r != id || !c.leads() {
                continue;
            }
            let Some(disk) = self.disks.get(server, id, g) else { continue };
            let (_, commit) = disk.hard();
            for e in disk.entries_from(commit + 1) {
                let Ok(b) = wire::batch::read(&e.data, &mut keys) else { continue };
                if b.records().any(|r| record_marked(&r)) {
                    return true;
                }
            }
        }
        false
    }

    /// The open asks the monitors still hold, for the end of a seed.
    #[must_use]
    pub fn open_asks(&self) -> Vec<(u32, u32, u64)> {
        (0..self.cfg.servers).flat_map(|s| self.monitor.open_asks(s).into_iter().map(move |(l, n)| (s, l, n))).collect()
    }
}

/// A record's slot: its key's, or a bare mark's output slot; none for a
/// kind a reader skips.
fn record_slot(r: &wire::record::Record<'_>) -> Option<u16> {
    use wire::record::Body;
    match r.body {
        Body::Change { change, .. } => Some(change.slot(wire::slot::SLOT_MASK)),
        Body::Outcome { row, .. } => row.slot(wire::slot::SLOT_MASK),
        Body::Mark { slot, .. } => Some(slot),
        Body::Skipped { .. } => None,
    }
}

/// Whether a record is on a deriver reader's stream: a marked write's, a
/// marked refusal's or a bare mark.
fn record_marked(r: &wire::record::Record<'_>) -> bool {
    use wire::record::Body;
    match r.body {
        Body::Change { numbers, .. } | Body::Outcome { numbers, .. } | Body::Mark { numbers, .. } => numbers.is_mark(),
        Body::Skipped { .. } => false,
    }
}

/// The member id of a server: 16 bytes, each its number plus 1.
#[must_use]
pub fn member_id(server: u32) -> [u8; 16] {
    [u8::try_from(server + 1).expect("a server number fits a byte"); 16]
}

/// A server life's seed, from the run's seed, the server and the life, and
/// the 16 bytes Node takes from it (`NodeOpts::seed`). The world's life
/// start and a replay both make Node with it (spec/RECORDER.md 2.7, as
/// built at R5).
#[must_use]
pub fn life_seed_of(seed: u64, server: u32, life: u32) -> (u64, [u8; 16]) {
    let life_seed = mix(mix(seed ^ (u64::from(server) << 40)) ^ u64::from(life));
    let mut seed16 = [0u8; 16];
    seed16[..8].copy_from_slice(&life_seed.to_le_bytes());
    seed16[8..].copy_from_slice(&mix(life_seed).to_le_bytes());
    (life_seed, seed16)
}

/// The cluster of `servers` servers, as every Node of the world is given it
/// (`NodeOpts::members`), in server order.
#[must_use]
pub fn members(servers: u32) -> Vec<Member<'static>> {
    (0..servers).map(|k| Member { peer: u64::from(k) + 1, id: member_id(k), address: ADDRESSES[ix(k)] }).collect()
}

/// The first `n` bytes of a buffer that only grows: its old bytes stay, for
/// the caller writes each byte it fills.
fn grown(buf: &mut Vec<u8>, n: u64) -> &mut [u8] {
    if len64(buf) < n {
        buf.resize(ix64(n), 0);
    }
    &mut buf[..ix64(n)]
}

/// The room a record of an input of `len` bytes needs, with its digest.
fn room_for(len: u64) -> u64 {
    len + 128
}

/// A tail's entries, as Node takes them.
fn tail_of(t: &[TailEntry]) -> Vec<Entry<'_>> {
    t.iter().map(|e| Entry { index: e.index, term: e.term, data: &e.data }).collect()
}

/// Node's own Raft under `Inside`, as the world makes each life's: a Raft
/// tick of 1 ms, the world's tick, the shell's other first values, its
/// first chain number one past the last row a flush covered, and its
/// copies restored at their open when the journal holds rows
/// (spec/SHELL.md 5.1, as built at H4c). A replay makes each life's so.
#[must_use]
pub fn inside_dials(first_chain: u64) -> kernel::Dials {
    kernel::Dials { tick_ms: 1, first_chain, restore_at_open: true, ..kernel::Dials::default() }
}

/// A Raft fact as Node's input.
fn raft_in(resource: [u8; 16], group: u16, fact: Fact<'_>) -> NodeIn<'_> {
    NodeIn::Raft { resource, group, fact }
}

/// An input's tape kind (SHAPES 10.4), for the trace.
fn kind_of(i: &NodeIn<'_>) -> u8 {
    match i {
        NodeIn::Frame { .. } => 1,
        NodeIn::Tick { .. } => 3,
        NodeIn::LinkUp { .. } => 9,
        NodeIn::LinkDown { .. } => 10,
        NodeIn::Durable { .. } => 4,
        NodeIn::Boot { .. } => 6,
        NodeIn::Back { .. } => 21,
        NodeIn::Raft { .. } => 18,
        NodeIn::Sent { .. } => 20,
        NodeIn::Log { .. } => 21,
        NodeIn::Line(c) => match c {
            LineCall::HandIn(_) => 8,
            LineCall::Take(_) => 11,
            LineCall::Listen { .. } => 12,
            LineCall::Read { .. } => 13,
            LineCall::Open { .. } | LineCall::Close { .. } => 14,
            LineCall::Drain { .. } => 15,
            LineCall::Sub { .. } => 19,
            LineCall::Fresh { .. } => 22,
        },
    }
}

/// A group's rows: each key, its version and its bytes.
type Rows = BTreeMap<Vec<u8>, (wire::Version, Vec<u8>)>;

/// The room a tape keeps for a fact with a tail: its pointers, or, with
/// `input-recorder.3` off, its bytes whole.
fn tail_room(tail: &[TailEntry]) -> u64 {
    128 + tail.iter().map(|e| 32 + len64(&e.data)).sum::<u64>()
}

/// What the monitors read of an input, copied out before the step.
fn seen<'a>(i: &NodeIn<'a>) -> Seen<'a> {
    match i {
        NodeIn::LinkUp { link, hello } => Seen::LinkUp { link: *link, hello },
        NodeIn::LinkDown { link } => Seen::LinkDown { link: *link },
        NodeIn::Frame { link, bytes } => Seen::Frame { link: *link, bytes },
        NodeIn::Tick { steady_ns, .. } => Seen::Tick { ms: steady_ns / 1_000_000 },
        NodeIn::Raft { resource, group, fact: Fact::Apply { entry, .. } } => {
            Seen::Apply { resource: *resource, group: *group, index: entry.index, term: entry.term, data: entry.data }
        }
        NodeIn::Raft { resource, group, fact: Fact::Gained { term, .. } } => {
            Seen::Gained { resource: *resource, group: *group, term: *term }
        }
        NodeIn::Sent { link, count } => Seen::Sent { link: *link, count: *count },
        NodeIn::Log { read: LogRead::Past { batch, .. }, .. } => Seen::Log { past: Some(len64(batch)) },
        NodeIn::Log { .. } => Seen::Log { past: None },
        NodeIn::Line(LineCall::HandIn(bytes)) => Seen::HandIn { bytes },
        _ => Seen::Other,
    }
}

fn trace_client_in(out: &mut Out<'_, Msg>, client: u32, kind: u8, link: u32) {
    out.trace.u8(T_CLIENT_IN);
    out.trace.varint(u64::from(client));
    out.trace.u8(kind);
    out.trace.varint(u64::from(link));
}

/// A link's first frame taken apart, as a socket's reader would: it must
/// read whole under the cap and start with a `HELLO`. Gives the `HELLO`'s
/// body and the rest as one frame sealed again in the same version, if
/// any is left.
fn split_first(bytes: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let f = frame::read(bytes, frame::CAP).ok()?;
    let mut ms = f.messages();
    let first = ms.next()?;
    if first.verb != frame::HELLO {
        return None;
    }
    let used = ix64(u64::from(frame::MESSAGE_HEAD)) + first.body.len();
    let rest = &f.body[used..];
    if rest.is_empty() {
        return Some((first.body.to_vec(), None));
    }
    let mut again = Vec::new();
    frame::begin(&mut again);
    again.extend_from_slice(rest);
    frame::seal(&mut again, f.head.version, &[]).ok()?;
    Some((first.body.to_vec(), Some(again)))
}

impl World for FullWorld {
    type Msg = Msg;

    fn servers(&self) -> u32 {
        self.cfg.servers
    }
    fn clients(&self) -> u32 {
        self.cfg.clients
    }
    fn starts_outside(&self) -> bool {
        true
    }
    fn clients_outside(&self) -> bool {
        true
    }

    fn reset(&mut self, seed: u64) {
        self.seed = seed;
        self.now = 0;
        self.servers.clear();
        self.servers.resize_with(ix(self.cfg.servers), Srv::default);
        self.journals.clear();
        self.journals.resize_with(ix(self.cfg.servers), Journal::default);
        self.store.clear();
        self.store.resize_with(ix(self.cfg.servers), Store::default);
        self.disks.clear();
        self.cuts.clear();
        self.links.clear();
        self.next_link = 0;
        self.clients.clear();
        self.clients.resize_with(ix(self.cfg.clients), Cli::default);
        self.monitor.reset(self.dials.past_cap);
        self.readers.clear();
        self.fresh.clear();
        self.again.clear();
        self.counters = Counters::default();
        self.rot.reset();
        self.applied.clear();
        for t in &mut self.trap {
            *t = 0;
        }
        for s in 0..self.cfg.servers {
            self.new_life(s);
        }
    }

    fn tick(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        self.now = out.now;
        let now = self.now;
        self.monitor.turn_due(server, now);
        let heard: Vec<u32> = self
            .links
            .iter()
            .filter(|(_, l)| l.half.is_some_and(|t| t <= now) && l.ends.iter().any(|e| e.endpoint() == server))
            .map(|(wl, _)| *wl)
            .collect();
        for wl in heard {
            self.break_link(wl);
        }
        self.send_again(server, out);
        // Under `Inside`, a flush whose time has come lands before the
        // `Tick`, and before the `Sent`s, so the frames its answers send
        // are counted (spec/SHELL.md 5.1, as built at H4c).
        if self.cfg.inside {
            self.land(server, out);
        }
        self.pump(server, out);
        self.monitor.sents(server);
        let s = &mut self.servers[ix(server)];
        let sent: Vec<(u32, u64)> = s.sent.iter().filter(|(_, n)| **n > 0).map(|(l, n)| (*l, *n)).collect();
        s.sent.clear();
        for (link, count) in sent {
            self.node_step(server, NodeIn::Sent { link, count }, 64, out);
            self.pump(server, out);
        }
        let ms = u64::from(out.now);
        self.node_step(server, NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: START_MS + ms }, 64, out);
        self.pump(server, out);
        let n = self.servers[ix(server)].copies.len();
        for k in 0..n {
            let mut made = Made::default();
            let s = &mut self.servers[ix(server)];
            let Some(c) = s.copies.get_mut(k) else { break };
            let (resource, group) = c.group();
            c.tick(&mut self.journals[ix(server)], &mut made);
            self.take_made(server, resource, group, made, out);
            self.pump(server, out);
        }
        // `leader`: with the queue empty, each copy's Node was last told
        // what its Raft knows.
        let s = &self.servers[ix(server)];
        if s.queue.is_empty() {
            for c in &s.copies {
                self.monitor.raft_word(server, c.group(), c.raft_word());
            }
            if self.cfg.inside && s.up {
                for (g, c) in self.views(server) {
                    self.monitor.told(server, g, c.told, (c.term, c.leader));
                }
            }
        }
        self.dial_members(server, out);
    }

    fn deliver(&mut self, from: u32, to: u32, msg: Msg, out: &mut Out<'_, Msg>) {
        self.now = out.now;
        let _ = from;
        match msg {
            Msg::Raft { resource, group, m } => {
                let mut made = Made::default();
                let s = &mut self.servers[ix(to)];
                if let Some(c) = s.copies.iter_mut().find(|c| c.group() == (resource, group)) {
                    out.event();
                    c.step(*m, &mut self.journals[ix(to)], &mut made);
                    self.take_made(to, resource, group, made, out);
                    self.pump(to, out);
                }
            }
            Msg::Dial { link } => {
                if to < self.cfg.servers {
                    self.arrive(link, to, 0, Item::Dial, out);
                    self.pump(to, out);
                }
            }
            Msg::Frame { link, seq, bytes } => {
                self.arrive(link, to, seq, Item::Frame(bytes), out);
                if to < self.cfg.servers {
                    self.pump(to, out);
                }
            }
            Msg::Fin { link, seq } => {
                self.arrive(link, to, seq, Item::Fin, out);
                if to < self.cfg.servers {
                    self.pump(to, out);
                }
            }
        }
    }

    fn client(&mut self, _rng: &mut crate::rng::Rng, _out: &mut Out<'_, Msg>) {}

    fn crash(&mut self, server: u32) {
        self.counters.crashes += 1;
        // What it had to send again is lost with it.
        self.again.retain(|(from, _, _)| *from != server);
        if self.marked_tail(server) {
            self.counters.marked_tail_kills += 1;
        }
        // A client hears at once; a peer only after `HALF_OPEN_TICKS`, so a
        // restart that dials again finds the old link still up there.
        let mine: Vec<u32> = self
            .links
            .iter()
            .filter(|(_, l)| l.ends.iter().any(|e| e.endpoint() == server))
            .map(|(wl, _)| *wl)
            .collect();
        for wl in mine {
            let now = self.now;
            match self.links.get_mut(&wl) {
                Some(l) if l.member => {
                    let d = if l.ends[0].endpoint() == server { 0 } else { 1 };
                    l.gone[d] = true;
                    l.half = Some(now + HALF_OPEN_TICKS);
                }
                _ => self.break_link(wl),
            }
        }
        // Under `Inside`, the flush under way and what no flush covered are
        // lost.
        let d = &mut self.store[ix(server)];
        self.counters.rows_lost += d.last() - d.durable();
        d.crash();
        // `durable`: what a copy applied outlives the crash.
        for (&(key, index), &term) in &self.applied {
            self.durable(key, index, term);
        }
        let s = &mut self.servers[ix(server)];
        if let Some(node) = &s.node {
            self.counters.flow_peak = self.counters.flow_peak.max(node.flow().counts().peak);
        }
        s.up = false;
        s.node = None;
        s.copies.clear();
        s.numbers.clear();
        s.ends.clear();
        s.upped.clear();
        s.sent.clear();
        s.queue.clear();
        s.woke = false;
        s.past_run = 0;
        s.next_link = 0;
        // The trap row names the last life's tape, whole, with an empty
        // room: no step is under way while the server is down.
        let t = &s.tapes.last().expect("a life has a tape").buf;
        let (ptr, len) = (crate::num::addr(t.as_ptr()), len64(t));
        let at = ix(TRAP_ROW * server);
        self.trap[at..at + 3].copy_from_slice(&[ptr, len, len]);
        self.monitor.life_ends(server);
        self.readers.retain(|(k, _), _| *k != server);
    }

    fn restart(&mut self, server: u32, _out: &mut Out<'_, Msg>) {
        self.new_life(server);
    }

    fn woken(&mut self, server: u32) -> bool {
        let s = &mut self.servers[ix(server)];
        let woken = core::mem::take(&mut s.woke);
        // A step the main thread asked for, at or past its tick, is a turn
        // too; the monitor reads Node's wakes alone.
        let due = s.due.is_some_and(|d| d <= self.now);
        if due {
            s.due = None;
        }
        s.turn_woke = woken;
        self.monitor.asked(server, woken, self.now);
        woken || due
    }

    /// On a member link a lost message goes again at its sender's next
    /// tick, and the link stays up; anything else lost is dropped as one
    /// the network could not deliver (spec/SHELL.md 5.1, "Finishing H4c").
    fn lost(&mut self, from: u32, to: u32, msg: Msg) {
        let link = match &msg {
            Msg::Dial { link } | Msg::Frame { link, .. } | Msg::Fin { link, .. } => Some(*link),
            Msg::Raft { .. } => None,
        };
        if link.is_some_and(|wl| self.links.get(&wl).is_some_and(|l| l.member)) {
            self.counters.lost += 1;
            self.again.push((from, to, msg));
            return;
        }
        self.dropped(from, to, msg);
    }

    fn dropped(&mut self, _from: u32, _to: u32, msg: Msg) {
        match msg {
            Msg::Raft { .. } => {}
            Msg::Dial { link } | Msg::Frame { link, .. } | Msg::Fin { link, .. } => {
                self.counters.lost += 1;
                self.break_link(link);
            }
        }
    }

    fn cut(&mut self, server: u32, now: u32, until: u32, peers: bool) {
        let s = &mut self.servers[ix(server)];
        if peers {
            s.peers_until = until;
        } else {
            s.cut_until = until;
        }
        if until > now {
            self.counters.cuts += 1;
            self.break_links_of(server, peers);
        }
    }

    fn dump(&self, trace: &mut Trace) {
        for (server, s) in (0u32..).zip(&self.servers) {
            trace.varint(u64::from(s.life));
            for t in &s.tapes {
                trace.u64(t.digest());
                trace.varint(t.inputs());
            }
            for ((id, g), applied, _) in self.copies_of(server) {
                trace.bytes(&id);
                trace.varint(u64::from(g));
                trace.varint(applied);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::Exec;
    use crate::full_client::{finish, heal, run_full_seed, Driver};
    use kernel::flow::Dials;

    /// `base` and `solo` under `Outside`, for the tests of its own form,
    /// which go with it (spec/SHELL.md 5.1, H4c's last step).
    const OUTSIDE: FullConfig = FullConfig { inside: false, ..FullConfig::BASE };
    const OUTSIDE_SOLO: FullConfig = FullConfig { inside: false, ..FullConfig::SOLO };

    /// A client's events in the WASM export's form: its first is the up of
    /// the link it dialed, then the server's `HELLO` frame on it; the
    /// world's own form gives the same.
    #[test]
    fn a_client_s_events_come_out_in_the_export_s_form() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, cfg.chaos);
        d.reset(1);
        let client = loop {
            match e.step() {
                crate::exec::Outside::Deliver { client } => break client,
                crate::exec::Outside::End => panic!("no delivery"),
                o => d.on(&mut e, o),
            }
        };
        let mut b = Vec::new();
        assert!(e.world_mut().client_next_bytes(client, &mut b));
        assert_eq!(b[0], 1, "up");
        let link = u32::from_le_bytes([b[1], b[2], b[3], b[4]]);
        assert_eq!(b.len(), 5);
        assert!(e.world_mut().client_next_bytes(client, &mut b));
        assert_eq!((b[0], u32::from_le_bytes([b[1], b[2], b[3], b[4]])), (3, link), "its first frame");
        let f = frame::read(&b[5..], frame::CAP).expect("a frame");
        assert_eq!(f.messages().next().map(|m| m.verb), Some(frame::HELLO));
        assert!(!e.world_mut().client_next_bytes(client, &mut b) && b.is_empty(), "none left");
    }

    /// A link takes its frames and its end in the order they were sent,
    /// whatever order the network brings them in: each waits for the ones
    /// before it.
    #[test]
    fn a_link_takes_its_items_in_the_order_sent() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        e.begin(1, cfg.chaos);
        let c = cfg.servers;
        e.act(|w, out| {
            let ends = [EndAt::Client { client: c, link: 90 }, EndAt::Client { client: c, link: 91 }];
            let wl = w.new_link(ends, false);
            w.clients[0].inbox.clear();
            w.arrive(wl, c, 2, Item::Fin, out);
            w.arrive(wl, c, 1, Item::Frame(vec![2]), out);
            assert!(w.clients[0].inbox.is_empty(), "nothing is taken before place 0");
            w.arrive(wl, c, 0, Item::Frame(vec![1]), out);
        });
        let got: Vec<ClientEvent> = e.world().clients[0].inbox.iter().cloned().collect();
        let want = [
            ClientEvent::Up { link: 91 },
            ClientEvent::Frame { link: 91, bytes: vec![1] },
            ClientEvent::Frame { link: 91, bytes: vec![2] },
            ClientEvent::Down { link: 91 },
        ];
        assert_eq!(got, want);
    }

    /// A client's end that outruns its dial waits behind the dial, place 0
    /// of the client's direction, and then closes the server's end the
    /// dial made: no link is left (server/DESIGN.md 2.1, the links).
    #[test]
    fn a_close_that_outruns_its_dial_closes_the_end_the_dial_makes() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
        d.reset(1);
        // The scripted client makes no write and no link of its own.
        d.heal();
        while e.world().counters.node_steps == 0 {
            match e.step() {
                crate::exec::Outside::End => panic!("no Node step"),
                o => d.on(&mut e, o),
            }
        }
        let c = cfg.servers;
        // The dial takes three ticks and its end one, so the end lands first.
        e.set_chaos(Chaos { ticks: 40, delay_min: 3, ..Chaos::CALM });
        e.act(|w, out| w.client_dial(c, 500, b"s0", out));
        e.set_chaos(Chaos { ticks: 40, ..Chaos::CALM });
        e.act(|w, out| w.client_close(c, 500, out));
        d.run_to_end(&mut e);
        let w = e.world();
        assert!(w.links.is_empty() && w.servers[0].ends.is_empty(), "{}", w.describe());
        assert_eq!(w.counters.links_made, 1, "the dial made its link");
    }

    /// A client's first frame of a `HELLO` and a `PING` reaches Node as
    /// `LinkUp` with the `HELLO`, then the `PING` alone in one frame sealed
    /// again, as a socket's reader would cut the `HELLO` off
    /// (server/DESIGN.md 2.1, the links).
    #[test]
    fn a_first_frame_s_messages_after_the_hello_reach_node_as_one_frame() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
        d.reset(1);
        d.heal();
        let c = cfg.servers;
        let mut wl = None;
        loop {
            match e.step() {
                crate::exec::Outside::End => panic!("the link never opened"),
                o => d.on(&mut e, o),
            }
            let w = e.world();
            if wl.is_none() && w.counters.node_steps > 0 {
                wl = Some(w.next_link);
                e.act(|w, out| w.client_dial(c, 500, b"s0", out));
            } else if wl.is_some_and(|l| w.links.get(&l).is_some_and(|l| l.opened[0])) {
                break;
            }
        }
        let wl = wl.expect("dialed");
        let EndAt::Server { link: Some(nl), .. } = e.world().links[&wl].ends[1] else { panic!("no server end") };
        let mut f = Vec::new();
        frame::begin(&mut f);
        let h = wire::link::Hello {
            project: PROJECT,
            version: 1,
            lowest: 1,
            role: wire::link::Role::Client,
            member: [0; 16],
            nonce: [5; 16],
        };
        wire::link::put_hello(&mut f, &h).expect("a HELLO writes");
        let ping = wire::link::Ping { clock: START_MS, draining: false, retiring: false };
        wire::link::put_ping(&mut f, ping).expect("a PING writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        e.act(|w, out| w.client_send(c, 500, &f, out));
        d.run_to_end(&mut e);
        let mut keys = wire::Keys::new();
        let mut r = wire::num::Reader::new(e.world().tape(0, 1));
        let _ = r.tape_header().expect("a header");
        let mut seen = Vec::new();
        while !r.is_done() {
            match r.tape_event_in(&mut keys).expect("an event") {
                Event::LinkUp { link, .. } if link == nl => seen.push(String::from("up")),
                Event::Frame { link, frame: bytes } if link == nl => {
                    let f = frame::read(bytes, frame::CAP).expect("a frame Node took reads");
                    let verbs: Vec<u8> = f.messages().map(|m| m.verb).collect();
                    seen.push(format!("{verbs:?} v{}", f.head.version));
                }
                _ => {}
            }
        }
        assert_eq!(seen, ["up", "[3] v1"], "the HELLO went up alone, the PING after it in one frame");
    }

    /// A server's member link to a server that crashed stays up at the
    /// server's peer until `HALF_OPEN_TICKS` pass, as a socket's keepalive
    /// would, then ends there with a `LinkDown` (server/DESIGN.md 2.1, the
    /// links). The link is quiet when the server crashes: both `HELLO`s
    /// taken, nothing on its way, and no client writes, so no frame of the
    /// peer's finds the server down and ends the link at once. Under
    /// `Outside` alone: under `Inside` Node's own `PING`s keep a member
    /// link busy, and its next finds the server down first.
    #[test]
    fn a_peer_hears_of_a_crashed_server_s_member_link_after_the_keepalive() {
        let cfg = OUTSIDE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 200, ..Chaos::CALM });
        d.reset(1);
        d.heal();
        let to_2 = |w: &FullWorld| {
            w.servers[0].ends.iter().find_map(|(nl, wl)| {
                let l = w.links.get(wl)?;
                let quiet = l.opened == [true; 2] && l.next == [l.sent[1], l.sent[0]];
                let up = w.servers[0].upped.contains(nl) && l.ends.iter().any(|e| e.endpoint() == 2);
                (up && quiet).then_some((*nl, *wl))
            })
        };
        while to_2(e.world()).is_none() {
            match e.step() {
                crate::exec::Outside::End => panic!("no member link from 0 to 2"),
                o => d.on(&mut e, o),
            }
        }
        let (nl, wl) = to_2(e.world()).expect("found above");
        let crashed = e.now();
        assert!(e.crash_now(2, crashed + 100));
        let mut heard = None;
        while heard.is_none() {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0 never heard"),
                o => d.on(&mut e, o),
            }
            if !e.world().links.contains_key(&wl) {
                assert!(!e.world().servers[0].upped.contains(&nl), "server 0 was told");
                heard = Some(e.now());
            }
        }
        assert_eq!(heard, Some(crashed + HALF_OPEN_TICKS), "server 0 heard at the keepalive's tick");
    }

    /// With `flow`'s queue capped low, a subscriber's link closes
    /// `backpressure` in the step whose frame holds its `END`s, and the
    /// client takes the frame before the link's end: the world sends a
    /// step's frames before its closes (server/DESIGN.md 2.1, the links).
    #[test]
    fn a_step_s_frames_go_before_its_closes() {
        let cfg = FullConfig::BASE;
        let (mut ends, mut seeds) = (0, 0);
        for seed in 1..=10 {
            let mut w = FullWorld::new(cfg);
            w.set_dials(Dials { queue_cap: 4096, ..Dials::default() });
            let mut e = Exec::new(w);
            let mut d = Driver::new(cfg);
            let _ = run_full_seed(&mut e, &mut d, seed);
            ends += d.steps.ends;
            seeds += u64::from(d.steps.ends > 0);
        }
        assert!(ends > 0 && seeds > 0, "{ends} ENDs");
    }

    /// A local reader's end, a take's kind 11 item, ends its watch: a log
    /// reader of a resource the server has not opened ends `retry` at once,
    /// and the world drops the reader and counts the end. No seed reaches
    /// it: a seed's readers read `orders`, which every life opens first.
    #[test]
    fn a_local_reader_s_end_ends_its_watch() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
        d.reset(1);
        while e.world().servers[0].numbers.is_empty() {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0 never opened its resources"),
                o => d.on(&mut e, o),
            }
        }
        let id = resource_id(PROJECT, "nowhere");
        let zero = wire::Version::new(0, 0).expect("version 0");
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 9, &id, wire::flow::WHOLE, wire::flow::LOG, 0, &[(0, zero)], None)
            .expect("a SUB writes");
        let call = |e: &mut Exec<FullWorld>, ev: &Event<'_>| {
            let mut bytes = Vec::new();
            wire::tape::put_event(&mut bytes, ev);
            let mut buf = Vec::new();
            e.act(|w, out| w.line(0, &bytes, &mut buf, out)).expect("the line takes the call")
        };
        let _ = call(&mut e, &Event::Sub { link: 0, message: &m });
        assert!(e.world().readers.contains_key(&(0, 9)), "the SUB starts a watch");
        while call(&mut e, &Event::Take { room: 1 << 16 }) > 0 {}
        assert!(!e.world().readers.contains_key(&(0, 9)), "the reader's end ends its watch");
        assert_eq!(e.world().counters.local_ends, 1);
    }

    /// A cut of a server's peers ends its member links at once and keeps
    /// its client links; no member link opens while it lasts, and when it
    /// ends the lower server of each pair dials again. The chaos draws only
    /// plain cuts.
    #[test]
    fn a_peers_cut_ends_member_links_and_keeps_client_links() {
        let cfg = FullConfig::BASE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 200, ..Chaos::CALM });
        d.reset(1);
        // Server 0's links up, as member links and as client links.
        let up = |w: &FullWorld, member: bool| {
            let s = &w.servers[0];
            s.upped
                .iter()
                .filter(|nl| s.ends.get(nl).and_then(|wl| w.links.get(wl)).is_some_and(|l| l.member == member))
                .count()
        };
        while up(e.world(), true) < 2 || up(e.world(), false) == 0 {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0 never had both member links and a client link up"),
                o => d.on(&mut e, o),
            }
        }
        let clients = up(e.world(), false);
        let until = e.now() + 6;
        e.cut_peers_now(0, until);
        assert_eq!(up(e.world(), true), 0, "the member links ended at once");
        assert_eq!(up(e.world(), false), clients, "the client links stayed");
        let member_link =
            |w: &FullWorld| w.links.values().any(|l| l.member && l.ends.iter().any(|x| x.endpoint() == 0));
        while e.now() < until {
            match e.step() {
                crate::exec::Outside::End => panic!("the run ended in the cut"),
                o => d.on(&mut e, o),
            }
            assert!(!member_link(e.world()), "no member link of server 0 while its peers are cut");
        }
        while up(e.world(), true) < 2 {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0's member links never came back"),
                o => d.on(&mut e, o),
            }
        }
    }

    /// The log feed gives way to inputs waiting once `past_cap` bytes of
    /// `Past` have gone in a row, and `world` holds it: a reader from 0
    /// below a ring of one byte, made when the log holds batches, with
    /// inputs waiting behind its call.
    #[test]
    fn the_log_feed_gives_way_to_inputs_waiting_past_past_cap() {
        let cfg = FullConfig::SOLO;
        let mut w = FullWorld::new(cfg);
        w.set_dials(Dials { past_cap: 1, ring_cap: 1, ..Dials::default() });
        let mut e = Exec::new(w);
        let mut d = Driver::new(cfg);
        e.begin(1, cfg.chaos);
        d.reset(1);
        let id = resource_id(PROJECT, "orders");
        // The batches applied on server 0: the feed reads up to its
        // copy's applied index.
        let batches = |w: &FullWorld| {
            let applied = w.copies_of(0).iter().find(|c| c.0 == (id, 0)).map_or(0, |c| c.1);
            let held = |i: u64| w.entry_data(0, id, 0, i).is_some_and(|e| !e.is_empty());
            (1..=applied).filter(|i| held(*i)).count()
        };
        while !(e.world().servers[0].up && batches(e.world()) >= 4) {
            match e.step() {
                crate::exec::Outside::End => panic!("the log of `orders` never held 4 batches"),
                o => d.on(&mut e, o),
            }
        }
        let slot = ["p0", "p1", "p2", "p3", "p4", "p5"]
            .iter()
            .map(|p| wire::slot::slot_of(p.as_bytes(), 4095))
            .find(|s| *s < 2048)
            .expect("a partition in group 0");
        let zero = wire::Version::new(0, 0).expect("version 0");
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 7, &id, wire::flow::WHOLE, wire::flow::LOG, 0, &[(slot, zero)], None)
            .expect("a SUB writes");
        let before = e.world().counters;
        e.act(|w, out| {
            w.node_step(0, NodeIn::Line(LineCall::Sub { link: 0, message: &m }), 256, out);
            w.watch(0, &m);
            for _ in 0..3 {
                w.servers[0].queue.push_back(In::LinkDown { link: 1 << 20 });
            }
            w.pump(0, out);
        });
        let c = e.world().counters;
        assert!(c.feeds - before.feeds >= 4 && c.paced - before.paced >= 2, "{before:?} {c:?}");
    }

    /// Each life's tape reads whole, its header naming the life and the
    /// server, and the trap table names the last life's tape, whole, with an
    /// empty room, since no step is under way (as fixed at R5; before, the
    /// row kept the last step's room, so a trap read that step's record
    /// without its digest). Every server crashes before the heal, so each
    /// has a second life whatever the seed's chaos drew.
    #[test]
    fn each_life_s_tape_reads_whole_and_the_trap_table_names_the_last() {
        let cfg = FullConfig::BASE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(3, cfg.chaos);
        d.reset(3);
        d.run_to_end(&mut e);
        let now = e.now();
        for s in 0..cfg.servers {
            let _ = e.crash_now(s, now);
        }
        heal(&mut e, &mut d);
        let _ = finish(&mut e, &d);
        let w = e.world();
        let mut keys = wire::Keys::new();
        for s in 0..cfg.servers {
            assert!(w.life(s) > 1, "server {s} restarted at the heal");
            for life in 1..=w.life(s) {
                let t = w.tape(s, life);
                let start = wire::num::Reader::new(t);
                let mut r = start;
                let h = r.tape_header().expect("a tape's header reads");
                assert_eq!((h.epoch, h.member), (u64::from(life), member_id(s)));
                let mut n = 0;
                while !r.is_done() {
                    r.tape_event_in(&mut keys).expect("each event of a tape reads");
                    n += 1;
                }
                assert!(n > 0, "server {s} life {life}: a tape with no event");
            }
            let t = w.tape(s, w.life(s));
            let trap = &w.trap_table()[ix(TRAP_ROW * s)..ix(TRAP_ROW * s + 3)];
            assert_eq!(trap[0], crate::num::addr(t.as_ptr()));
            assert_eq!(trap[1..], [len64(t), len64(t)], "server {s}: the whole tape, with an empty room");
        }
    }

    /// `journal` reads the pointer of the `Apply` Node takes, at its step,
    /// not the drive's fact before the world turns it into Node's input
    /// (server/DESIGN.md 2.1, at S4a's recheck fixes): an `Apply` handed
    /// Node with a pointer past the journal's last row fails the seed.
    /// Under `Outside` alone, whose facts the world hands Node.
    #[test]
    #[should_panic(
        expected = "monitor: journal: server 0 group 0: an apply: index 4 names chain 4, which holds no row"
    )]
    fn journal_reads_the_pointer_of_the_apply_node_takes() {
        let cfg = OUTSIDE_SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, cfg.chaos);
        d.reset(1);
        while e.world().journals[0].is_empty() {
            match e.step() {
                crate::exec::Outside::End => panic!("no batch saved"),
                o => d.on(&mut e, o),
            }
        }
        let chain = e.world().journals[0].len();
        let row = e.world().journals[0].row(chain).expect("the last row");
        e.act(|w, out| {
            let entry = Entry { index: row.index, term: 1, data: &row.bytes };
            let fact = Fact::Apply { entry, first: chain + 1 };
            w.node_step(0, raft_in(row.resource, row.group, fact), 1024, out);
        });
    }

    /// `leader` reads the fact 8 Node takes, at its step (server/DESIGN.md
    /// 2.1, at S4a's recheck fixes): Node handed fact 8 with no leader,
    /// where its Raft knows one, fails the seed at the end of the server's
    /// next tick. Under `Outside` alone, whose facts the world hands Node.
    #[test]
    #[should_panic(
        expected = "monitor: leader: server 0 group 0: Node was last told Some((1, None)), Raft says (1, Some(0))"
    )]
    fn leader_reads_the_fact_8_node_takes() {
        let cfg = OUTSIDE_SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, Chaos { ticks: 100, ..Chaos::CALM });
        d.reset(1);
        let led = |w: &FullWorld| w.servers[0].copies.first().is_some_and(|c| c.raft_word().1 == Some(0));
        while !led(e.world()) {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0 never led"),
                o => d.on(&mut e, o),
            }
        }
        d.run_to_end(&mut e);
        let c = &e.world().servers[0].copies[0];
        let ((resource, group), (term, _)) = (c.group(), c.raft_word());
        e.act(|w, out| {
            w.node_step(0, raft_in(resource, group, Fact::Leader { term, leader: None }), 64, out);
            w.tick(0, out);
        });
    }

    /// A crash leaves its server's row of the trap table on the last
    /// life's tape, whole, with an empty room; a restart points the row at
    /// the new life's tape at once, with an empty room, before the life's
    /// first step (the recorder page 2.5).
    #[test]
    fn a_restart_points_its_trap_row_at_the_new_life_s_tape() {
        let cfg = FullConfig::SOLO;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(1, cfg.chaos);
        d.reset(1);
        while !(e.world().servers[0].up && e.world().counters.node_steps > 20) {
            match e.step() {
                crate::exec::Outside::End => panic!("server 0 never made 20 steps"),
                o => d.on(&mut e, o),
            }
        }
        let now = e.now();
        let w = e.world();
        let whole = len64(w.tape(0, w.life(0)));
        assert_eq!(w.trap_table()[1..3], [whole, whole], "the last step done, before the crash: an empty room");
        assert!(e.crash_now(0, now));
        let w = e.world();
        let t = w.tape(0, w.life(0));
        let whole = len64(t);
        assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), whole, whole], "at the crash");
        assert!(e.restart_now(0));
        let w = e.world();
        let t = w.tape(0, w.life(0));
        let header = len64(t);
        assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), header, header]);
    }

    /// The deriver's R4c pick 4 and 5: a cut sits at or below every copy
    /// up, its positions are the last sequences of the committed entries up
    /// to it, a second cut never moves it down, and the committed read
    /// gives the entries the cut covers.
    #[test]
    fn a_cut_sits_below_every_copy_up_and_never_moves_down() {
        let cfg = FullConfig::BASE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(3, cfg.chaos);
        d.reset(3);
        d.run_to_end(&mut e);
        heal(&mut e, &mut d);
        let id = resource_id(PROJECT, "orders");
        let cuts = e.world_mut().cut_log("orders").expect("a cut of orders");
        assert_eq!(cuts.iter().map(|c| c.group).collect::<Vec<_>>(), [0, 1], "a cut of each group");
        for c in &cuts {
            assert!(c.index > 0, "group {}: the seed committed entries", c.group);
            for s in &e.world().servers {
                for copy in s.copies.iter().filter(|x| x.group() == (id, c.group)) {
                    assert!(copy.applied() >= c.index, "group {}: a copy up below the cut", c.group);
                }
            }
            let mut out = Vec::new();
            let commit = e.world().committed("orders", c.group, 1, &mut out).expect("its committed entries");
            assert!(commit >= c.index);
            // Healed, every copy has applied the commit: the cut is at it, and
            // its positions are those of every committed record.
            assert_eq!(commit, c.index, "group {}: healed, the cut is at the commit", c.group);
            let mut at = BTreeMap::new();
            let (mut keys, mut rest) = (wire::value::Keys::default(), &out[..]);
            while !rest.is_empty() {
                let len =
                    usize::try_from(u32::from_le_bytes(rest[..4].try_into().expect("4 bytes"))).expect("a length");
                let b = wire::batch::read(&rest[..len], &mut keys).expect("a batch reads");
                for r in b.records() {
                    if let Some(slot) = record_slot(&r) {
                        at.insert(slot, r.seq);
                    }
                }
                rest = &rest[len..];
            }
            assert!(!c.at.is_empty(), "group {}: its cut names positions", c.group);
            assert_eq!(c.at, at.into_iter().collect::<Vec<_>>(), "group {}: the cut's positions", c.group);
        }
        assert_eq!(e.world_mut().cut_log("orders").expect("again"), cuts, "a second cut of a world that has not moved");
        let low = cuts[0].index;
        e.world_mut().cuts.insert((id, 0), LogCut { group: 0, index: low + 1_000, at: vec![(7, 9)] });
        let again = e.world_mut().cut_log("orders").expect("again");
        assert_eq!(again[0], LogCut { group: 0, index: low + 1_000, at: vec![(7, 9)] }, "a cut never moves down");
    }
}
