//! The dir's lock and its lease: `dir-lease.1` and `.3` to `.13`
//! (spec/SHELL.md 2.4, "As built at H2").
//!
//! **The record.** One line of text, written whole to a side file and
//! hard-linked onto `lock` (`.1`):
//! `fero-lock 1 pid=.. start=.. boot=.. ns=.. host=.. epoch=.. made=..`.
//! The takeover marker is the same line under `fero-takeover 1`, put in
//! place onto `takeover` the same way (`.9`). The touch time is the file's
//! modified time: the holder sets it through the handle of the file it
//! linked, so a touch never writes the line and never reaches a record that
//! is not its own (`.8`).
//!
//! **Judging a holder.** From another machine: never taken (`.3`). In this
//! boot and this pid namespace: live while its pid lives with its start
//! time (`.4`). Else, by its lease alone (`.5`). Before a holder is called
//! stale, its touch time is watched for the rest of its lease (`.6`).
//!
//! **A takeover** runs under the marker (`.9`), looks at `lock` again under
//! it (`.10`), moves a stale marker by a rename and a look (`.11`), and
//! takes a new, higher epoch (`.13`). The lease thread touches the lock
//! (`.7`, `.8`); a release removes only its own record (`.12`).

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rule::rule;

use crate::clock;
use crate::disk::{Disk, Handle};
use crate::Refused;

/// The lease's dials (SHELL 2.4, "As built at H2"; guesses, set with
/// SHELL 7.2's dials from H11's runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A lock untouched this long is stale, judged by its lease.
    pub lease_ns: u64,
    /// The lease thread touches the lock this often.
    pub touch_ns: u64,
    /// The watch before stale reads the touch time this often.
    pub poll_ns: u64,
}

impl Dials {
    /// The shell's dials: a lease of 10 s, a touch each 1 s, a poll each
    /// 0.5 s.
    pub const SHELL: Dials = Dials { lease_ns: 10_000_000_000, touch_ns: 1_000_000_000, poll_ns: 500_000_000 };
}

/// What stopped a take or an open: a refusal, or the disk's own error.
#[derive(Debug)]
pub enum Error {
    /// A named refusal of SHAPES 11.7.
    Refused(Refused),
    /// The disk's error.
    Disk(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Disk(e)
    }
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        Error::Refused(r)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(r) => write!(f, "{r}"),
            Error::Disk(e) => write!(f, "disk: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// Who a process is, as a lock record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Me {
    /// Its pid, in its own pid namespace.
    pub pid: u32,
    /// When it started: field 22 of `/proc/<pid>/stat`, in clock ticks
    /// since the machine booted.
    pub start: u64,
    /// The machine's boot id (`/proc/sys/kernel/random/boot_id`).
    pub boot: String,
    /// Its pid namespace, where `/proc/self/ns/pid` points.
    pub ns: String,
    /// The machine id (`/etc/machine-id`), or `-` where there is none.
    pub host: String,
}

/// A pid's entry in `/proc`: its state and its start time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    pid: u32,
    state: char,
    start: u64,
}

/// Reads `/proc/<pid>/stat`'s line: the pid, then the name in brackets
/// (which may hold spaces and brackets), then the state (field 3) and on
/// to the start time (field 22).
fn stat_of(bytes: &[u8]) -> Option<Stat> {
    let text = core::str::from_utf8(bytes).ok()?;
    let pid = text.split(' ').next()?.parse().ok()?;
    let rest = text.get(text.rfind(')')? + 1..)?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let start = fields.nth(18)?.parse().ok()?;
    Some(Stat { pid, state, start })
}

/// A small file's text with its line break cut, or `None` if there is none.
fn line_of(disk: &dyn Disk, path: &str) -> io::Result<Option<String>> {
    match disk.read_small(Path::new(path)) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).trim().to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Me {
    /// This process, read through the seam (`/proc` and `/etc/machine-id`).
    ///
    /// # Errors
    /// The disk's error, or `InvalidData` for a `/proc` entry it cannot read.
    pub fn read(disk: &dyn Disk) -> io::Result<Me> {
        let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("cannot read {what}"));
        let stat = stat_of(&disk.read_small(Path::new("/proc/self/stat"))?).ok_or_else(|| bad("/proc/self/stat"))?;
        let boot = line_of(disk, "/proc/sys/kernel/random/boot_id")?.ok_or_else(|| bad("the boot id"))?;
        let ns = disk.read_link(Path::new("/proc/self/ns/pid"))?;
        let host = line_of(disk, "/etc/machine-id")?.filter(|h| !h.is_empty()).unwrap_or_else(|| "-".into());
        let word = |s: &str| !s.is_empty() && !s.contains(char::is_whitespace) && !s.contains('=');
        if !word(&boot) || !word(&ns) || !word(&host) {
            return Err(bad("an id with a space or `=` in it"));
        }
        Ok(Me { pid: stat.pid, start: stat.start, boot, ns, host })
    }
}

