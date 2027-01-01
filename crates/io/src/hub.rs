//! The kernel threads under `group` (spec/SHELL.md 2.15): the line's hub
//! on the calling thread, what makes a group's kernel thread, and the halt
//! they share.
//!
//! **The line.** Every call runs through `kernel::hub`'s `Line`, the same
//! pure line the test world runs, over a door of this file's (`At`): a
//! part of a call goes on its thread's line queue, and each answer comes
//! back on the hub's one queue, waited for by a spin and then parks, never
//! in a channel. A read, health and a local `SUB` or `END` are waited for,
//! every part queued first; a hand-in, a listen, an open, a close, a fresh
//! point and form 25 are queued and no more, since their answers are known
//! here. A thread takes its queue in order, so a later read still comes
//! behind them. A take's gathers wait for no thread: each is the take the
//! thread made ahead, from its queue (spec/ROWSTORE.md part 2). The caller's buffer is filled here, on the
//! calling thread; a read's and health's parts fill rooms the hub keeps.
//!
//! **The front's record** of each call (kind 24, `input-recorder.6`'s `io`
//! site) is left for the front before any part goes out ([`Left`]). An
//! open's unparks the front, which finds an id for a name new here; nothing
//! waits on any other, and the front steps those left at its next pass, a
//! tick later at most, or, at a fault, before it hands its tape. An item
//! for the front itself goes behind the records left before it. What the
//! call gave is left behind its record (kind 30), within [`Budget`].
//!
//! **The threads.** The front, thread 0, is made with the server; a thread
//! a group at the first open of its resource in the life, kept for the
//! life. Under `shared` (spec/SHELL.md 2.15) an open makes threads until
//! there are T, and from then on its groups go to those.
//! `kernel::hub::Seats` alone says where a group runs, under both. A new
//! thread is told to each link thread, whose answers (each link up with
//! its `HELLO`, each member link's last `PING` frame) go first on its line
//! queue, to the journal, the reader, the tape writer and the lapses'
//! relay (`lapse.rs`). An open's hand-offs are queued under the relay's
//! lock, with form 4's lists read in the same hold.
//!
//! **A fault here** (a take too small for its item, operands that do not
//! read) is a kernel fault, as under `one`: it is caught, every kernel
//! thread writes its tape, and the process halts with the panic's text. The
//! binary's panic hook lets a panic inside a call of the hub through
//! ([`inside`]), and no other of the main thread's.
//!
//! **Root calls the front saw end** (spec/SHELL.md 2.15): the front tells
//! the hub each link down it steps, with the count of records it had
//! stepped then. A hand-in made while a root call is kept waits until the
//! front has stepped the hand-in's record; then the root calls of each
//! link whose down the front stepped before that record go, those brought
//! up before the down alone, and their ends go to the front.

use std::any::Any;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::{Ask, Calls, Door, Got, Line, Part, Router, Seats, FRONT};
use kernel::Tape;
use rule::rule;
use wire::line::call::{said, OPEN, TAKE};
use wire::tape::{called, put_event, put_hand, put_rising, Event, Hand, Header};

use crate::clock;
use crate::dir::Files;
use crate::hosts::Kept;
use crate::journal::Journal;
use crate::kthread::{
    self, panic_text, Answer, Call, Grouped, Halt, Halting, Kit, Lined, Loop, Posted, Stats, HALT_DROP, HALT_KEEP,
};
use crate::lapse::{Opening, Relay};
use crate::links::{Ctl, Links, ToLinks, Ups};
use crate::meter::Meter;
use crate::names::Cluster;
use crate::port::{Bell, Lane, PortBack, PortIn};
use crate::reader::ReaderThread;
use crate::room::Room;
use crate::root::hex;
use crate::server::{kernel_thread, node_of, DIGEST_EVERY};
use crate::steps::StepTimes;
use crate::tape::{Made, TapeWriter};
use crate::wake::Hook;

/// The most rooms out at once: a read asks two threads, health every
/// thread, in turns of this many.
const ROOMS: usize = 16;

/// How long a hub that finds a thread of the server gone waits for the halt
/// that says why, in nanoseconds: 10 s. The journal gives its stop to every
/// kernel thread, and the first that takes it halts the process.
const GONE_NS: u64 = 10_000_000_000;

