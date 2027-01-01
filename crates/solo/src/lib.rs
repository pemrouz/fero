//! One server alone, in memory (spec/WORLD.md 5): the Node a test world of
//! an app's runs, with a journal and links of its own and the caller's
//! clock.
//!
//! What a kernel thread and its disk do for a live server, [`Solo`] does at
//! once and in one place: a row Node hands out is durable, an id asked of
//! the store is there, a reopen and a log reader are fed from the rows it
//! keeps. So nothing here takes time, and [`Solo::run`] goes from one due
//! time to the next.
//!
//! What it is given is the test's own: a line call or a frame that does not
//! read is the world's fault, and panics.

#![no_std]

extern crate alloc;

mod journal;
mod log;
pub mod shuffle;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use kernel::flow;
use kernel::opens::{StoreAsk, CREATE, FREE, LEAVE, LOOK, MARK};
use kernel::{Dials, Known, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape, Threads};
use wire::answer::Member;
use wire::frame;
use wire::num::{ix64, len64, put_varint, Reader};
use wire::tape::{Event, Group};

use journal::Journal;
use log::Piece;
use shuffle::Shuffle;

/// The one server's member id, and its disk's.
const ID: [u8; 16] = [1; 16];
/// A copy's Raft tick, in milliseconds. A lone copy has nobody to wait for,
/// so its ticks are short: it is quiet again soon after each write, and a
/// quiet copy's time is passed over ([`Solo::run`]).
const TICK_MS: u64 = 1;
/// The most between two pings: a copy goes quiet only while an election
/// takes two at least (spec/HEAL.md 2.9).
const PING_MS: u64 = 5;
/// The election's span, and a fresh point's, as the live shell sets them
/// from a tick.
const ELECTION_MS: u64 = 10 * TICK_MS;
/// A session's lease: a day. Its client is in the test's own process, so
/// none goes without a word, and one renewed as often as a live one is, every
/// 3 s, would be all a month of world time does. The client's half is
/// server/test-world/world.ts's `LEASE_MS`.
const SESSION_MS: u64 = 86_400_000;

/// What waits for Node.
#[derive(Debug)]
enum In {
    Durable { chain: u64 },
    Store { resource: u64, form: u8, id: [u8; 16] },
    Back { group: Group, first: u64, last: u64 },
    Restore { group: Group, last: u64 },
}

/// One server alone.
#[derive(Debug)]
pub struct Solo {
    node: Node,
    project: String,
    out: NodeOut,
    tape: Tape,
    /// World time, in milliseconds since 1970: both of Node's clocks.
    now: u64,
    waits: VecDeque<In>,
    journal: Journal,
    /// The store: each name's id, created once.
    ids: BTreeMap<String, [u8; 16]>,
    /// What each log reader is being fed, by its link and its number.
    pieces: BTreeMap<(u32, u64), Piece>,
    /// The links whose `HELLO` came.
    up: BTreeSet<u32>,
    /// What the links are owed, in order: a frame, or nothing at all where
    /// Node closed the link.
    owed: VecDeque<(u32, Vec<u8>)>,
    /// What is held back on its way to a client.
    shuffle: Shuffle,
    /// Whether the main thread is owed a turn.
    wake: bool,
    /// The room a call fills: it only grows.
    room: Vec<u8>,
}

impl Solo {
    /// A server of project `project` with nothing in it, at world time
    /// `now`, its life's bytes `seed`.
    #[must_use]
    pub fn new(project: &str, seed: [u8; 16], now: u64) -> Solo {
        let (journal, ids) = (Journal::default(), BTreeMap::new());
        let mut solo = Solo {
            node: node(project, seed, &journal, &ids),
            project: String::from(project),
            out: NodeOut::default(),
            tape: Tape::off(),
            now,
            waits: VecDeque::new(),
            journal,
            ids,
            pieces: BTreeMap::new(),
            up: BTreeSet::new(),
            owed: VecDeque::new(),
            shuffle: Shuffle::default(),
            wake: false,
            room: Vec::new(),
        };
        solo.tick(now);
        solo
    }

    /// The server ended, and one starts again over the same journal at world
    /// time `now`, its life's bytes `seed`. Its links went with the first.
    pub fn again(&mut self, seed: [u8; 16], now: u64) {
        self.node = node(&self.project, seed, &self.journal, &self.ids);
        self.pieces.clear();
        self.up.clear();
        self.owed.clear();
        self.shuffle.clear();
        self.wake = false;
        self.tick(now);
    }

    /// Holds changes back from now on, each group's on each link apart from
    /// the others', by draws from `seed`: [`Solo::loosen`] lets them go.
    pub fn shuffle(&mut self, seed: u64) {
        self.shuffle.on(seed);
    }

    /// World time.
    #[must_use]
    pub const fn now(&self) -> u64 {
        self.now
    }

    /// The journal.
    #[must_use]
    pub const fn journal(&self) -> &Journal {
        &self.journal
    }

