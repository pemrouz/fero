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
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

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
    /// process ends (SHELL 2.4).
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
    /// The bytes an ordinary user may still take on the file system that
    /// holds the file (`statvfs`'s `f_bavail` times `f_frsize`; spec/HEAL.md
    /// 2.11): a read of its counters, which changes nothing.
    ///
    /// # Errors
    /// The system's error.
    fn free(&self, h: &Handle) -> io::Result<u64>;
}

/// The disk itself: each call is the system's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealDisk;

/// A name that is not UTF-8, as an error.
fn not_utf8(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("a name that is not UTF-8 in {}", path.display()))
}

impl Disk for RealDisk {
    fn create_new(&self, path: &Path) -> io::Result<Handle> {
        let file = OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(path)?;
        Ok(Handle { file, path: path.to_path_buf() })
    }

    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        Ok(Handle { file: File::open(path)?, path: path.to_path_buf() })
    }

    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Handle { file, path: path.to_path_buf() })
    }

    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        h.file.read_at(buf, at)
    }

    fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut at = 0u64;
        let mut buf = [0u8; 8192];
        loop {
            let n = h.file.read_at(&mut buf, at)?;
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(buf.get(..n).unwrap_or_default());
            at += u64::try_from(n).unwrap_or(u64::MAX);
        }
    }

    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
        h.file.write_all_at(bytes, at)
    }

    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize> {
        h.file.write_at(bytes, at)
    }

    fn sync_data(&self, h: &Handle) -> io::Result<()> {
        h.file.sync_data()
    }

    fn sync_all(&self, h: &Handle) -> io::Result<()> {
        h.file.sync_all()
    }

    fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
        let len = i64::try_from(len).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a size past 2^63"))?;
        nix::fcntl::fallocate(h.file.as_fd(), nix::fcntl::FallocateFlags::empty(), 0, len).map_err(io::Error::from)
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

    // Both counts are 32 bits wide on a 32-bit Linux.
    #[allow(clippy::useless_conversion)]
    fn free(&self, h: &Handle) -> io::Result<u64> {
        let s = nix::sys::statvfs::fstatvfs(h.file.as_fd()).map_err(io::Error::from)?;
        Ok(u64::from(s.blocks_available()).saturating_mul(u64::from(s.fragment_size())))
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
    Free,
}

