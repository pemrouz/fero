//! The tape on disk (spec/SHELL.md 2.9, "As built at H7"): the tape writer
//! thread, the kernel thread's end of it, and the record of what a life's
//! Node was made with.
//!
//! The kernel's `Tape` is filled at Node's door (RECORDER 2.1). After a
//! step whose buffer holds `hand` bytes or more, the kernel thread swaps
//! it for an empty one and hands it to the writer through a `PortOut`
//! ([`TapeEnd`]), as it hands rows to the journal. The writer writes each
//! buffer whole at the end of the life's tape file by one positioned
//! write, never flushed, and hands the buffer back emptied. A file is
//! SHAPES 6.2's header and whole events, named `tape-<E>-<n>` by the
//! number of its first event in the life; a new one begins before a
//! buffer once the one being written holds `roll` bytes, and after each
//! roll the life's oldest files go while its files hold more than
//! `window`. A write that fails ends the life's tape: the writer lets every
//! later buffer go, counted, and still hands each back, so the kernel
//! thread never waits on it.
//!
//! Each life also writes `node-<E>` ([`Made`]), one line of text: what its
//! Node was made with, so a replay of its tape makes the same Node. A dir
//! is then a trace as it stands ([`Trace`]): each life's tape files joined
//! behind one header, its `node-<E>`, and each folder's journal rows,
//! read with the readers the world's traces are read with.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use kernel::{Consensus, NodeOpts};
use wire::num::len64;
use wire::tape::Header;

use crate::boot::whole;
use crate::dir::{chain_of, segments, Files};
use crate::disk::{Disk, Handle};
use crate::port::{Gone, PortIn, PortOut, Taker};

/// The tape's dials (SHELL 2.9, "As built at H7"; each a guess until H11's
/// runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A buffer is handed once it holds this many bytes: 64 KiB.
    pub hand: usize,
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
    pub const SHELL: Dials =
        Dials { hand: 64 << 10, queue: 256, roll: 64 << 20, window: 1 << 30, keep: 4, wait_ns: 10_000_000_000 };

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

/// The tape writer's thread, and its queues until the kernel thread takes
/// its end.
#[derive(Debug)]
pub struct TapeWriter {
    tx: Option<SyncSender<Vec<u8>>>,
    back: Option<Receiver<Vec<u8>>>,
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
        let (btx, back) = mpsc::channel();
        let counts = Arc::new(Counts::default());
        let stop = Arc::new(AtomicBool::new(false));
        let header = Header { epoch: files.epoch(), member: files.member() };
        let mut w = Writer {
            files,
            header,
            dials,
            counts: Arc::clone(&counts),
            events: 0,
            open: None,
            kept: VecDeque::new(),
            held: 0,
            ended: false,
        };
        let st = Arc::clone(&stop);
        let thread = thread::Builder::new().name("fero-tape".into()).spawn(move || w.run(&rx, &btx, &st))?;
        Ok(TapeWriter { tx: Some(tx), back: Some(back), counts, stop, thread: Some(thread), dials })
    }

    /// The kernel thread's end, with an outbox of `cap` bytes; taken once.
    pub fn end(&mut self, cap: usize) -> Option<TapeEnd> {
        let tx = self.tx.take()?;
        let back = self.back.take()?;
        let taker = self.thread.as_ref().map(|t| Taker::Park(t.thread().clone()));
        Some(TapeEnd {
            out: PortOut::new(tx, cap, taker),
            back: PortIn::new(back),
            spares: (0..self.dials.keep).map(|_| Vec::with_capacity(self.dials.hand * 2)).collect(),
            handed: 0,
            counts: Arc::clone(&self.counts),
            dials: self.dials,
        })
    }

    /// What the writer counts.
    #[must_use]
    pub fn counts(&self) -> &Arc<Counts> {
        &self.counts
    }

    /// Stops the thread once it has written every buffer it was given.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.tx = None;
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            // A writer that panicked has nothing left to stop.
            let _ = t.join();
        }
    }
}

