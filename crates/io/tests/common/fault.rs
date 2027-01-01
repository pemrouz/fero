//! `FaultDisk`: the `Disk` seam for tests (spec/SHELL.md 2.4). It runs each
//! call on the real disk, in a real temporary folder, and around it:
//! - logs every call, with its path, in order;
//! - plants who the process is: its `/proc/self/stat`, boot id, pid
//!   namespace and machine id; and the `/proc/<pid>/stat` of the processes
//!   of its world, which several `FaultDisk`s share;
//! - pauses the thread that makes a named call until the test lets it go;
//! - crashes at a named call: that call and every later one fail;
//! - cuts the power at a named call, or at a call by its number, before it
//!   or after it (SHELL 2.4; 2.5): every process of the machine stops as at
//!   a crash, each file's bytes it did not flush go back to their last
//!   flush (a file it made and never flushed is left empty), and each
//!   change of a name it made (a file made, linked, moved or removed, a
//!   folder made) that no flush of its folder covered is lost; a cut may
//!   keep the removals and lose the rest, the worst order a filesystem may
//!   give; and a cut may keep a torn prefix of a file's bytes not flushed,
//!   or all of them but a zeroed hole (2.5); a cut waits for the calls
//!   running to end;
//! - steps a process's clock: its touches carry a time this far behind;
//! - (SHELL 2.5) fails a flush, which drops the file's bytes not yet
//!   flushed, as Linux may, so a flush tried again passes and lies; writes
//!   short; has room for so many bytes more, past which a write is short
//!   and then fails "no space", and a reserve fails; and shares what was
//!   flushed among the processes of one machine ([`FaultDisk::after`]), so
//!   a power cut ([`FaultDisk::power_cut_now`]) loses what no process of
//!   the machine flushed, across lives, and a flush through any handle, a
//!   read-only one too, flushes the file.
//!
//! A name in a pause, a crash or a cut matches a file's name whole, or,
//! ending in `*`, its start. A cut follows what the processes of its
//! machine did (a lone process's machine is itself), from the moment one of
//! them planted a cut or began to follow.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

pub use ::io::disk::Op;
use ::io::disk::{shown, Disk, FileId, Handle, RealDisk};
use nix::errno::Errno;

/// One call, as the log keeps it: the call and its (first) path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub op: Op,
    pub path: PathBuf,
}

/// A `/proc/<pid>/stat` line with this state and start time.
pub fn stat_line(pid: u32, state: char, start: u64) -> String {
    let mut s = format!("{pid} (fero test) {state}");
    for k in 4..=21 {
        s.push_str(&format!(" {k}"));
    }
    s.push_str(&format!(" {start} 23 24\n"));
    s
}

/// The processes a test's world holds, by pid: what `/proc/<pid>/stat`
/// reads for each.
#[derive(Debug, Default)]
pub struct World {
    procs: Mutex<BTreeMap<u32, String>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl World {
    pub fn new() -> Arc<World> {
        Arc::new(World::default())
    }

    /// A running process.
    pub fn run(&self, pid: u32, start: u64) {
        lock(&self.procs).insert(pid, stat_line(pid, 'S', start));
    }

    /// A process that ended and was not reaped.
    pub fn zombie(&self, pid: u32, start: u64) {
        lock(&self.procs).insert(pid, stat_line(pid, 'Z', start));
    }

    /// A process dead and about to go: `/proc` shows it in state `X`.
    pub fn dead(&self, pid: u32, start: u64) {
        lock(&self.procs).insert(pid, stat_line(pid, 'X', start));
    }

    /// A process gone.
    pub fn kill(&self, pid: u32) {
        lock(&self.procs).remove(&pid);
    }

    /// A process that ends while its `/proc` entry is read: the read fails
    /// with "no such process" (ESRCH), as Linux's does then.
    pub fn ending(&self, pid: u32) {
        lock(&self.procs).insert(pid, String::new());
    }

    /// The process's `/proc/<pid>/stat`, as a read of it ends.
    fn stat(&self, pid: u32) -> io::Result<Vec<u8>> {
        match lock(&self.procs).get(&pid) {
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
            Some(s) if s.is_empty() => Err(io::Error::from_raw_os_error(Errno::ESRCH as i32)),
            Some(s) => Ok(s.clone().into_bytes()),
        }
    }
}

/// Who a `FaultDisk`'s process is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub pid: u32,
    pub start: u64,
    pub boot: String,
    pub ns: String,
    /// The machine id; `None`: the machine has none.
    pub host: Option<String>,
}

/// A paused call: `arrived` once a thread waits in it; `go` lets it on.
/// Dropped, it lets it on.
#[derive(Debug)]
pub struct Pause {
    arrived: Receiver<()>,
    go: Sender<()>,
}

impl Pause {
    /// Whether a thread came to the call within 2 s.
    pub fn arrived(&self) -> bool {
        self.arrived.recv_timeout(Duration::from_secs(2)).is_ok()
    }

