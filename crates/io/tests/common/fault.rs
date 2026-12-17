//! `FaultDisk`: the `Disk` seam for tests (spec/SHELL.md 2.4, "As built at
//! H1" and "As built at H2"). It runs each call on the real disk, in a real
//! temporary folder, and around it:
//! - logs every call, with its path, in order;
//! - plants who the process is: its `/proc/self/stat`, boot id, pid
//!   namespace and machine id; and the `/proc/<pid>/stat` of the processes
//!   of its world, which several `FaultDisk`s share;
//! - pauses the thread that makes a named call until the test lets it go;
//! - crashes at a named call: that call and every later one fail;
//! - steps a process's clock: its touches carry a time this far behind.
//!
//! A name in a pause or a crash matches a file's name whole, or, ending in
//! `*`, its start.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ::io::disk::{Disk, FileId, Handle, RealDisk};

/// Each call the seam has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    CreateNew,
    OpenRead,
    OpenWrite,
    ReadAt,
    ReadAll,
    WriteAllAt,
    SyncData,
    SyncAll,
    Reserve,
    Cut,
    Size,
    SizeOf,
    Modified,
    SetModified,
    HardLink,
    Rename,
    RemoveFile,
    CreateDir,
    SyncDir,
    List,
    ReadSmall,
    ReadLink,
    Hold,
    FileId,
    FileIdOf,
}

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

    /// A process gone.
    pub fn kill(&self, pid: u32) {
        lock(&self.procs).remove(&pid);
    }

    fn stat(&self, pid: u32) -> Option<String> {
        lock(&self.procs).get(&pid).cloned()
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
    ops: Vec<Op>,
    name: String,
    arrived: Sender<()>,
    go: Receiver<()>,
}

/// Whether a path's file name matches `pattern`: whole, or by its start
/// when the pattern ends in `*`.
fn matches(path: &Path, pattern: &str) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match pattern.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => name == pattern,
    }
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
}

fn crashed() -> io::Error {
    io::Error::other("a planted crash")
}

impl FaultDisk {
    /// A process of `world`, running.
    pub fn new(who: Who, world: &Arc<World>) -> Arc<FaultDisk> {
        world.run(who.pid, who.start);
        Arc::new(FaultDisk {
            real: RealDisk,
            who,
            world: Arc::clone(world),
            log: Mutex::new(Vec::new()),
            gates: Mutex::new(Vec::new()),
            crash: Mutex::new(None),
            crashed: AtomicBool::new(false),
            behind: AtomicU64::new(0),
        })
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
        let (arrived_tx, arrived) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        lock(&self.gates).push(Gate { ops: ops.to_vec(), name: name.into(), arrived: arrived_tx, go: go_rx });
        Pause { arrived, go }
    }

    /// Crashes at the next call `op` on a name that matches: it and every
    /// later call fail.
    pub fn crash_at(&self, op: Op, name: &str) {
        *lock(&self.crash) = Some((op, name.into()));
    }

    fn enter(&self, op: Op, path: &Path) -> io::Result<()> {
        lock(&self.log).push(Call { op, path: path.to_path_buf() });
        if self.crashed.load(Ordering::Acquire) {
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
        let gate = {
            let mut gates = lock(&self.gates);
            let at = gates.iter().position(|g| g.ops.contains(&op) && matches(path, &g.name));
            at.map(|i| gates.remove(i))
        };
        if let Some(g) = gate {
            let _ = g.arrived.send(());
            let _ = g.go.recv_timeout(Duration::from_secs(10));
        }
        Ok(())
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
        Some(self.world.stat(pid).map_or_else(missing, |s| Ok(s.into_bytes())))
    }
}

impl Disk for FaultDisk {
    fn create_new(&self, path: &Path) -> io::Result<Handle> {
        self.enter(Op::CreateNew, path)?;
        self.real.create_new(path)
    }

    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        self.enter(Op::OpenRead, path)?;
        self.real.open_read(path)
    }

    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        self.enter(Op::OpenWrite, path)?;
        self.real.open_write(path)
    }

    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.enter(Op::ReadAt, h.path())?;
        self.real.read_at(h, at, buf)
    }

    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
        self.enter(Op::ReadAll, h.path())?;
        self.real.read_all(h)
    }

    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.enter(Op::WriteAllAt, h.path())?;
        self.real.write_all_at(h, at, bytes)
    }

    fn sync_data(&self, h: &Handle) -> io::Result<()> {
        self.enter(Op::SyncData, h.path())?;
        self.real.sync_data(h)
    }

    fn sync_all(&self, h: &Handle) -> io::Result<()> {
        self.enter(Op::SyncAll, h.path())?;
        self.real.sync_all(h)
    }

    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
        self.enter(Op::Reserve, h.path())?;
        self.real.reserve(h, len)
    }

    fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
        self.enter(Op::Cut, h.path())?;
        self.real.cut(h, len)
    }

    fn size(&self, h: &Handle) -> io::Result<u64> {
        self.enter(Op::Size, h.path())?;
        self.real.size(h)
    }

    fn size_of(&self, path: &Path) -> io::Result<u64> {
        self.enter(Op::SizeOf, path)?;
        self.real.size_of(path)
    }

    fn modified_ns(&self, h: &Handle) -> io::Result<u64> {
        self.enter(Op::Modified, h.path())?;
        self.real.modified_ns(h)
    }

    fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()> {
        self.enter(Op::SetModified, h.path())?;
        self.real.set_modified_ns(h, ns.saturating_sub(self.behind.load(Ordering::Acquire)))
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.enter(Op::HardLink, to)?;
        self.real.hard_link(from, to)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.enter(Op::Rename, from)?;
        self.real.rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.enter(Op::RemoveFile, path)?;
        self.real.remove_file(path)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.enter(Op::CreateDir, path)?;
        self.real.create_dir(path)
    }

    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        self.enter(Op::SyncDir, path)?;
        self.real.sync_dir(path)
    }

    fn list(&self, path: &Path) -> io::Result<Vec<String>> {
        self.enter(Op::List, path)?;
        self.real.list(path)
    }

    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.enter(Op::ReadSmall, path)?;
        match self.planted(path) {
            Some(r) => r,
            None => self.real.read_small(path),
        }
    }

    fn read_link(&self, path: &Path) -> io::Result<String> {
        self.enter(Op::ReadLink, path)?;
        if path == Path::new("/proc/self/ns/pid") {
            return Ok(self.who.ns.clone());
        }
        self.real.read_link(path)
    }

    fn hold(&self, h: &Handle) -> io::Result<bool> {
        self.enter(Op::Hold, h.path())?;
        self.real.hold(h)
    }

    fn file_id(&self, h: &Handle) -> io::Result<FileId> {
        self.enter(Op::FileId, h.path())?;
        self.real.file_id(h)
    }

    fn file_id_of(&self, path: &Path) -> io::Result<FileId> {
        self.enter(Op::FileIdOf, path)?;
        self.real.file_id_of(path)
    }
}
