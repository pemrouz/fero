//! The journal thread (spec/SHELL.md 2.3 and 2.5): `journal.1`, `.2`,
//! `.6`, `.7` and `.12`, and `dir-lease.8`'s look.
//!
//! One thread a process writes the journal, one stream (`.1`). It takes a
//! [`Buffer`] a step, Node's rows and the step's "flush", on a queue it
//! reads with `try_recv` and a park, and it gives on a queue of its own the
//! durable mark, the last chain number a flush covers, or a [`Stop`].
//!
//! **Chain numbers** (spec/SHELL.md 2.15). A buffer names its kernel
//! thread. Each Node numbers its own rows; the journal thread gives each
//! row its chain number as it takes each buffer off its queue, in the
//! order the buffers reached it (`.1`). Thread 0's rows carry their chain
//! numbers already (the one Node under `one`; under `group` the front,
//! which writes no row); any other thread's own numbers run from 1 each
//! life. A mark goes back to each thread with rows the flush newly covers,
//! as the own number of its last such row, with the stream's mark.
//!
//! **A round.** The rows queued, up to the round's cap (one row at least),
//! their chain numbers checked to follow on one by one, are turned into
//! SHAPES 6.3's bytes in order and written at the segment's end by one
//! positioned write, a short one written again from where it stopped
//! (`.6`). Then, if a row written since the last flush came in a buffer
//! marked "flush", one `sync_data`, the look, and the mark: the last chain
//! number written before the flush began (`.2`). A buffer with no rows that
//! asks for a flush flushes the rows handed before it, so a restore waiting
//! on rows that needed none gets its mark. A failed write or flush posts no
//! mark and stops the journal (`.12`).
//!
//! **The look** (spec/DISK.md 2.5; `dir-lease.8`). After a flush, for each
//! group with a row it covered in a buffer marked "flush", and before the
//! next write for the groups a buffer names whose fresh reads wait
//! ([`Buffer::looks`]), with no flush for those: the segment being written
//! still has its name, else `data/` was deleted or moved and the journal
//! stops; then each such group's hold, by its table's [`Watch`]. A table
//! whose hold is gone is lost: every kernel thread is told ([`Said::Lost`])
//! before a mark or an answer of that look. A round with neither looks at
//! nothing.
//!
//! **Segments.** A round never crosses a segment: the dials hold a margin of
//! at least the round's cap and the largest row, a round starts only with a
//! margin left, and once less than the margin is left the thread asks the segment maker ([`crate::segment`]) for the next segment,
//! named by the next chain number, before its own flush. Before its first
//! write into the new one it flushes the old one, if a row there is not
//! flushed yet, and posts the mark. A wait for the maker is counted.
//!
//! **Free space** (spec/HEAL.md 2.11). After each flush and its marks,
//! the thread reads the disk's free space ([`crate::disk::Disk::free`]),
//! adds the room unwritten in the segment unless it came from the reserve
//! and the spares' room (`segment.rs`), and posts it to each kernel thread
//! whose share may have drifted ([`kernel::full::drifted`]), or that has
//! none, with the bytes of its rows written since its last post ([`Free`]). With nothing to
//! write it reads once alone each [`IDLE_NS`], so space freed while no
//! row comes still shows.
//!
//! **The cut row's field 1** (SHAPES 6.5, "last offset kept") is worked
//! out here from the batches ([`Offsets`]); Node's row gives only the
//! first index cut.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle, Thread};

use kernel::{Row, RowBody};
use rule::rule;
use wire::journal::{kind, last_offset, put_entry, put_row, Entry, Row as WireRow, ENTRY_HEAD, ROW_HEAD};
use wire::rows::put_member;
use wire::tape::Group;

use crate::clock;
use crate::dir::Files;
use crate::disk::Handle;
use crate::look::Watch;
use crate::meter::{self, Meter};
use crate::port::{Bell, Gone, PortIn, PortOut, Taker, Weigh};
use crate::segment::{self, Made, Maker, Room};
use crate::Refused;

/// The journal's dials (SHELL 2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A segment's size in bytes, made whole before use (`journal.18`).
    pub segment: u64,
    /// The room left in a segment below which the next one is asked for.
    pub margin: u64,
    /// A round's cap in bytes; a round holds one row at least.
    pub cap: u64,
    /// The largest row the journal takes, head and body: a larger one is
    /// the caller's fault.
    pub row: u64,
    /// A kind 6 piece's cap, in bytes of the rows' bodies; a piece holds
    /// one row at least.
    pub piece: u64,
}

impl Dials {
    /// The shell's dials: segments of 64 MiB, a margin of 5 MiB, rounds of
    /// 4 MiB, rows of an entry with a batch of SHAPES 1's cap (1 MiB), and
    /// pieces of 1 MiB.
    pub const SHELL: Dials = Dials {
        segment: 64 << 20,
        margin: 5 << 20,
        cap: 4 << 20,
        row: ROW_HEAD as u64 + ENTRY_HEAD as u64 + (1 << 20),
        piece: 1 << 20,
    };

    /// Whether the dials hold together: a segment of at least its head and
    /// two margins, a margin of at least the round's cap and the largest
    /// row (a round passes its cap only by its one first row, so it never
    /// writes more than the larger), a row of at least a hard state's, and
    /// pieces of a byte or more.
    ///
    /// # Errors
    /// `InvalidInput`, saying which, before any disk call.
    pub fn check(&self) -> io::Result<()> {
        let bad = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, format!("journal dials: {why}")));
        let two = self.margin.checked_mul(2).and_then(|m| m.checked_add(segment::HEAD));
        if two.is_none_or(|least| self.segment < least) {
            return bad("a segment holds its head and two margins");
        }
        if self.margin < self.cap.max(self.row) {
            return bad("a margin holds a round's cap and the largest row");
        }
        if self.row < u64::from(ROW_HEAD) + 24 || self.cap == 0 || self.piece == 0 {
            return bad("a row holds a hard state, and a round and a piece a byte");
        }
        Ok(())
    }
}

/// The journal's queue in, in buffers (SHELL 2.2); what does not fit waits
/// in the kernel thread's outbox.
pub const QUEUE: usize = 1024;

/// How long the thread waits with nothing to write before it reads the
/// disk alone (spec/HEAL.md 2.11): 100 ms.
pub const IDLE_NS: u64 = 100_000_000;