thread_local! {
    /// Whether this thread is inside a call of the hub.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is inside a call of the hub: a panic there is caught
/// and halts the process as a kernel fault, so the binary's panic hook lets
/// it unwind (spec/SHELL.md 2.15).
#[must_use]
pub fn inside() -> bool {
    INSIDE.get()
}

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

/// The halt the kernel threads share: the server's halt, called once by
/// the first thread that halts, after every other has handed its tape or
/// the tape writer's dial ran out (`input-recorder.5`'s second site; off,
/// at once).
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
        Box::new(move |x| h.halt(x, 1))
    }

    /// The first thread's halt: every other kernel thread woken to see it,
    /// its tape handed or dropped, then the server's halt. `own` is how
    /// many kernel threads halt here: one, or none when it is the hub's.
    fn halt(&self, x: Halt, own: u64) {
        // A halt before any step (Node's making faulted) sets the state.
        let state = if matches!(x, Halt::Fault(_)) { HALT_KEEP } else { HALT_DROP };
        let _ = self.halting.state.compare_exchange(0, state, Ordering::AcqRel, Ordering::Acquire);
        let bells = self.bells.lock().map(|b| b.clone()).unwrap_or_default();
        for b in &bells {
            b.wake();
        }
        let others = (bells.len() as u64).saturating_sub(own);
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
/// lease (`dir-lease.7`'s off form).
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
    /// The hosts' disk ids the dir keeps: a thread's Node takes those kept
    /// at its making (spec/HEAL.md 2.1).
    pub kept: Arc<Kept>,
    /// The life's files.
    pub files: Files,
    /// The tapes' header.
    pub header: Header,
    /// RT1's switch, and the most bytes the life's tape files hold.
    pub tape_off: bool,
    pub window: u64,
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
    /// The server's lapses.
    pub relay: Arc<Relay>,
    /// Whether each thread times its steps ([`Opts::time_steps`](crate::server::Opts::time_steps)).
    pub time_steps: bool,
    /// The store thread, whose ends each thread takes.
    pub store: crate::store::StoreThread,
    /// The way to the saver, which each thread's saves are given.
    pub saver: crate::saver::ToSaver,
}

impl std::fmt::Debug for Template {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Template").field("made", &self.made).finish_non_exhaustive()
    }
}

impl Template {
    /// Kernel thread `k`, started, its node record's `group` field `group`;
    /// `peers` are the threads its groups' steps hand to. None when a
    /// thread of the server it is told to has stopped.
    fn make(
        &self,
        env: Env<'_>,
        k: u64,
        group: String,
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
        let made = Made { thread: k, group: group.clone(), disks: self.kept.disks(), ..self.made.clone() };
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
        let (ahead_tx, ahead) = mpsc::channel();
        let steps = self.time_steps.then(|| Arc::new(StepTimes::default()));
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
            steps: steps.clone(),
            meter: meter.clone(),
            group: Some(Grouped {
                ahead: PortBack::new(ahead_tx, None),
                hook: Arc::clone(&self.hook),
                woken: Arc::clone(&woken),
                halting: Arc::clone(&self.halting),
                front: Arc::clone(&self.front),
                peers,
                relay: Arc::clone(&self.relay),
                shared: self.made.threads.most().is_some(),
                ticked: None,
                downs: None,
            }),
            kept: Arc::clone(&self.kept),
            store: self.store.ends_of(&bell),
            saves: self.saver.saves(k),
        };
        let (cluster, disk) = (self.cluster.clone(), self.header.member);
        let make = move || node_of(&made, &cluster, disk);
        let handle = thread::Builder::new().name(kernel_thread(k)).spawn(move || kthread::run(make, kit)).ok()?;
        bell.bind(handle.thread().clone());
        bell.wake();
        self.halter.add(bell);
        self.ticks.add(Arc::clone(&stats));
        Some(Kt { ahead, lane, woken, stats, meter, steps, group, handle: Some(handle) })
    }
}

/// A kernel thread as the hub keeps it.
#[derive(Debug)]
pub struct Kt {
    /// Its takes made ahead, each until a take takes it (spec/ROWSTORE.md
    /// part 2).
    pub ahead: Receiver<kthread::Ahead>,
    /// Its line queue.
    pub lane: Lane<Lined>,
    /// Its mark in the woken set.
    pub woken: Arc<AtomicBool>,
    /// Its stats.
    pub stats: Arc<Stats>,
    /// Its meter, when the meter is on.
    pub meter: Option<Arc<Meter>>,
    /// Its steps' times, when they are taken.
    pub steps: Option<Arc<StepTimes>>,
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
    /// Its steps' times, when they are taken.
    pub steps: Option<Arc<StepTimes>>,
}

/// A group as a node record writes it: its resource's id and its number.
fn named((id, g): ([u8; 16], u16)) -> String {
    format!("{}:{g}", hex(&id))
}

/// What the front tells the hub, so the hub forgets a link's root calls in
/// the front's order (spec/SHELL.md 2.15): the count of line records (kind
/// 24) it stepped, and at each link down it steps, the link and that count
/// then. Here, not in the loop's file, which names no channel.
#[derive(Debug)]
pub struct Downs {
    stepped: Arc<AtomicU64>,
    tx: Sender<(u64, u32)>,
    /// The records left for the front.
    pub left: Left,
}

/// The records of line calls (kind 24) and of what they gave (kind 30) the
/// hub left for the front's next pass, one after another in one buffer both reuse, so a record is a copy
/// and no more on the calling thread (spec/SHELL.md 2.15). Its lock is
/// held for one record's copy, or while the front looks at its queue once
/// and takes the buffer.
#[derive(Clone, Debug, Default)]
pub struct Left(Arc<Mutex<Vec<u8>>>);

/// The largest buffer of records kept once they are stepped, in bytes.
const LEFT_KEPT: usize = 1 << 20;

impl Left {
    fn held(&self) -> MutexGuard<'_, Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leaves one record: call `call`, its input, and for a take the
    /// threads it gathered from.
    fn leave(&self, call: u8, input: &[u8], threads: &[u64]) {
        let mut b = self.held();
        b.push(call);
        b.extend_from_slice(&u32::try_from(input.len()).expect("io: a call's input fits a tape event").to_le_bytes());
        b.extend_from_slice(input);
        let at = b.len();
        b.extend_from_slice(&[0; 4]);
        if call == TAKE {
            put_rising(&mut b, threads);
        }
        let len = u32::try_from(b.len() - at - 4).expect("io: a life's threads fit a u32");
        b[at..at + 4].copy_from_slice(&len.to_le_bytes());
    }

