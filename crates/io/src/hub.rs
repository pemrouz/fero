//! The kernel threads under `group` (spec/SHELL.md 2.15 item 3; as built
//! at HT4, picks 4, 6 and 12): the line's hub on the calling thread, what
//! makes a group's kernel thread, and the halt they share.
//!
//! The hub keeps the kernel threads: the front, thread 0, made with the
//! server, and a thread a group, made at the first open of its resource
//! in the life, keyed by the resource's name and the group, and kept for
//! the life. A new thread is told to each link thread, whose answers
//! (each link up with its `HELLO`, each member link's last `PING` frame)
//! go first on its line queue, to the journal, the reader and the tape
//! writer; and every thread running is told its line queue.
//!
//! The line's calls run through `kernel::hub::Line`, the hub the world and
//! the line's replay run (spec/SHELL.md 2.15, as built at HT5, pick 1),
//! by a door of this file's: every call goes on the front's line queue
//! first as its record (kind 24, `input-recorder.6`'s `io` site), in the
//! main thread's order; then its parts go to the threads they are for, and
//! the hub waits for each part's answer, never in a channel, taking each
//! by its thread. Call 8 gives the resource its number, hands each of its
//! two threads form 10 then form 4, and writes the table on every copy; it
//! returns once every link thread holds it. A take with the list empty
//! gathers each woken thread (form 12) and merges their items.
//!
//! The hub forgets a link's root calls in the front's order (spec/SHELL.md
//! 2.15, "HT4's second fix round: the picks", item 6 (c)): the front tells
//! it each link down it steps, with the count of records it had stepped
//! then. A hand-in made while a root call is kept waits until the front
//! has stepped the hand-in's record; then the root calls of each link
//! whose down the front stepped before that record go, those brought up
//! before the down alone, and their ends go to the front.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::{Ask, Door, Got, Line, Part, Router, FRONT};
use kernel::Tape;
use rule::rule;
use wire::tape::{put_rising, Header};

use crate::clock;
use crate::dir::Files;
use crate::journal::Journal;
use crate::kthread::{
    self, Answer, Call, Grouped, Halt, Halting, Kit, Lined, Loop, Posted, Stats, HALT_DROP, HALT_KEEP,
};
use crate::lapses::Lapses;
use crate::links::{Ctl, Links, ToLinks, Ups};
use crate::meter::Meter;
use crate::names::Cluster;
use crate::port::{Bell, Lane, PortBack, PortIn};
use crate::reader::ReaderThread;
use crate::room::Room;
use crate::server::{kernel_thread, node_of, DIGEST_EVERY};
use crate::tape::{Made, TapeWriter};
use crate::wake::Hook;

/// Call 2's number (SHAPES 10.1), a take.
const TAKE: u8 = 2;

/// Call 8's number, an open or a close.
const OPEN: u8 = 8;

/// The threads a new kernel thread is told to, from the server.
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    /// The journal thread.
    pub journal: &'a Journal,
    /// The reader's thread.
    pub reader: &'a ReaderThread,
    /// The tape writer.
    pub writer: &'a TapeWriter,
    /// The link threads.
    pub links: &'a Links,
}

/// The halt the kernel threads share (pick 12): the server's halt, called
/// once by the first thread that halts, after every other has handed its
/// tape or the tape writer's dial ran out (`input-recorder.5`'s second
/// site; off, at once).
pub struct Halter {
    real: Mutex<Box<dyn Fn(Halt) + Send>>,
    bells: Mutex<Vec<Bell>>,
    halting: Arc<Halting>,
    wait_ns: u64,
}

impl std::fmt::Debug for Halter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Halter").field("halting", &self.halting).finish_non_exhaustive()
    }
}

impl Halter {
    /// A halter over the server's `real` halt, waiting at most `wait_ns`.
    #[must_use]
    pub fn new(real: Box<dyn Fn(Halt) + Send>, halting: Arc<Halting>, wait_ns: u64) -> Halter {
        Halter { real: Mutex::new(real), bells: Mutex::new(Vec::new()), halting, wait_ns }
    }

    /// A kernel thread started, `bell` its bell.
    pub fn add(&self, bell: Bell) {
        if let Ok(mut b) = self.bells.lock() {
            b.push(bell);
        }
    }

