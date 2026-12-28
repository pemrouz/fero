//! The full-stack world (server/DESIGN.md 2.1): each server runs the
//! kernel's Node, with its groups, `flow` and its own Raft copies
//! over the world's disk ([`crate::full_disk`]); the
//! network carries Node's frames between servers and to clients; a life's
//! start, each server's turn and the clients run outside
//! ([`crate::exec::Outside`]), in JavaScript under WASM, or in the Rust
//! driver of [`crate::full_client`] natively.
//!
//! **Endpoints.** Servers are endpoints 0 up, clients after them. Server
//! `s` has peer id `s + 1`, a member id of 16 bytes each `s + 1`, and the
//! address `s<s>`. The project is `shop`.
//!
//! **Lives.** A server's life is 1 at `reset` (0 until a late machine's
//! first start) and one more at each `restart`, each with its own seed, Node
//! and tape (`every` 1, header: life, member id), kept until the next `reset`.
//!
//! **Links.** A network message is a dial, a frame or an end. The server dialed sends its own `HELLO` first; a server's end takes
//! the other end's first frame apart, its `HELLO` into `LinkUp` and the
//! rest, if any, as one frame sealed again. Frames reach their end in the
//! order sent. A dial is place 0 of its dialer's direction, so an end the
//! dialer sends before its dial lands waits behind it. A link ends when
//! either side closes it, and at once when one of its messages cannot be
//! delivered, and when its server is cut; each end still open is told. A
//! message the chaos loses ends a client link at once; on a member link it
//! goes again at its sender's next tick, as TCP sends a lost segment again,
//! and the link stays up (spec/SHELL.md 5.1). When a server crashes, its
//! client links end at once, but a peer hears of a member link's end only
//! after `HALF_OPEN_TICKS`, as a keepalive would, unless a frame of its
//! reaches the server restarted first, which ends it as a reset does.
//! Member links: the lower server of a pair dials the higher at its tick,
//! when both are up, neither is cut and its own end of the pair's link is
//! not open.
//!
//! **Node's inputs** go through one queue a server, so a step's effects
//! (the disk's marks and answers above all) are inputs of their own after
//! it. The log feed
//! goes first, until `Dials::past_cap` bytes of `Past` have gone in a row.
//! Before each step the tape keeps room for the step's record, filled with
//! zeros, and the trap table names it; a step whose record outgrows it
//! fails `world`. Once the step is done the row names the whole tape with
//! an empty room, since no step is under way.
//!
//! **Local readers** (call 3, in log mode) are watched by the `flow`
//! monitor here, since it reads the disks: each batch a take hands one
//! (kind 1) must be a later batch of its group's log on its server's disk;
//! one whose cursor starts every slot at 0 skips none and, at `finish`, has
//! every batch up to its group's applied index.

use crate::exec::{Change, Chaos, Out, World};
use crate::full_disk::{first_applied, flush_ticks, pieces, spread, Disk as Store, Held, Piece, Post, PIECE};
use crate::full_found::known;
use crate::full_journal::{Journal, Rot};
pub use crate::full_machines::{disk_id, disks, Changes, Form, Machines};
use crate::full_monitor::{Monitor, Role, Seen};
use crate::full_threads::{self as threads, Heard, Hub};
use crate::num::{ix, ix64, len64};
use crate::rng::mix;
use crate::trace::{digest, Trace};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use kernel::flow::Dials;
use kernel::{Entry, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::answer::Member;
use wire::frame;
use wire::line::item;
use wire::tape::{kind_call, Event, Group, Header};

pub use crate::full_threads::Setting;

/// World time at tick 0, in milliseconds since 1970 (server/DESIGN.md 2.2).
pub const START_MS: u64 = 1_700_000_000_000;

/// The project every Node serves.
pub const PROJECT: &str = "shop";

/// The addresses machines run under, by name (`full_machines`).
pub const ADDRESSES: [&str; 4] = ["s0", "s1", "s2", "s3"];

/// The most servers (machines) and clients a configuration has.
pub const MAX_SERVERS: u32 = 4;

/// The trap table's words a kernel thread: the tape's address, its length
/// before the step under way, the end of the room kept for that step, and
/// its server's journal's cell (spec/RECORDER.md 2.5; the fourth).
pub const TRAP_ROW: u32 = 4;

/// The kernel threads a server may have in the trap table, and in a seed
/// (spec/SHELL.md 2.15).
pub const TRAP_THREADS: u32 = 16;

/// The first word of the trap row of `thread` of `server`.
#[must_use]
pub const fn trap_row(server: u32, thread: u32) -> u32 {
    TRAP_ROW * (TRAP_THREADS * server + thread)
}
pub const MAX_CLIENTS: u32 = 2;

// This world's trace tags, from 0x60. The executive's are below 0x20.
/// A Node step: server, the input's tape kind, the tape's digest after.
const T_NODE: u8 = 0x60;
/// A link made by a dial: its number, the dialer and the endpoint dialed.
const T_DIAL: u8 = 0x62;
/// A line call: server, the call's digest, its result.
const T_CALL: u8 = 0x63;
/// A client's event filed: client, kind, link.
const T_CLIENT_IN: u8 = 0x64;
/// A client's dial, send or close: client, kind, link, digest.
const T_CLIENT_OUT: u8 = 0x65;
/// The world's disk (spec/SHELL.md 5.1): a flush starts (server, the last
/// chain number it covers, its ticks), a flush lands (server, that chain
/// number), a restore is answered (server, its last chain number, its
/// pieces), a read-back is answered (server, group, its first index, its
/// entries).
const T_FLUSH: u8 = 0x68;
const T_LANDED: u8 = 0x69;
const T_RESTORE: u8 = 0x6a;
const T_BACK: u8 = 0x6b;

/// How long a Node's fresh point waits, in milliseconds: two election
/// timeouts of 10 ticks of 1 ms (server/DESIGN.md 2.13).
pub const FRESH_MS: u64 = 20;

/// How long a lease in `#sessions` lasts past its writer time: the span the
/// world's clients take (server/DESIGN.md 2.12).
pub const SESSION_MS: u64 = 1_500;

/// How long a new leader of a `#sessions` group waits before its first
/// lapse: the world's Raft election timeout, 10 ticks of 1 ms.
pub const ELECTION_MS: u64 = 10;

/// The ticks a peer takes to hear its member link's server crashed.
const HALF_OPEN_TICKS: u32 = 20;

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
    /// client's page 5.5): its own but on `churn`.
    pub part_cap: u64,
    pub queue_cap: u64,
    /// The link queue cap of each kernel thread, when a server has several
    /// (spec/SHELL.md 2.15).
    pub thread_queue_cap: u64,
    pub frame_budget: u64,
    /// Whether a flush takes one of E-01's one-writer times, drawn, not
    /// one tick (`disk`).
    pub e01: bool,
    /// The changes its seeds make to its machines (spec/HEAL.md 5.1).
    pub changes: Changes,
    /// Each Node's `ping.ms`, when not the shell's (`quiet`, HEAL 5.1).
    pub ping_ms: Option<u64>,
}

impl FullConfig {
    /// `base`: three servers, two clients, `orders` and `totals`, crashes,
    /// cuts and lost messages, the scripted frames; each life's Node
    /// drives its own Raft over the world's disk.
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
        },
        heal_ticks: 300,
        scripted: true,
        ring_cap: kernel::flow::RING_CAP,
        part_cap: kernel::flow::PART_CAP,
        queue_cap: kernel::flow::QUEUE_CAP,
        thread_queue_cap: kernel::flow::QUEUE_CAP,
        frame_budget: kernel::flow::FRAME_BUDGET,
        e01: false,
        changes: Changes::None,
        ping_ms: None,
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
        },
        heal_ticks: 300,
        scripted: false,
        ring_cap: kernel::flow::RING_CAP,
        part_cap: kernel::flow::PART_CAP,
        queue_cap: kernel::flow::QUEUE_CAP,
        thread_queue_cap: kernel::flow::QUEUE_CAP,
        frame_budget: kernel::flow::FRAME_BUDGET,
        e01: false,
        changes: Changes::None,
        ping_ms: None,
    };

    /// `derive`: `base`, where server 0's lives run a deriver outside Rust
    /// (the deriver's page 5.1). `base` keeps its lines, and its planted
    /// copies (RP7, RP8) theirs.
    pub const DERIVE: FullConfig = FullConfig { name: "derive", ..FullConfig::BASE };

    /// `crash`: `derive` with crashes three times as likely, so the
    /// deriver's server dies and comes back in nearly every seed (the
    /// deriver's page, 5.1 and 6.4). Its servers' lives run the deriver
    /// only outside Rust.
    pub const CRASH: FullConfig =
        FullConfig { name: "crash", chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos }, ..FullConfig::BASE };

    /// `two`: `base`, where two servers' lives each run a deriver under
    /// one name outside Rust (the deriver's page, 5.1).
    pub const TWO: FullConfig = FullConfig { name: "two", ..FullConfig::BASE };

    /// `behind`, `cut` and `cut-one`: `derive` with `flow`'s ring at 8 KB,
    /// where the deriver pauses past the ring outside Rust; in the two cut
    /// rows the runner has the world cut the source's log (the deriver's
    /// page 5.1).
    pub const BEHIND: FullConfig = FullConfig { name: "behind", ring_cap: 8 << 10, ..FullConfig::BASE };
    /// See [`FullConfig::BEHIND`].
    pub const CUT: FullConfig = FullConfig { name: "cut", ring_cap: 8 << 10, ..FullConfig::BASE };
    /// See [`FullConfig::BEHIND`].
    /// `cut-one` crashes as `crash` does, so its lives run records again
    /// (at `derive`'s rate no write was told `skipped`).
    pub const CUT_ONE: FullConfig = FullConfig {
        name: "cut-one",
        ring_cap: 8 << 10,
        chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos },
        ..FullConfig::BASE
    };

    /// `methods` (server/DESIGN.md 2.9): `base`'s world with no scripted
    /// frames, where the TypeScript clients call the methods of `totals`.
    /// The Rust driver's clients make no call, so it runs here as `base`
    /// would with no scripted frames.
    pub const METHODS: FullConfig = FullConfig { name: "methods", scripted: false, ..FullConfig::BASE };

    /// `churn` (the client's page 5.5; 2.21): `base`'s world with `flow`'s
    /// part cap at 24 bytes, above the world's largest row and below two,
    /// so a picture of two rows or more comes in parts and no row is cut,
    /// and its frame budget at 4 KiB, so each whole picture, its place 8
    /// KB, goes in a frame of its own; and a 1 KB ring, about two batches,
    /// so a client away for longer takes a picture again on its resume. Its
    /// queue cap is 12 KiB, above one whole group's picture and below two,
    /// so a whole's second picture waits for the first to be taken (the
    /// page's 2.10, "A picture across steps"). Its TypeScript clients
    /// churn; the Rust driver's clients run here as on `base`.
    pub const CHURN: FullConfig = FullConfig {
        name: "churn",
        ring_cap: 1 << 10,
        part_cap: 24,
        queue_cap: 12 << 10,
        thread_queue_cap: 8256,
        frame_budget: 4 << 10,
        ..FullConfig::BASE
    };

    /// `still` (the recorder page 5.4): `base`'s three servers, one client,
    /// `orders` alone and no chaos at all, for the recorder's counted pins.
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

    /// `disk` (spec/SHELL.md 5.1): `base`'s world, each flush taking one of
    /// E-01's one-writer times, drawn, and crashes three times as likely,
    /// as `crash`, so a crash often finds rows written and not yet flushed.
    pub const DISK: FullConfig = FullConfig {
        name: "disk",
        chaos: Chaos { crash_per_1000: 60, ..FullConfig::BASE.chaos },
        e01: true,
        ..FullConfig::BASE
    };

    /// `flow`'s dials as this configuration sets them under a setting; the
    /// past cap is always `flow`'s own. A replay makes each Node with them.
    #[must_use]
    pub const fn dials(&self, setting: Setting) -> Dials {
        Dials {
            ring_cap: self.ring_cap,
            queue_cap: match setting {
                Setting::One => self.queue_cap,
                Setting::Group | Setting::Shared(_) => self.thread_queue_cap,
            },
            part_cap: self.part_cap,
            frame_budget: self.frame_budget,
            past_cap: kernel::flow::PAST_CAP,
        }
    }

    /// The configurations, in the WASM build's order.
    pub const ALL: [FullConfig; 19] = [
        Self::BASE,
        Self::SOLO,
        Self::DERIVE,
        Self::CRASH,
        Self::TWO,
        Self::METHODS,
        Self::BEHIND,
        Self::CUT,
        Self::CUT_ONE,
        Self::CHURN,
        Self::STILL,
        Self::DISK,
        Self::GROW,
        Self::HEAL,
        Self::WIPE,
        Self::SHORT,
        Self::QUIET,
        Self::DIRECTORY,
        Self::DIRHOST,
    ];

    /// A configuration by its name.
    #[must_use]
    pub fn named(name: &str) -> Option<FullConfig> {
        Self::ALL.iter().find(|c| c.name == name).copied()
    }
}