    /// Leaves what the call before gave: call 0, and its event whole. Gives
    /// whether nothing was left: the call's own record is on its way, so the
    /// front may sleep by now, and is to be woken for this one.
    fn gave(&self, e: &Event<'_>) -> bool {
        let mut b = self.held();
        let taken = b.is_empty();
        b.push(0);
        let at = b.len();
        b.extend_from_slice(&[0; 4]);
        put_event(&mut b, e);
        let len = u32::try_from(b.len() - at - 4).expect("io: what a call gave fits a tape event");
        b[at..at + 4].copy_from_slice(&len.to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        taken
    }

    /// The records left, given by `give` under the lock, when there are any.
    fn flush(&self, give: impl FnOnce(Vec<u8>)) {
        let mut b = self.held();
        if !b.is_empty() {
            give(std::mem::take(&mut b));
        }
    }

    /// The front's look: the next item of its queue, `queue`; when it has
    /// none, the records left, taken into `into`, which was empty. Every
    /// item the hub gave went behind the records left before it, so with
    /// the queue empty under the lock those left come after every item.
    pub fn behind<T>(&self, into: &mut Vec<u8>, queue: impl FnOnce() -> Option<T>) -> Option<T> {
        into.clear();
        into.shrink_to(LEFT_KEPT);
        let mut b = self.held();
        let item = queue();
        if item.is_none() {
            std::mem::swap(&mut *b, into);
        }
        item
    }
}

/// The records of a buffer [`Left`] gave, in order: each its call, its input
/// and its threads; or 0 and the event of what the call before gave.
#[derive(Clone, Copy, Debug)]
pub struct Records<'a>(pub &'a [u8]);

impl<'a> Iterator for Records<'a> {
    type Item = (u8, &'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (&call, mut rest) = self.0.split_first()?;
        let mut part = || {
            let (len, after) = rest.split_first_chunk::<4>().expect("io: a record left is whole");
            let (part, after) = after.split_at(usize::try_from(u32::from_le_bytes(*len)).unwrap_or(usize::MAX));
            rest = after;
            part
        };
        let (input, threads) = (part(), part());
        self.0 = rest;
        Some((call, input, threads))
    }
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
    left: Left,
}

/// What the front and the hub tell each other, each one's ends.
#[must_use]
pub fn downs() -> (Downs, Told) {
    let stepped = Arc::new(AtomicU64::new(0));
    let (tx, downs) = mpsc::channel();
    let left = Left::default();
    (Downs { stepped: Arc::clone(&stepped), tx, left: left.clone() }, Told { stepped, downs, left })
}

/// How much of what the calls give the tape has room for (spec/RECORDER.md
/// 2.1): `most` bytes at once, and as much again each second.
struct Budget {
    most: u64,
    left: u64,
    /// When `left` last grew.
    at: u64,
}

impl Budget {
    /// Takes `n` bytes of it, when it has them.
    fn takes(&mut self, n: u64) -> bool {
        const SECOND: u64 = 1_000_000_000;
        if self.left < n {
            let now = clock::steady_ns();
            let more = self.most.saturating_mul((now - self.at).min(SECOND)) / SECOND;
            (self.left, self.at) = (self.most.min(self.left + more), now);
        }
        let fits = n <= self.left;
        if fits {
            self.left -= n;
        }
        fits
    }
}

/// The hub: the line, the kernel threads its calls go to, and the server's
/// lapses, which an open and a close speak to.
pub struct Hub {
    line: Line,
    kernels: Kernels,
    relay: Arc<Relay>,
}

/// The kernel threads, and what the hub keeps beside the line.
struct Kernels {
    threads: Vec<Kt>,
    /// Which thread each group of the life runs on.
    seats: Seats,
    /// The first resource the life opened (spec/SHELL.md 2.15).
    first: Option<[u8; 16]>,
    /// The line queues of the threads made since the relay last took them.
    made: Vec<Lane<Lined>>,
    answers: Receiver<Answer>,
    template: Template,
    /// Form 12's body, a gather's, as the line hands it.
    gather: Vec<u8>,
    /// The rooms a read's and health's parts fill, at home.
    rooms: Vec<Room>,
    /// The memory a read's operands went in, back with its answer.
    operands: Vec<u8>,
    /// The line items given to the kernel threads, every one counted
    /// (spec/SHELL.md 2.15's check).
    given: AtomicU64,
    /// The line's records given to the front; 0 with `input-recorder.6`
    /// off.
    records: u64,
    /// Each root call kept: the record of the take that brought it up.
    born: BTreeMap<(u32, u64), u64>,
    /// The records left for the front, and the room for what calls give.
    left: Left,
    budget: Budget,
    /// The records the front stepped, as it counts them.
    stepped: Arc<AtomicU64>,
    /// Each link down the front stepped, with the records it had stepped
    /// before it, as it told them.
    downs: Receiver<(u64, u32)>,
    /// The downs told and not yet let go: each waits for the hand-in whose
    /// record the front stepped after it.
    pending: Vec<(u64, u32)>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").field("threads", &self.kernels.threads.len()).finish_non_exhaustive()
    }
}