    /// The halt a kernel thread's kit holds.
    #[must_use]
    pub fn halt_for(self: &Arc<Self>) -> Box<dyn Fn(Halt) + Send> {
        let h = Arc::clone(self);
        Box::new(move |x| h.halt(x))
    }

    /// The first thread's halt: every other thread woken to see it, its
    /// tape handed or dropped, then the server's halt.
    fn halt(&self, x: Halt) {
        // A halt before any step (Node's making faulted) sets the state.
        let state = if matches!(x, Halt::Fault(_)) { HALT_KEEP } else { HALT_DROP };
        let _ = self.halting.state.compare_exchange(0, state, Ordering::AcqRel, Ordering::Acquire);
        let bells = self.bells.lock().map(|b| b.clone()).unwrap_or_default();
        for b in &bells {
            b.wake();
        }
        let others = (bells.len() as u64).saturating_sub(1);
        rule!("input-recorder.5", {
            let until = clock::steady_ns().saturating_add(self.wait_ns);
            while self.halting.handed.load(Ordering::Acquire) < others && clock::steady_ns() < until {
                thread::park_timeout(Duration::from_millis(1));
            }
        });
        if let Ok(real) = self.real.lock() {
            real(x);
        }
    }
}

/// Each kernel thread's stats, for the front's look before it touches the
/// lease (`dir-lease.7`'s off form, pick 16).
#[derive(Debug, Default)]
pub struct Ticks {
    seen: Mutex<Vec<(Arc<Stats>, u64)>>,
}

impl Ticks {
    /// A kernel thread started.
    pub fn add(&self, s: Arc<Stats>) {
        if let Ok(mut v) = self.seen.lock() {
            v.push((s, 0));
        }
    }

    /// Whether every kernel thread has ticked since the last true.
    pub fn all(&self) -> bool {
        let Ok(mut v) = self.seen.lock() else { return false };
        let now: Vec<u64> = v.iter().map(|(s, _)| s.ticks.load(Ordering::Acquire)).collect();
        if v.iter().zip(&now).any(|((_, was), n)| n <= was) {
            return false;
        }
        for ((_, was), n) in v.iter_mut().zip(now) {
            *was = n;
        }
        true
    }
}

/// What every group's kernel thread is made from: the front's, but for
/// its own queues.
pub struct Template {
    /// The front's node record; each thread's differs in its number and group.
    pub made: Made,
    /// The cluster.
    pub cluster: Cluster,
    /// The life's files.
    pub files: Files,
    /// The tapes' header.
    pub header: Header,
    /// RT1's switch.
    pub tape_off: bool,
    /// The loop's dials.
    pub run: Loop,
    /// The links' queues.
    pub links: ToLinks,
    /// The inboxes' size.
    pub queue: usize,
    /// The server's stop.
    pub stop: Arc<AtomicBool>,
    /// The shared halt.
    pub halter: Arc<Halter>,
    /// The main thread's wake.
    pub hook: Arc<Hook>,
    /// The process's halt state.
    pub halting: Arc<Halting>,
    /// The life's lapses (as built at HT5, pick 4).
    pub lapses: Arc<Lapses>,
    /// The front's stats.
    pub front: Arc<Stats>,
    /// Each thread's stats, for the front's lease touch.
    pub ticks: Arc<Ticks>,
    /// Whether the meter is on: each thread has its own.
    pub metered: bool,
    /// The plant of the shell's one duty.
    pub early: bool,
    /// Boot's last chain number: the reader reads to it.
    pub chain: u64,
    /// The line's answers, to the hub.
    pub answers: Sender<Answer>,
}

impl std::fmt::Debug for Template {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Template").field("made", &self.made).finish_non_exhaustive()
    }
}