/// A message on the fake network.
#[derive(Debug)]
pub enum Msg {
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
pub(crate) enum EndAt {
    /// A server's end, by Node's link number; none until the dial comes.
    Server { server: u32, link: Option<u32> },
    /// A client's end, by the client's own link number.
    Client { client: u32, link: u32 },
}

impl EndAt {
    pub(crate) fn endpoint(self) -> u32 {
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
pub(crate) struct Link {
    pub(crate) ends: [EndAt; 2],
    pub(crate) member: bool,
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

/// An input for Node, owned, waiting in its thread's queue.
#[derive(Debug)]
pub(crate) enum In {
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
    /// Under `group`: a frame of which the thread takes the messages at the
    /// places listed (`wire::tape::put_rising`), and a hand-off's body.
    Part {
        link: u32,
        list: Vec<u8>,
        bytes: Vec<u8>,
    },
    Hand(Vec<u8>),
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
    /// The durable mark, by the thread's own number, a read-back's answer
    /// (each entry its index, term, batch and chain number) and a restore's
    /// piece.
    Durable {
        own: u64,
    },
    /// Tape 26, the free space the world posts on `short` (`full_disk.rs`).
    Free(Post),
    /// Tape 5, the store's answer (`full_found.rs`).
    Store {
        resource: u64,
        form: u8,
        id: [u8; 16],
    },
    Back {
        group: Group,
        entries: Vec<Held>,
    },
    Boot(Piece),
}

impl In {
    /// Whether it waits on a thread's returns, which a thread reads before
    /// its links' inboxes: the journal's and the reader's answers, and every
    /// hand-off but form 9, which goes behind its link's frames
    /// (spec/SHELL.md 2.15).
    pub(crate) fn returned(&self) -> bool {
        match self {
            In::Hand(body) => !matches!(threads::hand(body), wire::tape::Hand::Dropped { .. }),
            In::Durable { .. } | In::Free(_) | In::Back { .. } | In::Boot(_) => true,
            _ => false,
        }
    }
}

/// One kernel thread of a server's life (spec/SHELL.md 2.15): its Node and
/// what waits for it. Its number is its place in its server's list. Under
/// `one` a server has thread 0 alone.
#[derive(Debug)]
pub(crate) struct Thr {
    pub(crate) node: Node,
    pub(crate) out: NodeOut,
    pub(crate) queue: VecDeque<In>,
    /// Bytes handed out on each link since its last `Sent`.
    pub(crate) sent: BTreeMap<u32, u64>,
    /// Bytes of `Past` given in a row.
    past_run: u64,
    /// The last durable mark it was given, its own row's number.
    posted: u64,
    /// The links its Node holds up, and the clock of the last `PING` it has
    /// read on each member link (`link-pings.1`).
    pub(crate) links: BTreeSet<u32>,
    pub(crate) pinged: BTreeMap<u32, u64>,
}

/// What one kernel thread of a life leaves, kept to the next `reset`.
#[derive(Debug)]
struct Track {
    tape: Tape,
    /// How much of the tape was read out.
    read: u64,
    /// The groups it held in the life, in the order they opened.
    groups: Vec<Group>,
    /// The number of its first own row: the life's first chain number under
    /// `one`, 1 under `group`.
    first: u64,
    /// The chain number of each of its own rows, in order.
    chains: Vec<u64>,
}

impl Track {
    /// Its own number of its last row at or before chain number `chain`;
    /// one less than its first when it has none.
    fn through(&self, chain: u64) -> u64 {
        self.first - 1 + len64(&self.chains[..self.chains.partition_point(|&c| c <= chain)])
    }

    /// The chain number of its own row `own`, none for one it did not
    /// write.
    fn chain(&self, own: u64) -> Option<u64> {
        own.checked_sub(self.first).and_then(|k| self.chains.get(ix64(k)).copied())
    }
}

/// One server: what stays one a process, and its kernel threads.
#[derive(Debug, Default)]
pub(crate) struct Srv {
    up: bool,
    pub(crate) life: u32,
    life_seed: u64,
    /// Its kernel threads while it is up.
    pub(crate) threads: Vec<Thr>,
    /// What each kernel thread of each life left; this life's are the last.
    lives: Vec<Vec<Track>>,
    /// The id files each life's front was made with, as text
    /// ([`crate::full_found::ids_text`]), this life's the last.
    ids: Vec<String>,
    /// The chain number the life's first row takes.
    first: u64,
    /// The resource numbers open in this life, each its id.
    pub(crate) numbers: BTreeMap<u64, [u8; 16]>,
    /// Under `one`: the opens call 8 numbered whose id Node does not hold
    /// yet, each its name (HEAL 2.3, "Wired in Node and `io`").
    waiting: BTreeMap<u64, String>,
    /// The threads of each resource opened in this life, by its number:
    /// group 0's and group 1's. A closed one's stay.
    pub(crate) places: BTreeMap<u64, [u32; 2]>,
    pub(crate) next_link: u32,
    /// Node's links, each its world link.
    pub(crate) ends: BTreeMap<u32, u32>,
    /// The resources whose kind 10 a take has given in this life.
    pub(crate) opened: BTreeSet<u64>,
    /// Node's links given `LinkUp`.
    upped: BTreeSet<u32>,
    pub(crate) woke: bool,
    /// The tick the main thread asked to step at, outside Rust: a
    /// deriver's pause ends then (the deriver's page 5.1).
    due: Option<u32>,
    /// Whether Node woke the main thread for the last turn phase 8 gave.
    turn_woke: bool,
    cut_until: u32,
    peers_until: u32,
    /// The draws made from this server's own stream this seed: which thread
    /// steps next, and each hand-off's delay.
    pub(crate) draws: u64,
    /// What a server of several threads keeps beside them.
    pub(crate) hub: Hub,
}

impl Srv {
    /// The Node that holds group `group` of resource `number`.
    fn holder(&self, number: u64, group: u16) -> Option<&Node> {
        let t = self.places.get(&number)?[ix(u32::from(group))];
        self.threads.get(ix(t)).map(|t| &t.node)
    }
}

/// One client's side of the world: what it is told, and its links.
#[derive(Debug, Default)]
pub(crate) struct Cli {
    pub(crate) inbox: VecDeque<ClientEvent>,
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
    /// Gains of the lead: the terms of a group a copy was seen leading in
    /// after a step.
    pub gains: u64,
    pub links_made: u64,
    pub links_broken: u64,
    pub feeds: u64,
    /// Inputs waiting that went before a feed, its `Past`s past `past_cap`.
    pub paced: u64,
    pub local_batches: u64,
    pub local_ends: u64,
    pub heal: u64,
    /// Crashes of a server whose copy of a `totals` group led with a
    /// marked record on its disk past its commit index.
    pub marked_tail_kills: u64,
    /// `Past`s of `orders` given to local readers' feeds.
    pub pasts: u64,
    /// Fresh points asked, and ended reached and not (server/DESIGN.md
    /// 2.13).
    pub fresh_asked: u64,
    pub fresh_reached: u64,
    pub fresh_not: u64,
    /// Read states dropped as another life's: none, since Node drives its
    /// own Raft. Kept as the module's count 10.
    pub fresh_stale: u64,
    /// The most bytes any link's queue held in `flow`, over the lives
    /// that ended (CL5; the client's page 5.5).
    pub flow_peak: u64,
    /// The pictures that waited for their link's room at least once in
    /// `flow`, over the lives that ended (the client's page 2.10, "A
    /// picture across steps").
    pub flow_waited: u64,
    /// The disk's work (spec/SHELL.md 5.1): flushes started, rows a crash
    /// lost, restores and read-backs answered.
    pub flushes: u64,
    pub rows_lost: u64,
    pub restores: u64,
    pub backs: u64,
    /// Under `group`, the hand-offs of each form of kind 23 a Node stepped,
    /// by the form's number, 1 to 25 (spec/SHELL.md 2.15).
    pub hands: [u64; 26],
    /// Tables of the directory host its machine's crash ended.
    pub host_ends: u64,
}

/// Why a line call was refused before it was an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The server is down.
    Down,
    /// The bytes are not one tape event of a line call.
    Bytes(String),
}

/// One group's cut of its log by the world: a reader below the ring is fed
/// from the index after it.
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
    pub(crate) cfg: FullConfig,
    pub(crate) seed: u64,
    pub(crate) now: u32,
    pub(crate) servers: Vec<Srv>,
    journals: Vec<Journal>,
    /// Each server's disk: its flushes and its log views.
    pub(crate) store: Vec<Store>,
    /// `durable`'s plant: the disk posts the durable mark as it writes the
    /// rows, before the flush lands (spec/SHELL.md 5.1).
    early_mark: bool,
    /// A test's memory cap for Node's Raft, in place of the shell's: a
    /// small one makes the leaders ask read-backs.
    memory_cap: Option<u64>,
    /// For `durable`, each entry any copy applied this seed, by group and
    /// index: its term.
    applied: BTreeMap<(([u8; 16], u16), u64), u64>,
    /// The world's cuts of logs, by resource and group.
    cuts: BTreeMap<([u8; 16], u16), LogCut>,
    pub(crate) links: BTreeMap<u32, Link>,
    next_link: u32,
    pub(crate) clients: Vec<Cli>,
    pub(crate) monitor: Monitor,
    pub counters: Counters,
    dials: Dials,
    /// The rule a plant switches off, if any.
    plant: Option<&'static str>,
    /// How a server lays its groups on kernel threads: this seed's, and the
    /// next one's.
    pub(crate) setting: Setting,
    next_setting: Setting,
    /// The trap table: a row for each of [`TRAP_THREADS`] kernel threads of
    /// each server ([`trap_row`]), its tape's address, its length
    /// before the step under way, the end of the room kept for that step's
    /// record, and the address of its server's journal's cell (the
    /// journal's address and length); zeros for a thread not made. Made
    /// once; its address never moves.
    trap: Vec<u64>,
    /// `every` for each tape begun from here; `None` records nothing
    /// (`Tape::off`; spec/RECORDER.md 5.1).
    every: Option<u32>,
    /// Each local reader in log mode (call 3), by its server and sub, for
    /// the `flow` monitor.
    readers: BTreeMap<(u32, u64), Watch>,
    /// With several threads, each reader the main thread ended, with the
    /// index its group's copy had applied then: a batch up to it may still
    /// come up, since a thread applies after its gather, and the main thread
    /// passes it over (SHAPES 10.3, kind 1).
    pub(crate) left: BTreeMap<(u32, u64), (Watch, u64)>,
    /// The buffer a take or a read fills: it only grows, and is never
    /// cleared, so a call's room costs nothing until it is filled.
    room: Vec<u8>,
    /// The fault seed's dial: one batch gone bad on a server's disk
    /// (spec/RECORDER.md 2.7).
    rot: Rot,
    /// The `fresh` monitor's record of each fresh point not yet ended, by
    /// its server and number: its resource's number, and a group the
    /// highest commit index on any server's disk at the call.
    fresh: BTreeMap<(u32, u64), (u64, [u64; 2])>,
    /// The member links' messages the chaos lost, each to go again at its
    /// sender's next tick: sender, receiver, message (spec/SHELL.md 5.1).
    again: Vec<(u32, u32, Msg)>,
    /// This seed's machines: their names, changes and kills.
    pub machines: Machines,
    /// The soft directory, in a configuration that runs one.
    pub(crate) dirs: crate::full_directory::Dirs,
    /// The store and each machine's id files (spec/HEAL.md 2.3).
    pub(crate) objects: crate::full_found::Objects,
}

/// A local reader in log mode the `flow` monitor watches: each batch it
/// gets must be a later batch of its group's log on its server's disk, and
/// none skipped when its cursor starts every slot at 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Watch {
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
            cuts: BTreeMap::new(),
            links: BTreeMap::new(),
            next_link: 0,
            clients: Vec::new(),
            monitor: Monitor::default(),
            counters: Counters::default(),
            dials: cfg.dials(Setting::One),
            plant: None,
            setting: Setting::One,
            next_setting: Setting::One,
            trap: vec![0; ix(TRAP_ROW * TRAP_THREADS * MAX_SERVERS)],
            every: Some(1),
            readers: BTreeMap::new(),
            left: BTreeMap::new(),
            room: Vec::new(),
            rot: Rot::default(),
            fresh: BTreeMap::new(),
            again: Vec::new(),
            machines: Machines::default(),
            dirs: crate::full_directory::Dirs::default(),
            objects: crate::full_found::Objects::default(),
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
        let up = self.servers.iter().flat_map(|s| &s.threads).map(|t| t.node.flow().counts().peak);
        up.fold(self.counters.flow_peak, u64::max)
    }

