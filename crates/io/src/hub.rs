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
//! Every call goes on the front's line queue first as its record (kind 24,
//! `input-recorder.6`'s `io` site), in the main thread's order; then its
//! parts go to the threads they are for, and the hub waits for each part's
//! answer, never in a channel. Call 8 gives the resource its number, hands
//! each of its two threads form 10 then form 4, and writes the table on
//! every copy; it returns once every link thread holds it. A take with the
//! list empty gathers each woken thread (form 12) and merges their items
//! (`kernel::hub`).
//!
//! The hub forgets a link's root calls in the front's order (spec/SHELL.md
//! 2.15, "HT4's second fix round: the picks", item 6 (c)): the front tells
//! it each link down it steps, with the count of records it had stepped
//! then. A hand-in made while a root call is kept waits until the front
//! has stepped the hand-in's record; then the root calls of each link
//! whose down the front stepped before that record go, those brought up
//! before the down alone, and their ends go to the front.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::{merge, take, Gathered, List, Router, FRONT};
use kernel::Tape;
use rule::rule;
use wire::tape::{kind_call, put_body, put_hand, put_rising, Event, Hand, Header};

use crate::clock;
use crate::dir::Files;
use crate::journal::Journal;
use crate::kthread::{
    self, Answer, Call, Grouped, Halt, Halting, Kit, Lined, Loop, Posted, Stats, HALT_DROP, HALT_KEEP,
};
use crate::links::{Ctl, Links, ToLinks, Ups};
use crate::meter::Meter;
use crate::names::Cluster;
use crate::port::{Bell, Lane, PortBack, PortIn};
use crate::reader::ReaderThread;
use crate::server::{kernel_thread, node_of, DIGEST_EVERY};
use crate::tape::{Made, TapeWriter};
use crate::wake::Hook;

/// The name of the resource whose groups hand forms 2 and 7 to every
/// other thread, as the kernel names it (`kernel::sessions`).
const SESSIONS: &str = "#sessions";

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