impl Template {
    /// Kernel thread `k`, holding group `g` of resource `id`, started; the
    /// threads running are `peers`.
    fn make(
        &self,
        env: Env<'_>,
        k: u64,
        id: [u8; 16],
        g: u16,
        peers: Vec<(u64, Lane<Lined>)>,
        given: &AtomicU64,
    ) -> Option<Kt> {
        let bell = Bell::new();
        let (mtx, mrx) = mpsc::sync_channel(self.queue);
        let (atx, arx) = mpsc::sync_channel(self.queue);
        let (rtx, rrx) = mpsc::channel();
        let ups = Ups { members: mtx, asks: atx, returns: rtx, kernel: Some(bell.clone()) };
        // Each link thread routes to it from here, and hands what came
        // before: it goes first on the line queue.
        let before = env.links.tell(|| Ctl::Thread { thread: k, ups: ups.clone() })?;
        let (journal, said) = env.journal.join(k, self.run.outbox, bell.clone())?;
        let (reads, answers) = env.reader.join(self.run.outbox, bell.clone())?;
        let writer = env.writer.end(k, self.run.outbox)?;
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let group = format!("{hex}:{g}");
        let made = Made { thread: k, group: group.clone(), ..self.made.clone() };
        made.write(&self.files).ok()?;
        let (ltx, lrx) = mpsc::channel();
        let lane = Lane::new(ltx, bell.clone());
        for a in before.into_iter().flatten() {
            lane.give(Lined::Arrived(a)).ok()?;
            given.fetch_add(1, Ordering::Relaxed);
        }
        let mut tape = if self.tape_off { Tape::off() } else { Tape::new(&self.header, DIGEST_EVERY) };
        tape.buf.clear();
        let stats = Arc::new(Stats::default());
        let meter = self.metered.then(|| Arc::new(Meter::default()));
        let woken = Arc::new(AtomicBool::new(false));
        let kit = Kit {
            tape,
            writer,
            journal,
            said,
            reads,
            answers,
            links: self.links.another(),
            members: PortIn::new(mrx),
            asks: PortIn::new(arx),
            returns: PortIn::new(rrx),
            line: PortIn::new(lrx),
            answered: PortBack::new(self.answers.clone(), None),
            bell: bell.clone(),
            stats: Arc::clone(&stats),
            thread: k,
            mark: 0,
            chain: self.chain,
            dials: self.run,
            wake: None,
            touch: None,
            stop: Arc::clone(&self.stop),
            halt: self.halter.halt_for(),
            early: self.early,
            split: None,
            meter: meter.clone(),
            group: Some(Grouped {
                hook: Arc::clone(&self.hook),
                woken: Arc::clone(&woken),
                halting: Arc::clone(&self.halting),
                front: Arc::clone(&self.front),
                peers,
                ticked: None,
                downs: None,
                lapses: Arc::clone(&self.lapses),
            }),
        };
        let cluster = self.cluster.clone();
        let make = move || node_of(&made, &cluster);
        let handle = thread::Builder::new().name(kernel_thread(k)).spawn(move || kthread::run(make, kit)).ok()?;
        bell.bind(handle.thread().clone());
        bell.wake();
        self.halter.add(bell);
        self.ticks.add(Arc::clone(&stats));
        Some(Kt { lane, woken, stats, meter, group, handle: Some(handle) })
    }
}

/// A kernel thread as the hub keeps it.
#[derive(Debug)]
pub struct Kt {
    /// Its line queue.
    pub lane: Lane<Lined>,
    /// Its mark in the woken set.
    pub woken: Arc<AtomicBool>,
    /// Its stats.
    pub stats: Arc<Stats>,
    /// Its meter, when the meter is on.
    pub meter: Option<Arc<Meter>>,
    /// The group it holds, as its node record writes it.
    pub group: String,
    /// The thread, until a stop joins it.
    pub handle: Option<JoinHandle<()>>,
}

/// A kernel thread's view, for `bare` and the tests.
#[derive(Clone, Debug)]
pub struct View {
    /// Its number.
    pub thread: u64,
    /// The group it holds, as its node record writes it.
    pub group: String,
    /// Its stats.
    pub stats: Arc<Stats>,
    /// Its meter, when the meter is on.
    pub meter: Option<Arc<Meter>>,
}

