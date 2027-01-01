//! The tape on disk (spec/SHELL.md 2.9): the tape writer thread, the
//! kernel thread's end of it, and the record of what a life's Node was
//! made with.
//!
//! The kernel's `Tape` is filled at Node's door (RECORDER 2.1). After a
//! step whose buffer holds `hand` bytes or more, the kernel thread swaps
//! it for an empty one and hands it to the writer through a `PortOut`
//! ([`TapeEnd`]), as it hands rows to the journal. A quiet thread's goes at
//! a tick, `age_ns` after its last hand, once it holds more than ticks, so
//! a hard kill loses little of its tape too (2.15). The writer writes each
//! buffer whole at the end of the life's tape file by one positioned
//! write, never flushed, and hands the buffer back emptied. A file is
//! SHAPES 6.2's header, what stood as it began ([`crate::stood`]) and whole
//! events, in the start's recording folder
//! `runs/<time>/` (spec/DISK.md 2.1), named `tape-<k>-<n>` for kernel
//! thread `k` by the number of its first event in the life; a new one
//! begins before a
//! buffer once the one being written holds `roll` bytes, and after each
//! roll the life's oldest files go while its files hold more than
//! `window`. A write that fails ends the life's tape: the writer lets every
//! later buffer go, counted, and still hands each back, so the kernel
//! thread never waits on it.
//!
//! Each life also writes `node-<k>` ([`Made`]) there, one line of text:
//! what its Node was made with, so a replay of its tape makes the same
//! Node. A root is then a trace as it stands ([`Trace`]): each life's tape
//! files joined behind one header, its `node-<k>`, and each server start's
//! journal rows, read with the readers the world's traces are read with.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use kernel::found::{Dir, Held};
use kernel::NodeOpts;
use wire::num::len64;
use wire::start::Range;
use wire::tape::Header;

use crate::dir::{chain_of, segments, Files};
use crate::disk::{found, Disk, Handle};
use crate::parts::Numbers;
use crate::port::{Gone, PortIn, PortOut, Taker, Weigh};
use crate::read::whole;
use crate::root;
use crate::saves::SavedRows;
use crate::stood::Standing;

pub use crate::stood::events_in;

/// The tape's dials (SHELL 2.9; each a first value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A buffer is handed once it holds this many bytes: 64 KiB.
    pub hand: usize,
    /// A buffer that holds an input which is no tick is handed at a tick
    /// once this many nanoseconds have passed since the last hand: 200 ms.
    pub age_ns: u64,
    /// The writer's queue, in buffers: 256.
    pub queue: usize,
    /// A file's roll size, in bytes: 64 MiB.
    pub roll: u64,
    /// The most bytes this life's tape files hold together after a roll:
    /// 1 GiB.
    pub window: u64,
    /// The emptied buffers the kernel thread keeps for its next swaps: 4.
    pub keep: usize,
    /// The longest a stop (a clean stop or a kernel fault's) gives the
    /// writer to write what it was handed, in nanoseconds: 10 s.
    pub wait_ns: u64,
}

impl Dials {
    /// The shell's first values.
    pub const SHELL: Dials = Dials {
        hand: 64 << 10,
        age_ns: 200_000_000,
        queue: 256,
        roll: 64 << 20,
        window: 1 << 30,
        keep: 4,
        wait_ns: 10_000_000_000,
    };

    /// Whether the dials hold together: a buffer of one byte or more, a
    /// queue, and a roll past a file's header, within the window.
    ///
    /// # Errors
    /// `InvalidInput`, saying which.
    pub fn check(&self) -> io::Result<()> {
        let bad = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, format!("tape dials: {why}")));
        if self.hand == 0 || self.queue == 0 {
            return bad("a buffer and a queue of one or more");
        }
        if self.roll <= u64::from(wire::file::HEADER) || self.roll > self.window {
            return bad("a roll past a header and within the window");
        }
        Ok(())
    }
}

/// What the writer counts, for tests and `bare`'s stop line.
#[derive(Debug, Default)]
pub struct Counts {
    /// Buffers the writer took and is done with, written or let go.
    pub done: AtomicU64,
    /// Bytes written, the files' headers among them.
    pub written: AtomicU64,
    /// Events written, digests among them.
    pub events: AtomicU64,
    /// Bytes let go: after a failed write ended the tape, and the tail a
    /// halt that is no clean stop and no kernel fault dropped.
    pub lost: AtomicU64,
    /// Tape files made.
    pub files: AtomicU64,
    /// Tape files the window removed.
    pub removed: AtomicU64,
    /// The error that ended the tape, once one did.
    pub failed: OnceLock<String>,
}

/// A tape buffer a kernel thread handed: its thread and its bytes.
#[derive(Debug)]
pub struct Handed {
    /// The kernel thread's number in the life.
    pub thread: u64,
    /// Its bytes, whole events.
    pub buf: Vec<u8>,
}

impl Weigh for Handed {
    fn weight(&self) -> usize {
        self.buf.len()
    }
}

/// A kernel thread's end as the writer learns it: its thread, where its
/// buffers go back, and its count of buffers done.
type Join = (u64, Sender<Vec<u8>>, Arc<AtomicU64>);

/// The tape writer's thread, and its queues, from which each kernel
/// thread's end is made (spec/SHELL.md 2.15).
#[derive(Debug)]
pub struct TapeWriter {
    tx: Option<SyncSender<Handed>>,
    joins: Option<Sender<Join>>,
    counts: Arc<Counts>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    dials: Dials,
}

impl TapeWriter {
    /// Starts the writer for this life's folder.
    ///
    /// # Errors
    /// `InvalidInput` for dials that do not hold together; the system's
    /// error when the thread cannot start.
    pub fn start(files: Files, dials: Dials) -> io::Result<TapeWriter> {
        dials.check()?;
        let (tx, rx) = mpsc::sync_channel(dials.queue);
        let (jtx, joins) = mpsc::channel();
        let counts = Arc::new(Counts::default());
        let stop = Arc::new(AtomicBool::new(false));
        let header = Header { epoch: files.word(), member: files.member() };
        let mut w = Writer {
            files,
            header,
            dials,
            counts: Arc::clone(&counts),
            streams: BTreeMap::new(),
            events: 0,
            kept: VecDeque::new(),
            held: 0,
            ended: false,
        };
        let st = Arc::clone(&stop);
        let thread = thread::Builder::new().name("fero-tape".into()).spawn(move || w.run(&rx, &joins, &st))?;
        Ok(TapeWriter { tx: Some(tx), joins: Some(jtx), counts, stop, thread: Some(thread), dials })
    }

