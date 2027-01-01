//! The kernel thread (spec/SHELL.md 2.1 and 2.2): one loop over Node,
//! which never waits but in its one park.
//!
//! Each pass takes, in order: the returns (the journal's marks and stops,
//! the reader's answers, the links' `Sent`), each one step, going to the
//! line after each; a line call, if one waits; then inputs, the member inbox and the ask inbox in turn
//! (the ask inbox only when it is not paused), going back to the line
//! after each, up to a cap; and a tick when one is due. After each step
//! its effects go out, each through its queue's `PortOut`, its outbox
//! tried first: rows to the journal, frames and closes to the link
//! threads, restores and read-backs to the reader. With nothing to step
//! it spins a short while watching what was sent to it, then parks until
//! the next tick or an unpark. Every queue is reached through `port.rs`,
//! so no call here can wait, and `io`'s wall holds that this file and those
//! under `kthread/` name no lock, no wait and no channel.
//!
//! The tape (SHELL 2.9): after a step whose tape buffer holds the dial's
//! bytes, the buffer goes to the tape writer through its own `PortOut`
//! (`tape.rs`'s `TapeEnd`), and a clean stop puts the last digest on and
//! hands the rest. Node is stepped inside `catch_unwind`: a kernel fault
//! hands the writer the buffer that holds the faulting input and gives it
//! up to a dial's time to write every buffer handed (`input-recorder.5`),
//! then halts `Fault`; Node is never stepped again. A panic anywhere else
//! on this thread (a step's effects, the tick's look at Node, Node's
//! making) is caught at the thread's top and is a fault the same way.
//!
//! Back-pressure: each pass first tries every outbox and judges the pause
//! (and so does each step's end). While any outbox is past its cap, the
//! ask inbox is not read, until every outbox is at half its cap or under;
//! each pause is counted by its cause, with its time; the tape's outbox
//! is the fourth cause. While paused, an ask waiting is no work: the loop
//! parks as when idle, until the next tick or a send counted after its
//! pass began (SHELL 2.2). The counted block: before it parks the loop
//! sees whether every item sent to it was taken, and does not park if one
//! was not; an item counted during a park whose sender's unpark comes 10
//! ms or more after its count is a block, counted, and the pin wants 0 (a
//! sender counts and then unparks, so an unpark may land just after the
//! timeout). Every count in `io` is
//! followed by its wake on the same thread, so a block is a wake 10 ms
//! late, not a lost one (spec/SHELL.md 2.15).

use std::collections::{BTreeMap, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, Thread};
use std::time::Duration;

use kernel::flow::Ask;
use kernel::opens::{StoreAsk, GIVE, WRITE};
use kernel::{Feed, HandTo, LogRead, Node, NodeIn, NodeOut, Restore, Tape};
use rule::rule;
use wire::tape::{Group, Hand};

use crate::clock;
use crate::hosts::Kept;
use crate::hub::Records;
use crate::journal::{Buffer, Mark, Said};
use crate::lapse::Relay;
use crate::lease::Toucher;
use crate::links::{Arrived, Out, Outgoing, Returned, ToLinks};
use crate::meter::{self, Meter};
use crate::parts::BackRead;
use crate::port::{Bell, Lane, PortBack, PortIn, PortOut, NONE};
use crate::reader::{Asked, LogAsk, Piece, ReadAnswer, ReadAsk, Step};
use crate::saver::{Done, Saves};
use crate::steps::{Input, StepTimes};
use crate::store::Stored;
use crate::tape::TapeEnd;
use crate::wake::Hook;

mod call;
mod halt;
mod pieces;
mod stats;

pub use call::{Answer, Call, Lined, Posted};
pub(crate) use halt::panic_text;
pub use halt::{Halt, Halting, HALT_DROP, HALT_KEEP};
pub use stats::Stats;

use halt::stopped;

/// The loop's dials (SHELL 2.2; each a guess until H11's runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loop {
    /// Steady time between two ticks, in nanoseconds: 5 ms.
    pub tick_ns: u64,
    /// The spin before a park, in nanoseconds: 50 µs.
    pub spin_ns: u64,
    /// Inputs in a pass before a tick is looked at: 4,096.
    pub inputs: u32,
    /// Each outbox's cap, in bytes: 8 MiB.
    pub outbox: usize,
    /// While busy, at most one wake in this many nanoseconds: 200 µs.
    pub wake_gap_ns: u64,
    /// The wake's window (SHELL 2.8): after it gives a wake the kernel
    /// thread does not park before this many nanoseconds have passed
    /// since, its spin running to the window's end, so the calls the wake
    /// brings find it awake: 500 µs, a guess H11 sets; 0 for none.
    pub after_wake_ns: u64,
    /// The most inputs in a row whose seal the loop holds while it has the
    /// next in hand: 16, the value the laptop read (V5-82); 0 for none.
    pub hold: u32,
}

impl Loop {
    /// The shell's first values.
    pub const SHELL: Loop = Loop {
        tick_ns: 5_000_000,
        spin_ns: 50_000,
        inputs: 4096,
        outbox: 8 << 20,
        wake_gap_ns: 200_000,
        after_wake_ns: 500_000,
        hold: 16,
    };
}

/// How long a wake may come after its item's count before it is counted a
/// block, a late wake: 10 ms, a few of the scheduler's slices on a busy
/// box.
const LATE_NS: u64 = 10_000_000;

/// What the kernel thread calls to wake the main thread (SHELL 2.1): an
/// unpark of a thread for `bare` and the tests, a Node-API threadsafe
/// function for the addon (2.8). It never waits.
pub type Wake = Box<dyn Fn() + Send>;

/// A wake that unparks `t`.
#[must_use]
pub fn unpark(t: Thread) -> Wake {
    Box::new(move || t.unpark())
}

/// What a kernel thread holds under `group` beside its kit.
pub struct Grouped {
    /// Where this thread's take made ahead goes, for the hub to take
    /// (spec/ROWSTORE.md part 2).
    pub ahead: PortBack<Ahead>,
    /// The hook the main thread's wake goes through.
    pub hook: Arc<Hook>,
    /// This thread's mark in the woken set.
    pub woken: Arc<AtomicBool>,
    /// The process's halt.
    pub halting: Arc<Halting>,
    /// The front's stats, where the groups of resource 1 publish their
    /// copies' views, as the one thread's do.
    pub front: Arc<Stats>,
    /// The other threads' line queues when this one was made, by number.
    pub peers: Vec<(u64, Lane<Lined>)>,
    /// The server's lapses, where this thread's forms 2, 3 and 7 go.
    pub relay: Arc<Relay>,
    /// Whether groups share the threads (spec/SHELL.md 2.15): the thread
    /// of a resource's other group may hold more than that group.
    pub shared: bool,
    /// The front's look, with `dir-lease.7` off: whether every kernel
    /// thread has ticked since the last true.
    pub ticked: Option<Box<dyn FnMut() -> bool + Send>>,
    /// What the front and the hub tell each other: the records the hub left
    /// for it, those it stepped and each link down, in its order; none on
    /// another thread.
    pub downs: Option<crate::hub::Downs>,
}

impl std::fmt::Debug for Grouped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grouped").field("peers", &self.peers.len()).finish_non_exhaustive()
    }
}

/// A take made ahead: its items and cuts.
pub type Ahead = (Vec<u8>, Vec<u64>);