impl Hub {
    /// A hub over the front, `front`, the line's answers, what makes the
    /// other threads, and the hub's ends of what the front tells it
    /// ([`downs`]).
    #[must_use]
    pub fn new(front: Kt, answers: Receiver<Answer>, template: Template, front_made: &Made, told: Told) -> Hub {
        let mut gather = Vec::new();
        put_hand(&mut gather, &Hand::Gather);
        let most = template.window / 256;
        Hub {
            line: Line::new(&front_made.known()),
            relay: Arc::clone(&template.relay),
            kernels: Kernels {
                threads: vec![front],
                seats: Seats::new(template.made.threads.most()),
                first: None,
                made: Vec::new(),
                answers,
                template,
                gather,
                rooms: Vec::new(),
                operands: Vec::new(),
                given: AtomicU64::new(0),
                records: 0,
                born: BTreeMap::new(),
                left: told.left,
                budget: Budget { most, left: most, at: clock::steady_ns() },
                stepped: told.stepped,
                downs: told.downs,
                pending: Vec::new(),
            },
        }
    }

    /// The line items given to the kernel threads so far.
    #[must_use]
    pub fn given(&self) -> u64 {
        self.kernels.given.load(Ordering::Relaxed)
    }

    /// A hand-off's body on thread `t`'s line queue: a test's
    /// ([`crate::server::Server::hand`]).
    pub fn hand(&self, t: u64, body: Vec<u8>) {
        self.kernels.give(t, Lined::Hand(body));
    }

    /// Each kernel thread's view, in number order.
    #[must_use]
    pub fn views(&self) -> Vec<View> {
        (0u64..)
            .zip(&self.kernels.threads)
            .map(|(k, t)| View {
                thread: k,
                group: self.group_of(k, t),
                stats: Arc::clone(&t.stats),
                meter: t.meter.clone(),
                steps: t.steps.clone(),
            })
            .collect()
    }

    /// Thread `k`'s groups, as its view names them.
    fn group_of(&self, k: u64, t: &Kt) -> String {
        if k == FRONT || self.kernels.template.made.threads.most().is_none() {
            return t.group.clone();
        }
        let held: Vec<String> = self.line.router.on(k).map(named).collect();
        if held.is_empty() {
            "none".into()
        } else {
            held.join(",")
        }
    }

    /// The threads of resource `number`'s groups, while it is open.
    #[must_use]
    pub fn seats(&self, number: u64) -> Option<[u64; 2]> {
        self.line.router.threads(number)
    }

    /// How many rooms are at home, for a test: at most [`ROOMS`] once health
    /// has asked every thread.
    #[must_use]
    pub fn rooms(&self) -> usize {
        self.kernels.rooms.len()
    }

    /// Each thread's bell rung: a stop's.
    pub fn wake_all(&self) {
        for t in &self.kernels.threads {
            t.lane.ring();
        }
    }

    /// The kernel threads, the front among them, to join at a stop.
    pub fn handles(&mut self) -> Vec<JoinHandle<()>> {
        self.kernels.threads.iter_mut().filter_map(|t| t.handle.take()).collect()
    }

    /// Whether every kernel thread has ended, the front among them.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.kernels.ended()
    }

    /// Call `call` of SHAPES 10.1, its input as 10.1 draws it, into the
    /// caller's buffer; what the call gives.
    ///
    /// # Panics
    /// The caller's faults a Node panics on, and a kernel thread the call
    /// waits on that has stopped. Each halts the process, every kernel
    /// thread's tape written first; the panic goes on only where the
    /// server's halt comes back, a test's.
    pub fn call(&mut self, env: Env<'_>, call: u8, input: &[u8], buf: &mut [u8]) -> u64 {
        self.caught(|h| {
            // One that does not read is the line's to refuse.
            let e = called(call, input);
            let e = e.unwrap_or_else(|b| panic!("io: a line call {call} whose input does not read: {b:?}"));
            h.run(env, &e, call, input, buf)
        })
    }

    /// [`Hub::call`] for a caller that has read the call's input: `e` is
    /// what `wire::tape::called` gave of it.
    ///
    /// # Panics
    /// As [`Hub::call`].
    pub fn step(&mut self, env: Env<'_>, e: &Event<'_>, call: u8, input: &[u8], buf: &mut [u8]) -> u64 {
        self.caught(|h| h.run(env, e, call, input, buf))
    }

    /// A call's run inside the catch.
    fn caught(&mut self, run: impl FnOnce(&mut Hub) -> u64) -> u64 {
        INSIDE.set(true);
        let n = panic::catch_unwind(AssertUnwindSafe(|| run(self)));
        INSIDE.set(false);
        n.unwrap_or_else(|p| self.kernels.fault(p))
    }

    fn run(&mut self, env: Env<'_>, e: &Event<'_>, call: u8, input: &[u8], buf: &mut [u8]) -> u64 {
        let Hub { line, kernels: k, relay } = self;
        k.told(&line.router);
        // A call that names a resource not open goes whole to the front
        // behind its record: the front's Node faults on it, as a Node does
        // under `one`. A close of an open that waits for its id is the
        // line's (spec/HEAL.md 2.3, "The wait").
        let named = match e {
            Event::Read { resource, .. }
            | Event::Listen { resource, .. }
            | Event::Fresh { resource }
            | Event::Step { resource, .. } => Some(*resource),
            _ => e.closes().filter(|&n| !line.waits(n)),
        };
        let threads = named.map(|n| line.router.threads(n));
        if threads == Some(None) {
            At { env, k, relay, opening: None, change: None }.record(call, input, &[]);
            return k.whole(e, buf);
        }
        let closed = e.closes().zip(threads.flatten());
        if call == TAKE {
            k.forget_born(&line.router);
        }
        let change = closed.map(|(number, _)| Change::Close(number));
        let n = line.step(e, call, input, buf, &mut At { env, k, relay, opening: None, change });
        if call == TAKE {
            k.bear(&line.router);
            k.template.hook.took();
        }
        // Out of the two threads' own tables behind form 10's close, after
        // the hand-offs of every step before it (item 5 (a)).
        if let Some((resource, threads)) = closed {
            for t in threads {
                k.give(t, Lined::Unroute { resource });
            }
        }
        if n > 0 && !k.template.tape_off && said(call) {
            k.gave(call, n, buf);
        }
        n
    }
}