    /// Kernel thread `thread`'s end, with an outbox of `cap` bytes; one a
    /// thread, its buffers written to its own files, `tape-<k>-<n>`.
    /// None once the writer stopped.
    pub fn end(&self, thread: u64, cap: usize) -> Option<TapeEnd> {
        let tx = self.tx.clone()?;
        let (btx, back) = mpsc::channel();
        let done = Arc::new(AtomicU64::new(0));
        self.joins.as_ref()?.send((thread, btx, Arc::clone(&done))).ok()?;
        let taker = self.thread.as_ref().map(|t| Taker::Park(t.thread().clone()));
        Some(TapeEnd {
            thread,
            out: PortOut::new(tx, cap, taker),
            back: PortIn::new(back),
            spares: (0..self.dials.keep).map(|_| Vec::with_capacity(self.dials.hand * 2)).collect(),
            handed: 0,
            more: false,
            seen: 0,
            at: 0,
            done,
            counts: Arc::clone(&self.counts),
            dials: self.dials,
        })
    }

    /// What the writer counts.
    #[must_use]
    pub fn counts(&self) -> &Arc<Counts> {
        &self.counts
    }

    /// Stops the thread once it has written every buffer it was given, as
    /// a drop does.
    pub fn stop(self) {}
}

impl Drop for TapeWriter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.tx = None;
        self.joins = None;
        crate::port::finish(self.thread.take());
    }
}

/// The file being written: its handle, its size and its name.
#[derive(Debug)]
struct Open {
    handle: Handle,
    size: u64,
    name: String,
}

/// One kernel thread's stream of files.
#[derive(Debug, Default)]
struct Stream {
    /// Its events written so far in the life: its next file's number.
    events: u64,
    /// What they leave standing, which its next file begins with.
    standing: Standing,
    open: Option<Open>,
    /// Where its buffers go back.
    back: Option<Sender<Vec<u8>>>,
    /// Its buffers done.
    done: Arc<AtomicU64>,
}

/// The writer thread's state.
#[derive(Debug)]
struct Writer {
    files: Files,
    header: Header,
    dials: Dials,
    counts: Arc<Counts>,
    /// Each kernel thread's stream, by its number.
    streams: BTreeMap<u64, Stream>,
    /// Events written so far in the life, every thread's.
    events: u64,
    /// This life's tape files, oldest first, with their sizes.
    kept: VecDeque<(String, u64)>,
    /// Their sizes together.
    held: u64,
    /// A write failed: the tape has ended.
    ended: bool,
}