/// Everything the loop holds but Node, which holds `Rc`s and so is made
/// on the kernel thread itself.
pub struct Kit {
    /// The tape, its buffer holding no header: the writer writes each
    /// file's.
    pub tape: Tape,
    /// Tape buffers to the tape writer.
    pub writer: TapeEnd,
    /// Rows to the journal.
    pub journal: PortOut<Buffer>,
    /// The journal's marks and stops.
    pub said: PortIn<Said>,
    /// Restores and read-backs to the reader.
    pub reads: PortOut<ReadAsk>,
    /// The reader's answers.
    pub answers: PortIn<ReadAnswer>,
    /// Frames and closes to the link threads.
    pub links: ToLinks,
    /// The member inbox.
    pub members: PortIn<Arrived>,
    /// The ask inbox.
    pub asks: PortIn<Arrived>,
    /// The links' `Sent`.
    pub returns: PortIn<Returned>,
    /// The line queue.
    pub line: PortIn<Lined>,
    /// The line's answers.
    pub answered: PortBack<Answer>,
    /// The bell every sender to this thread rings.
    pub bell: Bell,
    /// What the loop counts.
    pub stats: Arc<Stats>,
    /// This thread's number to the journal: 0 for the one Node under `one`.
    /// A mark of another thread is not this thread's.
    pub thread: u64,
    /// The thread's own durable mark at the start: 0 under `group`, whose
    /// own numbers start over each life, and under `one` boot's last chain
    /// number.
    pub mark: u64,
    /// The stream's durable mark at the start, a chain number: boot's last.
    /// The reader reads to it, whatever the thread's own mark is.
    pub chain: u64,
    /// The dials.
    pub dials: Loop,
    /// What a wake calls, if anything: the main thread's (SHELL 2.8).
    pub wake: Option<Wake>,
    /// The lease's touch, when no lease thread runs (`dir-lease.7` off).
    pub touch: Option<Toucher>,
    /// Set to stop the loop.
    pub stop: Arc<AtomicBool>,
    /// What stops the process.
    pub halt: Box<dyn Fn(Halt) + Send>,
    /// A test's plant of the shell's one duty: `Durable` stepped as the
    /// rows go out, before their flush (section 4). Off in the product.
    pub early: bool,
    /// A test's switch: with it each step is timed, by its input. Off in
    /// the product.
    pub steps: Option<Arc<StepTimes>>,
    /// The meter (SHELL 5.5, "PERF-09's look"), a test's switch: with it
    /// the loop counts its steps, their time and their effects, its spin
    /// and its parks. Off in the product.
    pub meter: Option<Arc<Meter>>,
    /// Under `group`, what the thread holds beside; none under `one`.
    pub group: Option<Grouped>,
    /// The hosts' disk ids the dir keeps, each kept before Node takes the
    /// `HELLO` that names it (spec/HEAL.md 2.1).
    pub kept: Arc<Kept>,
    /// The store thread's ends: Node's store asks, and their answers
    /// (spec/HEAL.md 2.3, "Wired in Node and `io`").
    pub store: crate::store::Ends,
    /// The groups whose rows it saves (spec/DISK.md 2.7).
    pub saves: Saves,
}

impl std::fmt::Debug for Kit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kit").field("mark", &self.mark).field("dials", &self.dials).finish_non_exhaustive()
    }
}

/// Form 12's body: a gather.
fn gather() -> Vec<u8> {
    let mut b = Vec::new();
    wire::tape::put_hand(&mut b, &Hand::Gather);
    b
}

/// A mark the journal gave, taken by thread `me`: its own number of its last
/// row flushed, when the mark is its own, and the stream's mark `chain`
/// raised to the mark's. A mark of another thread is none of its business:
/// its own number means nothing here, nor does it move this thread's
/// reads.
fn take_mark(me: u64, m: &Mark, chain: &mut u64) -> Option<u64> {
    if m.thread != me {
        return None;
    }
    *chain = (*chain).max(m.chain);
    Some(m.own)
}

/// An ask that waits for this thread's rows to be flushed.
enum Held {
    /// To the reader, which reads them.
    Restore(Restore),
    /// To the store thread, for a table open here that was lost: its new
    /// hold's lines begin after them (spec/DISK.md 2.4).
    Store(StoreAsk),
    /// To the saver: the rows that came for a group, saved at an index,
    /// replace its copy, whose Raft term and vote these are. Then the restore
    /// goes to the reader (spec/DISK.md 2.15).
    Take(Group, u64, (u64, u64), Restore),
}

/// The loop's own state beside the kit.
struct Run {
    node: Node,
    k: Kit,
    out: NodeOut,
    /// The durable mark, as this thread's own number of its last row a
    /// flush covers (under `one`, a chain number).
    mark: u64,
    /// The stream's durable mark, a chain number: the reader reads to it
    /// (spec/SHELL.md 2.15).
    chain: u64,
    /// This thread's own number of the last row it handed the journal.
    handed: u64,
    /// The snapshot room it last gave the journal (spec/HEAL.md 2.11).
    room: u64,
    /// Restores and a lost table's asks for its folder waiting for the mark,
    /// each with the last row handed out when it was asked: every row of
    /// its groups is at or before that one.
    held: VecDeque<(u64, Held)>,
    /// The restores' steps the reader gave.
    asked: Asked,
    /// Each feed of the log asked of the reader, as Node held it then: none
    /// while the ask is out, else the stream's mark at an answer that the
    /// journal did not hold it.
    logs: Vec<(Feed, Option<u64>)>,
    /// How many were stepped since the last other input.
    stepped: u64,
    /// The loop's steps ([`Stats::steps`]) at its last look that found no
    /// line call.
    looked: u64,
    /// Under `shared`: until when the other inputs have their share of the
    /// thread after the last piece, in steady nanoseconds
    /// (spec/SHELL.md 2.15).
    share: u64,
    /// Items taken from every queue in.
    taken: u64,
    /// When the next tick is due, in steady nanoseconds.
    tick_at: u64,
    /// When the dial's next tick falls, `tick_ns` after the last: a thread
    /// whose copies are all quiet parks past it, and then steps a `Tick`
    /// before any input (spec/HEAL.md 2.9, "A thread's turns and its
    /// park").
    plain: u64,
    /// A block was counted, a wake `LATE_NS` late: the thread parks no
    /// longer than its tick from then on (spec/HEAL.md 2.9).
    late_seen: bool,
    /// When the lease was last touched by this loop.
    touched: u64,
    /// The ask inbox's pause: when it began and its cause.
    paused: Option<(u64, usize)>,
    /// A wake Node gave and the loop has not given yet.
    owed: bool,
    /// Under `group`, a take made ahead whose form 25 has not come: the
    /// next waits for it (spec/ROWSTORE.md part 2).
    untaken: bool,
    /// When the last wake was given.
    woke_at: u64,
    /// Whether the member inbox goes first in the next turn.
    member_first: bool,
    /// The input taken ahead, and whether from the member inbox: always
    /// the next stepped.
    ahead: Option<(bool, Arrived)>,
    /// The inputs in a row whose seal the loop held, since one it did not.
    in_row: u32,
    /// The last chain number planted durable (`early`).
    planted: u64,
    /// A park that ran out while items came whose wakes had not come: the
    /// sends counted by then, and when the first of them was counted.
    /// Judged a block, a late wake, `LATE_NS` after that, never waited for.
    late: Option<(u64, u64)>,
    /// The loop must end: a halt was given.
    done: bool,
    /// The stop was asked and a queue this thread hands work to was found
    /// gone: the pass ends, and the loop ends as at a clean stop.
    ending: bool,
    /// The last pass of a clean stop: no pause holds an ask.
    leaving: bool,
    /// A pass since the last park stepped a return, a line item or an
    /// input: the next idle spins.
    worked: bool,
    /// Node faulted: it is never stepped again.
    faulted: bool,
    /// With the meter on: the entries Node applied, of every group it
    /// holds, after the last step.
    applied: u64,
    /// Under `group`, each open resource's two threads, by its number.
    routes: BTreeMap<u64, [u64; 2]>,
    /// The number the life's first resource has, at its last open.
    first: u64,
    /// Under `group`, each other kernel thread's line queue.
    peers: BTreeMap<u64, Lane<Lined>>,
    /// Under `one`, each resource number an open answered.
    opened: Vec<u64>,
    /// The front's buffer of records left, empty between passes.
    records: Vec<u8>,
}

