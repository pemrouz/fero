//! The `Disk` seam: every disk call `io` makes goes through it (spec/SHELL.md
//! 2.4), so a test can swap in `FaultDisk`, which logs each call, plants
//! what a file holds, pauses a thread at a call, and fails a flush,
//! writes short or loses what was not flushed at a planted crash. The
//! product has one form of it, [`RealDisk`]. `FaultDisk` lives in the
//! tests (`tests/common/`), over a `RealDisk`, never in the product.
//!
//! The reads of `/proc` and `/etc/machine-id` go through the seam too, so a
//! test can plant who a process is (SHELL 2.4).

use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::iter;
use std::ops::Range;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::{fallocate, FallocateFlags};
use nix::unistd::{lseek, Whence};

use crate::clock;

/// An open file, with the path it was opened by.
#[derive(Debug)]
pub struct Handle {
    file: File,
    path: PathBuf,
}

impl Handle {
    /// The path this file was opened by. A rename since does not change it.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The name of an open folder that stays its own: a file named under it
    /// is in this very folder, not in one made at its path since, and none
    /// is made there once it is deleted (spec/DISK.md 2.3 step 1).
    #[must_use]
    pub fn inside(&self) -> PathBuf {
        PathBuf::from(format!("{OPEN}{}", self.file.as_raw_fd()))
    }
}

/// Where Linux names this process's open files.
const OPEN: &str = "/proc/self/fd/";

/// `path` with an open folder's own name ([`Handle::inside`]) written as the
/// path the folder has now: what a message or a log shows.
#[must_use]
pub fn shown(path: &Path) -> PathBuf {
    let Ok(rest) = path.strip_prefix(OPEN) else { return path.to_path_buf() };
    let mut parts = rest.components();
    let folder = parts.next().and_then(|fd| fs::read_link(Path::new(OPEN).join(fd)).ok());
    folder.map_or_else(|| path.to_path_buf(), |f| f.join(parts.as_path()))
}

/// Which file a handle or a name holds: its device and inode. Two names
/// with the same id name one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId {
    dev: u64,
    ino: u64,
}

impl FileId {
    fn of(m: &fs::Metadata) -> FileId {
        FileId { dev: m.dev(), ino: m.ino() }
    }
}

