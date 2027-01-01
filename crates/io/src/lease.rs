//! A server start's record and its lease (spec/DISK.md 2.2): `dir-lease.3`
//! to `.8`.
//!
//! **The record.** One line of text, `data/#log/<word>`, made whole by the
//! open (`root::make_file`): `fero-lock 1 pid=.. start=.. boot=.. ns=..
//! host=.. epoch=0 made=.. address=..` (DISK 3). The touch time is the file's modified
//! time: the lease thread sets it through the handle of the file it wrote,
//! after a look that finds the name still holds its line, so a touch never
//! writes the line and never reaches a record that is not its own (`.7`,
//! `.8`). A clean stop deletes it, last (DISK 2.6).
//!
//! **Judging a start.** A taker judges the start that holds a group's
//! highest hold by its record: from another machine never gone (`.3`); in
//! this boot and this pid namespace live while its pid lives with its
//! start time, else gone at once (`.4`); else by its lease alone (`.5`):
//! its touch time is watched before it is called gone, for the rest of its
//! lease and at least two touches and a poll (`.6`). A judgment never makes
//! a take safe; it only says when to take (DISK 2.2).

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nix::errno::Errno;
use rule::rule;

use crate::clock;
use crate::disk::{found, Disk, FileId, Handle};
use crate::root::{word_name, word_of};
use crate::tables::Tables;
use crate::Refused;

/// The lease's dials (SHELL 2.4; guesses, set with SHELL 7.2's dials from
/// H11's runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// A record untouched this long is gone, judged by its lease.
    pub lease_ns: u64,
    /// The lease thread touches the record this often.
    pub touch_ns: u64,
    /// The watch before stale reads the touch time this often.
    pub poll_ns: u64,
    /// The starts of a root have been the same this long before one asks for
    /// a group of another's (DISK 2.14): HEAL 2.6's `settle.ms`.
    pub settle_ns: u64,
    /// A free group waits this long for the start the share names (DISK 2.14).
    pub turn_ns: u64,
}

impl Dials {
    /// The shell's dials: a lease of 10 s, a touch each 1 s, a poll each
    /// 0.5 s, 30 s to settle, and 50 ms for a turn.
    pub const SHELL: Dials = Dials {
        lease_ns: 10_000_000_000,
        touch_ns: 1_000_000_000,
        poll_ns: 500_000_000,
        settle_ns: 30_000_000_000,
        turn_ns: 50_000_000,
    };

    /// Whether the dials hold together (SHELL 2.4): a lease of at least 3
    /// touches, so a holder that misses two touches in a row is still live
    /// and the watch's least, two touches and a poll, fits inside a lease;
    /// a poll no longer than a touch; none of them 0.
    ///
    /// # Errors
    /// `InvalidInput` for dials that do not.
    pub fn check(&self) -> io::Result<()> {
        let Dials { lease_ns, touch_ns, poll_ns, .. } = *self;
        let three_touches = touch_ns.checked_mul(3).is_some_and(|t| lease_ns >= t);
        if three_touches && poll_ns <= touch_ns && poll_ns > 0 {
            return Ok(());
        }
        let why = format!(
            "the lease's dials (lease {lease_ns} ns, touch {touch_ns} ns, poll {poll_ns} ns) need a lease of at least \
             3 touches, a poll no longer than a touch, and none of them 0"
        );
        Err(io::Error::new(io::ErrorKind::InvalidInput, why))
    }
}