/// Makes Node, then runs the loop over it until `stop` is set or the
/// process is stopped. A panic anywhere on this thread but a step's own
/// catch (Node's making, a step's effects, the tick's look at Node) is a
/// kernel fault as a step's is (SHELL 2.9): the tape's buffer handed, the
/// writer waited for, the halt `Fault`.
pub fn run(make: impl FnOnce() -> Node, k: Kit) {
    let node = match panic::catch_unwind(AssertUnwindSafe(make)) {
        Ok(n) => n,
        Err(p) => {
            // Node never was: the tape holds nothing to hand.
            (k.halt)(Halt::Fault(panic_text(&*p)));
            return;
        }
    };
    let (mark, chain) = (k.mark, k.chain);
    let mut r = Run {
        node,
        k,
        out: NodeOut::default(),
        mark,
        chain,
        handed: mark,
        room: 0,
        held: VecDeque::new(),
        asked: Asked::default(),
        logs: Vec::new(),
        stepped: 0,
        looked: 0,
        share: 0,
        taken: 0,
        tick_at: 0,
        plain: 0,
        late_seen: false,
        touched: clock::steady_ns(),
        paused: None,
        owed: false,
        untaken: false,
        woke_at: 0,
        member_first: true,
        ahead: None,
        in_row: 0,
        planted: mark,
        late: None,
        done: false,
        ending: false,
        leaving: false,
        worked: false,
        faulted: false,
        applied: 0,
        routes: BTreeMap::new(),
        first: 1,
        peers: BTreeMap::new(),
        opened: Vec::new(),
        records: Vec::new(),
    };
    if let Some(g) = r.k.group.as_mut() {
        r.peers.extend(std::mem::take(&mut g.peers));
    }
    r.k.stats.mark.store(mark, Ordering::Release);
    if let Err(p) = panic::catch_unwind(AssertUnwindSafe(|| r.go())) {
        if !r.done {
            r.fault(&*p);
        }
    }
    if !r.done {
        r.close_tape();
        // A later halt of another thread waits for this one no more
        // (spec/SHELL.md 2.15).
        if let Some(g) = &r.k.group {
            g.halting.handed.fetch_add(1, Ordering::AcqRel);
        }
    }
}

impl Run {
    fn go(&mut self) {
        // Under `group` a thread may be made after its links are up, and
        // its line queue then starts with their ups and `PING`s: one Tick
        // first gives Node its clocks, so its first `PING` and the
        // readings handed to it carry them (spec/SHELL.md 2.15). Under
        // `one` the loop starts as before.
        if self.k.group.is_some() {
            self.tick();
        }
        loop {
            if self.done {
                return;
            }
            if self.k.stop.load(Ordering::Acquire) {
                self.last();
                return;
            }
            if self.k.group.as_ref().is_some_and(|g| g.halting.state.load(Ordering::Acquire) != 0) {
                self.follow_halt();
                return;
            }
            self.k.stats.passes.fetch_add(1, Ordering::Relaxed);
            self.stepped = 0;
            if let Some(m) = &self.k.meter {
                meter::add(&m.passes, 1);
            }
            // What was sent before the pass: while paused, an ask counted
            // in it waits for the pause's end, and is no reason not to park.
            let seen = self.k.bell.sent();
            self.pressure();
            // After a park past a tick, Node's clock first.
            let early = self.tick_at > self.plain && clock::steady_ns() >= self.plain && {
                self.tick_at = 0;
                self.tick()
            };
            let mut busy = self.returns();
            busy |= self.line();
            if matches!(self.k.stats.gap.load(Ordering::Relaxed), 1 | 3) {
                self.gap();
            }
            let mut n = 0;
            while n < self.k.dials.inputs && !self.done && !self.ending {
                if !self.input() {
                    break;
                }
                busy = true;
                n += 1;
                self.stepped = 0;
                self.line();
                if (self.asked.waits() || self.k.saves.any()) && clock::steady_ns() >= self.share {
                    self.piece();
                }
            }
            // Work, not a tick alone, lets the next idle spin.
            self.worked |= busy;
            busy |= self.tick() | early;
            self.give_wake(busy);
            if !busy && !self.done {
                self.idle(seen);
            }
        }
    }

    /// Under `group`, a clean stop's last pass (spec/SHELL.md 2.15): what
    /// the hub put on the line queue before the stop, since the front's
    /// last records and a close's hand-offs never wait for an answer; then
    /// every item of both inboxes, the asks a pause holds too, since the
    /// links read no more and another thread's tape may hold the other
    /// part of a frame. A thread found gone ends nothing here: it stopped
    /// before this one.
    fn last(&mut self) {
        if self.k.group.is_none() {
            return;
        }
        self.leaving = true;
        self.line();
        while !self.done && self.input() {
            self.stepped = 0;
        }
    }

