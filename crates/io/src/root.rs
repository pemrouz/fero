//! A root's tree (spec/DISK.md 2.1): `data/` with the root's id and the
//! log of every server start, and `runs/` with what each start records;
//! and a root read with no server (2.11).
//!
//! `data/` is made once, its id with it: 16 random bytes put in place by a
//! side file hard-linked onto `data/#id`, so two starts that make it at once
//! agree on one (`disk-incarnation.2`, 2.9). fero's own entries there begin
//! with `#`, and a table's folder is its name written safely
//! ([`folder_name`]). A root on a network or synced file system is refused
//! before anything in it is made or read (2.12).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use kernel::Row;
use nix::errno::Errno;
use rule::rule;

use crate::clock;
use crate::disk::{found, Disk, Handle};
use crate::lease::Record;
use crate::Refused;

/// The folder of a root's copies and its log.
pub const DATA: &str = "data";
/// The folder under `data/` of every server start's record and files.
pub const LOG: &str = "#log";
/// The root's id under `data/`.
pub const ID: &str = "#id";
/// The folder under `data/` that names each table this root holds a copy
/// of (DISK 2.9).
pub const HELD: &str = "#held";
/// The folder under `data/` of the tables dropped (spec/DROP.md 4).
pub const GONE: &str = "#gone";
/// A written name past this many bytes is cut (DISK 2.1).
const LONG: usize = 200;
/// Where a long name is cut, at most.
const KEEP: usize = 180;
/// The folder of each start's recording, safe to delete.
pub const RUNS: &str = "runs";

/// A server start's word as every name it makes writes it: 16 hex digits.
#[must_use]
pub fn word_name(word: u64) -> String {
    format!("{word:016x}")
}

/// Bytes as lowercase hex digits.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The word a name of `data/#log/` begins with, if it begins with one: 16
/// lowercase hex digits, alone or before a `-`.
#[must_use]
pub fn word_of(name: &str) -> Option<u64> {
    let w = name.get(..16).filter(|w| w.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))?;
    let rest = name.get(16..)?;
    (rest.is_empty() || rest.starts_with('-')).then(|| u64::from_str_radix(w, 16).ok()).flatten()
}

/// Whether `name` is one of fero's own entries in `data/`, which no table
/// is ever named (DISK 2.1): a server refuses either from a link.
#[must_use]
pub fn own(name: &str) -> bool {
    [ID, LOG, HELD, GONE].contains(&name)
}

/// A table's folder under `data/` (DISK 2.1): its name with `/`, `\`, `:`,
/// `%`, every byte below 0x20 and a leading `.` written `%` and two hex
/// digits; past 200 bytes so written, the first 180 (cut before a letter or
/// an escape, never inside one) and then `%~` and the 16 hex digits of the
/// name's hash. Any name an app may open has one, and two names never share
/// one; letters past ASCII stay as they are.
#[must_use]
pub fn folder_name(table: &str) -> String {
    let mut out = String::with_capacity(table.len());
    let mut cuts = Vec::new();
    for (k, c) in table.char_indices() {
        cuts.push(out.len());
        match c {
            '/' | '\\' | ':' | '%' | '\0'..='\x1f' => out.push_str(&format!("%{:02x}", u32::from(c))),
            '.' if k == 0 => out.push_str("%2e"),
            c => out.push(c),
        }
    }
    if out.len() <= LONG {
        return out;
    }
    let at = cuts.into_iter().rev().find(|&c| c <= KEEP).unwrap_or(0);
    out.truncate(at);
    out.push_str(&format!("%~{:016x}", wire::slot::fnv1a64(table.as_bytes())));
    out
}

/// The server starts whose records `#log/<word>` are among `names` and
/// read whole (2.2), each its word and record.
///
/// # Errors
/// The disk's error.
pub fn starts(disk: &dyn Disk, log: &Path, names: &[String]) -> io::Result<Vec<(u64, Record)>> {
    let mut out = Vec::new();
    for (name, word) in names.iter().filter(|n| n.len() == 16).filter_map(|n| Some((n, word_of(n)?))) {
        if let Some((r, _)) = found(disk.read_small(&log.join(name)))?.as_deref().and_then(Record::read_start) {
            out.push((word, r));
        }
    }
    Ok(out)
}

