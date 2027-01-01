//! The segment maker (spec/SHELL.md 2.3): `journal.11`, `.13`, `.14` and
//! `.18`.
//!
//! A thread of its own keeps one spare segment and the reserve. It makes
//! `<word>-spare-<n>` through this start's word check (`dir-lease.14`), writes
//! SHAPES 6.2's header, reserves the whole segment by `fallocate` (`.18`),
//! flushes the file with its size, then the folder (`.11`). Asked to name
//! it N, it writes the segment head's fields 2 and 3 (N, and 0 for "from
//! the reserve"), flushes the file, renames it `<word>-<N>`, flushes the
//! folder, hands the journal thread the open file, and makes what is
//! missing: the reserve, then the next spare. So a segment's name always
//! names a file at full size with its whole head on disk.
//!
//! The reserve (`.13`; spec/HEAL.md 2.11) is made as a spare is, as
//! `<word>-reserve`, after the first spare. Asked for a segment when its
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
//! The room of each spare made, its size less its head, is counted in
//! [`Room::spares`] from when its blocks are taken until the journal
//! opens it, so the journal's read of free space ([`crate::journal`])
//! does not fall when a spare is made.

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
}

impl Maker {
    /// Starts the maker for this life's folder, with segments of `size`
    /// bytes. It takes asks on `ask`, answers on `made`, and unparks the
    /// thread `journal` holds, once it holds one, after each answer.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(
        files: Files,
        size: u64,
        ask: Receiver<u64>,
        made: Sender<Made>,
        journal: Arc<OnceLock<Thread>>,
    ) -> io::Result<Maker> {
        let stop = Arc::new(AtomicBool::new(false));
        let room = Arc::new(Room::default());
        let (st, r) = (Arc::clone(&stop), Arc::clone(&room));
        let thread = thread::Builder::new().name("fero-segments".into()).spawn(move || {
            Making { files, size, spare: 0, room: r }.run(&ask, &made, &journal, &st);
        })?;
        Ok(Maker { thread: Some(thread), stop, room })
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

    /// Stops the maker, as a drop does; a spare under way is made first,
    /// then removed.
    pub fn stop(self) {}
}

impl Drop for Maker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        crate::port::finish(self.thread.take());
    }
}

/// The maker's state: this life's folder, the segments' size, the last
/// spare's number, and the disk's room.
struct Making {
    files: Files,
    size: u64,
    spare: u64,
    room: Arc<Room>,
}

/// How long the maker waits, under a quota, before it tries a make again,
/// and a table's take or an ask of its store that found no room.
pub(crate) const AGAIN: Duration = Duration::from_secs(1);

/// How long the maker waits for a start that looks at the file it made.
const LOOKED: Duration = Duration::from_millis(1);

/// A segment made and not yet named: its open file and its name.
type Spare = io::Result<(Handle, String)>;

/// Whether `e` is the system's "no space", a user's quota among them: both
/// end once files are removed, and neither says the disk is bad.
pub(crate) fn full(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
}

/// A make that found no room is dropped, to be tried again.
fn again(made: &mut Option<Spare>) -> bool {
    made.take_if(|s| s.as_ref().is_err_and(full)).is_some()
}

/// Why a make failed, when it was not for want of space.
fn broken(made: &mut Option<Spare>) -> Option<io::Error> {
    made.take_if(|s| s.as_ref().is_err_and(|e| !full(e)))?.err()
}

impl Making {
    fn run(&mut self, ask: &Receiver<u64>, made: &Sender<Made>, journal: &OnceLock<Thread>, stop: &AtomicBool) {
        let (mut spare, mut reserve): (Option<Spare>, Option<Spare>) = (None, None);
        loop {
            if stop.load(Ordering::Acquire) {
                return self.leave([spare, reserve]);
            }
            // The journal may wait on an ask, and a make may be slow: with a
            // spare at hand, an ask is answered before the reserve is made.
            let asked = if matches!(spare, Some(Ok(_))) { ask.try_recv().ok() } else { None };
            // What is missing, the reserve before the spare; the first
            // spare first, since the journal waits for it at boot.
            if asked.is_none() && reserve.is_none() && self.spare > 0 {
                reserve = rule!("journal.13", Some(self.reserve()), off = None);
            }
            if spare.is_none() {
                spare = Some(self.spare());
            }
            // A failed flush is never tried again (`journal.12`), so the
            // journal is told at once, whether it asked or not.
            if let Some(e) = broken(&mut spare).or_else(|| broken(&mut reserve)) {
                let _ = made.send(Made::Failed(e));
                if let Some(t) = journal.get() {
                    t.unpark();
                }
                return self.leave([spare, reserve]);
            }
            match asked.map_or_else(|| ask.try_recv(), Ok) {
                Ok(n) => {
                    // Space may have been freed since the spare could not
                    // be made.
                    if matches!(&spare, Some(Err(e)) if full(e)) {
                        spare = Some(self.spare());
                    }
                    let mut answer = match spare.take() {
                        Some(Ok((h, name))) => self.named(h, &name, n, false),
                        Some(Err(e)) if full(&e) => Made::Full(e),
                        Some(Err(e)) => Made::Failed(e),
                        None => Made::Failed(io::Error::other("no spare")),
                    };
                    if matches!(answer, Made::Full(_)) {
                        if let Some(Ok((h, name))) = reserve.take() {
                            answer = self.named(h, &name, n, rule!("journal.14", true, off = false));
                        }
                    }
                    // A reserve that could not be made is tried again after
                    // the next ask.
                    reserve = reserve.filter(Result::is_ok);
                    if made.send(answer).is_err() {
                        return self.leave([spare, reserve]);
                    }
                    if let Some(t) = journal.get() {
                        t.unpark();
                    }
                }
                // Nothing tells when a quota has room again, so what is
                // missing is tried again until a wait finds nothing missing.
                Err(TryRecvError::Empty) if self.room.quota.load(Ordering::Acquire) => {
                    thread::park_timeout(AGAIN);
                    let none = again(&mut spare) | again(&mut reserve);
                    self.room.quota.store(none, Ordering::Release);
                }
                Err(TryRecvError::Empty) => thread::park(),
                Err(TryRecvError::Disconnected) => return self.leave([spare, reserve]),
            }
        }
    }