    /// Step 1: everything the returns hold, the line looked at after each
    /// (SHELL 2.2: a long pass gathers many); under `shared`, of the
    /// restores' steps the next one alone, and of the saves' ([`Run::piece`]).
    fn returns(&mut self) -> bool {
        let mut any = false;
        while self.said() {
            any = true;
            self.line();
        }
        any |= self.unhold();
        while let Some(d) = self.take(|k| k.store.done.try_recv()) {
            any = true;
            match d {
                Ok(Stored::Id(resource, form, id)) => self.step(Input::Read, NodeIn::Store { resource, form, id }),
                Ok(Stored::Holder(resource, address)) => {
                    self.step(Input::Read, NodeIn::Hand(Hand::Holder { resource, address: &address }));
                }
                Err(h) => self.halt(h),
            }
            self.line();
        }
        while let Some(a) = self.take(|k| k.answers.try_recv()) {
            any = true;
            // A loss the journal told before this answer was made is
            // stepped first (`reader.rs`).
            while self.said() {}
            match a {
                ReadAnswer::Restore(r, mut steps) => {
                    if steps.is_empty() {
                        // Its table is not held here, and may have been lost
                        // while no copy of it was open: no copy starts.
                        self.lost(Input::Read, self.node.held(&r.resource), "");
                        steps.push(Step::Boot(r.named(), Piece::NONE));
                    }
                    self.asked.answer(steps);
                    self.read_ahead();
                }
                ReadAnswer::Next(steps) => {
                    self.asked.answer(steps);
                    self.read_ahead();
                }
                ReadAnswer::Run(run) => {
                    self.asked.read(run.map(|r| *r));
                    self.read_ahead();
                }
                ReadAnswer::Back(b, read) => {
                    self.step(Input::Read, NodeIn::Back { group: b.group, rows: &read.rows });
                }
                ReadAnswer::Log(a, read) => self.fed(a, read),
                // One asked before its table was lost went with the copy that
                // asked, whether or not the table is held again.
                ReadAnswer::Short(b, _) if !self.node.reads_back(&b) => {}
                ReadAnswer::Lost((name, group, address)) => {
                    self.lost(Input::Read, self.node.resource(&name, group), &address);
                }
                ReadAnswer::Short(_, r) | ReadAnswer::Failed(r) => self.halt(Halt::Refused(r)),
            }
            self.line();
        }
        while let Some(d) = self.take(|k| k.saves.done.try_recv()) {
            any = true;
            match d {
                Done::Wrote(bytes) => self.k.saves.written(bytes),
                Done::Saved(group, index, term) => self.step(Input::Read, NodeIn::Saved { group, index, term }),
                Done::Filled(r) => self.ask_reader(ReadAsk::Restore(r, self.chain)),
            }
        }
        while self.piece() {
            any = true;
            if self.k.group.as_ref().is_some_and(|g| g.shared) || !self.asked.waits() {
                break;
            }
        }
        while let Some(Returned::Sent { link, count }) = self.take(|k| k.returns.try_recv()) {
            any = true;
            self.step(Input::Sent, NodeIn::Sent { link, count });
            self.line();
        }
        if self.k.early && self.planted > self.mark {
            // The plant: rows are called durable as they go out.
            let m = self.planted;
            self.chain = self.chain.max(m);
            self.durable(m);
            any = true;
        }
        any
    }

    /// What the journal said next, if anything.
    fn said(&mut self) -> bool {
        let Some(s) = self.take(|k| k.said.try_recv()) else { return false };
        match s {
            Said::Mark(m) => {
                if let Some(own) = take_mark(self.k.thread, &m, &mut self.chain) {
                    self.durable(own);
                }
            }
            // A look is told as the last mark again (SHAPES 10.4, kind 4).
            Said::Looked => self.step(Input::Mark, NodeIn::Durable { chain: self.mark }),
            Said::Save(group) => self.k.saves.ask(group),
            Said::Lost((name, group, address)) => self.lost(Input::Mark, self.node.resource(&name, group), &address),
            // A post rides with the marks, and is timed as one.
            Said::Free(f) => self.step(
                Input::Mark,
                NodeIn::Free { free: f.free, written: f.written, reserve: f.reserve, threads: f.threads, room: f.room },
            ),
            Said::Stop(stop) => self.halt(Halt::Refused(stopped(stop))),
        }
        true
    }

    /// The table of the open resource `resource`, if it is open here, is
    /// lost, the live server at `address` its holder, `""` for none.
    fn lost(&mut self, by: Input, resource: Option<u64>, address: &str) {
        let Some(resource) = resource else { return };
        self.untake(resource);
        self.step(by, NodeIn::Hand(Hand::Holder { resource, address }));
        self.unled(resource);
    }

    /// A durable mark, `m` this thread's own number: Node hears it, and the
    /// restores it covers go to the reader, which reads to the stream's
    /// mark (`self.chain`, which [`take_mark`] raised).
    fn durable(&mut self, m: u64) {
        if m <= self.mark {
            return;
        }
        self.mark = m;
        self.k.stats.mark.store(m, Ordering::Release);
        self.step(Input::Mark, NodeIn::Durable { chain: m });
    }

    /// The asks whose rows are flushed go out, once all the journal said was
    /// heard: a hold lost before rows came for its group is then known to be.
    /// Whether any did.
    fn unhold(&mut self) -> bool {
        let n = self.held.partition_point(|h| h.0 <= self.mark);
        let out: Vec<Held> = self.held.drain(..n).map(|(_, h)| h).collect();
        out.into_iter().for_each(|h| self.unheld(h));
        n > 0
    }

    /// An ask whose thread's rows are flushed goes out.
    fn unheld(&mut self, h: Held) {
        match h {
            Held::Restore(r) => {
                let chain = self.chain;
                self.ask_reader(ReadAsk::Restore(r, chain));
            }
            Held::Store(a) => self.ask_store(a),
            Held::Take(group, index, hard, r) => self.k.saves.take(group, index, hard, self.chain, r, &self.k.bell),
        }
    }

    /// Asks that wait for every row this thread handed out to be flushed. What
    /// takes rows that came waits for what the journal said before, too.
    fn once_flushed(&mut self, h: Held) {
        if self.handed <= self.mark {
            return match h {
                Held::Take(..) => self.held.push_back((self.handed, h)),
                h => self.unheld(h),
            };
        }
        // Rows that asked no flush get their mark by an empty buffer that
        // asks one.
        let b = Buffer { thread: self.k.thread, flush: true, room: self.room, ..Buffer::default() };
        if self.k.journal.try_send(b).is_err() {
            self.gone();
        }
        self.k.stats.held.fetch_add(1, Ordering::Relaxed);
        self.held.push_back((self.handed, h));
    }

    /// Step 2: under `one`, a line call, if one waits: one step, its
    /// answer back. Under `group`, the whole line queue, each item in turn
    /// (spec/SHELL.md 2.15).
    fn line(&mut self) -> bool {
        if self.faulted {
            return false;
        }
        if self.k.group.is_none() {
            return match self.take(|k| k.line.try_recv()) {
                Some(Lined::Call(p)) => {
                    self.call(p);
                    true
                }
                Some(other) => panic!("io: {other:?} on the line queue of a thread under `one`"),
                None => {
                    self.looked = self.k.stats.steps.load(Ordering::Relaxed);
                    false
                }
            };
        }
        let mut any = false;
        while !self.faulted && !self.done {
            let Some(item) = self.next_lined() else {
                self.looked = self.k.stats.steps.load(Ordering::Relaxed);
                break;
            };
            // A record is no work: nothing follows it that a spin would
            // meet sooner.
            any |= !matches!(item, Lined::Records(_));
            self.lined(item);
        }
        any
    }

    /// The next item of the line queue; when it is empty, on the front, the
    /// records left there stepped first, since they are behind every item
    /// before.
    fn next_lined(&mut self) -> Option<Lined> {
        let item = self.take(|k| k.line.try_recv());
        if item.is_some() || self.faulted {
            return item;
        }
        let left = self.k.group.as_ref()?.downs.as_ref()?.left.clone();
        let mut records = std::mem::take(&mut self.records);
        let item = left.behind(&mut records, || self.take(|k| k.line.try_recv()));
        self.recorded(&records);
        self.records = records;
        item
    }

    /// The front's steps of the records `left`, each counted for the hub.
    /// What a call gave is no input: it goes on the tape as it came.
    fn recorded(&mut self, left: &[u8]) {
        for (call, input, threads) in Records(left) {
            if self.faulted {
                return;
            }
            if call == 0 {
                self.k.tape.buf.extend_from_slice(input);
                continue;
            }
            self.step(Input::Line, NodeIn::Called { call, input, threads });
            if let Some(d) = self.k.group.as_ref().and_then(|g| g.downs.as_ref()) {
                d.record();
            }
        }
    }