/// The file systems a root is refused on, by `statfs`'s magic number: on
/// each, another machine's new file may be seen late, so a look could lie
/// (2.12).
const SHARED: &[(i64, &str)] = &[
    (0x6969, "NFS"),
    (0x517b, "SMB"),
    (0xff53_4d42, "CIFS"),
    (0xfe53_4d42, "SMB2"),
    (0x0102_1997, "9p"),
    (0x6573_5546, "FUSE"),
    (0x00c3_6400, "Ceph"),
    (0x5346_414f, "AFS"),
    (0x6b41_4653, "AFS"),
    (0x0116_1970, "GFS2"),
    (0x7461_636f, "OCFS2"),
];

/// Refuses a root whose `data/` is on a network or synced file system:
/// `data/` itself when it is there, else the root, which it will be made
/// in.
///
/// # Errors
/// `config`, naming the folder and the kind; the disk's error as `config`.
pub fn refuse_shared(disk: &dyn Disk, root: &Path) -> Result<(), Refused> {
    let data = root.join(DATA);
    let at = if found(disk.file_id_of(&data))?.is_some() { data } else { root.to_path_buf() };
    let kind = disk.fs_kind(&at)?;
    match SHARED.iter().find(|(magic, _)| *magic == kind) {
        Some((_, name)) => Err(Refused::config(format!(
            "the folder {} is on a {name} file system, which another machine may see late: give the server a \
             folder on a disk of this machine",
            at.display()
        ))),
        None => Ok(()),
    }
}

/// Makes the folder `path` where it is not there.
///
/// # Errors
/// The disk's error.
pub fn make_dir(disk: &dyn Disk, path: &Path) -> io::Result<()> {
    match disk.create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        made => made,
    }
}

/// The side file of `path` ([`make_file`]): its name, then start `word`'s
/// where it does not end in it, then `.new`. A table's note's begins with
/// `#`, as no table an app opens does, so it is never taken for the note of
/// a table named like one.
pub(crate) fn side_of(path: &Path, word: u64) -> PathBuf {
    let (name, word) = (path.file_name().and_then(OsStr::to_str).unwrap_or_default(), word_name(word));
    let note = path.parent().is_some_and(|folder| folder.ends_with(HELD));
    let end = if name.ends_with(&word) { String::new() } else { format!("-{word}") };
    path.with_file_name(format!("{}{name}{end}.new", if note { "#" } else { "" }))
}

/// The word of the start that made side file `name`, if it is one's.
#[must_use]
pub fn side_word(name: &str) -> Option<u64> {
    let made = name.strip_suffix(".new")?;
    word_of(made.get(made.len().checked_sub(16)?..)?)
}

/// Makes the file `path` with `bytes`, whole or not at all (DISK 2.3 step
/// 1): written to a side file named by `word` too, flushed and hard-linked
/// onto the name, the side file then gone, whatever came of it, so one that
/// found no room can be tried again. Its handle, or `None` when the name is
/// taken. The flush of the folder is the caller's. With `over` it is renamed
/// over what the name holds: a name that carries `word`, which no other
/// start writes, or the off form of the caller's rule.
///
/// # Errors
/// The disk's error.
pub fn make_file(disk: &dyn Disk, path: &Path, word: u64, bytes: &[u8], over: bool) -> io::Result<Option<Handle>> {
    let side = side_of(path, word);
    let h = disk.create_new(&side)?;
    let made = disk.write_all_at(&h, 0, bytes).and_then(|()| disk.sync_all(&h)).and_then(|()| {
        if over {
            disk.rename(&side, path)
        } else {
            link(disk, &side, path)
        }
    });
    let gone = found(disk.remove_file(&side));
    match made.and_then(|()| gone.map(|_| ())) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        made => made.map(|()| Some(h)),
    }
}

/// Gives the file `side` the name `path` too, if it is free. A file system
/// that has no hard links is named in the error: every server start meets
/// it at its record (DISK 2.12).
///
/// # Errors
/// The disk's error.
pub fn link(disk: &dyn Disk, side: &Path, path: &Path) -> io::Result<()> {
    disk.hard_link(side, path).map_err(|e| match e.raw_os_error().map(Errno::from_raw) {
        Some(Errno::EPERM | Errno::EOPNOTSUPP) => io::Error::other(format!(
            "the folder {} is on a file system that has no hard links: give the server a folder on a disk that has them",
            path.parent().unwrap_or(path).display()
        )),
        _ => e,
    })
}