/// Every call `io` makes on the disk. Paths are whole paths; a name read
/// from a folder is its name alone.
pub trait Disk: Send + Sync + fmt::Debug {
    /// Makes a new file, its owner's alone to read and write; fails if the
    /// name is taken.
    ///
    /// # Errors
    /// The system's error (`AlreadyExists` for a taken name).
    fn create_new(&self, path: &Path) -> io::Result<Handle>;
    /// Opens a file to read only.
    ///
    /// # Errors
    /// The system's error.
    fn open_read(&self, path: &Path) -> io::Result<Handle>;
    /// Opens a file there already, to read and write, cutting nothing.
    ///
    /// # Errors
    /// The system's error.
    fn open_write(&self, path: &Path) -> io::Result<Handle>;
    /// Reads at `at` into `buf`; gives how many bytes it read, 0 at the end.
    ///
    /// # Errors
    /// The system's error.
    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize>;
    /// Reads the whole file from its start.
    ///
    /// # Errors
    /// The system's error.
    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>>;
    /// Writes all of `bytes` at `at`, writing again after a short write.
    ///
    /// # Errors
    /// The system's error.
    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()>;
    /// One positioned write of `bytes` at `at`, which may be short: gives
    /// how many bytes it wrote (`pwrite`). The journal's own loop writes
    /// again from where it stopped (`journal.6`; SHELL 2.5).
    ///
    /// # Errors
    /// The system's error (`StorageFull` on a full disk).
    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize>;
    /// The parts of `h` from byte `from` on that may not be zeros, in order:
    /// the system knows which of a file's blocks were never written (`lseek`,
    /// `SEEK_DATA` and `SEEK_HOLE`). All of it where it does not say. Asked
    /// before any of it is read: what a read brings in counts as written.
    ///
    /// # Errors
    /// The system's error.
    fn written(&self, h: &Handle, from: u64) -> io::Result<Vec<Range<u64>>>;
    /// Flushes the file's bytes to the disk (`fdatasync`).
    ///
    /// # Errors
    /// The system's error.
    fn sync_data(&self, h: &Handle) -> io::Result<()>;
    /// Flushes the file's bytes and its facts to the disk (`fsync`).
    ///
    /// # Errors
    /// The system's error.
    fn sync_all(&self, h: &Handle) -> io::Result<()>;
    /// Reserves the file's blocks up to `len` bytes and sets its size, with
    /// nothing written (`fallocate`, mode 0; SHELL 2.3).
    ///
    /// # Errors
    /// The system's error (`StorageFull` on a full disk).
    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()>;
    /// Gives the disk back the file's blocks from byte `from` to its end, which
    /// were never written: its size stays, and so does every byte
    /// (`fallocate`, a hole with the size kept; spec/DISK.md 2.8).
    ///
    /// # Errors
    /// The system's error, where the file system has no holes too.
    fn give_back(&self, h: &Handle, from: u64) -> io::Result<()>;
    /// Cuts the file short in place, to `len` bytes. Files are never cut in
    /// place (`dir-lease.18`): this call's one caller is that rule's off
    /// form, the mistake its text forbids, which a test plants.
    ///
    /// # Errors
    /// The system's error.
    fn cut(&self, h: &Handle, len: u64) -> io::Result<()>;
    /// The file's size in bytes.
    ///
    /// # Errors
    /// The system's error.
    fn size(&self, h: &Handle) -> io::Result<u64>;
    /// The size in bytes of the file a path names, read from its facts
    /// with no file opened: a look at a folder, not a read of the file.
    ///
    /// # Errors
    /// The system's error.
    fn size_of(&self, path: &Path) -> io::Result<u64>;
    /// The file's modified time, in nanoseconds since 1970.
    ///
    /// # Errors
    /// The system's error.
    fn modified_ns(&self, h: &Handle) -> io::Result<u64>;
    /// Sets the file's modified time, in nanoseconds since 1970, through
    /// this handle, so it reaches the file the handle holds even if the
    /// name now names another.
    ///
    /// # Errors
    /// The system's error.
    fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()>;
    /// Puts a second name on a file; fails if `to` is taken.
    ///
    /// # Errors
    /// The system's error (`AlreadyExists` for a taken name).
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Renames a file or a folder, over `to` if it is a file.
    ///
    /// # Errors
    /// The system's error.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Removes a name.
    ///
    /// # Errors
    /// The system's error (`NotFound` when there is no such name).
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Removes an empty folder.
    ///
    /// # Errors
    /// The system's error (`NotFound` when there is no such folder).
    fn remove_dir(&self, path: &Path) -> io::Result<()>;
    /// Makes a folder, its owner's alone.
    ///
    /// # Errors
    /// The system's error.
    fn create_dir(&self, path: &Path) -> io::Result<()>;
    /// Flushes a folder's names to the disk.
    ///
    /// # Errors
    /// The system's error.
    fn sync_dir(&self, path: &Path) -> io::Result<()>;
    /// The names in a folder, sorted.
    ///
    /// # Errors
    /// The system's error, or `InvalidData` for a name that is not UTF-8.
    fn list(&self, path: &Path) -> io::Result<Vec<String>>;
    /// A small file's bytes, read whole by its path (`/proc`, the lock).
    ///
    /// # Errors
    /// The system's error.
    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Where a link points (`/proc/self/ns/pid`).
    ///
    /// # Errors
    /// The system's error, or `InvalidData` for a target that is not UTF-8.
    fn read_link(&self, path: &Path) -> io::Result<String>;
    /// Takes this open file's hold, with no wait: `flock`, exclusive. True
    /// if taken (or already this handle's); false if another open of the
    /// file holds it. The hold goes when the handle is dropped or the
    /// process ends, and not while it only hangs (DISK 2.8).
    ///
    /// # Errors
    /// The system's error, when it cannot take holds at all.
    fn hold(&self, h: &Handle) -> io::Result<bool>;
    /// The file a handle holds.
    ///
    /// # Errors
    /// The system's error.
    fn file_id(&self, h: &Handle) -> io::Result<FileId>;
    /// The file a name names now, read from the name itself: a symbolic
    /// link is not followed.
    ///
    /// # Errors
    /// The system's error (`NotFound` when there is no such name).
    fn file_id_of(&self, path: &Path) -> io::Result<FileId>;
    /// The name an open file has now, as the system gives it: another once
    /// the file, or a folder above it, was moved or deleted. It reads none
    /// of the file's times, which would make the file's next write store new
    /// ones (spec/DISK.md 2.5).
    ///
    /// # Errors
    /// The system's error.
    fn name_of(&self, h: &Handle) -> io::Result<PathBuf>;
    /// The bytes an ordinary user may still take on the file system that
    /// holds the file (`statvfs`'s `f_bavail` times `f_frsize`; spec/HEAL.md
    /// 2.11): a read of its counters, which changes nothing.
    ///
    /// # Errors
    /// The system's error.
    fn free(&self, h: &Handle) -> io::Result<u64>;
    /// The kind of file system that holds the folder `path`: `statfs`'s
    /// `f_type`, the kind's magic number (spec/DISK.md 2.12).
    ///
    /// # Errors
    /// The system's error.
    fn fs_kind(&self, path: &Path) -> io::Result<i64>;
}

