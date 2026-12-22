//! The kernel thread (spec/SHELL.md 2.1 and 2.2, "As built at H6"): one
//! loop over Node, which never waits but in its one park.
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
//! so no call here can wait, and `io`'s wall holds that this file names
//! no lock, no wait and no channel.
//!
//! The tape (SHELL 2.9, "As built at H7"): after a step whose tape buffer
//! holds the dial's bytes, the buffer goes to the tape writer through its
//! own `PortOut` (`tape.rs`'s `TapeEnd`), and a clean stop puts the last
//! digest on and hands the rest. Node is stepped inside `catch_unwind`: a
//! kernel fault hands the writer the buffer that holds the faulting input
//! and gives it up to a dial's time to write every buffer handed
//! (`input-recorder.5`), then halts `Fault`; Node is never stepped again.
//! A panic anywhere else on this thread (a step's effects, the tick's
//! look at Node, Node's making) is caught at the thread's top and is a
//! fault the same way.
//!
//! Back-pressure: each pass first tries every outbox and judges the pause
//! (and so does each step's end). While any outbox is past its cap, the
//! ask inbox is not read, until every outbox is at half its cap or under;
//! each pause is counted by its cause, with its time; the tape's outbox
//! is the fourth cause. While paused, an ask waiting is no work: the loop
//! parks as when idle, until the next tick or a send counted after its
//! pass began (SHELL 2.2, "H6's review fixes"). The counted block: before it
//! parks the loop sees whether every item sent to it was taken, and does
//! not park if one was not; a park that runs to its timeout while an item
//! came during it, whose sender's unpark has still not come 10 ms later,
//! is a block, counted, and the pin wants 0 (a sender counts and then
//! unparks, so an unpark may land just after the timeout). Every count in
//! `io` is followed by its wake on the same thread, so a block is a wake
//! 10 ms late, not a lost one (spec/SHELL.md 2.15, "HT4's second fix
//! round: the picks", item 4).

use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, Thread};
use std::time::Duration;

use kernel::{HandTo, LineCall, Node, NodeIn, NodeOut, Restore, RowBody, Tape};
use rule::rule;
use wire::tape::{kind_call, put_body, Event, Hand};

use crate::boot::Piece;
use crate::clock;
use crate::hub::Records;
use crate::journal::{Buffer, Mark, Said, Stop};
use crate::lapse::Relay;
use crate::lease::Toucher;
use crate::links::{Arrived, Out, Outgoing, Returned, ToLinks};
use crate::meter::{self, Meter};
use crate::port::{Bell, Lane, PortBack, PortIn, PortOut};
use crate::reader::{Asked, ReadAnswer, ReadAsk};
use crate::room::Room;
use crate::split::{Input, Split, StepTimes};
use crate::tape::TapeEnd;
use crate::wake::Hook;
use crate::Refused;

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
    /// The wake's window (SHELL 2.8, "The hop's cuts, before H8", cut 3):
    /// after it gives a wake the kernel thread does not park before this
    /// many nanoseconds have passed since, its spin running to the window's
    /// end, so the calls the wake brings find it awake: 500 µs, a guess
    /// H11 sets; 0 for none.
    pub after_wake_ns: u64,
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
    };
}

/// How long a wake may come after its item's count before it is counted a
/// block, a late wake: 10 ms, a few of the scheduler's slices on a busy
/// box.
const LATE_NS: u64 = 10_000_000;

/// A line call, owned, as the main thread hands it over (SHELL 2.2, "As
/// built at H6"); SHAPES 10.1's call bytes are H8's. A call that fills a
/// buffer takes the main thread's [`Room`] and gives it back in its
/// answer (SHELL 2.8, "The hop's cuts, before H8", cut 2); any other
/// call's bytes come back too.
#[derive(Debug)]
pub enum Call {
    /// Call 1: a hand-in's bytes.
    HandIn(Vec<u8>),
    /// Call 2: a take, into the room.
    Take(Room),
    /// Call 4: a read of health, into the room (SHELL 2.8, "As built at
    /// H8", pick 7).
    Health(Room),
    /// Call 3: a local link's message.
    Sub {
        /// The local link.
        link: u32,
        /// The message.
        message: Vec<u8>,
    },
    /// Call 6: a read into the room.
    Read {
        /// The resource's number.
        resource: u64,
        /// The read's form.
        form: u8,
        /// Its operands.
        operands: Vec<u8>,
        /// The room.
        room: Room,
    },
    /// Call 7: listening on or off.
    Listen {
        /// The resource's number.
        resource: u64,
        /// On or off.
        on: bool,
        /// The fields listened to.
        fields: Vec<u8>,
    },
    /// Call 8: an open.
    Open {
        /// The resource's name.
        name: String,
        /// Its options.
        options: Vec<u8>,
    },
    /// Call 9: a close.
    Close {
        /// The resource's number.
        resource: u64,
    },
    /// A fresh point.
    Fresh {
        /// The resource's number.
        resource: u64,
    },
}

impl Call {
    /// The call a line event is, one that fills a buffer into `room`; none
    /// for an event that is no call of the line's (a drain among them).
    #[must_use]
    pub fn of(e: &Event<'_>, room: Room) -> Option<Call> {
        Some(match *e {
            Event::HandIn(b) => Call::HandIn(b.to_vec()),
            Event::Take { .. } => Call::Take(room),
            Event::Health { .. } => Call::Health(room),
            Event::Sub { link, message } => Call::Sub { link, message: message.to_vec() },
            Event::Read { resource, form, operands, .. } => {
                Call::Read { resource, form, operands: operands.to_vec(), room }
            }
            Event::Listen { resource, on, fields } => Call::Listen { resource, on, fields: fields.to_vec() },
            Event::Open { name, options } => Call::Open { name: name.into(), options: options.to_vec() },
            Event::Close { resource } => Call::Close { resource },
            Event::Fresh { resource } => Call::Fresh { resource },
            _ => return None,
        })
    }