    /// One item of the line queue under `group`.
    fn lined(&mut self, item: Lined) {
        match item {
            Lined::Call(p) => self.call(p),
            Lined::Hand(bytes) => self.hand_in(&bytes),
            Lined::Records(left) => self.recorded(&left),
            Lined::Arrived(a) => self.arrived(Input::Member, a),
            Lined::Peer { thread, lane } => {
                self.peers.insert(thread, lane);
            }
            Lined::Route { resource, threads, first } => {
                self.routes.insert(resource, threads);
                self.k.stats.routes.store(self.routes.len() as u64, Ordering::Relaxed);
                if first {
                    self.first = resource;
                }
            }
            Lined::Unroute { resource } => {
                self.routes.remove(&resource);
                self.k.stats.routes.store(self.routes.len() as u64, Ordering::Relaxed);
                // Its close is stepped: a lapse of it still between its
                // phases is never applied.
                if let Some(g) = &self.k.group {
                    g.relay.closed(self.k.thread, resource);
                }
            }
        }
    }

    /// A hand-off's kind 23 body, stepped. One that does not read is the
    /// sender's fault: `io` made it, or a Node did.
    fn hand_in(&mut self, bytes: &[u8]) {
        let mut keys = wire::Keys::new();
        let h = wire::tape::read_hand(bytes, &mut keys).expect("io: a hand-off that does not read");
        self.untaken &= h != Hand::Taken;
        self.step(Input::Line, NodeIn::Hand(h));
    }

    /// One line call: one step, its answer back.
    fn call(&mut self, p: Posted) {
        let Posted { mut call, from } = p;
        let opens = matches!(call, Call::Open { .. });
        let waited = self.k.stats.steps.load(Ordering::Relaxed).saturating_sub(self.looked);
        self.k.stats.call_wait.fetch_max(waited, Ordering::Relaxed);
        self.step(Input::Line, NodeIn::Line(call.line()));
        let (room, buf) = call.back();
        let line = self.out.line;
        if opens && line > 0 && !self.opened.contains(&line) {
            // An open's answer under `one` is its resource's number, kept
            // for the meter's records.
            self.opened.push(line);
        }
        let Some(from) = from else { return };
        // A call Node faulted on has no answer: the process stops.
        if !self.faulted {
            // The caller is gone only when the process stops.
            let thread = self.k.thread;
            let _ = self.k.answered.give(Answer { line, room, buf, thread });
        }
        from.unpark();
    }

    /// Step 5: one input, the one taken ahead or the next of the inboxes,
    /// with the next taken ahead. When one is, the loop holds the step's
    /// seal, at most `hold` in a row: the input taken ahead is always the
    /// next stepped, so the step after a held one seals (spec/SHELL.md
    /// 2.2). Whether one was stepped.
    fn input(&mut self) -> bool {
        let Some((member, a)) = self.ahead.take().or_else(|| self.next_in()) else {
            return false;
        };
        // Under `group` what the hub queued before the item's route (a
        // reopen's form 10 among it) is stepped before the item, though it
        // came after this pass's line read (spec/SHELL.md 2.15).
        if self.k.group.is_some() {
            self.line();
            if self.done {
                return true;
            }
        }
        self.ahead = self.next_in();
        if self.ahead.is_some() && self.in_row < self.k.dials.hold && !self.faulted {
            self.in_row += 1;
            self.node.hold(&mut self.k.tape);
        } else {
            self.in_row = 0;
        }
        self.arrived(if member { Input::Member } else { Input::Client }, a);
        true
    }

    /// The next item of the member inbox and the ask inbox in turn, the ask
    /// inbox only when it is not paused or at the last pass, and whether it
    /// is a member's.
    fn next_in(&mut self) -> Option<(bool, Arrived)> {
        let order = if self.member_first { [true, false] } else { [false, true] };
        self.member_first = !self.member_first;
        for member in order {
            if !member && self.paused.is_some() && !self.leaving {
                continue;
            }
            let got = if member { self.take(|k| k.members.try_recv()) } else { self.take(|k| k.asks.try_recv()) };
            if let Some(a) = got {
                if !member {
                    self.k.stats.asks.fetch_add(1, Ordering::Relaxed);
                }
                return Some((member, a));
            }
        }
        None
    }

    fn arrived(&mut self, input: Input, a: Arrived) {
        match a {
            Arrived::Up { link, hello } => {
                if let Err(r) = if input == Input::Member { self.k.kept.hello(&hello) } else { Ok(()) } {
                    self.halt(Halt::Refused(r));
                    return;
                }
                self.step(input, NodeIn::LinkUp { link, hello: &hello });
            }
            Arrived::Down { link } => {
                self.step(input, NodeIn::LinkDown { link });
                // The front's down, told to the hub after its step.
                if let Some(d) = self.k.group.as_ref().and_then(|g| g.downs.as_ref()) {
                    d.down(link);
                }
            }
            Arrived::Part { link, list, frame, mut parts } => {
                if let (Input::Client, Some(m)) = (input, &self.k.meter) {
                    meter::add(&m.frames, 1);
                    // The asks at this thread's places alone: the parts are
                    // the whole frame's.
                    let ask = |i: u64| {
                        usize::try_from(i).ok().and_then(|i| parts.messages.get(i)).is_some_and(|p| p.ask.is_some())
                    };
                    meter::add(&m.asks, wire::tape::rising(&list).filter(|&i| ask(i)).count() as u64);
                }
                // The link thread's parts: no frame is read again here
                // (spec/SHELL.md 2.15).
                self.guarded(input, |node, tape, out| node.step_part(link, &list, &frame, &mut parts, tape, out));
            }
            Arrived::Hand(bytes) => self.hand_in(&bytes),
            Arrived::Frame { link, frame, mut parts } => {
                if let (Input::Client, Some(m)) = (input, &self.k.meter) {
                    meter::add(&m.frames, 1);
                    meter::add(&m.asks, parts.messages.iter().filter(|p| p.ask.is_some()).count() as u64);
                }
                self.guarded(input, |node, tape, out| node.step_frame(link, &frame, &mut parts, tape, out));
            }
        }
    }

    /// Step 4: a tick, when one is due; and the lease's touch when this
    /// loop makes it. The next falls `tick_ns` later, or later still for a
    /// thread whose copies are all quiet ([`Run::until`]).
    fn tick(&mut self) -> bool {
        let now = clock::steady_ns();
        if now < self.tick_at {
            return false;
        }
        self.plain = now + self.k.dials.tick_ns;
        self.tick_at = self.plain;
        self.step(Input::Tick, NodeIn::Tick { steady_ns: now, wall_ms: clock::wall_ms() });
        // A quiet thread's tape goes to its writer by its age (2.15).
        if !self.faulted && self.k.writer.aged(&mut self.k.tape.buf, now).is_err() {
            self.halt(Halt::Unnamed("a thread the kernel thread hands work to has stopped".into()));
        }
        self.k.stats.ticks.fetch_add(1, Ordering::Release);
        self.publish();
        // `dir-lease.7`'s off form under `group`: the front touches only
        // once every kernel thread has ticked since.
        let all = match self.k.group.as_mut().and_then(|g| g.ticked.as_mut()) {
            Some(f) => self.k.touch.as_ref().is_some_and(|t| now >= self.touched + t.period_ns()) && f(),
            None => true,
        };
        if let (Some(t), true) = (&self.k.touch, all) {
            if now >= self.touched + t.period_ns() {
                self.touched = now;
                if let Err(r) = t.touch() {
                    self.halt(Halt::Refused(r));
                }
            }
        }
        if self.tick_at == self.plain {
            self.tick_at = self.until();
        }
        true
    }