    /// Whether a thread waits in the call now, with no wait.
    pub fn try_arrived(&self) -> bool {
        self.arrived.try_recv().is_ok()
    }

    /// Lets the waiting thread on.
    pub fn go(&self) {
        let _ = self.go.send(());
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        self.go();
    }
}

#[derive(Debug)]
struct Gate {
    /// The one call it stops, by its number; else one of `ops` on `name`.
    call: Option<u64>,
    ops: Vec<Op>,
    name: String,
    arrived: Sender<()>,
    go: Receiver<()>,
}

/// Whether a path's file name matches `pattern`, where each `*` stands for
/// any run of characters: a start's names begin with its word, drawn at
/// the start, so `*-spare-*` names its spares. A pattern `1/hold-*` asks for
/// the folder's name too.
fn matches(path: &Path, pattern: &str) -> bool {
    let (folder, pattern) = pattern.rsplit_once('/').unwrap_or(("", pattern));
    if !folder.is_empty() && !path.parent().is_some_and(|p| p.ends_with(folder)) {
        return false;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// What a power cut keeps of the changes of names no folder flush covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Nothing: each such change is lost.
    Nothing,
    /// The removals; each other such change is lost.
    Removals,
}

/// What a power cut leaves of a file's bytes not flushed (SHELL 2.5): Linux
/// promises nothing for them, so some may reach the disk and some not, in
/// any order; at the byte, which covers tears by page and by sector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tear {
    /// None of them: the file reads as last flushed.
    Lost,
    /// A torn prefix: the first half of them reached the disk, the rest
    /// reads as last flushed.
    Prefix,
    /// A zeroed hole: all of them reached it but their middle third, which
    /// reads as last flushed (zeros, in a segment never written there).
    Hole,
    /// Their middle third: it reached the disk, the rest reads as last
    /// flushed, as pages written back in another order leave it.
    Middle,
    /// Their first and third quarters: two holes, the second and the last
    /// quarter, read as last flushed.
    Quarters,
}

/// A file's bytes after a cut, from its bytes as last flushed and now.
fn torn(flushed: &[u8], now: &[u8], tear: Tear) -> Vec<u8> {
    let differs = |i: usize| flushed.get(i) != now.get(i);
    let n = flushed.len().max(now.len());
    let Some(a) = (0..n).find(|&i| differs(i)) else { return flushed.to_vec() };
    let b = (a..n).rev().find(|&i| differs(i)).map_or(a, |i| i + 1);
    match tear {
        Tear::Lost => flushed.to_vec(),
        Tear::Prefix => {
            let p = (a + (b - a) / 2).min(now.len());
            let mut out = now.get(..p).unwrap_or_default().to_vec();
            out.extend_from_slice(flushed.get(p..).unwrap_or_default());
            out
        }
        Tear::Middle => {
            let (from, to) = (a + (b - a) / 3, (a + 2 * (b - a) / 3).min(now.len()));
            let mut out = flushed.to_vec();
            out.resize(n, 0);
            if let (Some(x), Some(y)) = (out.get_mut(from..to), now.get(from..to)) {
                x.copy_from_slice(y);
            }
            out
        }
        Tear::Quarters => {
            let mut out = now.to_vec();
            out.resize(n, 0);
            for i in (a..b).filter(|i| (i - a) * 4 / (b - a) % 2 == 1) {
                out[i] = flushed.get(i).copied().unwrap_or(0);
            }
            out
        }
        Tear::Hole => {
            let mut out = now.to_vec();
            for i in a + (b - a) / 3..a + 2 * (b - a) / 3 {
                if let Some(x) = out.get_mut(i) {
                    *x = flushed.get(i).copied().unwrap_or(0);
                }
            }
            out
        }
    }
}

/// Whether a cut comes before its call runs, or just after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Before,
    After,
}

/// How a change of a name is undone at a cut.
#[derive(Debug)]
enum Undo {
    /// A file or a link made: removed.
    Remove(PathBuf),
    /// A folder made: removed, with what is in it.
    RemoveDir(PathBuf),
    /// An empty folder removed: made again.
    MakeDir(PathBuf),
    /// A name moved or removed: `from` moved back to `to`.
    Back { from: PathBuf, to: PathBuf },
}

/// A change of a name that no flush of its folder has covered yet.
#[derive(Debug)]
struct NameChange {
    folder: PathBuf,
    removal: bool,
    undo: Undo,
}

/// What a cut needs to know: what this process flushed, and what not.
#[derive(Debug)]
struct Durable {
    /// Each file's bytes as last flushed, by its id. A file this process
    /// made starts empty; one there before starts as it was.
    flushed: BTreeMap<FileId, Vec<u8>>,
    /// Files written since their last flush.
    dirty: BTreeSet<FileId>,
    /// Changes of names no folder flush covered yet, in order.
    names: Vec<NameChange>,
    /// The folders this process touched: where a file not flushed is
    /// looked for at a cut.
    seen: BTreeSet<PathBuf>,
    /// Where a removed file is kept, by a second link, so a cut can bring
    /// its name back.
    stash: PathBuf,
    kept: u64,
}