/// What a step hands the journal: its kernel thread, Node's rows and its
/// "flush".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    /// The kernel thread's number: 0 for the one Node under `one`.
    pub thread: u64,
    /// The rows, in the thread's own order, each numbered by the thread:
    /// thread 0's by their chain numbers, any other's from 1 each life
    /// (spec/SHELL.md 2.15).
    pub rows: Vec<Row>,
    /// Whether the step asked for a flush. A buffer with no rows that
    /// asks for one flushes the rows handed before it.
    pub flush: bool,
    /// The groups whose fresh reads wait for a look (spec/DISK.md 2.5),
    /// answered by one [`Said::Looked`].
    pub looks: Vec<Group>,
    /// The thread's snapshot room now, in bytes: its largest group's, 0
    /// with none (spec/HEAL.md 2.11). The disk's is its threads' largest.
    pub room: u64,
}

impl Weigh for Buffer {
    /// Its rows' bytes, as the journal writes them.
    fn weight(&self) -> usize {
        self.rows.iter().map(|r| usize::try_from(r.bytes()).unwrap_or(usize::MAX)).sum()
    }
}

/// Why the journal stopped.
#[derive(Clone, Debug)]
pub enum Stop {
    /// A write or a flush failed (`journal.12`): the dir is condemned. The
    /// kernel thread stops the process on it as `dir-condemned` (129, SHELL
    /// 2.14): this is its sentence.
    Condemned(String),
    /// The disk had no room for the next segment (`disk-full`, 71).
    Full(Refused),
    /// The segment being written lost its name (`dir-held`, 122).
    Held(Refused),
}

/// A durable mark, as one thread takes it (spec/SHELL.md 2.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The thread.
    pub thread: u64,
    /// The thread's own number of its last row the flush covers.
    pub own: u64,
    /// The stream's mark: every row up to this chain number is flushed.
    pub chain: u64,
}

/// The free space the journal read of the disk, as one thread takes it
/// (spec/HEAL.md 2.11; tape kind 26).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Free {
    /// The disk's free space, in bytes: what the system gives a user, the
    /// room unwritten in the segment being written unless it came from
    /// the reserve, and the spare's room.
    pub free: u64,
    /// The bytes of the thread's rows written since its last post.
    pub written: u64,
    /// The reserve's size, in bytes.
    pub reserve: u64,
    /// The count of the disk's kernel threads that hold groups.
    pub threads: u32,
    /// The disk's snapshot room, in bytes: its threads' largest.
    pub room: u64,
}

/// What the journal gives.
#[derive(Clone, Debug)]
pub enum Said {
    /// A thread's durable mark, for each thread with rows a flush newly
    /// covers.
    Mark(Mark),
    /// A thread's free space, ahead of the marks of the round it was read
    /// at.
    Free(Free),
    /// The look a thread's buffer asked was made ([`Buffer::looks`]).
    Looked,
    /// The table of this name was lost, to the live server start at the
    /// address, `""` for none; ahead of the marks and answers of its look.
    Lost(String, String),
    /// The journal stopped and takes no more rows.
    Stop(Stop),
}

/// Where the journal starts: the next chain number, and each group's
/// offsets as boot read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// This life's first chain number.
    pub next: u64,
    /// Each group's offsets.
    pub offsets: Offsets,
}

/// Whether this start's first segment has its name on the disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Named {
    #[default]
    Yes,
    Waited,
    Never,
}

/// What the journal shares with the takes (spec/DISK.md 2.3): where this
/// start's own lines begin next, the chain number it gives next (a take's
/// `own_from`), once the first segment is named, the offsets of the groups
/// a take read, which the journal takes in before its next row, for a cut
/// row's field 1, and the looks at each table held, by its id.
#[derive(Debug, Default)]
pub struct Feed {
    place: AtomicU64,
    named: (Mutex<Named>, Condvar),
    offsets: Mutex<Offsets>,
    fresh: AtomicBool,
    watches: Mutex<BTreeMap<[u8; 16], Arc<Watch>>>,
    /// The tables a reader found not to be there: each looked at by the
    /// journal's thread, which alone tells a loss, so no mark of a table
    /// lost comes before it.
    suspects: Mutex<Vec<Arc<Watch>>>,
}

impl Feed {
    /// The chain number the journal gives next, once its first segment is
    /// named: a `start` names no server start with no file (DISK 2.3).
    /// `None` when the journal stopped before that.
    #[must_use]
    pub fn place(&self) -> Option<u64> {
        let (named, told) = &self.named;
        let named = named.lock().unwrap_or_else(PoisonError::into_inner);
        let named = told.wait_while(named, |n| *n == Named::Waited).unwrap_or_else(PoisonError::into_inner);
        (*named == Named::Yes).then(|| self.place.load(Ordering::Acquire))
    }

    fn name(&self, to: Named) {
        *self.named.0.lock().unwrap_or_else(PoisonError::into_inner) = to;
        self.named.1.notify_all();
    }

    /// Adds the offsets of groups just taken.
    pub fn add(&self, o: Offsets) {
        self.offsets.lock().unwrap_or_else(PoisonError::into_inner).0.extend(o.0);
        self.fresh.store(true, Ordering::Release);
    }

    /// The journal looks at the table of id `id` by `w` from here.
    pub fn watch(&self, id: [u8; 16], w: Arc<Watch>) {
        self.watches().insert(id, w);
    }

    /// The journal looks at `w`'s table before its next round, or within
    /// [`IDLE_NS`].
    pub fn suspect(&self, w: Arc<Watch>) {
        self.suspects.lock().unwrap_or_else(PoisonError::into_inner).push(w);
    }

    fn watches(&self) -> MutexGuard<'_, BTreeMap<[u8; 16], Arc<Watch>>> {
        self.watches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The offsets added since the last take of them, if any.
    fn take(&self) -> Option<Offsets> {
        if !self.fresh.swap(false, Ordering::AcqRel) {
            return None;
        }
        Some(std::mem::take(&mut *self.offsets.lock().unwrap_or_else(PoisonError::into_inner)))
    }
}

/// One group's record offsets, for a cut row's field 1: the last offset
/// through the entry at the group's commit (or the highest entry kept at
/// or below it), and through each entry above it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// The highest entry at or below the commit that is known, and the last
    /// offset through it.
    base: (u64, u64),
    /// The entries above it: index, last offset through it.
    above: VecDeque<(u64, u64)>,
    /// Whether a row held an entry with a batch: the group's first entry
    /// is held (spec/HEAL.md 2.3, `Held`).
    batch: bool,
}

impl Kept {
    /// The last offset through entry `index`.
    fn through(&self, index: u64) -> u64 {
        self.above.iter().rev().find(|(i, _)| *i <= index).map_or(self.base.1, |(_, o)| *o)
    }

    /// Entry `index`, of `batch`, empty for Raft's own entry or a member
    /// change: it replaces the entries from its index up.
    fn entry(&mut self, index: u64, batch: &[u8]) {
        self.batch |= !batch.is_empty();
        let before = self.through(index.saturating_sub(1));
        self.above.retain(|(i, _)| *i < index);
        self.above.push_back((index, last_offset(batch).unwrap_or(before)));
    }
}