impl Drop for TapeWriter {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The file being written: its handle and its size.
#[derive(Debug)]
struct Open {
    handle: Handle,
    size: u64,
}

/// The writer thread's state.
#[derive(Debug)]
struct Writer {
    files: Files,
    header: Header,
    dials: Dials,
    counts: Arc<Counts>,
    /// Events written so far in the life: the next file's number.
    events: u64,
    open: Option<Open>,
    /// This life's tape files, oldest first, with their sizes.
    kept: VecDeque<(String, u64)>,
    /// Their sizes together.
    held: u64,
    /// A write failed: the tape has ended.
    ended: bool,
}

impl Writer {
    /// Takes buffers until the kernel thread's end hangs up, or the stop
    /// comes with none left; parks when there is none.
    fn run(&mut self, rx: &Receiver<Vec<u8>>, back: &Sender<Vec<u8>>, stop: &AtomicBool) {
        loop {
            match rx.try_recv() {
                Ok(mut b) => {
                    self.write(&b);
                    self.counts.done.fetch_add(1, Ordering::AcqRel);
                    b.clear();
                    // An end that hung up keeps no spares.
                    let _ = back.send(b);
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

    /// One buffer: written, or let go once the tape has ended.
    fn write(&mut self, b: &[u8]) {
        if !self.ended {
            match self.put(b) {
                Ok(()) => return,
                Err(e) => {
                    self.ended = true;
                    let _ = self.counts.failed.set(e.to_string());
                }
            }
        }
        self.counts.lost.fetch_add(len64(b), Ordering::AcqRel);
    }

    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        if self.open.as_ref().is_none_or(|o| o.size >= self.dials.roll) {
            self.roll()?;
        }
        let Some(o) = self.open.as_mut() else { return Err(io::Error::other("no tape file")) };
        self.files.disk().write_all_at(&o.handle, o.size, b)?;
        let len = len64(b);
        o.size += len;
        self.held += len;
        if let Some(k) = self.kept.back_mut() {
            k.1 += len;
        }
        self.events += events_in(b);
        self.counts.written.fetch_add(len, Ordering::AcqRel);
        self.counts.events.store(self.events, Ordering::Release);
        Ok(())
    }

    /// A new file, its header first; then the window.
    fn roll(&mut self) -> io::Result<()> {
        let name = format!("tape-{}-{}", self.header.epoch, self.events);
        let handle = self.files.create(&name)?;
        let mut head = Vec::new();
        wire::tape::put_header(&mut head, &self.header);
        self.files.disk().write_all_at(&handle, 0, &head)?;
        let size = len64(&head);
        self.open = Some(Open { handle, size });
        self.kept.push_back((name, size));
        self.held += size;
        self.counts.files.fetch_add(1, Ordering::AcqRel);
        self.counts.written.fetch_add(size, Ordering::AcqRel);
        // The oldest go while the life's files hold more than the window;
        // never the one just begun.
        while self.held > self.dials.window && self.kept.len() > 1 {
            let Some((old, size)) = self.kept.pop_front() else { break };
            match self.files.remove(&old) {
                Ok(()) => {
                    self.counts.removed.fetch_add(1, Ordering::AcqRel);
                }
                // Gone already: nothing is kept of it.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                // A file that will not go stays in the list and is tried at
                // the next roll; the tape goes on (SHELL 2.9, "H7's review
                // fixes", pick 7).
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

/// How many whole events `b` holds, walked by their kinds and lengths.
#[must_use]
pub fn events_in(b: &[u8]) -> u64 {
    let mut r = wire::Reader::new(b);
    let mut n = 0;
    while !r.is_done() {
        let whole = r.u8().is_ok() && r.varint().is_ok_and(|len| r.take(len).is_ok());
        if !whole {
            break;
        }
        n += 1;
    }
    n
}

/// The kernel thread's end of the tape writer: its queue's `PortOut`, the
/// buffers it hands back, and the spares kept for the next swaps.
#[derive(Debug)]
pub struct TapeEnd {
    out: PortOut<Vec<u8>>,
    back: PortIn<Vec<u8>>,
    spares: Vec<Vec<u8>>,
    /// Buffers handed, the outbox's among them.
    handed: u64,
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
        if buf.is_empty() {
            return Ok(());
        }
        let next = self.spares.pop().unwrap_or_else(|| Vec::with_capacity(self.dials.hand * 2));
        let full = std::mem::replace(buf, next);
        self.handed += 1;
        self.out.try_send(full)
    }

    /// A halt that is no clean stop and no kernel fault (SHELL 2.9, "H7's
    /// review fixes", pick 4): the buffer not yet handed and the buffers
    /// in the outbox are not written, since the disk may be full and the
    /// dir may no longer be ours; their bytes are counted lost.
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

    /// Whether the writer is done with every buffer handed: none waits in
    /// the outbox, and the writer counted each.
    #[must_use]
    pub fn written(&self) -> bool {
        self.out.waiting() == 0 && self.counts.done.load(Ordering::Acquire) >= self.handed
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

/// What a life's Node was made with (SHELL 2.9, "As built at H7"; SHAPES
/// 6.1, `node-<E>`): one line of text, written once before the life's
/// first step, so a replay of the life's tape makes the same Node. Its
/// `Debug` shows neither `key` nor `seed`, as `Key`'s shows `Key(..)`.
#[derive(Clone, PartialEq, Eq)]
pub struct Made {
    /// The tape's digest spacing.
    pub every: u32,
    /// This server's place in `hosts`.
    pub me: usize,
    /// The cluster's addresses, in order.
    pub hosts: Vec<String>,
    /// `NodeOpts.seed`.
    pub seed: [u8; 16],
    /// `NodeOpts.index_key`'s bytes: the life's key for its key indexes
    /// (kernel DESIGN 2.2, "The key index's hash, keyed").
    pub key: [u8; 16],
    /// Node's Raft dials, the life's first chain number among them.
    pub raft: kernel::Dials,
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
            .field("seed", &Hidden("Seed"))
            .field("key", &Hidden("Key"))
            .field("raft", &self.raft)
            .field("flow", &self.flow)
            .field("fresh_ms", &self.fresh_ms)
            .field("session_ms", &self.session_ms)
            .field("election_ms", &self.election_ms)
            .field("project", &self.project)
            .finish()
    }
}

/// The record's first words.
const MADE_HEAD: &str = "fero-node 2";

impl Made {
    /// The record's name in the folder of life `epoch`.
    #[must_use]
    pub fn name(epoch: u64) -> String {
        format!("node-{epoch}")
    }

    /// The record's line, with its end.
    #[must_use]
    pub fn line(&self) -> String {
        let r = &self.raft;
        let f = &self.flow;
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let transfer = r.transfer.map_or_else(|| "none".to_string(), |(g, s)| format!("{g}:{s}"));
        format!(
            "{MADE_HEAD} every={} me={} hosts={} seed={} key={} first={} tick-ms={} committed={} inflight={} \
             uncommitted={} memory={} ping-ms={} ping-most-ms={} restore-at-open={} ping-idle={} transfer={} \
             ring={} queue={} part={} frame={} past={} fresh-ms={} session-ms={} election-ms={} project={}\n",
            self.every,
            self.me,
            self.hosts.join(","),
            hex(&self.seed),
            hex(&self.key),
            r.first_chain,
            r.tick_ms,
            r.committed_per_ready,
            r.inflight_bytes,
            r.uncommitted,
            r.memory_cap,
            r.ping_ms,
            r.ping_most_ms,
            u8::from(r.restore_at_open),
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
            .ok_or("node settings: not one line that begins `fero-node 2`")?;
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
        let seed = unhex("seed", next("seed")?)?;
        let seed: [u8; 16] = seed.try_into().map_err(|_| "node settings: a seed not of 16 bytes".to_string())?;
        let key = unhex("key", next("key")?)?;
        let key: [u8; 16] = key.try_into().map_err(|_| "node settings: a key not of 16 bytes".to_string())?;
        // Under `fero-node 2`, `one`'s record, the journal held rows at
        // boot when the first chain number is past 1 (spec/SHELL.md 2.15,
        // as built at HT2, pick 1); `fero-node 3` writes `held` (HT4).
        let first_chain = num("first", next("first")?)?;
        let mut raft = kernel::Dials { first_chain, held: first_chain > 1, ..kernel::Dials::default() };
        raft.tick_ms = num("tick-ms", next("tick-ms")?)?;
        raft.committed_per_ready = num("committed", next("committed")?)?;
        raft.inflight_bytes = num("inflight", next("inflight")?)?;
        raft.uncommitted = num("uncommitted", next("uncommitted")?)?;
        raft.memory_cap = num("memory", next("memory")?)?;
        raft.ping_ms = num("ping-ms", next("ping-ms")?)?;
        raft.ping_most_ms = num("ping-most-ms", next("ping-most-ms")?)?;
        raft.restore_at_open = flag("restore-at-open", next("restore-at-open")?)?;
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
            seed,
            key,
            raft,
            flow,
            fresh_ms,
            session_ms,
            election_ms,
            project,
        })
    }

    /// Writes the record in this life's folder, once, with no flush.
    ///
    /// # Errors
    /// The disk's error (`AlreadyExists` for a second write).
    pub fn write(&self, files: &Files) -> io::Result<()> {
        let h = files.create(&Made::name(files.epoch()))?;
        files.disk().write_all_at(&h, 0, self.line().as_bytes())
    }

    /// Reads the record of life `epoch` from its folder.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` for a record that does not read.
    pub fn read(disk: &dyn Disk, folder: &Path, epoch: u64) -> io::Result<Made> {
        let h = disk.open_read(&folder.join(Made::name(epoch)))?;
        let bytes = disk.read_all(&h)?;
        let text = String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"))?;
        Made::parse(&text).map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))
    }

    /// Node's options: these, with this server's member id and the
    /// cluster's members (`names::Cluster::for_node`).
    #[must_use]
    pub fn opts<'a>(&'a self, member: [u8; 16], members: &'a [wire::answer::Member<'a>]) -> NodeOpts<'a> {
        NodeOpts {
            project: &self.project,
            member,
            seed: self.seed,
            index_key: kernel::index::Key::new(self.key),
            members,
            dials: self.flow,
            fresh_ms: self.fresh_ms,
            session_ms: self.session_ms,
            election_ms: self.election_ms,
            consensus: Consensus::Inside(self.raft),
            threads: kernel::Threads::One,
        }
    }
}

/// One life of a dir read back as a trace.
#[derive(Debug)]
pub struct Traced {
    /// The life's epoch.
    pub epoch: u64,
    /// Its folder.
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
    /// cannot be replayed (SHELL 2.9, "H7's review fixes", pick 5).
    pub from: u64,
    /// What its Node was made with.
    pub made: Made,
}

/// One folder's journal: its epoch, its first chain number, and its rows'
/// whole bytes in chain order.
pub type Journal = (u64, u64, Vec<Vec<u8>>);

/// A dir read back as a trace (SHELL 2.9, "As built at H7"): each life's
/// tape and `node-<E>`, and each folder's journal rows.
#[derive(Debug, Default)]
pub struct Trace {
    /// Each life that wrote its `node-<E>`, in epoch order.
    pub lives: Vec<Traced>,
    /// Each folder's journal, in epoch order: its epoch, its first chain
    /// number, and its rows' whole bytes in chain order, read from its
    /// segments to where the chain stops.
    pub journals: Vec<Journal>,
}

fn bad(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Trace {
    /// Reads the dir at `dir`: its folders `retired-<k>/` and `e<k>/`.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` for a tape file that does not read,
    /// whose header is not its life's first file's, that is not named by
    /// its first event's number or holds a torn event but at the end of
    /// the last file, or a tape with no `node-<E>`.
    pub fn read(disk: &dyn Disk, dir: &Path) -> io::Result<Trace> {
        let mut folders: Vec<(u64, PathBuf)> = disk
            .list(dir)?
            .into_iter()
            .filter_map(|n| {
                let k = n.strip_prefix("retired-").or_else(|| n.strip_prefix('e'))?.parse().ok()?;
                Some((k, dir.join(n)))
            })
            .collect();
        folders.sort();
        let mut t = Trace::default();
        for (k, folder) in folders {
            if let Some(rows) = Trace::journal(disk, &folder, k)? {
                t.journals.push(rows);
            }
            let names = disk.list(&folder)?;
            if !names.contains(&Made::name(k)) {
                if names.iter().any(|n| n.starts_with(&format!("tape-{k}-"))) {
                    return Err(bad(format!("{}: a tape with no {}", folder.display(), Made::name(k))));
                }
                continue;
            }
            let made = Made::read(disk, &folder, k)?;
            let (tape, torn, files) = Trace::tape(disk, &folder, k, &names)?;
            let from = files.first().copied().unwrap_or(0);
            t.lives.push(Traced { epoch: k, folder, tape, torn, files, from, made });
        }
        Ok(t)
    }

    /// A life's tape files joined, checked against each other.
    fn tape(disk: &dyn Disk, folder: &Path, k: u64, names: &[String]) -> io::Result<(Vec<u8>, u64, Vec<u64>)> {
        let mut files: Vec<u64> =
            names.iter().filter_map(|n| n.strip_prefix(&format!("tape-{k}-"))?.parse().ok()).collect();
        files.sort_unstable();
        let from = files.first().copied().unwrap_or(0);
        let (mut tape, mut torn, mut events, mut first) = (Vec::new(), 0, from, None);
        for &n in &files {
            let name = format!("tape-{k}-{n}");
            let bytes = disk.read_all(&disk.open_read(&folder.join(&name))?)?;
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

    /// A folder's journal rows, read from its segments in chain order to
    /// where the chain stops: a row that does not read whole, or a
    /// segment that does not begin where the one before ended.
    fn journal(disk: &dyn Disk, folder: &Path, k: u64) -> io::Result<Option<Journal>> {
        let (mut first, mut next, mut rows) = (None, 0, Vec::new());
        'segments: for name in segments(disk, folder, k)? {
            let bytes = disk.read_all(&disk.open_read(&folder.join(&name))?)?;
            let mut r = wire::Reader::new(&bytes);
            let Ok(seg) = r.journal_segment() else { break };
            if chain_of(&name, k) != Some(seg.first) || first.is_some_and(|_| seg.first != next) {
                break;
            }
            if first.is_none() {
                (first, next) = (Some(seg.first), seg.first);
            }
            let head = usize::try_from(crate::segment::HEAD).unwrap_or(usize::MAX);
            let mut r = wire::Reader::new(bytes.get(head..).unwrap_or_default());
            while !r.is_done() {
                let rest = r.rest();
                match r.journal_row() {
                    Ok(row) if row.chain == next && whole(&row) => {
                        rows.push(
                            rest.get(..rest.len() - usize::try_from(r.left()).unwrap_or(0))
                                .unwrap_or_default()
                                .to_vec(),
                        );
                        next += 1;
                    }
                    _ => break 'segments,
                }
            }
        }
        Ok(first.map(|f| (k, f, rows)))
    }

    /// Life `epoch`'s view of the journal: each folder's rows up to that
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
            seed: [0xab; 16],
            key: [0xcd; 16],
            raft: kernel::Dials { first_chain: 77, held: true, transfer: Some((1, 2)), ..kernel::Dials::default() },
            flow: kernel::flow::Dials::default(),
            fresh_ms: 1000,
            session_ms: 1500,
            election_ms: 500,
            project: "a shop = ü".into(),
        }
    }

    #[test]
    fn the_made_record_reads_back() {
        let m = made();
        assert_eq!(Made::parse(&m.line()), Ok(m.clone()));
        let none = Made { raft: kernel::Dials { transfer: None, ..m.raft }, ..m };
        assert_eq!(Made::parse(&none.line()), Ok(none.clone()));
        let seed = "abab".repeat(8);
        let key = "cdcd".repeat(8);
        let head =
            format!("fero-node 2 every=1024 me=1 hosts=127.0.0.1:7001,127.0.0.1:7002 seed={seed} key={key} first=77 ");
        assert!(none.line().starts_with(&head), "{}", none.line());
        assert!(none.line().ends_with(&format!("project={}\n", "612073686f70203d20c3bc")));
    }

    #[test]
    fn a_made_record_that_does_not_read_is_refused() {
        let line = made().line();
        for bad in [
            line.trim_end().to_string(),
            line.replace("fero-node 2", "fero-node 1"),
            line.replace("every=", "evry="),
            line.replace("seed=abab", "seed=zzab"),
            line.replace("key=cdcd", "key=cd"),
            line.replace(&format!(" key={}", "cd".repeat(16)), ""),
            line.replace("ping-idle=0", "ping-idle=2"),
            line.replace("transfer=1:2", "transfer=1"),
            line.replace('\n', " more=1\n"),
            line.replace("restore-at-open=0 ", ""),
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