/// What stopped a take or an open: a refusal, or the disk's own error.
#[derive(Debug)]
pub enum Error {
    /// A named refusal of SHAPES 11.7.
    Refused(Refused),
    /// The same, of this group of a table alone.
    Group(u16, Refused),
    /// The disk's error; also an `io::Error` of bad input
    /// (`InvalidInput`, dials that do not hold together).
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

impl Error {
    /// The error, which what was done for group `g` alone met, or, with
    /// `None`, what was done for all.
    #[must_use]
    pub fn of(self, g: Option<u16>) -> Error {
        match (self, g) {
            (Error::Refused(r), Some(g)) => Error::Group(g, r),
            (e, _) => e,
        }
    }
}

impl From<Error> for Refused {
    fn from(e: Error) -> Refused {
        match e {
            Error::Refused(r) | Error::Group(_, r) => r,
            Error::Disk(e) => e.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(r) | Error::Group(_, r) => write!(f, "{r}"),
            Error::Disk(e) => write!(f, "disk: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// Who a process is, as a start's record names it.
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
/// (which may hold spaces, brackets and bytes that are not UTF-8: Linux
/// cuts a long name at 15 bytes), then the state (field 3) and on to the
/// start time (field 22).
fn stat_of(bytes: &[u8]) -> Option<Stat> {
    let text = String::from_utf8_lossy(bytes);
    let pid = text.split(' ').next()?.parse().ok()?;
    let rest = text.get(text.rfind(')')? + 1..)?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let start = fields.nth(18)?.parse().ok()?;
    Some(Stat { pid, state, start })
}

/// A small file's text with its line break cut, or `None` if there is none.
fn line_of(disk: &dyn Disk, path: &str) -> io::Result<Option<String>> {
    Ok(found(disk.read_small(Path::new(path)))?.map(|b| String::from_utf8_lossy(&b).trim().to_string()))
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

/// A start's record (DISK 3): its process, the epoch field (0 since the
/// lock went), and when it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Its process.
    pub who: Me,
    /// The line's epoch field, kept in its place: 0.
    pub epoch: u64,
    /// When it was written: nanoseconds since 1970.
    pub made: u64,
}

/// A record line's head (DISK 3).
const HEAD: &str = "fero-lock 1";

impl Record {
    /// This process's record, made now.
    #[must_use]
    pub fn now(who: &Me) -> Record {
        Record { who: who.clone(), epoch: 0, made: clock::wall_ns() }
    }

    /// The record's line, with the start's address (DISK 3).
    #[must_use]
    pub fn start_line(&self, address: &str) -> String {
        let w = &self.who;
        format!(
            "{HEAD} pid={} start={} boot={} ns={} host={} epoch={} made={} address={address}\n",
            w.pid, w.start, w.boot, w.ns, w.host, self.epoch, self.made
        )
    }

    /// Reads a record strictly: the head, then each field in its place,
    /// and its address.
    #[must_use]
    pub fn read_start(bytes: &[u8]) -> Option<(Record, String)> {
        let text = core::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let rest = text.strip_prefix(HEAD)?.strip_prefix(' ')?;
        let mut f = rest.split(' ');
        let mut field = |name: &str| f.next()?.strip_prefix(name)?.strip_prefix('=').map(str::to_string);
        let pid = field("pid")?.parse().ok()?;
        let start = field("start")?.parse().ok()?;
        let boot = field("boot")?;
        let ns = field("ns")?;
        let host = field("host")?;
        let epoch = field("epoch")?.parse().ok()?;
        let made = field("made")?.parse().ok()?;
        let address = field("address")?;
        if f.next().is_some() || boot.is_empty() || ns.is_empty() || host.is_empty() {
            return None;
        }
        if address.is_empty() || address.contains(char::is_whitespace) {
            return None;
        }
        Some((Record { who: Me { pid, start, boot, ns, host }, epoch, made }, address))
    }
}

/// How a start is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// From another machine: never gone.
    Foreign,
    /// In this boot and this pid namespace: by its pid.
    Pid,
    /// Elsewhere on this machine: by its lease alone.
    Lease,
}

/// What the watch before gone saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watched {
    /// No touch for the rest of the lease.
    Quiet,
    /// A touch: the start lives.
    Touched,
    /// Another record, or none: judge again.
    Changed,
}

/// What a look at a record found: its line and its touch time.
#[derive(Debug)]
struct Seen {
    line: Vec<u8>,
    touched: u64,
}

/// One process judging others.
#[derive(Debug)]
struct Judge<'a> {
    disk: &'a dyn Disk,
    me: &'a Me,
    dials: Dials,
}

impl Judge<'_> {
    /// The line a record holds and its touch time, or `None` with no file.
    fn look(&self, path: &Path) -> io::Result<Option<Seen>> {
        let Some(handle) = found(self.disk.open_read(path))? else { return Ok(None) };
        let line = self.disk.read_all(&handle)?;
        let touched = self.disk.modified_ns(&handle)?;
        Ok(Some(Seen { line, touched }))
    }