/// A call's result with "no such file" as `None`.
pub(crate) fn found<T>(r: io::Result<T>) -> io::Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The disk itself: each call is the system's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealDisk;

/// A name that is not UTF-8, as an error.
fn not_utf8(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("a name that is not UTF-8 in {}", path.display()))
}

/// A page of zeros.
const PAGE: [u8; 4096] = [0; 4096];

/// Reads file `h`, of about `room` bytes, from byte `from` in pieces of at
/// most 256 KiB, which stay in the processor's cache between the read and
/// the copy; with `short`, to its first piece of zeros alone. Gives its
/// bytes and how many at their end are known to be zeros. A log file is made
/// ahead of its rows with zeros: those never written are not read but made
/// here, as room that costs no page and no copy.
pub(crate) fn read_pieces(
    d: &dyn Disk,
    h: &Handle,
    from: u64,
    room: usize,
    short: bool,
) -> io::Result<(Vec<u8>, usize)> {
    let past = |at: u64| usize::try_from(at.saturating_sub(from)).unwrap_or(usize::MAX);
    let size = d.size(h)?;
    let (parts, size) = (parts_of(d, h, from..size)?, past(size));
    let (mut out, mut piece) = (vec![0; if short { 0 } else { room }], vec![0; room.clamp(4096, 256 << 10)]);
    let mut end = 0;
    for part in parts.iter().take(if short { 1 } else { usize::MAX }) {
        let mut at = past(part.start);
        while at < past(part.end) {
            let most = piece.len().min(past(part.end) - at);
            let n = d.read_at(h, from + at as u64, &mut piece[..most])?;
            let blank = piece[..n].chunks(PAGE.len()).all(|p| *p == PAGE[..p.len()]);
            if n == 0 || (short && blank) {
                break;
            }
            at += n;
            if !blank {
                match out.get_mut(at - n..at) {
                    Some(to) => to.copy_from_slice(&piece[..n]),
                    None => {
                        out.resize(at - n, 0);
                        out.extend_from_slice(&piece[..n]);
                    }
                }
                end = at;
            }
        }
    }
    out.resize(if short { end } else { size.max(end) }, 0);
    let blank = out.len() - end;
    Ok((out, blank))
}

/// The parts of `all` of `h` that may not be zeros, as [`Disk::written`] says;
/// the whole of it where the first page of what it leaves out is not zeros. A
/// file system may call bytes written a moment ago never written (ZFS did,
/// until 2023), and a log's rows leave no gap.
fn parts_of(d: &dyn Disk, h: &Handle, all: Range<u64>) -> io::Result<Vec<Range<u64>>> {
    let parts = d.written(h, all.start)?;
    let mut page = PAGE;
    for at in iter::once(all.start).chain(parts.iter().map(|p| p.end)) {
        if at < all.end && parts.iter().all(|p| p.start != at) {
            let n = d.read_at(h, at, &mut page)?;
            if page[..n] != PAGE[..n] {
                return Ok(vec![all]);
            }
        }
    }
    Ok(parts)
}