/// What a call changes in the routing table, for every link thread's copy.
enum Change {
    /// A resource opens.
    Open { number: u64, id: [u8; 16], name: String, threads: [u64; 2] },
    /// A resource closes: its number.
    Close(u64),
}

/// The line's door for one call: the kernel threads' queues.
struct At<'a> {
    env: Env<'a>,
    k: &'a mut Kernels,
    relay: &'a Relay,
    /// An open's hold of the relay, from form 4's reading to its queueing.
    opening: Option<Opening<'a>>,
    change: Option<Change>,
}

impl Door for At<'_> {
    /// The call's record left for the front, before any part (kind 24,
    /// `input-recorder.6`'s `io` site). Off, none.
    fn record(&mut self, call: u8, input: &[u8], threads: &[u64]) {
        rule!("input-recorder.6", {
            self.k.records += 1;
            self.k.given.fetch_add(1, Ordering::Relaxed);
            self.k.left.leave(call, input, threads);
        });
        // A name new here waits for the front to name its id (HEAL 2.3).
        if call == OPEN {
            self.k.threads[ix(FRONT)].lane.ring();
        }
    }

    fn step(&mut self, mut parts: Vec<Part>) -> Vec<Got> {
        // A take's gathers: each woken thread's take made ahead, off its
        // queue with no wait, since a thread gives it before it marks itself
        // woken (spec/ROWSTORE.md part 2).
        if parts.iter().any(|p| matches!(&p.ask, Ask::Hand(b) if *b == self.k.gather)) {
            let made = |p: Part| self.k.made(p.thread).expect("io: only a thread that made its take ahead is woken");
            return parts.into_iter().map(made).collect();
        }
        // One part, as most reads are: nothing to keep apart.
        if parts.len() == 1 {
            let owed = parts.pop().is_some_and(|p| self.k.ask(p.thread, p.ask));
            return vec![if owed { self.k.next().1 } else { Got::default() }];
        }
        let mut got = vec![Got::default(); parts.len()];
        // The parts waited for, each its thread and its place in the list,
        // in the order they went out.
        let mut owed: Vec<(u64, usize)> = Vec::new();
        let mut lent = 0;
        for (i, part) in parts.into_iter().enumerate() {
            let lends = matches!(part.ask, Ask::Health { .. } | Ask::Read { .. } | Ask::Step { .. });
            while lends && lent == ROOMS {
                lent -= usize::from(self.k.back(&mut owed, &mut got));
            }
            if self.k.ask(part.thread, part.ask) {
                owed.push((part.thread, i));
                lent += usize::from(lends);
            }
        }
        // An open's hand-offs are queued.
        self.opening = None;
        while !owed.is_empty() {
            self.k.back(&mut owed, &mut got);
        }
        got
    }

    fn read(&mut self, thread: u64, resource: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        self.k.lent(thread, operands, buf, |operands, room| Call::Read { resource, form, operands, room })
    }

    fn ask(&mut self, thread: u64, (resource, group): (u64, u16), asks: &[u8], buf: &mut [u8]) -> u64 {
        self.k.lent(thread, asks, buf, |asks, room| Call::Step { resource, group, asks, room })
    }

    fn ended(&mut self, calls: &mut Calls) {
        self.k.forget_downs(calls);
    }

    /// The woken threads, each one's mark taken off. The hook's count says
    /// when none is left; a thread that wakes later is counted, and the
    /// hook's look at the take's end finds it.
    fn woken(&mut self) -> Vec<u64> {
        let hook = &self.k.template.hook;
        let mut out = Vec::new();
        for (t, kt) in (0u64..).zip(&self.k.threads) {
            if hook.woken() == 0 {
                break;
            }
            if hook.gather(&kt.woken) {
                out.push(t);
            }
        }
        out
    }

    fn threads(&mut self) -> Vec<u64> {
        (0u64..).zip(&self.k.threads).map(|(t, _)| t).collect()
    }

    fn place(&mut self, number: u64, name: &str, id: [u8; 16]) -> [u64; 2] {
        let threads = self.k.place(self.env, number, id, name);
        // The life's first open is number 1, placed when its take ends,
        // which may be after a later open's (spec/DISK.md 2.10).
        if number == 1 {
            self.k.first = Some(id);
        }
        let first = self.k.first == Some(id);
        // Its two threads alone: a hand-off names its own step's resource.
        for t in threads {
            self.k.give(t, Lined::Route { resource: number, threads, first });
        }
        self.change = Some(Change::Open { number, id, name: name.to_string(), threads });
        threads
    }

    fn unplace(&mut self, number: u64) {
        self.k.seats.close(number);
    }

    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        let Some(Change::Open { threads, .. }) = self.change else { panic!("io: form 4 outside an open") };
        let opening = self.relay.open(std::mem::take(&mut self.k.made), threads);
        let lists = opening.lists();
        self.opening = Some(opening);
        lists
    }

    /// Form 24's list, under the hold [`Door::lapses`] took.
    fn known(&mut self) -> Vec<u64> {
        self.opening.as_ref().expect("io: form 24 is read after form 4, in its hold").known()
    }

    fn durable(&mut self) -> u64 {
        self.env.journal.durable()
    }

    /// Every link thread's copy of the table: an open's when its hand-offs
    /// are queued, a close's before any of its.
    fn routed(&mut self, _router: &Router) {
        let told = match self.change.take() {
            Some(Change::Open { number, id, name, threads }) => {
                self.env.links.tell(|| Ctl::Open { number, id, name: name.clone(), threads })
            }
            Some(Change::Close(number)) => self.env.links.tell(|| Ctl::Close { number }),
            None => return,
        };
        if told.is_none() {
            self.k.gone();
        }
    }
}

