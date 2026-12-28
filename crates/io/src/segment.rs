//! The segment maker (spec/SHELL.md 2.3): `journal.11`, `.13`, `.14` and
//! `.18`.
//!
//! A thread of its own keeps one spare segment and the reserve. It makes
//! `spare-<E>-<n>` through this life's epoch check (`dir-lease.14`), writes
//! SHAPES 6.2's header, reserves the whole segment by `fallocate` (`.18`),
//! flushes the file with its size, then the folder (`.11`). Asked to name
//! it N, it writes the segment head's fields 2 and 3 (N, and 0 for "from
//! the reserve"), flushes the file, renames it `journal-<E>-<N>`, flushes
//! the folder, hands the journal thread the open file, and makes what is
//! missing: the reserve, then the next spare. So a name `journal-*` always
//! names a file at full size with its whole head on disk.
//!
//! The reserve (`.13`; spec/HEAL.md 2.11) is made as a spare is, as
//! `reserve-<E>`, after the first spare. Asked for a segment when its
//! spare could not be made for want of space, the maker tries once more,
//! since space may have been freed; only when that fails too, or there is no
//! room to name the spare, does it name the reserve, field 3 set to 1
//! (`.14`). With neither, the ask is answered [`Made::Full`]. A make that fails for want of space removes its file
//! and waits for the next ask; one that fails for another reason ends the
//! maker, and the journal is told at once and condemns the dir (`.12`).
//! At a clean stop the maker removes the spare and the reserve it holds and
//! flushes the folder, so no unused segment is left in a folder that
//! retires (SHELL 2.5); a life that dies leaves them, and boot passes over
//! them.
//!
//! **Written spares** ([`Dials::written`]; probes/disk/README.md). The
//! maker keeps that many spares and fills each one's blocks with zeros, from
//! its head on, a quarter of a round's cap at a time, each step flushed. So
//! a journal flush into it finds blocks the file system has noted already.
//! The spares' blocks are all taken first, then filled in the order they are
//! named. A stop or an ask is heard between two steps. An ask that finds no
//! filled spare gets the next one as far as it is filled, which is a whole
//! segment all the same: a round never waits for a fill. A segment named has
//! left the maker, so no fill can reach the journal's rows. The spares
//! written before the start ([`Dials::first`]) are made the same way, once.
//!
//! The room of each spare made, its size less its head, is counted in
//! [`Room::spares`] from when its blocks are taken until the journal
//! opens it, so the journal's read of free space ([`crate::journal`])
//! does not fall when a spare is made.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use rule::rule;
use wire::file::{put_header, Header, HEADER};
use wire::journal::{self, put_segment, Segment};

use crate::dir::Files;
use crate::disk::Handle;
use crate::journal::Dials;

/// A segment's head: SHAPES 6.2's header, the first chain number and the
/// "from the reserve" byte (6.6).
pub const HEAD: u64 = HEADER as u64 + 9;

/// What the maker hands the journal thread for an ask, or with no ask
/// when a spare or the reserve failed.
#[derive(Debug)]
pub enum Made {
    /// The segment, named, its file open to write, and whether it was the
    /// reserve.
    Named(Handle, bool),
    /// The disk had no room for it.
    Full(io::Error),
    /// It could not be made or named.
    Failed(io::Error),
}

/// The disk's room as the maker sees it, for the journal's read of free
/// space.
#[derive(Debug, Default)]
pub struct Room {
    /// The room of the spares made and not yet opened, in bytes: the
    /// journal takes a spare's off as it opens it.
    pub spares: AtomicU64,
    /// Whether a make found no room where the disk's free count said there
    /// was, as a user's quota that is used up does: the count says nothing
    /// then.
    pub quota: AtomicBool,
}

/// The segment maker's thread.
#[derive(Debug)]
pub struct Maker {
    thread: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    room: Arc<Room>,
    /// False while the spares written before the start are made.
    up: Arc<AtomicBool>,
}