/// Gives the disk back what file `h` has reserved past the last byte ever
/// written in it, as a reader passes over it too ([`read_pieces`]).
///
/// # Errors
/// The system's error.
pub(crate) fn give_back(d: &dyn Disk, h: &Handle) -> io::Result<()> {
    let size = d.size(h)?;
    d.give_back(h, parts_of(d, h, 0..size)?.last().map_or(0, |p| p.end))
}

impl Disk for RealDisk {
    fn create_new(&self, path: &Path) -> io::Result<Handle> {
        let file = OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(path)?;
        Ok(Handle { file, path: shown(path) })
    }

    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        Ok(Handle { file: File::open(path)?, path: shown(path) })
    }

    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Handle { file, path: shown(path) })
    }

    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        h.file.read_at(buf, at)
    }

    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
        Ok(read_pieces(self, h, 0, usize::try_from(h.file.metadata()?.len()).unwrap_or(0), false)?.0)
    }

    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
        h.file.write_all_at(bytes, at)
    }

    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize> {
        h.file.write_at(bytes, at)
    }

    fn written(&self, h: &Handle, from: u64) -> io::Result<Vec<Range<u64>>> {
        let (size, mut parts, mut at) = (self.size(h)?, Vec::new(), from);
        let seek = |at: u64, to| {
            let at = i64::try_from(at).map_err(|_| Errno::ENXIO)?;
            lseek(h.file.as_fd(), at, to).map(|at| u64::try_from(at).map_or(size, |at| at.min(size)))
        };
        while at < size {
            let (start, end) = match seek(at, Whence::SeekData) {
                Ok(start) => (start, seek(start, Whence::SeekHole).unwrap_or(size)),
                Err(Errno::ENXIO) => break,
                Err(_) => (at, size),
            };
            parts.extend((start < end).then_some(start..end));
            at = end.max(at + 1);
        }
        Ok(parts)
    }

    fn sync_data(&self, h: &Handle) -> io::Result<()> {
        h.file.sync_data()
    }

    fn sync_all(&self, h: &Handle) -> io::Result<()> {
        h.file.sync_all()
    }

    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
        let len = i64::try_from(len).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a size past 2^63"))?;
        fallocate(h.file.as_fd(), FallocateFlags::empty(), 0, len).map_err(io::Error::from)
    }

    fn give_back(&self, h: &Handle, from: u64) -> io::Result<()> {
        let far =
            |n: u64| i64::try_from(n).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a size past 2^63"));
        let (from, len) = (far(from)?, far(self.size(h)?.saturating_sub(from))?);
        if len == 0 {
            return Ok(());
        }
        let hole = FallocateFlags::FALLOC_FL_PUNCH_HOLE | FallocateFlags::FALLOC_FL_KEEP_SIZE;
        fallocate(h.file.as_fd(), hole, from, len).map_err(io::Error::from)
    }

    fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
        h.file.set_len(len)
    }

    fn size(&self, h: &Handle) -> io::Result<u64> {
        Ok(h.file.metadata()?.len())
    }

    fn size_of(&self, path: &Path) -> io::Result<u64> {
        Ok(fs::metadata(path)?.len())
    }

    fn modified_ns(&self, h: &Handle) -> io::Result<u64> {
        Ok(clock::ns_of(h.file.metadata()?.modified()?))
    }

    fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()> {
        h.file.set_modified(clock::time_of(ns))
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::hard_link(from, to)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        DirBuilder::new().mode(0o700).create(path)
    }

    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        File::open(path)?.sync_all()
    }

    fn list(&self, path: &Path) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(path)? {
            let name = entry?.file_name().into_string().map_err(|_| not_utf8(path))?;
            out.push(name);
        }
        out.sort();
        Ok(out)
    }

    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        File::open(path)?.read_to_end(&mut out)?;
        Ok(out)
    }

    fn read_link(&self, path: &Path) -> io::Result<String> {
        fs::read_link(path)?.into_os_string().into_string().map_err(|_| not_utf8(path))
    }

    fn hold(&self, h: &Handle) -> io::Result<bool> {
        match h.file.try_lock() {
            Ok(()) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    fn file_id(&self, h: &Handle) -> io::Result<FileId> {
        Ok(FileId::of(&h.file.metadata()?))
    }

    fn file_id_of(&self, path: &Path) -> io::Result<FileId> {
        Ok(FileId::of(&fs::symlink_metadata(path)?))
    }

    fn name_of(&self, h: &Handle) -> io::Result<PathBuf> {
        fs::read_link(h.inside())
    }

    // Both counts are 32 bits wide on a 32-bit Linux.
    #[allow(clippy::useless_conversion)]
    fn free(&self, h: &Handle) -> io::Result<u64> {
        let s = nix::sys::statvfs::fstatvfs(h.file.as_fd()).map_err(io::Error::from)?;
        Ok(u64::from(s.blocks_available()).saturating_mul(u64::from(s.fragment_size())))
    }

    // The kind's width differs between targets.
    #[allow(clippy::useless_conversion)]
    fn fs_kind(&self, path: &Path) -> io::Result<i64> {
        let s = nix::sys::statfs::statfs(path).map_err(io::Error::from)?;
        Ok(i64::from(s.filesystem_type().0))
    }
}

/// Each call [`Disk`] has, by name, for a disk that treats some its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    CreateNew,
    OpenRead,
    OpenWrite,
    ReadAt,
    ReadAll,
    WriteAllAt,
    WriteAt,
    SyncData,
    SyncAll,
    Reserve,
    GiveBack,
    Cut,
    Size,
    SizeOf,
    Modified,
    SetModified,
    HardLink,
    Rename,
    RemoveFile,
    RemoveDir,
    CreateDir,
    SyncDir,
    List,
    ReadSmall,
    ReadLink,
    Hold,
    FileId,
    FileIdOf,
    NameOf,
    Free,
    FsKind,
}