/// Each group's offsets: SHAPES 5.3's last record offset through each
/// entry the journal holds above the commit, kept as rows go by, so a cut
/// row's "last offset kept" is worked out from the batches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offsets(BTreeMap<([u8; 16], u16), Kept>);

impl Offsets {
    /// The resource ids of the groups whose rows were taken, rising, each
    /// once: those a dir holds an id for (spec/HEAL.md 2.13).
    #[must_use]
    pub fn resources(&self) -> Vec<[u8; 16]> {
        let mut ids: Vec<[u8; 16]> = self.0.keys().map(|k| k.0).collect();
        ids.dedup();
        ids
    }

    /// What the journal holds of resource `id`'s home group (spec/HEAL.md
    /// 2.3, "What the journal holds of a group").
    #[must_use]
    pub fn home(&self, id: [u8; 16]) -> kernel::found::Held {
        match self.0.get(&(id, 0)) {
            None => kernel::found::Held::Nothing,
            Some(k) if k.batch => kernel::found::Held::First,
            Some(_) => kernel::found::Held::Copy,
        }
    }

    /// A cut from `from`: the last offset kept and the last index kept.
    #[must_use]
    pub fn cut(&self, group: &Group, from: u64) -> (u64, u64) {
        let index = from.saturating_sub(1);
        let offset = self.0.get(&(group.resource, group.group)).map_or(0, |k| k.through(index));
        (offset, index)
    }

    /// Takes in one row, as written or read.
    pub fn see(&mut self, row: &Row) {
        let k = self.0.entry((row.group.resource, row.group.group)).or_default();
        match &row.body {
            RowBody::Entry { index, batch, .. } => k.entry(*index, batch),
            RowBody::Member { index, .. } => k.entry(*index, &[]),
            RowBody::Cut { from } => k.above.retain(|(i, _)| i < from),
            RowBody::Hard { commit, .. } => {
                while k.above.front().is_some_and(|(i, _)| i <= commit) {
                    if let Some(e) = k.above.pop_front() {
                        k.base = e;
                    }
                }
            }
        }
    }
}

/// Appends a row in SHAPES 6.3's bytes; a cut's field 1 from `offsets`,
/// which then take the row in.
pub fn put(out: &mut Vec<u8>, row: &Row, offsets: &mut Offsets) {
    match &row.body {
        RowBody::Entry { index, term, batch } => {
            let e = Entry { index: *index, term: *term, batch: (!batch.is_empty()).then_some(batch.as_slice()) };
            put_entry(out, row.chain, &row.group, &e);
        }
        RowBody::Member { index, term, change } => put_member(out, row.chain, &row.group, *index, *term, *change),
        RowBody::Hard { term, vote, commit } => {
            let body: Vec<u8> = [term, vote, commit].iter().flat_map(|v| v.to_le_bytes()).collect();
            put_row(out, &WireRow { kind: kind::TERM_VOTE, chain: row.chain, group: row.group, body: &body });
        }
        RowBody::Cut { from } => {
            let (offset, index) = offsets.cut(&row.group, *from);
            let body: Vec<u8> = [offset, index].iter().flat_map(|v| v.to_le_bytes()).collect();
            put_row(out, &WireRow { kind: kind::CUT, chain: row.chain, group: row.group, body: &body });
        }
    }
    offsets.see(row);
}

/// A buffer's rows as the journal writes them: in Node's order (`.7`: a
/// cut row before the entries that replace the tail it cuts). This is the
/// journal's half of `.7`, a pass-through: Node puts the cut row first, at
/// a storage append in the kernel's `consensus/mod.rs` (raft-door D26),
/// where the rule's text is held (SHELL 2.5).
fn in_order(rows: Vec<Row>) -> Vec<Row> {
    rule!("journal.7", rows, off = cut_after_its_entries(rows))
}

/// `.7`'s off form: each cut row moved after the entries of its group that
/// follow it in the buffer, the chain numbers given again in the new order.
#[cfg_attr(not(feature = "switch"), allow(dead_code))]
fn cut_after_its_entries(mut rows: Vec<Row>) -> Vec<Row> {
    let chains: Vec<u64> = rows.iter().map(|r| r.chain).collect();
    let mut k = 0;
    while k < rows.len() {
        let is_cut = matches!(rows.get(k).map(|r| &r.body), Some(RowBody::Cut { .. }));
        let group = rows.get(k).map(|r| r.group);
        let mut end = k + 1;
        let entry =
            |r: &Row| Some(r.group) == group && matches!(r.body, RowBody::Entry { .. } | RowBody::Member { .. });
        while rows.get(end).is_some_and(entry) {
            end += 1;
        }
        if is_cut && end > k + 1 {
            if let Some(part) = rows.get_mut(k..end) {
                part.rotate_left(1);
            }
            k = end;
        } else {
            k += 1;
        }
    }
    for (r, c) in rows.iter_mut().zip(chains) {
        r.chain = c;
    }
    rows
}

/// `.1`'s off form at its second site (spec/SHELL.md 2.15): the first two
/// buffers taken together that hold rows of two threads, the later one put
/// first, so its rows are given the lower chain numbers.
#[cfg_attr(not(feature = "switch"), allow(dead_code))]
fn two_threads_swapped(mut taken: Vec<Buffer>) -> Vec<Buffer> {
    let full: Vec<usize> = (0..taken.len()).filter(|&k| !taken[k].rows.is_empty()).collect();
    if let Some(w) = full.windows(2).find(|w| taken[w[0]].thread != taken[w[1]].thread) {
        taken.swap(w[0], w[1]);
    }
    taken
}

/// A kernel thread's marks queue and bell, as [`Journal::join`] tells the
/// journal thread.
type Joined = (u64, Sender<Said>, Bell);

/// The journal: its thread and the segment maker's, and their queues.
#[derive(Debug)]
pub struct Journal {
    tx: Option<SyncSender<Buffer>>,
    /// A sender kept once the port is taken, for each kernel thread's own
    /// port under a thread a group ([`Journal::join`]).
    spare: Option<SyncSender<Buffer>>,
    /// Each kernel thread's marks queue and bell, told to the journal
    /// thread as the thread is made.
    joins: Option<Sender<Joined>>,
    bell: Arc<OnceLock<Bell>>,
    meter: Arc<OnceLock<Arc<Meter>>>,
    /// The stream's durable mark, a chain number, as the last flush left it.
    durable: Arc<AtomicU64>,
    feed: Arc<Feed>,
    said: Option<Receiver<Said>>,
    stop: Arc<AtomicBool>,
    waits: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
    maker: Option<Maker>,
}