/// The two kinds of line: a lock record and a takeover marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Lock,
    Marker,
}

impl Kind {
    const fn head(self) -> &'static str {
        match self {
            Kind::Lock => "fero-lock 1",
            Kind::Marker => "fero-takeover 1",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Kind::Lock => "lock",
            Kind::Marker => "takeover",
        }
    }
}

/// A lock record or a takeover marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its process.
    pub who: Me,
    /// The epoch it holds, or claims.
    pub epoch: u64,
    /// When it was written: nanoseconds since 1970.
    pub made: u64,
}

impl Record {
    fn line(&self, kind: Kind) -> String {
        let w = &self.who;
        format!(
            "{} pid={} start={} boot={} ns={} host={} epoch={} made={}\n",
            kind.head(),
            w.pid,
            w.start,
            w.boot,
            w.ns,
            w.host,
            self.epoch,
            self.made
        )
    }

    /// Reads a line strictly: the head, then each field in its place.
    fn parse(kind: Kind, bytes: &[u8]) -> Option<Record> {
        let text = core::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let rest = text.strip_prefix(kind.head())?.strip_prefix(' ')?;
        let mut f = rest.split(' ');
        let mut field = |name: &str| f.next()?.strip_prefix(name)?.strip_prefix('=').map(str::to_string);
        let pid = field("pid")?.parse().ok()?;
        let start = field("start")?.parse().ok()?;
        let boot = field("boot")?;
        let ns = field("ns")?;
        let host = field("host")?;
        let epoch = field("epoch")?.parse().ok()?;
        let made = field("made")?.parse().ok()?;
        if f.next().is_some() || boot.is_empty() || ns.is_empty() || host.is_empty() {
            return None;
        }
        Some(Record { who: Me { pid, start, boot, ns, host }, epoch, made })
    }
}

/// How a holder is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// From another machine: never taken.
    Foreign,
    /// In this boot and this pid namespace: by its pid.
    Pid,
    /// Elsewhere on this machine: by its lease alone.
    Lease,
}

/// What a look at a holder found.
#[derive(Debug)]
enum Verdict {
    /// It holds: the refusal names it.
    Live(Refused),
    /// It is stale.
    Stale,
    /// The record changed under the look: start again.
    Changed,
}

/// What the watch before stale saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watched {
    /// No touch for the rest of the lease.
    Quiet,
    /// A touch: the holder lives.
    Touched,
    /// Another record, or none: start again.
    Changed,
}

/// How many times a take starts again before it refuses.
const ROUNDS: u32 = 8;

/// A taker: one process trying to take one dir.
#[derive(Debug)]
struct Taker<'a> {
    disk: &'a dyn Disk,
    dir: &'a Path,
    me: &'a Me,
    dials: Dials,
}

/// A side name's last part, unique in this process.
fn next_n() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// The epoch a name in the dir carries, if any.
fn epoch_in(name: &str) -> Option<u64> {
    if let Some(k) = name.strip_prefix("retired-") {
        return k.parse().ok();
    }
    if let Some(k) = name.strip_prefix('e') {
        return k.parse().ok();
    }
    let side = name.strip_prefix("lock.").or_else(|| name.strip_prefix("takeover."))?;
    side.split('.').next()?.parse().ok()
}