impl Writer {
    /// Takes buffers until every end hangs up, or the stop comes with none
    /// left; parks when there is none. A thread's end is joined before its
    /// first buffer, since it is told before the end is made.
    fn run(&mut self, rx: &Receiver<Handed>, joins: &Receiver<Join>, stop: &AtomicBool) {
        loop {
            match rx.try_recv() {
                Ok(Handed { thread, buf: mut b }) => {
                    while let Ok((t, back, done)) = joins.try_recv() {
                        self.streams.insert(t, Stream { back: Some(back), done, ..Stream::default() });
                    }
                    self.write(thread, &b);
                    self.counts.done.fetch_add(1, Ordering::AcqRel);
                    b.clear();
                    if let Some(st) = self.streams.get(&thread) {
                        st.done.fetch_add(1, Ordering::AcqRel);
                        // An end that hung up keeps no spares.
                        if let Some(back) = &st.back {
                            let _ = back.send(b);
                        }
                    }
                }
                Err(TryRecvError::Empty) => {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    thread::park();
                }
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }

    /// One buffer of thread `thread`: written, or let go once the tape has
    /// ended.
    fn write(&mut self, thread: u64, b: &[u8]) {
        if !self.ended {
            match self.put(thread, b) {
                Ok(()) => return,
                Err(e) => {
                    self.ended = true;
                    let _ = self.counts.failed.set(e.to_string());
                }
            }
        }
        self.counts.lost.fetch_add(len64(b), Ordering::AcqRel);
    }

    fn put(&mut self, thread: u64, b: &[u8]) -> io::Result<()> {
        let st = self.streams.entry(thread).or_default();
        if st.open.as_ref().is_none_or(|o| o.size >= self.dials.roll) {
            let (events, mut stood) = (st.events, Vec::new());
            if events > 0 {
                st.standing.put(&mut stood);
            }
            self.roll(thread, events, &stood)?;
        }
        let Some(st) = self.streams.get_mut(&thread) else { return Err(io::Error::other("no tape stream")) };
        let Some(o) = st.open.as_mut() else { return Err(io::Error::other("no tape file")) };
        self.files.disk().write_all_at(&o.handle, o.size, b)?;
        let len = len64(b);
        o.size += len;
        self.held += len;
        let name = o.name.clone();
        if let Some(k) = self.kept.iter_mut().rev().find(|k| k.0 == name) {
            k.1 += len;
        }
        let n = st.standing.pass(b);
        st.events += n;
        self.events += n;
        self.counts.written.fetch_add(len, Ordering::AcqRel);
        self.counts.events.store(self.events, Ordering::Release);
        Ok(())
    }

    /// A new file of thread `thread`, its header and what stood first, named
    /// by the thread's events so far; then the window, over every thread's files.
    fn roll(&mut self, thread: u64, events: u64, stood: &[u8]) -> io::Result<()> {
        let name = format!("tape-{thread}-{events}");
        let handle = self.files.create_run(&name)?;
        let mut head = Vec::new();
        wire::tape::put_header(&mut head, &self.header);
        head.extend_from_slice(stood);
        self.files.disk().write_all_at(&handle, 0, &head)?;
        let size = len64(&head);
        if let Some(st) = self.streams.get_mut(&thread) {
            st.open = Some(Open { handle, size, name: name.clone() });
        }
        self.kept.push_back((name, size));
        self.held += size;
        self.counts.files.fetch_add(1, Ordering::AcqRel);
        self.counts.written.fetch_add(size, Ordering::AcqRel);
        // The oldest go while the life's files hold more than the window;
        // never a file a thread still writes.
        while self.held > self.dials.window && self.kept.len() > 1 {
            let Some((old, size)) = self.kept.pop_front() else { break };
            if self.streams.values().any(|st| st.open.as_ref().is_some_and(|o| o.name == old)) {
                self.kept.push_front((old, size));
                break;
            }
            match self.files.remove_run(&old) {
                Ok(()) => {
                    self.counts.removed.fetch_add(1, Ordering::AcqRel);
                }
                // Gone already: nothing is kept of it.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                // A file that will not go stays in the list and is tried at
                // the next roll; the tape goes on (SHELL 2.9).
                Err(_) => {
                    self.kept.push_front((old, size));
                    break;
                }
            }
            self.held -= size;
        }
        Ok(())
    }
}

/// The kernel thread's end of the tape writer: its queue's `PortOut`, the
/// buffers it hands back, and the spares kept for the next swaps.
#[derive(Debug)]
pub struct TapeEnd {
    /// The kernel thread whose end it is.
    thread: u64,
    out: PortOut<Handed>,
    back: PortIn<Vec<u8>>,
    spares: Vec<Vec<u8>>,
    /// Buffers handed, the outbox's among them.
    handed: u64,
    /// The buffer holds an input that is no tick.
    more: bool,
    /// `handed` at the last look at the buffer's age, and that look's time
    /// or the last hand's by age.
    seen: u64,
    at: u64,
    /// This end's buffers the writer is done with.
    done: Arc<AtomicU64>,
    counts: Arc<Counts>,
    dials: Dials,
}

impl TapeEnd {
    /// After a step: `buf` handed and swapped for an empty one, once it
    /// holds the dial's bytes or more.
    ///
    /// # Errors
    /// [`Gone`] when the writer hung up.
    pub fn after(&mut self, buf: &mut Vec<u8>) -> Result<(), Gone> {
        if buf.len() < self.dials.hand {
            return Ok(());
        }
        self.give(buf)
    }

    /// The buffer holds an input that is no tick, so its age counts.
    pub const fn more(&mut self) {
        self.more = true;
    }

    /// At a tick at `now`: `buf` handed when it holds an input that is no
    /// tick and `age_ns` has passed since the last hand (spec/SHELL.md
    /// 2.9). A hand by size is seen here, at the next look, so no step
    /// reads a clock for it.
    ///
    /// # Errors
    /// [`Gone`] when the writer hung up.
    pub fn aged(&mut self, buf: &mut Vec<u8>, now: u64) -> Result<(), Gone> {
        if self.seen != self.handed {
            (self.seen, self.at) = (self.handed, now);
        }
        if !self.more || now.saturating_sub(self.at) < self.dials.age_ns {
            return Ok(());
        }
        self.give(buf)?;
        (self.seen, self.at) = (self.handed, now);
        Ok(())
    }

    /// When [`TapeEnd::aged`] next hands the buffer, in steady nanoseconds,
    /// for the end of a park past a tick (spec/HEAL.md 2.9, "A thread's
    /// turns and its park"): none while it holds ticks alone. A hand by
    /// size since the last look makes it early, never late.
    #[must_use]
    pub const fn age_due(&self) -> Option<u64> {
        if self.more {
            Some(self.at.saturating_add(self.dials.age_ns))
        } else {
            None
        }
    }

    /// Hands `buf` now, whatever it holds (a stop's last bytes), and swaps
    /// it for an empty one; nothing when it is empty. The buffers back are
    /// taken here: they are no work, so they ring no bell.
    ///
    /// # Errors
    /// [`Gone`] when the writer hung up.
    pub fn give(&mut self, buf: &mut Vec<u8>) -> Result<(), Gone> {
        while let Ok(Some(b)) = self.back.try_recv() {
            if self.spares.len() < self.dials.keep {
                self.spares.push(b);
            }
        }
        self.more = false;
        if buf.is_empty() {
            return Ok(());
        }
        let next = self.spares.pop().unwrap_or_else(|| Vec::with_capacity(self.dials.hand * 2));
        let full = std::mem::replace(buf, next);
        self.handed += 1;
        self.out.try_send(Handed { thread: self.thread, buf: full })
    }

    /// A halt that is no clean stop and no kernel fault (SHELL 2.9): the
    /// buffer not yet handed and the buffers in the outbox are not
    /// written, since the disk may be full and the dir may no longer be
    /// ours; their bytes are counted lost.
    pub fn drop_tail(&mut self, buf: &mut Vec<u8>) {
        let held = u64::try_from(self.out.held()).unwrap_or(u64::MAX);
        self.counts.lost.fetch_add(len64(buf).saturating_add(held), Ordering::AcqRel);
        buf.clear();
    }

    /// Tries the outbox; true when it is empty.
    ///
    /// # Errors
    /// [`Gone`] when the writer hung up.
    pub fn flush(&mut self) -> Result<bool, Gone> {
        self.out.flush()
    }

    /// The outbox is past its cap (SHELL 2.1's pause, its fourth cause).
    #[must_use]
    pub fn over(&self) -> bool {
        self.out.over()
    }

    /// The outbox is at half its cap or under.
    #[must_use]
    pub fn under_half(&self) -> bool {
        self.out.under_half()
    }

    /// Whether the writer is done with every buffer this end handed: none
    /// waits in the outbox, and the writer counted each.
    #[must_use]
    pub fn written(&self) -> bool {
        self.out.waiting() == 0 && self.done.load(Ordering::Acquire) >= self.handed
    }

    /// The buffers that wait in the outbox for the writer's queue to have
    /// room.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.out.waiting()
    }

    /// The buffers kept for the next swaps.
    #[must_use]
    pub fn spares(&self) -> usize {
        self.spares.len()
    }

    /// The dials.
    #[must_use]
    pub const fn dials(&self) -> &Dials {
        &self.dials
    }
}

/// What a life's Node was made with (SHELL 2.9; `runs/<time>/node-<k>`):
/// one line of text, written once before the life's first step, so a
/// replay of the life's tape makes the same Node. Its `Debug` shows
/// neither `key` nor `seed`, as `Key`'s shows `Key(..)`.
#[derive(Clone, PartialEq, Eq)]
pub struct Made {
    /// The tape's digest spacing.
    pub every: u32,
    /// This server's place in `hosts`.
    pub me: usize,
    /// The cluster's addresses, in order.
    pub hosts: Vec<String>,
    /// `NodeOpts.disks`: each host's disk id the dir keeps, in `hosts`'
    /// order (`hosts::Kept`); none for this server's and one not kept.
    pub disks: Vec<Option<[u8; 16]>>,
    /// `NodeOpts.seed`.
    pub seed: [u8; 16],
    /// `NodeOpts.index_key`'s bytes: the life's key for its key indexes
    /// (kernel DESIGN 2.2, "The key index's hash, keyed").
    pub key: [u8; 16],
    /// Node's Raft dials, the life's first chain number among them.
    pub raft: kernel::Dials,
    /// `NodeOpts.one_box`: whether the settings name one box (spec/HEAL.md
    /// 2.3, "The one-box check").
    pub one_box: bool,
    /// `NodeOpts.ids`: each table's id the root held at boot, rising
    /// by name, the front's and the one Node's; none for a thread that
    /// holds groups (spec/HEAL.md 2.3, "Wired in Node and `io`").
    pub ids: Vec<Id>,
    /// `flow`'s dials.
    pub flow: kernel::flow::Dials,
    /// `NodeOpts.fresh_ms`.
    pub fresh_ms: u64,
    /// `NodeOpts.session_ms`.
    pub session_ms: u64,
    /// `NodeOpts.election_ms`.
    pub election_ms: u64,
    /// The project.
    pub project: String,
    /// The kernel thread's number in the life: 0 under `one`, and the
    /// front's under `group`.
    pub thread: u64,
    /// The group its Node holds, as the record writes it: `all` under
    /// `one`, `none` for the front, `<32 hex resource id>:<group>` for a
    /// group's thread, and `opened` for a shared one, whose groups are
    /// those its tape opens (spec/SHELL.md 2.15).
    pub group: String,
    /// The setting the life runs.
    pub threads: Threads,
}

/// One table's id the root held at boot ([`kernel::Known`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Id {
    /// The name.
    pub name: String,
    /// The candidate or the id.
    pub dir: Dir,
    /// What the journal holds of the id's home group.
    pub home: Held,
}