impl Journal {
    /// Starts the segment maker and the journal thread for this life. The
    /// thread first has the maker name segment `start.next` (2.5 step 4)
    /// and waits for it before it takes a row.
    ///
    /// # Errors
    /// `InvalidInput` for dials that do not hold together, before any disk
    /// call; the system's error when a thread cannot start.
    pub fn start(files: Files, start: Start, dials: Dials) -> io::Result<Journal> {
        dials.check()?;
        let stop = Arc::new(AtomicBool::new(false));
        let waits = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let (said_tx, said) = mpsc::channel();
        let bell: Arc<OnceLock<Bell>> = Arc::default();
        let gauge: Arc<OnceLock<Arc<Meter>>> = Arc::default();
        let durable = Arc::new(AtomicU64::new(start.next.max(1) - 1));
        let d = Arc::clone(&durable);
        let feed = Arc::new(Feed { place: AtomicU64::new(start.next.max(1)), ..Feed::default() });
        feed.name(Named::Waited);
        let f = Arc::clone(&feed);
        let (ask_tx, ask_rx) = mpsc::channel();
        let (made_tx, made_rx) = mpsc::channel();
        let slot = Arc::new(OnceLock::new());
        let maker = Maker::start(files.clone(), dials.segment, ask_rx, made_tx, Arc::clone(&slot))?;
        let ends = Ends { ask: ask_tx, maker: maker.thread(), made: made_rx };
        let room = maker.room();
        let (st, w, b, g) = (Arc::clone(&stop), Arc::clone(&waits), Arc::clone(&bell), Arc::clone(&gauge));
        let (jtx, jrx) = mpsc::channel();
        let spawned = thread::Builder::new().name("fero-journal".into()).spawn(move || {
            let mut w = Writer::new(files, dials, start, (rx, said_tx), ends, (st, w));
            w.bell = b;
            w.meter = g;
            w.durable = d;
            w.feed = f;
            w.joins = Some(jrx);
            w.disk = room;
            w.run();
        });
        let jt = match spawned {
            Ok(t) => t,
            Err(e) => {
                maker.stop();
                return Err(e);
            }
        };
        // The maker unparks the journal thread once it knows it; one unpark
        // here covers what it made before.
        let _ = slot.set(jt.thread().clone());
        jt.thread().unpark();
        Ok(Journal {
            tx: Some(tx),
            spare: None,
            joins: Some(jtx),
            bell,
            meter: gauge,
            durable,
            feed,
            said: Some(said),
            stop,
            waits,
            thread: Some(jt),
            maker: Some(maker),
        })
    }

    /// Hands the journal a step's buffer, for the tables: a `try_send`
    /// that yields while the queue is full. The kernel thread sends
    /// through [`Journal::port`] instead, and never waits.
    ///
    /// # Errors
    /// [`Gone`] when the journal thread has stopped, or the port was
    /// taken.
    pub fn send(&self, b: Buffer) -> Result<(), Gone> {
        let tx = self.tx.as_ref().ok_or(Gone)?;
        let mut b = b;
        loop {
            match tx.try_send(b) {
                Ok(()) => break,
                Err(TrySendError::Full(back)) => {
                    b = back;
                    thread::yield_now();
                }
                Err(TrySendError::Disconnected(_)) => return Err(Gone),
            }
        }
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        Ok(())
    }

    /// The kernel thread's end of the journal's queue (SHELL 2.2): a
    /// bounded queue of [`QUEUE`] buffers with an outbox of `cap` bytes,
    /// the journal thread unparked after each send. Taken once;
    /// [`Journal::send`] is gone after.
    pub fn port(&mut self, cap: usize) -> Option<PortOut<Buffer>> {
        let tx = self.tx.take()?;
        self.spare = Some(tx.clone());
        let taker = self.thread.as_ref().map(|t| Taker::Park(t.thread().clone()));
        Some(PortOut::new(tx, cap, taker))
    }

    /// Kernel thread `thread`'s ends under a thread a group (spec/SHELL.md
    /// 2.15): its own port into the journal's one queue, with an outbox of
    /// `cap` bytes, and its own queue of marks, each mark and stop rung on
    /// `bell`. A mark goes to its thread's queue, and a stop to every
    /// thread's. None before [`Journal::port`] or once the journal
    /// stopped.
    pub fn join(&self, thread: u64, cap: usize, bell: Bell) -> Option<(PortOut<Buffer>, PortIn<Said>)> {
        let tx = self.spare.clone()?;
        let (stx, said) = mpsc::channel();
        self.joins.as_ref()?.send((thread, stx, bell)).ok()?;
        let taker = self.thread.as_ref().map(|t| Taker::Park(t.thread().clone()));
        Some((PortOut::new(tx, cap, taker), PortIn::new(said)))
    }

    /// The kernel thread's bell, rung after each mark or stop the journal
    /// gives; a second bell changes nothing.
    pub fn tell(&self, bell: Bell) {
        let _ = self.bell.set(bell);
    }

    /// The meter (SHELL 5.5, "PERF-09's look"), a test's switch: the
    /// journal thread counts its rounds, flushes, rows and bytes and times
    /// its writes and flushes from its next round; a second meter changes
    /// nothing.
    pub fn meter(&self, m: Arc<Meter>) {
        let _ = self.meter.set(m);
    }

    /// The stream's durable mark, a chain number: every row up to it is
    /// flushed. Boot's last before the life's first flush. It is what the
    /// health of a life of several kernel threads says (SHAPES 10.5).
    #[must_use]
    pub fn durable(&self) -> u64 {
        self.durable.load(Ordering::Acquire)
    }

    /// What the journal shares with the takes ([`Feed`]).
    #[must_use]
    pub fn feed(&self) -> Arc<Feed> {
        Arc::clone(&self.feed)
    }

    /// What the journal gave since, if anything; never waits.
    #[must_use]
    pub fn said(&self) -> Option<Said> {
        self.said.as_ref()?.try_recv().ok()
    }

    /// The kernel thread's end of what the journal gives; taken once, and
    /// [`Journal::said`] gives nothing after.
    pub fn said_port(&mut self) -> Option<PortIn<Said>> {
        self.said.take().map(PortIn::new)
    }

    /// How many times the journal thread waited for the segment maker.
    #[must_use]
    pub fn waits(&self) -> u64 {
        self.waits.load(Ordering::Acquire)
    }

    /// Stops both threads, once every row given is written (spec/SHELL.md
    /// 2.15), as a drop does.
    pub fn stop(self) {}

    /// A clean stop: every row written flushed, then both threads stopped,
    /// as a drop does; the durable mark they left, the last row's chain
    /// number, which a let-go names (spec/DISK.md 2.6).
    #[must_use]
    pub fn stopped(self) -> u64 {
        // On the queue the kernel threads used, after their last rows.
        if let Some(tx) = self.tx.as_ref().or(self.spare.as_ref()) {
            let _ = tx.send(Buffer { flush: true, ..Buffer::default() });
        }
        let durable = Arc::clone(&self.durable);
        drop(self);
        durable.load(Ordering::Acquire)
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.tx = None;
        self.spare = None;
        self.joins = None;
        crate::port::finish(self.thread.take());
        self.maker = None;
    }
}