impl Durable {
    fn new() -> Durable {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let stash = std::env::temp_dir().join(format!("io-fault-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&stash);
        fs::create_dir_all(&stash).unwrap();
        Durable {
            flushed: BTreeMap::new(),
            dirty: BTreeSet::new(),
            names: Vec::new(),
            seen: BTreeSet::new(),
            stash,
            kept: 0,
        }
    }
}

/// What the processes of one machine share: what was flushed, the count
/// of power cuts, and the lock a cut takes.
#[derive(Debug, Default)]
struct Machine {
    durable: Arc<Mutex<Option<Durable>>>,
    power: Arc<AtomicU64>,
    cutting: Arc<RwLock<()>>,
}

/// The folder a path is in.
fn parent(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// The seam with faults. See the module's page.
#[derive(Debug)]
pub struct FaultDisk {
    real: RealDisk,
    who: Who,
    world: Arc<World>,
    log: Mutex<Vec<Call>>,
    gates: Mutex<Vec<Gate>>,
    crash: Mutex<Option<(Op, String)>>,
    crashed: AtomicBool,
    behind: AtomicU64,
    cut: Mutex<Option<(Op, String, When, Keep)>>,
    cut_after: Mutex<Option<(ThreadId, Keep)>>,
    /// This process's calls so far, every thread's.
    calls: AtomicU64,
    /// A cut at one call by its number, every thread's calls counted.
    cut_call: Mutex<Option<(u64, When, Keep)>>,
    /// A crash at one call by its number, every thread's calls counted.
    crash_call: Mutex<Option<u64>>,
    /// What was flushed, shared by the processes of one machine.
    durable: Arc<Mutex<Option<Durable>>>,
    /// The machine's power cuts so far, shared by its processes, and how
    /// many there had been when this process started: a process that ran
    /// before a cut is stopped by it.
    power: Arc<AtomicU64>,
    born: u64,
    /// Held to read by each call while it runs, and to write by a power
    /// cut, so no call of the machine is half done at a cut. Shared by the
    /// machine's processes.
    cutting: Arc<RwLock<()>>,
    /// A flush that fails next, by name.
    fail_flush: Mutex<Option<String>>,
    /// A write that is short next, by name, and the bytes it writes.
    short: Mutex<Option<(String, usize)>>,
    /// The disk's room left, in bytes, when planted.
    room: Mutex<Option<u64>>,
    /// The file system's kind every folder is on, when planted.
    kind: Mutex<Option<i64>>,
    /// How many bytes at the end of each written part the system calls never
    /// written.
    hides: AtomicU64,
    /// Touches land nowhere: a holder paused past its lease, whose
    /// threads may still wake.
    quiet: AtomicBool,
    /// What this process's power cut leaves of bytes not flushed.
    tear: Mutex<Tear>,
}

fn crashed() -> io::Error {
    io::Error::other("a planted crash")
}

/// The disk's "no space", as Linux gives it.
fn no_space() -> io::Error {
    io::Error::from_raw_os_error(Errno::ENOSPC as i32)
}

impl FaultDisk {
    /// A process of `world`, running.
    pub fn new(who: Who, world: &Arc<World>) -> Arc<FaultDisk> {
        FaultDisk::on(who, world, Machine::default())
    }

    /// The next process of the machine `before` runs on: it shares that
    /// one's world and what was flushed, so a power cut follows both.
    pub fn after(before: &FaultDisk, who: Who) -> Arc<FaultDisk> {
        let machine = Machine {
            durable: Arc::clone(&before.durable),
            power: Arc::clone(&before.power),
            cutting: Arc::clone(&before.cutting),
        };
        FaultDisk::on(who, &before.world, machine)
    }

    fn on(who: Who, world: &Arc<World>, machine: Machine) -> Arc<FaultDisk> {
        world.run(who.pid, who.start);
        let Machine { durable, power, cutting } = machine;
        let born = power.load(Ordering::Acquire);
        Arc::new(FaultDisk {
            real: RealDisk,
            who,
            world: Arc::clone(world),
            log: Mutex::new(Vec::new()),
            gates: Mutex::new(Vec::new()),
            crash: Mutex::new(None),
            crashed: AtomicBool::new(false),
            behind: AtomicU64::new(0),
            cut: Mutex::new(None),
            cut_after: Mutex::new(None),
            calls: AtomicU64::new(0),
            cut_call: Mutex::new(None),
            crash_call: Mutex::new(None),
            durable,
            power,
            born,
            cutting,
            fail_flush: Mutex::new(None),
            short: Mutex::new(None),
            room: Mutex::new(None),
            kind: Mutex::new(None),
            hides: AtomicU64::new(0),
            quiet: AtomicBool::new(false),
            tear: Mutex::new(Tear::Lost),
        })
    }

    /// Follows what is flushed from now on, with no cut planted, for a
    /// later cut, a failed flush or a power cut of the machine.
    pub fn track(&self) {
        let mut d = lock(&self.durable);
        if d.is_none() {
            *d = Some(Durable::new());
        }
    }

    /// The machine's power goes now, between calls: what no process of it
    /// flushed is lost, and this process stops as at a crash.
    pub fn power_cut_now(&self, keep: Keep) {
        self.power_gone(keep, self.cutting.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// What this process's power cuts leave of bytes not flushed from now
    /// on: none (the start), a torn prefix or a zeroed hole.
    pub fn tear(&self, tear: Tear) {
        *lock(&self.tear) = tear;
    }

    /// The next flush of a file whose name matches fails, and the file's
    /// bytes not flushed are dropped (`journal.12`'s worst case).
    pub fn fail_flush(&self, name: &str) {
        self.track();
        *lock(&self.fail_flush) = Some(name.into());
    }

    /// The next `write_at` on a name that matches writes `n` bytes at most.
    pub fn short_write(&self, name: &str, n: usize) {
        *lock(&self.short) = Some((name.into(), n));
    }

    /// Whether the process's touches land from now on: not, as a holder's
    /// paused past its lease, whose other calls still run.
    pub fn touches(&self, land: bool) {
        self.quiet.store(!land, Ordering::Release);
    }

    /// The disk has room for `bytes` more: a file grown past it fails "no
    /// space" (a write first writes what fits, short).
    pub fn room(&self, bytes: u64) {
        *lock(&self.room) = Some(bytes);
    }

    /// Every folder is on a file system of this kind, by `statfs`'s
    /// magic number (spec/DISK.md 2.12).
    pub fn kind(&self, magic: i64) {
        *lock(&self.kind) = Some(magic);
    }

    /// The system calls the last `bytes` of each written part of a file never
    /// written, as some do of bytes written a moment ago ([`Disk::written`]).
    pub fn hides(&self, bytes: u64) {
        self.hides.store(bytes, Ordering::Release);
    }

    /// How many of `len` bytes at `at` fit in the room, which they take;
    /// `None` when no room is planted.
    fn fit(&self, h: &Handle, at: u64, len: usize) -> io::Result<usize> {
        let mut room = lock(&self.room);
        let Some(left) = *room else { return Ok(len) };
        let size = self.real.size(h)?;
        let len64 = u64::try_from(len).unwrap_or(u64::MAX);
        let growth = (at + len64).saturating_sub(size);
        let cut = growth.saturating_sub(left);
        *room = Some(left.saturating_sub(growth));
        Ok(usize::try_from(len64 - cut.min(len64)).unwrap_or(len))
    }

    /// Cuts the power just before the next call `op` on a name that
    /// matches. Changes are followed from now on.
    pub fn cut_at(&self, op: Op, name: &str, keep: Keep) {
        self.plant_cut(op, name, When::Before, keep);
    }

    /// Cuts the power just after the next call `op` on a name that matches
    /// has run; the call then fails, as every later one.
    pub fn cut_after(&self, op: Op, name: &str, keep: Keep) {
        self.plant_cut(op, name, When::After, keep);
    }

    /// The process is killed: every later call of it fails, and what it
    /// wrote stays in the system's cache. A power cut planted in it that
    /// has not begun never comes: a dead process makes no call.
    pub fn kill(&self) {
        let _no_cut_runs = self.cutting.write().unwrap_or_else(PoisonError::into_inner);
        self.crashed.store(true, Ordering::Release);
    }

    /// Whether this process is down: crashed, or stopped by a power cut of
    /// its machine.
    pub fn down(&self) -> bool {
        self.crashed.load(Ordering::Acquire) || self.power.load(Ordering::Acquire) != self.born
    }

    /// Takes back a cut planted by a call's number that has not come.
    pub fn clear_cut(&self) {
        *lock(&self.cut_call) = None;
    }

    /// How many calls this process has made, every thread's counted.
    pub fn calls(&self) -> u64 {
        self.calls.load(Ordering::Acquire)
    }

    /// Cuts the power just before this process's call number `n` (as
    /// [`FaultDisk::calls`] counts) runs, whatever the call and its thread.
    pub fn cut_at_call(&self, n: u64, keep: Keep) {
        self.track();
        *lock(&self.cut_call) = Some((n, When::Before, keep));
    }

    /// The process is killed just before its call number `n` (as
    /// [`FaultDisk::calls`] counts) runs, whatever the call and its thread:
    /// it and every later call fail, and what it wrote stays in the
    /// system's cache.
    pub fn crash_at_call(&self, n: u64) {
        *lock(&self.crash_call) = Some(n);
    }

    /// Cuts the power just after this process's call number `n` has run.
    pub fn cut_after_call(&self, n: u64, keep: Keep) {
        self.track();
        *lock(&self.cut_call) = Some((n, When::After, keep));
    }

    fn plant_cut(&self, op: Op, name: &str, when: When, keep: Keep) {
        self.track();
        *lock(&self.cut) = Some((op, name.into(), when, keep));
    }

    /// A planted cut's call is here: the power goes, unless the process was
    /// killed while the call was on its way.
    fn planted_cut(&self, keep: Keep) {
        let no_call_runs = self.cutting.write().unwrap_or_else(PoisonError::into_inner);
        if !self.crashed.load(Ordering::Acquire) {
            self.power_gone(keep, no_call_runs);
        }
    }

    /// The power goes: what was not flushed is lost (see the module's
    /// page), and every process of the machine stops.
    fn power_gone(&self, keep: Keep, _no_call_runs: RwLockWriteGuard<'_, ()>) {
        let tear = *lock(&self.tear);
        self.crashed.store(true, Ordering::Release);
        self.power.fetch_add(1, Ordering::AcqRel);
        let Some(d) = lock(&self.durable).take() else { return };
        for c in d.names.iter().rev() {
            if keep == Keep::Removals && c.removal {
                continue;
            }
            // A change undone may find its name gone already; it is lost then.
            let _ = match &c.undo {
                Undo::Remove(p) => fs::remove_file(p),
                Undo::RemoveDir(p) => fs::remove_dir_all(p),
                Undo::MakeDir(p) => fs::create_dir(p),
                Undo::Back { from, to } => fs::rename(from, to),
            };
        }
        for folder in &d.seen {
            let Ok(entries) = fs::read_dir(folder) else { continue };
            // A folder may carry the id of a file removed before it was made.
            for e in entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
                let Ok(id) = self.real.file_id_of(&e.path()) else { continue };
                if d.dirty.contains(&id) {
                    let now = fs::read(e.path()).unwrap_or_default();
                    let flushed = d.flushed.get(&id).cloned().unwrap_or_default();
                    fs::write(e.path(), torn(&flushed, &now, tear)).unwrap();
                }
            }
        }
        let _ = fs::remove_dir_all(&d.stash);
    }

    /// Runs `f` with the change it makes followed, if a cut is planted.
    fn follow(&self, f: impl FnOnce(&mut Durable)) {
        if let Some(d) = lock(&self.durable).as_mut() {
            f(d);
        }
    }

    fn made(&self, path: &Path, removal: bool, undo: impl FnOnce(PathBuf) -> Undo) {
        let path = shown(path);
        self.follow(|d| {
            d.seen.insert(parent(&path));
            d.names.push(NameChange { folder: parent(&path), removal, undo: undo(path) });
        });
    }

    /// Before a write: the file's bytes as last flushed are known.
    fn writing(&self, h: &Handle) -> io::Result<()> {
        if lock(&self.durable).is_none() {
            return Ok(());
        }
        let id = self.real.file_id(h)?;
        let before = self.real.read_all(h)?;
        self.follow(|d| {
            d.seen.insert(parent(h.path()));
            d.flushed.entry(id).or_insert(before);
            d.dirty.insert(id);
        });
        Ok(())
    }

    /// After a flush of a file: its bytes now are its flushed bytes.
    fn flushed(&self, h: &Handle) -> io::Result<()> {
        if lock(&self.durable).is_none() {
            return Ok(());
        }
        let id = self.real.file_id(h)?;
        let now = self.real.read_all(h)?;
        self.follow(|d| {
            d.flushed.insert(id, now);
            d.dirty.remove(&id);
        });
        Ok(())
    }

    /// Whether this flush is the one planted to fail; it is used up.
    fn failing(&self, h: &Handle) -> bool {
        let mut f = lock(&self.fail_flush);
        if f.as_ref().is_some_and(|name| matches(h.path(), name)) {
            *f = None;
            return true;
        }
        false
    }

    /// A failed flush: the file's bytes not flushed go back to the last
    /// flush, and the file counts as flushed, so a flush tried again
    /// passes over nothing.
    fn drop_unflushed(&self, h: &Handle) -> io::Result<()> {
        let id = self.real.file_id(h)?;
        let back = {
            let d = lock(&self.durable);
            d.as_ref().filter(|d| d.dirty.contains(&id)).map(|d| d.flushed.get(&id).cloned().unwrap_or_default())
        };
        if let Some(bytes) = back {
            self.real.cut(h, 0)?;
            self.real.write_all_at(h, 0, &bytes)?;
            self.follow(|d| {
                d.dirty.remove(&id);
            });
        }
        Ok(())
    }

    /// Ends a call: a cut planted for just after it comes now.
    fn leave<T>(&self, call: RwLockReadGuard<'_, ()>, r: io::Result<T>) -> io::Result<T> {
        drop(call);
        let mine = {
            let mut c = lock(&self.cut_after);
            match *c {
                Some((t, keep)) if t == thread::current().id() => {
                    *c = None;
                    Some(keep)
                }
                _ => None,
            }
        };
        match mine {
            Some(keep) => {
                self.planted_cut(keep);
                Err(crashed())
            }
            None => r,
        }
    }

    /// The process's clock runs `by` behind the others': each touch it sets
    /// carries a time that much older, as if every other clock had stepped
    /// forward.
    pub fn touches_behind(&self, by: Duration) {
        self.behind.store(u64::try_from(by.as_nanos()).unwrap_or(u64::MAX), Ordering::Release);
    }

    /// Every call so far, in order.
    pub fn log(&self) -> Vec<Call> {
        lock(&self.log).clone()
    }

    /// Pauses the next call of one of `ops` on a name that matches.
    pub fn pause(&self, ops: &[Op], name: &str) -> Pause {
        self.plant_pause(None, ops, name)
    }

    /// Pauses this process's call number `n` (as [`FaultDisk::calls`]
    /// counts), whatever the call and its thread.
    pub fn pause_at_call(&self, n: u64) -> Pause {
        self.plant_pause(Some(n), &[], "")
    }

    fn plant_pause(&self, call: Option<u64>, ops: &[Op], name: &str) -> Pause {
        let (arrived_tx, arrived) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        let gate = Gate { call, ops: ops.to_vec(), name: name.into(), arrived: arrived_tx, go: go_rx };
        lock(&self.gates).push(gate);
        Pause { arrived, go }
    }

    /// Crashes at the next call `op` on a name that matches: it and every
    /// later call fail.
    pub fn crash_at(&self, op: Op, name: &str) {
        *lock(&self.crash) = Some((op, name.into()));
    }

    /// Starts a call: it is logged and counted, and a planted crash, cut or
    /// pause comes now. The call then runs under the machine's power: a cut
    /// waits for the calls running to end, and stops every later one.
    fn enter(&self, op: Op, path: &Path) -> io::Result<RwLockReadGuard<'_, ()>> {
        let path = &shown(path);
        lock(&self.log).push(Call { op, path: path.clone() });
        let number = self.calls.fetch_add(1, Ordering::AcqRel);
        if self.down() {
            return Err(crashed());
        }
        {
            let mut c = lock(&self.crash);
            if c.as_ref().is_some_and(|(o, n)| *o == op && matches(path, n)) {
                *c = None;
                self.crashed.store(true, Ordering::Release);
                return Err(crashed());
            }
        }
        if lock(&self.crash_call).take_if(|n| *n == number).is_some() {
            self.crashed.store(true, Ordering::Release);
            return Err(crashed());
        }
        let cut = {
            let mut c = lock(&self.cut);
            if c.as_ref().is_some_and(|(o, n, ..)| *o == op && matches(path, n)) {
                c.take().map(|(.., when, keep)| (when, keep))
            } else {
                let mut by_number = lock(&self.cut_call);
                if by_number.as_ref().is_some_and(|(n, ..)| *n == number) {
                    by_number.take().map(|(_, when, keep)| (when, keep))
                } else {
                    None
                }
            }
        };
        match cut {
            Some((When::Before, keep)) => {
                self.planted_cut(keep);
                return Err(crashed());
            }
            Some((When::After, keep)) => *lock(&self.cut_after) = Some((thread::current().id(), keep)),
            None => {}
        }
        self.gate(op, path, Some(number));
        let running = self.cutting.read().unwrap_or_else(PoisonError::into_inner);
        // A power cut while the call waited stopped this process too.
        if self.power.load(Ordering::Acquire) != self.born {
            return Err(crashed());
        }
        Ok(running)
    }

    /// Waits in a pause planted for this call, until it is let go or 10 s.
    fn gate(&self, op: Op, path: &Path, number: Option<u64>) {
        let gate = {
            let mut gates = lock(&self.gates);
            let here = |g: &Gate| match g.call {
                Some(_) => g.call == number,
                None => g.ops.contains(&op) && matches(path, &g.name),
            };
            let at = gates.iter().position(here);
            at.map(|i| gates.remove(i))
        };
        if let Some(g) = gate {
            let _ = g.arrived.send(());
            // Sleeps, not a park: an unpark sent while the thread is held is
            // for its own next park.
            let end = Instant::now() + Duration::from_secs(10);
            while g.go.try_recv() == Err(TryRecvError::Empty) && Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// What a planted path reads, or `None` for a path on the real disk.
    fn planted(&self, path: &Path) -> Option<io::Result<Vec<u8>>> {
        let p = path.to_str()?;
        let missing = || Err(io::Error::from(io::ErrorKind::NotFound));
        if p == "/proc/self/stat" {
            return Some(Ok(stat_line(self.who.pid, 'R', self.who.start).into_bytes()));
        }
        if p == "/proc/sys/kernel/random/boot_id" {
            return Some(Ok(format!("{}\n", self.who.boot).into_bytes()));
        }
        if p == "/etc/machine-id" {
            return Some(self.who.host.as_ref().map_or_else(missing, |h| Ok(format!("{h}\n").into_bytes())));
        }
        let pid = p.strip_prefix("/proc/")?.strip_suffix("/stat")?.parse().ok()?;
        Some(self.world.stat(pid))
    }
}

impl Disk for FaultDisk {
    fn create_new(&self, path: &Path) -> io::Result<Handle> {
        let call = self.enter(Op::CreateNew, path)?;
        let r = self.real.create_new(path);
        if let Ok(h) = &r {
            let id = self.real.file_id(h)?;
            self.follow(|d| {
                d.flushed.insert(id, Vec::new());
                d.dirty.remove(&id);
            });
            self.made(path, false, Undo::Remove);
        }
        self.leave(call, r)
    }

    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        let call = self.enter(Op::OpenRead, path)?;
        self.leave(call, self.real.open_read(path))
    }

    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        let call = self.enter(Op::OpenWrite, path)?;
        self.leave(call, self.real.open_write(path))
    }

    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        let call = self.enter(Op::ReadAt, h.path())?;
        self.leave(call, self.real.read_at(h, at, buf))
    }

    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
        let call = self.enter(Op::ReadAll, h.path())?;
        self.leave(call, self.real.read_all(h))
    }

    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
        let call = self.enter(Op::WriteAllAt, h.path())?;
        self.writing(h)?;
        let fits = self.fit(h, at, bytes.len())?;
        let r = self.real.write_all_at(h, at, bytes.get(..fits).unwrap_or_default());
        self.leave(call, r.and_then(|()| if fits < bytes.len() { Err(no_space()) } else { Ok(()) }))
    }

    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize> {
        let call = self.enter(Op::WriteAt, h.path())?;
        self.writing(h)?;
        let mut n = self.fit(h, at, bytes.len())?;
        {
            let mut short = lock(&self.short);
            if let Some((_, most)) = short.as_ref().filter(|(name, _)| matches(h.path(), name)) {
                n = n.min(*most);
                *short = None;
            }
        }
        if n == 0 && !bytes.is_empty() {
            return self.leave(call, Err(no_space()));
        }
        let r = self.real.write_at(h, at, bytes.get(..n).unwrap_or_default());
        self.leave(call, r)
    }