impl Kernels {
    /// An item on thread `t`'s line queue, counted; the front's behind the
    /// records left before it.
    fn give(&self, t: u64, item: Lined) {
        self.given.fetch_add(1, Ordering::Relaxed);
        let lane = &self.threads[ix(t)].lane;
        if t == FRONT {
            self.records_first();
        }
        let _ = lane.give(item);
    }

    /// Thread `t`'s take made ahead, off its queue, if it made one.
    fn made(&self, t: u64) -> Option<Got> {
        let (items, cuts) = self.threads[ix(t)].ahead.try_recv().ok()?;
        Some(Got { items, cuts, ..Got::default() })
    }

    /// What a call gave, left for the front's tape behind its record (kind
    /// 30): its bytes too, while there is room.
    fn gave(&mut self, call: u8, gave: u64, buf: &[u8]) {
        let bytes = (call != OPEN).then(|| &buf[..ix(gave)]);
        let whole = Event::Gave { call, gave, bytes };
        let fits = self.budget.takes(whole.body_len());
        if self.left.gave(&if fits { whole } else { Event::Gave { call, gave, bytes: None } }) {
            self.records_first();
        }
    }

    /// The records left put on the front's queue, which it is woken for.
    fn records_first(&self) {
        self.left.flush(|records| {
            let _ = self.threads[ix(FRONT)].lane.give(Lined::Records(records));
        });
    }

    /// One part of a call on its thread's line queue: whether its answer is
    /// owed.
    fn ask(&mut self, t: u64, ask: Ask) -> bool {
        let (call, owed) = match ask {
            Ask::Hand(body) => {
                self.give(t, Lined::Hand(body));
                return false;
            }
            Ask::HandIn(entries) => (Call::HandIn(entries), false),
            Ask::Listen { resource, on, fields } => (Call::Listen { resource, on, fields }, false),
            Ask::Sub(message) => (Call::Sub { link: 0, message }, true),
            Ask::Health { room } => (Call::Health(self.lend(room)), true),
            Ask::Read { resource, form, operands, room } => {
                (Call::Read { resource, form, operands, room: self.lend(room) }, true)
            }
            Ask::Step { resource, group, asks, room } => {
                (Call::Step { resource, group, asks, room: self.lend(room) }, true)
            }
        };
        self.post(t, call, owed);
        owed
    }

    /// A part of a call on thread `t`'s line queue, its answer waited for
    /// when `owed`.
    fn post(&self, t: u64, call: Call, owed: bool) {
        let from = owed.then(thread::current);
        self.give(t, Lined::Call(Posted { call, from }));
    }

    /// A call one thread answers alone, as most reads and each call 10 are:
    /// `input` in the memory the last such call brought back, and the bytes
    /// the thread filled once from its room into the caller's buffer.
    fn lent(&mut self, t: u64, input: &[u8], buf: &mut [u8], call: impl FnOnce(Vec<u8>, Room) -> Call) -> u64 {
        let mut own = std::mem::take(&mut self.operands);
        own.clear();
        own.extend_from_slice(input);
        let room = self.lend(buf.len() as u64);
        self.post(t, call(own, room), true);
        let a = self.wait();
        self.operands = a.buf;
        let room = a.room.expect("io: a read's room comes back with its answer");
        let filled = room.filled(a.line);
        buf[..filled.len()].copy_from_slice(filled);
        self.rooms.push(room);
        a.line
    }

    /// A room that asks `n` bytes, one at home when it holds them.
    fn lend(&mut self, n: u64) -> Room {
        let n = usize::try_from(n).expect("io: a buffer past the address space");
        let mut room = self.rooms.pop().unwrap_or_default();
        if room.len() < n {
            room = Room::new(n);
        }
        room.ask(n);
        room
    }

