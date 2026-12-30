//! The dir's lock and its lease: `dir-lease.1` and `.3` to `.13`
//! (spec/SHELL.md 2.4). The lock keeps one server on a root until a
//! group's hold does (spec/DISK.md 2.3), and its epoch orders the server
//! starts' files in `data/#log/` for boot.
//!
//! **The record.** One line of text, written whole to a side file and
//! hard-linked onto `lock` (`.1`):
//! `fero-lock 1 pid=.. start=.. boot=.. ns=.. host=.. epoch=.. made=..`.
//! A server start's own record, `data/#log/<word>` (DISK 2.2), is the same
//! line with ` address=..` before its end; the lease thread touches it
//! with the lock.
//! The takeover marker is the same line under `fero-takeover 1`, put in
//! place onto `takeover` the same way (`.9`). The touch time is the file's
//! modified time: the holder sets it through the handle of the file it
//! linked, so a touch never writes the line and never reaches a record that
//! is not its own (`.8`).
//!
//! **Judging a holder.** From another machine: never taken (`.3`). In this
//! boot and this pid namespace: live while its pid lives with its start
//! time, else stale at once (`.4`). Else, by its lease alone (`.5`): its
//! touch time is watched before it is called stale, for the rest of its
//! lease and at least two touches and a poll (`.6`).
//!
//! **A takeover** runs under the marker (`.9`), looks at `lock` again under
//! it (`.10`), moves a stale marker by a rename and a look (`.11`), and
//! takes a new, higher epoch (`.13`). The lease thread touches the lock
//! (`.7`, `.8`); a release removes only its own record (`.12`).
//!
//! **The marker is held** (SHELL 2.4). Linux has no call that removes a
//! name only while it names one file, so an heir takes a hold (`flock`) on
//! its marker's file before it links it, and keeps it until the marker is
//! gone. A stale marker is moved only by a process that has the hold on the
//! very file it judged, while the name still names it: no other process can
//! move a held file, so the look and the move are one act. Only a holder of
//! the marker removes `lock`: an heir after its second look, and a release,
//! which claims the marker as an heir does. A starter only links onto an
//! empty name. So at most one process holds the marker, and `lock` changes
//! under it only by an empty name being filled.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nix::errno::Errno;
use rule::rule;

use crate::clock;
use crate::disk::{found, Disk, FileId, Handle};
use crate::Refused;