/// Where a server runs its groups (spec/SHELL.md 2.15): every group on one
/// kernel thread, or a kernel thread a group beside the front thread, or a
/// fixed number of kernel threads that the groups share, beside the front
/// (spec/SHELL.md 2.15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Threads {
    /// Every group on one kernel thread, thread 0.
    #[default]
    One,
    /// A kernel thread a group, and the front, thread 0, which holds none.
    Group,
    /// At most this many kernel threads that hold groups, 2 or more, and
    /// the front, thread 0, which holds none.
    Shared(u64),
}

impl Threads {
    /// `Shared` with a kernel thread for each processor this process may
    /// use, and at least 2 (spec/SHELL.md 2.15).
    #[must_use]
    pub fn shared() -> Threads {
        Threads::Shared(thread::available_parallelism().map_or(2, |n| n.get() as u64).max(2))
    }

    /// The setting a word names, `shared` with as many threads as
    /// [`Threads::shared`] says.
    #[must_use]
    pub fn of(word: &str) -> Option<Threads> {
        match word {
            "one" => Some(Threads::One),
            "group" => Some(Threads::Group),
            "shared" => Some(Threads::shared()),
            _ => None,
        }
    }

    /// The setting's word: `one`, `group` or `shared`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Threads::One => "one",
            Threads::Group => "group",
            Threads::Shared(_) => "shared",
        }
    }

    /// The most kernel threads that hold groups, the front apart: none
    /// under `group`, whose threads are as many as its groups, and under
    /// `one`, which has no other thread.
    #[must_use]
    pub const fn most(self) -> Option<u64> {
        match self {
            Threads::Shared(t) => Some(t),
            Threads::One | Threads::Group => None,
        }
    }
}

/// A secret's place in a `Debug`: its name and `(..)`, no byte of it.
struct Hidden(&'static str);

impl core::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}(..)", self.0)
    }
}

impl core::fmt::Debug for Made {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Made")
            .field("every", &self.every)
            .field("me", &self.me)
            .field("hosts", &self.hosts)
            .field("disks", &self.disks)
            .field("seed", &Hidden("Seed"))
            .field("key", &Hidden("Key"))
            .field("raft", &self.raft)
            .field("flow", &self.flow)
            .field("fresh_ms", &self.fresh_ms)
            .field("session_ms", &self.session_ms)
            .field("election_ms", &self.election_ms)
            .field("project", &self.project)
            .field("thread", &self.thread)
            .field("group", &self.group)
            .field("threads", &self.threads)
            .finish()
    }
}

/// The record's first words (SHAPES 6.1); a reader refuses any other.
const MADE_HEAD: &str = "fero-node 6";

impl Made {
    /// The record's name in a start's recording folder, for kernel thread
    /// `thread`.
    #[must_use]
    pub fn name(thread: u64) -> String {
        format!("node-{thread}")
    }

    /// The record's line, with its end.
    #[must_use]
    pub fn line(&self) -> String {
        let r = &self.raft;
        let f = &self.flow;
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let transfer = r.transfer.map_or_else(|| "none".to_string(), |(g, s)| format!("{g}:{s}"));
        let cores = self.threads.most().map_or_else(String::new, |t| format!(" cores={t}"));
        let disks: Vec<String> = self.disks.iter().map(|d| d.as_ref().map_or_else(|| "-".into(), |d| hex(d))).collect();
        let mut ids = String::new();
        wire::ids::put_ids(&mut ids, self.ids.iter().map(|i| (i.name.as_str(), i.dir, i.home)));
        format!(
            "{MADE_HEAD} every={} me={} hosts={} disks={} seed={} key={} held={} box={} ids={ids} thread={} group={} threads={}{cores} first={} \
             tick-ms={} committed={} inflight={} uncommitted={} grant={} memory={} ping-ms={} ping-most-ms={} \
             restore-at-open=1 ping-idle={} transfer={} ring={} queue={} part={} frame={} past={} fresh-ms={} \
             session-ms={} election-ms={} project={}\n",
            self.every,
            self.me,
            self.hosts.join(","),
            disks.join(","),
            hex(&self.seed),
            hex(&self.key),
            u8::from(r.held),
            u8::from(self.one_box),
            self.thread,
            self.group,
            self.threads.word(),
            r.first_chain,
            r.tick_ms,
            r.committed_per_ready,
            r.inflight_bytes,
            r.uncommitted,
            r.grant,
            r.memory_cap,
            r.ping_ms,
            r.ping_most_ms,
            u8::from(r.ping_idle),
            transfer,
            f.ring_cap,
            f.queue_cap,
            f.part_cap,
            f.frame_budget,
            f.past_cap,
            self.fresh_ms,
            self.session_ms,
            self.election_ms,
            hex(self.project.as_bytes()),
        )
    }