    /// The next answer of those `owed`, into its place of `got`; whether it
    /// brought a room home. A thread answers its parts in the order they
    /// went out, so an answer is its thread's first owed.
    fn back(&mut self, owed: &mut Vec<(u64, usize)>, got: &mut [Got]) -> bool {
        let (thread, g, home) = self.next();
        let at = owed.iter().position(|o| o.0 == thread).expect("io: an answer no part of the call is owed");
        let (_, i) = owed.remove(at);
        got[i] = g;
        home
    }

    /// The next answer: its thread, what it gives, and whether it brought a
    /// room home.
    fn next(&mut self) -> (u64, Got, bool) {
        let a = self.wait();
        let mut got = Got { line: a.line, items: a.buf, ..Got::default() };
        let Some(room) = a.room else { return (a.thread, got, false) };
        // Form 5's marks that do not fit fill none and say what they need.
        if a.line <= room.asked() as u64 {
            got.filled = room.filled(a.line).to_vec();
        }
        self.rooms.push(room);
        (a.thread, got, true)
    }

    /// A call whole to the front, its answer waited for.
    fn whole(&mut self, e: &Event<'_>, buf: &mut [u8]) -> u64 {
        let room = self.lend(buf.len() as u64);
        let call = Call::of(e, room).expect("io: a call that names a resource is the line's");
        self.post(FRONT, call, true);
        let a = self.wait();
        if let Some(room) = a.room {
            let n = usize::try_from(a.line).unwrap_or(usize::MAX).min(buf.len());
            buf[..n].copy_from_slice(&room.filled(a.line)[..n]);
            self.rooms.push(room);
        }
        a.line
    }

    /// The threads of the two groups of resource `number`, `name` its name
    /// and `id` its id: the ones it has had since its first open in the
    /// life, or those its seats give it now, each made if none ran there
    /// before. The one place that says where a group runs is
    /// `kernel::hub::Seats`.
    fn place(&mut self, env: Env<'_>, number: u64, id: [u8; 16], name: &str) -> [u64; 2] {
        let seat = self.seats.open(number, name);
        let [home, other] = seat.threads;
        for (g, t, partner) in [(0, home, other), (1, other, home)] {
            if seat.made[usize::from(g)] {
                self.make(env, t, (id, g), partner);
            }
        }
        seat.threads
    }

    /// Thread `k`, made for `group`, the first it holds, whose resource's
    /// other group runs on `partner`. It and the threads its steps hand to
    /// are told each other's line queues: `partner`'s alone, the rest being
    /// the relay's; for a shared thread every other one that holds groups,
    /// since any two of them may come to hold a resource's two.
    fn make(&mut self, env: Env<'_>, k: u64, group: ([u8; 16], u16), partner: u64) {
        assert!(k == self.threads.len() as u64, "io: kernel thread {k} is made out of its turn");
        let shared = self.template.made.threads.most().is_some();
        let label = if shared { "opened".into() } else { named(group) };
        let told: Vec<u64> = (1..k).filter(|&t| shared || t == partner).collect();
        let peers = told.iter().map(|&t| (t, self.threads[ix(t)].lane.clone())).collect();
        let Some(kt) = self.template.make(env, k, label, peers, &self.given) else { self.gone() };
        for &t in &told {
            self.give(t, Lined::Peer { thread: k, lane: kt.lane.clone() });
        }
        self.made.push(kt.lane.clone());
        self.threads.push(kt);
    }

    /// The downs the front told so far, taken in; with no root call kept
    /// they are let go, since a call brought up later comes after each.
    fn told(&mut self, router: &Router) {
        self.pending.extend(self.downs.try_iter());
        if router.calls.is_empty() {
            self.pending.clear();
            self.born.clear();
        }
    }

    /// Before a take: a root call let go and brought up again is born
    /// again.
    fn forget_born(&mut self, router: &Router) {
        self.born.retain(|key, _| router.calls.contains_key(key));
    }

    /// After a take: each root call it brought up is born at its record.
    fn bear(&mut self, router: &Router) {
        for &key in router.calls.keys() {
            self.born.entry(key).or_insert(self.records);
        }
    }