/// The hub: the life's [`Line`], and what its door keeps beside it.
pub struct Hub {
    line: Line,
    threads: Vec<Kt>,
    /// Each group's thread, by the resource's name and the group.
    keys: BTreeMap<(String, u16), u64>,
    answers: Receiver<Answer>,
    template: Template,
    project: String,
    /// The line items given to the kernel threads, every one counted
    /// (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 2's
    /// check).
    given: AtomicU64,
    /// The line's records given to the front; 0 with `input-recorder.6`
    /// off.
    records: u64,
    /// Each root call kept: the record of the take that brought it up.
    born: BTreeMap<(u32, u64), u64>,
    /// The records the front stepped, as it counts them.
    stepped: Arc<AtomicU64>,
    /// Each link down the front stepped, with the records it had stepped
    /// before it, as it told them.
    downs: Receiver<(u64, u32)>,
    /// The downs told and not yet let go: each waits for the hand-in whose
    /// record the front stepped after it.
    pending: Vec<(u64, u32)>,
    /// Each thread's room for the parts that fill one, kept across calls.
    rooms: Vec<Room>,
    /// The open under way, from its threads' placing to the table's copy:
    /// its number, its id, its name and its threads.
    opening: Option<(u64, [u8; 16], String, [u64; 2])>,
    /// The threads made at the open under way.
    made: Vec<u64>,
    /// The resources the link threads' table holds.
    listed: BTreeSet<u64>,
}

/// What the front tells the hub, so the hub forgets a link's root calls in
/// the front's order (spec/SHELL.md 2.15, "HT4's second fix round: the
/// picks", item 6 (c)): the count of line records (kind 24) it stepped,
/// and at each link down it steps, the link and that count then. Here, not
/// in the loop's file, which names no channel.
#[derive(Debug)]
pub struct Downs {
    stepped: Arc<AtomicU64>,
    tx: Sender<(u64, u32)>,
}

impl Downs {
    /// The front stepped a line record.
    pub fn record(&self) {
        self.stepped.fetch_add(1, Ordering::Release);
    }

    /// The front stepped `link`'s down, after the records it counted.
    pub fn down(&self, link: u32) {
        let _ = self.tx.send((self.stepped.load(Ordering::Relaxed), link));
    }
}

/// The hub's ends of what the front tells it ([`Downs`]).
#[derive(Debug)]
pub struct Told {
    stepped: Arc<AtomicU64>,
    downs: Receiver<(u64, u32)>,
}

/// What the front tells the hub, and the hub's ends of it.
#[must_use]
pub fn downs() -> (Downs, Told) {
    let stepped = Arc::new(AtomicU64::new(0));
    let (tx, downs) = mpsc::channel();
    (Downs { stepped: Arc::clone(&stepped), tx }, Told { stepped, downs })
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").field("threads", &self.threads.len()).finish_non_exhaustive()
    }
}

impl Hub {
    /// A hub over the front, `front`, the line's answers, what makes the
    /// other threads, and the hub's ends of what the front tells it
    /// ([`downs`]).
    #[must_use]
    pub fn new(front: Kt, answers: Receiver<Answer>, template: Template, project: &str, told: Told) -> Hub {
        template.lapses.join(FRONT, front.lane.clone());
        Hub {
            line: Line::new(project),
            threads: vec![front],
            keys: BTreeMap::new(),
            answers,
            template,
            project: project.to_string(),
            given: AtomicU64::new(0),
            records: 0,
            born: BTreeMap::new(),
            stepped: told.stepped,
            downs: told.downs,
            pending: Vec::new(),
            rooms: vec![Room::new(0)],
            opening: None,
            made: Vec::new(),
            listed: BTreeSet::new(),
        }
    }

    /// The line items given to the kernel threads so far.
    #[must_use]
    pub fn given(&self) -> u64 {
        self.given.load(Ordering::Relaxed)
    }

    /// An item on thread `t`'s line queue, counted.
    fn give(&self, t: u64, item: Lined) {
        self.given.fetch_add(1, Ordering::Relaxed);
        let _ = self.threads[ix(t)].lane.give(item);
    }

    /// Each kernel thread's view, in number order.
    #[must_use]
    pub fn views(&self) -> Vec<View> {
        (0u64..)
            .zip(&self.threads)
            .map(|(k, t)| View {
                thread: k,
                group: t.group.clone(),
                stats: Arc::clone(&t.stats),
                meter: t.meter.clone(),
            })
            .collect()
    }

    /// Each thread's bell rung: a stop's.
    pub fn wake_all(&self) {
        for t in &self.threads {
            t.lane.ring();
        }
    }

    /// The kernel threads, the front among them, to join at a stop.
    pub fn handles(&mut self) -> Vec<JoinHandle<()>> {
        self.threads.iter_mut().filter_map(|t| t.handle.take()).collect()
    }