    /// How a record's start is judged.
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

    /// Whether a pid lives with this start time, in this pid namespace. A
    /// process that ends while its entry is read fails the read with "no
    /// such process" (ESRCH): it is dead, as one with no entry.
    fn alive(&self, pid: u32, start: u64) -> io::Result<bool> {
        let stat = match self.disk.read_small(&PathBuf::from(format!("/proc/{pid}/stat"))) {
            Ok(b) => stat_of(&b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) if e.raw_os_error() == Some(Errno::ESRCH as i32) => return Ok(false),
            Err(e) => return Err(e),
        };
        let Some(s) = stat else { return Ok(false) };
        Ok(rule!("dir-lease.4", s.start == start && !matches!(s.state, 'Z' | 'X'), off = true))
    }

    /// Watches the touch time of the record at `path` for `rest_ns`.
    fn watch(&self, path: &Path, line: &[u8], touched: u64, rest_ns: u64) -> io::Result<Watched> {
        let end = clock::steady_ns().saturating_add(rest_ns);
        loop {
            let now = clock::steady_ns();
            if now >= end {
                return Ok(Watched::Quiet);
            }
            thread::sleep(Duration::from_nanos(self.dials.poll_ns.min(end - now)));
            match self.look(path)? {
                Some(s) if s.line != line => return Ok(Watched::Changed),
                Some(s) if s.touched != touched => return Ok(Watched::Touched),
                Some(_) => {}
                None => return Ok(Watched::Changed),
            }
        }
    }

    /// Judges the start whose record at `path` holds `line`, touched at
    /// `touched`. One judged by its lease is watched before it is called
    /// gone (`.6`); a dead pid of this boot and namespace is gone at once
    /// (`.4`).
    fn judge(&self, path: &Path, r: &Record, line: &[u8], touched: u64) -> io::Result<Option<bool>> {
        let way = self.way_of(r);
        let live = match way {
            Way::Foreign => return Ok(Some(true)),
            Way::Pid => self.alive(r.who.pid, r.who.start)?,
            Way::Lease => false,
        };
        if live {
            return Ok(Some(true));
        }
        if rule!("dir-lease.4", way == Way::Pid, off = false) {
            return Ok(Some(false));
        }
        // The rest of its lease; a start judged by its lease never less
        // than two touches and a poll, so one whose touches look a lease old
        // after a forward step of the wall clock still shows its next touch.
        let age = clock::wall_ns().saturating_sub(touched);
        let rest = self.dials.lease_ns.saturating_sub(age);
        let rest = match way {
            Way::Lease => rest.max(self.dials.touch_ns.saturating_mul(2).saturating_add(self.dials.poll_ns)),
            _ => rest,
        };
        Ok(match rule!("dir-lease.6", self.watch(path, line, touched, rest)?, off = Watched::Quiet) {
            Watched::Quiet => Some(false),
            Watched::Touched => Some(true),
            Watched::Changed => None,
        })
    }
}

/// What a judge of a server start's record found (spec/DISK.md 2.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judged {
    /// It lives: its address.
    Live(String),
    /// It is dead or hung, or has no record that reads: a hold of it may be
    /// taken.
    Gone,
    /// The record changed under the look: judge again.
    Changed,
}