    /// Reads a record's text.
    ///
    /// # Errors
    /// What does not read, by name.
    pub fn parse(text: &str) -> Result<Made, String> {
        let body = text
            .strip_suffix('\n')
            .and_then(|t| t.strip_prefix(MADE_HEAD))
            .and_then(|t| t.strip_prefix(' '))
            .ok_or("node settings: not one line that begins `fero-node 6`")?;
        let mut fields = body.split(' ');
        let mut next = |key: &str| -> Result<&str, String> {
            let f = fields.next().ok_or(format!("node settings: no `{key}`"))?;
            f.strip_prefix(key).and_then(|v| v.strip_prefix('=')).ok_or(format!("node settings: `{f}` is not `{key}`"))
        };
        let num = |key: &str, v: &str| v.parse::<u64>().map_err(|_| format!("node settings: `{key}={v}`"));
        let flag = |key: &str, v: &str| match v {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(format!("node settings: `{key}={v}`")),
        };
        let unhex = |key: &str, v: &str| -> Result<Vec<u8>, String> {
            let bad = || format!("node settings: `{key}={v}`");
            if !v.len().is_multiple_of(2) {
                return Err(bad());
            }
            (0..v.len())
                .step_by(2)
                .map(|i| v.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()).ok_or_else(bad))
                .collect()
        };
        let every = num("every", next("every")?)?;
        let me = num("me", next("me")?)?;
        let hosts: Vec<String> = next("hosts")?.split(',').map(String::from).collect();
        let disk = |v: &str| -> Result<Option<[u8; 16]>, String> {
            if v == "-" {
                return Ok(None);
            }
            let d = unhex("disks", v)?;
            d.try_into().map(Some).map_err(|_| format!("node settings: a disk id `{v}` not of 16 bytes"))
        };
        let disks = next("disks")?.split(',').map(disk).collect::<Result<Vec<_>, String>>()?;
        if disks.len() != hosts.len() {
            return Err(format!("node settings: {} disk ids for {} hosts", disks.len(), hosts.len()));
        }
        let seed = unhex("seed", next("seed")?)?;
        let seed: [u8; 16] = seed.try_into().map_err(|_| "node settings: a seed not of 16 bytes".to_string())?;
        let key = unhex("key", next("key")?)?;
        let key: [u8; 16] = key.try_into().map_err(|_| "node settings: a key not of 16 bytes".to_string())?;
        let held = flag("held", next("held")?)?;
        let one_box = flag("box", next("box")?)?;
        let ids = next("ids")?;
        let ids = wire::ids::read_ids(ids).ok_or_else(|| format!("node settings: `ids={ids}`"))?;
        let ids = ids.into_iter().map(|(name, dir, home)| Id { name, dir, home }).collect();
        let thread = num("thread", next("thread")?)?;
        let group = next("group")?.to_string();
        let threads = match next("threads")? {
            "one" => Threads::One,
            "group" => Threads::Group,
            "shared" => match num("cores", next("cores")?)? {
                t @ 2.. => Threads::Shared(t),
                t => return Err(format!("node settings: `cores={t}`")),
            },
            other => return Err(format!("node settings: `threads={other}`")),
        };
        let first_chain = num("first", next("first")?)?;
        let mut raft = kernel::Dials { first_chain, held, ..kernel::Dials::default() };
        raft.tick_ms = num("tick-ms", next("tick-ms")?)?;
        raft.committed_per_ready = num("committed", next("committed")?)?;
        raft.inflight_bytes = num("inflight", next("inflight")?)?;
        raft.uncommitted = num("uncommitted", next("uncommitted")?)?;
        raft.grant = num("grant", next("grant")?)?;
        raft.memory_cap = num("memory", next("memory")?)?;
        raft.ping_ms = num("ping-ms", next("ping-ms")?)?;
        raft.ping_most_ms = num("ping-most-ms", next("ping-most-ms")?)?;
        // Every life restores its copies at their open, and the field says so.
        if !flag("restore-at-open", next("restore-at-open")?)? {
            return Err("node settings: `restore-at-open=0`".into());
        }
        raft.ping_idle = flag("ping-idle", next("ping-idle")?)?;
        raft.transfer = match next("transfer")? {
            "none" => None,
            t => {
                let bad = || format!("node settings: `transfer={t}`");
                let (g, s) = t.split_once(':').ok_or_else(bad)?;
                Some((g.parse().map_err(|_| bad())?, s.parse().map_err(|_| bad())?))
            }
        };
        let flow = kernel::flow::Dials {
            ring_cap: num("ring", next("ring")?)?,
            queue_cap: num("queue", next("queue")?)?,
            part_cap: num("part", next("part")?)?,
            frame_budget: num("frame", next("frame")?)?,
            past_cap: num("past", next("past")?)?,
        };
        let fresh_ms = num("fresh-ms", next("fresh-ms")?)?;
        let session_ms = num("session-ms", next("session-ms")?)?;
        let election_ms = num("election-ms", next("election-ms")?)?;
        let project = unhex("project", next("project")?)?;
        let project = String::from_utf8(project).map_err(|_| "node settings: a project not UTF-8".to_string())?;
        if let Some(f) = fields.next() {
            return Err(format!("node settings: `{f}` past the last field"));
        }
        Ok(Made {
            every: u32::try_from(every).map_err(|_| format!("node settings: `every={every}`"))?,
            me: usize::try_from(me).map_err(|_| format!("node settings: `me={me}`"))?,
            hosts,
            disks,
            seed,
            key,
            raft,
            one_box,
            ids,
            flow,
            fresh_ms,
            session_ms,
            election_ms,
            project,
            thread,
            group,
            threads,
        })
    }

    /// Writes the record in this start's recording folder, once, with no
    /// flush.
    ///
    /// # Errors
    /// The disk's error (`AlreadyExists` for a second write).
    pub fn write(&self, files: &Files) -> io::Result<()> {
        let h = files.create_run(&Made::name(self.thread))?;
        files.disk().write_all_at(&h, 0, self.line().as_bytes())
    }

    /// Reads kernel thread `thread`'s record from a start's recording
    /// folder.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` for a record that does not read.
    pub fn read(disk: &dyn Disk, folder: &Path, thread: u64) -> io::Result<Made> {
        let h = disk.open_read(&folder.join(Made::name(thread)))?;
        let bytes = disk.read_all(&h)?;
        let text = String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"))?;
        Made::parse(&text).map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))
    }

    /// `ids` as Node takes them, for [`Made::opts`].
    #[must_use]
    pub fn known(&self) -> Vec<kernel::Known<'_>> {
        self.ids.iter().map(|i| kernel::Known { name: &i.name, dir: i.dir, home: i.home }).collect()
    }

    /// Node's options: these, with this server's member id, its disk id,
    /// the cluster's members (`names::Cluster::for_node`) and `ids`
    /// ([`Made::known`]).
    #[must_use]
    pub fn opts<'a>(
        &'a self,
        member: [u8; 16],
        disk: [u8; 16],
        members: &'a [wire::answer::Member<'a>],
        ids: &'a [kernel::Known<'a>],
    ) -> NodeOpts<'a> {
        NodeOpts {
            project: &self.project,
            member,
            disk,
            seed: self.seed,
            index_key: kernel::index::Key::new(self.key),
            members,
            disks: &self.disks,
            dials: self.flow,
            fresh_ms: self.fresh_ms,
            session_ms: self.session_ms,
            election_ms: self.election_ms,
            consensus: self.raft,
            threads: match self.threads {
                Threads::One => kernel::Threads::One,
                Threads::Group | Threads::Shared(_) => kernel::Threads::Group { thread: self.thread },
            },
            ids,
            one_box: self.one_box,
        }
    }

    /// The group its Node holds under `group`: the resource id and the
    /// group number; none for the front, under `one` and for a shared
    /// thread.
    #[must_use]
    pub fn holds(&self) -> Option<([u8; 16], u16)> {
        let (id, g) = self.group.split_once(':')?;
        let mut out = [0u8; 16];
        if id.len() != 32 {
            return None;
        }
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(id.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        Some((out, g.parse().ok()?))
    }
}