    /// Moves world time to `until`, or to the first time before it at which
    /// the main thread or a link is owed something, and gives the time it
    /// reached. Time already past is time reached.
    pub fn run(&mut self, until: u64) -> u64 {
        while self.now < until && !self.wake && self.owed.is_empty() {
            // Node says when it next needs a tick; one that says nothing has
            // a copy at work, and takes each millisecond's.
            let due = self.node.idle_until().unwrap_or(self.now + 1);
            self.tick(due.clamp(self.now + 1, until));
        }
        self.now
    }

    /// Moves world time to `at` in one step, however much was due between.
    pub fn tick(&mut self, at: u64) {
        self.now = at;
        self.step(NodeIn::Tick { steady_ns: at * 1_000_000, wall_ms: at });
        self.settle();
    }

    /// Whether the main thread is owed a turn: said once.
    pub fn woke(&mut self) -> bool {
        core::mem::take(&mut self.wake)
    }

    /// One line call, by its tape kind and its input (SHAPES 10.1, 10.4).
    /// Gives its result, and what it filled of the buffer it names.
    ///
    /// # Panics
    /// An input that is no line call's.
    pub fn line(&mut self, kind: u8, body: &[u8]) -> (u64, &[u8]) {
        let mut event = Vec::with_capacity(body.len() + 11);
        event.push(kind);
        put_varint(&mut event, len64(body));
        event.extend_from_slice(body);
        let mut r = Reader::new(&event);
        let e = r.tape_event().expect("solo: a line call reads");
        assert!(r.is_done(), "solo: bytes after a line call");
        let mut room = core::mem::take(&mut self.room);
        let size = e.room().unwrap_or(0);
        if len64(&room) < size {
            // Made zeroed whole, not filled byte by byte: it is a take's 1 MiB.
            room = vec![0; ix64(size)];
        }
        let call = call_of(&e, &mut room[..ix64(size)]).expect("solo: an event that is no line call");
        self.step(NodeIn::Line(call));
        let result = self.out.line;
        self.settle();
        self.room = room;
        (result, &self.room[..if size > 0 { ix64(result) } else { 0 }])
    }

    /// A link to this server, dialed as `link`, from 1: 0 is the main
    /// thread's own. Node's `HELLO` goes out on it first.
    pub fn dial(&mut self, link: u32) {
        let mut hello = Vec::new();
        self.node.hello(link, &mut hello);
        self.owed.push_back((link, hello));
    }

    /// A whole frame came on `link`. A link's first holds its `HELLO`, and
    /// what follows it there is taken as a frame of its own.
    ///
    /// # Panics
    /// A first frame with no `HELLO`.
    pub fn frame(&mut self, link: u32, bytes: &[u8]) {
        self.shuffle.asked(link, bytes);
        if self.up.insert(link) {
            let f = frame::read(bytes, frame::CAP).expect("solo: a frame reads");
            let mut rest = Vec::new();
            let hello = f.split_first(&mut rest).expect("solo: a frame holds a message");
            assert!(hello.verb == frame::HELLO, "solo: a link's first frame opens with its HELLO");
            self.step(NodeIn::LinkUp { link, hello: hello.body });
            if !rest.is_empty() {
                self.step(NodeIn::Frame { link, bytes: &rest });
            }
        } else {
            self.step(NodeIn::Frame { link, bytes });
        }
        self.settle();
    }

    /// The other end closed `link`.
    pub fn hang_up(&mut self, link: u32) {
        self.owed.retain(|(l, _)| *l != link);
        self.shuffle.gone(link);
        if self.up.remove(&link) {
            self.step(NodeIn::LinkDown { link });
            self.settle();
        }
    }

    /// What a link is owed next, which it has taken whole: a frame, or no
    /// byte at all where this server closed it.
    pub fn hand(&mut self) -> Option<(u32, Vec<u8>)> {
        while let Some((link, bytes)) = self.owed.pop_front() {
            if bytes.is_empty() {
                self.hang_up(link);
                return Some((link, bytes));
            }
            if self.up.contains(&link) {
                self.step(NodeIn::Sent { link, count: len64(&bytes) });
                self.settle();
            }
            let on = self.shuffle.part(link, bytes);
            if !on.is_empty() {
                return Some((link, on));
            }
        }
        None
    }

    /// What a link is given of what was held back, when nothing else is left
    /// to happen: a frame, or none where nothing is held.
    pub fn loosen(&mut self) -> Option<(u32, Vec<u8>)> {
        self.shuffle.loosen()
    }