/// The hub.
pub struct Hub {
    threads: Vec<Kt>,
    /// Each group's thread, by the resource's name and the group.
    keys: BTreeMap<(String, u16), u64>,
    /// The resource number and group each group thread holds last.
    held: BTreeMap<u64, (u64, u16)>,
    /// The threads of `#sessions`' groups.
    sessions: Vec<u64>,
    router: Router,
    list: List,
    /// The last resource number and fresh point number given in the life.
    numbers: (u64, u64),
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
        Hub {
            threads: vec![front],
            keys: BTreeMap::new(),
            held: BTreeMap::new(),
            sessions: Vec::new(),
            router: Router::new(),
            list: List::default(),
            numbers: (0, 0),
            answers,
            template,
            project: project.to_string(),
            given: AtomicU64::new(0),
            records: 0,
            born: BTreeMap::new(),
            stepped: told.stepped,
            downs: told.downs,
            pending: Vec::new(),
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

    /// One line call, through the hub.
    ///
    /// # Panics
    /// When a kernel thread the call waits on has stopped: the process is
    /// stopping.
    pub fn call(&mut self, env: Env<'_>, call: Call) -> Answer {
        self.told();
        match call {
            Call::Take(mut room) => {
                let gathered = self.gather_woken();
                self.record(&Event::Take { room: room.asked() as u64 }, &gathered);
                if !gathered.is_empty() {
                    for &t in &gathered {
                        self.give(t, Lined::Gather(thread::current()));
                    }
                    let parts = self.wait(gathered.len());
                    let mut views: Vec<Gathered<'_>> = parts
                        .iter()
                        .map(|a| Gathered { thread: a.thread, from: self.from(a.thread), items: &a.buf, cuts: &a.cuts })
                        .collect();
                    // A call let go and brought up again is born again.
                    let calls = &self.router.calls;
                    self.born.retain(|key, _| calls.contains_key(key));
                    merge(&mut views, &mut self.list, &mut self.router.calls);
                    let at = self.records;
                    for &k in self.router.calls.keys() {
                        self.born.entry(k).or_insert(at);
                    }
                }
                let line = take(&mut self.list, room.bytes_mut());
                self.template.hook.took();
                Answer { line, room: Some(room), ..Answer::default() }
            }
            Call::HandIn(bytes) => {
                self.record(&Event::HandIn(&bytes), &[]);
                if !self.router.calls.is_empty() {
                    self.forget_downs();
                }
                let split = self.router.split_hand_in(&bytes);
                for (&t, part) in &split {
                    self.post(t, Call::HandIn(part.clone()));
                }
                let line = self.wait(split.len()).iter().map(|a| a.line).sum();
                Answer { line, buf: bytes, ..Answer::default() }
            }
            Call::Listen { resource, on, fields } => {
                self.record(&Event::Listen { resource, on, fields: &fields }, &[]);
                let ts = self.router.threads(resource).map_or_else(|| vec![FRONT], |t| t.to_vec());
                for &t in &ts {
                    self.post(t, Call::Listen { resource, on, fields: fields.clone() });
                }
                let line = self.wait(ts.len()).first().map_or(0, |a| a.line);
                Answer { line, buf: fields, ..Answer::default() }
            }
            Call::Open { name, options } => {
                self.record(&Event::Open { name: &name, options: &options }, &[]);
                let line = self.open(env, &name, &options);
                Answer { line, buf: options, ..Answer::default() }
            }
            Call::Close { resource } => {
                self.record(&Event::Close { resource }, &[]);
                self.close(env, resource);
                Answer::default()
            }
            Call::Fresh { resource } => {
                self.record(&Event::Fresh { resource }, &[]);
                let Some(ts) = self.router.threads(resource) else {
                    // One that names no open resource goes to the front as
                    // the call itself, which faults on it, as Node does.
                    return self.whole(Call::Fresh { resource });
                };
                self.numbers.1 += 1;
                let point = self.numbers.1;
                let mut b = Vec::new();
                put_hand(&mut b, &Hand::Fresh { resource, point });
                for t in ts {
                    self.give(t, Lined::Hand(b.clone()));
                }
                Answer { line: point, ..Answer::default() }
            }
            // Calls 3, 4 and 6 go whole to the front at HT4 (pick 6).
            Call::Sub { link, message } => {
                self.record(&Event::Sub { link, message: &message }, &[]);
                self.whole(Call::Sub { link, message })
            }
            Call::Health(room) => {
                self.record(&Event::Health { room: room.asked() as u64 }, &[]);
                self.whole(Call::Health(room))
            }
            Call::Read { resource, form, operands, room } => {
                let e = Event::Read { resource, room: room.asked() as u64, form, operands: &operands };
                self.record(&e, &[]);
                self.whole(Call::Read { resource, form, operands, room })
            }
        }
    }

    /// The downs the front told so far, taken in; with no root call kept
    /// they are let go, since a call brought up later comes after each.
    fn told(&mut self) {
        self.pending.extend(self.downs.try_iter());
        if self.router.calls.is_empty() {
            self.pending.clear();
            self.born.clear();
        }
    }

    /// Before a hand-in's routing, while a root call is kept: once the
    /// front has stepped the hand-in's record, the root calls of each link
    /// whose down it stepped before that record go, those brought up
    /// before the down alone. With `input-recorder.6` off there is no
    /// record to wait for, and every down told goes.
    fn forget_downs(&mut self) {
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
            self.router.calls.retain(|key, _| key.0 != link || born.get(key).is_some_and(|&at| at > b));
        }
        self.pending.retain(|(b, _)| *b >= upto);
        let calls = &self.router.calls;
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

    /// The call whole to the front, its answer waited for.
    fn whole(&self, call: Call) -> Answer {
        self.post(FRONT, call);
        self.wait(1).pop().unwrap_or_default()
    }

    /// A part of a call on thread `t`'s line queue; its answer is owed.
    fn post(&self, t: u64, call: Call) {
        let p = Posted { call, from: thread::current(), at: 0, posted_ns: 0 };
        self.give(t, Lined::Call(p));
    }

    /// The call's record on the front's line queue, before any part
    /// (kind 24, `input-recorder.6`'s `io` site): the call's number, its
    /// input as its own kind's body, and a take's threads. Off, none.
    fn record(&mut self, e: &Event<'_>, threads: &[u64]) {
        rule!("input-recorder.6", {
            self.records += 1;
            let mut input = Vec::new();
            put_body(&mut input, e);
            let mut list = Vec::new();
            if matches!(e, Event::Take { .. }) {
                put_rising(&mut list, threads);
            }
            let call = kind_call(e.kind()).expect("io: a line call's event is of a line kind");
            self.give(FRONT, Lined::Record { call, input, threads: list });
        });
    }

    /// The woken threads, each one's mark taken off, when the list is
    /// empty: the take's gather. None while the list holds items.
    fn gather_woken(&self) -> Vec<u64> {
        if !self.list.is_empty() {
            return Vec::new();
        }
        (0u64..).zip(&self.threads).filter(|(_, t)| self.template.hook.gather(&t.woken)).map(|(k, _)| k).collect()
    }

    /// The resource number and group thread `t` holds; none for the front.
    fn from(&self, t: u64) -> Option<(u64, u16)> {
        (t != FRONT).then(|| self.held.get(&t).copied().unwrap_or((u64::MAX, 0)))
    }

    /// Call 8: the number, the threads found or made, form 10 then form 4
    /// on each, the table on every copy; the number once every link
    /// thread holds it. A name open already answers its number and sends
    /// nothing, as Node does under `one` (HT4's review fixes, pick 6).
    fn open(&mut self, env: Env<'_>, name: &str, options: &[u8]) -> u64 {
        if let Some(number) = self.open_as(name) {
            return number;
        }
        let id = kernel::resource_id(&self.project, name);
        let mut ts = [0u64; 2];
        for (g, t) in (0u16..).zip(ts.iter_mut()) {
            *t = match self.keys.get(&(name.to_string(), g)) {
                Some(&k) => k,
                None => self.made(env, name, id, g),
            };
        }
        self.numbers.0 += 1;
        let number = self.numbers.0;
        // Its two threads alone: a hand-off names its own step's resource
        // (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 2).
        for t in ts {
            self.give(t, Lined::Route { resource: number, threads: ts });
        }
        let mut lapses = Vec::new();
        // Form 4's lists empty: `io` holds no lapsed set until HT5.
        put_hand(&mut lapses, &Hand::Lapses { lapsed: &[0], waiting: &[0] });
        for (g, &t) in (0u16..).zip(&ts) {
            let mut open = Vec::new();
            put_hand(&mut open, &Hand::Open { resource: number, group: g, name, options });
            self.give(t, Lined::Hand(open));
            self.give(t, Lined::Hand(lapses.clone()));
            self.held.insert(t, (number, g));
        }
        self.router.open(number, id, name, ts);
        let told = env.links.tell(|| Ctl::Open { number, id, name: name.to_string(), threads: ts });
        assert!(told.is_some(), "io: the kernel thread has stopped");
        number
    }

    /// The number `name` is open as, if it is: the number its group 0's
    /// thread holds last, while the table holds it.
    fn open_as(&self, name: &str) -> Option<u64> {
        let t = self.keys.get(&(name.to_string(), 0))?;
        let &(number, _) = self.held.get(t)?;
        self.router.threads(number).is_some().then_some(number)
    }

    /// Group `g` of resource `name`'s thread, made: its number. It and the
    /// threads its hand-offs may go to are told each other's line queues:
    /// the other group's thread of its resource, and every thread of
    /// `#sessions`, whose forms 2 and 7 go to every other thread; a thread
    /// of `#sessions` is told every one (spec/SHELL.md 2.15, "HT4's second
    /// fix round: the picks", item 2). The front is told none: it holds no
    /// group and hands nothing.
    fn made(&mut self, env: Env<'_>, name: &str, id: [u8; 16], g: u16) -> u64 {
        let k = self.threads.len() as u64;
        let sessions = name == SESSIONS;
        let partner = self.keys.get(&(name.to_string(), 1 - g)).copied();
        let told: Vec<u64> = (1..k).filter(|&t| sessions || Some(t) == partner || self.sessions.contains(&t)).collect();
        let peers: Vec<(u64, Lane<Lined>)> = told.iter().map(|&t| (t, self.threads[ix(t)].lane.clone())).collect();
        let kt = self.template.make(env, k, id, g, peers, &self.given).expect("io: the kernel thread has stopped");
        for &t in &told {
            self.give(t, Lined::Peer { thread: k, lane: kt.lane.clone() });
        }
        self.threads.push(kt);
        self.keys.insert((name.to_string(), g), k);
        if sessions {
            self.sessions.push(k);
        }
        k
    }

    /// The close: out of every table first, then form 10's close to both,
    /// and the resource out of their own tables behind it, after the
    /// hand-offs of every step before it.
    fn close(&mut self, env: Env<'_>, resource: u64) {
        let Some(ts) = self.router.threads(resource) else {
            // A close of no open resource: the front's, as Node's now.
            let _ = self.whole(Call::Close { resource });
            return;
        };
        self.router.close(resource);
        let _ = env.links.tell(|| Ctl::Close { number: resource });
        let mut b = Vec::new();
        put_hand(&mut b, &Hand::Close { resource });
        for t in ts {
            self.give(t, Lined::Hand(b.clone()));
            self.give(t, Lined::Unroute { resource });
        }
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

fn ix(t: u64) -> usize {
    usize::try_from(t).unwrap_or(usize::MAX)
}