    /// Whether every kernel thread has ended, the front among them.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.threads.iter().all(|t| t.handle.as_ref().is_none_or(JoinHandle::is_finished))
    }

    /// One line call, through the hub ([`Line::call`]): its number in
    /// SHAPES 10.1, its input as 10.1 draws it, and the caller's buffer
    /// (spec/SHELL.md 2.15, as built at HT5, picks 1 and 2).
    ///
    /// # Panics
    /// When a kernel thread the call waits on has stopped: the process is
    /// stopping. And at the caller's faults [`Line::call`] panics on.
    pub fn line(&mut self, env: Env<'_>, call: u8, input: &[u8], buf: &mut [u8]) -> u64 {
        self.told();
        if call == TAKE {
            // A call let go and brought up again is born again.
            let calls = &self.line.router.calls;
            self.born.retain(|key, _| calls.contains_key(key));
        }
        let mut line = std::mem::take(&mut self.line);
        let n = line.call(call, input, buf, &mut At { hub: self, env });
        self.line = line;
        if call == TAKE {
            let at = self.records;
            for &k in self.line.router.calls.keys() {
                self.born.entry(k).or_insert(at);
            }
            self.template.hook.took();
        } else if call == OPEN {
            let router = &self.line.router;
            self.template.lapses.closed(|r| router.threads(r).is_some());
        }
        n
    }

    /// The downs the front told so far, taken in; with no root call kept
    /// they are let go, since a call brought up later comes after each.
    fn told(&mut self) {
        self.pending.extend(self.downs.try_iter());
        if self.line.router.calls.is_empty() {
            self.pending.clear();
            self.born.clear();
        }
    }

    /// Before a hand-in's split, while a root call is kept: once the front
    /// has stepped the hand-in's record, the root calls of each link whose
    /// down it stepped before that record go, those brought up before the
    /// down alone. With `input-recorder.6` off there is no record to wait
    /// for, and every down told goes.
    fn forget_downs(&mut self, router: &mut Router) {
        let k = self.records;
        let upto = if k == 0 {
            u64::MAX
        } else {
            self.front_stepped(k);
            k
        };
        self.pending.extend(self.downs.try_iter());
        let born = &self.born;
        for &(b, link) in self.pending.iter().filter(|(b, _)| *b < upto) {
            router.calls.retain(|key, _| key.0 != link || born.get(key).is_some_and(|&at| at > b));
        }
        self.pending.retain(|(b, _)| *b >= upto);
        let calls = &router.calls;
        self.born.retain(|key, _| calls.contains_key(key));
    }

    /// Waits until the front has stepped `k` records, by a spin and then
    /// parks of 100 µs; not once the front has ended.
    fn front_stepped(&self, k: u64) {
        let mut spins = 0u32;
        while self.stepped.load(Ordering::Acquire) < k {
            if self.threads[ix(FRONT)].handle.as_ref().is_none_or(JoinHandle::is_finished) {
                return;
            }
            if spins < 1_000 {
                spins += 1;
                std::hint::spin_loop();
            } else {
                thread::park_timeout(Duration::from_micros(100));
            }
        }
    }

    /// A part of a call on thread `t`'s line queue; its answer is owed.
    fn post(&self, t: u64, call: Call) {
        let p = Posted { call, from: thread::current(), at: 0, posted_ns: 0 };
        self.give(t, Lined::Call(p));
    }

    /// Thread `t`'s room, lent for a part that fills `size` bytes: grown
    /// when it holds fewer.
    fn room(&mut self, t: u64, size: u64) -> Room {
        let size = usize::try_from(size).expect("io: a room's size fits a usize");
        let mut room = std::mem::take(&mut self.rooms[ix(t)]);
        if room.len() < size {
            room = Room::new(size);
        }
        room.ask(size);
        room
    }

    /// Group `g` of resource `name`'s thread, made: its number. It and the
    /// other group's thread of its resource are told each other's line
    /// queues: a hand-off to a group goes to that thread alone
    /// (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 2),
    /// and forms 2 and 7 go through the lapses, which the open's
    /// [`Door::lapses`] tells of it (as built at HT5, pick 4).
    fn made(&mut self, env: Env<'_>, name: &str, id: [u8; 16], g: u16) -> u64 {
        let k = self.threads.len() as u64;
        let partner = self.keys.get(&(name.to_string(), 1 - g)).copied();
        let peers: Vec<(u64, Lane<Lined>)> = partner.iter().map(|&t| (t, self.threads[ix(t)].lane.clone())).collect();
        let kt = self.template.make(env, k, id, g, peers, &self.given).expect("io: the kernel thread has stopped");
        if let Some(t) = partner {
            self.give(t, Lined::Peer { thread: k, lane: kt.lane.clone() });
        }
        self.threads.push(kt);
        self.rooms.push(Room::new(0));
        self.keys.insert((name.to_string(), g), k);
        k
    }

    /// `n` answers, waited for by a spin and then parks of a millisecond,
    /// never in a channel.
    ///
    /// # Panics
    /// When the process halts and every kernel thread has ended: a thread
    /// that halted never answers.
    fn wait(&self, n: usize) -> Vec<Answer> {
        let mut out = Vec::with_capacity(n);
        let mut spins = 0u32;
        while out.len() < n {
            match self.answers.try_recv() {
                Ok(a) => out.push(a),
                Err(TryRecvError::Disconnected) => panic!("io: the kernel thread has stopped"),
                Err(TryRecvError::Empty) if spins < 2_000 => {
                    spins += 1;
                    std::hint::spin_loop();
                }
                Err(TryRecvError::Empty) => {
                    let halted = self.template.halting.state.load(Ordering::Acquire) != 0
                        || self.template.stop.load(Ordering::Acquire);
                    assert!(!(halted && self.ended()), "io: the kernel thread has stopped");
                    thread::park_timeout(Duration::from_millis(1));
                }
            }
        }
        out
    }
}