/// Judges the server start whose record is `path` (DISK 2.2): on another
/// machine never gone (`.3`); in this boot and pid namespace by its pid
/// (`.4`); else by its touch, watched for the rest of its lease (`.5`,
/// `.6`). A start with no record that reads is gone. A judgment never makes
/// a take safe; it says only when to take.
///
/// # Errors
/// The disk's error.
pub fn judge_start(disk: &dyn Disk, me: &Me, dials: Dials, path: &Path) -> io::Result<Judged> {
    let j = Judge { disk, me, dials };
    let Some(seen) = j.look(path)? else { return Ok(Judged::Gone) };
    let Some((r, address)) = Record::read_start(&seen.line) else { return Ok(Judged::Gone) };
    Ok(match j.judge(path, &r, &seen.line, seen.touched)? {
        Some(true) => Judged::Live(address),
        Some(false) => Judged::Gone,
        None => Judged::Changed,
    })
}

/// A server start that looks live: its address, its machine's id and its
/// record's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The address clients reach it at.
    pub address: String,
    /// Its machine's id ([`Me::host`]).
    pub machine: String,
    /// Its record.
    pub record: PathBuf,
}

/// The server start whose record is `path`, if it looks live now, with no
/// wait: its record reads and names another machine (`.3`), or its pid
/// lives (`.4`), or, judged by its lease (`.5`), it was touched within
/// one. For whose files a start may delete and whom a client is sent to,
/// never for a take.
///
/// # Errors
/// The disk's error.
pub fn live_now(disk: &dyn Disk, me: &Me, dials: Dials, path: &Path) -> io::Result<Option<Holder>> {
    let j = Judge { disk, me, dials };
    let Some(seen) = j.look(path)? else { return Ok(None) };
    let Some((r, address)) = Record::read_start(&seen.line) else { return Ok(None) };
    let live = match j.way_of(&r) {
        Way::Foreign => true,
        Way::Pid => j.alive(r.who.pid, r.who.start)?,
        Way::Lease => clock::wall_ns().saturating_sub(seen.touched) < dials.lease_ns,
    };
    Ok(live.then(|| Holder { address, machine: r.who.host, record: path.into() }))
}

/// Each server start whose record is in `log`, a root's `#log/`, and looks
/// live now ([`live_now`]), with its word, rising.
///
/// # Errors
/// The disk's error.
pub fn live_starts(disk: &dyn Disk, me: &Me, dials: Dials, log: &Path) -> io::Result<Vec<(u64, Holder)>> {
    let (mut live, mut names) = (Vec::new(), disk.list(log)?);
    names.sort_unstable();
    for name in names {
        if let Some(word) = word_of(&name).filter(|w| word_name(*w) == name) {
            live.extend(live_now(disk, me, dials, &log.join(&name))?.map(|h| (word, h)));
        }
    }
    Ok(live)
}

/// What a lost record calls: the product stops the process.
pub type OnLost = Box<dyn FnOnce(Refused) + Send>;

/// The product's answer to a lost record: the sentence on the error
/// stream, and exit with `dir-held`'s code (SHELL 2.4).
#[must_use]
pub fn stop_process() -> OnLost {
    Box::new(|r: Refused| r.stop())
}

/// A lease's touch, for a loop with no lease thread of its own
/// ([`Lease::toucher`]).
#[derive(Clone, Debug)]
pub struct Toucher {
    inner: Arc<Inner>,
}

impl Toucher {
    /// One touch.
    ///
    /// # Errors
    /// `dir-held` when the record no longer holds this start's line.
    pub fn touch(&self) -> Result<(), Refused> {
        self.inner.touch()
    }

    /// How often the lease thread would touch, in nanoseconds.
    #[must_use]
    pub fn period_ns(&self) -> u64 {
        self.inner.dials.touch_ns
    }
}

/// The part of a lease its thread shares: the record's path, its line and
/// the handle of the file written there.
#[derive(Debug)]
struct Inner {
    disk: Arc<dyn Disk>,
    path: PathBuf,
    line: String,
    handle: Handle,
    dials: Dials,
    stop: AtomicBool,
    /// The tables this start holds, once it has them: looked at by each
    /// touch.
    tables: OnceLock<Weak<Tables>>,
}