impl Maker {
    /// Starts the maker for this life's folder, with the journal's
    /// `dials`. It takes asks on `ask`, answers on `made`, and unparks the
    /// thread `journal` holds, once it holds one, after each answer.
    /// `stopping` is the journal's own stop: asks no longer wait for the
    /// first written spares then.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(
        files: Files,
        dials: &Dials,
        ask: Receiver<u64>,
        made: Sender<Made>,
        journal: Arc<OnceLock<Thread>>,
        stopping: Arc<AtomicBool>,
    ) -> io::Result<Maker> {
        let stop = Arc::new(AtomicBool::new(false));
        let room = Arc::new(Room::default());
        let up = Arc::new(AtomicBool::new(dials.first == 0));
        let mut making = Making {
            files,
            size: dials.segment,
            written: usize::try_from(dials.written).unwrap_or(usize::MAX),
            first: usize::try_from(dials.first).unwrap_or(usize::MAX),
            step: (dials.cap / 4).max(1),
            made: 0,
            spares: VecDeque::new(),
            reserve: None,
            dry: Dry::default(),
            up: Arc::clone(&up),
            stopping,
            room: Arc::clone(&room),
        };
        let st = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("fero-segments".into())
            .spawn(move || making.run(&ask, &made, &journal, &st))?;
        Ok(Maker { thread: Some(thread), stop, room, up })
    }

    /// Waits until the spares written before the start are made
    /// ([`Dials::first`]), or the maker found no room for more or ended.
    pub fn wait_first(&self) {
        while !self.up.load(Ordering::Acquire) && self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            thread::park_timeout(LOOK);
        }
    }

    /// The disk's room, as the maker sees it.
    #[must_use]
    pub fn room(&self) -> Arc<Room> {
        Arc::clone(&self.room)
    }

    /// The maker's thread, to unpark after an ask.
    #[must_use]
    pub fn thread(&self) -> Thread {
        self.thread.as_ref().map_or_else(thread::current, |t| t.thread().clone())
    }

    /// Stops the maker; a spare being made, or a step of its fill, ends
    /// first, then every spare is removed.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            // A maker that panicked has nothing left to stop.
            let _ = t.join();
        }
    }
}

impl Drop for Maker {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The maker's state.
struct Making {
    files: Files,
    /// A segment's size.
    size: u64,
    /// The spares kept written; 0 keeps one, its blocks reserved alone.
    written: usize,
    /// The spares written before the start, once.
    first: usize,
    /// The most a step of a fill writes, in bytes.
    step: u64,
    /// The last spare's number.
    made: u64,
    /// The spares made, in the order they are named, which is the order they
    /// are filled in.
    spares: VecDeque<Spare>,
    reserve: Option<Spare>,
    dry: Dry,
    /// False while the first written spares are made and asks wait for them.
    up: Arc<AtomicBool>,
    /// The journal's own stop.
    stopping: Arc<AtomicBool>,
    room: Arc<Room>,
}

/// What found no room, and so is not tried again before the next ask, or,
/// under a quota, before the next wait's end.
#[derive(Debug, Default)]
struct Dry {
    spare: bool,
    reserve: bool,
}

/// A segment made and not yet named: its open file, its name, and the end
/// of the bytes written in it.
struct Spare {
    handle: Handle,
    name: String,
    end: u64,
}

/// How often a start held for the first written spares looks for them.
const LOOK: Duration = Duration::from_millis(1);

/// How long the maker waits, under a quota, before it tries a make again.
const AGAIN: Duration = Duration::from_secs(1);

/// Whether `e` is the system's "no space", a user's quota among them: both
/// end once files are removed, and neither says the disk is bad.
pub(crate) fn full(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
}

/// What a make gave: none, noted in `dry`, when it found no room.
fn or_dry(made: io::Result<Spare>, dry: &mut bool) -> io::Result<Option<Spare>> {
    match made {
        Err(e) if full(&e) => {
            *dry = true;
            Ok(None)
        }
        made => made.map(Some),
    }
}

impl Making {
    fn run(&mut self, ask: &Receiver<u64>, made: &Sender<Made>, journal: &OnceLock<Thread>, stop: &AtomicBool) {
        let say = |m: Made| {
            let sent = made.send(m).is_ok();
            if let Some(t) = journal.get().filter(|_| sent) {
                t.unpark();
            }
            sent
        };
        loop {
            if stop.load(Ordering::Acquire) {
                return self.leave();
            }
            let busy = match self.work() {
                Ok(busy) => busy,
                // A failed flush is never tried again (`journal.12`), so the
                // journal is told at once, whether it asked or not.
                Err(e) => {
                    say(Made::Failed(e));
                    return self.leave();
                }
            };
            if !busy || self.stopping.load(Ordering::Acquire) {
                self.up.store(true, Ordering::Release);
            }
            if !self.up.load(Ordering::Acquire) {
                continue;
            }
            match ask.try_recv() {
                Ok(n) => {
                    let answer = self.answer(n);
                    // What found no room is tried again after each ask.
                    self.dry = Dry::default();
                    if !say(answer) {
                        return self.leave();
                    }
                }
                Err(TryRecvError::Empty) if busy => {}
                // Nothing tells when a quota has room again, so what is
                // missing is tried again until a wait finds nothing missing.
                Err(TryRecvError::Empty) if self.room.quota.load(Ordering::Acquire) => {
                    thread::park_timeout(AGAIN);
                    let dry = std::mem::take(&mut self.dry);
                    self.room.quota.store(dry.spare || dry.reserve, Ordering::Release);
                }
                Err(TryRecvError::Empty) => thread::park(),
                Err(TryRecvError::Disconnected) => return self.leave(),
            }
        }
    }