impl Taker<'_> {
    fn path(&self, kind: Kind) -> PathBuf {
        self.dir.join(kind.name())
    }

    fn side(&self, kind: Kind, epoch: u64) -> PathBuf {
        self.dir.join(format!("{}.{epoch}.{}.{}", kind.name(), self.me.pid, next_n()))
    }

    /// The line a name holds and its touch time, or `None` with no file.
    fn look(&self, path: &Path) -> io::Result<Option<(Vec<u8>, u64)>> {
        let h = match self.disk.open_read(path) {
            Ok(h) => h,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let line = self.disk.read_all(&h)?;
        Ok(Some((line, self.disk.modified_ns(&h)?)))
    }

    /// The epoch to take (`.13`): one more than any the dir names.
    fn next_epoch(&self) -> io::Result<u64> {
        let mut most = 0;
        for name in self.disk.list(self.dir)? {
            most = most.max(epoch_in(&name).unwrap_or(0));
        }
        for kind in [Kind::Lock, Kind::Marker] {
            if let Some((line, _)) = self.look(&self.path(kind))? {
                most = most.max(Record::parse(kind, &line).map_or(0, |r| r.epoch));
            }
        }
        Ok(rule!("dir-lease.13", most + 1, off = most.max(1)))
    }

    /// Puts `line` in place at `kind`'s name, in one atomic step: written
    /// whole to a side file, flushed, hard-linked onto the name, the side
    /// name removed (`.1`). Gives the file's handle; `AlreadyExists` when
    /// the name is taken.
    fn put(&self, kind: Kind, epoch: u64, line: &str) -> io::Result<Handle> {
        rule!("dir-lease.1", self.put_by_link(kind, epoch, line), off = self.put_in_place(kind, line))
    }

    fn put_by_link(&self, kind: Kind, epoch: u64, line: &str) -> io::Result<Handle> {
        let side = loop {
            let side = self.side(kind, epoch);
            match self.disk.create_new(&side) {
                Ok(h) => break (side, h),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        };
        let (side, h) = side;
        self.disk.write_all_at(&h, 0, line.as_bytes())?;
        self.disk.sync_data(&h)?;
        let linked = self.disk.hard_link(&side, &self.path(kind));
        self.disk.remove_file(&side)?;
        linked?;
        self.disk.sync_dir(self.dir)?;
        Ok(h)
    }

    /// `.1`'s off form: the record written in place under its own name.
    fn put_in_place(&self, kind: Kind, line: &str) -> io::Result<Handle> {
        let h = self.disk.create_new(&self.path(kind))?;
        self.disk.write_all_at(&h, 0, line.as_bytes())?;
        self.disk.sync_data(&h)?;
        Ok(h)
    }

    /// Removes the name if it still holds `line`: a rename to a side name of
    /// this process, then a look at what came. Not the line: it goes back
    /// (a newer one already there keeps its place). True if it was removed.
    fn remove_if(&self, kind: Kind, epoch: u64, line: &[u8]) -> io::Result<bool> {
        let side = self.side(kind, epoch);
        match self.disk.rename(&self.path(kind), &side) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
        let came = self.disk.read_small(&side)?;
        let ours = came == line;
        if !ours {
            match self.disk.hard_link(&side, &self.path(kind)) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        self.disk.remove_file(&side)?;
        Ok(ours)
    }

    /// Removes a name with no look.
    fn unlink(&self, kind: Kind) -> io::Result<bool> {
        match self.disk.remove_file(&self.path(kind)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// How a record's holder is judged.
    fn way_of(&self, r: &Record) -> Way {
        let same_boot = r.who.boot == self.me.boot;
        let same_host = r.who.host != "-" && r.who.host == self.me.host;
        if rule!("dir-lease.3", !same_boot && !same_host, off = false) {
            return Way::Foreign;
        }
        if same_boot && rule!("dir-lease.5", r.who.ns == self.me.ns, off = true) {
            Way::Pid
        } else {
            Way::Lease
        }
    }

    /// Whether a pid lives with this start time, in this pid namespace.
    fn alive(&self, pid: u32, start: u64) -> io::Result<bool> {
        let stat = match self.disk.read_small(&PathBuf::from(format!("/proc/{pid}/stat"))) {
            Ok(b) => stat_of(&b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let Some(s) = stat else { return Ok(false) };
        Ok(rule!("dir-lease.4", s.start == start && !matches!(s.state, 'Z' | 'X'), off = true))
    }

    /// Watches the touch time of `kind`'s name for `rest_ns`.
    fn watch(&self, kind: Kind, line: &[u8], touched: u64, rest_ns: u64) -> io::Result<Watched> {
        let end = clock::steady_ns().saturating_add(rest_ns);
        loop {
            let now = clock::steady_ns();
            if now >= end {
                return Ok(Watched::Quiet);
            }
            thread::sleep(Duration::from_nanos(self.dials.poll_ns.min(end - now)));
            match self.look(&self.path(kind))? {
                Some((l, _)) if l != line => return Ok(Watched::Changed),
                Some((_, t)) if t != touched => return Ok(Watched::Touched),
                Some(_) => {}
                None => return Ok(Watched::Changed),
            }
        }
    }

    /// Judges the record `kind`'s name holds, touched at `touched`. A lock
    /// is watched before it is called stale (`.6`); a marker is not, since
    /// nothing touches a marker.
    fn judge(&self, kind: Kind, r: &Record, line: &[u8], touched: u64) -> io::Result<Verdict> {
        let pid = r.who.pid;
        let dir = self.dir.display();
        let age = clock::wall_ns().saturating_sub(touched);
        let what = match kind {
            Kind::Lock => format!("the dir {dir} is held by process {pid}"),
            Kind::Marker => format!("the dir {dir} is being taken over by process {pid}"),
        };
        let way = self.way_of(r);
        let live = match way {
            Way::Foreign => {
                let (host, boot) = (&r.who.host, &r.who.boot);
                let why = format!("{what} on another machine (machine id {host}, boot id {boot}), never taken over");
                return Ok(Verdict::Live(Refused::dir_held(why)));
            }
            Way::Pid => self.alive(pid, r.who.start)?,
            Way::Lease => kind == Kind::Marker && age < self.dials.lease_ns,
        };
        if live {
            let why = match way {
                Way::Pid => format!("{what} on this machine, which is running"),
                _ => format!("{what} in another pid namespace or an earlier boot, touched within its lease"),
            };
            return Ok(Verdict::Live(Refused::dir_held(why)));
        }
        if kind == Kind::Marker {
            return Ok(Verdict::Stale);
        }
        let rest = self.dials.lease_ns.saturating_sub(age);
        let watched = rule!("dir-lease.6", self.watch(kind, line, touched, rest)?, off = Watched::Quiet);
        Ok(match watched {
            Watched::Quiet => Verdict::Stale,
            Watched::Touched => Verdict::Live(Refused::dir_held(format!("{what}, which touched its lock just now"))),
            Watched::Changed => Verdict::Changed,
        })
    }

    /// Claims the takeover marker (`.9`). `Ok(None)` when the claim must
    /// start again; a live marker is refused.
    fn claim_marker(&self, epoch: u64) -> Result<Option<String>, Error> {
        let line = Record { who: self.me.clone(), epoch, made: clock::wall_ns() }.line(Kind::Marker);
        match self.put(Kind::Marker, epoch, &line) {
            Ok(_) => return Ok(Some(line)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let Some((held, touched)) = self.look(&self.path(Kind::Marker))? else { return Ok(None) };
        let Some(r) = Record::parse(Kind::Marker, &held) else {
            let why = format!("the dir {} has a takeover marker this process cannot read", self.dir.display());
            return Err(Refused::dir_held(why).into());
        };
        match self.judge(Kind::Marker, &r, &held, touched)? {
            Verdict::Live(refused) => Err(refused.into()),
            Verdict::Changed => Ok(None),
            Verdict::Stale => {
                // Moved by a rename and a look (`.11`); either way, claim again.
                rule!("dir-lease.11", self.remove_if(Kind::Marker, epoch, &held)?, off = self.unlink(Kind::Marker)?);
                Ok(None)
            }
        }
    }

    /// Takes over a lock judged stale, whose line was `judged`. `Ok(None)`
    /// when the take must start again.
    fn takeover(&self, epoch: u64, judged: &[u8], line: &str) -> Result<Option<Handle>, Error> {
        let marker = rule!("dir-lease.9", Some(self.claim_marker(epoch)?), off = None);
        let own = match marker {
            Some(None) => return Ok(None),
            Some(Some(own)) => Some(own),
            None => None,
        };
        let drop_marker = |own: &Option<String>| -> io::Result<()> {
            if let Some(own) = own {
                self.remove_if(Kind::Marker, epoch, own.as_bytes())?;
            }
            Ok(())
        };
        let lock = self.path(Kind::Lock);
        let same = rule!("dir-lease.10", self.look(&lock)?.is_some_and(|(l, _)| l == judged), off = true);
        if !same {
            drop_marker(&own)?;
            return Ok(None);
        }
        self.unlink(Kind::Lock)?;
        let put = self.put(Kind::Lock, epoch, line);
        drop_marker(&own)?;
        match put {
            Ok(h) => Ok(Some(h)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn take(&self) -> Result<Held, Error> {
        for _ in 0..ROUNDS {
            let epoch = self.next_epoch()?;
            let record = Record { who: self.me.clone(), epoch, made: clock::wall_ns() };
            let line = record.line(Kind::Lock);
            let handle = match self.put(Kind::Lock, epoch, &line) {
                Ok(h) => Some(h),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                Err(e) => return Err(e.into()),
            };
            let handle = match handle {
                Some(h) => Some(h),
                None => {
                    let Some((held, touched)) = self.look(&self.path(Kind::Lock))? else { continue };
                    let Some(r) = Record::parse(Kind::Lock, &held) else {
                        let shown = String::from_utf8_lossy(&held);
                        let why =
                            format!("the dir {} has a lock this process cannot read: {:?}", self.dir.display(), shown);
                        return Err(Refused::dir_held(why).into());
                    };
                    match self.judge(Kind::Lock, &r, &held, touched)? {
                        Verdict::Live(refused) => return Err(refused.into()),
                        Verdict::Changed => None,
                        Verdict::Stale => self.takeover(epoch, &held, &line)?,
                    }
                }
            };
            if let Some(handle) = handle {
                let lock = self.path(Kind::Lock);
                return Ok(Held { record, line, handle, lock });
            }
        }
        let why = format!("the dir {}'s lock kept changing while this process tried to take it", self.dir.display());
        Err(Refused::dir_held(why).into())
    }
}

/// A lock this process holds: its record, its line, and the handle of the
/// file it linked onto `lock`.
#[derive(Debug)]
pub struct Held {
    record: Record,
    line: String,
    handle: Handle,
    lock: PathBuf,
}

impl Held {
    /// The record this process put in place.
    #[must_use]
    pub const fn record(&self) -> &Record {
        &self.record
    }
}

/// Takes the dir's lock at `dir` for the process `me`, with a new, higher
/// epoch.
///
/// # Errors
/// `dir-held` when a live holder has it, a machine's other than this one
/// has it, a takeover is under way, or its lock cannot be read; the disk's
/// error.
pub fn take(disk: &dyn Disk, dir: &Path, me: &Me, dials: Dials) -> Result<Held, Error> {
    Taker { disk, dir, me, dials }.take()
}

/// What a lost lease calls: the product stops the process.
pub type OnLost = Box<dyn FnOnce(Refused) + Send>;

/// The product's answer to a lost lease: the sentence on the error stream,
/// and exit with `dir-held`'s code (SHELL 2.4, "As built at H2").
#[must_use]
pub fn stop_process() -> OnLost {
    Box::new(|r: Refused| r.stop())
}

/// The part of a lease its thread shares.
#[derive(Debug)]
struct Inner {
    disk: Arc<dyn Disk>,
    held: Held,
    dir: PathBuf,
    stop: AtomicBool,
}

impl Inner {
    /// One touch: of its own record, through its handle, after a look that
    /// finds the record still its own (`.8`). A foreign record, or none, is
    /// a lost lease.
    fn touch(&self) -> Result<(), Refused> {
        rule!("dir-lease.8", self.touch_own(), off = self.touch_by_name())
    }

    fn touch_own(&self) -> Result<(), Refused> {
        match self.disk.read_small(&self.held.lock) {
            Ok(b) if b == self.held.line.as_bytes() => {
                // A touch that fails is tried again next time; the look decides.
                let _ = self.disk.set_modified_ns(&self.held.handle, clock::wall_ns());
                Ok(())
            }
            Ok(_) => Err(self.lost()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(self.lost()),
            Err(_) => Ok(()),
        }
    }

    /// `.8`'s off form: the lock touched by its name, whatever it holds.
    fn touch_by_name(&self) -> Result<(), Refused> {
        if let Ok(h) = self.disk.open_write(&self.held.lock) {
            let _ = self.disk.set_modified_ns(&h, clock::wall_ns());
        }
        Ok(())
    }

    fn lost(&self) -> Refused {
        let dir = self.dir.display();
        Refused::dir_held(format!("the dir {dir} was taken over: its lock no longer holds this process's record"))
    }
}

/// A held lock with its lease thread, which touches it (`.7`).
#[derive(Debug)]
pub struct Lease {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

impl Lease {
    /// Starts the lease thread on a lock just taken. A lost lease calls
    /// `on_lost` once, and the thread ends.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(disk: Arc<dyn Disk>, dir: &Path, held: Held, dials: Dials, on_lost: OnLost) -> io::Result<Lease> {
        let inner = Arc::new(Inner { disk, held, dir: dir.to_path_buf(), stop: AtomicBool::new(false) });
        let mut thread = None;
        rule!("dir-lease.7", {
            let i = Arc::clone(&inner);
            let period = Duration::from_nanos(dials.touch_ns);
            let spawned = thread::Builder::new().name("fero-lease".into()).spawn(move || loop {
                thread::park_timeout(period);
                if i.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Err(r) = i.touch() {
                    on_lost(r);
                    return;
                }
            })?;
            thread = Some(spawned);
        });
        Ok(Lease { inner, thread })
    }

    /// The record this process holds the dir by.
    #[must_use]
    pub fn record(&self) -> &Record {
        &self.inner.held.record
    }

    /// The line of this process's record, as `lock` holds it.
    #[must_use]
    pub fn record_line(&self) -> &str {
        &self.inner.held.line
    }

    /// One touch, as the lease thread makes it; for a loop with no lease
    /// thread of its own.
    ///
    /// # Errors
    /// `dir-held` when the lock no longer holds this process's record.
    pub fn touch(&self) -> Result<(), Refused> {
        self.inner.touch()
    }

    fn stop_thread(&mut self) {
        self.inner.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            // A lease thread that panicked has nothing left to stop.
            let _ = t.join();
        }
    }

    /// Stops the lease thread, then removes the lock if its record is still
    /// this process's own (`.12`): by a rename and a look, never by name.
    ///
    /// # Errors
    /// The disk's error.
    pub fn release(mut self) -> io::Result<bool> {
        self.stop_thread();
        let i = &self.inner;
        let me = &i.held.record.who;
        let t = Taker { disk: &*i.disk, dir: &i.dir, me, dials: Dials::SHELL };
        let line = i.held.line.as_bytes();
        rule!("dir-lease.12", t.remove_if(Kind::Lock, i.held.record.epoch, line), off = t.unlink(Kind::Lock))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stat_line_is_read_past_a_name_with_spaces_and_brackets() {
        let mut line = String::from("4101 (a (b) c) S");
        for k in 4..=21 {
            line.push_str(&format!(" {k}"));
        }
        line.push_str(" 987654 23 24\n");
        assert_eq!(stat_of(line.as_bytes()), Some(Stat { pid: 4101, state: 'S', start: 987_654 }));
        assert_eq!(stat_of(b"4101 (x) S 1 2"), None);
        let real = std::fs::read("/proc/self/stat").unwrap();
        assert_eq!(stat_of(&real).map(|s| s.pid), Some(std::process::id()));
    }

    #[test]
    fn a_record_reads_back_and_a_bent_one_is_not_read() {
        let who = Me { pid: 7, start: 99, boot: "b-1".into(), ns: "pid:[4026531836]".into(), host: "-".into() };
        let r = Record { who, epoch: 3, made: 1_700_000_000_000_000_000 };
        let line = r.line(Kind::Lock);
        assert_eq!(
            line,
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=pid:[4026531836] host=- epoch=3 made=1700000000000000000\n"
        );
        assert_eq!(Record::parse(Kind::Lock, line.as_bytes()), Some(r.clone()));
        assert_eq!(Record::parse(Kind::Marker, line.as_bytes()), None);
        assert_eq!(Record::parse(Kind::Marker, r.line(Kind::Marker).as_bytes()), Some(r));
        for bent in [
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=3 made=1",
            "fero-lock 2 pid=7 start=99 boot=b-1 ns=n host=- epoch=3 made=1\n",
            "fero-lock 1 start=99 pid=7 boot=b-1 ns=n host=- epoch=3 made=1\n",
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=3 made=1 more=2\n",
            "fero-lock 1 pid=x start=99 boot=b-1 ns=n host=- epoch=3 made=1\n",
            "",
        ] {
            assert_eq!(Record::parse(Kind::Lock, bent.as_bytes()), None, "{bent:?}");
        }
    }

    #[test]
    fn names_give_their_epochs() {
        assert_eq!(epoch_in("e12"), Some(12));
        assert_eq!(epoch_in("retired-3"), Some(3));
        assert_eq!(epoch_in("lock.5.4101.0"), Some(5));
        assert_eq!(epoch_in("takeover.6.4101.2"), Some(6));
        assert_eq!(epoch_in("lock"), None);
        assert_eq!(epoch_in("takeover"), None);
        assert_eq!(epoch_in("else"), None);
    }

    #[test]
    fn this_process_reads_itself() {
        let me = Me::read(&crate::disk::RealDisk).unwrap();
        assert_eq!(me.pid, std::process::id());
        assert!(me.ns.starts_with("pid:["));
        assert!(!me.boot.is_empty());
    }
}