/// What a part's answer gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owed {
    /// Its word alone.
    Word,
    /// Its word and the bytes it filled in its thread's room.
    Filled,
    /// A gather's items.
    Gathered,
}

/// The hub's door to the kernel threads, for one call (`kernel::hub::Door`).
struct At<'a, 'b> {
    hub: &'a mut Hub,
    env: Env<'b>,
}

impl Door for At<'_, '_> {
    /// Kind 24 on the front's line queue, before any part
    /// (`input-recorder.6`'s `io` site): the call's number, its input, and
    /// a take's threads. Off, none.
    fn record(&mut self, call: u8, input: &[u8], threads: &[u64]) {
        rule!("input-recorder.6", {
            self.hub.records += 1;
            let mut list = Vec::new();
            if call == TAKE {
                put_rising(&mut list, threads);
            }
            self.hub.give(FRONT, Lined::Record { call, input: input.to_vec(), threads: list });
        });
    }

    /// Each part on its thread's line queue; then the answers owed, each
    /// taken by its thread, a thread's in the order its parts were given.
    fn step(&mut self, parts: Vec<Part>) -> Vec<Got> {
        let mut got = vec![Got::default(); parts.len()];
        let mut owed: Vec<(u64, usize, Owed)> = Vec::with_capacity(parts.len());
        for (i, Part { thread: t, ask }) in parts.into_iter().enumerate() {
            let hub = &mut *self.hub;
            match ask {
                Ask::HandIn(b) => hub.post(t, Call::HandIn(b)),
                Ask::Sub(message) => hub.post(t, Call::Sub { link: 0, message }),
                Ask::Health { room } => {
                    let room = hub.room(t, room);
                    hub.post(t, Call::Health(room));
                    owed.push((t, i, Owed::Filled));
                    continue;
                }
                Ask::Read { resource, form, operands, room } => {
                    let room = hub.room(t, room);
                    hub.post(t, Call::Read { resource, form, operands, room });
                    owed.push((t, i, Owed::Filled));
                    continue;
                }
                Ask::Listen { resource, on, fields } => hub.post(t, Call::Listen { resource, on, fields }),
                Ask::Close { resource } => hub.post(t, Call::Close { resource }),
                Ask::Fresh { resource } => hub.post(t, Call::Fresh { resource }),
                Ask::Hand(body) if body == [GATHER] => {
                    hub.give(t, Lined::Gather(thread::current()));
                    owed.push((t, i, Owed::Gathered));
                    continue;
                }
                Ask::Hand(body) => {
                    let closed = closes(&body);
                    hub.give(t, Lined::Hand(body));
                    // The resource out of the thread's own table, behind
                    // the hand-offs of every step before its close.
                    if let Some(resource) = closed {
                        hub.give(t, Lined::Unroute { resource });
                    }
                    continue;
                }
            }
            owed.push((t, i, Owed::Word));
        }
        for a in self.hub.wait(owed.len()) {
            let at = owed.iter().position(|o| o.0 == a.thread).expect("io: an answer from a thread asked");
            let (t, i, what) = owed.remove(at);
            let g = &mut got[i];
            g.line = a.line;
            match what {
                Owed::Word => {}
                Owed::Gathered => (g.items, g.cuts) = (a.buf, a.cuts),
                Owed::Filled => {
                    let room = a.room.expect("io: a part that fills a room gives it back");
                    // None when `line` is the bytes a read needs past its
                    // room.
                    if a.line <= room.asked() as u64 {
                        g.filled = room.filled(a.line).to_vec();
                    }
                    self.hub.rooms[ix(t)] = room;
                }
            }
        }
        got
    }