    /// The call as SHAPES 10.1 draws it: its number and its input.
    #[must_use]
    pub fn drawn(&self) -> (u8, Vec<u8>) {
        let asked = |r: &Room| r.asked() as u64;
        let e = match self {
            Call::HandIn(b) => Event::HandIn(b),
            Call::Take(r) => Event::Take { room: asked(r) },
            Call::Health(r) => Event::Health { room: asked(r) },
            Call::Sub { link, message } => Event::Sub { link: *link, message },
            Call::Read { resource, form, operands, room } => {
                Event::Read { resource: *resource, room: asked(room), form: *form, operands }
            }
            Call::Listen { resource, on, fields } => Event::Listen { resource: *resource, on: *on, fields },
            Call::Open { name, options } => Event::Open { name, options },
            Call::Close { resource } => Event::Close { resource: *resource },
            Call::Fresh { resource } => Event::Fresh { resource: *resource },
        };
        let mut input = Vec::new();
        put_body(&mut input, &e);
        (kind_call(e.kind()).expect("io: a line call's event is of a line kind"), input)
    }

    /// What the call lent: its room, or its bytes.
    #[must_use]
    pub fn back(self) -> (Option<Room>, Vec<u8>) {
        match self {
            Call::Take(room) | Call::Health(room) | Call::Read { room, .. } => (Some(room), Vec::new()),
            Call::HandIn(b)
            | Call::Sub { message: b, .. }
            | Call::Listen { fields: b, .. }
            | Call::Open { options: b, .. } => (None, b),
            Call::Close { .. } | Call::Fresh { .. } => (None, Vec::new()),
        }
    }
}

/// What the kernel thread calls to wake the main thread (SHELL 2.1): an
/// unpark of a thread for `bare` and the tests, a Node-API threadsafe
/// function for the addon (2.8, "As built at H8", pick 5). It never waits.
pub type Wake = Box<dyn Fn() + Send>;

/// A wake that unparks `t`.
#[must_use]
pub fn unpark(t: Thread) -> Wake {
    Box::new(move || t.unpark())
}

/// A line call's answer: what Node gave for it (`NodeOut.line`) and what
/// the call lent: the room, filled from its first byte, for a take or a
/// read, and any other call's own bytes.
#[derive(Debug, Default)]
pub struct Answer {
    /// Node's word for the call: for a take or a read, the bytes filled.
    pub line: u64,
    /// A take's, a read's or a read of health's room, back.
    pub room: Option<Room>,
    /// Any other call's bytes, back.
    pub buf: Vec<u8>,
    /// The hop's split of the call (SHELL 2.8, "The hop's cuts"): all 0
    /// unless the split is on.
    pub split: Split,
    /// Under `group`, a gather's answer: where each kind 7 and 8 entry
    /// starts in `buf`, which holds the items.
    pub cuts: Vec<u64>,
    /// The kernel thread that answered.
    pub thread: u64,
}

/// What a kernel thread's line queue holds (spec/SHELL.md 2.15, as built
/// at HT4, pick 3). Under `one`, line calls alone.
#[derive(Debug)]
pub enum Lined {
    /// A line call, or under `group` a thread's part of one: answered on
    /// the line's answers.
    Call(Posted),
    /// A hand-off's kind 23 body: from the hub (forms 4, 10 and 11) or
    /// from another kernel thread.
    Hand(Vec<u8>),
    /// Form 12, a gather: its items answered on the line's answers, the
    /// thread named unparked.
    Gather(Thread),
    /// The front's records of line calls (kind 24) that come before the
    /// items behind this one, as the hub left them ([`crate::hub::Left`];
    /// as built at HT5, pick 3).
    Records(Vec<u8>),
    /// What a link brought before this thread was made: a link up with
    /// its `HELLO`, a member link's last `PING` frame (pick 7).
    Arrived(Arrived),
    /// Another kernel thread's line queue, by its number: this thread's
    /// hand-offs to it go there.
    Peer {
        /// Its number.
        thread: u64,
        /// Its line queue.
        lane: Lane<Lined>,
    },
    /// A resource's two groups' threads, by its number.
    Route {
        /// The resource's number.
        resource: u64,
        /// Group 0's thread and group 1's.
        threads: [u64; 2],
        /// Whether its name is the first the life opened: its state is
        /// published (spec/SHARED.md pick 30).
        first: bool,
    },
    /// A closed resource out of the table, behind its form 10's close
    /// (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 5
    /// (a)).
    Unroute {
        /// The resource's number.
        resource: u64,
    },
}

/// The process's halt under `group` (pick 12): 0 while running, then
/// [`HALT_KEEP`] when every thread hands its tape before the process stops
/// (a fault), or [`HALT_DROP`] when each drops its tail (any other halt);
/// and how many threads have done so.
#[derive(Debug, Default)]
pub struct Halting {
    /// The state.
    pub state: AtomicU64,
    /// Threads that handed or dropped their tape, or closed it at a stop.
    pub handed: AtomicU64,
}

/// A halt that writes every thread's tape.
pub const HALT_KEEP: u64 = 1;
/// A halt that drops every thread's tail.
pub const HALT_DROP: u64 = 2;