    /// The pictures that waited for their link's room at least once this
    /// seed, over every life of every server, the lives still up among
    /// them (the client's page 2.10, "A picture across steps").
    #[must_use]
    pub fn flow_waited(&self) -> u64 {
        let up = self.servers.iter().flat_map(|s| &s.threads).map(|t| t.node.flow().counts().waited);
        up.fold(self.counters.flow_waited, u64::saturating_add)
    }

    /// `flow`'s ring cap in bytes, for the lives to come: a small one has
    /// local readers fed the log below the ring.
    pub fn set_ring_cap(&mut self, cap: u64) {
        self.dials.ring_cap = cap;
    }

    /// The heal's calm ticks, for the seeds to come: the TypeScript clients'
    /// resend span, 1 to 2 s, needs more than the Rust driver's 300
    /// (server/DESIGN.md 2.1, "The heal's length").
    pub fn set_heal_ticks(&mut self, n: u32) {
        self.cfg.heal_ticks = n;
    }

    /// `durable`'s plant, for the seeds to come: the disk posts the durable
    /// mark as it writes the rows, before the flush lands.
    pub fn set_early_mark(&mut self, on: bool) {
        self.early_mark = on;
    }

    /// A test's memory cap for Node's Raft, for the lives to come: a small
    /// one makes the leaders ask read-backs.
    pub fn set_memory_cap(&mut self, cap: Option<u64>) {
        self.memory_cap = cap;
    }

    /// A server's disk. A view, for tests.
    #[must_use]
    pub fn disk(&self, server: u32) -> &Store {
        &self.store[ix(server)]
    }

    /// Switches one rule off before each Node step, from now on.
    pub fn set_plant(&mut self, plant: Option<&'static str>) {
        self.plant = plant;
    }

    /// The server whose disk has one batch go bad in each seed to come, or
    /// none: the fault seed's dial (spec/RECORDER.md 2.7).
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

    /// The Node of a server's kernel thread, while it is up.
    #[must_use]
    pub fn node(&self, server: u32, thread: u32) -> Option<&Node> {
        self.servers[ix(server)].threads.get(ix(thread)).map(|t| &t.node)
    }

    /// How a server lays its groups on kernel threads, in the seeds to come,
    /// with the configuration's queue cap for it
    /// (spec/SHELL.md 2.15).
    pub fn set_threads(&mut self, setting: Setting) {
        self.next_setting = setting;
        self.dials.queue_cap = self.cfg.dials(setting).queue_cap;
    }

    /// This seed's setting.
    #[must_use]
    pub const fn setting(&self) -> Setting {
        self.setting
    }

    /// How many kernel threads a server's life made.
    #[must_use]
    pub fn threads(&self, server: u32, life: u32) -> u32 {
        crate::num::len32(&self.servers[ix(server)].lives[ix(life - 1)])
    }

    /// The groups a kernel thread of a life held, in the order they opened.
    #[must_use]
    pub fn groups(&self, server: u32, life: u32, thread: u32) -> &[Group] {
        &self.track(server, life, thread).groups
    }

    fn track(&self, server: u32, life: u32, thread: u32) -> &Track {
        &self.servers[ix(server)].lives[ix(life - 1)][ix(thread)]
    }