    /// The woken threads, each one's mark taken off.
    fn woken(&mut self) -> Vec<u64> {
        let hook = &self.hub.template.hook;
        (0u64..).zip(&self.hub.threads).filter(|(_, t)| hook.gather(&t.woken)).map(|(k, _)| k).collect()
    }

    fn threads(&mut self) -> Vec<u64> {
        (0..self.hub.threads.len() as u64).collect()
    }

    /// The name's two threads, made at its first open in the life, each
    /// given the resource's number on its table first.
    fn place(&mut self, number: u64, name: &str) -> [u64; 2] {
        let hub = &mut *self.hub;
        let id = kernel::resource_id(&hub.project, name);
        let mut ts = [0u64; 2];
        hub.made.clear();
        for (g, t) in (0u16..).zip(ts.iter_mut()) {
            *t = match hub.keys.get(&(name.to_string(), g)) {
                Some(&k) => k,
                None => {
                    let k = hub.made(self.env, name, id, g);
                    hub.made.push(k);
                    k
                }
            };
        }
        // Its two threads alone: a hand-off names its own step's resource
        // (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 2).
        for t in ts {
            hub.give(t, Lined::Route { resource: number, threads: ts });
        }
        hub.opening = Some((number, id, name.to_string(), ts));
        ts
    }

    /// Form 4's lists, the threads made told of lapses from now on, and
    /// the open's two told of each lapse that waits, in one hold of the
    /// lapses' lock (as built at HT5, pick 4).
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        let hub = &*self.hub;
        let two = hub.opening.as_ref().map_or([FRONT; 2], |o| o.3);
        let made: Vec<(u64, Lane<Lined>)> = hub.made.iter().map(|&t| (t, hub.threads[ix(t)].lane.clone())).collect();
        hub.template.lapses.opened(&made, two)
    }

    fn durable(&mut self) -> u64 {
        self.env.journal.durable()
    }

    /// The link threads' copy: an open's, waited for before call 8
    /// returns; a close's, before its parts go.
    fn routed(&mut self, router: &Router) {
        let hub = &mut *self.hub;
        if let Some((number, id, name, threads)) = hub.opening.take() {
            // The open's forms are stepped: what the lapses kept for its
            // two threads meanwhile follows them.
            hub.template.lapses.forms_given();
            let told = self.env.links.tell(|| Ctl::Open { number, id, name: name.clone(), threads });
            assert!(told.is_some(), "io: the kernel thread has stopped");
            hub.listed.insert(number);
        }
        let gone: Vec<u64> = hub.listed.iter().copied().filter(|&n| router.threads(n).is_none()).collect();
        for number in gone {
            hub.listed.remove(&number);
            let _ = self.env.links.tell(|| Ctl::Close { number });
        }
    }

    fn handing(&mut self, router: &mut Router) {
        if !router.calls.is_empty() {
            self.hub.forget_downs(router);
        }
    }
}

/// Form 12's body.
const GATHER: u8 = 12;

/// The resource a form 10 close names, its body `[10, 2, resource]`.
fn closes(body: &[u8]) -> Option<u64> {
    match body {
        [10, 2, rest @ ..] => wire::Reader::new(rest).varint().ok(),
        _ => None,
    }
}

fn ix(t: u64) -> usize {
    usize::try_from(t).unwrap_or(usize::MAX)
}