    /// Before a hand-in's routing, while a root call is kept: once the
    /// front has stepped the hand-in's record, the root calls of each link
    /// whose down it stepped before that record go, those brought up
    /// before the down alone. With `input-recorder.6` off there is no
    /// record to wait for, and every down told goes.
    fn forget_downs(&mut self, calls: &mut Calls) {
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
            calls.retain(|key, _| key.0 != link || born.get(key).is_some_and(|&at| at > b));
        }
        self.pending.retain(|(b, _)| *b >= upto);
        self.born.retain(|key, _| calls.contains_key(key));
    }

    /// Waits until the front has stepped `k` records, which it is woken
    /// for, by a spin and then parks of 100 µs; not once the front has
    /// ended.
    fn front_stepped(&self, k: u64) {
        let front = &self.threads[ix(FRONT)];
        if self.stepped.load(Ordering::Acquire) >= k {
            return;
        }
        self.records_first();
        let mut spins = 0u32;
        while self.stepped.load(Ordering::Acquire) < k {
            if front.handle.as_ref().is_none_or(JoinHandle::is_finished) {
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

    /// The next answer, waited for by a spin and then parks of a
    /// millisecond, never in a channel.
    ///
    /// # Panics
    /// When the process halts and every kernel thread has ended: a thread
    /// that halted never answers.
    fn wait(&self) -> Answer {
        let mut spins = 0u32;
        loop {
            match self.answers.try_recv() {
                Ok(a) => return a,
                Err(TryRecvError::Disconnected) => panic!("io: the kernel thread has stopped"),
                Err(TryRecvError::Empty) if spins < 2_000 => {
                    spins += 1;
                    std::hint::spin_loop();
                }
                Err(TryRecvError::Empty) => {
                    assert!(!(self.stopping() && self.ended()), "io: the kernel thread has stopped");
                    thread::park_timeout(Duration::from_millis(1));
                }
            }
        }
    }

    /// Whether the process halts, or the server's stop was asked.
    fn stopping(&self) -> bool {
        self.template.halting.state.load(Ordering::Acquire) != 0 || self.template.stop.load(Ordering::Acquire)
    }

    fn ended(&self) -> bool {
        self.threads.iter().all(|t| t.handle.as_ref().is_none_or(JoinHandle::is_finished))
    }

    /// A thread of the server the hub hands to has stopped. A kernel thread
    /// halts the process for it, with the journal's own refusal if it gave
    /// one: the hub waits for that halt, for [`GONE_NS`] at most.
    fn gone(&self) -> ! {
        let until = clock::steady_ns().saturating_add(GONE_NS);
        while !self.stopping() && clock::steady_ns() < until {
            thread::park_timeout(Duration::from_millis(1));
        }
        panic!("io: a thread the line hands work to has stopped");
    }

    /// A panic inside a call: a kernel fault, unless the process halts
    /// already. Every kernel thread hands its tape, and the server's halt
    /// has the panic's text. Where that halt comes back, a test's, the
    /// panic goes on once every kernel thread has ended.
    fn fault(&self, p: Box<dyn Any + Send>) -> ! {
        let t = &self.template;
        let state = &t.halting.state;
        let first = !t.stop.load(Ordering::Acquire)
            && state.compare_exchange(0, HALT_KEEP, Ordering::AcqRel, Ordering::Acquire).is_ok();
        if first {
            t.halter.halt(Halt::Fault(panic_text(&*p)), 0);
        }
        while !self.ended() {
            thread::park_timeout(Duration::from_millis(1));
        }
        panic::resume_unwind(p)
    }
}

fn ix(t: u64) -> usize {
    usize::try_from(t).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records of `b`, each its call, its input and its threads.
    fn read(b: &[u8]) -> Vec<(u8, Vec<u8>, Vec<u8>)> {
        Records(b).map(|(c, i, t)| (c, i.to_vec(), t.to_vec())).collect()
    }

    /// Records left come out whole and in order; an item of the queue goes
    /// before those left behind it, and one given to the front takes those
    /// left before it along.
    #[test]
    fn the_records_left_keep_their_place_among_the_queue_s_items() {
        let left = Left::default();
        left.leave(6, b"read", &[]);
        left.leave(TAKE, b"take", &[0, 2]);
        let mut threads = Vec::new();
        put_rising(&mut threads, &[0, 2]);
        let mut first = Vec::new();
        left.flush(|b| first = b);
        assert_eq!(read(&first), [(6, b"read".to_vec(), vec![]), (TAKE, b"take".to_vec(), threads)]);
        left.leave(9, b"", &[]);
        let gave = Event::Gave { call: 9, gave: 7, bytes: None };
        assert!(!left.gave(&gave), "the front has the call's record still to take");
        let mut event = Vec::new();
        put_event(&mut event, &gave);
        // The queue holds an item: it comes first, and nothing is taken.
        let mut out = b"old".to_vec();
        assert_eq!(left.behind(&mut out, || Some(7)), Some(7));
        assert!(out.is_empty());
        assert_eq!(left.behind(&mut out, || None::<u8>), None);
        assert_eq!(read(&out), [(9, vec![], vec![]), (0, event, vec![])]);
        assert_eq!(left.behind(&mut out, || None::<u8>), None);
        assert!(out.is_empty(), "taken once");
        assert!(left.gave(&gave), "the front took the call's record: it is woken for this one");
        left.flush(|b| assert_eq!(read(&b).len(), 1));
        left.flush(|_| panic!("nothing is left"));
    }

    /// The room for what calls give: all of it at once, then no more than
    /// as much again a second, and a call too big for it takes none.
    #[test]
    fn the_room_for_what_calls_give_comes_back_with_time() {
        const MOST: u64 = 1 << 40;
        let mut b = Budget { most: MOST, left: MOST, at: clock::steady_ns() };
        assert!(!b.takes(MOST + 1));
        assert!(b.takes(MOST));
        let from = b.at;
        // A 1,024th of a second's room: there once that time has passed.
        while !b.takes(MOST / 1024) {
            thread::yield_now();
        }
        assert!(b.at - from >= 1_000_000_000 / 1024 - 1, "it came {} ns on", b.at - from);
        b.at -= 5_000_000_000.min(b.at);
        assert!(!b.takes(MOST + 1));
        assert!(b.left <= MOST, "never more than it holds");
    }
}
