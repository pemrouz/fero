//! The kernel threads under `group` (spec/SHELL.md 2.15 item 3; as built
//! at HT4, picks 4, 6 and 12): the line's hub on the calling thread, what
//! makes a group's kernel thread, and the halt they share.
//!
//! The hub keeps the kernel threads: the front, thread 0, made with the
//! server, and a thread a group, made at the first open of its resource
//! in the life and kept for the life. Under `shared` (spec/SHARED.md, an
//! experiment) an open makes threads until there are T, and from then on
//! its groups go to those; which, `kernel::hub::Seats` says under both. A
//! new thread is told to each link thread, whose answers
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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::{take, Gathered, List, Router, Seats, FRONT};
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
    /// Kernel thread `k` started, its node record's `group` field `group`;
    /// the threads running are `peers`.
    fn make(&self, env: Env<'_>, k: u64, group: String, peers: Vec<(u64, Lane<Lined>)>) -> Option<Kt> {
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
        let made = Made { thread: k, group: group.clone(), ..self.made.clone() };
        made.write(&self.files).ok()?;
        let (ltx, lrx) = mpsc::channel();
        let lane = Lane::new(ltx, bell.clone());
        for a in before.into_iter().flatten() {
            lane.give(Lined::Arrived(a)).ok()?;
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
                shared: self.made.threads.most().is_some(),
                ticked: None,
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
    /// Its node record's `group` field: the group it holds, `none` for the
    /// front, `opened` for a shared thread.
    pub group: String,
    /// The thread, until a stop joins it.
    pub handle: Option<JoinHandle<()>>,
}

/// A kernel thread's view, for `bare` and the tests.
#[derive(Clone, Debug)]
pub struct View {
    /// Its number.
    pub thread: u64,
    /// The group it holds, as its node record writes it; for a shared
    /// thread the groups open on it now, commas between, or `none`.
    pub group: String,
    /// Its stats.
    pub stats: Arc<Stats>,
    /// Its meter, when the meter is on.
    pub meter: Option<Arc<Meter>>,
}

/// A group as a node record writes it: its resource's id and its number.
fn named((id, g): ([u8; 16], u16)) -> String {
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}:{g}")
}

/// The hub.
pub struct Hub {
    threads: Vec<Kt>,
    /// Which thread each group of the life runs on.
    seats: Seats,
    router: Router,
    list: List,
    /// The last resource number and fresh point number given in the life.
    numbers: (u64, u64),
    /// The first resource the life opened (spec/SHARED.md pick 30).
    first: Option<[u8; 16]>,
    answers: Receiver<Answer>,
    template: Template,
    project: String,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").field("threads", &self.threads.len()).finish_non_exhaustive()
    }
}

impl Hub {
    /// A hub over the front, `front`, the line's answers and what makes
    /// the other threads.
    #[must_use]
    pub fn new(front: Kt, answers: Receiver<Answer>, template: Template, project: &str) -> Hub {
        Hub {
            threads: vec![front],
            seats: Seats::new(template.made.threads.most()),
            router: Router::new(),
            list: List::default(),
            numbers: (0, 0),
            first: None,
            answers,
            template,
            project: project.to_string(),
        }
    }

    /// Each kernel thread's view, in number order.
    #[must_use]
    pub fn views(&self) -> Vec<View> {
        (0u64..)
            .zip(&self.threads)
            .map(|(k, t)| View {
                thread: k,
                group: self.group_of(k, t),
                stats: Arc::clone(&t.stats),
                meter: t.meter.clone(),
            })
            .collect()
    }

    /// Thread `k`'s groups, as its view names them.
    fn group_of(&self, k: u64, t: &Kt) -> String {
        if k == FRONT || self.template.made.threads.most().is_none() {
            return t.group.clone();
        }
        let held: Vec<String> = self.router.on(k).map(named).collect();
        if held.is_empty() {
            "none".into()
        } else {
            held.join(",")
        }
    }