    /// At a stop, removes the spare and the reserve held, then flushes the
    /// folder (`.11`). One that cannot be removed is left: boot passes
    /// over it.
    fn leave(&self, held: [Option<Spare>; 2]) {
        let mut removed = false;
        for (h, name) in held.into_iter().flatten().flatten() {
            drop(h);
            removed |= self.files.remove(&name).is_ok();
        }
        if removed {
            // The stop has no caller to tell; a removal the power cut
            // undoes leaves the file, as above.
            let _ = self.sync_folder();
        }
    }

    /// Makes the next spare, its room counted from when its blocks are
    /// taken.
    fn spare(&mut self) -> Spare {
        self.spare += 1;
        let name = self.files.name(&format!("spare-{}", self.spare));
        Ok((self.make(&name, true)?, name))
    }

    /// Makes the reserve (`.13`), whose room is never counted.
    fn reserve(&self) -> Spare {
        let name = self.files.name("reserve");
        Ok((self.make(&name, false)?, name))
    }

    /// Makes a segment named `name`: its header, its whole size reserved
    /// (`.18`), its room counted if `counted`, flushed with its size, then
    /// its folder (`.11`). One that fails is removed, its room no longer
    /// counted, so a failed make for want of space leaves no file.
    fn make(&self, name: &str, counted: bool) -> io::Result<Handle> {
        // No room for the name alone: the disk's count of free bytes says
        // nothing of a quota of files (`journal.15`).
        let h = self.files.create(name).inspect_err(|e| {
            if full(e) {
                self.room.quota.store(true, Ordering::Release);
            }
        })?;
        let mut taken = false;
        let made = self.whole(&h, &mut taken, counted);
        match made {
            Ok(()) => Ok(h),
            Err(e) => {
                if taken {
                    self.room.spares.fetch_sub(self.size - HEAD, Ordering::AcqRel);
                }
                if full(&e) && self.files.disk().free(&h).is_ok_and(|free| free >= self.size) {
                    self.room.quota.store(true, Ordering::Release);
                }
                drop(h);
                let _ = self.files.remove(name);
                Err(e)
            }
        }
    }

    /// A made segment's bytes and flushes; `taken` set once its room is
    /// counted, so a failure after that takes it off again.
    fn whole(&self, h: &Handle, taken: &mut bool, counted: bool) -> io::Result<()> {
        let d = self.files.disk();
        // This start's alone while its handle is open: no other gives its room
        // back (DISK 2.8). One that looks at it now lets go in a moment.
        while !d.hold(h).unwrap_or(true) {
            thread::sleep(LOOKED);
        }
        let mut head = Vec::new();
        let header = Header { epoch: self.files.word(), member: self.files.member() };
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

    /// The answer for a segment `from` named `n`. One with no room for its
    /// head or its name is removed, as one that cannot be made is.
    fn named(&self, h: Handle, from: &str, n: u64, reserve: bool) -> Made {
        match self.name(&h, from, n, reserve) {
            Ok(()) => Made::Named(h, reserve),
            Err(Made::Full(e)) => {
                if !reserve {
                    self.room.spares.fetch_sub(self.size - HEAD, Ordering::AcqRel);
                }
                drop(h);
                let _ = self.files.remove(from);
                Made::Full(e)
            }
            Err(failed) => failed,
        }
    }

    /// Names a spare, or the reserve, `<word>-<n>`: the head's fields
    /// 2 and 3, flushed, then the rename, flushed (`.11`), at a site of its
    /// own: the next spare's make flushes the folder a moment later, but a
    /// power cut in between would lose the name (SHELL 2.5). A write or a
    /// rename with no room is a full disk; a flush that fails never is
    /// (`.12`).
    fn name(&self, h: &Handle, from: &str, n: u64, reserve: bool) -> Result<(), Made> {
        let unmade = |e: io::Error| if full(&e) { Made::Full(e) } else { Made::Failed(e) };
        let d = self.files.disk();
        let header = Header { epoch: self.files.word(), member: self.files.member() };
        let mut head = Vec::new();
        put_segment(&mut head, &Segment { header, first: n, reserve });
        let rest = head.get(usize::try_from(HEADER).unwrap_or(36)..).unwrap_or_default();
        d.write_all_at(h, u64::from(HEADER), rest).map_err(unmade)?;
        d.sync_data(h).map_err(Made::Failed)?;
        self.files.rename(from, &self.files.name(&n.to_string())).map_err(unmade)?;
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