    /// Does one piece of what is missing: the reserve before the spares, but
    /// the first spare first, since the journal waits for it at boot; then a
    /// step of the next fill. False when nothing is missing, or what is
    /// found no room.
    fn work(&mut self) -> io::Result<bool> {
        let kept = rule!("journal.13", true, off = false);
        if kept && self.reserve.is_none() && !self.dry.reserve && self.made > 0 {
            self.reserve = or_dry(self.reserve(), &mut self.dry.reserve)?;
            return Ok(true);
        }
        let written = if self.up.load(Ordering::Acquire) { self.written } else { self.first };
        if self.spares.len() < written.max(1) && !self.dry.spare {
            let made = self.spare();
            self.spares.extend(or_dry(made, &mut self.dry.spare)?);
            return Ok(true);
        }
        let next = self.spares.iter().position(|s| s.end < self.size).filter(|_| written > 0);
        next.map_or(Ok(false), |k| self.fill(k).map(|()| true))
    }

    /// One step of spare `k`'s fill: zeros from the end of its written
    /// bytes to the next step's start, flushed. One that finds no room
    /// removes the spare whole.
    fn fill(&mut self, k: usize) -> io::Result<()> {
        let Some(s) = self.spares.get_mut(k) else { return Ok(()) };
        let to = ((s.end / self.step + 1) * self.step).min(self.size);
        let zeros = vec![0u8; usize::try_from(to - s.end).unwrap_or(0)];
        let d = self.files.disk();
        match d.write_all_at(&s.handle, s.end, &zeros).and_then(|()| d.sync_data(&s.handle)) {
            Ok(()) => {
                s.end = to;
                // A quota that took a whole fill has room.
                if to == self.size && !self.dry.spare && !self.dry.reserve {
                    self.room.quota.store(false, Ordering::Release);
                }
            }
            Err(e) if full(&e) => {
                self.dry.spare = true;
                if let Some(s) = self.spares.remove(k) {
                    self.unmake(s.handle, &s.name, true, &e);
                }
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// The answer to an ask: the next spare named `n`, or, when none can be
    /// made or named for want of space, the reserve.
    fn answer(&mut self, n: u64) -> Made {
        let mut why = io::Error::from(io::ErrorKind::StorageFull);
        if self.spares.is_empty() {
            // Space may have been freed since the spare could not be made.
            match self.spare() {
                Ok(s) => self.spares.push_back(s),
                Err(e) if full(&e) => why = e,
                Err(e) => return Made::Failed(e),
            }
        }
        while let Some(s) = self.spares.pop_front() {
            match self.named(s, n, false) {
                Made::Full(e) => why = e,
                named => return named,
            }
        }
        match self.reserve.take() {
            Some(s) => self.named(s, n, rule!("journal.14", true, off = false)),
            None => Made::Full(why),
        }
    }

    /// At a stop, removes the spares and the reserve held, then flushes the
    /// folder (`.11`). One that cannot be removed is left: boot passes
    /// over it.
    fn leave(&mut self) {
        let mut removed = false;
        for s in self.spares.drain(..).chain(self.reserve.take()) {
            drop(s.handle);
            removed |= self.files.remove(&s.name).is_ok();
        }
        if removed {
            // The stop has no caller to tell; a removal the power cut
            // undoes leaves the file, as above.
            let _ = self.sync_folder();
        }
    }

    /// Makes the next spare, its room counted from when its blocks are
    /// taken.
    fn spare(&mut self) -> io::Result<Spare> {
        self.made += 1;
        self.make(format!("spare-{}-{}", self.files.epoch(), self.made), true)
    }

    /// Makes the reserve (`.13`), whose room is never counted.
    fn reserve(&self) -> io::Result<Spare> {
        self.make(format!("reserve-{}", self.files.epoch()), false)
    }

    /// Makes a segment named `name`: its header, its whole size reserved
    /// (`.18`), its room counted if `counted`, flushed with its size, then
    /// its folder (`.11`). One that fails is removed.
    fn make(&self, name: String, counted: bool) -> io::Result<Spare> {
        // No room for the name alone: the disk's count of free bytes says
        // nothing of a quota of files (`journal.15`).
        let h = self.files.create(&name).inspect_err(|e| {
            if full(e) {
                self.room.quota.store(true, Ordering::Release);
            }
        })?;
        let mut taken = false;
        match self.whole(&h, &mut taken, counted) {
            Ok(()) => Ok(Spare { handle: h, name, end: HEAD }),
            Err(e) => {
                self.unmake(h, &name, taken, &e);
                Err(e)
            }
        }
    }

    /// Removes a segment that could not be made or filled for `e`, its room
    /// no longer counted if it was, so one that found no room leaves no
    /// file.
    fn unmake(&self, h: Handle, name: &str, counted: bool, e: &io::Error) {
        if counted {
            self.room.spares.fetch_sub(self.size - HEAD, Ordering::AcqRel);
        }
        if full(e) && self.files.disk().free(&h).is_ok_and(|free| free >= self.size) {
            self.room.quota.store(true, Ordering::Release);
        }
        drop(h);
        let _ = self.files.remove(name);
    }

    /// A made segment's bytes and flushes; `taken` set once its room is
    /// counted, so a failure after that takes it off again.
    fn whole(&self, h: &Handle, taken: &mut bool, counted: bool) -> io::Result<()> {
        let d = self.files.disk();
        let mut head = Vec::new();
        let header = Header { epoch: self.files.epoch(), member: self.files.member() };
        put_header(&mut head, journal::FILE_KIND, journal::VERSION, &header);
        d.write_all_at(h, 0, &head)?;
        rule!("journal.18", {
            d.reserve(h, self.size)?;
        });
        if counted {
            self.room.spares.fetch_add(self.size - HEAD, Ordering::AcqRel);
            *taken = true;
        }
        d.sync_all(h)?;
        self.sync_folder()
    }

    /// The answer for a segment `s` named `n`. One with no room for its
    /// head or its name is removed, as one that cannot be made is.
    fn named(&self, s: Spare, n: u64, reserve: bool) -> Made {
        let Spare { handle: h, name: from, .. } = s;
        match self.name(&h, &from, n, reserve) {
            Ok(()) => Made::Named(h, reserve),
            Err(Made::Full(e)) => {
                if !reserve {
                    self.room.spares.fetch_sub(self.size - HEAD, Ordering::AcqRel);
                }
                drop(h);
                let _ = self.files.remove(&from);
                Made::Full(e)
            }
            Err(failed) => failed,
        }
    }

    /// Names a spare, or the reserve, `journal-<E>-<n>`: the head's fields
    /// 2 and 3, flushed, then the rename, flushed (`.11`), at a site of its
    /// own: the next spare's make flushes the folder a moment later, but a
    /// power cut in between would lose the name (SHELL 2.5). A write or a
    /// rename with no room is a full disk; a flush that fails never is
    /// (`.12`).
    fn name(&self, h: &Handle, from: &str, n: u64, reserve: bool) -> Result<(), Made> {
        let unmade = |e: io::Error| if full(&e) { Made::Full(e) } else { Made::Failed(e) };
        let d = self.files.disk();
        let header = Header { epoch: self.files.epoch(), member: self.files.member() };
        let mut head = Vec::new();
        put_segment(&mut head, &Segment { header, first: n, reserve });
        let rest = head.get(usize::try_from(HEADER).unwrap_or(36)..).unwrap_or_default();
        d.write_all_at(h, u64::from(HEADER), rest).map_err(unmade)?;
        d.sync_data(h).map_err(Made::Failed)?;
        self.files.rename(from, &format!("journal-{}-{n}", self.files.epoch())).map_err(unmade)?;
        rule!("journal.11", {
            self.files.sync().map_err(Made::Failed)?;
        });
        Ok(())
    }

    /// Flushes the folder after a segment is made (`.11`).
    fn sync_folder(&self) -> io::Result<()> {
        rule!("journal.11", {
            self.files.sync()?;
        });
        Ok(())
    }
}