/// One kernel thread of one server start of a root read back as a trace.
#[derive(Debug)]
pub struct Traced {
    /// The life: its start's place among the root's recordings, from 1,
    /// in the order of their times.
    pub epoch: u64,
    /// The kernel thread's number in the life.
    pub thread: u64,
    /// The life's first chain number, as its journal's first segment
    /// names it; none when the start wrote no journal.
    pub first: Option<u64>,
    /// Its recording folder, `runs/<time>/`.
    pub folder: PathBuf,
    /// Its tape: the first file's header, then each file's events in
    /// order, a torn last event cut. Empty when the life left no tape
    /// file.
    pub tape: Vec<u8>,
    /// The bytes of a torn last event cut.
    pub torn: u64,
    /// Its tape files, each by its first event's number.
    pub files: Vec<u64>,
    /// The number of the first event `tape` holds: 0 for a whole tape.
    /// Above 0 the window removed the life's first files, and the tape
    /// cannot be replayed (SHELL 2.9).
    pub from: u64,
    /// What its Node was made with.
    pub made: Made,
}

/// A record's name read back: the thread's number.
fn made_of(name: &str) -> Option<u64> {
    name.strip_prefix("node-")?.parse().ok()
}

/// One server start's journal: its life, its first chain number, and its
/// rows' whole bytes in chain order.
pub type Journal = (u64, u64, Vec<Vec<u8>>);

/// A group's rows as a life may have read them ([`Trace::taken`]): each its
/// chain number when it is the life's own, else 0; its number in a read-back
/// or a log read; and its whole bytes. Then its saved rows files.
pub type Taken<'t> = (wire::tape::Group, Vec<(u64, u64, &'t [u8])>, Vec<Saves<'t>>);

/// A saved rows file (DISK 2.7), by its hold's number, its word and its
/// index; how many of the rows lie before the first past its mark; and its
/// bytes.
pub type Saves<'t> = ((u64, u64, u64), u64, &'t [u8]);

/// A root read back as a trace (SHELL 2.9): each life's kernel threads'
/// tapes and `node-<k>`, and each server start's journal rows.
#[derive(Debug, Default)]
pub struct Trace {
    /// Each kernel thread of each life that wrote its `node-<k>`, in
    /// epoch order, then thread order.
    pub lives: Vec<Traced>,
    /// Each start's journal, in epoch order: its epoch, its first chain
    /// number, and its rows' whole bytes in chain order, read from its
    /// segments to where the chain stops.
    pub journals: Vec<Journal>,
    /// Each start's place and its word.
    pub words: Vec<(u64, u64)>,
    /// The journals of starts a `start` names whose recordings are gone, as a
    /// power cut may leave them, by their words.
    pub unrecorded: Vec<(u64, Journal)>,
    /// Each table group's newest `start`: its group and the ranges it
    /// names, its taker's own last ([`Trace::taken`]).
    pub starts: Vec<(wire::tape::Group, Vec<Range>)>,
    /// Every saved rows file of those groups, and its bytes.
    pub saved: Vec<(SavedRows, Vec<u8>)>,
}

/// A file read from its start a piece at a time.
struct Pieces<'d> {
    disk: &'d dyn Disk,
    h: Handle,
    bytes: Vec<u8>,
}

impl Pieces<'_> {
    /// The next piece onto `bytes`; false at the file's end.
    fn more(&mut self) -> io::Result<bool> {
        let at = self.bytes.len();
        self.bytes.resize(at + PIECE, 0);
        let got =
            self.disk.read_at(&self.h, len64(&self.bytes) - PIECE as u64, self.bytes.get_mut(at..).unwrap_or_default());
        self.bytes.truncate(at + *got.as_ref().unwrap_or(&0));
        Ok(got? > 0)
    }
}

/// A piece: 1 MiB.
const PIECE: usize = 1 << 20;