    /// When a thread next ticks (spec/HEAL.md 2.9, "A thread's turns and
    /// its park"): at the dial's tick, or, once Node's copies are all
    /// quiet, at the earliest of Node's `idle_until`, the tape's age and
    /// the lease's touch, never sooner than the dial's; at the dial's
    /// always, once a block was counted.
    fn until(&self) -> u64 {
        if self.late_seen || self.faulted {
            return self.plain;
        }
        let Some(ms) = self.node.idle_until() else { return self.plain };
        let mut at = ms.saturating_mul(1_000_000);
        if let Some(due) = self.k.writer.age_due() {
            at = at.min(due);
        }
        if let Some(t) = &self.k.touch {
            at = at.min(self.touched.saturating_add(t.period_ns()));
        }
        at.max(self.plain)
    }

    /// One step, then its effects; `kind` is its input.
    fn step(&mut self, kind: Input, input: NodeIn<'_>) {
        if matches!(input, NodeIn::Boot { .. } | NodeIn::Load { .. }) {
            self.stepped += 1;
            self.k.stats.pieces.fetch_max(self.stepped, Ordering::Relaxed);
        }
        self.guarded(kind, |node, tape, out| node.step(input, tape, out));
    }

    /// One step inside the catch (SHELL 2.9), then its effects; a panic is
    /// a kernel fault. A faulted Node is never stepped again, so the
    /// unwind's broken state is never seen.
    fn guarded(&mut self, kind: Input, f: impl FnOnce(&mut Node, &mut Tape, &mut NodeOut)) {
        if self.faulted {
            return;
        }
        let from = self.k.steps.as_ref().map(|_| clock::steady_ns());
        let metered = self.k.meter.as_ref().map(|_| (clock::steady_ns(), self.k.tape.buf.len()));
        let (node, tape, out) = (&mut self.node, &mut self.k.tape, &mut self.out);
        if kind != Input::Tick {
            self.k.writer.more();
        }
        match panic::catch_unwind(AssertUnwindSafe(|| f(node, tape, out))) {
            Ok(()) => match metered {
                None => self.after(),
                Some((t0, len)) => self.after_metered(kind, t0, len),
            },
            Err(p) => self.fault(&*p),
        }
        if let (Some(from), Some(s)) = (from, &self.k.steps) {
            s.add(kind, clock::steady_ns().saturating_sub(from));
        }
    }

    /// With the meter on: the step from `t0` counted, its effects counted
    /// and timed, and the entries applied (SHELL 5.5, "PERF-09's look").
    /// `len` is the tape's length before the step.
    fn after_metered(&mut self, kind: Input, t0: u64, len: usize) {
        let t1 = clock::steady_ns();
        self.count_out(len);
        let t2 = clock::steady_ns();
        self.after();
        let t3 = clock::steady_ns();
        let Some(m) = self.k.meter.clone() else { return };
        m.stepped(kind, t1.saturating_sub(t0), t3.saturating_sub(t2));
        if self.faulted || self.done {
            return;
        }
        // Every group's entries, not the lowest resource's alone
        // (spec/SHELL.md 2.15).
        let now = self.node.entries();
        let rise = now.saturating_sub(self.applied);
        if rise > 0 {
            meter::add(&m.applied, rise);
            meter::add(&m.applying, 1);
        }
        self.applied = now;
    }

    /// A step's effects (step 5), each through its port.
    fn after(&mut self) {
        self.k.stats.steps.fetch_add(1, Ordering::Relaxed);
        // The tape's buffer goes to its writer once it holds the dial's
        // bytes.
        let mut gone = self.k.writer.after(&mut self.k.tape.buf).is_err();
        let room = self.node.snapshot_room();
        if !self.out.rows.is_empty() || self.out.flush || !self.out.looks.is_empty() || room != self.room {
            self.room = room;
            let rows = std::mem::take(&mut self.out.rows);
            let looks = std::mem::take(&mut self.out.looks);
            self.handed = rows.last().map_or(self.handed, |r| r.chain);
            if self.k.early {
                if let Some(last) = rows.last() {
                    self.planted = self.planted.max(last.chain);
                }
            }
            let b = Buffer { thread: self.k.thread, rows, flush: self.out.flush, looks, room };
            gone |= self.k.journal.try_send(b).is_err();
        }
        // Under `group` each frame names its thread, whose `Sent` it is,
        // and a client link's may be joined.
        let grouped = self.k.group.is_some();
        let thread = self.k.thread;
        for (link, bytes) in self.out.frames.drain(..) {
            let frame = Outgoing::whole(bytes);
            let out = if grouped { Out::Sealed { thread, link, frame } } else { Out::Frame { link, frame } };
            gone |= self.k.links.try_send(out).is_err();
        }
        for (link, code) in self.out.closed.drain(..) {
            gone |= self.k.links.try_send(Out::Close { link, code }).is_err();
        }
        let backs = std::mem::take(&mut self.out.backs);
        for b in backs {
            self.k.stats.backs.fetch_add(1, Ordering::Relaxed);
            let chain = self.chain;
            self.ask_reader(ReadAsk::Back(b, chain));
        }
        if !self.logs.is_empty() || self.node.feeds().next().is_some() {
            self.ask_logs();
        }
        for a in std::mem::take(&mut self.out.stores) {
            // A table open here was lost, and is asked for again, or is given.
            let lost = a.form == GIVE || a.form == WRITE && self.node.id(a.resource).is_some();
            match rule!("dir-lease.16/place", lost, off = false) {
                true => self.once_flushed(Held::Store(a)),
                false => self.ask_store(a),
            }
        }
        self.restores();
        if !self.out.hands.is_empty() {
            let hands = std::mem::take(&mut self.out.hands);
            for (to, bytes) in hands {
                gone |= self.hand_out(to, bytes);
            }
        }
        // The registers this step applied, to every other thread as form
        // 24, after the step's other hand-offs (`presence-rows.5`).
        if !self.node.registers().is_empty() {
            if let Some(g) = &self.k.group {
                g.relay.registered(self.k.thread, self.node.registers());
            }
        }
        self.owed |= self.out.wake;
        // A step that woke a quiet copy ends a park past a tick.
        if self.tick_at > self.plain {
            self.tick_at = self.until();
        }
        // A held picture's walk stopped at the step's bound: a tick is due
        // at once, so the walk goes on at this pass and not at the next
        // input (client/DESIGN.md 2.10; SHELL 2.2).
        if self.node.walk_owed() {
            self.tick_at = 0;
        }
        if gone {
            self.gone();
        }
        self.pressure();
    }

    /// A thread this one hands work to has stopped.
    fn gone(&mut self) {
        self.halt(Halt::Unnamed("a thread the kernel thread hands work to has stopped".into()));
    }