    /// The threads of resource `number`'s groups, while it is open.
    #[must_use]
    pub fn seats(&self, number: u64) -> Option<[u64; 2]> {
        self.router.threads(number)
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
        match call {
            Call::Take(mut room) => {
                let gathered = self.gather_woken();
                self.record(&Event::Take { room: room.asked() as u64 }, &gathered);
                if !gathered.is_empty() {
                    for &t in &gathered {
                        let _ = self.threads[ix(t)].lane.give(Lined::Gather(thread::current()));
                    }
                    let parts = self.wait(gathered.len());
                    let mut views: Vec<Gathered<'_>> = parts
                        .iter()
                        .map(|a| Gathered {
                            thread: a.thread,
                            from: self.router.first(a.thread),
                            items: &a.buf,
                            cuts: &a.cuts,
                        })
                        .collect();
                    self.router.merge(&mut views, &mut self.list);
                }
                let line = take(&mut self.list, room.bytes_mut());
                self.template.hook.took();
                Answer { line, room: Some(room), ..Answer::default() }
            }
            Call::HandIn(bytes) => {
                self.record(&Event::HandIn(&bytes), &[]);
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
                    let _ = self.threads[ix(t)].lane.give(Lined::Hand(b.clone()));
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

    /// The call whole to the front, its answer waited for.
    fn whole(&self, call: Call) -> Answer {
        self.post(FRONT, call);
        self.wait(1).pop().unwrap_or_default()
    }

    /// A part of a call on thread `t`'s line queue; its answer is owed.
    fn post(&self, t: u64, call: Call) {
        let p = Posted { call, from: thread::current(), at: 0, posted_ns: 0 };
        let _ = self.threads[ix(t)].lane.give(Lined::Call(p));
    }

    /// The call's record on the front's line queue, before any part
    /// (kind 24, `input-recorder.6`'s `io` site): the call's number, its
    /// input as its own kind's body, and a take's threads. Off, none.
    fn record(&self, e: &Event<'_>, threads: &[u64]) {
        rule!("input-recorder.6", {
            let mut input = Vec::new();
            put_body(&mut input, e);
            let mut list = Vec::new();
            if matches!(e, Event::Take { .. }) {
                put_rising(&mut list, threads);
            }
            let call = kind_call(e.kind()).expect("io: a line call's event is of a line kind");
            let _ = self.threads[ix(FRONT)].lane.give(Lined::Record { call, input, threads: list });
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

    /// Call 8: the number of a name open already; else the next one, its
    /// groups' threads found or made, form 10 on each, then form 4 on one
    /// that holds no open group (spec/SHARED.md pick 7), and the table on
    /// every copy; the number once every link thread holds it.
    fn open(&mut self, env: Env<'_>, name: &str, options: &[u8]) -> u64 {
        if let Some(number) = self.router.number(name) {
            return number;
        }
        let id = kernel::resource_id(&self.project, name);
        self.numbers.0 += 1;
        let number = self.numbers.0;
        let seat = self.seats.open(number, name);
        let ts = seat.threads;
        for (g, (t, made)) in (0u16..).zip(ts.into_iter().zip(seat.made)) {
            if made {
                self.made(env, t, (id, g));
            }
        }
        let first = *self.first.get_or_insert(id) == id;
        for t in &self.threads {
            let _ = t.lane.give(Lined::Route { resource: number, threads: ts, first });
        }
        let mut lapses = Vec::new();
        // Form 4's lists empty: `io` holds no lapsed set until HT5.
        put_hand(&mut lapses, &Hand::Lapses { lapsed: &[0], waiting: &[0] });
        for (g, &t) in (0u16..).zip(&ts) {
            let mut open = Vec::new();
            put_hand(&mut open, &Hand::Open { resource: number, group: g, name, options });
            let lane = &self.threads[ix(t)].lane;
            let _ = lane.give(Lined::Hand(open));
            if self.router.first(t).is_none() {
                let _ = lane.give(Lined::Hand(lapses.clone()));
            }
        }
        self.router.open(number, id, name, ts);
        let told = env.links.tell(|| Ctl::Open { number, id, name: name.to_string(), threads: ts });
        assert!(told.is_some(), "io: the kernel thread has stopped");
        number
    }

    /// Thread `k`, made for `group`, the first it holds.
    fn made(&mut self, env: Env<'_>, k: u64, group: ([u8; 16], u16)) {
        assert!(k == self.threads.len() as u64, "io: kernel thread {k} is made out of its turn");
        let label = if self.template.made.threads.most().is_some() { "opened".into() } else { named(group) };
        let peers: Vec<(u64, Lane<Lined>)> = (0u64..).zip(&self.threads).map(|(i, t)| (i, t.lane.clone())).collect();
        let kt = self.template.make(env, k, label, peers).expect("io: the kernel thread has stopped");
        for t in &self.threads {
            let _ = t.lane.give(Lined::Peer { thread: k, lane: kt.lane.clone() });
        }
        self.threads.push(kt);
    }

    /// The close: out of the hub's and the links' tables first, then form
    /// 10's close to both of its threads, then out of each kernel thread's
    /// table, behind it.
    fn close(&mut self, env: Env<'_>, resource: u64) {
        let Some(ts) = self.router.threads(resource) else {
            // A close of no open resource: the front's, as Node's now.
            let _ = self.whole(Call::Close { resource });
            return;
        };
        self.router.close(resource);
        self.seats.close(resource);
        let _ = env.links.tell(|| Ctl::Close { number: resource });
        let mut b = Vec::new();
        put_hand(&mut b, &Hand::Close { resource });
        for t in ts {
            let _ = self.threads[ix(t)].lane.give(Lined::Hand(b.clone()));
        }
        for t in &self.threads {
            let _ = t.lane.give(Lined::Unroute { resource });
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