/// The lease's dials (SHELL 2.4; guesses, set with SHELL 7.2's dials from
/// H11's runs).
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

    /// Whether the dials hold together (SHELL 2.4): a lease of at least 3
    /// touches, so a holder that misses two touches in a row is still live
    /// and the watch's least, two touches and a poll, fits inside a lease;
    /// a poll no longer than a touch; none of them 0.
    ///
    /// # Errors
    /// `InvalidInput` for dials that do not.
    pub fn check(&self) -> io::Result<()> {
        let Dials { lease_ns, touch_ns, poll_ns } = *self;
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

    /// A server start's record (spec/DISK.md 3): the lock's line with the
    /// start's address.
    #[must_use]
    pub fn start_line(&self, address: &str) -> String {
        let line = self.line(Kind::Lock);
        format!("{} address={address}\n", line.trim_end())
    }

    /// Reads a server start's record strictly: the record and its address.
    #[must_use]
    pub fn read_start(bytes: &[u8]) -> Option<(Record, String)> {
        let text = core::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let (lock, address) = text.rsplit_once(" address=")?;
        let r = Record::parse(Kind::Lock, format!("{lock}\n").as_bytes())?;
        (!address.is_empty() && !address.contains(char::is_whitespace)).then(|| (r, address.to_string()))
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

/// How many times a take starts again before it refuses, and how many
/// times a release tries for the marker before it leaves the lock.
const ROUNDS: u32 = 8;

/// What a look at a name found: its file, open to read, its line and its
/// touch time.
#[derive(Debug)]
struct Seen {
    handle: Handle,
    line: Vec<u8>,
    touched: u64,
}

/// What a move of a stale marker did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    /// Moved by this process.
    Done,
    /// The name no longer names the file judged: start again.
    Gone,
    /// Another process holds the file: its owner, or another mover.
    Busy,
}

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

/// The epoch a side name in the dir carries, if any.
fn epoch_in(name: &str) -> Option<u64> {
    let side = name.strip_prefix("lock.").or_else(|| name.strip_prefix("takeover."))?;
    side.split('.').next()?.parse().ok()
}

/// The epochs the server starts' records in `data/#log/` name.
fn started(disk: &dyn Disk, dir: &Path) -> io::Result<Vec<u64>> {
    let log = dir.join(crate::root::DATA).join(crate::root::LOG);
    let names = found(disk.list(&log))?.unwrap_or_default();
    Ok(crate::root::starts(disk, &log, &names)?.into_iter().map(|(_, r)| r.epoch).collect())
}

impl Taker<'_> {
    fn path(&self, kind: Kind) -> PathBuf {
        self.dir.join(kind.name())
    }

    fn side(&self, kind: Kind, epoch: u64) -> PathBuf {
        self.dir.join(format!("{}.{epoch}.{}.{}", kind.name(), self.me.pid, next_n()))
    }

    /// The file a name holds, open, with its line and its touch time, or
    /// `None` with no file.
    fn look(&self, path: &Path) -> io::Result<Option<Seen>> {
        let Some(handle) = found(self.disk.open_read(path))? else { return Ok(None) };
        let line = self.disk.read_all(&handle)?;
        let touched = self.disk.modified_ns(&handle)?;
        Ok(Some(Seen { handle, line, touched }))
    }

    /// The epoch to take (`.13`): one more than any the dir names, its
    /// server starts' records among them.
    fn next_epoch(&self) -> io::Result<u64> {
        let mut most = started(self.disk, self.dir)?.into_iter().max().unwrap_or(0);
        for name in self.disk.list(self.dir)? {
            most = most.max(epoch_in(&name).unwrap_or(0));
        }
        for kind in [Kind::Lock, Kind::Marker] {
            if let Some(seen) = self.look(&self.path(kind))? {
                most = most.max(Record::parse(kind, &seen.line).map_or(0, |r| r.epoch));
            }
        }
        Ok(rule!("dir-lease.13", most + 1, off = most.max(1)))
    }

    /// Puts `line` in place at `kind`'s name, in one atomic step: written
    /// whole to a side file, flushed, hard-linked onto the name, the side
    /// name removed (`.1`). A marker's file is held from before its link,
    /// so it is never in place unheld. Gives the file's handle, which keeps
    /// a marker's hold; `AlreadyExists` when the name is taken. After
    /// another error a marker is gone again, and `lock` may name the record
    /// (`let_go`).
    fn put(&self, kind: Kind, epoch: u64, line: &str) -> io::Result<Handle> {
        rule!("dir-lease.1", self.put_by_link(kind, epoch, line), off = self.put_in_place(kind, line))
    }

    /// Takes the hold on a file this process just made, if it is a marker.
    fn hold_new(&self, kind: Kind, h: &Handle) -> io::Result<()> {
        if kind == Kind::Marker && !self.disk.hold(h)? {
            return Err(io::Error::other(format!("{} is held by another process", h.path().display())));
        }
        Ok(())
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
        let linked = self.link_whole(kind, &side, &h, line);
        let unnamed = self.disk.remove_file(&side);
        linked?;
        if let Err(e) = unnamed.and_then(|()| self.disk.sync_dir(self.dir)) {
            if kind == Kind::Marker {
                let _ = self.drop_marker(Some(&h), epoch);
            }
            return Err(e);
        }
        Ok(h)
    }

    /// Writes `line` whole to the side file `h` and links it onto `kind`'s
    /// name.
    fn link_whole(&self, kind: Kind, side: &Path, h: &Handle, line: &str) -> io::Result<()> {
        self.hold_new(kind, h)?;
        self.disk.write_all_at(h, 0, line.as_bytes())?;
        self.disk.sync_data(h)?;
        self.disk.hard_link(side, &self.path(kind))
    }

    /// `.1`'s off form: the record written in place under its own name.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn put_in_place(&self, kind: Kind, line: &str) -> io::Result<Handle> {
        let h = self.disk.create_new(&self.path(kind))?;
        self.hold_new(kind, &h)?;
        self.disk.write_all_at(&h, 0, line.as_bytes())?;
        self.disk.sync_data(&h)?;
        Ok(h)
    }

    /// Removes `kind`'s name if it names the file `id`: a look, then a
    /// rename to a side name of this process and a look at what came
    /// (`.11`, `.12`), the dir flushed after. Only under a proof that no
    /// other process moves the name meanwhile: the hold on the file, for a
    /// marker; the marker, for `lock`. False, with nothing moved, when the
    /// name is gone or names another file.
    fn remove_named(&self, kind: Kind, epoch: u64, id: FileId) -> io::Result<bool> {
        let name = self.path(kind);
        if found(self.disk.file_id_of(&name))? != Some(id) {
            return Ok(false);
        }
        let side = self.side(kind, epoch);
        self.disk.rename(&name, &side)?;
        if self.disk.file_id_of(&side)? != id {
            // Never while the proof holds: a hand at work in the dir. What
            // came goes back, and the process says so.
            let back = self.disk.hard_link(&side, &name);
            self.disk.remove_file(&side)?;
            back?;
            let why = format!("{} changed between a look and a rename under this process's hold", name.display());
            return Err(io::Error::other(why));
        }
        self.disk.remove_file(&side)?;
        self.disk.sync_dir(self.dir)?;
        Ok(true)
    }

    /// Moves a marker judged stale, whose file `seen` holds open (`.11`):
    /// only with the hold on that very file, and only while the name still
    /// names it. The hold goes when `seen` is dropped.
    fn move_stale(&self, seen: &Handle, epoch: u64) -> io::Result<Move> {
        if !self.disk.hold(seen)? {
            return Ok(Move::Busy);
        }
        let id = self.disk.file_id(seen)?;
        Ok(if self.remove_named(Kind::Marker, epoch, id)? { Move::Done } else { Move::Gone })
    }

    /// `.11`'s off form: a stale marker unlinked by its name, with no hold
    /// and no look.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn unlink_stale(&self) -> io::Result<Move> {
        self.unlink(Kind::Marker)?;
        Ok(Move::Done)
    }

    /// Removes a name with no look, the dir flushed after.
    fn unlink(&self, kind: Kind) -> io::Result<bool> {
        if found(self.disk.remove_file(&self.path(kind)))?.is_none() {
            return Ok(false);
        }
        self.disk.sync_dir(self.dir)?;
        Ok(true)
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

    /// Judges the record `kind`'s name holds, touched at `touched`. A lock
    /// whose holder is judged by its lease is watched before it is called
    /// stale (`.6`). A dead pid of this boot and namespace is stale at once
    /// (`.4`), and so is a marker, since nothing touches a marker.
    fn judge(&self, kind: Kind, path: &Path, r: &Record, line: &[u8], touched: u64) -> io::Result<Verdict> {
        let pid = r.who.pid;
        let dir = self.dir.display();
        let now = clock::wall_ns();
        let age = now.saturating_sub(touched);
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
            // A touch ahead of a clock that stepped back would look fresh
            // until the clock passes it. The hold guards a live heir's.
            Way::Lease => kind == Kind::Marker && touched <= now && age < self.dials.lease_ns,
        };
        if live {
            let why = match way {
                Way::Pid => format!("{what} on this machine, which is running"),
                _ => format!("{what} in another pid namespace or an earlier boot, touched within its lease"),
            };
            return Ok(Verdict::Live(Refused::dir_held(why)));
        }
        if kind == Kind::Marker || rule!("dir-lease.4", way == Way::Pid, off = false) {
            return Ok(Verdict::Stale);
        }
        // The rest of its lease; a holder judged by its lease never less
        // than two touches and a poll, so one whose touches look a lease old
        // after a forward step of the wall clock still shows its next touch.
        let rest = self.dials.lease_ns.saturating_sub(age);
        let rest = match way {
            Way::Lease => rest.max(self.dials.touch_ns.saturating_mul(2).saturating_add(self.dials.poll_ns)),
            _ => rest,
        };
        let watched = rule!("dir-lease.6", self.watch(path, line, touched, rest)?, off = Watched::Quiet);
        Ok(match watched {
            Watched::Quiet => Verdict::Stale,
            Watched::Touched => Verdict::Live(Refused::dir_held(format!("{what}, which touched its lock just now"))),
            Watched::Changed => Verdict::Changed,
        })
    }

    /// Claims the takeover marker (`.9`): gives its file's handle, which
    /// keeps its hold. `Ok(None)` when the claim must start again; a live
    /// marker, or one another process holds, is refused.
    fn claim_marker(&self, epoch: u64) -> Result<Option<Handle>, Error> {
        let line = Record { who: self.me.clone(), epoch, made: clock::wall_ns() }.line(Kind::Marker);
        match self.put(Kind::Marker, epoch, &line) {
            Ok(h) => return Ok(Some(h)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let Some(seen) = self.look(&self.path(Kind::Marker))? else { return Ok(None) };
        let Some(r) = Record::parse(Kind::Marker, &seen.line) else {
            let why = format!("the dir {} has a takeover marker this process cannot read", self.dir.display());
            return Err(Refused::dir_held(why).into());
        };
        match self.judge(Kind::Marker, &self.path(Kind::Marker), &r, &seen.line, seen.touched)? {
            Verdict::Live(refused) => Err(refused.into()),
            Verdict::Changed => Ok(None),
            Verdict::Stale => {
                // Moved under its hold, by a rename and a look (`.11`).
                let moved = rule!("dir-lease.11", self.move_stale(&seen.handle, epoch)?, off = self.unlink_stale()?);
                if moved == Move::Busy {
                    let dir = self.dir.display();
                    let why = format!("the dir {dir} is being taken over: another process holds its takeover marker");
                    return Err(Refused::dir_held(why).into());
                }
                Ok(None)
            }
        }
    }

    /// Drops this process's own marker while its hold is still this
    /// process's: by a look, a rename and a look. The hold goes with the
    /// handle. An error is tried again once, since a marker left by a
    /// process that lives on refuses every start.
    fn drop_marker(&self, own: Option<&Handle>, epoch: u64) -> io::Result<()> {
        if let Some(h) = own {
            let gone = || self.remove_named(Kind::Marker, epoch, self.disk.file_id(h)?);
            gone().or_else(|_| gone())?;
        }
        Ok(())
    }

    /// Takes over a lock judged stale, seen as `judged`. `Ok(None)` when
    /// the take must start again.
    fn takeover(&self, epoch: u64, judged: &Seen, line: &str) -> Result<Option<Handle>, Error> {
        let marker = rule!("dir-lease.9", Some(self.claim_marker(epoch)?), off = None);
        let own = match marker {
            Some(None) => return Ok(None),
            Some(Some(own)) => Some(own),
            None => None,
        };
        // Whatever fails under the marker, the marker is dropped.
        let put = self.replace(epoch, judged, line);
        self.drop_marker(own.as_ref(), epoch)?;
        Ok(put?)
    }

    /// Under the marker: puts this process's record in the place of the one
    /// judged, if that one is still there and was not touched since, as a
    /// live holder's would be (`.10`).
    fn replace(&self, epoch: u64, judged: &Seen, line: &str) -> io::Result<Option<Handle>> {
        let untouched = |s: Seen| s.line == judged.line && s.touched == judged.touched;
        if !rule!("dir-lease.10", self.look(&self.path(Kind::Lock))?.is_some_and(untouched), off = true) {
            return Ok(None);
        }
        // Under the marker only a holder of the marker removes `lock`, and a
        // starter only fills an empty name: this removes the record judged.
        self.unlink(Kind::Lock)?;
        self.put_lock(epoch, line)
    }

    /// Links this process's record onto `lock`; `None` when the name is
    /// taken.
    fn put_lock(&self, epoch: u64, line: &str) -> io::Result<Option<Handle>> {
        match self.put(Kind::Lock, epoch, line) {
            Ok(h) => Ok(Some(h)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn take(&self) -> Result<Held, Error> {
        for _ in 0..ROUNDS {
            let epoch = self.next_epoch()?;
            let record = Record { who: self.me.clone(), epoch, made: clock::wall_ns() };
            let line = record.line(Kind::Lock);
            let taken = self.link_or_take_over(epoch, &line).and_then(|h| match h {
                // `.13`: the epoch was named before the lock was held, and
                // a whole life may have come and gone between.
                Some(h) if !self.behind(epoch)? => Ok(Some(h)),
                Some(_) => self.let_go(epoch, &line).map(|()| None).map_err(Error::from),
                None => Ok(None),
            });
            match taken {
                Ok(Some(handle)) => {
                    return Ok(Held { record, line, handle, start: OnceLock::new(), lock: self.path(Kind::Lock) })
                }
                Ok(None) => {}
                Err(e) => {
                    // The step's own error is the one the open gives.
                    let _ = self.let_go(epoch, &line);
                    return Err(e);
                }
            }
        }
        let why = format!("the dir {}'s lock kept changing while this process tried to take it", self.dir.display());
        Err(Refused::dir_held(why).into())
    }

    /// One try for the lock: a link onto an empty name, or a takeover of a
    /// record judged stale. `Ok(None)` when the take must start again.
    fn link_or_take_over(&self, epoch: u64, line: &str) -> Result<Option<Handle>, Error> {
        if let Some(h) = self.put_lock(epoch, line)? {
            return Ok(Some(h));
        }
        let Some(seen) = self.look(&self.path(Kind::Lock))? else { return Ok(None) };
        let Some(r) = Record::parse(Kind::Lock, &seen.line) else {
            let shown = String::from_utf8_lossy(&seen.line);
            let why = format!("the dir {} has a lock this process cannot read: {:?}", self.dir.display(), shown);
            return Err(Refused::dir_held(why).into());
        };
        // `.13`: a life came since the epoch was named. The next round names
        // a higher one.
        if r.epoch >= epoch {
            return Ok(None);
        }
        match self.judge(Kind::Lock, &self.path(Kind::Lock), &r, &seen.line, seen.touched)? {
            Verdict::Live(refused) => Err(refused.into()),
            Verdict::Changed => Ok(None),
            Verdict::Stale => self.takeover(epoch, &seen, line),
        }
    }

    /// Whether a server start's record names `epoch` or a later one. Asked
    /// with the lock held, when no other start writes one.
    fn behind(&self, epoch: u64) -> io::Result<bool> {
        Ok(started(self.disk, self.dir)?.into_iter().any(|k| k >= epoch))
    }

    /// Lets go of `lock` if it holds this take's own record, `line`: a
    /// take that fails after its link must not leave the dir held by a
    /// process that lives on.
    fn let_go(&self, epoch: u64, line: &str) -> io::Result<()> {
        match self.look(&self.path(Kind::Lock))? {
            Some(s) if s.line == line.as_bytes() => self.release_own(&s.handle, epoch).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// A release (`.12`), under the marker: claims it as an heir does, then
    /// removes `lock` only if it names this process's own file, `own`. A
    /// live marker means an heir at work: wait a poll and try again, up to
    /// `ROUNDS` times, then leave `lock` as it is.
    fn release_own(&self, own: &Handle, epoch: u64) -> io::Result<bool> {
        let id = self.disk.file_id(own)?;
        for _ in 0..ROUNDS {
            if found(self.disk.file_id_of(&self.path(Kind::Lock)))? != Some(id) {
                return Ok(false);
            }
            match self.claim_marker(epoch) {
                Ok(Some(marker)) => {
                    let gone = self.remove_named(Kind::Lock, epoch, id);
                    self.drop_marker(Some(&marker), epoch)?;
                    return gone;
                }
                Ok(None) => {}
                Err(Error::Refused(_)) => thread::sleep(Duration::from_nanos(self.dials.poll_ns)),
                Err(Error::Disk(e)) => return Err(e),
            }
        }
        Ok(false)
    }
}

/// A lock this process holds: its record, its line, and the handle of the
/// file it linked onto `lock`.
#[derive(Debug)]
pub struct Held {
    record: Record,
    line: String,
    handle: Handle,
    /// The server start's record, touched with the lock (DISK 2.2).
    start: OnceLock<Handle>,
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
/// error; `InvalidInput` for dials that do not hold together
/// (`Dials::check`), before any disk call.
pub fn take(disk: &dyn Disk, dir: &Path, me: &Me, dials: Dials) -> Result<Held, Error> {
    dials.check()?;
    Taker { disk, dir, me, dials }.take()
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

/// Judges the server start whose record is `path` (DISK 2.2), as a lock's
/// holder is judged: on another machine never gone (`.3`); in this boot
/// and pid namespace by its pid (`.4`); else by its touch, watched for the
/// rest of its lease (`.5`, `.6`). A start with no record that reads is
/// gone. A judgment never makes a take safe; it says only when to take.
///
/// # Errors
/// The disk's error.
pub fn judge_start(disk: &dyn Disk, me: &Me, dials: Dials, path: &Path) -> io::Result<Judged> {
    let t = Taker { disk, dir: path.parent().unwrap_or(path), me, dials };
    let Some(seen) = t.look(path)? else { return Ok(Judged::Gone) };
    let Some((r, address)) = Record::read_start(&seen.line) else { return Ok(Judged::Gone) };
    Ok(match t.judge(Kind::Lock, path, &r, &seen.line, seen.touched)? {
        Verdict::Live(_) => Judged::Live(address),
        Verdict::Stale => Judged::Gone,
        Verdict::Changed => Judged::Changed,
    })
}

/// What a lost lease calls: the product stops the process.
pub type OnLost = Box<dyn FnOnce(Refused) + Send>;

/// The product's answer to a lost lease: the sentence on the error stream,
/// and exit with `dir-held`'s code (SHELL 2.4).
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
    /// `dir-held` when the lock no longer holds this process's record.
    pub fn touch(&self) -> Result<(), Refused> {
        self.inner.touch()
    }

    /// How often the lease thread would touch, in nanoseconds.
    #[must_use]
    pub fn period_ns(&self) -> u64 {
        self.inner.dials.touch_ns
    }
}

/// The part of a lease its thread shares.
#[derive(Debug)]
struct Inner {
    disk: Arc<dyn Disk>,
    held: Held,
    dir: PathBuf,
    dials: Dials,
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
                let now = clock::wall_ns();
                let _ = self.disk.set_modified_ns(&self.held.handle, now);
                if let Some(h) = self.held.start.get() {
                    let _ = self.disk.set_modified_ns(h, now);
                }
                Ok(())
            }
            Ok(_) => Err(self.lost()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(self.lost()),
            Err(_) => Ok(()),
        }
    }

    /// `.8`'s off form: the lock touched by its name, whatever it holds.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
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

/// A look at the lock: the file this process linked onto `lock`, by its
/// device and inode, read from the name by one `stat` call.
#[derive(Clone, Debug)]
pub struct Look {
    disk: Arc<dyn Disk>,
    lock: PathBuf,
    id: FileId,
}

impl Look {
    /// Whether `lock` still names this process's file. A lock that names
    /// another file or none, and a look that fails, say no: a mark is
    /// posted only when this life surely still held the dir.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.disk.file_id_of(&self.lock).is_ok_and(|id| id == self.id)
    }

    /// Whether another process took the dir: `lock` names another file or
    /// none. A look that fails says no: a disk that is gone took nothing.
    #[must_use]
    pub fn lost(&self) -> bool {
        match self.disk.file_id_of(&self.lock) {
            Ok(id) => id != self.id,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        }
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
    /// `on_lost` once, and the thread ends. A thread that cannot start lets
    /// the lock go, as an open that fails after the lock does: the process
    /// lives on, and its lock would refuse every later start.
    ///
    /// # Errors
    /// The system's error when the thread cannot start; `InvalidInput` for
    /// dials that do not hold together (`Dials::check`).
    pub fn start(disk: Arc<dyn Disk>, dir: &Path, held: Held, dials: Dials, on_lost: OnLost) -> io::Result<Lease> {
        Lease::start_with(disk, dir, held, dials, on_lost, |run| {
            thread::Builder::new().name("fero-lease".into()).spawn(run)
        })
    }

    /// As `start`, with the thread made by `spawn`.
    fn start_with(
        disk: Arc<dyn Disk>,
        dir: &Path,
        held: Held,
        dials: Dials,
        on_lost: OnLost,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>>,
    ) -> io::Result<Lease> {
        let inner = Arc::new(Inner { disk, held, dir: dir.to_path_buf(), dials, stop: AtomicBool::new(false) });
        let mut lease = Lease { inner, thread: None };
        if let Err(e) = dials.check() {
            let _ = lease.release();
            return Err(e);
        }
        rule!("dir-lease.7", {
            let i = Arc::clone(&lease.inner);
            let period = Duration::from_nanos(dials.touch_ns);
            let spawned = spawn(Box::new(move || loop {
                thread::park_timeout(period);
                if i.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Err(r) = i.touch() {
                    on_lost(r);
                    return;
                }
            }));
            match spawned {
                Ok(t) => lease.thread = Some(t),
                Err(e) => {
                    // The release's own error is lost here: the thread's
                    // is the one the open gives.
                    let _ = lease.release();
                    return Err(e);
                }
            }
        });
        Ok(lease)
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

    /// From now on each touch of the lock touches the server start's
    /// record `h` too (DISK 2.2), once a lease.
    pub fn touch_also(&self, h: Handle) {
        let _ = self.inner.held.start.set(h);
    }

    /// A look at the lock for another thread: whether `lock` still names
    /// the file this process linked there (SHELL 2.5: the journal thread
    /// looks after each flush, before its mark).
    ///
    /// # Errors
    /// The disk's error, when the held file's id cannot be read.
    pub fn look(&self) -> io::Result<Look> {
        let i = &self.inner;
        let id = i.disk.file_id(&i.held.handle)?;
        Ok(Look { disk: Arc::clone(&i.disk), lock: i.held.lock.clone(), id })
    }

    /// Whether a lease thread touches the lock (`dir-lease.7`): with the
    /// rule off none does, and the kernel thread's loop touches it, the
    /// plain mistake the rule forbids (SHELL 2.2).
    #[must_use]
    pub const fn has_thread(&self) -> bool {
        self.thread.is_some()
    }

    /// A handle that touches the lock as the lease thread does, for a loop
    /// with no lease thread of its own, and the touch period.
    #[must_use]
    pub fn toucher(&self) -> Toucher {
        Toucher { inner: Arc::clone(&self.inner) }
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
        crate::port::finish(self.thread.take());
    }

    /// Stops the lease thread, then removes the lock if its record is still
    /// this process's own (`.12`): under the takeover marker, by a look, a
    /// rename and a look, never by name alone. True if it was removed; a
    /// lock that another process's takeover is at work on is left.
    ///
    /// # Errors
    /// The disk's error.
    pub fn release(mut self) -> io::Result<bool> {
        self.stop_thread();
        let i = &self.inner;
        let t = Taker { disk: &*i.disk, dir: &i.dir, me: &i.held.record.who, dials: i.dials };
        let epoch = i.held.record.epoch;
        rule!("dir-lease.12", t.release_own(&i.held.handle, epoch), off = t.unlink(Kind::Lock))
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
    fn a_start_s_record_is_the_lock_s_line_with_its_address() {
        let who = Me { pid: 7, start: 99, boot: "b-1".into(), ns: "n".into(), host: "-".into() };
        let r = Record { who, epoch: 3, made: 1 };
        let line = r.start_line("127.0.0.1:4000");
        assert_eq!(line, "fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=3 made=1 address=127.0.0.1:4000\n");
        assert_eq!(Record::read_start(line.as_bytes()), Some((r.clone(), "127.0.0.1:4000".into())));
        assert_eq!(Record::read_start(r.line(Kind::Lock).as_bytes()), None);
        assert_eq!(
            Record::read_start(b"fero-lock 1 pid=7 start=99 boot=b-1 ns=n host=- epoch=3 made=1 address=\n"),
            None
        );
    }

    #[test]
    fn names_give_their_epochs() {
        assert_eq!(epoch_in("lock.5.4101.0"), Some(5));
        assert_eq!(epoch_in("takeover.6.4101.2"), Some(6));
        assert_eq!(epoch_in("lock"), None);
        assert_eq!(epoch_in("takeover"), None);
        assert_eq!(epoch_in("else"), None);
    }

    #[test]
    fn a_lease_thread_that_cannot_start_lets_the_lock_go() {
        let d = crate::disk::RealDisk;
        let dir = std::env::temp_dir().join(format!("io-lease-spawn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let me = Me::read(&d).unwrap();
        let held = take(&d, &dir, &me, Dials::SHELL).unwrap();
        assert!(dir.join("lock").exists());
        let no_thread = |_| Err(io::Error::other("no thread"));
        let r = Lease::start_with(Arc::new(d), &dir, held, Dials::SHELL, Box::new(|_| {}), no_thread);
        assert_eq!(r.err().map(|e| e.to_string()), Some("no thread".to_string()));
        assert!(!dir.join("lock").exists(), "the lock stays, held by a process that lives");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_shell_s_dials_hold_together_and_bent_ones_do_not() {
        assert!(Dials::SHELL.check().is_ok());
        let ok = Dials { lease_ns: 30, touch_ns: 10, poll_ns: 10 };
        assert!(ok.check().is_ok());
        for bent in [
            Dials { lease_ns: 29, ..ok },
            Dials { poll_ns: 11, ..ok },
            Dials { poll_ns: 0, ..ok },
            Dials { touch_ns: 0, poll_ns: 0, ..ok },
            Dials { lease_ns: 0, touch_ns: 0, poll_ns: 0 },
            Dials { lease_ns: u64::MAX, touch_ns: u64::MAX / 2, poll_ns: 1 },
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