    fn written(&self, h: &Handle, from: u64) -> io::Result<Vec<Range<u64>>> {
        let hides = self.hides.load(Ordering::Acquire);
        let parts = self.real.written(h, from)?.into_iter().map(|p| p.start..p.end.saturating_sub(hides));
        Ok(parts.filter(|p| !p.is_empty()).collect())
    }

    fn sync_data(&self, h: &Handle) -> io::Result<()> {
        let call = self.enter(Op::SyncData, h.path())?;
        if self.failing(h) {
            let r = self.drop_unflushed(h).and_then(|()| Err(io::Error::from_raw_os_error(Errno::EIO as i32)));
            return self.leave(call, r);
        }
        let r = self.real.sync_data(h).and_then(|()| self.flushed(h));
        self.leave(call, r)
    }

    fn sync_all(&self, h: &Handle) -> io::Result<()> {
        let call = self.enter(Op::SyncAll, h.path())?;
        let r = self.real.sync_all(h).and_then(|()| self.flushed(h));
        self.leave(call, r)
    }

    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
        let call = self.enter(Op::Reserve, h.path())?;
        self.writing(h)?;
        {
            let mut room = lock(&self.room);
            if let Some(left) = *room {
                let growth = len.saturating_sub(self.real.size(h)?);
                if growth > left {
                    drop(room);
                    return self.leave(call, Err(no_space()));
                }
                *room = Some(left - growth);
            }
        }
        self.leave(call, self.real.reserve(h, len))
    }

    fn give_back(&self, h: &Handle, from: u64) -> io::Result<()> {
        let call = self.enter(Op::GiveBack, h.path())?;
        self.leave(call, self.real.give_back(h, from))
    }

    fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
        let call = self.enter(Op::Cut, h.path())?;
        self.writing(h)?;
        self.leave(call, self.real.cut(h, len))
    }

    fn size(&self, h: &Handle) -> io::Result<u64> {
        let call = self.enter(Op::Size, h.path())?;
        self.leave(call, self.real.size(h))
    }

    fn size_of(&self, path: &Path) -> io::Result<u64> {
        let call = self.enter(Op::SizeOf, path)?;
        self.leave(call, self.real.size_of(path))
    }

    fn modified_ns(&self, h: &Handle) -> io::Result<u64> {
        let call = self.enter(Op::Modified, h.path())?;
        self.leave(call, self.real.modified_ns(h))
    }

    fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()> {
        let call = self.enter(Op::SetModified, h.path())?;
        if self.quiet.load(Ordering::Acquire) {
            return self.leave(call, Ok(()));
        }
        self.leave(call, self.real.set_modified_ns(h, ns.saturating_sub(self.behind.load(Ordering::Acquire))))
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        let call = self.enter(Op::HardLink, to)?;
        let r = self.real.hard_link(from, to);
        if r.is_ok() {
            self.made(to, false, Undo::Remove);
        }
        self.leave(call, r)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let call = self.enter(Op::Rename, from)?;
        // A rename over a name replaces it in one step: a cut before the
        // folder's flush brings the old file back, kept by a link. A folder
        // moved to another one is back in its own.
        let (mut kept, folder) = (None, fs::metadata(from).is_ok_and(|m| m.is_dir()));
        self.follow(|d| {
            if folder {
                return;
            }
            assert_eq!(parent(from), parent(to), "a cut follows a file's renames within one folder only");
            let k = d.stash.join(d.kept.to_string());
            d.kept += 1;
            if fs::hard_link(to, &k).is_ok() {
                kept = Some(k);
            }
        });
        let r = self.real.rename(from, to);
        match (&r, kept) {
            (Ok(()), Some(k)) => self.made(to, false, |to| Undo::Back { from: k, to }),
            (_, Some(k)) => {
                let _ = fs::remove_file(k);
            }
            _ => {}
        }
        if r.is_ok() {
            self.made(from, false, |back| Undo::Back { from: shown(to), to: back });
        }
        self.leave(call, r)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        let call = self.enter(Op::RemoveFile, path)?;
        let mut kept = None;
        self.follow(|d| {
            let k = d.stash.join(d.kept.to_string());
            d.kept += 1;
            if fs::hard_link(path, &k).is_ok() {
                kept = Some(k);
            }
        });
        let r = self.real.remove_file(path);
        match (&r, kept) {
            (Ok(()), Some(k)) => self.made(path, true, |to| Undo::Back { from: k, to }),
            (_, Some(k)) => {
                let _ = fs::remove_file(k);
            }
            _ => {}
        }
        self.leave(call, r)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        let call = self.enter(Op::RemoveDir, path)?;
        let r = self.real.remove_dir(path);
        if r.is_ok() {
            self.made(path, true, Undo::MakeDir);
        }
        self.leave(call, r)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        let call = self.enter(Op::CreateDir, path)?;
        let r = self.real.create_dir(path);
        if r.is_ok() {
            self.made(path, false, Undo::RemoveDir);
            self.follow(|d| {
                d.seen.insert(path.to_path_buf());
            });
        }
        self.leave(call, r)
    }

    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        let call = self.enter(Op::SyncDir, path)?;
        let r = self.real.sync_dir(path);
        if r.is_ok() {
            let path = shown(path);
            self.follow(|d| d.names.retain(|c| c.folder != path));
        }
        self.leave(call, r)
    }

    fn list(&self, path: &Path) -> io::Result<Vec<String>> {
        let call = self.enter(Op::List, path)?;
        self.leave(call, self.real.list(path))
    }

    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
        let call = self.enter(Op::ReadSmall, path)?;
        let r = match self.planted(path) {
            Some(r) => r,
            None => self.real.read_small(path),
        };
        self.leave(call, r)
    }

    fn read_link(&self, path: &Path) -> io::Result<String> {
        let call = self.enter(Op::ReadLink, path)?;
        if path == Path::new("/proc/self/ns/pid") {
            return self.leave(call, Ok(self.who.ns.clone()));
        }
        self.leave(call, self.real.read_link(path))
    }

    fn hold(&self, h: &Handle) -> io::Result<bool> {
        let call = self.enter(Op::Hold, h.path())?;
        self.leave(call, self.real.hold(h))
    }

    fn file_id(&self, h: &Handle) -> io::Result<FileId> {
        let call = self.enter(Op::FileId, h.path())?;
        self.leave(call, self.real.file_id(h))
    }

    fn file_id_of(&self, path: &Path) -> io::Result<FileId> {
        let call = self.enter(Op::FileIdOf, path)?;
        self.leave(call, self.real.file_id_of(path))
    }

    fn name_of(&self, h: &Handle) -> io::Result<PathBuf> {
        let call = self.enter(Op::NameOf, h.path())?;
        let r = self.real.name_of(h);
        self.leave(call, r)
    }

    /// The room planted, or the real disk's: a read of counters, not a
    /// call a fault or a cut is planted at, so it is not logged or counted.
    /// No numbered call: it changes nothing on the disk.
    fn free(&self, h: &Handle) -> io::Result<u64> {
        self.gate(Op::Free, h.path(), None);
        if self.down() {
            return Err(crashed());
        }
        match *lock(&self.room) {
            Some(left) => Ok(left),
            None => self.real.free(h),
        }
    }

    fn fs_kind(&self, path: &Path) -> io::Result<i64> {
        let call = self.enter(Op::FsKind, path)?;
        let planted = *lock(&self.kind);
        self.leave(call, planted.map_or_else(|| self.real.fs_kind(path), Ok))
    }
}

impl Drop for FaultDisk {
    fn drop(&mut self) {
        // What was flushed is the machine's: the last process of it to go
        // takes it away.
        if Arc::strong_count(&self.durable) > 1 {
            return;
        }
        if let Some(d) = lock(&self.durable).take() {
            let _ = fs::remove_dir_all(&d.stash);
        }
    }
}