impl Inner {
    /// One touch: of its own record, through its handle, after a look that
    /// finds the record still its own (`.8`). A foreign record, or none, is
    /// a lost lease.
    fn touch(&self) -> Result<(), Refused> {
        rule!("dir-lease.8", self.touch_own(), off = self.touch_by_name())?;
        rule!("dir-lease.8/rest", {
            // The touch first: a slow look never makes this start look hung.
            if let Some(t) = self.tables.get().and_then(Weak::upgrade) {
                t.look();
                t.heed();
            }
        });
        Ok(())
    }

    fn touch_own(&self) -> Result<(), Refused> {
        match self.disk.read_small(&self.path) {
            Ok(b) if b == self.line.as_bytes() => {
                // A touch that fails is tried again next time; the look decides.
                let _ = self.disk.set_modified_ns(&self.handle, clock::wall_ns());
                Ok(())
            }
            Ok(_) => Err(self.lost()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(self.lost()),
            Err(_) => Ok(()),
        }
    }

    /// `.8`'s off form: the record touched by its name, whatever it holds.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn touch_by_name(&self) -> Result<(), Refused> {
        if let Ok(h) = self.disk.open_write(&self.path) {
            let _ = self.disk.set_modified_ns(&h, clock::wall_ns());
        }
        Ok(())
    }

    fn lost(&self) -> Refused {
        let path = self.path.display();
        Refused::dir_held(format!("the record {path} no longer holds this server start's line"))
    }
}

/// A look at the record: the file this start wrote at `#log/<word>`, by
/// its device and inode, read from the name by one `stat` call.
#[derive(Clone, Debug)]
pub struct Look {
    disk: Arc<dyn Disk>,
    path: PathBuf,
    id: FileId,
}

impl Look {
    /// Whether the record's name still names this start's file. One that
    /// names another file or none, and a look that fails, say no: a mark is
    /// posted only when this start surely still had its record.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.disk.file_id_of(&self.path).is_ok_and(|id| id == self.id)
    }

    /// Whether the record is gone or another's. A look that fails says no:
    /// a disk that is gone took nothing.
    #[must_use]
    pub fn lost(&self) -> bool {
        match self.disk.file_id_of(&self.path) {
            Ok(id) => id != self.id,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        }
    }
}

/// A start's record with its lease thread, which touches it (`.7`).
#[derive(Debug)]
pub struct Lease {
    inner: Arc<Inner>,
    record: Record,
    thread: Option<JoinHandle<()>>,
}