    /// World time at the tick that is running, in milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> u64 {
        START_MS + u64::from(self.now)
    }

    /// How many answers a client link or a kind 9 item carried with each
    /// refusal code this seed (spec/SHELL.md 2.15).
    #[must_use]
    pub const fn refused(&self) -> &BTreeMap<u8, u64> {
        &self.monitor.refused
    }

    /// The monitors' counts.
    #[must_use]
    pub fn monitor_counts(&self) -> crate::full_monitor::Counts {
        self.monitor.counts
    }

    /// `every` for each tape begun from here, `None` for a tape that
    /// records nothing (spec/RECORDER.md 5.1). The executive's trace moves
    /// with it only for `None`: it folds the running digest, which folds
    /// every step whatever `every` is. The seed line moves with it too: it
    /// folds the tapes (2.7).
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

    /// The tape of a life's kernel thread since its last read, which this
    /// read moves on.
    pub fn tape_since(&mut self, server: u32, life: u32, thread: u32) -> &[u8] {
        let k = ix(life.checked_sub(1).expect("lives count from 1"));
        let t = &mut self.servers[ix(server)].lives[k][ix(thread)];
        let from = t.read;
        t.read = len64(&t.tape.buf);
        &t.tape.buf[ix64(from)..]
    }

    /// The tick a server's main thread asks to step at, outside Rust, or
    /// none: phase 8 gives it a turn at the first tick at or past it, then
    /// forgets it, as a life's start does (the deriver's page 5.1).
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

    /// The whole tape of a life's kernel thread.
    #[must_use]
    pub fn tape(&self, server: u32, life: u32, thread: u32) -> &[u8] {
        &self.track(server, life, thread).tape.buf
    }

    /// The tape each kernel thread of each life of a server left, life 1
    /// first and thread 0 first in it.
    #[must_use]
    pub fn trace(&self, server: u32) -> Vec<Vec<&[u8]>> {
        self.servers[ix(server)].lives.iter().map(|l| l.iter().map(|t| &t.tape.buf[..]).collect()).collect()
    }

    /// The id files each life of a server made its front with, as text
    /// ([`crate::full_found::ids_text`]), life 1 first.
    #[must_use]
    pub fn ids(&self, server: u32) -> Vec<&str> {
        self.servers[ix(server)].ids.iter().map(String::as_str).collect()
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

    /// A new life of `server`: a new seed, and its first kernel thread,
    /// which holds every group under `one` and is the front under `group`.
    fn new_life(&mut self, server: u32, now: u32) {
        let s = &mut self.servers[ix(server)];
        s.life += 1;
        (s.life_seed, _) = life_seed_of(self.seed, server, s.life);
        // A life starts one past the last row a flush covered: a crash lost
        // the rest (spec/SHELL.md 5.1).
        let first = self.store[ix(server)].durable() + 1;
        s.first = first;
        s.lives.push(Vec::new());
        s.up = true;
        s.due = None;
        let life = u64::from(s.life);
        // A life numbers its points from 1: the last life's are gone.
        self.fresh.retain(|&(at, _), _| at != server);
        self.journals[ix(server)].segment_at(life, member_id(self.machines.name(server)), first);
        let ids = self.objects.ids(server, &self.journals[ix(server)]);
        self.servers[ix(server)].hub = Hub::new(&known(&ids));
        self.servers[ix(server)].ids.push(crate::full_found::ids_text(&ids));
        for t in 0..TRAP_THREADS {
            let at = ix(trap_row(server, t));
            self.trap[at..at + 4].fill(0);
        }
        self.new_thread(server);
        self.directory_life(server, now);
    }

    /// The next kernel thread of a server's life: its Node and its tape.
    /// Gives its number.
    pub(crate) fn new_thread(&mut self, server: u32) -> u32 {
        let (members, disks) = self.hosts(server);
        // The front, or the one Node, takes the id files the dir held at
        // boot (spec/HEAL.md 2.3, "Wired in Node and `io`").
        let front = self.servers[ix(server)].threads.is_empty();
        let ids = if front { self.objects.ids(server, &self.journals[ix(server)]) } else { Vec::new() };
        let ids = known(&ids);
        let s = &mut self.servers[ix(server)];
        let thread = crate::num::len32(&s.threads);
        assert!(thread < TRAP_THREADS, "monitor: world: server {server}'s life made more than {TRAP_THREADS} threads");
        let (_, seed) = life_seed_of(self.seed, server, s.life);
        let member = member_id(self.machines.name(server));
        self.machines.made(server, self.cfg.names());
        let d = raft_dials(s.first, self.setting, self.cfg.ping_ms);
        let raft = kernel::Dials { memory_cap: self.memory_cap.unwrap_or(d.memory_cap), ..d };
        let mut node = Node::new(&NodeOpts {
            project: PROJECT,
            member,
            disk: disk_id(server),
            seed,
            index_key: kernel::index::Key::FIXED,
            members: &members,
            disks: &disks,
            dials: self.dials,
            fresh_ms: FRESH_MS,
            session_ms: SESSION_MS,
            election_ms: ELECTION_MS,
            consensus: raft,
            threads: self.setting.of(thread),
            ids: &ids,
            // The world's machines are one box (spec/HEAL.md 2.3).
            one_box: true,
        });
        // What each step did in its order, for `after-lapse` (spec/SHELL.md
        // 5.1).
        node.keep_done();
        s.threads.push(Thr {
            node,
            out: NodeOut::default(),
            queue: VecDeque::new(),
            sent: BTreeMap::new(),
            past_run: 0,
            posted: d.first_chain - 1,
            links: BTreeSet::new(),
            pinged: BTreeMap::new(),
        });
        let header = Header { epoch: u64::from(s.life), member };
        let tape = self.every.map_or_else(Tape::off, |every| Tape::new(&header, every));
        // The trap table names the thread's tape at once, with no step
        // under way: an empty room, so a trap before its first step reads
        // none of the old life's tape as this one's.
        let (ptr, len) = (crate::num::addr(tape.buf.as_ptr()), len64(&tape.buf));
        let at = ix(trap_row(server, thread));
        let cell = self.journals[ix(server)].cell();
        self.trap[at..at + 4].copy_from_slice(&[ptr, len, len, cell]);
        let track = Track { tape, read: 0, groups: Vec::new(), first: d.first_chain, chains: Vec::new() };
        s.lives.last_mut().expect("a life has its threads").push(track);
        thread
    }

    // ---- Node's steps ----

    /// One Node step on an input, its record kept in room made first, then
    /// its monitors, then what it handed out.
    pub(crate) fn node_step(&mut self, server: u32, thread: u32, input: NodeIn<'_>, room: u64, out: &mut Out<'_, Msg>) {
        self.arm();
        self.machines.voters_started();
        self.told(server, thread, &input);
        let kind = kind_of(&input);
        let seen = Seen::of(&input);
        if let NodeIn::Hand(h) = &input {
            self.counters.hands[ix(u32::from(h.form()))] += 1;
            match h {
                wire::tape::Hand::Open { .. } => self.opens(server, thread),
                wire::tape::Hand::Dropped { link, sub } => self.drops(server, thread, *link, *sub),
                wire::tape::Hand::Taken => self.taken_ahead(server, thread),
                _ => {}
            }
        }
        let roles: BTreeMap<u32, Role> = {
            let s = &self.servers[ix(server)];
            s.ends
                .iter()
                .filter_map(|(nl, wl)| {
                    self.links.get(wl).map(|l| (*nl, if l.member { Role::Member } else { Role::Client }))
                })
                .collect()
        };
        // A member frame's bytes, for the `journal` monitor's check of its
        // pointer form after the step (R12).
        let member_frame = match &input {
            NodeIn::Frame { link, bytes } | NodeIn::Part { link, bytes, .. }
                if roles.get(link) == Some(&Role::Member) =>
            {
                Some(bytes.to_vec())
            }
            _ => None,
        };
        let Srv { threads, lives, .. } = &mut self.servers[ix(server)];
        let Thr { node, out: nout, queue, .. } = &mut threads[ix(thread)];
        let waiting = !queue.is_empty();
        let tape = &mut lives.last_mut().expect("a server up has a life")[ix(thread)].tape;
        let len = len64(&tape.buf);
        tape.buf.reserve(ix64(room));
        for b in tape.buf.spare_capacity_mut().iter_mut().take(ix64(room)) {
            b.write(0);
        }
        let at = ix(trap_row(server, thread));
        self.trap[at] = crate::num::addr(tape.buf.as_ptr());
        self.trap[at + 1] = len;
        self.trap[at + 2] = len + room;
        nout.clear();
        node.step(input, tape, nout);
        assert!(
            crate::num::addr(tape.buf.as_ptr()) == self.trap[at] && len64(&tape.buf) <= len + room,
            "monitor: world: server {server} thread {thread}'s tape outgrew the room kept for a step of kind {kind}: {} \
             bytes past {room}",
            len64(&tape.buf) - len
        );
        // The step is done, so no step is under way: the row names the
        // whole tape with an empty room, and a trap in another server's step
        // or in a monitor reads this tape whole, its last digest with it
        // (spec/RECORDER.md 2.5).
        let whole = len64(&tape.buf);
        self.trap[at + 1] = whole;
        self.trap[at + 2] = whole;
        out.event();
        self.counters.node_steps += 1;
        out.trace.u8(T_NODE);
        out.trace.varint(u64::from(server));
        if self.setting != Setting::One {
            out.trace.varint(u64::from(thread));
        }
        out.trace.u8(kind);
        out.trace.u64(tape.digest());
        let role = |l: u32| roles.get(&l).copied();
        self.monitor.step((server, thread), &seen, waiting, nout, node, &role);
        if self.setting == Setting::One {
            self.start_copies(server);
        }
        self.new_peers(server);
        self.disk_full(server);
        if self.setting != Setting::One {
            self.stepped(server, thread, &seen, &role);
        }
        self.handed(server, thread, out);
        if let Some(f) = member_frame {
            self.pointed(server, thread, len, &f);
        }
        self.made_ahead(server, out);
    }

    /// The `journal` monitor on a member frame's event, after its step and
    /// its rows are written (R12; spec/SHELL.md 5.1): in its pointer form,
    /// the rows its list names are entry rows of the server's journal, each
    /// of the group, index and term of the type 1 entry it stands for, and
    /// the frame put back from them is the frame Node took. Each row it
    /// names was handed to Node by an input, so the fault seed's rot never
    /// takes it (5.1, "The fault seed"). The rows are the thread's own, and
    /// of a frame taken in part it names only the rows of the messages on
    /// its list (spec/SHELL.md 2.15).
    fn pointed(&mut self, server: u32, thread: u32, at: u64, frame: &[u8]) {
        let track = &self.servers[ix(server)].lives.last().expect("a server up has a life")[ix(thread)];
        let mut r = wire::num::Reader::new(&track.tape.buf[ix64(at)..]);
        let (list, rows, left) = match r.tape_event() {
            Ok(Event::Pointed { rows, frame, .. }) => (None, rows, frame),
            Ok(Event::PartPointed { list, rows, frame, .. }) => (Some(list), rows, frame),
            _ => return,
        };
        self.monitor.counts.pointers += 1;
        let named: Vec<u64> = wire::tape::chains(rows).map(|own| track.chain(own).unwrap_or(0)).collect();
        for &c in &named {
            self.rot.read(server, c);
        }
        let journal = &self.journals[ix(server)];
        let mut whole = Vec::new();
        let batch = |own: u64| journal.batch(track.chain(own)?);
        let put = match list {
            None => wire::tape::put_back(left, rows, batch, &mut whole),
            Some(l) => wire::tape::put_back_listed(left, l, rows, batch, &mut whole),
        };
        assert!(
            put.is_ok() && whole == frame,
            "monitor: journal: server {server}: a frame in its pointer form does not put back whole from the rows its \
             list names ({put:?})"
        );
        let f = frame::read(frame, frame::CAP).expect("a frame in its pointer form read whole");
        let mut chains = named.into_iter();
        let taken: Option<BTreeSet<u64>> = list.map(|l| wire::tape::rising(l).collect());
        let mine = |place: u64| taken.as_ref().is_none_or(|t| t.contains(&place));
        let listed = (0u64..).zip(f.messages()).filter(|(place, _)| mine(*place)).map(|(_, m)| m);
        for m in listed.filter(|m| m.verb == frame::APPEND) {
            let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
                continue;
            };
            let g = a.fields.head.group;
            for e in a.entries().filter(|e| e.data.batch().is_some()) {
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

    /// What a step handed out: the wake, its frames, its closes, its rows
    /// and, under `group`, its hand-offs.
    fn handed(&mut self, server: u32, thread: u32, out: &mut Out<'_, Msg>) {
        let mut o = core::mem::take(&mut self.servers[ix(server)].threads[ix(thread)].out);
        if o.wake {
            self.thread_woke(server, thread, out.now);
        }
        for (nl, f) in o.frames.drain(..) {
            let s = &mut self.servers[ix(server)];
            let Some(&wl) = s.ends.get(&nl) else {
                self.directory_frame(server, thread, nl, &f, out);
                continue;
            };
            *s.threads[ix(thread)].sent.entry(nl).or_insert(0) += len64(&f);
            self.send_item(wl, server, Item::Frame(f), out);
        }
        for (nl, _) in o.closed.drain(..) {
            self.close_end(server, nl, Some(thread), out);
        }
        self.disk_out(server, thread, &mut o, out);
        self.watch_copies(server, thread, &o);
        for (to, body) in o.hands.drain(..) {
            self.hand_off(server, thread, to, body, out);
        }
        self.servers[ix(server)].threads[ix(thread)].out = o;
    }

    /// A server closes its end of link `nl`: a Node's close, `by` its
    /// thread, or the routing's. The other threads that hold the link are
    /// told it is down.
    pub(crate) fn close_end(&mut self, server: u32, nl: u32, by: Option<u32>, out: &mut Out<'_, Msg>) {
        let s = &mut self.servers[ix(server)];
        s.upped.remove(&nl);
        for t in &mut s.threads {
            t.sent.remove(&nl);
        }
        let Some(wl) = s.ends.remove(&nl) else { return self.directory_closed(server, nl, by) };
        self.send_item(wl, server, Item::Fin, out);
        // This end is gone; the link stays until the other end takes the
        // frames and the end.
        if let Some(l) = self.links.get_mut(&wl) {
            let d = if l.ends[0].endpoint() == server { 0 } else { 1 };
            l.gone[d] = true;
        }
        self.link_gone(server, nl, by);
    }

    /// The monitors that read a thread's copies after its step and the
    /// world's write of its rows (`raft`, `after-lapse`).
    fn watch_copies(&mut self, server: u32, thread: u32, o: &NodeOut) {
        let views = self.views(server, Some(thread));
        let done = self.servers[ix(server)].threads[ix(thread)].node.take_done();
        let (store, journal) = (&self.store[ix(server)], &self.journals[ix(server)]);
        let entry = |(id, group): ([u8; 16], u16), index: u64| {
            let &(term, chain) = store.written.get(&(id, group))?.entries.get(&index)?;
            Some((term, journal.batch(chain)?))
        };
        // How far each copy really applied: a `#sessions` thread keeps a
        // lapse's entry unapplied through its first phase, and one that is
        // gone applies nothing more.
        let s = &self.servers[ix(server)];
        let real = |(id, group): ([u8; 16], u16)| -> u64 {
            let number = s.numbers.iter().find(|n| *n.1 == id).map(|n| *n.0);
            let held = number.and_then(|n| s.holder(n, group)?.group(n, group));
            held.map_or(0, |(g, _)| g.applied())
        };
        for (key, index, term) in self.monitor.copies(server, &views, &entry, &o.rows, &done, &real) {
            if self.applied.insert((key, index), term).is_none() {
                self.durable(key, index, term);
            }
        }
        self.counters.gains = self.monitor.leads_seen();
    }

    /// `durable` (spec/SHELL.md 5.1): an entry a copy applied, of group
    /// `key` at `index` in `term`, is flushed on a majority of the names,
    /// each read at its first machine, which keeps its flush when killed
    /// (spec/HEAL.md 5.1). Checked at each apply, crash and seed's end.
    ///
    /// # Panics
    /// `monitor: durable: ...` when it is not.
    fn durable(&self, key: ([u8; 16], u16), index: u64, term: u64) {
        let held = |d: &Store| d.flushed.get(&key).and_then(|l| l.entries.get(&index)).is_some_and(|e| e.0 == term);
        let names = self.cfg.names();
        let n = len64(&self.store.iter().take(ix(names)).filter(|d| held(d)).collect::<Vec<_>>());
        assert!(
            2 * n > u64::from(names),
            "monitor: durable: group {} index {index} of term {term}, applied, is in the flushed log of {n} of {names} servers",
            key.1,
        );
    }

    /// The view of each copy up on `server`, on `thread` alone when it
    /// names one, by resource number and group.
    fn views(&self, server: u32, thread: Option<u32>) -> Vec<(([u8; 16], u16), kernel::CopyView)> {
        let s = &self.servers[ix(server)];
        let mut views = Vec::new();
        for (&number, &id) in &s.numbers {
            for (g, t) in (0u16..).zip(s.places.get(&number).copied().unwrap_or_default()) {
                if thread.is_some_and(|only| only != t) {
                    continue;
                }
                if let Some(c) = s.threads.get(ix(t)).and_then(|t| t.node.copy(number, g)) {
                    views.push(((id, g), c));
                }
            }
        }
        views
    }

    // ---- the world's disk ----

    /// What a step handed the disk (spec/SHELL.md 5.1): its rows written
    /// into the life's segment, a flush asked, its read-backs answered from
    /// the rows written, and its restores waiting for the mark; each answer
    /// into its thread's queue after the step.
    fn disk_out(&mut self, server: u32, thread: u32, o: &mut NodeOut, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let first = self.servers[k].first;
        let track = &mut self.servers[k].lives.last_mut().expect("a server up has a life")[ix(thread)];
        for row in &mut o.rows {
            // The journal gives the chain number; the thread's own rows
            // count from its first (spec/SHELL.md 2.15; under `one` the two
            // are the same).
            let own = track.first + len64(&track.chains);
            assert!(
                row.chain == own,
                "monitor: journal: server {server} thread {thread} handed its row {} where its next is {own}",
                row.chain
            );
            row.chain = self.journals[k].put_node_row(row);
            assert!(
                self.setting != Setting::One || row.chain == own,
                "full: under one a Node's own row number is its chain number"
            );
            track.chains.push(row.chain);
        }
        self.store[k].wrote(&o.rows);
        for r in o.restores.drain(..) {
            // The chain number the mark must reach: the own row's named,
            // or the last row the lives before left, for own row 0. A
            // thread that holds other resources' groups names how many
            // rows the group itself wrote, and the mark must reach the last
            // row the thread wrote (spec/SHELL.md 2.15).
            let upto = if let Setting::Shared(_) = self.setting {
                let of = Group { resource: r.resource, group: r.group.unwrap_or(u16::MAX) };
                let its = |c: &&u64| self.journals[k].node_row(**c).is_some_and(|row| row.group == of);
                let wrote = track.chains.iter().filter(its).fold(0, |n, _| n + 1);
                if r.last == wrote {
                    track.chains.last().copied().unwrap_or(first - 1)
                } else {
                    u64::MAX
                }
            } else if r.last < track.first {
                first - 1
            } else {
                track.chain(r.last).unwrap_or(u64::MAX)
            };
            assert!(upto < u64::MAX, "monitor: journal: server {server} thread {thread} asks a restore past its rows");
            self.store[k].restore(thread, upto, r);
        }
        self.wrote(server, thread, &o.rows);
        if o.flush || self.store[k].owed() {
            self.start_flush(server, out);
        }
        // `durable`'s plant: the mark as the rows are written.
        if o.flush && self.early_mark {
            self.post(server, thread, self.store[k].last());
        }
        self.store_out(server, thread, &mut o.stores);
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
            self.servers[k].threads[ix(thread)].queue.push_back(In::Back { group: b.group, entries });
        }
        self.serve_restores(server, out);
    }

    /// A thread's own mark, for a flush that covers the rows to chain
    /// number `covers`, if it rose since the last one it was given.
    fn post(&mut self, server: u32, thread: u32, covers: u64) {
        let s = &mut self.servers[ix(server)];
        let own = s.lives.last().expect("a server up has a life")[ix(thread)].through(covers);
        let t = &mut s.threads[ix(thread)];
        if own > t.posted {
            t.posted = own;
            t.queue.push_back(In::Durable { own });
        }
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
    /// its time has come, each thread with rows it covers is given its own
    /// mark, a flush asked meanwhile starts, and the restores the mark now
    /// covers are answered.
    fn land(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let Some(covers) = self.store[k].land(self.now, &self.journals[k]) else { return };
        out.trace.u8(T_LANDED);
        out.trace.varint(u64::from(server));
        out.trace.varint(covers);
        for t in self.drawn_order(server) {
            self.post(server, t, covers);
        }
        if self.store[k].again() || self.store[k].owed() {
            self.start_flush(server, out);
        }
        self.serve_restores(server, out);
    }

    /// The restores the durable mark covers, answered as `io`'s reader
    /// answers them: every row from chain 1 to the restore's last, in kind
    /// 6's pieces, into its thread's queue. One that names its group (under
    /// `group`) is given that group's rows alone, in pieces that tile the
    /// chain numbers.
    fn serve_restores(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        for (thread, upto, r) in self.store[k].ready() {
            let mine =
                |row: &kernel::Row| r.group.is_none_or(|group| row.group == Group { resource: r.resource, group });
            let read = |j: &Journal| -> Vec<kernel::Row> {
                let rows = j.rows_to(upto).expect("full: a restore's rows are all in the journal");
                rows.into_iter().filter(mine).collect()
            };
            // The fault seed's rot: the first batch a restore applies goes
            // bad as the disk reads it.
            if self.rot.armed(server) {
                let rows = read(&self.journals[k]);
                let chain = first_applied(&rows, r.resource, |c| self.rot.unread(c));
                let _ = self.rot.restore(server, chain, &mut self.journals[k]);
                match r.group {
                    None => self.rot.read_to(server, upto),
                    Some(_) => rows.iter().for_each(|row| self.rot.read(server, row.chain)),
                }
            }
            let rows = read(&self.journals[k]);
            let ps = if r.group.is_none() { pieces(rows, PIECE) } else { spread(rows, PIECE, 1, upto) };
            out.trace.u8(T_RESTORE);
            out.trace.varint(u64::from(server));
            out.trace.varint(upto);
            out.trace.varint(len64(&ps));
            self.counters.restores += 1;
            for p in ps {
                self.servers[k].threads[ix(thread)].queue.push_back(In::Boot(p));
            }
        }
    }

    // ---- the logs, on either path ----

    /// The batch of entry `index` of a group's log on `server` as written,
    /// empty for Raft's own entry.
    fn entry_data(&self, server: u32, id: [u8; 16], group: u16, index: u64) -> Option<Vec<u8>> {
        self.held(server, id, group, index).map(|(_, b, _)| b.to_vec())
    }

    /// Entry `index` of a group's log on `server` as
    /// written: its term, its batch and its row's chain number.
    fn held(&self, server: u32, id: [u8; 16], group: u16, index: u64) -> Option<(u64, &[u8], u64)> {
        let &(term, chain) = self.store[ix(server)].written.get(&(id, group))?.entries.get(&index)?;
        Some((term, self.journals[ix(server)].batch(chain)?, chain))
    }

    /// The commit index of a group's hard state on `server`'s disk.
    fn hard_commit(&self, server: u32, id: [u8; 16], group: u16) -> Option<u64> {
        self.store[ix(server)].written.get(&(id, group)).map(|l| l.hard.2)
    }

    /// Each copy up on `server`, in the order started: its group, the last
    /// index it was given to apply, and whether it leads.
    fn copies_of(&self, server: u32) -> Vec<(([u8; 16], u16), u64, bool)> {
        self.views(server, None).into_iter().map(|(g, c)| (g, c.applied, c.leads)).collect()
    }

    /// Steps the server's Nodes through their queues and their log feeds
    /// until all are empty: while several threads have work, one of them is
    /// drawn and steps once (spec/SHELL.md 2.15).
    fn pump(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        while let Some(thread) = self.next_thread(server) {
            self.step_next(server, thread, out);
        }
        self.all_read(server);
    }

    /// The pump after something came to a server or its line was called:
    /// with several threads, in half the draws they are left behind, what
    /// waits for them to be read later, by the server's next tick at the
    /// latest (spec/SHELL.md 2.15).
    fn pump_or_not(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        if self.setting == Setting::One || self.draw(server).is_multiple_of(2) {
            self.pump(server, out);
        }
    }

    /// The next thing that waits for a thread, or its log feed's next,
    /// stepped. With several threads, what is on its returns first.
    fn step_next(&mut self, server: u32, thread: u32, out: &mut Out<'_, Msg>) {
        let t = &self.servers[ix(server)].threads[ix(thread)];
        let first = if self.setting == Setting::One { None } else { t.queue.iter().position(In::returned) };
        let feed = if first.is_some() {
            None
        } else if t.queue.is_empty() || t.past_run < self.dials.past_cap {
            self.feed(server, thread)
        } else {
            // The inputs waiting go first; count it when a feed waits too.
            if self.feed(server, thread).is_some() {
                self.counters.paced += 1;
            }
            None
        };
        let t = &mut self.servers[ix(server)].threads[ix(thread)];
        let next = match feed {
            Some(i) => {
                if let In::Past { batch, .. } = &i {
                    t.past_run += len64(batch);
                    let mut keys = wire::value::Keys::default();
                    let orders = self.id("orders");
                    if wire::batch::read(batch, &mut keys).is_ok_and(|b| b.head().resource == orders) {
                        self.counters.pasts += 1;
                    }
                }
                self.counters.feeds += 1;
                i
            }
            None => {
                let i = t.queue.remove(first.unwrap_or(0)).expect("a thread drawn has an input or a feed");
                t.past_run = 0;
                i
            }
        };
        self.step_in(server, thread, next, out);
    }

    /// The thread of a server that steps next: the one with an input or a
    /// log feed waiting, drawn when there are several; none when none has.
    fn next_thread(&mut self, server: u32) -> Option<u32> {
        let s = &self.servers[ix(server)];
        let feeds = |t: &Thr| t.node.feeds().any(|f| f.owed || f.next.is_some_and(|n| n < f.to));
        let ready = |t: &&(u32, &Thr)| !t.1.queue.is_empty() || feeds(t.1);
        let with: Vec<u32> = (0u32..).zip(&s.threads).filter(|t| ready(&t)).map(|t| t.0).collect();
        match with[..] {
            [] => None,
            [one] => Some(one),
            _ => Some(with[ix64(self.draw(server) % len64(&with))]),
        }
    }

    /// What a thread's log feed gives next, if anything (server/DESIGN.md
    /// 2.11): a `LogFrom` owed, or the next entry below a feed's end.
    fn feed(&self, server: u32, thread: u32) -> Option<In> {
        let s = &self.servers[ix(server)];
        for f in s.threads[ix(thread)].node.feeds() {
            if f.owed {
                // The world's cut of the group's log, if any.
                let (first, cut) = s
                    .numbers
                    .get(&f.resource)
                    .and_then(|id| self.cuts.get(&(*id, f.group)))
                    .map_or((1, Vec::new()), |c| (c.index + 1, c.at.clone()));
                return Some(In::LogFrom { link: f.link, sub: f.sub, first, cut });
            }
            let Some(next) = f.next.filter(|n| *n < f.to) else { continue };
            let id = *s.numbers.get(&f.resource).expect("a feed of a resource open");
            let (_, batch, chain) = self
                .held(server, id, f.group, next)
                .unwrap_or_else(|| panic!("monitor: world: the log lacks entry {next} below a feed"));
            let chain = if batch.is_empty() { 0 } else { chain };
            return Some(In::Past { link: f.link, sub: f.sub, index: next, batch: batch.to_vec(), chain });
        }
        None
    }

    /// One queued input as its thread's Node's.
    fn step_in(&mut self, server: u32, thread: u32, i: In, out: &mut Out<'_, Msg>) {
        let (input, room) = match &i {
            In::LinkUp { link, hello } => {
                self.kept_hello(server, hello);
                (NodeIn::LinkUp { link: *link, hello }, room_for(len64(hello)))
            }
            In::LinkDown { link } => (NodeIn::LinkDown { link: *link }, 64),
            In::Frame { link, bytes } => (NodeIn::Frame { link: *link, bytes }, room_for(len64(bytes))),
            In::Part { link, list, bytes } => {
                (NodeIn::Part { link: *link, list, bytes }, room_for(len64(bytes) + len64(list)))
            }
            In::Hand(body) => (NodeIn::Hand(threads::hand(body)), room_for(len64(body))),
            In::LogFrom { link, sub, first, cut } => {
                // A cut's positions go on the tape with it: a slot and a sequence each.
                let room = 64 + 16 * u64::try_from(cut.len()).expect("a count fits 64 bits");
                (NodeIn::Log { link: *link, sub: *sub, read: LogRead::From { first: *first, cut } }, room)
            }
            In::Past { link, sub, index, batch, chain } => {
                if *chain != 0 {
                    self.rot.read(server, *chain);
                }
                let read = LogRead::Past { index: *index, batch, chain: *chain };
                (NodeIn::Log { link: *link, sub: *sub, read }, 64 + len64(batch))
            }
            In::Durable { own } => (NodeIn::Durable { chain: *own }, 64),
            In::Store { resource, form, id } => (NodeIn::Store { resource: *resource, form: *form, id: *id }, 64),
            In::Free(p) => (p.input(), room_for(36)),
            In::Back { group, entries } => {
                let es: Vec<Entry<'_>> = entries.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
                let chains: Vec<u64> = entries.iter().map(|e| e.3).collect();
                let first = entries[0].0;
                // The chain numbers go on the tape, each at most 10 bytes.
                let room = 128 + 10 * len64(&chains);
                let input = NodeIn::Back { group: *group, first, entries: &es, chains: &chains };
                return self.node_step(server, thread, input, room, out);
            }
            In::Boot(p) => (NodeIn::Boot { first: p.first, last: p.last, end: p.end, rows: &p.rows }, 128),
        };
        self.node_step(server, thread, input, room, out);
    }

    /// The `journal` monitor, on the input Node is about to take, as it
    /// takes it (server/DESIGN.md 2.1 and 5.2): each journal pointer of a
    /// `Past`, its group read from Node's own feed of that reader.
    fn told(&mut self, server: u32, thread: u32, input: &NodeIn<'_>) {
        if let NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain } } = input {
            let s = &self.servers[ix(server)];
            let feed = s.threads[ix(thread)].node.feeds().find(|f| f.link == *link && f.sub == *sub);
            let f = feed.unwrap_or_else(|| {
                panic!("monitor: journal: server {server}: a log read for reader {sub} on link {link}, which Node feeds no log")
            });
            let id = *s.numbers.get(&f.resource).expect("a feed of a resource open");
            let group = f.group;
            self.pointer(server, "a log read", (id, group, *chain), core::iter::once((*index, *batch)));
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
    /// whose link has ended is dropped (spec/SHELL.md 5.1).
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
                EndAt::Server { server, link: Some(nl) } => self.end_gone(server, nl),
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

    /// The other end of a server's link `nl` is gone: its threads are told
    /// it is down, when they were told it was up.
    fn end_gone(&mut self, server: u32, nl: u32) {
        let s = &mut self.servers[ix(server)];
        s.ends.remove(&nl);
        for t in &mut s.threads {
            t.sent.remove(&nl);
        }
        if s.upped.remove(&nl) {
            self.hear(server, nl, Heard::Down);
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
                self.end_gone(server, nl);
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
                    self.servers[ix(server)].upped.insert(nl);
                    self.hear(server, nl, Heard::Up(hello));
                    if r == 0 {
                        // The dialer's own `HELLO` goes back.
                        self.say_hello(server, nl, wl, out);
                    }
                    if let Some(rest) = rest {
                        self.hear_frame(server, nl, rest, out);
                    }
                } else {
                    self.hear_frame(server, nl, bytes, out);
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

    /// One thread's `Tick` at the tick that is running.
    pub(crate) fn tick_node(&mut self, server: u32, thread: u32, out: &mut Out<'_, Msg>) {
        let ms = u64::from(out.now);
        let tick = NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: START_MS + ms };
        self.node_step(server, thread, tick, 64, out);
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
        self.say_hello(server, nl, wl, out);
    }

    /// A server's own `HELLO` on its link `nl`, from the life's seed: the
    /// first thread's Node writes it.
    fn say_hello(&mut self, server: u32, nl: u32, wl: u32, out: &mut Out<'_, Msg>) {
        let mut f = Vec::new();
        self.servers[ix(server)].threads[0].node.hello(nl, &mut f);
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
        // A thread reads its line queue before its links, so under several a
        // call finds them with whatever still waits.
        if self.setting == Setting::One {
            self.pump(server, out);
        }
        self.counters.calls += 1;
        let fresh = if let Event::Fresh { resource } = &e { Some(self.commits(server, *resource)) } else { None };
        let opened = if let Event::Open { name, .. } = &e { Some(String::from(*name)) } else { None };
        let closed = if let Event::Close { resource } = &e { Some(*resource) } else { None };
        let local = if let Event::Sub { message, .. } = &e { Some(message.to_vec()) } else { None };
        let took = matches!(e, Event::Take { .. });
        let filled = took || matches!(e, Event::Read { .. } | Event::Health { .. });
        let let_go = if took { self.rows_let_go(server) } else { 0 };
        let named = self.servers[ix(server)].hub.named();
        // The room grows to the largest asked and is never zeroed: Node
        // writes each byte it fills, and only those are copied out.
        let mut fill = core::mem::take(&mut self.room);
        let result = if self.setting == Setting::One {
            let Some(call) = line_call(&e, &mut fill) else {
                return Err(Refusal::Bytes(String::from("not a line call")));
            };
            self.node_step(server, 0, NodeIn::Line(call), room_for(len64(event)), out);
            self.servers[ix(server)].threads[0].out.line
        } else {
            let Some(call) = kind_call(e.kind()) else {
                return Err(Refusal::Bytes(String::from("not a line call")));
            };
            let size = match e {
                Event::Take { room } | Event::Health { room } | Event::Read { room, .. } => room,
                _ => 0,
            };
            self.hub_call(server, call, threads::body_of(event), grown(&mut fill, size), out)
        };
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
            // A take that took the front's kind 14 gave the wake its
            // answer: the open it names is placed (spec/HEAL.md 2.3).
            let nothing =
                buf.is_empty() && self.rows_let_go(server) == let_go && self.servers[ix(server)].hub.named() == named;
            self.monitor.took(server, nothing);
        }
        out.trace.u8(T_CALL);
        out.trace.varint(u64::from(server));
        out.trace.u64(digest(event));
        out.trace.varint(result);
        if let Some(name) = opened.filter(|_| self.setting == Setting::One) {
            if !self.servers[ix(server)].numbers.contains_key(&result) {
                self.servers[ix(server)].waiting.insert(result, name);
                self.start_copies(server);
            }
        }
        if let Some(number) = closed {
            self.servers[ix(server)].waiting.remove(&number);
            if let Some(id) = self.servers[ix(server)].numbers.remove(&number) {
                self.monitor.copies_end(server, id);
            }
        }
        self.pump_or_not(server, out);
        Ok(result)
    }

    /// The `fresh` monitor at a call 9 of `server` on resource `number`:
    /// the resource's number, and for each of its groups the highest commit
    /// index on any server's disk, which a reached point's copy must have
    /// applied (server/DESIGN.md 2.13). A resource not open is Node's to
    /// refuse: it gives no groups.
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
        let s = &self.servers[ix(server)];
        for (g, w) in (0u16..).zip(want) {
            let (group, _) = s.holder(number, g).and_then(|n| n.group(number, g)).unwrap_or_else(|| {
                panic!("monitor: fresh: server {server} reached point {point} of a resource not open")
            });
            assert!(
                group.applied() >= w,
                "monitor: fresh: server {server} reached point {point} with group {g} applied to {}, below the commit \
                 index {w} a copy held at the call",
                group.applied()
            );
            if self.setting == Setting::One {
                continue;
            }
            // A read of the rows (call 6) answers as of the group's last
            // gather, so it must give the rows of an index from `w` on.
            let from = s.hub.gathered.get(&(number, g)).copied().unwrap_or(0);
            if let Some(i) = self.missed(server, number, g, from, w) {
                panic!(
                    "monitor: fresh: server {server} reached point {point} with group {g} gathered to {from}: a read \
                     misses the change of entry {i}, committed at the call"
                );
            }
        }
    }

    /// The `fresh` monitor at a take's kind 10 item: with a thread a group,
    /// a group of the resource that holds rows was gathered, or a read of
    /// them (call 6) gives none.
    fn opened_gathered(&self, server: u32, number: u64) {
        let s = &self.servers[ix(server)];
        for g in (0..2u16).filter(|_| self.setting != Setting::One) {
            let Some((group, chunks)) = s.holder(number, g).and_then(|n| n.group(number, g)) else { continue };
            let mut rows = 0u64;
            group.rows(chunks, &mut |_, _, _| rows += 1);
            assert!(
                rows == 0 || s.hub.gathered.contains_key(&(number, g)),
                "monitor: fresh: server {server} says resource {number} is open with group {g}, of {rows} rows, never \
                 gathered"
            );
        }
    }

    /// The notices the server's windows let go at their takes, summed over
    /// the groups it holds (SURFACE 5.15).
    fn rows_let_go(&self, server: u32) -> u64 {
        let s = &self.servers[ix(server)];
        let held = s.numbers.keys().flat_map(|&n| (0..2u16).filter_map(move |g| s.holder(n, g)?.group(n, g)));
        held.map(|(g, _)| g.tally().let_go).sum()
    }

    /// The first entry of a group's log on `server` after `from`, up to
    /// `w`, that changes a row, unless a read as of the last take, at
    /// `from`, gives the rows of some index from `w` to the last applied:
    /// every row the entries up to it changed was not there at that take,
    /// and their last change of it removed the whole row (SURFACE 5.15).
    fn missed(&self, server: u32, number: u64, group: u16, from: u64, w: u64) -> Option<u64> {
        let s = &self.servers[ix(server)];
        let (g, chunks) = s.holder(number, group).and_then(|n| n.group(number, group))?;
        let (id, mut keys, mut out) = (s.numbers[&number], wire::value::Keys::default(), Vec::new());
        let (mut first, mut made) = (None, BTreeSet::new());
        for i in from + 1..=g.applied() {
            let batch = self.held(server, id, group, i).map_or(&[][..], |h| h.1);
            let read = (!batch.is_empty()).then(|| wire::batch::read(batch, &mut keys));
            for r in read.map(|b| b.expect("full: a batch of a server's log reads")).iter().flat_map(|b| b.records()) {
                let wire::record::Body::Change { change, .. } = r.body else { continue };
                let key = change.rows().bytes();
                if *first.get_or_insert(i) > w || g.read(chunks, key, &mut out).is_some() {
                    return first.filter(|&f| f <= w);
                }
                if change.ty() == wire::change::Type::Remove && change.path().left() == 0 {
                    made.remove(key);
                } else {
                    made.insert(key.to_vec());
                }
            }
            if i >= w && made.is_empty() {
                return None;
            }
        }
        first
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
                let w = self.readers.remove(&(server, e.sub));
                if let Some(w) = w.filter(|_| self.setting != Setting::One) {
                    let s = &self.servers[ix(server)];
                    let number = s.numbers.iter().filter(|n| *n.1 == w.id).map(|n| *n.0).max();
                    let copy = number.and_then(|n| s.holder(n, w.group)?.group(n, w.group));
                    self.left.insert((server, e.sub), (w, copy.map_or(0, |(g, _)| g.applied())));
                }
            }
        }
    }

    /// The `flow` monitor on a take's items of kinds 1 and 11: each batch a
    /// local reader gets is a later batch of its group's log on this
    /// server's disk, and one from 0 skips none; an end ends its watch, but
    /// for the batches its thread had applied by then (`left`).
    /// And `node-asks` on its kind 9 items, each the answer to an own ask
    /// or, to a write a run handed in. And `world` on kind 13: only last,
    /// with no body, after another item (SHAPES 10.3).
    fn taken(&mut self, server: u32, items: &[u8]) {
        let mut r = wire::num::Reader::new(items);
        let mut seen = 0u32;
        while !r.is_done() {
            let kind = r.u8().expect("monitor: flow: a take's item has its kind");
            let len = r.u32().expect("monitor: flow: a take's item has its length");
            let body = r.take(u64::from(len)).expect("monitor: flow: a take's item is whole");
            seen += 1;
            if kind == item::MORE {
                assert!(
                    len == 0 && r.is_done() && seen > 1,
                    "monitor: world: server {server}'s take holds kind 13 with {len} bytes of body, as item {seen}, \
                     {}: only last, with no body, after another item",
                    if r.is_done() { "last" } else { "not last" }
                );
                continue;
            }
            if kind == item::ANSWERS {
                // `node-asks`: the answer to an own ask.
                let mut b = wire::num::Reader::new(body);
                let link = b.u32().expect("monitor: node-asks: a kind 9 item names its local link");
                let ask = b.varint().expect("monitor: node-asks: a kind 9 item names its ask");
                let number = b.varint().expect("monitor: node-asks: a kind 9 item names its number in a run");
                let (flags, answer) = message_in(&mut b);
                let mut keys = wire::Keys::new();
                let a = wire::answer::answer(flags, answer, &mut keys);
                let code = a.expect("monitor: node-asks: a kind 9 item holds a whole ANSWER").code;
                self.monitor.took_answer(server, (link, ask, number), code);
                continue;
            }
            if kind == item::OPENED {
                let number = wire::num::Reader::new(body).varint();
                let number = number.expect("monitor: world: a kind 10 item names its resource");
                assert!(
                    self.servers[ix(server)].opened.insert(number),
                    "monitor: world: server {server} gave kind 10 of resource {number} twice"
                );
                self.opened_gathered(server, number);
                continue;
            }
            if kind == item::CALL {
                self.called(server, body);
                continue;
            }
            if kind == item::FRESH {
                self.fresh_ended(server, body);
                continue;
            }
            if kind != item::BATCHES && kind != item::ENDED {
                continue;
            }
            let start = wire::num::Reader::new(body);
            let mut b = start;
            let sub = b.varint().expect("monitor: flow: a local item names its sub");
            if kind == item::ENDED {
                self.readers.remove(&(server, sub));
                self.counters.local_ends += 1;
                continue;
            }
            self.counters.local_batches += 1;
            let open = self.readers.get(&(server, sub)).map(|w| (*w, u64::MAX));
            let (w, most) = open
                .or_else(|| self.left.get(&(server, sub)).copied())
                .unwrap_or_else(|| panic!("monitor: flow: server {server} gave a batch to reader {sub}, not open"));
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
                    e.is_empty() || !w.from_zero || system_only(&e),
                    "monitor: flow: reader {sub} on server {server} skipped the batch at index {at}"
                );
                at += 1;
            }
            assert!(
                at <= most,
                "monitor: flow: server {server} gave the batch at index {at} to reader {sub}, ended with {most} applied"
            );
            if let Some(w) = self.readers.get_mut(&(server, sub)) {
                w.last = at;
            } else if let Some((w, _)) = self.left.get_mut(&(server, sub)) {
                w.last = at;
            }
        }
    }

    /// The `world` monitor on a take's kind 2 item: a call comes up only
    /// once its resource's kind 10 has (spec/SHELL.md 2.15).
    fn called(&mut self, server: u32, item: &[u8]) {
        let mut b = wire::num::Reader::new(item);
        let link = b.u32().expect("monitor: world: a kind 2 item names its link");
        let (flags, body) = message_in(&mut b);
        let mut keys = wire::Keys::new();
        let a = wire::ask::ask(flags, body, &mut keys).expect("monitor: world: a kind 2 item holds a whole ASK");
        let id = a.check.map_or(a.resource, |c| self.id(c.name));
        let s = &self.servers[ix(server)];
        let number = s.numbers.iter().find(|n| *n.1 == id).map(|n| *n.0);
        assert!(
            number.is_some_and(|n| s.opened.contains(&n)),
            "monitor: world: server {server} gave call {} of link {link} on a resource with no kind 10 before it",
            a.ask
        );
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

    /// Under `one`, each open call 8 numbered whose id Node now holds:
    /// Node starts its own copies of its groups, from the journal when it
    /// holds rows, on thread 0. Under `group` the open placed them
    /// ([`FullWorld::place`]).
    pub(crate) fn start_copies(&mut self, server: u32) {
        let s = &mut self.servers[ix(server)];
        let Some(t) = s.threads.first().filter(|_| !s.waiting.is_empty()) else { return };
        let held: Vec<(u64, [u8; 16])> = s.waiting.keys().filter_map(|&n| Some((n, t.node.id(n)?))).collect();
        for (number, id) in held {
            let name = self.servers[ix(server)].waiting.remove(&number).expect("a waiting open");
            self.opened(server, &name, id);
            self.settle_in(server, number, id, [0, 0]);
            self.servers[ix(server)].numbers.insert(number, id);
        }
    }

    /// Resource `number`'s groups run on `threads`, from this open on.
    pub(crate) fn settle_in(&mut self, server: u32, number: u64, id: [u8; 16], threads: [u32; 2]) {
        let s = &mut self.servers[ix(server)];
        s.places.insert(number, threads);
        let life = s.lives.last_mut().expect("a server up has a life");
        for (group, t) in (0u16..).zip(threads) {
            let g = Group { resource: id, group };
            if !life[ix(t)].groups.contains(&g) {
                life[ix(t)].groups.push(g);
            }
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
        if self.client_rendezvous(client, link, address) {
            return;
        }
        let server = self.machines.at(address);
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
        if self.client_rendezvous_frame(client, link, bytes) {
            return;
        }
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
        if self.client_rendezvous_close(client, link) {
            return;
        }
        let Some(wl) = self.clients[ix(client - self.cfg.servers)].links.remove(&link) else { return };
        self.send_item(wl, client, Item::Fin, out);
        if let Some(l) = self.links.get_mut(&wl) {
            l.gone[0] = true;
        }
    }

    // ---- the end of a seed ----

    /// Every copy of each group on a server up applied the same last index, and no server's main thread is owed a
    /// turn: a life the heal starts wakes its main thread, and a lone copy is always at one index, so without that
    /// the heal could end before the turn that takes the life's kind 10 items (server/DESIGN.md 2.1, "No turn owed
    /// at the end"). Each group also has a copy that leads and has applied every entry its log holds (spec/SHELL.md
    /// 5.1): a copy that restarts knows only the commit its hard state flushed, and an entry committed past it
    /// applies once a leader commits one of its own term after it, so without that a lone copy could end the seed
    /// below a write told `done`.
    #[must_use]
    pub fn unsettled(&self) -> Option<String> {
        let mut last: BTreeMap<([u8; 16], u16), (u32, u64)> = BTreeMap::new();
        let mut opened = None;
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let s = &self.servers[ix(k)];
            if !s.up {
                return Some(format!("server {k} is down"));
            }
            if s.threads.iter().any(|t| !t.queue.is_empty()) {
                return Some(format!("server {k} has inputs waiting"));
            }
            // A local reader's feed below the ring is pumped as the queues
            // are, and under several threads a pump may wait for the tick.
            if s.threads.iter().any(|t| t.node.feeds().any(|f| f.owed || f.next.is_some_and(|n| n < f.to))) {
                return Some(format!("server {k} has a reader's log feed waiting"));
            }
            if s.hub.busy() {
                return Some(format!("server {k} has a hand-off on its way"));
            }
            if s.woke {
                return Some(format!("server {k}'s main thread is owed a turn"));
            }
            if self.store[ix(k)].busy() {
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
        let mut led = BTreeSet::new();
        for k in 0..self.cfg.servers {
            for (group, v) in self.views(k, None).into_iter().filter(|c| c.1.leads) {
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
        self.directory_unsettled()
    }

    /// Each server's copies in words, for a seed that does not settle.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut t = String::new();
        for (k, s) in self.servers.iter().enumerate() {
            t.push_str(&format!("server {k} life {} up {}:\n", s.life, s.up));
            if s.up {
                for (&number, id) in &s.numbers {
                    for g in 0..2u16 {
                        let copy = s.holder(number, g).and_then(|n| n.copy(number, g));
                        t.push_str(&format!("  {:02x?} group {g} {copy:?}\n", &id[..2]));
                    }
                }
                let d = &self.store[k];
                t.push_str(&format!("  disk last {} durable {} busy {}\n", d.last(), d.durable(), d.busy()));
            }
            let queues: Vec<_> = s.threads.iter().map(|t| t.queue.len()).collect();
            t.push_str(&format!("  ends {:?} upped {:?} queues {queues:?}{}\n", s.ends, s.upped, s.hub.describe()));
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
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let s = &self.servers[ix(k)];
            assert!(s.up, "monitor: finish: a server is down");
            for (number, id) in &s.numbers {
                for group in 0..2u16 {
                    let held = s.holder(*number, group).and_then(|n| n.group(*number, group));
                    let (g, chunks) = held.expect("an open resource has two groups");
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
            let held = s.holder(number, w.group).and_then(|n| n.group(number, w.group));
            let applied = held.expect("an open resource has two groups").0.applied();
            let has = |i: u64| self.entry_data(k, w.id, w.group, i).is_some_and(|e| !e.is_empty());
            let last = (1..=applied).rev().find(|&i| has(i)).unwrap_or(0);
            assert!(
                w.last == last,
                "monitor: flow: reader {sub} on server {k} got up to index {} of {last} at the end",
                w.last
            );
        }
        for (name, key, version) in acked {
            let id = self.id(name);
            let held = rows.iter().filter(|((r, _), _)| *r == id).find_map(|(_, m)| m.get(key));
            let got = held.map(|h| h.0);
            assert!(
                got.is_some_and(|v| v >= *version),
                "monitor: finish: a write told `done` at {version:?} reads {got:?} in {name}"
            );
        }
        self.directory_check();
    }

    /// `flow`, at `finish` with readers on: a server that made its local
    /// readers of resource `name` in this life still holds one of each
    /// group.
    ///
    /// # Panics
    /// `monitor: flow: ...` when it holds none of a group.
    pub fn holds_readers(&self, server: u32, name: &str) {
        let id = self.id(name);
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

    /// The committed log of group `group` of resource `name`, as the first
    /// machine not killed applied it (spec/HEAL.md 5.1), for the client's
    /// monitors at a seed's end (client DESIGN 5.1): each batch entry's
    /// bytes from index 1 to that copy's applied index, each led by its
    /// length (SHAPES 5.3 field 1), into `out`, cleared first.
    ///
    /// # Errors
    /// What is missing, in words: that server down, the resource not open
    /// there, or an entry at or below the applied index its disk lacks.
    pub fn log(&self, name: &str, group: u16, out: &mut Vec<u8>) -> Result<(), String> {
        out.clear();
        let id = self.id(name);
        let k = (0..self.cfg.servers).find(|&k| !self.machines.is_gone(k)).unwrap_or(0);
        let s = &self.servers[ix(k)];
        if !s.up {
            return Err(format!("server {k} is down"));
        }
        let number = s.numbers.iter().find(|(_, r)| **r == id).map(|(n, _)| *n);
        let number = number.ok_or_else(|| format!("{name} is not open on server {k}"))?;
        let held = s.holder(number, group).and_then(|n| n.group(number, group));
        let (g, _) = held.ok_or_else(|| format!("{name} has no group {group} on server {k}"))?;
        let applied = g.applied();
        if self.hard_commit(k, id, group).is_none() {
            return Err(format!("group {group} of {name} has no disk on server {k}"));
        }
        for index in 1..=applied {
            let e = self
                .entry_data(k, id, group, index)
                .ok_or_else(|| format!("group {group} of {name}: server {k}'s disk lacks index {index}"))?;
            out.extend_from_slice(&e);
        }
        Ok(())
    }

    /// Cuts the log of each group of resource `name` as a reader below the
    /// ring sees it: at the lowest applied index over the copies that are
    /// up, with each slot's last sequence among the records up to it. Every
    /// `LogFrom` the world gives a feed of the group from then on names the
    /// index after it and those positions; Raft's log and the disks keep
    /// their entries. A group's cut never moves down. Gives each group's
    /// cut: its number, its cut index and its positions.
    ///
    /// # Errors
    /// What is missing, in words: no copy of the resource up, or an entry
    /// at or below the cut its disk lacks or that does not read.
    pub fn cut_log(&mut self, name: &str) -> Result<Vec<LogCut>, String> {
        let id = self.id(name);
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
    /// has them: each batch's bytes into `out`, cleared first. Gives that
    /// commit index; entries past it are not given.
    ///
    /// # Errors
    /// What is missing, in words: no disk of the group, or an entry at or
    /// below the commit index its disk lacks.
    pub fn committed(&self, name: &str, group: u16, from: u64, out: &mut Vec<u8>) -> Result<u64, String> {
        out.clear();
        let id = self.id(name);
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
    /// record on its disk past its commit index.
    fn marked_tail(&self, server: u32) -> bool {
        let id = self.id("totals");
        let mut keys = wire::value::Keys::default();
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
        false
    }

    /// The open asks the monitors still hold, for the end of a seed.
    #[must_use]
    pub fn open_asks(&self) -> Vec<(u32, u32, u64)> {
        (0..self.cfg.servers).flat_map(|s| self.monitor.open_asks(s).into_iter().map(move |(l, n)| (s, l, n))).collect()
    }
}

/// Whether a batch holds system records alone, which `flow` never sees
/// (spec/HEAL.md 2.3, "Wired in Node and `io`").
fn system_only(batch: &[u8]) -> bool {
    use wire::record::{Body, KIND_SYSTEM};
    let mut keys = wire::value::Keys::default();
    wire::batch::read(batch, &mut keys)
        .is_ok_and(|b| b.records().all(|r| matches!(r.body, Body::Skipped { kind: KIND_SYSTEM })))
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
/// start and a replay both make Node with it (spec/RECORDER.md 2.7).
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

/// The line call a tape event records, a buffer it fills lent from `room`;
/// none for an event that is no line call.
pub(crate) fn line_call<'a>(e: &Event<'a>, room: &'a mut Vec<u8>) -> Option<LineCall<'a>> {
    Some(match *e {
        Event::HandIn(b) => LineCall::HandIn(b),
        Event::Take { room: size } => LineCall::Take(grown(room, size)),
        Event::Sub { link, message } => LineCall::Sub { link, message },
        Event::Health { room: size } => LineCall::Health(grown(room, size)),
        Event::Drain { room: size } => LineCall::Drain { room: size },
        Event::Read { resource, room: size, form, operands } => {
            LineCall::Read { resource, form, operands, buf: grown(room, size) }
        }
        Event::Listen { resource, on, fields } => LineCall::Listen { resource, on, fields },
        Event::Open { name, options } => LineCall::Open { name, options },
        Event::Close { resource } => LineCall::Close { resource },
        Event::Fresh { resource } => LineCall::Fresh { resource },
        _ => return None,
    })
}

/// The first `n` bytes of a buffer that only grows: its old bytes stay, for
/// Node writes each byte it fills.
fn grown(buf: &mut Vec<u8>, n: u64) -> &mut [u8] {
    if len64(buf) < n {
        buf.resize(ix64(n), 0);
    }
    &mut buf[..ix64(n)]
}

/// The room a record of an input of `len` bytes needs, with its digest.
pub(crate) fn room_for(len: u64) -> u64 {
    len + 128
}

/// Node's own Raft, as the world makes each life's: a Raft tick of 1 ms, the world's tick, the configuration's
/// `ping.ms` if it sets one, the shell's other first values, its first chain number one past the last row a flush
/// covered, and its copies restored at their open when the journal holds rows (spec/SHELL.md 5.1). Under `group` a
/// thread's own rows count from 1 each life, `first_chain` telling only whether the journal held rows
/// (spec/SHELL.md 2.15). A replay makes each life's so.
#[must_use]
pub fn raft_dials(first_chain: u64, setting: Setting, ping_ms: Option<u64>) -> kernel::Dials {
    let own = if setting == Setting::One { first_chain } else { 1 };
    let (held, d) = (first_chain > 1, kernel::Dials::default());
    kernel::Dials { tick_ms: 1, first_chain: own, held, ping_ms: ping_ms.unwrap_or(d.ping_ms), ..d }
}

/// An input's tape kind (SHAPES 10.4), for the trace.
fn kind_of(i: &NodeIn<'_>) -> u8 {
    match i {
        NodeIn::Frame { .. } => 1,
        NodeIn::Tick { .. } => 3,
        NodeIn::LinkUp { .. } => 9,
        NodeIn::LinkDown { .. } => 10,
        NodeIn::Durable { .. } => 4,
        NodeIn::Store { .. } => 5,
        NodeIn::Free { .. } => 26,
        NodeIn::Boot { .. } => 6,
        NodeIn::Back { .. } | NodeIn::Log { .. } => 21,
        NodeIn::Sent { .. } => 20,
        NodeIn::Line(c) => match c {
            LineCall::HandIn(_) => 8,
            LineCall::Take(_) => 11,
            LineCall::Listen { .. } => 12,
            LineCall::Read { .. } => 13,
            LineCall::Open { .. } | LineCall::Close { .. } => 14,
            LineCall::Drain { .. } => 15,
            LineCall::Health(_) => 16,
            LineCall::Sub { .. } => 19,
            LineCall::Fresh { .. } => 22,
        },
        NodeIn::Hand(_) => 23,
        NodeIn::Called { .. } => 24,
        NodeIn::Part { .. } => 25,
    }
}

/// A group's rows: each key, its version and its bytes.
type Rows = BTreeMap<Vec<u8>, (wire::Version, Vec<u8>)>;

fn trace_client_in(out: &mut Out<'_, Msg>, client: u32, kind: u8, link: u32) {
    out.trace.u8(T_CLIENT_IN);
    out.trace.varint(u64::from(client));
    out.trace.u8(kind);
    out.trace.varint(u64::from(link));
}

/// The whole message an item ends with: its flags and its body.
fn message_in<'a>(b: &mut wire::num::Reader<'a>) -> (u8, &'a [u8]) {
    let whole = "monitor: world: an item ends with a whole message";
    let _verb = b.u8().expect(whole);
    let flags = b.u8().expect(whole);
    let len = b.u32().expect(whole);
    let body = b.take(u64::from(len)).expect(whole);
    assert!(b.is_done(), "{whole}");
    (flags, body)
}

/// A link's first frame taken apart, as a socket's reader would: it must
/// read whole under the cap and start with a `HELLO`. Gives the `HELLO`'s
/// body and the rest as one frame sealed again in the same version, if
/// any is left.
pub(crate) fn split_first(bytes: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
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
        self.setting = self.next_setting;
        self.servers.clear();
        self.servers.resize_with(ix(self.cfg.servers), Srv::default);
        self.journals.clear();
        self.journals.resize_with(ix(self.cfg.servers), Journal::default);
        self.store.clear();
        self.store.resize_with(ix(self.cfg.servers), Store::default);
        self.cuts.clear();
        self.links.clear();
        self.next_link = 0;
        self.clients.clear();
        self.clients.resize_with(ix(self.cfg.clients), Cli::default);
        self.monitor.reset(self.dials.past_cap, self.setting != Setting::One);
        self.readers.clear();
        self.left.clear();
        self.fresh.clear();
        self.again.clear();
        self.counters = Counters::default();
        self.rot.reset();
        self.applied.clear();
        self.trap.fill(0);
        self.machines.reset(&self.cfg, seed);
        self.objects.reset(self.cfg.servers);
        self.directory_reset();
        let first: Vec<u32> = (0..self.cfg.servers).filter(|&s| self.machines.starts_at_once(s)).collect();
        for s in first {
            self.new_life(s, 0);
        }
    }

    fn changes(&self) -> Vec<Change> {
        self.machines.changes.clone()
    }

    fn kill_of(&self, server: u32) -> u32 {
        self.directory_kill(server)
    }

    fn gone(&mut self, server: u32) {
        self.machines.kill(server);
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
        // A flush whose time has come lands before the `Tick`, and before
        // the `Sent`s, so the frames its answers send are counted
        // (spec/SHELL.md 5.1). With several threads it is told now in half
        // the draws, else at the next tick or in a take before it.
        self.land_hands(server, out);
        if self.setting == Setting::One || self.draw(server).is_multiple_of(2) {
            self.land(server, out);
        }
        self.post_free(server);
        self.directory_tick(server, now, out);
        self.pump(server, out);
        // Each thread its `Sent`s and its `Tick`, the threads in an order
        // drawn (spec/SHELL.md 2.15).
        for thread in self.drawn_order(server) {
            self.monitor.sents(server, thread);
            let t = &mut self.servers[ix(server)].threads[ix(thread)];
            let sent: Vec<(u32, u64)> = t.sent.iter().filter(|(_, n)| **n > 0).map(|(l, n)| (*l, *n)).collect();
            t.sent.clear();
            for (link, count) in sent {
                self.node_step(server, thread, NodeIn::Sent { link, count }, 64, out);
                self.pump(server, out);
            }
            self.tick_node(server, thread, out);
            self.pump(server, out);
        }
        // `leader`: with the queues empty, each copy's Node was last told
        // what its Raft knows.
        for (g, c) in self.views(server, None) {
            self.monitor.told(server, g, c.told, (c.term, c.leader));
        }
        self.dial_members(server, out);
    }

    fn deliver(&mut self, _from: u32, to: u32, msg: Msg, out: &mut Out<'_, Msg>) {
        self.now = out.now;
        match msg {
            Msg::Dial { link } => {
                if to < self.cfg.servers {
                    self.arrive(link, to, 0, Item::Dial, out);
                    self.pump(to, out);
                }
            }
            Msg::Frame { link, seq, bytes } => {
                self.arrive(link, to, seq, Item::Frame(bytes), out);
                if to < self.cfg.servers {
                    self.pump_or_not(to, out);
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

    fn crash(&mut self, server: u32) {
        self.counters.crashes += 1;
        // What it had to send again is lost with it.
        self.again.retain(|(from, _, _)| *from != server);
        self.directory_crash(server);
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
        // The flush under way and what no flush covered are lost.
        let d = &mut self.store[ix(server)];
        self.counters.rows_lost += d.last() - d.durable();
        d.crash();
        // `durable`: what a copy applied outlives the crash.
        for (&(key, index), &term) in &self.applied {
            self.durable(key, index, term);
        }
        let s = &mut self.servers[ix(server)];
        for t in s.threads.drain(..) {
            let c = t.node.flow().counts();
            self.counters.flow_peak = self.counters.flow_peak.max(c.peak);
            self.counters.flow_waited = self.counters.flow_waited.saturating_add(c.waited);
        }
        s.up = false;
        s.numbers.clear();
        s.waiting.clear();
        s.places.clear();
        s.opened.clear();
        s.ends.clear();
        s.upped.clear();
        s.woke = false;
        s.next_link = 0;
        s.hub = Hub::default();
        // Each thread's trap row names the last life's tape, whole, with
        // an empty room: no step is under way while the server is down.
        for (thread, t) in (0u32..).zip(s.lives.last().expect("a life has its threads")) {
            let (ptr, len) = (crate::num::addr(t.tape.buf.as_ptr()), len64(&t.tape.buf));
            let at = ix(trap_row(server, thread));
            self.trap[at..at + 3].copy_from_slice(&[ptr, len, len]);
        }
        self.monitor.life_ends(server);
        self.readers.retain(|(k, _), _| *k != server);
        self.left.retain(|(k, _), _| *k != server);
    }

    fn restart(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        self.new_life(server, out.now);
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
    /// the network could not deliver (spec/SHELL.md 5.1).
    fn lost(&mut self, from: u32, to: u32, msg: Msg) {
        let (Msg::Dial { link } | Msg::Frame { link, .. } | Msg::Fin { link, .. }) = &msg;
        if self.links.get(link).is_some_and(|l| l.member) {
            self.counters.lost += 1;
            self.again.push((from, to, msg));
            return;
        }
        self.dropped(from, to, msg);
    }

    fn dropped(&mut self, _from: u32, _to: u32, msg: Msg) {
        let (Msg::Dial { link } | Msg::Frame { link, .. } | Msg::Fin { link, .. }) = msg;
        self.counters.lost += 1;
        self.break_link(link);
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
            for t in s.lives.iter().flatten() {
                trace.u64(t.tape.digest());
                trace.varint(t.tape.inputs());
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
    use crate::full_client::{finish, heal, Driver};
    use kernel::flow::Dials;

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
        let h = wire::link::Hello::client(PROJECT, 1, [5; 16]);
        wire::link::put_hello(&mut f, &h).expect("a HELLO writes");
        let ping = wire::link::Ping::at(START_MS);
        wire::link::put_ping(&mut f, ping).expect("a PING writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        e.act(|w, out| w.client_send(c, 500, &f, out));
        d.run_to_end(&mut e);
        let mut keys = wire::Keys::new();
        let mut r = wire::num::Reader::new(e.world().tape(0, 1, 0));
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
        // An id no store holds: no copy is open with it.
        let id = [0x99; 16];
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
        // The batches applied on server 0: the feed reads up to its
        // copy's applied index.
        let batches = |w: &FullWorld| {
            let id = w.id("orders");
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
            .map(|p| wire::slot::slot_of(p.as_bytes(), wire::slot::SLOT_MASK))
            .find(|s| wire::slot::slot_group(*s) == 0)
            .expect("a partition in group 0");
        let (zero, id) = (wire::Version::new(0, 0).expect("version 0"), e.world().id("orders"));
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 7, &id, wire::flow::WHOLE, wire::flow::LOG, 0, &[(slot, zero)], None)
            .expect("a SUB writes");
        let before = e.world().counters;
        e.act(|w, out| {
            w.node_step(0, 0, NodeIn::Line(LineCall::Sub { link: 0, message: &m }), 256, out);
            w.watch(0, &m);
            for _ in 0..3 {
                w.servers[0].threads[0].queue.push_back(In::LinkDown { link: 1 << 20 });
            }
            w.pump(0, out);
        });
        let c = e.world().counters;
        assert!(c.feeds - before.feeds >= 4 && c.paced - before.paced >= 2, "{before:?} {c:?}");
    }

    /// Each life's tape reads whole, its header naming the life and the
    /// server, and the trap table names the last life's tape, whole, with an
    /// empty room, since no step is under way (before, the row kept the
    /// last step's room, so a trap read that step's record without its
    /// digest). Every server crashes before the heal, so each has a second
    /// life whatever the seed's chaos drew.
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
                let t = w.tape(s, life, 0);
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
            let t = w.tape(s, w.life(s), 0);
            let trap = &w.trap_table()[ix(trap_row(s, 0))..ix(trap_row(s, 0) + 3)];
            assert_eq!(trap[0], crate::num::addr(t.as_ptr()));
            assert_eq!(trap[1..], [len64(t), len64(t)], "server {s}: the whole tape, with an empty room");
        }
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
        let whole = len64(w.tape(0, w.life(0), 0));
        assert_eq!(w.trap_table()[1..3], [whole, whole], "the last step done, before the crash: an empty room");
        assert!(e.crash_now(0, now));
        let w = e.world();
        let t = w.tape(0, w.life(0), 0);
        let whole = len64(t);
        assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), whole, whole], "at the crash");
        assert!(e.restart_now(0));
        let w = e.world();
        let t = w.tape(0, w.life(0), 0);
        let header = len64(t);
        assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), header, header]);
    }

    /// A cut sits at or below every copy up, its positions are the last
    /// sequences of the committed entries up to it, a second cut never
    /// moves it down, and the committed read gives the entries the cut
    /// covers.
    #[test]
    fn a_cut_sits_below_every_copy_up_and_never_moves_down() {
        let cfg = FullConfig::BASE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.begin(3, cfg.chaos);
        d.reset(3);
        d.run_to_end(&mut e);
        heal(&mut e, &mut d);
        let id = e.world().id("orders");
        let cuts = e.world_mut().cut_log("orders").expect("a cut of orders");
        assert_eq!(cuts.iter().map(|c| c.group).collect::<Vec<_>>(), [0, 1], "a cut of each group");
        for c in &cuts {
            assert!(c.index > 0, "group {}: the seed committed entries", c.group);
            for k in 0..cfg.servers {
                for (_, applied, _) in e.world().copies_of(k).into_iter().filter(|x| x.0 == (id, c.group)) {
                    assert!(applied >= c.index, "group {}: a copy up below the cut", c.group);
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