    /// One hand-off out: on its thread's line queue; forms 2, 3 and 7 by
    /// the lapse's relay; or form 9 back to its link's thread behind the
    /// frames sealed before it. A thread that has ended takes none.
    /// Whether the links' queue is gone.
    fn hand_out(&mut self, to: HandTo, bytes: Vec<u8>) -> bool {
        let me = self.k.thread;
        match to {
            HandTo::Group { resource, group } => {
                let t = self.routes.get(&resource).and_then(|r| r.get(usize::from(group))).copied();
                if let Some(lane) = t.and_then(|t| self.peers.get(&t)) {
                    let _ = lane.give(Lined::Hand(bytes));
                }
            }
            HandTo::Others { resource, group } => {
                // The thread of the resource's other group stepped the same
                // for itself; a shared one holds other resources' groups
                // too, so it is told (spec/SHELL.md 2.15).
                let shared = self.k.group.as_ref().is_some_and(|g| g.shared);
                let other = self.routes.get(&resource).and_then(|r| r.get(usize::from(1 - group.min(1)))).copied();
                let other = other.filter(|_| !shared);
                if let Some(g) = &self.k.group {
                    g.relay.others(me, other, &bytes);
                }
            }
            HandTo::Io => {
                let mut keys = wire::Keys::new();
                match wire::tape::read_hand(&bytes, &mut keys) {
                    Ok(Hand::Dropped { link, sub }) => {
                        return self.k.links.try_send(Out::Dropped { link, sub }).is_err();
                    }
                    Ok(Hand::Held { resource, sessions }) => {
                        if let Some(g) = &self.k.group {
                            g.relay.holds(me, resource, sessions, &bytes);
                        }
                    }
                    h => panic!("io: a step hands `io` {h:?}"),
                }
            }
        }
        false
    }

    /// Asks the store thread, for group 0 but where this thread's lost one
    /// is asked for again.
    fn ask_store(&mut self, ask: StoreAsk) {
        let group = u16::from(self.node.resource(&ask.name, 0).is_none() && self.node.resource(&ask.name, 1).is_some());
        if !self.k.store.ask(ask, (group, self.chain), &self.k.bell) {
            self.gone();
        }
    }

    /// Each feed of the log Node holds that waits for entries and whose
    /// reader takes more, asked of the reader once (spec/LOG.md picks 5 and
    /// 8); one the journal did not hold, again once the stream's mark has
    /// moved.
    fn ask_logs(&mut self) {
        let (node, chain, mut asks) = (&self.node, self.chain, Vec::new());
        self.logs.retain(|(a, at)| at.is_none() || node.feeds().any(|f| (f.link, f.sub) == (a.link, a.sub)));
        let takes = |f: &&Feed| node.flow().takes_log(kernel::flow::LinkId { no: f.link, local: f.link == 0 }, f.sub);
        for f in node.feeds().filter(|f| f.owed || f.next.is_some_and(|n| n < f.to)).filter(takes) {
            match self.logs.iter().find(|(a, _)| (a.link, a.sub) == (f.link, f.sub)) {
                Some((_, None)) => continue,
                Some((a, Some(at))) if a == f && *at >= chain => continue,
                _ => {}
            }
            if let Some(resource) = node.id(f.resource) {
                asks.push(LogAsk { feed: *f, group: Group { resource, group: f.group } });
            }
        }
        for a in asks {
            self.logs.retain(|(f, _)| (f.link, f.sub) != (a.feed.link, a.feed.sub));
            self.logs.push((a.feed, None));
            self.ask_reader(ReadAsk::Log(a, chain));
        }
    }