/// What a kernel thread holds under `group` beside its kit.
pub struct Grouped {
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
    /// Whether groups share the threads (spec/SHARED.md): the thread of a
    /// resource's other group may hold more than that group.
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

/// A line call and the thread to unpark with its answer.
#[derive(Debug)]
pub struct Posted {
    /// The call.
    pub call: Call,
    /// The thread that waits for its answer; none under `group` for a part
    /// of a call no answer of which is read (spec/SHELL.md 2.15, as built
    /// at HT5, pick 2).
    pub from: Option<Thread>,
    /// When it was posted, on the steady clock, with the hop's split on; 0
    /// otherwise.
    pub posted_ns: u64,
}

/// Why the loop stopped the process (SHELL 2.2, "As built at H6").
#[derive(Debug)]
pub enum Halt {
    /// A named refusal: `disk-full`, `dir-held`, and since V5-59
    /// `dir-condemned` (the journal's stop after a failed write or flush)
    /// and `journal-unreadable` (a read the journal could not answer).
    Refused(Refused),
    /// A thread of the process gone, a fault with no name (SHELL 2.14):
    /// its sentence.
    Unnamed(String),
    /// A kernel fault (SHELL 2.9, "As built at H7"): a panic in Node's
    /// step, its text. The tape holds the faulting input, unless
    /// `input-recorder.5` is off.
    Fault(String),
}

/// What the loop counts, for tests, `bare`'s lines and the pin's sheet.
#[derive(Debug, Default)]
pub struct Stats {
    /// Steps taken.
    pub steps: AtomicU64,
    /// The loop's passes.
    pub passes: AtomicU64,
    /// Items taken from the ask inbox.
    pub asks: AtomicU64,
    /// Whether the ask inbox is paused now.
    pub paused: AtomicBool,
    /// Parks begun.
    pub parks: AtomicU64,
    /// Blocks: parks that ran out while an item came whose wake was still
    /// not there 10 ms later, a late wake (the pin: 0).
    pub blocks: AtomicU64,
    /// Pauses of the ask inbox, by cause: the journal's outbox, a link
    /// thread's, the reader's, the tape writer's.
    pub pauses: [AtomicU64; 4],
    /// A clean stop's wait for the tape writer is over (SHELL 2.9, "H7's
    /// review fixes", pick 3).
    pub tape_closed: AtomicBool,
    /// A test's plant (SHELL 2.9, "H7's review fixes", pick 2): while set,
    /// the next tick's look at Node panics on the kernel thread, outside
    /// any step. Never set in the product.
    pub plant: AtomicBool,
    /// A test's plant (spec/SHELL.md 2.15, HT4's review fixes, pick 3):
    /// set to 1, the next pass holds between its line read and its inbox
    /// take, the switch at 2, until the test sets it to 0 (at most 10 s)
    /// or the stop comes. Set to 3, the hold (the switch at 4) lasts
    /// through a stop ("HT4's second fix round: the picks", item 1).
    /// Never set in the product.
    pub gap: AtomicU64,
    /// The buffers waiting in the tape's outbox, as the last tick saw them
    /// (SHELL 2.9, "H7's review fixes").
    pub tape_out: AtomicU64,
    /// The pauses' total time, in nanoseconds.
    pub paused_ns: AtomicU64,
    /// The durable mark.
    pub mark: AtomicU64,
    /// Wakes given.
    pub wakes: AtomicU64,
    /// Restores and read-backs asked of the reader.
    pub restores: AtomicU64,
    /// Restores held until the durable mark reaches their last row.
    pub held: AtomicU64,
    /// The most pieces of restores stepped one after another with something
    /// else waiting (spec/SHARED.md pick 28, the pin under `shared`: 1).
    pub pieces: AtomicU64,
    /// Parks with a piece of a restore still to step (the pin: 0).
    pub owed: AtomicU64,
    /// The most steps a line call can have waited: from the loop's last
    /// look that found none to the call's own step.
    pub call_wait: AtomicU64,
    /// Read-backs asked.
    pub backs: AtomicU64,
    /// For each group of the first resource opened, as its copy here
    /// knows it: whether it leads, its term, its commit and its applied
    /// index.
    pub leads: [AtomicBool; 2],
    /// Each group's term.
    pub term: [AtomicU64; 2],
    /// Each group's commit.
    pub commit: [AtomicU64; 2],
    /// Each group's applied index.
    pub applied: [AtomicU64; 2],
    /// With the meter on, the change records this thread's open groups
    /// applied, as the last tick saw them (`Group::records`; spec/SHELL.md
    /// 2.15, as built at HT4, pick 15).
    pub records: AtomicU64,
    /// Ticks stepped.
    pub ticks: AtomicU64,
    /// Under `group`, the resources in this thread's table (spec/SHELL.md
    /// 2.15, "HT4's second fix round: the picks", item 5 (a)).
    pub routes: AtomicU64,
    /// `flow`'s counts as the last tick saw them: batches that joined a
    /// ring, records parts built, and walks again (`flow::Counts`; PERF-11's
    /// "encoded once", spec/SHELL.md 5.5, "PERF-11 on `bare` and `load`").
    pub flow: [AtomicU64; 3],
}

/// The refusal a journal's stop halts the process with.
fn stopped(stop: Stop) -> Refused {
    match stop {
        Stop::Full(r) | Stop::Held(r) => r,
        Stop::Condemned(why) => Refused::dir_condemned(why),
    }
}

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
    /// What a wake calls, if anything: the main thread's (SHELL 2.8, "As
    /// built at H8", pick 5).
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
    /// The hop's split (SHELL 2.8, "The hop's cuts"), a test's switch:
    /// with it each step is timed, by its input, and each line call's
    /// answer tells how its wait was spent. Off in the product.
    pub split: Option<Arc<StepTimes>>,
    /// The meter (SHELL 5.5, "PERF-09's look"), a test's switch: with it
    /// the loop counts its steps, their time and their effects, its spin
    /// and its parks. Off in the product.
    pub meter: Option<Arc<Meter>>,
    /// Under `group`, what the thread holds beside; none under `one`.
    pub group: Option<Grouped>,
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

/// A panic's text.
pub(crate) fn panic_text(p: &(dyn Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no text".into())
}

/// A mark the journal gave, taken by thread `me`: its own number of its last
/// row flushed, when the mark is its own, and the stream's mark `chain`
/// raised to the mark's. A mark of another thread is none of its business:
/// its own number means nothing here, nor does it move this thread's reads
/// (HT2's review fix 2).
fn take_mark(me: u64, m: &Mark, chain: &mut u64) -> Option<u64> {
    if m.thread != me {
        return None;
    }
    *chain = (*chain).max(m.chain);
    Some(m.own)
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
    /// (spec/SHELL.md 2.15, as built at HT2, pick 3).
    chain: u64,
    /// This thread's own number of the last row it handed the journal.
    handed: u64,
    /// Restores waiting for the mark, each with the last row handed out
    /// when it was asked: every row of its group is at or before that one.
    held: VecDeque<(u64, Restore)>,
    /// The restores asked of the reader, whose answers Node takes in the
    /// order asked.
    asked: Asked,
    /// The pieces of the restores read and not yet stepped, in order.
    pieces: VecDeque<Piece>,
    /// How many were stepped since the last other input.
    stepped: u64,
    /// The loop's steps ([`Stats::steps`]) at its last look that found no
    /// line call.
    looked: u64,
    /// Under `shared`: until when the other inputs have their share of the
    /// thread after the last piece, in steady nanoseconds
    /// (spec/SHARED.md pick 28).
    share: u64,
    /// Items taken from every queue in.
    taken: u64,
    /// When the next tick is due, in steady nanoseconds.
    tick_at: u64,
    /// When the lease was last touched by this loop.
    touched: u64,
    /// The ask inbox's pause: when it began and its cause.
    paused: Option<(u64, usize)>,
    /// A wake Node gave and the loop has not given yet.
    owed: bool,
    /// When the last wake was given.
    woke_at: u64,
    /// Whether the member inbox goes first in the next turn.
    member_first: bool,
    /// The last chain number planted durable (`early`).
    planted: u64,
    /// A park that ran out while items came whose wakes had not come: the
    /// sends counted by then, and when it ran out. Judged a block, a late
    /// wake, `LATE_NS` later, never waited for.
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
    /// The split's marks, when it is on.
    marks: Option<Marks>,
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

/// How many of the last steps the split keeps: more than any line call
/// waits behind, since the loop looks at the line after each step.
const RING: usize = 64;

/// The split's marks on the kernel thread (SHELL 2.8, "The hop's cuts",
/// the split's frame).
struct Marks {
    times: Arc<StepTimes>,
    /// The last steps: each one's start, its end and its input.
    ring: [(u64, u64, Input); RING],
    next: usize,
    /// The last park's start and end.
    park: (u64, u64),
}

impl Marks {
    /// A step of `input` from `from` to `to`.
    fn stepped(&mut self, input: Input, from: u64, to: u64) {
        self.times.add(input, to.saturating_sub(from));
        self.ring[self.next % RING] = (from, to, input);
        self.next = self.next.wrapping_add(1);
    }

    /// How the span from `t0` to `t1` was spent: in the last park, and in
    /// each step, whole or in part.
    fn spent(&self, t0: u64, t1: u64) -> Split {
        let over = |(a, b): (u64, u64)| b.min(t1).saturating_sub(a.max(t0));
        let mut s = Split { taken_ns: t1, parked_ns: over(self.park), ..Split::default() };
        for &(from, to, input) in &self.ring {
            let ns = over((from, to));
            if ns > 0 {
                s.behind_ns[input as usize] += ns;
                s.steps += 1;
            }
        }
        s
    }
}

/// Makes Node, then runs the loop over it until `stop` is set or the
/// process is stopped. A panic anywhere on this thread but a step's own
/// catch (Node's making, a step's effects, the tick's look at Node) is a
/// kernel fault as a step's is (SHELL 2.9, "H7's review fixes", pick 2):
/// the tape's buffer handed, the writer waited for, the halt `Fault`.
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
    let marks = k.split.clone().map(|times| Marks { times, ring: [(0, 0, Input::Tick); RING], next: 0, park: (0, 0) });
    let mut r = Run {
        node,
        k,
        out: NodeOut::default(),
        mark,
        chain,
        handed: mark,
        held: VecDeque::new(),
        asked: Asked::default(),
        pieces: VecDeque::new(),
        stepped: 0,
        looked: 0,
        share: 0,
        taken: 0,
        tick_at: 0,
        touched: clock::steady_ns(),
        paused: None,
        owed: false,
        woke_at: 0,
        member_first: true,
        planted: mark,
        late: None,
        done: false,
        ending: false,
        leaving: false,
        worked: false,
        faulted: false,
        marks,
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
        // (spec/SHELL.md 2.15, "The clean stop: the picks", 8 (b)).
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
        // readings handed to it carry them (spec/SHELL.md 2.15, HT4's
        // review fixes, pick 2). Under `one` the loop starts as before.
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
                if !self.pieces.is_empty() && clock::steady_ns() >= self.share {
                    self.piece();
                }
            }
            // Work, not a tick alone, lets the next idle spin.
            self.worked |= busy;
            busy |= self.tick();
            self.give_wake(busy);
            if !busy && !self.done {
                self.idle(seen);
            }
        }
    }