/// The real disk, with a hook run before each call: it is given the call
/// and its path as [`shown`] (a link's new name, a rename's old one), and
/// may wait, or fail the call. Never the product's: a server is started on it only by a
/// test or a test switch.
pub struct Hooked<F> {
    /// Run before each call.
    pub hook: F,
    /// The free count, if set, in place of the disk's own (spec/HEAL.md
    /// 2.11): a disk nobody else writes, so that the count moves by
    /// nothing another process does.
    pub free: Option<u64>,
}

impl<F> fmt::Debug for Hooked<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hooked").finish_non_exhaustive()
    }
}

/// The real disk, with each flush made `ms` long: a test's disk, and
/// `bare`'s under its test switch (spec/SHELL.md 2.2). Rows handed during
/// a flush wait for the next round.
#[must_use]
pub fn slow_flush(ms: u64) -> Hooked<impl Fn(Op, &Path) -> io::Result<()> + Send + Sync> {
    let hook = move |op, _: &Path| {
        if matches!(op, Op::SyncData | Op::SyncAll | Op::SyncDir) {
            // A sleep, not a park: the journal thread is unparked by each
            // send.
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        Ok(())
    };
    Hooked { hook, free: None }
}

/// The real disk, with its free count fixed at `free` bytes: a test's disk
/// whose free space it says, and `bare`'s under its test switch.
#[must_use]
pub fn still(free: u64) -> Hooked<impl Fn(Op, &Path) -> io::Result<()> + Send + Sync> {
    Hooked { hook: |_, _: &Path| Ok(()), free: Some(free) }
}

impl<F: Fn(Op, &Path) -> io::Result<()> + Send + Sync> Disk for Hooked<F> {
    fn create_new(&self, path: &Path) -> io::Result<Handle> {
        (self.hook)(Op::CreateNew, &shown(path))?;
        RealDisk.create_new(path)
    }
    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        (self.hook)(Op::OpenRead, &shown(path))?;
        RealDisk.open_read(path)
    }
    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        (self.hook)(Op::OpenWrite, &shown(path))?;
        RealDisk.open_write(path)
    }
    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        (self.hook)(Op::ReadAt, h.path())?;
        RealDisk.read_at(h, at, buf)
    }
    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
        (self.hook)(Op::ReadAll, h.path())?;
        RealDisk.read_all(h)
    }
    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
        (self.hook)(Op::WriteAllAt, h.path())?;
        RealDisk.write_all_at(h, at, bytes)
    }
    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize> {
        (self.hook)(Op::WriteAt, h.path())?;
        RealDisk.write_at(h, at, bytes)
    }
    fn written(&self, h: &Handle, from: u64) -> io::Result<Vec<Range<u64>>> {
        RealDisk.written(h, from)
    }
    fn sync_data(&self, h: &Handle) -> io::Result<()> {
        (self.hook)(Op::SyncData, h.path())?;
        RealDisk.sync_data(h)
    }
    fn sync_all(&self, h: &Handle) -> io::Result<()> {
        (self.hook)(Op::SyncAll, h.path())?;
        RealDisk.sync_all(h)
    }
    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
        (self.hook)(Op::Reserve, h.path())?;
        RealDisk.reserve(h, len)
    }
    fn give_back(&self, h: &Handle, from: u64) -> io::Result<()> {
        (self.hook)(Op::GiveBack, h.path())?;
        RealDisk.give_back(h, from)
    }
    fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
        (self.hook)(Op::Cut, h.path())?;
        RealDisk.cut(h, len)
    }
    fn size(&self, h: &Handle) -> io::Result<u64> {
        (self.hook)(Op::Size, h.path())?;
        RealDisk.size(h)
    }
    fn size_of(&self, path: &Path) -> io::Result<u64> {
        (self.hook)(Op::SizeOf, &shown(path))?;
        RealDisk.size_of(path)
    }
    fn modified_ns(&self, h: &Handle) -> io::Result<u64> {
        (self.hook)(Op::Modified, h.path())?;
        RealDisk.modified_ns(h)
    }
    fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()> {
        (self.hook)(Op::SetModified, h.path())?;
        RealDisk.set_modified_ns(h, ns)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        (self.hook)(Op::HardLink, &shown(to))?;
        RealDisk.hard_link(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        (self.hook)(Op::Rename, &shown(from))?;
        RealDisk.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::RemoveFile, &shown(path))?;
        RealDisk.remove_file(path)
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::RemoveDir, &shown(path))?;
        RealDisk.remove_dir(path)
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::CreateDir, &shown(path))?;
        RealDisk.create_dir(path)
    }
    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::SyncDir, &shown(path))?;
        RealDisk.sync_dir(path)
    }
    fn list(&self, path: &Path) -> io::Result<Vec<String>> {
        (self.hook)(Op::List, &shown(path))?;
        RealDisk.list(path)
    }
    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
        (self.hook)(Op::ReadSmall, &shown(path))?;
        RealDisk.read_small(path)
    }
    fn read_link(&self, path: &Path) -> io::Result<String> {
        (self.hook)(Op::ReadLink, &shown(path))?;
        RealDisk.read_link(path)
    }
    fn hold(&self, h: &Handle) -> io::Result<bool> {
        (self.hook)(Op::Hold, h.path())?;
        RealDisk.hold(h)
    }
    fn file_id(&self, h: &Handle) -> io::Result<FileId> {
        (self.hook)(Op::FileId, h.path())?;
        RealDisk.file_id(h)
    }
    fn file_id_of(&self, path: &Path) -> io::Result<FileId> {
        (self.hook)(Op::FileIdOf, &shown(path))?;
        RealDisk.file_id_of(path)
    }
    fn name_of(&self, h: &Handle) -> io::Result<PathBuf> {
        (self.hook)(Op::NameOf, h.path())?;
        RealDisk.name_of(h)
    }
    fn free(&self, h: &Handle) -> io::Result<u64> {
        (self.hook)(Op::Free, h.path())?;
        self.free.map_or_else(|| RealDisk.free(h), Ok)
    }
    fn fs_kind(&self, path: &Path) -> io::Result<i64> {
        (self.hook)(Op::FsKind, &shown(path))?;
        RealDisk.fs_kind(path)
    }
}