/// The real disk, with a hook run before each call: it is given the call
/// and its path (a link's new name, a rename's old one), and may wait, or
/// fail the call. Never the product's: a server is started on it only by a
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
        (self.hook)(Op::CreateNew, path)?;
        RealDisk.create_new(path)
    }
    fn open_read(&self, path: &Path) -> io::Result<Handle> {
        (self.hook)(Op::OpenRead, path)?;
        RealDisk.open_read(path)
    }
    fn open_write(&self, path: &Path) -> io::Result<Handle> {
        (self.hook)(Op::OpenWrite, path)?;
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
    fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
        (self.hook)(Op::Cut, h.path())?;
        RealDisk.cut(h, len)
    }
    fn size(&self, h: &Handle) -> io::Result<u64> {
        (self.hook)(Op::Size, h.path())?;
        RealDisk.size(h)
    }
    fn size_of(&self, path: &Path) -> io::Result<u64> {
        (self.hook)(Op::SizeOf, path)?;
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
        (self.hook)(Op::HardLink, to)?;
        RealDisk.hard_link(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        (self.hook)(Op::Rename, from)?;
        RealDisk.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::RemoveFile, path)?;
        RealDisk.remove_file(path)
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::CreateDir, path)?;
        RealDisk.create_dir(path)
    }
    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        (self.hook)(Op::SyncDir, path)?;
        RealDisk.sync_dir(path)
    }
    fn list(&self, path: &Path) -> io::Result<Vec<String>> {
        (self.hook)(Op::List, path)?;
        RealDisk.list(path)
    }
    fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
        (self.hook)(Op::ReadSmall, path)?;
        RealDisk.read_small(path)
    }
    fn read_link(&self, path: &Path) -> io::Result<String> {
        (self.hook)(Op::ReadLink, path)?;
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
        (self.hook)(Op::FileIdOf, path)?;
        RealDisk.file_id_of(path)
    }
    fn free(&self, h: &Handle) -> io::Result<u64> {
        (self.hook)(Op::Free, h.path())?;
        self.free.map_or_else(|| RealDisk.free(h), Ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh empty folder under the system's temporary folder.
    fn scratch() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("io-disk-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The free count is the file system's: a file reserved whole takes
    /// its blocks out of it (spec/HEAL.md 2.11).
    #[test]
    fn a_reserved_file_takes_its_blocks_out_of_the_free_count() {
        let d = RealDisk;
        let h = d.create_new(&scratch().join("f")).unwrap();
        let before = d.free(&h).unwrap();
        d.reserve(&h, 64 << 20).unwrap();
        let after = d.free(&h).unwrap();
        assert!(before > 0 && after + (32 << 20) < before, "free {before}, then {after}");
    }

    #[test]
    fn a_new_file_is_new_and_takes_writes_anywhere() {
        let d = RealDisk;
        let dir = scratch();
        let p = dir.join("f");
        let h = d.create_new(&p).unwrap();
        assert_eq!(d.create_new(&p).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        d.write_all_at(&h, 0, b"hello").unwrap();
        d.write_all_at(&h, 10, b"world").unwrap();
        d.sync_data(&h).unwrap();
        d.sync_all(&h).unwrap();
        assert_eq!(d.size(&h).unwrap(), 15);
        assert_eq!(d.size_of(&p).unwrap(), 15);
        let r = d.open_read(&p).unwrap();
        let mut buf = [0u8; 5];
        assert_eq!(d.read_at(&r, 10, &mut buf).unwrap(), 5);
        assert_eq!(&buf, b"world");
        assert_eq!(d.read_all(&r).unwrap(), b"hello\0\0\0\0\0world");
        assert_eq!(d.read_small(&p).unwrap().len(), 15);
        assert_eq!(h.path(), p.as_path());
        fs::remove_dir_all(dir).unwrap();
    }

    /// A flush through a handle opened to read only passes: `fdatasync`
    /// needs an open file of any mode (SHELL 2.5).
    #[test]
    fn a_flush_through_a_read_only_handle_passes() {
        let d = RealDisk;
        let dir = scratch();
        let p = dir.join("seg");
        let w = d.create_new(&p).unwrap();
        assert_eq!(d.write_at(&w, 0, b"rows").unwrap(), 4);
        let r = d.open_read(&p).unwrap();
        d.sync_data(&r).unwrap();
        d.sync_all(&r).unwrap();
        assert_eq!(d.read_all(&r).unwrap(), b"rows");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reserve_sets_the_size_and_writes_nothing() {
        let d = RealDisk;
        let dir = scratch();
        let h = d.create_new(&dir.join("seg")).unwrap();
        d.write_all_at(&h, 0, b"head").unwrap();
        d.reserve(&h, 1 << 20).unwrap();
        assert_eq!(d.size(&h).unwrap(), 1 << 20);
        let mut buf = [9u8; 8];
        d.read_at(&h, 0, &mut buf).unwrap();
        assert_eq!(&buf, b"head\0\0\0\0");
        let w = d.open_write(&dir.join("seg")).unwrap();
        d.cut(&w, 2).unwrap();
        assert_eq!(d.size(&h).unwrap(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_link_move_and_go() {
        let d = RealDisk;
        let dir = scratch();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        drop(d.create_new(&a).unwrap());
        d.hard_link(&a, &b).unwrap();
        assert_eq!(d.hard_link(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        d.rename(&b, &c).unwrap();
        d.create_dir(&dir.join("e1")).unwrap();
        d.sync_dir(&dir).unwrap();
        assert_eq!(d.list(&dir).unwrap(), ["a", "c", "e1"]);
        d.remove_file(&a).unwrap();
        assert_eq!(d.remove_file(&a).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(d.list(&dir).unwrap(), ["c", "e1"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_touch_goes_through_the_handle() {
        let d = RealDisk;
        let dir = scratch();
        let (a, b) = (dir.join("a"), dir.join("b"));
        let h = d.create_new(&a).unwrap();
        d.set_modified_ns(&h, 1_000_000_000_123).unwrap();
        assert_eq!(d.modified_ns(&h).unwrap(), 1_000_000_000_123);
        // The name now names another file; the touch still reaches the first.
        d.rename(&a, &b).unwrap();
        let other = d.create_new(&a).unwrap();
        d.set_modified_ns(&other, 5_000_000_000_000).unwrap();
        d.set_modified_ns(&h, 2_000_000_000_000).unwrap();
        assert_eq!(d.modified_ns(&d.open_read(&b).unwrap()).unwrap(), 2_000_000_000_000);
        assert_eq!(d.modified_ns(&d.open_read(&a).unwrap()).unwrap(), 5_000_000_000_000);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_hold_is_one_open_file_s_and_goes_with_it() {
        let d = RealDisk;
        let dir = scratch();
        let (a, b) = (dir.join("a"), dir.join("b"));
        let first = d.create_new(&a).unwrap();
        d.hard_link(&a, &b).unwrap();
        let second = d.open_read(&b).unwrap();
        assert!(d.hold(&first).unwrap());
        assert!(d.hold(&first).unwrap(), "a hold taken again by its own handle");
        assert!(!d.hold(&second).unwrap(), "two opens of one file, by two names, both held");
        drop(first);
        assert!(d.hold(&second).unwrap(), "the hold stayed after its handle went");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_id_follows_the_file_not_the_name() {
        let d = RealDisk;
        let dir = scratch();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        let h = d.create_new(&a).unwrap();
        let id = d.file_id(&h).unwrap();
        assert_eq!(d.file_id_of(&a).unwrap(), id);
        d.hard_link(&a, &b).unwrap();
        assert_eq!(d.file_id_of(&b).unwrap(), id);
        d.rename(&a, &c).unwrap();
        drop(d.create_new(&a).unwrap());
        assert_eq!(d.file_id_of(&c).unwrap(), id);
        assert_ne!(d.file_id_of(&a).unwrap(), id);
        assert_eq!(d.file_id_of(&dir.join("none")).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::os::unix::fs::symlink(&c, dir.join("s")).unwrap();
        assert_ne!(d.file_id_of(&dir.join("s")).unwrap(), id, "a symbolic link followed");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn proc_reads_go_through_the_seam() {
        let d = RealDisk;
        let stat = d.read_small(Path::new("/proc/self/stat")).unwrap();
        assert!(stat.starts_with(std::process::id().to_string().as_bytes()));
        assert!(d.read_link(Path::new("/proc/self/ns/pid")).unwrap().starts_with("pid:["));
    }
}