    /// Under `group`, a clean stop's last pass (spec/SHELL.md 2.15, "The
    /// clean stop: the picks", 3): what the hub put on the line queue
    /// before the stop, since the front's last records and a close's
    /// hand-offs never wait for an answer; then every item of both
    /// inboxes, the asks a pause holds too, since the links read no more
    /// and another thread's tape may hold the other part of a frame. A
    /// thread found gone ends nothing here: it stopped before this one.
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
    /// (SHELL 2.2, "H6's review fixes": a long pass gathers many); under
    /// `shared`, of the restores' pieces the next one alone
    /// ([`Run::piece`]).
    fn returns(&mut self) -> bool {
        let mut any = false;
        while let Some(s) = self.take(|k| k.said.try_recv()) {
            any = true;
            match s {
                Said::Mark(m) => {
                    if let Some(own) = take_mark(self.k.thread, &m, &mut self.chain) {
                        self.durable(own);
                    }
                }
                Said::Stop(stop) => self.halt(Halt::Refused(stopped(stop))),
            }
            self.line();
        }
        while let Some(a) = self.take(|k| k.answers.try_recv()) {
            any = true;
            match a {
                ReadAnswer::Restore(r, pieces) => self.pieces.extend(self.asked.answer(&r, pieces)),
                ReadAnswer::Back(b, read) => {
                    let entries: Vec<kernel::input::Entry<'_>> = read
                        .entries
                        .iter()
                        .map(|(index, term, data)| kernel::input::Entry { index: *index, term: *term, data })
                        .collect();
                    let input =
                        NodeIn::Back { group: b.group, first: read.first, entries: &entries, chains: &read.chains };
                    self.step(Input::Read, input);
                }
                ReadAnswer::Failed(r) => self.halt(Halt::Refused(r)),
            }
            self.line();
        }
        while self.piece() {
            any = true;
            if self.k.group.as_ref().is_some_and(|g| g.shared) {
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

    /// The next piece of a restore, if one waits. Under `shared` the other
    /// inputs then have the thread for as long as it took, so a large
    /// resource that opens and the groups beside it each get about half
    /// (spec/SHARED.md pick 28).
    fn piece(&mut self) -> bool {
        let Some(p) = self.pieces.pop_front() else { return false };
        let from = clock::steady_ns();
        self.step(Input::Read, NodeIn::Boot { first: p.first, last: p.last, end: p.end, rows: &p.rows });
        self.line();
        let to = clock::steady_ns();
        self.share = to + to.saturating_sub(from);
        true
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
        while self.held.front().is_some_and(|h| h.0 <= self.mark) {
            if let Some((_, r)) = self.held.pop_front() {
                let chain = self.chain;
                self.ask_reader(ReadAsk::Restore(r, chain));
            }
        }
    }

    /// Step 2: under `one`, a line call, if one waits: one step, its
    /// answer back. Under `group`, the whole line queue, each item in turn
    /// (spec/SHELL.md 2.15, as built at HT4, pick 3).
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
            // meet sooner (as built at HT5, pick 3).
            any |= !matches!(item, Lined::Records(_));
            self.lined(item);
        }
        any
    }

    /// The next item of the line queue; when it is empty, on the front, the
    /// records left there stepped first, since they are behind every item
    /// before (as built at HT5, pick 3).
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
    fn recorded(&mut self, left: &[u8]) {
        for (call, input, threads) in Records(left) {
            if self.faulted {
                return;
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
            Lined::Gather(from) => {
                self.hand_in(&gather());
                let buf = std::mem::take(&mut self.out.items);
                let cuts = std::mem::take(&mut self.out.cuts);
                if !self.faulted {
                    let thread = self.k.thread;
                    let _ = self.k.answered.give(Answer { buf, cuts, thread, ..Answer::default() });
                }
                from.unpark();
            }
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
                // phases is never applied (as built at HT5, pick 7).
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
        self.step(Input::Line, NodeIn::Hand(h));
    }

    /// One line call: one step, its answer back.
    fn call(&mut self, p: Posted) {
        let Posted { call, from, posted_ns } = p;
        let opens = matches!(call, Call::Open { .. });
        let mut split = self.marks.as_ref().map_or_else(Split::default, |m| m.spent(posted_ns, clock::steady_ns()));
        let waited = self.k.stats.steps.load(Ordering::Relaxed).saturating_sub(self.looked);
        self.k.stats.call_wait.fetch_max(waited, Ordering::Relaxed);
        let (buf, room) = match call {
            Call::HandIn(bytes) => {
                self.step(Input::Line, NodeIn::Line(LineCall::HandIn(&bytes)));
                (bytes, None)
            }
            Call::Take(mut room) => {
                self.step(Input::Line, NodeIn::Line(LineCall::Take(room.bytes_mut())));
                (Vec::new(), Some(room))
            }
            Call::Health(mut room) => {
                self.step(Input::Line, NodeIn::Line(LineCall::Health(room.bytes_mut())));
                (Vec::new(), Some(room))
            }
            Call::Sub { link, message } => {
                self.step(Input::Line, NodeIn::Line(LineCall::Sub { link, message: &message }));
                (message, None)
            }
            Call::Read { resource, form, operands, mut room } => {
                self.step(
                    Input::Line,
                    NodeIn::Line(LineCall::Read { resource, form, operands: &operands, buf: room.bytes_mut() }),
                );
                (operands, Some(room))
            }
            Call::Listen { resource, on, fields } => {
                self.step(Input::Line, NodeIn::Line(LineCall::Listen { resource, on, fields: &fields }));
                (fields, None)
            }
            Call::Open { name, options } => {
                self.step(Input::Line, NodeIn::Line(LineCall::Open { name: &name, options: &options }));
                (options, None)
            }
            Call::Close { resource } => {
                self.step(Input::Line, NodeIn::Line(LineCall::Close { resource }));
                (Vec::new(), None)
            }
            Call::Fresh { resource } => {
                self.step(Input::Line, NodeIn::Line(LineCall::Fresh { resource }));
                (Vec::new(), None)
            }
        };
        let line = self.out.line;
        if opens && line > 0 && !self.opened.contains(&line) {
            // An open's answer under `one` is its resource's number, kept
            // for the meter's records.
            self.opened.push(line);
        }
        if self.marks.is_some() {
            split.done_ns = clock::steady_ns();
        }
        let Some(from) = from else { return };
        // A call Node faulted on has no answer: the process stops.
        if !self.faulted {
            // The caller is gone only when the process stops.
            let thread = self.k.thread;
            let _ = self.k.answered.give(Answer { line, room, buf, split, cuts: Vec::new(), thread });
        }
        from.unpark();
    }

    /// Step 3: one input, the member inbox and the ask inbox in turn, the
    /// ask inbox only when it is not paused or at the last pass. Whether
    /// one was stepped.
    fn input(&mut self) -> bool {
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
                // Under `group` what the hub queued before the item's
                // route (a reopen's form 10 among it) is stepped before
                // the item, though it came after this pass's line read
                // (spec/SHELL.md 2.15, HT4's review fixes, pick 3).
                if self.k.group.is_some() {
                    self.line();
                    if self.done {
                        return true;
                    }
                }
                self.arrived(if member { Input::Member } else { Input::Client }, a);
                return true;
            }
        }
        false
    }

    fn arrived(&mut self, input: Input, a: Arrived) {
        match a {
            Arrived::Up { link, hello } => self.step(input, NodeIn::LinkUp { link, hello: &hello }),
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
                }
                // The link thread's parts: no frame is read again here
                // (spec/SHELL.md 2.15, HT4's review fixes, pick 5).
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
    /// loop makes it.
    fn tick(&mut self) -> bool {
        let now = clock::steady_ns();
        if now < self.tick_at {
            return false;
        }
        self.tick_at = now + self.k.dials.tick_ns;
        self.step(Input::Tick, NodeIn::Tick { steady_ns: now, wall_ms: clock::wall_ms() });
        // A quiet thread's tape goes to its writer by its age (2.15, "As
        // built at HT6: the picks", 14).
        if !self.faulted && self.k.writer.aged(&mut self.k.tape.buf, now).is_err() {
            self.halt(Halt::Unnamed("a thread the kernel thread hands work to has stopped".into()));
        }
        self.k.stats.ticks.fetch_add(1, Ordering::Release);
        self.publish();
        // `dir-lease.7`'s off form under `group` (pick 16): the front
        // touches only once every kernel thread has ticked since.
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
        true
    }

    /// Each copy of the first resource, as `bare` and the tests read it.
    fn publish(&mut self) {
        if self.faulted {
            return;
        }
        let s = &self.k.stats;
        assert!(!s.plant.load(Ordering::Acquire), "a planted panic on the kernel thread, outside a step");
        s.tape_out.store(u64::try_from(self.k.writer.waiting()).unwrap_or(u64::MAX), Ordering::Release);
        let c = self.node.flow().counts();
        for (at, n) in s.flow.iter().zip([c.batches, c.parts, c.walks]) {
            at.store(n, Ordering::Release);
        }
        let me = self.k.thread;
        let on_one = self.routes.get(&self.first).copied();
        // Under `group` the groups of the first resource publish on the front's
        // stats, where the one thread's publish.
        let s = match &self.k.group {
            Some(g) if on_one.is_some_and(|t| t.contains(&me)) => &g.front,
            Some(_) => s,
            None => s,
        };
        let publish = |group: u16, v: &kernel::CopyView| {
            let g = usize::from(group);
            s.leads[g].store(v.leads, Ordering::Release);
            s.term[g].store(v.term, Ordering::Release);
            s.commit[g].store(v.commit, Ordering::Release);
            s.applied[g].store(v.applied, Ordering::Release);
        };
        if self.k.group.as_ref().is_some_and(|g| g.shared) {
            // A shared thread holds groups of many resources, of which
            // the first one's alone are published (spec/SHARED.md pick 18).
            for g in (0..2u16).filter(|&g| on_one.is_some_and(|t| t[usize::from(g)] == me)) {
                if let Some(v) = self.node.copy(self.first, g) {
                    publish(g, &v);
                }
            }
        } else {
            let mut first = None;
            for ((resource, group), v) in self.node.copies() {
                if first.is_none_or(|f| f == resource) && group < 2 {
                    first = Some(resource);
                    publish(group, &v);
                }
            }
        }
        // Read by the meter's line alone: with the meter off, not summed
        // (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 5
        // (b)). Each group this thread holds, walked in place: no
        // allocation at a tick (HT4's review fixes, pick 8).
        if self.k.meter.is_none() {
            return;
        }
        let node = &self.node;
        let records = |held: &mut dyn Iterator<Item = (u64, u16)>| -> u64 {
            held.filter_map(|(r, g)| node.group(r, g)).map(|(group, _)| group.records()).sum()
        };
        let records = if self.k.group.is_some() {
            records(
                &mut self
                    .routes
                    .iter()
                    .flat_map(|(&r, t)| (0..2u16).filter(move |&g| t[usize::from(g)] == me).map(move |g| (r, g))),
            )
        } else {
            records(&mut self.opened.iter().flat_map(|&r| [(r, 0), (r, 1)]))
        };
        self.k.stats.records.store(records, Ordering::Release);
    }

    /// One step, then its effects; `kind` is its input as the split
    /// keeps it.
    fn step(&mut self, kind: Input, input: NodeIn<'_>) {
        if matches!(input, NodeIn::Boot { .. }) {
            self.stepped += 1;
            self.k.stats.pieces.fetch_max(self.stepped, Ordering::Relaxed);
        }
        self.guarded(kind, |node, tape, out| node.step(input, tape, out));
    }

    /// One step inside the catch (SHELL 2.9, "As built at H7"), then its
    /// effects; a panic is a kernel fault. A faulted Node is never stepped
    /// again, so the unwind's broken state is never seen.
    fn guarded(&mut self, kind: Input, f: impl FnOnce(&mut Node, &mut Tape, &mut NodeOut)) {
        if self.faulted {
            return;
        }
        let from = self.marks.as_ref().map(|_| clock::steady_ns());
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
        if let (Some(from), Some(m)) = (from, self.marks.as_mut()) {
            m.stepped(kind, from, clock::steady_ns());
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
        // (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item
        // 5 (c)).
        let now = self.node.entries();
        let rise = now.saturating_sub(self.applied);
        if rise > 0 {
            meter::add(&m.applied, rise);
            meter::add(&m.applying, 1);
        }
        self.applied = now;
    }

    /// With the meter on: what a step hands out, counted before its
    /// effects take it.
    fn count_out(&self, len: usize) {
        let Some(m) = &self.k.meter else { return };
        let o = &self.out;
        meter::add(&m.tape, u64::try_from(self.k.tape.buf.len().saturating_sub(len)).unwrap_or(0));
        if !o.rows.is_empty() || o.flush {
            meter::add(&m.buffers, 1);
            meter::add(&m.flush_asks, u64::from(o.flush));
            meter::add(&m.rows, o.rows.len() as u64);
            for r in &o.rows {
                if let RowBody::Entry { batch, .. } = &r.body {
                    meter::add(&m.entries, 1);
                    meter::add(&m.entry_bytes, batch.len() as u64);
                }
            }
        }
        meter::add(&m.sent, o.frames.len() as u64);
        meter::add(&m.sent_bytes, o.frames.iter().map(|(_, f)| f.len() as u64).sum());
    }

    /// A kernel fault (`input-recorder.5`): the buffer that holds the
    /// faulting input handed after every one before it, and the writer
    /// given up to the dial's time to write them all, a park of a
    /// millisecond between looks; then the halt, with the panic's text.
    /// Off, the halt at once, and the tape on disk ends before the fault.
    fn fault(&mut self, p: &(dyn Any + Send)) {
        self.faulted = true;
        let text = panic_text(p);
        rule!("input-recorder.5", {
            if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
                self.wait_writer();
            }
        });
        self.halt(Halt::Fault(text));
    }

    /// The tape's outbox tried until it is empty and the writer has
    /// written every buffer handed, a park of a millisecond between looks,
    /// for at most the dial's time: a writer that died or a disk that hangs
    /// cannot hold a stop for ever.
    fn wait_writer(&mut self) {
        let until = clock::steady_ns().saturating_add(self.k.writer.dials().wait_ns);
        loop {
            match self.k.writer.flush() {
                Ok(true) if self.k.writer.written() => return,
                Ok(_) => {}
                Err(_) => return,
            }
            if clock::steady_ns() >= until {
                return;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    /// The journal's outbox tried until it is empty, a park of a
    /// millisecond between looks, for at most the tape's dial: a clean
    /// stop's tape names no row that never reached the journal (spec/
    /// SHELL.md 2.15, "The clean stop: the picks", 4).
    fn wait_journal(&mut self) {
        let until = clock::steady_ns().saturating_add(self.k.writer.dials().wait_ns);
        while let Ok(false) = self.k.journal.flush() {
            if clock::steady_ns() >= until {
                return;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    /// A clean stop's tape (SHELL 2.9, "As built at H7" and "H7's review
    /// fixes"): the last digest on, the rest handed, and the writer waited
    /// for, as a fault's is. The server stops the writer after this
    /// thread, and the writer writes every buffer it was given.
    fn close_tape(&mut self) {
        self.wait_journal();
        self.k.tape.stop();
        if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
            self.wait_writer();
        }
        self.k.stats.tape_closed.store(true, Ordering::Release);
    }

    /// A step's effects (step 5), each through its port.
    fn after(&mut self) {
        self.k.stats.steps.fetch_add(1, Ordering::Relaxed);
        // The tape's buffer goes to its writer once it holds the dial's
        // bytes.
        let mut gone = self.k.writer.after(&mut self.k.tape.buf).is_err();
        if !self.out.rows.is_empty() || self.out.flush {
            let rows = std::mem::take(&mut self.out.rows);
            self.handed = rows.last().map_or(self.handed, |r| r.chain);
            if self.k.early {
                if let Some(last) = rows.last() {
                    self.planted = self.planted.max(last.chain);
                }
            }
            gone |= self.k.journal.try_send(Buffer { thread: self.k.thread, rows, flush: self.out.flush }).is_err();
        }
        // Under `group` each frame names its thread, whose `Sent` it is
        // (pick 7), and a client link's may be joined (pick 10).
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
        let restores = std::mem::take(&mut self.out.restores);
        for r in restores {
            self.k.stats.restores.fetch_add(1, Ordering::Relaxed);
            if self.handed <= self.mark {
                let chain = self.chain;
                self.ask_reader(ReadAsk::Restore(r, chain));
            } else {
                // H3's rule: rows that asked no flush get their mark by an
                // empty buffer that asks one.
                let b = Buffer { thread: self.k.thread, rows: Vec::new(), flush: true };
                gone |= self.k.journal.try_send(b).is_err();
                self.k.stats.held.fetch_add(1, Ordering::Relaxed);
                self.held.push_back((self.handed, r));
            }
        }
        if !self.out.hands.is_empty() {
            let hands = std::mem::take(&mut self.out.hands);
            for (to, bytes) in hands {
                gone |= self.hand_out(to, bytes);
            }
        }
        self.owed |= self.out.wake;
        // A held picture's walk stopped at the step's bound: a tick is due
        // at once, so the walk goes on at this pass and not at the next
        // input (client/DESIGN.md 2.10, pick 7 as amended; SHELL 2.2).
        if self.node.walk_owed() {
            self.tick_at = 0;
        }
        if gone {
            self.halt(Halt::Unnamed("a thread the kernel thread hands work to has stopped".into()));
        }
        self.pressure();
    }

    /// One hand-off out (pick 5): on its thread's line queue; forms 2, 3
    /// and 7 by the lapse's relay (as built at HT5, pick 7); or form 9 back
    /// to its link's thread behind the frames sealed before it. A thread
    /// that has ended takes none. Whether the links' queue is gone.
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
                // too, so it is told (spec/SHARED.md pick 8).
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

    fn ask_reader(&mut self, ask: ReadAsk) {
        if let ReadAsk::Restore(r, _) = &ask {
            self.asked.ask(r);
        }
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
        self.owed = false;
        self.woke_at = now;
        // Under `group` the hook gives it (pick 11).
        if let Some(g) = &self.k.group {
            g.hook.woke(&g.woken);
            return;
        }
        // Counted before the unpark: the main thread reads the count before
        // it parks, so a wake is never lost and an unpark left over from a
        // line call's answer is never taken for one (H6's review, bug 1).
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
    /// tick says nothing of work to come (spec/SHELL.md 2.15, "HT4's
    /// second fix round: the picks", item 3).
    fn idle(&mut self, seen: u64) {
        self.late_wakes();
        let after = if self.paused.is_some() { seen } else { self.taken };
        let from = clock::steady_ns();
        let until = if self.worked {
            (from + self.k.dials.spin_ns).max(self.woke_at + self.k.dials.after_wake_ns)
        } else {
            from
        };
        while clock::steady_ns() < until {
            if self.k.bell.sent() > after || self.k.stop.load(Ordering::Acquire) {
                self.spun(from);
                return;
            }
            std::hint::spin_loop();
        }
        self.spun(from);
        let sent = self.k.bell.sent();
        if sent > after {
            return;
        }
        let now = clock::steady_ns();
        let ns = self.tick_at.saturating_sub(now).max(1);
        self.worked = false;
        self.k.stats.parks.fetch_add(1, Ordering::Relaxed);
        self.k.stats.owed.fetch_add(u64::from(!self.pieces.is_empty()), Ordering::Relaxed);
        thread::park_timeout(Duration::from_nanos(ns));
        if let Some(m) = self.marks.as_mut() {
            m.park = (now, clock::steady_ns());
        }
        if let Some(m) = &self.k.meter {
            meter::add(&m.parks, 1);
            meter::add(&m.park_ns, clock::steady_ns().saturating_sub(now));
        }
        // A park that ran its whole length while items came: each must
        // have its wake, given or about to be (a sender counts and then
        // unparks, a link thread wakes at the end of its pass, and this
        // thread may run late after its timeout). The items are taken at
        // once; one whose wake has not come `LATE_NS` later is late: a
        // block, judged at a later idle.
        let came = self.k.bell.sent();
        if clock::steady_ns() >= now + ns && came > sent && self.k.bell.woken() < came {
            let at = clock::steady_ns();
            self.late = Some(self.late.map_or((came, at), |(c, a)| (c.max(came), a)));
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
                self.k.stats.blocks.fetch_add(1, Ordering::Relaxed);
                self.late = None;
            }
        }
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

    fn halt(&mut self, h: Halt) {
        // A queue found gone: the journal gives its stop to every thread
        // before it ends, so a stop on the returns names the halt (spec/
        // SHELL.md 2.15, HT4's review fixes, pick 9). With none there and
        // the stop asked, the thread at the queue's other end stopped for
        // it: no halt, and this thread ends as at a clean stop, its tape
        // handed whole ("HT4's second fix round: the picks", item 1).
        let h = match h {
            Halt::Unnamed(why) => match self.stop_said() {
                Some(r) => Halt::Refused(r),
                None if self.k.stop.load(Ordering::Acquire) => {
                    self.ending = true;
                    return;
                }
                None => Halt::Unnamed(why),
            },
            h => h,
        };
        if !self.done {
            if let Some(g) = &self.k.group {
                // Under `group` the first thread to halt halts them all
                // (pick 12); a later one follows it.
                let state = if matches!(h, Halt::Fault(_)) { HALT_KEEP } else { HALT_DROP };
                if g.halting.state.compare_exchange(0, state, Ordering::AcqRel, Ordering::Acquire).is_err() {
                    self.follow_halt();
                    return;
                }
            }
            self.done = true;
            // A fault wrote its tape; any other halt that is no clean stop
            // drops the tail, counted (SHELL 2.9, "H7's review fixes").
            if !matches!(h, Halt::Fault(_)) {
                self.k.writer.drop_tail(&mut self.k.tape.buf);
            }
            (self.k.halt)(h);
        }
    }

    /// At a fault, the records of line calls left on the front's queue
    /// stepped before its tape goes, so the call that faulted another
    /// thread is on it (spec/SHELL.md 2.15, as built at HT5, pick 3).
    fn records(&mut self) {
        while self.k.thread == kernel::hub::FRONT {
            match self.next_lined() {
                Some(r @ Lined::Records(_)) => self.lined(r),
                Some(_) => {}
                None => return,
            }
        }
    }

    /// A stop the journal gave, waiting on the returns: its refusal. The
    /// marks before it are dropped, since the thread halts.
    fn stop_said(&mut self) -> Option<Refused> {
        while let Ok(Some(s)) = self.k.said.try_recv() {
            if let Said::Stop(stop) = s {
                return Some(stopped(stop));
            }
        }
        None
    }

    /// Another kernel thread halted the process (pick 12): this one hands
    /// its tape's buffer and waits for the writer, as a fault does, or
    /// drops its tail as the halt says; then it ends and is counted.
    fn follow_halt(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        let Some(g) = &self.k.group else { return };
        let halting = Arc::clone(&g.halting);
        if halting.state.load(Ordering::Acquire) == HALT_KEEP {
            rule!("input-recorder.5", {
                self.records();
                if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
                    self.wait_writer();
                }
            });
        } else {
            self.k.writer.drop_tail(&mut self.k.tape.buf);
        }
        halting.handed.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HT2's review fix 2: a thread takes the marks that name it and no
    /// other's, and its own number and the stream's move apart: the reader's
    /// mark, `chain`, starts at boot's last and rises with each mark.
    /// Red when a mark of another thread is taken, and when the stream's
    /// mark is read from the thread's own number.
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