    /// A piece of a group's log for a feed, each entry stepped as kind 21's
    /// form 2, after its form 1 when the feed owes one, or the log begins past
    /// what it asked, whose first index is the first fed (spec/LOG.md pick 5).
    /// It goes while the feed takes the
    /// next index as at the ask, though the ring has dropped more since and
    /// so raised the feed's end; a top part goes for the end it was read to
    /// alone. A feed Node changed since is asked again.
    fn fed(&mut self, a: LogAsk, read: Option<BackRead>) {
        let (link, sub) = (a.feed.link, a.feed.sub);
        let held = |n: &Node| n.feeds().find(|f| (f.link, f.sub) == (link, sub)).copied();
        let live = held(&self.node)
            .is_some_and(|f| (f.ask, f.next) == (a.feed.ask, a.feed.next) && (f.ask != Ask::Top || f.to == a.feed.to));
        let starts = |r: &BackRead| a.feed.owed || !r.cut.is_empty();
        let read = read.filter(|r| starts(r) || Some(r.first) == a.feed.next);
        if let (true, Some(r)) = (live, &read) {
            if starts(r) {
                self.step(Input::Read, NodeIn::Log { link, sub, read: LogRead::From { first: r.first, cut: &r.cut } });
            }
            for (row, (index, _, batch)) in r.rows.iter().filter_map(|row| Some((row, row.entry()?))) {
                match held(&self.node) {
                    Some(f) if f.ask == a.feed.ask && f.next == Some(index) => {}
                    Some(f) if f.ask == a.feed.ask && f.next.is_some_and(|n| n > index) => continue,
                    _ => break,
                }
                self.step(
                    Input::Read,
                    NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain: row.chain } },
                );
            }
        }
        self.logs.retain(|(f, _)| (f.link, f.sub) != (link, sub));
        if live && read.is_none() {
            self.logs.push((a.feed, Some(self.chain)));
        }
        self.ask_logs();
    }

    fn ask_reader(&mut self, ask: ReadAsk) {
        if self.k.reads.try_send(ask).is_err() {
            self.halt(Halt::Unnamed("the journal reader has stopped".into()));
        }
    }

    /// Back-pressure (SHELL 2.1): the ask inbox pauses while any outbox is
    /// past its cap, until every one is at half its cap or under.
    fn pressure(&mut self) {
        let flushed = self.k.journal.flush().is_ok()
            & self.k.links.flush().is_ok()
            & self.k.reads.flush().is_ok()
            & self.k.writer.flush().is_ok();
        if !flushed {
            self.halt(Halt::Unnamed("a thread the kernel thread hands work to has stopped".into()));
            return;
        }
        match self.paused {
            None => {
                let cause = [self.k.journal.over(), self.k.links.over(), self.k.reads.over(), self.k.writer.over()]
                    .iter()
                    .position(|&o| o);
                if let Some(c) = cause {
                    self.paused = Some((clock::steady_ns(), c));
                    self.k.stats.pauses[c].fetch_add(1, Ordering::Relaxed);
                    self.k.stats.paused.store(true, Ordering::Release);
                }
            }
            Some((since, _)) => {
                if self.k.journal.under_half()
                    && self.k.links.under_half()
                    && self.k.reads.under_half()
                    && self.k.writer.under_half()
                {
                    self.paused = None;
                    let ns = clock::steady_ns().saturating_sub(since);
                    self.k.stats.paused_ns.fetch_add(ns, Ordering::Relaxed);
                    self.k.stats.paused.store(false, Ordering::Release);
                }
            }
        }
    }

    /// The wake (SHELL 2.1): at most one in `wake_gap_ns` while busy, at
    /// once when idle.
    fn give_wake(&mut self, busy: bool) {
        if !self.owed {
            return;
        }
        let now = clock::steady_ns();
        if busy && now < self.woke_at + self.k.dials.wake_gap_ns {
            return;
        }
        // Under `group` the take is made here, ahead, so the hub's take
        // waits for no thread, and the hook gives the wake; the next waits
        // for form 25 (spec/ROWSTORE.md part 2).
        if self.k.group.is_some() {
            if self.untaken {
                return;
            }
            self.owed = false;
            self.woke_at = now;
            self.hand_in(&gather());
            if self.faulted {
                return;
            }
            let made = (std::mem::take(&mut self.out.items), std::mem::take(&mut self.out.cuts));
            self.untaken = true;
            if let Some(g) = &self.k.group {
                // Gone: the hub is gone, and the server with it.
                if g.ahead.give(made).is_ok() {
                    g.hook.woke(&g.woken);
                }
            }
            return;
        }
        self.owed = false;
        self.woke_at = now;
        // Counted before the unpark: the main thread reads the count before
        // it parks, so a wake is never lost and an unpark left over from a
        // line call's answer is never taken for one.
        self.k.stats.wakes.fetch_add(1, Ordering::Release);
        if let Some(w) = &self.k.wake {
            w();
        }
    }

    /// Step 6: with nothing to step, a spin watching what was sent here,
    /// then a park until the next tick or an unpark. Work waits when an
    /// item sent is still untaken; while the ask inbox is paused, only an
    /// item counted after `seen`, the count at the pass's start, since
    /// every other untaken item is an ask the pause holds. The spin runs
    /// to the later of its own length and the wake's window's end, and
    /// only when a pass since the last park stepped more than a tick: a
    /// tick says nothing of work to come (spec/SHELL.md 2.15).
    fn idle(&mut self, seen: u64) {
        self.late_wakes();
        let after = if self.paused.is_some() { seen } else { self.taken };
        let from = clock::steady_ns();
        // Under several threads, a thread whose copies lead no group keeps
        // no wake's window and no spin before a park: its take was made
        // ahead, and the calls that follow a take go to leaders
        // (spec/SHELL.md 2.2, "The spin").
        let spins = self.worked && (self.k.group.is_none() || self.node.leads());
        let until =
            if spins { (from + self.k.dials.spin_ns).max(self.woke_at + self.k.dials.after_wake_ns) } else { from };
        while clock::steady_ns() < until {
            if self.k.bell.sent() > after || self.k.stop.load(Ordering::Acquire) {
                self.spun(from);
                return;
            }
            std::hint::spin_loop();
        }
        self.spun(from);
        self.k.bell.parking();
        let sent = self.k.bell.sent();
        if sent > after {
            let _ = self.k.bell.unparked();
            return;
        }
        let now = clock::steady_ns();
        let ns = self.tick_at.saturating_sub(now).max(1);
        self.worked = false;
        self.k.stats.parks.fetch_add(1, Ordering::Relaxed);
        self.k.stats.owed.fetch_add(u64::from(self.asked.waits()), Ordering::Relaxed);
        thread::park_timeout(Duration::from_nanos(ns));
        let (first, woke) = self.k.bell.unparked();
        if let Some(m) = &self.k.meter {
            meter::add(&m.parks, 1);
            meter::add(&m.park_ns, clock::steady_ns().saturating_sub(now));
        }
        // Items came during the park: each must have its wake, given or
        // about to be (a sender counts and then unparks, a link thread
        // wakes at the end of its pass, and this thread may run late after
        // its timeout). One whose wake came `LATE_NS` or more after its
        // count is late, a block, even when another's wake ended the park.
        // A park that ran out first takes the items at once and judges
        // their wakes now or at a later idle, from the first count or, with
        // none seen, from now.
        let came = self.k.bell.sent();
        if came == sent {
            return;
        }
        let at = clock::steady_ns();
        if self.k.bell.woken() < came {
            if at >= now + ns {
                self.k.stats.lates.fetch_add(1, Ordering::Relaxed);
                let from = if first == NONE { at } else { first };
                self.late = Some(self.late.map_or((came, from), |(c, f)| (c.max(came), f.min(from))));
                self.late_wakes();
            }
        } else if first != NONE && woke != NONE && woke >= first.saturating_add(LATE_NS) {
            self.block();
        }
    }

    /// The test's gap (`Stats::gap`): a hold between the line read and the
    /// inbox take, until the test lets it go or 10 s pass, and at 1 until
    /// the stop comes.
    fn gap(&mut self) {
        let s = Arc::clone(&self.k.stats);
        let through = s.gap.compare_exchange(3, 4, Ordering::AcqRel, Ordering::Acquire).is_ok();
        if !through && s.gap.compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return;
        }
        let held = if through { 4 } else { 2 };
        let until = clock::steady_ns().saturating_add(10_000_000_000);
        while s.gap.load(Ordering::Acquire) == held
            && clock::steady_ns() < until
            && (through || !self.k.stop.load(Ordering::Acquire))
        {
            thread::park_timeout(Duration::from_millis(1));
        }
        s.gap.store(0, Ordering::Release);
    }

    /// With the meter on: the spin begun at `from` is over.
    fn spun(&self, from: u64) {
        if let Some(m) = &self.k.meter {
            meter::add(&m.spin_ns, clock::steady_ns().saturating_sub(from));
        }
    }

    /// Judges a park that ran out while items came: a block once its wakes
    /// are `LATE_NS` late, nothing once they came.
    fn late_wakes(&mut self) {
        if let Some((came, at)) = self.late {
            if self.k.bell.woken() >= came {
                self.late = None;
            } else if clock::steady_ns() >= at + LATE_NS {
                self.late = None;
                self.block();
            }
        }
    }

    /// A block, counted: the thread parks no longer than its tick from now
    /// on (spec/HEAL.md 2.9, "A thread's turns and its park").
    fn block(&mut self) {
        self.k.stats.blocks.fetch_add(1, Ordering::Relaxed);
        self.late_seen = true;
        self.tick_at = self.tick_at.min(self.plain);
    }

    /// One item from a queue in, counted as taken; a queue whose senders
    /// all hung up stops the loop.
    fn take<T>(&mut self, f: impl FnOnce(&mut Kit) -> Result<Option<T>, crate::port::Gone>) -> Option<T> {
        match f(&mut self.k) {
            Ok(Some(item)) => {
                self.taken += 1;
                Some(item)
            }
            Ok(None) => None,
            Err(_) => {
                if !self.k.stop.load(Ordering::Acquire) {
                    self.halt(Halt::Unnamed("a thread that hands the kernel thread work has stopped".into()));
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread takes the marks that name it and no other's, and its own
    /// number and the stream's move apart: the reader's mark, `chain`,
    /// starts at boot's last and rises with each mark. Red when a mark of
    /// another thread is taken, and when the stream's mark is read from
    /// the thread's own number.
    #[test]
    fn a_thread_takes_its_own_marks_and_keeps_the_stream_s_apart() {
        // Thread 2 of a life that booted over 40 rows: own mark 0, chain 40.
        let mut chain = 40;
        let other = Mark { thread: 1, own: 9, chain: 55 };
        assert_eq!(take_mark(2, &other, &mut chain), None, "another thread's mark is not this one's");
        assert_eq!(chain, 40, "nor does it move this thread's reads");
        let mine = Mark { thread: 2, own: 3, chain: 52 };
        assert_eq!(take_mark(2, &mine, &mut chain), Some(3), "its own number");
        assert_eq!(chain, 52, "the stream's mark, a chain number");
        let late = Mark { thread: 2, own: 4, chain: 50 };
        assert_eq!(take_mark(2, &late, &mut chain), Some(4));
        assert_eq!(chain, 52, "the stream's mark never falls");
    }
}