impl Lease {
    /// Starts the lease thread on the record just written at `path`, whose
    /// file is `handle` and whose line is `line`. A lost record calls
    /// `on_lost` once, and the thread ends.
    ///
    /// # Errors
    /// The system's error when the thread cannot start; `InvalidInput` for
    /// dials that do not hold together (`Dials::check`).
    pub fn start(
        disk: Arc<dyn Disk>,
        (path, record, handle): (PathBuf, Record, Handle),
        address: &str,
        dials: Dials,
        on_lost: OnLost,
    ) -> io::Result<Lease> {
        dials.check()?;
        let line = record.start_line(address);
        let inner =
            Arc::new(Inner { disk, path, line, handle, dials, stop: AtomicBool::default(), tables: OnceLock::new() });
        let mut lease = Lease { inner, record, thread: None };
        rule!("dir-lease.7", {
            let i = Arc::clone(&lease.inner);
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
            });
            lease.thread = Some(spawned?);
        });
        Ok(lease)
    }

    /// The record this start holds.
    #[must_use]
    pub const fn record(&self) -> &Record {
        &self.record
    }

    /// Looks at each table of `tables` this start holds after each touch
    /// from here (`dir-lease.8`): a beaten holder at rest learns it so.
    pub fn looks_at(&self, tables: &Arc<Tables>) {
        let _ = self.inner.tables.set(Arc::downgrade(tables));
    }

    /// The record's line.
    #[must_use]
    pub fn record_line(&self) -> &str {
        &self.inner.line
    }

    /// A look at the record for another thread: whether its name still
    /// names the file this start wrote (SHELL 2.5: the journal thread looks
    /// after each flush, before its mark).
    ///
    /// # Errors
    /// The disk's error, when the file's id cannot be read.
    pub fn look(&self) -> io::Result<Look> {
        let i = &self.inner;
        let id = i.disk.file_id(&i.handle)?;
        Ok(Look { disk: Arc::clone(&i.disk), path: i.path.clone(), id })
    }

    /// Whether a lease thread touches the record (`dir-lease.7`): with the
    /// rule off none does, and the kernel thread's loop touches it, the
    /// plain mistake the rule forbids (SHELL 2.2).
    #[must_use]
    pub const fn has_thread(&self) -> bool {
        self.thread.is_some()
    }

    /// A handle that touches the record as the lease thread does, for a
    /// loop with no lease thread of its own.
    #[must_use]
    pub fn toucher(&self) -> Toucher {
        Toucher { inner: Arc::clone(&self.inner) }
    }

    /// One touch, as the lease thread makes it.
    ///
    /// # Errors
    /// `dir-held` when the record no longer holds this start's line.
    pub fn touch(&self) -> Result<(), Refused> {
        self.inner.touch()
    }

    fn stop_thread(&mut self) {
        self.inner.stop.store(true, Ordering::Release);
        crate::port::finish(self.thread.take());
    }

    /// Stops the lease thread, then deletes the record if its name still
    /// names this start's file, and flushes `#log/` (DISK 2.6: last, after
    /// every let-go line). True if it was deleted.
    ///
    /// # Errors
    /// The disk's error.
    pub fn release(mut self) -> io::Result<bool> {
        self.stop_thread();
        let look = self.look()?;
        if !look.holds() {
            return Ok(false);
        }
        let i = &self.inner;
        found(i.disk.remove_file(&i.path))?;
        i.disk.sync_dir(i.path.parent().unwrap_or(&i.path))?;
        Ok(true)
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
        let r = Record { who, epoch: 0, made: 1_700_000_000_000_000_000 };
        let line = r.start_line("127.0.0.1:4000");
        assert_eq!(
            line,
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=pid:[4026531836] host=- epoch=0 made=1700000000000000000 \
             address=127.0.0.1:4000\n"
        );
        assert_eq!(Record::read_start(line.as_bytes()), Some((r, "127.0.0.1:4000".into())));
        for bent in [
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=0 made=1 address=a:1",
            "fero-lock 2 pid=7 start=99 boot=b-1 ns=n host=- epoch=0 made=1 address=a:1\n",
            "fero-lock 1 start=99 pid=7 boot=b-1 ns=n host=- epoch=0 made=1 address=a:1\n",
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=0 made=1 address=a:1 more=2\n",
            "fero-lock 1 pid=x start=99 boot=b-1 ns=n host=- epoch=0 made=1 address=a:1\n",
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=0 made=1 address=\n",
            "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=0 made=1\n",
            "",
        ] {
            assert_eq!(Record::read_start(bent.as_bytes()), None, "{bent:?}");
        }
    }

    #[test]
    fn the_shell_s_dials_hold_together_and_bent_ones_do_not() {
        assert!(Dials::SHELL.check().is_ok());
        let ok = Dials { lease_ns: 30, touch_ns: 10, poll_ns: 10, settle_ns: 0, turn_ns: 0 };
        assert!(ok.check().is_ok());
        for bent in [
            Dials { lease_ns: 29, ..ok },
            Dials { poll_ns: 11, ..ok },
            Dials { poll_ns: 0, ..ok },
            Dials { touch_ns: 0, poll_ns: 0, ..ok },
            Dials { lease_ns: 0, touch_ns: 0, poll_ns: 0, ..ok },
            Dials { lease_ns: u64::MAX, touch_ns: u64::MAX / 2, poll_ns: 1, ..ok },
        ] {
            let e = bent.check().err();
            assert_eq!(e.map(|e| e.kind()), Some(io::ErrorKind::InvalidInput), "{bent:?}");
        }
    }

    #[test]
    fn this_process_reads_itself() {
        let me = Me::read(&crate::disk::RealDisk).unwrap();
        assert_eq!(me.pid, std::process::id());
        assert!(me.ns.starts_with("pid:["));
        assert!(!me.boot.is_empty());
    }
}
