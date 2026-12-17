//! The segment maker (spec/SHELL.md 2.3, "As built at H3"): `journal.11`
//! and `.18`.
//!
//! A thread of its own keeps one spare segment. It makes `spare-<E>-<n>`
//! through this life's epoch check (`dir-lease.14`), writes SHAPES 6.2's
//! header, reserves the whole segment by `fallocate` (`.18`), flushes the
//! file with its size, then the folder (`.11`). Asked to name it N, it
//! writes the segment head's fields 2 and 3 (N, and 0 for "from the
//! reserve"), flushes the file, renames it `journal-<E>-<N>`, flushes the
//! folder, hands the journal thread the open file, and makes the next
//! spare. So a name `journal-*` always names a file at full size with its
//! whole head on disk. A full disk shows here alone: the spare's reserve
//! fails "no space", and the next ask is answered [`Made::Full`]. At a
//! clean stop the maker removes the spare it holds and flushes the folder,
//! so no unused segment is left in a folder that retires (SHELL 2.5, "H3's
//! review fixes"); a life that dies leaves it, and boot passes over it.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle, Thread};

use rule::rule;
use wire::file::{put_header, Header, HEADER};
use wire::journal::{self, put_segment, Segment};

use crate::dir::Files;
use crate::disk::Handle;

/// A segment's head: SHAPES 6.2's header, the first chain number and the
/// "from the reserve" byte (6.6).
pub const HEAD: u64 = HEADER as u64 + 9;

/// What the maker hands the journal thread for an ask.
#[derive(Debug)]
pub enum Made {
    /// The segment, named, its file open to write.
    Named(Handle),
    /// The disk had no room for it.
    Full(io::Error),
    /// It could not be made or named.
    Failed(io::Error),
}

/// The segment maker's thread.
#[derive(Debug)]
pub struct Maker {
    thread: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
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
        let st = Arc::clone(&stop);
        let thread = thread::Builder::new().name("fero-segments".into()).spawn(move || {
            Making { files, size, spare: 0 }.run(&ask, &made, &journal, &st);
        })?;
        Ok(Maker { thread: Some(thread), stop })
    }

    /// The maker's thread, to unpark after an ask.
    #[must_use]
    pub fn thread(&self) -> Thread {
        self.thread.as_ref().map_or_else(thread::current, |t| t.thread().clone())
    }

    /// Stops the maker; a spare under way is made first, then removed.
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

/// The maker's state: this life's folder, the segments' size and the last
/// spare's number.
struct Making {
    files: Files,
    size: u64,
    spare: u64,
}

impl Making {
    fn run(&mut self, ask: &Receiver<u64>, made: &Sender<Made>, journal: &OnceLock<Thread>, stop: &AtomicBool) {
        let mut spare: Option<io::Result<(Handle, String)>> = None;
        loop {
            if stop.load(Ordering::Acquire) {
                return self.leave(spare);
            }
            if spare.is_none() {
                spare = Some(self.make());
            }
            match ask.try_recv() {
                Ok(n) => {
                    let answer = match spare.take() {
                        Some(Ok((h, name))) => match self.name(&h, &name, n) {
                            Ok(()) => Made::Named(h),
                            Err(e) => Made::Failed(e),
                        },
                        Some(Err(e)) if e.kind() == io::ErrorKind::StorageFull => Made::Full(e),
                        Some(Err(e)) => Made::Failed(e),
                        None => Made::Failed(io::Error::other("no spare")),
                    };
                    if made.send(answer).is_err() {
                        return self.leave(spare);
                    }
                    if let Some(t) = journal.get() {
                        t.unpark();
                    }
                }
                Err(TryRecvError::Empty) => thread::park(),
                Err(TryRecvError::Disconnected) => return self.leave(spare),
            }
        }
    }

    /// At a stop, removes the spare held, then flushes the folder (`.11`).
    /// A spare that cannot be removed is left: boot passes over it.
    fn leave(&self, spare: Option<io::Result<(Handle, String)>>) {
        if let Some(Ok((h, name))) = spare {
            drop(h);
            if self.files.remove(&name).is_ok() {
                // The stop has no caller to tell; a removal the power cut
                // undoes leaves the spare, as above.
                let _ = self.sync_folder();
            }
        }
    }

    /// Makes the next spare: its header, its whole size reserved (`.18`),
    /// flushed with its size, then its folder (`.11`).
    fn make(&mut self) -> io::Result<(Handle, String)> {
        self.spare += 1;
        let name = format!("spare-{}-{}", self.files.epoch(), self.spare);
        let h = self.files.create(&name)?;
        let d = self.files.disk();
        let mut head = Vec::new();
        let header = Header { epoch: self.files.epoch(), member: self.files.member() };
        put_header(&mut head, journal::FILE_KIND, journal::VERSION, &header);
        d.write_all_at(&h, 0, &head)?;
        rule!("journal.18", {
            d.reserve(&h, self.size)?;
        });
        d.sync_all(&h)?;
        self.sync_folder()?;
        Ok((h, name))
    }

    /// Names a spare `journal-<E>-<n>`: the head's fields 2 and 3, flushed,
    /// then the rename, flushed (`.11`), at a site of its own: the next
    /// spare's make flushes the folder a moment later, but a power cut in
    /// between would lose the name (SHELL 2.5, "H3's review fixes").
    fn name(&self, h: &Handle, spare: &str, n: u64) -> io::Result<()> {
        let d = self.files.disk();
        let header = Header { epoch: self.files.epoch(), member: self.files.member() };
        let mut head = Vec::new();
        put_segment(&mut head, &Segment { header, first: n, reserve: false });
        let rest = head.get(usize::try_from(HEADER).unwrap_or(36)..).unwrap_or_default();
        d.write_all_at(h, u64::from(HEADER), rest)?;
        d.sync_data(h)?;
        self.files.rename(spare, &format!("journal-{}-{n}", self.files.epoch()))?;
        rule!("journal.11", {
            self.files.sync()?;
        });
        Ok(())
    }

    /// Flushes the folder after a spare is made (`.11`).
    fn sync_folder(&self) -> io::Result<()> {
        rule!("journal.11", {
            self.files.sync()?;
        });
        Ok(())
    }
}