/// The segment being written: its open file, the offset of the next
/// write, whether it came from the reserve, and its name as the system gives
/// it, for the look.
#[derive(Debug)]
struct Open {
    handle: Handle,
    end: u64,
    reserve: bool,
    name: PathBuf,
}

/// The journal thread's ends of the maker's queues, and the maker's thread
/// to unpark after an ask.
#[derive(Debug)]
struct Ends {
    ask: Sender<u64>,
    maker: Thread,
    made: Receiver<Made>,
}

/// A row queued: the row, its chain number given, whether its buffer
/// asked for a flush, and its thread and own number.
#[derive(Debug)]
struct Queued {
    row: Row,
    flush: bool,
    thread: u64,
    own: u64,
}

/// A thread's own numbers: the next it must hand, the last written, and
/// the last a mark gave it; and the bytes of its rows written since its
/// last post.
#[derive(Clone, Copy, Debug)]
struct Own {
    next: u64,
    written: u64,
    marked: u64,
    wrote: u64,
}

/// The journal thread's state.
struct Writer {
    files: Files,
    dials: Dials,
    rx: Receiver<Buffer>,
    said: Sender<Said>,
    /// The kernel thread's bell, once it is known.
    bell: Arc<OnceLock<Bell>>,
    /// Kernel threads joined under a thread a group, as they come.
    joins: Option<Receiver<Joined>>,
    /// Each joined thread's marks queue and bell, by its number.
    joined: BTreeMap<u64, (Sender<Said>, Bell)>,
    /// The meter, once it is given (a test's switch).
    meter: Arc<OnceLock<Arc<Meter>>>,
    /// The stream's mark, for [`Journal::durable`].
    durable: Arc<AtomicU64>,
    feed: Arc<Feed>,
    ends: Ends,
    stop: Arc<AtomicBool>,
    waits: Arc<AtomicU64>,
    seg: Option<Open>,
    /// The next chain number a row must carry.
    next: u64,
    /// The next chain number to give (`.1`).
    given: u64,
    /// Each thread's own numbers, by its number.
    owns: BTreeMap<u64, Own>,
    /// The last chain number written; 0 for none.
    written: u64,
    /// The last chain number a mark named.
    marked: u64,
    /// A row written since the last flush came in a buffer marked "flush".
    owed: bool,
    /// The groups the next look is for, some more than once.
    due: Vec<Group>,
    /// The threads whose fresh reads wait for a look, once a buffer.
    readers: Vec<u64>,
    /// The next segment is asked for.
    asked: bool,
    /// The maker's answer to that ask, when it came before the switch.
    ready: Option<Made>,
    queue: VecDeque<Queued>,
    offsets: Offsets,
    /// The disk's room, as the maker sees it.
    disk: Arc<Room>,
    /// Each thread's last post: the free space then, the count of
    /// threads and the disk's snapshot room.
    posted: BTreeMap<u64, (u64, u32, u64)>,
    /// Each thread's snapshot room, from its last buffer.
    rooms: BTreeMap<u64, u64>,
    /// The threads a post goes to, kept with its room.
    targets: Vec<u64>,
    /// When the disk was last read, in steady nanoseconds.
    read_at: u64,
}

impl Writer {
    fn new(
        files: Files,
        dials: Dials,
        start: Start,
        (rx, said): (Receiver<Buffer>, Sender<Said>),
        ends: Ends,
        (stop, waits): (Arc<AtomicBool>, Arc<AtomicU64>),
    ) -> Writer {
        let next = start.next.max(1);
        Writer {
            files,
            dials,
            rx,
            said,
            bell: Arc::default(),
            joins: None,
            joined: BTreeMap::new(),
            meter: Arc::default(),
            durable: Arc::default(),
            feed: Arc::default(),
            ends,
            stop,
            waits,
            seg: None,
            next,
            given: next,
            owns: BTreeMap::new(),
            written: next - 1,
            marked: next - 1,
            owed: false,
            due: Vec::new(),
            readers: Vec::new(),
            asked: false,
            ready: None,
            queue: VecDeque::new(),
            offsets: start.offsets,
            disk: Arc::default(),
            posted: BTreeMap::new(),
            rooms: BTreeMap::new(),
            targets: Vec::new(),
            read_at: 0,
        }
    }

    fn run(&mut self) {
        let first = self.next;
        if let Err(stop) = self.ask_for(first).and_then(|()| self.switch()) {
            self.feed.name(Named::Never);
            self.give(Said::Stop(stop));
            return;
        }
        self.feed.name(Named::Yes);
        loop {
            // Read before the queue is: what was given before the stop is
            // written.
            let stopping = self.stop.load(Ordering::Acquire);
            if let Err(stop) = self.hear_maker() {
                self.give(Said::Stop(stop));
                return;
            }
            let up = self.take_queued();
            let suspects = std::mem::take(&mut *self.feed.suspects.lock().unwrap_or_else(PoisonError::into_inner));
            suspects.iter().for_each(|w| self.watch(w, &[0, 1]));
            if let Err(stop) = self.look_for_reads() {
                self.give(Said::Stop(stop));
                return;
            }
            if self.queue.is_empty() {
                if self.owed {
                    if let Err(stop) = self.flush() {
                        self.give(Said::Stop(stop));
                        return;
                    }
                    continue;
                }
                if stopping || !up {
                    return;
                }
                let idle = clock::steady_ns().saturating_sub(self.read_at);
                if idle >= IDLE_NS {
                    self.post();
                } else {
                    thread::park_timeout(std::time::Duration::from_nanos(IDLE_NS - idle));
                }
                continue;
            }
            if let Err(stop) = self.round() {
                self.give(Said::Stop(stop));
                return;
            }
        }
    }

    /// Gives a stop or a table lost to every thread, and rings each one's
    /// bell.
    fn give(&mut self, said: Said) {
        self.take_joins();
        for (tx, bell) in self.joined.values() {
            if tx.send(said.clone()).is_ok() {
                bell.ring();
            }
        }
        self.tell(0, said);
    }

    /// Gives a mark or a post to `thread` and rings its bell: a joined
    /// thread's on its own queue, any other's on the first queue.
    fn tell(&mut self, thread: u64, said: Said) {
        self.take_joins();
        if let Some((tx, bell)) = self.joined.get(&thread) {
            if tx.send(said).is_ok() {
                bell.ring();
            }
            return;
        }
        if self.said.send(said).is_ok() {
            if let Some(b) = self.bell.get() {
                b.ring();
            }
        }
    }