/// Makes `data/` and `data/#log/` where they are not there, and flushes
/// the root, found there or not: a start killed before its flush leaves a
/// name the power may still take (`journal.11`). `data/` is flushed with
/// its id ([`id`]). Gives `data/#log/`.
///
/// # Errors
/// The disk's error.
pub fn make(disk: &dyn Disk, root: &Path) -> io::Result<PathBuf> {
    let data = root.join(DATA);
    let log = data.join(LOG);
    make_dir(disk, &data)?;
    make_dir(disk, &log)?;
    disk.sync_dir(root)?;
    Ok(log)
}

/// The root's id (`disk-incarnation.2`): `data/#id` as it is, or, in a root
/// with nothing in it yet, 16 random bytes made whole ([`make_file`]), the
/// first start's of several at once. `data/` is flushed whoever made it, as
/// [`make`] flushes the root.
///
/// # Errors
/// `dir-condemned` for an id file that does not hold 16 bytes, or is gone;
/// the disk's error.
pub fn id(disk: &dyn Disk, root: &Path, word: u64) -> Result<[u8; 16], Refused> {
    let data = root.join(DATA);
    let path = data.join(ID);
    let read = || found(disk.read_small(&path));
    let bytes = match read()? {
        Some(kept) => kept,
        // What is there came after the id, whoever made it meanwhile: with
        // none still, it was deleted, and each file here is the old id's.
        None if used(disk, &data)? => read()?.ok_or_else(|| {
            Refused::dir_condemned(format!(
                "the root's id file {} is not there, and what a server kept under it is: put it back from a backup \
                 taken with its servers stopped. Only where servers with folders of their own hold copies, {} may be \
                 deleted, which drops this folder's copy of every table",
                path.display(),
                data.display()
            ))
        })?,
        None => {
            let made = clock::random16()?;
            // Off, the id goes over the name, so two starts at once can each
            // keep their own.
            let over = rule!("disk-incarnation.2", false, off = true);
            match make_file(disk, &path, word, &made, over)? {
                Some(_) => made.to_vec(),
                None => disk.read_small(&path)?,
            }
        }
    };
    disk.sync_dir(&data)?;
    id_of(&path, &bytes)
}

/// Whether `data/` holds more than a first start makes before its id: a
/// start's file, a table's folder or a note.
fn used(disk: &dyn Disk, data: &Path) -> io::Result<bool> {
    let first = |n: &String| n == LOG || n.starts_with(ID);
    Ok(!disk.list(data)?.iter().all(first) || !disk.list(&data.join(LOG))?.is_empty())
}

/// An id file's 16 bytes.
fn id_of(path: &Path, bytes: &[u8]) -> Result<[u8; 16], Refused> {
    bytes
        .try_into()
        .map_err(|_| Refused::dir_condemned(format!("the root's id file {} does not hold 16 bytes", path.display())))
}

/// Raises this process's soft limit of open files to its hard one (2.2):
/// a start keeps a file open for each group it holds, past a soft limit's
/// usual 1,024 at 2,000 groups.
///
/// # Errors
/// The system's error.
pub fn raise_files() -> io::Result<()> {
    use nix::sys::resource::{getrlimit, setrlimit, Resource};
    let (soft, hard) = getrlimit(Resource::RLIMIT_NOFILE)?;
    if soft < hard {
        setrlimit(Resource::RLIMIT_NOFILE, hard, hard)?;
    }
    Ok(())
}

/// Makes this start's folder of `runs/`, `runs/<time>/`, named by `made`,
/// the time in its record (nanoseconds since 1970), so a reader finds the
/// start a recording is of. Nothing in it is flushed: a recording is safe
/// to lose.
///
/// # Errors
/// The disk's error.
pub fn run(disk: &dyn Disk, root: &Path, made: u64) -> io::Result<PathBuf> {
    let runs = root.join(RUNS);
    make_dir(disk, &runs)?;
    let folder = runs.join(made.to_string());
    disk.create_dir(&folder)?;
    Ok(folder)
}

/// The rows of every group of `table` under `root`, each group's as its
/// newest `start` names them, read through `disk` as a taker reads them,
/// with no hold made and nothing deleted; read again when a take came
/// meanwhile (DISK 2.11).
///
/// # Errors
/// The disk's; `InvalidData` for a `start` that does not read, a file it
/// names that is gone, or a log file boot would refuse.
pub fn read(disk: &dyn Disk, root: &Path, table: &str) -> io::Result<Vec<Row>> {
    crate::hold::read(disk, root, table)
}