    /// One Node step, and what it handed out.
    fn step(&mut self, input: NodeIn<'_>) {
        self.out.clear();
        self.node.step(input, &mut self.tape, &mut self.out);
        let o = &mut self.out;
        self.wake |= o.wake;
        self.owed.extend(o.frames.drain(..));
        self.owed.extend(o.closed.drain(..).map(|(link, _)| (link, Vec::new())));
        let wrote = self.journal.write(o.rows.drain(..));
        // No other server takes this one's folder: a fresh read's look at it
        // passes at once, told by the last mark again (spec/DISK.md 2.5).
        let looked = (!o.looks.is_empty()).then(|| len64(self.journal.rows()));
        self.waits.extend(wrote.into_iter().chain(looked).map(|chain| In::Durable { chain }));
        for a in o.stores.drain(..) {
            if let Some((form, id)) = self.ids.kept(&a) {
                self.waits.push_back(In::Store { resource: a.resource, form, id });
            }
        }
        for b in o.backs.drain(..) {
            self.waits.push_back(In::Back { group: b.group, first: b.first, last: b.last });
        }
        for r in o.restores.drain(..) {
            self.waits.push_back(In::Restore { group: r.named(), last: r.last });
        }
    }

    /// Steps Node through all that waits for it, its log readers' entries
    /// among it, until nothing does.
    fn settle(&mut self) {
        loop {
            match self.waits.pop_front() {
                Some(In::Durable { chain }) => self.step(NodeIn::Durable { chain }),
                Some(In::Store { resource, form, id }) => self.step(NodeIn::Store { resource, form, id }),
                Some(In::Back { group, first, last }) => self.back(group, first, last),
                Some(In::Restore { group, last }) => self.restore(group, last),
                None if self.feed() => {}
                None => return,
            }
        }
    }

    /// A read-back's answer: a group's entries from `first` to `last`.
    fn back(&mut self, group: Group, first: u64, last: u64) {
        let rows = self.journal.entries(group, first, last);
        if !rows.is_empty() {
            self.step(NodeIn::Back { group, rows: &rows });
        }
    }

    /// A reopen's rows, in pieces: every one to chain number `last`.
    fn restore(&mut self, group: Group, last: u64) {
        for (first, last, end, rows) in self.journal.pieces(last) {
            self.step(NodeIn::Boot { group, first, last, end, rows: &rows });
        }
    }
}

/// A life of the server, over what the journal and the store hold.
fn node(project: &str, seed: [u8; 16], journal: &Journal, ids: &BTreeMap<String, [u8; 16]>) -> Node {
    let known: Vec<Known<'_>> = ids.iter().map(|(name, id)| Known::kept(name, *id)).collect();
    let rows = len64(journal.rows());
    let mut node = Node::new(&NodeOpts {
        project,
        member: ID,
        disk: ID,
        seed,
        index_key: kernel::index::Key::FIXED,
        members: &[Member { peer: 1, id: ID, address: "world:1" }],
        disks: &[Some(ID)],
        dials: flow::Dials::default(),
        fresh_ms: 2 * ELECTION_MS,
        session_ms: SESSION_MS,
        election_ms: ELECTION_MS,
        consensus: Dials {
            tick_ms: TICK_MS,
            ping_ms: PING_MS,
            first_chain: rows + 1,
            held: rows > 0,
            ..Dials::default()
        },
        threads: Threads::One,
        ids: &known,
        one_box: true,
    });
    node.whole_clock();
    node
}

/// The store, which holds the id of each table that is not dropped.
trait Store {
    /// One ask, done: the form and the id its answer names, for one that is
    /// answered. A create gives the id the name has, or the candidate if it
    /// has none.
    fn kept(&mut self, a: &StoreAsk) -> Option<(u8, [u8; 16])>;
}

impl Store for BTreeMap<String, [u8; 16]> {
    fn kept(&mut self, a: &StoreAsk) -> Option<(u8, [u8; 16])> {
        let id = match a.form {
            FREE | LEAVE => return None,
            CREATE => *self.entry(a.name.clone()).or_insert(a.id),
            MARK => {
                self.retain(|_, id| *id != a.id);
                a.id
            }
            LOOK if self.values().any(|id| *id == a.id) => [0; 16],
            _ => a.id,
        };
        Some((a.form, id))
    }
}

/// The line call an event records, the buffer it fills lent from `buf`;
/// none for an event that is no line call.
fn call_of<'a>(e: &Event<'a>, buf: &'a mut [u8]) -> Option<LineCall<'a>> {
    Some(match *e {
        Event::HandIn(b) => LineCall::HandIn(b),
        Event::Take { .. } => LineCall::Take(buf),
        Event::Sub { link, message } => LineCall::Sub { link, message },
        Event::Health { .. } => LineCall::Health(buf),
        Event::Drain { room } => LineCall::Drain { room },
        Event::Read { resource, form, operands, .. } => LineCall::Read { resource, form, operands, buf },
        Event::Listen { resource, on, fields } => LineCall::Listen { resource, on, fields },
        Event::Open { name, options } => LineCall::Open { name, options },
        Event::Close { resource } => LineCall::Close { resource },
        Event::Dropped { resource } => LineCall::Dropped { resource },
        Event::Fresh { resource } => LineCall::Fresh { resource },
        Event::Step { resource, group, asks, .. } => LineCall::Step { resource, group, asks, buf },
        _ => return None,
    })
}