    /// The kernel threads joined since.
    fn take_joins(&mut self) {
        if let Some(j) = &self.joins {
            while let Ok((thread, tx, bell)) = j.try_recv() {
                self.joined.insert(thread, (tx, bell));
            }
        }
    }

    /// Reads the disk's free space and posts it to each thread that has
    /// none, whose share may have drifted from its share of the disk
    /// ([`kernel::full::drifted`]), or whose count of threads or disk's
    /// snapshot room changed: thread 0 on the first queue, every joined
    /// thread on its own. The threads that hold groups are the joined
    /// ones, or thread 0 alone under `one`.
    fn post(&mut self) {
        self.read_at = clock::steady_ns();
        let Some(free) = self.free() else { return };
        self.take_joins();
        let threads = u32::try_from(self.joined.len()).unwrap_or(u32::MAX).max(1);
        let room = self.rooms.values().copied().max().unwrap_or(0);
        let mut targets = core::mem::take(&mut self.targets);
        targets.clear();
        targets.push(0);
        targets.extend(self.joined.keys().copied());
        for &thread in &targets {
            let wrote = self.owns.get(&thread).map_or(0, |o| o.wrote);
            let due = self.posted.get(&thread).is_none_or(|&(was, told, had)| {
                told != threads || had != room || kernel::full::drifted(was, free, wrote, threads)
            });
            if !due {
                continue;
            }
            self.posted.insert(thread, (free, threads, room));
            if let Some(o) = self.owns.get_mut(&thread) {
                o.wrote = 0;
            }
            let f = Free { free, written: wrote, reserve: self.dials.segment, threads, room };
            self.tell(thread, Said::Free(f));
        }
        self.targets = targets;
    }

    /// The disk's free space for a post: what the system gives a user, the
    /// room unwritten in the segment unless it came from the reserve, and
    /// the spares' room. What the system gives counts as none while the
    /// maker finds no room there, under a quota. None when the disk does not
    /// answer: no post then.
    fn free(&self) -> Option<u64> {
        let seg = self.seg.as_ref()?;
        let free = match self.disk.quota.load(Ordering::Acquire) {
            true => 0,
            false => self.files.disk().free(&seg.handle).ok()?,
        };
        let room = if seg.reserve { 0 } else { self.room() };
        Some(free.saturating_add(room).saturating_add(self.disk.spares.load(Ordering::Acquire)))
    }

    /// Takes every buffer queued now. False when the sender hung up.
    fn take_queued(&mut self) -> bool {
        let mut taken = Vec::new();
        let up = loop {
            match self.rx.try_recv() {
                Ok(b) => taken.push(b),
                Err(TryRecvError::Empty) => break true,
                Err(TryRecvError::Disconnected) => break false,
            }
        };
        // `.1`, its second site (spec/SHELL.md 2.15): the chain given in
        // the order the buffers came. Off, two threads' buffers taken
        // together are given theirs swapped, the later one's rows first.
        let taken = rule!("journal.1", taken, off = two_threads_swapped(taken));
        for b in taken {
            self.queue_buffer(b);
        }
        up
    }

    /// Queues one buffer's rows, each given the next chain number.
    fn queue_buffer(&mut self, b: Buffer) {
        self.rooms.insert(b.thread, b.room);
        if !b.looks.is_empty() {
            self.due.extend(b.looks);
            self.readers.push(b.thread);
        }
        // A buffer with no rows that asks for a flush flushes what came
        // before it: the reader's wait for a mark on rows that needed none.
        if b.rows.is_empty() && b.flush {
            match self.queue.back_mut() {
                Some(q) => q.flush = true,
                None => self.owed |= self.written > self.marked,
            }
        }
        if b.rows.is_empty() {
            return;
        }
        let first = if b.thread == 0 { self.given } else { 1 };
        let own =
            self.owns.entry(b.thread).or_insert(Own { next: first, written: first - 1, marked: first - 1, wrote: 0 });
        for row in in_order(b.rows) {
            let expected = if b.thread == 0 { self.given } else { own.next };
            assert_eq!(
                row.chain, expected,
                "io: rows whose chain numbers do not follow on one by one are the caller's fault (spec/SHELL.md 2.5)"
            );
            own.next += 1;
            let chain = self.given;
            self.given += 1;
            self.queue.push_back(Queued { row: Row { chain, ..row }, flush: b.flush, thread: b.thread, own: expected });
        }
        self.feed.place.store(self.given, Ordering::Release);
    }

    /// One round: see the module's page.
    fn round(&mut self) -> Result<(), Stop> {
        let room = self.room();
        if room < self.dials.margin {
            if self.written > self.marked {
                self.flush()?;
            }
            self.switch()?;
        }
        let first = self.next;
        let (bytes, flush, taken) = self.take_round();
        let m = self.meter.get().cloned();
        if let Some(m) = &m {
            meter::add(&m.rounds, 1);
            meter::add(&m.jrows, self.next - first);
            meter::add(&m.jbytes, taken);
        }
        let Some(seg) = self.seg.as_ref() else { return Err(Stop::Condemned("no segment is open".into())) };
        let at = seg.end;
        // `.1`: one write a round, in the order the rows came.
        let (writes, flush, taken) = rule!(
            "journal.1",
            (vec![(at, bytes)], flush, taken),
            off = self.two_rounds_swapped(at, bytes, flush, taken)
        );
        let t0 = m.as_ref().map(|_| clock::steady_ns());
        for (at, bytes) in &writes {
            self.write(*at, bytes)?;
        }
        if let (Some(m), Some(t0)) = (&m, t0) {
            meter::add(&m.write_ns, clock::steady_ns().saturating_sub(t0));
        }
        if let Some(seg) = self.seg.as_mut() {
            seg.end += taken;
        }
        self.written = self.next - 1;
        self.owed |= flush;
        if self.room() < self.dials.margin && !self.asked {
            let n = self.next;
            self.ask_for(n)?;
        }
        if self.owed {
            self.flush()?;
        }
        Ok(())
    }