fn bad(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Trace {
    /// Reads the root at `dir`: each server start by its recording
    /// `runs/<time>/`, in the order of their times, and its journal's
    /// segments in `data/#log/`. A start's word is its record's while the
    /// record stands, else its tape's header's (a clean stop deletes the
    /// record, DISK 2.6).
    ///
    /// # Errors
    /// The disk's error; `InvalidData` for a recording not named by a
    /// time, a tape file that does not read, whose header is not its
    /// life's first file's, that is not named by its first event's number
    /// or holds a torn event but at the end of the last file, or a tape
    /// with no `node-<k>`.
    pub fn read(disk: &dyn Disk, dir: &Path) -> io::Result<Trace> {
        let log = dir.join(root::DATA).join(root::LOG);
        let names = found(disk.list(&log))?.unwrap_or_default();
        let records = root::starts(disk, &log, &names)?;
        let runs = dir.join(root::RUNS);
        let mut recorded: Vec<(u64, String)> = Vec::new();
        for name in found(disk.list(&runs))?.unwrap_or_default() {
            let made = name
                .parse()
                .map_err(|_| bad(format!("{}: a recording of no server start", runs.join(&name).display())))?;
            recorded.push((made, name));
        }
        recorded.sort_unstable();
        let mut t = Trace::default();
        for (k, (made, name)) in (1..).zip(recorded) {
            let folder = runs.join(&name);
            let names = disk.list(&folder)?;
            let word = match records.iter().find(|(_, r)| r.made == made) {
                Some((w, _)) => Some(*w),
                None => Trace::word(disk, &folder, &names)?,
            };
            let journal = word.map_or(Ok(None), |w| Trace::journal(disk, &log, k, w))?;
            let first = journal.as_ref().map(|j| j.1);
            t.words.extend(word.map(|w| (k, w)));
            if let Some(rows) = journal {
                t.journals.push(rows);
            }
            let mut threads: Vec<u64> = names.iter().filter_map(|n| made_of(n)).collect();
            threads.sort_unstable();
            for n in &names {
                let Some(rest) = n.strip_prefix("tape-") else { continue };
                let thread = rest.split_once('-').and_then(|(t, _)| t.parse::<u64>().ok());
                if !thread.is_some_and(|th| threads.contains(&th)) {
                    return Err(bad(format!("{}: {n} with no node record of its thread", folder.display())));
                }
            }
            for thread in threads {
                let made = Made::read(disk, &folder, thread)?;
                let (tape, torn, files) = Trace::tape(disk, &folder, thread, &names)?;
                let from = files.first().copied().unwrap_or(0);
                let folder = folder.clone();
                t.lives.push(Traced { epoch: k, thread, first, folder, tape, torn, files, from, made });
            }
        }
        for (group, folder, ranges) in crate::hold::newest(disk, dir)? {
            t.saved.extend(crate::saves::all(disk, &folder, group)?);
            for word in ranges.iter().map(|r| r.word) {
                let known = t.words.iter().any(|w| w.1 == word) || t.unrecorded.iter().any(|u| u.0 == word);
                let journal = if known { None } else { Trace::journal(disk, &log, 0, word)? };
                t.unrecorded.extend(journal.map(|j| (word, j)));
            }
            t.starts.push((group, ranges));
        }
        Ok(t)
    }

    /// The rows of the root's tables life `epoch` may have read, each
    /// group's apart, in the order the group's newest `start` names them
    /// (DISK 2.3 step 2). A take names the ranges it read after the ones it
    /// found, whichever of the two server starts is the older, and leaves out
    /// one with none of the group's rows. So what the life's restores number
    /// from 1 is the first of these, or of those past the mark of the saved
    /// rows it loaded, and its read-backs' numbers are the same whichever
    /// `start` gave them; none is read past the life's last range.
    #[must_use]
    pub fn taken(&self, epoch: u64) -> Vec<Taken<'_>> {
        let word = self.words.iter().find(|w| w.0 == epoch).map_or(0, |w| w.1);
        let rows_of = |r: &Range, g: wire::tape::Group| -> Vec<(u64, &[u8])> {
            let k = self.words.iter().find(|w| w.1 == r.word).map(|w| w.0);
            let unrecorded = || self.unrecorded.iter().find(|u| u.0 == r.word).map(|u| &u.1);
            let journal = self.journals.iter().find(|j| Some(j.0) == k).or_else(unrecorded);
            let Some((_, first, rows)) = journal else { return Vec::new() };
            let of = |raw: &[u8]| wire::Reader::new(raw).log_row().is_ok_and(|x| x.group == g);
            let held = (*first..).zip(rows).filter(|(c, raw)| (r.lo..=r.hi).contains(c) && of(raw));
            held.map(|(c, raw)| (c, &raw[..])).collect()
        };
        let read = |(g, ranges): &(wire::tape::Group, Vec<Range>)| {
            let mut numbers = Numbers::of(word);
            // A life that wrote none of the group's rows is named nowhere: it
            // read none of a later life's.
            let later = |r: &Range| self.words.iter().any(|w| w.1 == r.word && w.0 > epoch);
            let own = ranges.iter().rposition(|r| numbers.own(r)).map(|k| k + 1);
            let upto = own.or_else(|| ranges.iter().position(later)).unwrap_or(ranges.len());
            let mut out = Vec::new();
            let files: Vec<_> = self.saved.iter().filter(|(s, _)| s.group == *g).collect();
            let mut before = vec![0; files.len()];
            for r in &ranges[..upto] {
                let (past, own) = (numbers.past(r), numbers.own(r));
                let named = |(c, raw): (u64, _)| (if own { c } else { 0 }, c.wrapping_add(past), raw);
                let rows = rows_of(r, *g);
                for ((s, _), n) in
                    files.iter().zip(&mut before).filter(|((s, _), _)| crate::ranges::within(r, s.place()))
                {
                    *n = len64(&out) + len64(&rows[..rows.partition_point(|(c, _)| *c <= s.mark)]);
                }
                out.extend(rows.into_iter().map(named));
            }
            let saved = files.iter().zip(before);
            let saved = saved.map(|((s, b), n)| ((s.file.hold, s.file.word, s.file.index), n, &b[..]));
            (*g, out, saved.collect())
        };
        self.starts.iter().map(read).collect()
    }

    /// A recording's word, from its first tape file's header (SHAPES 6.2:
    /// the epoch field holds the word); none with no tape file.
    fn word(disk: &dyn Disk, folder: &Path, names: &[String]) -> io::Result<Option<u64>> {
        let Some(name) = names.iter().find(|n| n.starts_with("tape-")) else { return Ok(None) };
        let mut file = Pieces { disk, h: disk.open_read(&folder.join(name))?, bytes: Vec::new() };
        file.more()?;
        let header = wire::Reader::new(&file.bytes)
            .tape_header()
            .map_err(|why| bad(format!("{name}'s header does not read: {why:?}")))?;
        Ok(Some(header.epoch))
    }

    /// A kernel thread's tape files joined, checked against each other.
    fn tape(disk: &dyn Disk, folder: &Path, thread: u64, names: &[String]) -> io::Result<(Vec<u8>, u64, Vec<u64>)> {
        let mut files: Vec<u64> =
            names.iter().filter_map(|n| n.strip_prefix(&format!("tape-{thread}-"))?.parse().ok()).collect();
        files.sort_unstable();
        let from = files.first().copied().unwrap_or(0);
        let (mut tape, mut torn, mut events, mut first) = (Vec::new(), 0, from, None);
        for &n in &files {
            let name = format!("tape-{thread}-{n}");
            let mut file = Pieces { disk, h: disk.open_read(&folder.join(&name))?, bytes: Vec::new() };
            while file.more()? {}
            let bytes = file.bytes;
            let read = wire::tape::read(&bytes)
                .map_err(|e| bad(format!("{name} does not read at byte {}: {:?}", e.at, e.why)))?;
            if torn != 0 {
                return Err(bad(format!("a tape file before {name} ends in a torn event")));
            }
            match first {
                None => {
                    wire::tape::put_header(&mut tape, &read.header);
                    first = Some(read.header);
                }
                Some(h) if h != read.header => return Err(bad(format!("{name}'s header is not its life's first's"))),
                Some(_) => {}
            }
            if n != events {
                return Err(bad(format!("{name} begins at event {events}")));
            }
            events += events_in(read.events);
            tape.extend_from_slice(read.events);
            torn = read.torn;
        }
        Ok((tape, torn, files))
    }

    /// A start's journal rows, read from its segments in chain order, each
    /// up to a row that does not read whole, to where the chain stops: a
    /// segment that does not begin where the one before ended. A segment is
    /// made at its full size and rolled with room left, so zeros follow its
    /// last row; it is read a piece at a time and only as far as its rows
    /// go.
    pub fn journal(disk: &dyn Disk, folder: &Path, k: u64, word: u64) -> io::Result<Option<Journal>> {
        let head = usize::try_from(crate::segment::HEAD).unwrap_or(usize::MAX);
        let (mut first, mut next, mut rows) = (None, 0, Vec::new());
        for name in segments(disk, folder, word)? {
            let mut file = Pieces { disk, h: disk.open_read(&folder.join(&name))?, bytes: Vec::new() };
            file.more()?;
            let mut r = wire::Reader::new(&file.bytes);
            let Ok(seg) = r.journal_segment() else { break };
            if chain_of(&name, word) != Some(seg.first) || first.is_some_and(|_| seg.first != next) {
                break;
            }
            if first.is_none() {
                (first, next) = (Some(seg.first), seg.first);
            }
            let mut at = head;
            loop {
                let rest = file.bytes.get(at..).unwrap_or_default();
                let mut r = wire::Reader::new(rest);
                let short = match r.log_row() {
                    Ok(row) if row.chain == next && whole(&row) => {
                        let len = rest.len() - usize::try_from(r.left()).unwrap_or(0);
                        rows.push(rest.get(..len).unwrap_or_default().to_vec());
                        next += 1;
                        at += len;
                        continue;
                    }
                    // Whether the bytes read so far end inside the row, or at it.
                    row => row == Err(wire::journal::Bad::Field(wire::Refused::PastEnd)),
                };
                if !short || !file.more()? {
                    break;
                }
            }
        }
        Ok(first.map(|f| (k, f, rows)))
    }

    /// Life `epoch`'s view of the journal: each start's rows up to that
    /// life, in epoch order, each ending the rows before it at its first
    /// chain number, as the life's boot and its own writes made them;
    /// `rows[c - 1]` the whole row of chain `c`.
    ///
    /// # Errors
    /// A folder whose first chain number leaves a gap.
    pub fn rows(&self, epoch: u64) -> Result<Vec<&[u8]>, String> {
        let mut rows: Vec<&[u8]> = Vec::new();
        for (k, first, seg) in self.journals.iter().filter(|j| j.0 <= epoch) {
            let keep = usize::try_from(first.saturating_sub(1)).unwrap_or(usize::MAX);
            if *first == 0 || keep > rows.len() {
                return Err(format!("the journal of life {k} begins at chain {first}, past its next"));
            }
            rows.truncate(keep);
            rows.extend(seg.iter().map(Vec::as_slice));
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Made {
        Made {
            every: 1024,
            me: 1,
            hosts: vec!["127.0.0.1:7001".into(), "127.0.0.1:7002".into()],
            disks: vec![Some([0x0e; 16]), None],
            seed: [0xab; 16],
            key: [0xcd; 16],
            raft: kernel::Dials {
                first_chain: 77,
                held: true,
                transfer: Some((1, 2)),
                grant: 7,
                ..kernel::Dials::default()
            },
            one_box: true,
            ids: vec![
                Id { name: "items".into(), dir: Dir::Candidate([0x11; 16]), home: Held::First },
                Id { name: "orders".into(), dir: Dir::Id([0x22; 16]), home: Held::Copy },
            ],
            flow: kernel::flow::Dials::default(),
            fresh_ms: 1000,
            session_ms: 1500,
            election_ms: 500,
            project: "a shop = ü".into(),
            thread: 2,
            group: format!("{}:1", "0f".repeat(16)),
            threads: Threads::Group,
        }
    }

    #[test]
    fn the_made_record_reads_back() {
        let m = made();
        assert_eq!(Made::parse(&m.line()), Ok(m.clone()));
        let none = Made { raft: kernel::Dials { transfer: None, ..m.raft }, ..m.clone() };
        assert_eq!(Made::parse(&none.line()), Ok(none.clone()));
        let seed = "abab".repeat(8);
        let key = "cdcd".repeat(8);
        let group = "0f".repeat(16);
        let head = format!(
            "fero-node 6 every=1024 me=1 hosts=127.0.0.1:7001,127.0.0.1:7002 disks={},- seed={seed} key={key} held=1 \
             box=1 ids=6974656d73:1:{}:2,6f7264657273:2:{}:1 thread=2 group={group}:1 threads=group first=77 ",
            "0e".repeat(16),
            "11".repeat(16),
            "22".repeat(16)
        );
        assert!(none.line().starts_with(&head), "{}", none.line());
        assert!(none.line().ends_with(&format!("project={}\n", "612073686f70203d20c3bc")));
        assert!(none.line().contains(&format!(" uncommitted={} grant=7 memory=", m.raft.uncommitted)));
        assert_eq!(m.holds(), Some(([0x0f; 16], 1)));
        let one = Made { thread: 0, group: "all".into(), threads: Threads::One, one_box: false, ids: Vec::new(), ..m };
        assert!(one.line().contains(" held=1 box=0 ids=- thread=0 "), "{}", one.line());
        assert_eq!(Made::parse(&one.line()), Ok(one.clone()));
        assert_eq!(one.holds(), None);
        assert!(matches!(one.opts([0; 16], [0; 16], &[], &[]).threads, kernel::Threads::One));
        // A shared thread's: its T beside the setting, and no group named
        // (spec/SHELL.md 2.15).
        let shared = Made { thread: 2, group: "opened".into(), threads: Threads::Shared(3), ..one };
        assert!(shared.line().contains(" thread=2 group=opened threads=shared cores=3 first=77 "), "{}", shared.line());
        assert_eq!(Made::parse(&shared.line()), Ok(shared.clone()));
        assert_eq!(shared.holds(), None);
        assert!(matches!(shared.opts([0; 16], [0; 16], &[], &[]).threads, kernel::Threads::Group { thread: 2 }));
        for bad in ["", " cores=1", " cores=x"] {
            assert!(Made::parse(&shared.line().replace(" cores=3", bad)).is_err(), "a T that is `{bad}`");
        }
        assert!(matches!(Threads::shared(), Threads::Shared(2..)));
    }

    #[test]
    fn a_made_record_that_does_not_read_is_refused() {
        let line = made().line();
        for bad in [
            line.trim_end().to_string(),
            line.replace("fero-node 6", "fero-node 5"),
            line.replace(" box=1", " box=2"),
            line.replace(" ids=6974656d73:", " ids=:"),
            line.replace("6974656d73:1:", "6974656d73:3:"),
            line.replace(":2,6f", ":3,6f"),
            line.replace(&format!(":{}:1", "22".repeat(16)), ":22:1"),
            line.replace(&format!(":{}:1", "22".repeat(16)), &format!(":{}:1:0", "22".repeat(16))),
            line.replace(" ids=", " ids=,"),
            line.replace("6f7264657273", "6161"),
            line.replace(",- ", " "),
            line.replace(",- ", ",0e "),
            line.replace(",- ", ",-,- "),
            line.replace("held=1", "held=2"),
            line.replace("threads=group", "threads=two"),
            line.replace(" thread=2", ""),
            line.replace("every=", "evry="),
            line.replace("seed=abab", "seed=zzab"),
            line.replace("key=cdcd", "key=cd"),
            line.replace(&format!(" key={}", "cd".repeat(16)), ""),
            line.replace("ping-idle=0", "ping-idle=2"),
            line.replace(" grant=7", ""),
            line.replace("grant=7", "grant=x"),
            line.replace("transfer=1:2", "transfer=1"),
            line.replace('\n', " more=1\n"),
            line.replace("restore-at-open=1 ", ""),
            line.replace("restore-at-open=1", "restore-at-open=0"),
        ] {
            assert!(Made::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn events_are_counted_by_their_lengths() {
        let mut b = Vec::new();
        wire::tape::put_event(&mut b, &wire::tape::Event::Tick { steady_ns: 1, wall_ms: 2 });
        wire::tape::put_event(&mut b, &wire::tape::Event::Digest { inputs: 1, digest: 9 });
        assert_eq!(events_in(&b), 2);
        assert_eq!(events_in(&b[..b.len() - 1]), 1);
        assert_eq!(events_in(&[]), 0);
    }

    #[test]
    fn the_shell_dials_hold_together() {
        assert!(Dials::SHELL.check().is_ok());
        assert!(Dials { roll: 36, ..Dials::SHELL }.check().is_err());
        assert!(Dials { window: 1, ..Dials::SHELL }.check().is_err());
        assert!(Dials { queue: 0, ..Dials::SHELL }.check().is_err());
    }
}