    /// Takes one round's rows from the queue, up to the round's cap (one
    /// row at least), as SHAPES 6.3's bytes: the bytes, whether a row asked
    /// a flush, and the rows' bytes counted.
    fn take_round(&mut self) -> (Vec<u8>, bool, u64) {
        // A take's offsets are added before its restore is read, so before
        // any row of its groups comes.
        if let Some(o) = self.feed.take() {
            self.offsets.0.extend(o.0);
        }
        let mut bytes = Vec::new();
        let mut flush = false;
        let mut taken = 0u64;
        while let Some(q) = self.queue.front() {
            let len = q.row.bytes();
            assert!(
                len <= self.dials.row,
                "io: a row of {len} bytes, past the journal's largest row, is the caller's fault (spec/SHELL.md 2.3)"
            );
            if taken > 0 && taken + len > self.dials.cap {
                break;
            }
            assert_eq!(
                q.row.chain, self.next,
                "io: rows whose chain numbers do not follow on one by one are the caller's fault (spec/SHELL.md 2.5)"
            );
            let Some(q) = self.queue.pop_front() else { break };
            // Its thread's last row written: no mark is posted unless this
            // round's writes and its flush hold.
            if let Some(own) = self.owns.get_mut(&q.thread) {
                own.written = q.own;
                own.wrote += len;
            }
            put(&mut bytes, &q.row, &mut self.offsets);
            if q.flush {
                flush = true;
                // A buffer holds its groups' rows in runs, mostly.
                if self.due.last() != Some(&q.row.group) {
                    self.due.push(q.row.group);
                }
            }
            taken += len;
            self.next += 1;
        }
        (bytes, flush, taken)
    }

    /// `.1`'s off form (SHELL 4: two rounds swapped): the next round's
    /// rows taken too, when they are queued and a margin is left after
    /// this round, and the two written by two positioned writes in swapped
    /// order, the later round's bytes first, at this round's place.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    #[allow(clippy::type_complexity)]
    fn two_rounds_swapped(
        &mut self,
        at: u64,
        first: Vec<u8>,
        flush: bool,
        taken: u64,
    ) -> (Vec<(u64, Vec<u8>)>, bool, u64) {
        if self.queue.is_empty() || self.room().saturating_sub(taken) < self.dials.margin {
            return (vec![(at, first)], flush, taken);
        }
        let (second, f, t) = self.take_round();
        let len = u64::try_from(second.len()).unwrap_or(u64::MAX);
        (vec![(at, second), (at + len, first)], flush | f, taken + t)
    }

    /// The room left in the segment being written.
    fn room(&self) -> u64 {
        self.seg.as_ref().map_or(0, |s| self.dials.segment.saturating_sub(s.end))
    }

    /// Writes `bytes` at `at` (`.6`: a short write written again from
    /// where it stopped).
    fn write(&self, at: u64, bytes: &[u8]) -> Result<(), Stop> {
        let Some(seg) = self.seg.as_ref() else { return Err(Stop::Condemned("no segment is open".into())) };
        let d = self.files.disk();
        let r = rule!(
            "journal.6",
            write_whole(d, &seg.handle, at, bytes),
            off = d.write_at(&seg.handle, at, bytes).map(|_| ())
        );
        r.map_err(|e| self.condemn(&format!("a journal write failed: {e}")))
    }

    /// Flushes the segment being written, looks, and posts the mark: the
    /// last row written before the flush began (`.2`).
    fn flush(&mut self) -> Result<(), Stop> {
        let Some(seg) = self.seg.as_ref() else { return Err(Stop::Condemned("no segment is open".into())) };
        let d = self.files.disk();
        let t0 = self.meter.get().map(|_| clock::steady_ns());
        let r = rule!(
            "journal.12",
            d.sync_data(&seg.handle),
            off = (0..3).map(|_| d.sync_data(&seg.handle)).find(Result::is_ok).unwrap_or(Ok(()))
        );
        if let (Some(m), Some(t0)) = (self.meter.get(), t0) {
            meter::add(&m.flushes, 1);
            meter::add(&m.flush_ns, clock::steady_ns().saturating_sub(t0));
        }
        if let Err(e) = r {
            return Err(self.condemn(&format!("a journal flush failed: {e}")));
        }
        self.look()?;
        let (mark, owns) = rule!("journal.2", (self.written, self.written_owns()), off = self.queued_last());
        self.marked = mark;
        self.durable.store(mark, Ordering::Release);
        self.owed = false;
        let mut marks = Vec::new();
        for (thread, own) in owns {
            let Some(o) = self.owns.get_mut(&thread) else { continue };
            if own > o.marked {
                o.marked = own;
                marks.push(Mark { thread, own, chain: mark });
            }
        }
        for m in marks {
            self.tell(m.thread, Said::Mark(m));
        }
        self.post();
        Ok(())
    }

    /// The fresh reads that wait, answered by a look: before the next write,
    /// so a read waits for no flush.
    fn look_for_reads(&mut self) -> Result<(), Stop> {
        if self.readers.is_empty() {
            return Ok(());
        }
        self.look()?;
        for thread in std::mem::take(&mut self.readers) {
            self.tell(thread, Said::Looked);
        }
        Ok(())
    }

    /// The look, for the groups due (the module's page).
    fn look(&mut self) -> Result<(), Stop> {
        let mut due = std::mem::take(&mut self.due);
        rule!("dir-lease.8", {
            self.look_at(&mut due)?;
        });
        due.clear();
        self.due = due;
        Ok(())
    }

    fn look_at(&mut self, due: &mut Vec<Group>) -> Result<(), Stop> {
        let (Some(seg), false) = (self.seg.as_ref(), due.is_empty()) else { return Ok(()) };
        let named = || self.files.disk().name_of(&seg.handle).is_ok_and(|name| name == seg.name);
        if !rule!("dir-lease.8/log", named(), off = true) {
            return Err(self.nameless(&seg.name, "no mark is posted"));
        }
        due.sort_unstable_by_key(|g| (g.resource, g.group));
        due.dedup();
        for g in due {
            // Not looked at under the lock, which a table's take waits for.
            let Some(w) = self.feed.watches().get(&g.resource).cloned() else { continue };
            self.watch(&w, &[g.group]);
        }
        Ok(())
    }

    /// One look at `groups` of the table `w` watches: lost, every thread is
    /// told.
    fn watch(&mut self, w: &Watch, groups: &[u16]) {
        if !w.lost() && !groups.iter().all(|&g| w.holds(g)) {
            let lost = Said::Lost(w.table().into(), w.holder());
            w.lose(|| self.give(lost));
        }
    }

    /// Each thread's own number of its last row written.
    fn written_owns(&self) -> Vec<(u64, u64)> {
        self.owns.iter().map(|(&t, o)| (t, o.written)).collect()
    }

    /// `.2`'s off form: the last chain number queued when the flush ended,
    /// the rows taken during it among them, and each thread's own number
    /// of its last row queued so.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn queued_last(&mut self) -> (u64, Vec<(u64, u64)>) {
        self.take_queued();
        let mut owns = self.written_owns();
        for q in &self.queue {
            if let Some(o) = owns.iter_mut().find(|o| o.0 == q.thread) {
                o.1 = q.own;
            }
        }
        (self.queue.back().map_or(self.written, |q| q.row.chain), owns)
    }

    /// Asks the maker to name the next segment `n`.
    fn ask_for(&mut self, n: u64) -> Result<(), Stop> {
        self.asked = true;
        if self.ends.ask.send(n).is_err() {
            // It ends once a make failed, and said so first.
            self.hear_maker()?;
            return Err(self.condemn("the segment maker stopped"));
        }
        self.ends.maker.unpark();
        Ok(())
    }

    /// Takes what the maker gave ahead of a switch: a segment named is kept
    /// for it, and a spare or a reserve that failed stops the journal now
    /// (`.12`).
    fn hear_maker(&mut self) -> Result<(), Stop> {
        while let Ok(m) = self.ends.made.try_recv() {
            match m {
                Made::Failed(e) => return Err(self.unmade(&e)),
                m => self.ready = Some(m),
            }
        }
        Ok(())
    }

    /// The stop for a segment that could not be made. Once this start's
    /// record is gone, a make that fails is put down to it, not to a bad
    /// disk.
    fn unmade(&self, e: &io::Error) -> Stop {
        let stop = self.condemn(&format!("the next journal segment could not be made: {e}"));
        if self.files.lost() {
            Stop::Held(self.files.taken("no segment is made"))
        } else {
            stop
        }
    }

    /// The stop for the log file `path`, whose name went.
    fn nameless(&self, path: &Path, so: &str) -> Stop {
        let name = path.file_name().unwrap_or_default().display();
        Stop::Held(self.files.gone(&format!("the log file {name}"), so))
    }

    /// Takes the segment the maker named, waiting for it if it is not
    /// there yet (counted).
    fn switch(&mut self) -> Result<(), Stop> {
        let mut waited = false;
        let made = loop {
            if let Some(m) = self.ready.take() {
                break m;
            }
            match self.ends.made.try_recv() {
                Ok(m) => break m,
                // Through a stop too: the maker stops after this thread.
                Err(TryRecvError::Empty) => {
                    if !waited {
                        waited = true;
                        self.waits.fetch_add(1, Ordering::AcqRel);
                    }
                    thread::park();
                }
                Err(TryRecvError::Disconnected) => return Err(self.condemn("the segment maker stopped")),
            }
        };
        self.asked = false;
        match made {
            Made::Named(handle, reserve) => {
                // A spare's room counts as the segment's from here.
                if !reserve {
                    let less = |r: u64| Some(r.saturating_sub(self.dials.segment - segment::HEAD));
                    let _ = self.disk.spares.fetch_update(Ordering::AcqRel, Ordering::Acquire, less);
                }
                // Its name holds this file once the system told the name.
                // The maker gave it the next row's chain number.
                let d = self.files.disk();
                let path = self.files.folder().join(self.files.name(&self.next.to_string()));
                let name = d.name_of(&handle);
                match (name, d.file_id_of(&path), d.file_id(&handle)) {
                    (Ok(name), Ok(there), Ok(open)) if there == open => {
                        self.seg = Some(Open { handle, end: segment::HEAD, reserve, name });
                        Ok(())
                    }
                    _ => Err(self.nameless(&path, "no row is written to it")),
                }
            }
            Made::Full(e) => {
                let why = format!("no room for the next journal segment in {}: {e}", self.files.folder().display());
                Err(Stop::Full(Refused::disk_full(why)))
            }
            Made::Failed(e) => Err(self.unmade(&e)),
        }
    }

    /// Condemns the dir (`.12`). Gives the stop.
    fn condemn(&self, why: &str) -> Stop {
        Stop::Condemned(self.files.condemn(why))
    }
}

/// Writes all of `bytes` at `at` by positioned writes, each short one
/// written again from where it stopped (`.6`).
fn write_whole(d: &dyn crate::disk::Disk, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
    let mut done = 0usize;
    while let Some(rest) = bytes.get(done..).filter(|r| !r.is_empty()) {
        match d.write_at(h, at + u64::try_from(done).unwrap_or(u64::MAX), rest)? {
            0 => return Err(io::Error::from(io::ErrorKind::WriteZero)),
            n => done += n,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Group = Group { resource: [1; 16], group: 0 };

    fn batch(base: u64, count: u32) -> Vec<u8> {
        let mut b = vec![0u8; 55];
        b[30..38].copy_from_slice(&base.to_le_bytes());
        b[47..51].copy_from_slice(&count.to_le_bytes());
        b
    }

    fn entry(chain: u64, index: u64, batch: Vec<u8>) -> Row {
        Row { chain, group: G, body: RowBody::Entry { index, term: 1, batch } }
    }

    #[test]
    fn a_cut_keeps_the_last_offset_through_the_entry_before_it() {
        let mut o = Offsets::default();
        o.see(&entry(1, 1, batch(1, 3)));
        o.see(&entry(2, 2, Vec::new()));
        o.see(&entry(3, 3, batch(4, 2)));
        assert_eq!(o.cut(&G, 4), (5, 3));
        assert_eq!(o.cut(&G, 3), (3, 2), "an empty entry adds no record");
        assert_eq!(o.cut(&G, 2), (3, 1));
        assert_eq!(o.cut(&G, 1), (0, 0));
        o.see(&Row { chain: 4, group: G, body: RowBody::Hard { term: 1, vote: 0, commit: 2 } });
        assert_eq!(o.cut(&G, 3), (3, 2), "the entry at the commit is kept");
        o.see(&Row { chain: 5, group: G, body: RowBody::Cut { from: 3 } });
        o.see(&entry(6, 3, batch(4, 1)));
        assert_eq!(o.cut(&G, 4), (4, 3));
    }

    #[test]
    fn dials_that_do_not_hold_together_are_refused() {
        assert!(Dials::SHELL.check().is_ok());
        let small = Dials { segment: 64 << 10, margin: 16 << 10, cap: 4 << 10, row: 8 << 10, piece: 4 << 10 };
        assert!(small.check().is_ok());
        for bad in [
            Dials { segment: 32 << 10, ..small },
            Dials { margin: 6 << 10, ..small },
            Dials { cap: 20 << 10, ..small },
            Dials { cap: 0, ..small },
            Dials { piece: 0, ..small },
            Dials { row: 10, ..small },
        ] {
            assert_eq!(bad.check().map_err(|e| e.kind()), Err(io::ErrorKind::InvalidInput), "{bad:?}");
        }
    }

    #[test]
    fn the_off_form_of_7_moves_a_cut_after_its_entries() {
        let rows = vec![
            Row { chain: 5, group: G, body: RowBody::Cut { from: 2 } },
            entry(6, 2, Vec::new()),
            entry(7, 3, Vec::new()),
        ];
        let moved = cut_after_its_entries(rows);
        assert!(matches!(moved[2].body, RowBody::Cut { from: 2 }));
        assert_eq!(moved.iter().map(|r| r.chain).collect::<Vec<_>>(), [5, 6, 7]);
    }
}
