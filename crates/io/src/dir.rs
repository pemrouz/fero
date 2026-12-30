//! Opening a root for one server start (spec/DISK.md 2.1, 2.2): the lock,
//! the root's id, the start's word and record, and the files earlier starts
//! left in `data/#log/`: `dir-lease.2`, `.14` and `.17` to `.19`.
//!
//! The open, in order: refuse a root of the older tree, whose `e<k>/` and
//! `retired-<k>/` folders hold journal format 2 (`journal.17`), and a root
//! whose `project` names another project (`.19`), each before anything is
//! taken or made; refuse a network or synced `data/` (2.12); take the lock
//! and start the lease thread (`.2`: before anything in `data/` is read);
//! make `data/`, `data/#log/` and the root's id; draw the word and write the
//! record `#log/<word>` whole (a side name, a rename, the file and the
//! folder flushed), touched with the lock from then on; raise the soft
//! limit of open files to the hard one; then list the earlier starts, by
//! their records' epochs, and take the size of each of their files once.
//! A start makes only names that carry its word (`.14`) and rolls a file by
//! a new file and an unlink (`.18`).
//!
//! **The sizes taken once** (SHELL 2.4). A start the lock was taken from
//! while it hung may still write its files. Every read of an earlier
//! start's files in this start stops at the sizes the open took (`.17`),
//! and a later start ends each earlier one's lines where the next one's
//! begin (`journal.4`), so its late lines count for nothing.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rule::rule;

use crate::boot::Refusal;
use crate::clock;
use crate::disk::{found, Disk, Handle};
use crate::lease::{self, Dials, Error, Lease, Look, Me, OnLost, Record};
use crate::root::{self, word_name};
use crate::Refused;

/// What an open needs from its caller.
#[derive(Clone, Debug)]
pub struct Opts {
    /// The project the root belongs to (`project`, `dir-lease.19`).
    pub project: String,
    /// This server's address, which its record names (DISK 3).
    pub address: String,
    /// The lease's dials.
    pub dials: Dials,
}

/// An open root: this start's own files, and those earlier starts left.
#[derive(Debug)]
pub struct Opened {
    /// This start.
    pub life: Life,
    /// The earlier starts, in epoch order.
    pub retired: Vec<Retired>,
}

/// A log segment's chain number, from its name `<word>-<chain>`.
pub(crate) fn chain_of(name: &str, word: u64) -> Option<u64> {
    let rest = name.strip_prefix(&word_name(word))?.strip_prefix('-')?;
    rest.bytes().all(|b| b.is_ascii_digit()).then(|| rest.parse().ok()).flatten()
}

/// The log segments of start `word` in `folder`, in chain order.
pub(crate) fn segments(disk: &dyn Disk, folder: &Path, word: u64) -> io::Result<Vec<String>> {
    let mut found: Vec<(u64, String)> =
        disk.list(folder)?.into_iter().filter_map(|n| chain_of(&n, word).map(|c| (c, n))).collect();
    found.sort_unstable();
    Ok(found.into_iter().map(|(_, n)| n).collect())
}

/// The earlier starts in `log`, each its word and epoch, in epoch order,
/// and the names of each with their sizes as they stand now; `me` left
/// out. A start with no record that reads is gone (DISK 2.2): its names
/// are passed over.
fn earlier(disk: &dyn Disk, log: &Path, me: Option<u64>) -> Result<Vec<Start>, Error> {
    let names = found(disk.list(log))?.unwrap_or_default();
    let mut starts: BTreeMap<u64, (u64, BTreeMap<String, u64>)> = root::starts(disk, log, &names)?
        .into_iter()
        .filter(|(w, _)| Some(*w) != me)
        .map(|(w, r)| (w, (r.epoch, BTreeMap::new())))
        .collect();
    for name in names {
        let Some((_, sizes)) = root::word_of(&name).and_then(|w| starts.get_mut(&w)) else { continue };
        if let Some(n) = found(disk.size_of(&log.join(&name)))? {
            sizes.insert(name, n);
        }
    }
    let mut out: Vec<Start> = starts.into_iter().map(|(w, (epoch, sizes))| (w, epoch, sizes)).collect();
    out.sort_by_key(|(_, epoch, _)| *epoch);
    Ok(out)
}

/// An earlier start: its word, its epoch, and its names' sizes at the
/// open.
type Start = (u64, u64, BTreeMap<String, u64>);

/// A root of the older tree, whose folders `e<k>/` and `retired-<k>/` hold
/// journal format 2, is refused `dir-version`, naming a file of it, and
/// nothing in it is read or changed (DISK 3).
fn older(disk: &dyn Disk, dir: &Path) -> Result<(), Error> {
    for name in disk.list(dir)? {
        let k = name.strip_prefix("retired-").or_else(|| name.strip_prefix('e')).unwrap_or_default();
        if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) {
            let folder = dir.join(&name);
            let first = found(disk.list(&folder))?.and_then(|n| n.into_iter().next());
            let path = first.map_or_else(|| folder.clone(), |f| folder.join(f));
            return Err(Refusal::Version(path.display().to_string()).named().into());
        }
    }
    Ok(())
}

/// The project the root's `project` file names, if it has one that reads:
/// the name's bytes in hex, one line (SHAPES 6.1).
fn project_file(disk: &dyn Disk, dir: &Path) -> io::Result<Option<String>> {
    let Some(h) = found(disk.open_read(&dir.join("project")))? else { return Ok(None) };
    let bytes = disk.read_all(&h)?;
    let Some(hex) = bytes.strip_suffix(b"\n").filter(|h| h.len().is_multiple_of(2)) else { return Ok(None) };
    let name: Option<Vec<u8>> =
        hex.chunks(2).map(|d| core::str::from_utf8(d).ok().and_then(|d| u8::from_str_radix(d, 16).ok())).collect();
    Ok(name.and_then(|n| String::from_utf8(n).ok()))
}

/// Writes the root's `project` file, whole, and flushes it and the root: a
/// file there that does not read is left by a cut write, and goes first.
fn put_project(disk: &dyn Disk, dir: &Path, project: &str) -> io::Result<()> {
    let path = dir.join("project");
    found(disk.remove_file(&path))?;
    let mut line: String = project.bytes().map(|b| format!("{b:02x}")).collect();
    line.push('\n');
    let h = disk.create_new(&path)?;
    disk.write_all_at(&h, 0, line.as_bytes())?;
    disk.sync_all(&h)?;
    disk.sync_dir(dir)
}

/// Opens the root at `dir` for this process: see the module's page.
///
/// # Errors
/// `dir-held` when the root is held (`crate::lease::take`); `dir-version`
/// for the older tree; `config` for another project or a network file
/// system; the disk's error; `InvalidInput` for dials that do not hold
/// together (`crate::lease::Dials::check`), before any disk call.
pub fn open(disk: Arc<dyn Disk>, dir: &Path, opts: &Opts, on_lost: OnLost) -> Result<Opened, Error> {
    opts.dials.check()?;
    let d = &*disk;
    let me = Me::read(d)?;
    older(d, dir)?;
    // `dir-lease.19`: a root of another project is refused before its lock,
    // so nothing in it is taken or written. Off, it is opened.
    let kept = project_file(d, dir)?;
    if let Some(other) = kept.as_deref().filter(|p| *p != opts.project) {
        if rule!("dir-lease.19", true, off = false) {
            let why = format!("dir {}: it holds project {other:?}, not {:?}", dir.display(), opts.project);
            return Err(Refused::config(why).into());
        }
    }
    root::refuse_shared(d, dir)?;
    // `.2`'s off form reads the earlier starts before the lock is taken.
    let early = rule!("dir-lease.2", None, off = Some(earlier(d, &dir.join(root::DATA).join(root::LOG), None)?));
    let held = lease::take(d, dir, &me, opts.dials)?;
    let record = held.record().clone();
    let lease = Lease::start(Arc::clone(&disk), dir, held, opts.dials, on_lost)?;
    match after_the_lock(&disk, dir, opts, &record, &lease, early, kept.is_some()) {
        Ok((files, retired)) => Ok(Opened { life: Life { files, lease }, retired }),
        Err(e) => {
            // The open failed with the lock held: it goes, if still ours.
            let _ = lease.release();
            Err(e)
        }
    }
}

/// The open's steps after the lock is held and its lease thread runs:
/// this start's files, and the earlier starts'.
fn after_the_lock(
    disk: &Arc<dyn Disk>,
    dir: &Path,
    opts: &Opts,
    record: &Record,
    lease: &Lease,
    early: Option<Vec<Start>>,
    kept: bool,
) -> Result<(Files, Vec<Retired>), Error> {
    let d = &**disk;
    if !kept {
        rule!("dir-lease.19", {
            put_project(d, dir, &opts.project)?;
        });
    }
    let log = root::make(d, dir)?;
    let word = clock::word()?;
    let member = root::id(d, dir, word)?;
    // The record, whole before its name (DISK 2.2): written to a side
    // name, flushed, renamed, and the folder flushed.
    let side = log.join(format!("{}.new", word_name(word)));
    let h = d.create_new(&side)?;
    d.write_all_at(&h, 0, record.start_line(&opts.address).as_bytes())?;
    d.sync_all(&h)?;
    d.rename(&side, &log.join(word_name(word)))?;
    d.sync_dir(&log)?;
    lease.touch_also(h);
    root::raise_files()?;
    let runs = root::run(d, dir, record.made)?;
    let look = lease.look()?;
    let starts = match early {
        Some(s) => s,
        None => earlier(d, &log, Some(word))?,
    };
    let retired = starts
        .into_iter()
        .map(|(word, epoch, limits)| Retired { disk: Arc::clone(disk), word, epoch, path: log.clone(), limits })
        .collect();
    let (disk, root, epoch) = (Arc::clone(disk), dir.to_path_buf(), record.epoch);
    Ok((Files { disk, root, folder: log, runs, word, epoch, member, look }, retired))
}

/// This start: its word, the lock's epoch it holds, the root's id, its
/// folders, and the lease it holds the root by.
#[derive(Debug)]
pub struct Life {
    files: Files,
    lease: Lease,
}

impl Life {
    /// This start's word.
    #[must_use]
    pub const fn word(&self) -> u64 {
        self.files.word
    }

    /// The lock's epoch this start holds, which orders it among the root's
    /// starts.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.files.epoch
    }

    /// The root's id, written into every file this start makes.
    #[must_use]
    pub const fn member(&self) -> [u8; 16] {
        self.files.member
    }

    /// The folder of this start's files, `data/#log/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.files.folder
    }

    /// This start's recording folder, `runs/<time>/`.
    #[must_use]
    pub fn runs(&self) -> &Path {
        &self.files.runs
    }

    /// The lease this start holds the root by.
    #[must_use]
    pub const fn lease(&self) -> &Lease {
        &self.lease
    }

    /// Makes a new file of this start in `data/#log/`. Only a name that
    /// carries its word (`.14`); any other is refused before the disk is
    /// touched.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another word; the disk's error.
    pub fn create(&self, name: &str) -> io::Result<Handle> {
        self.files.create(name)
    }

    /// This start's files for another thread (the journal's, the segment
    /// maker's): it makes and names only files that carry its word.
    #[must_use]
    pub fn files(&self) -> Files {
        self.files.clone()
    }

    /// A look at the lock for another thread ([`Lease::look`]).
    #[must_use]
    pub fn look(&self) -> Look {
        self.files.look.clone()
    }

    /// Rolls the file `old` of this start to its first `keep` bytes: a new
    /// file `new` with them, flushed, the folder flushed, then `old`
    /// removed (`.18`). A reader of `old` keeps reading it whole.
    ///
    /// # Errors
    /// As [`Life::create`]; the disk's error.
    pub fn roll(&self, old: &str, new: &str, keep: u64) -> io::Result<Handle> {
        rule!("dir-lease.18", self.roll_by_new_file(old, new, keep), off = self.cut_in_place(old, keep))
    }

    fn roll_by_new_file(&self, old: &str, new: &str, keep: u64) -> io::Result<Handle> {
        let (d, folder) = (&*self.files.disk, &self.files.folder);
        let src = d.open_read(&folder.join(old))?;
        let mut bytes = d.read_all(&src)?;
        bytes.truncate(usize::try_from(keep).unwrap_or(usize::MAX));
        let h = self.create(new)?;
        d.write_all_at(&h, 0, &bytes)?;
        d.sync_data(&h)?;
        d.sync_dir(folder)?;
        d.remove_file(&folder.join(old))?;
        d.sync_dir(folder)?;
        Ok(h)
    }

    /// `.18`'s off form: the file cut short in place.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn cut_in_place(&self, old: &str, keep: u64) -> io::Result<Handle> {
        let h = self.files.disk.open_write(&self.files.folder.join(old))?;
        self.files.disk.cut(&h, keep)?;
        Ok(h)
    }

    /// Ends this start's hold on the root: the lease thread stops and the
    /// lock goes, if its record is still this start's (`.12`).
    ///
    /// # Errors
    /// The disk's error.
    pub fn release(self) -> io::Result<bool> {
        self.lease.release()
    }
}

/// This start's files, as a thread other than the open's holds them: it
/// makes, renames and flushes only names that carry its word (`.14`), and
/// makes its recording's files in `runs/<time>/`.
#[derive(Clone, Debug)]
pub struct Files {
    disk: Arc<dyn Disk>,
    root: PathBuf,
    folder: PathBuf,
    runs: PathBuf,
    word: u64,
    epoch: u64,
    member: [u8; 16],
    look: Look,
}

impl Files {
    /// This start's word.
    #[must_use]
    pub const fn word(&self) -> u64 {
        self.word
    }

    /// The lock's epoch this start holds.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The root's id.
    #[must_use]
    pub const fn member(&self) -> [u8; 16] {
        self.member
    }

    /// The folder, `data/#log/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The disk.
    #[must_use]
    pub fn disk(&self) -> &dyn Disk {
        &*self.disk
    }

    /// The name of this start's file of `kind`: `<word>-<kind>`.
    #[must_use]
    pub fn name(&self, kind: &str) -> String {
        format!("{}-{kind}", word_name(self.word))
    }

    /// Whether a name is one this start may make: it carries the word.
    fn own(&self, name: &str) -> io::Result<()> {
        if !rule!("dir-lease.14", root::word_of(name) == Some(self.word), off = true) || name.contains('/') {
            let why = format!("{name} does not carry this start's word, {}", word_name(self.word));
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        Ok(())
    }

    /// Makes a new file of this start (`.14`, as [`Life::create`]).
    ///
    /// # Errors
    /// `InvalidInput` for a name of another word; the disk's error.
    pub fn create(&self, name: &str) -> io::Result<Handle> {
        self.own(name)?;
        self.disk.create_new(&self.folder.join(name))
    }

    /// Makes a new file of this start's recording, `runs/<time>/<name>`.
    ///
    /// # Errors
    /// `InvalidInput` for a name with a `/`; the disk's error.
    pub fn create_run(&self, name: &str) -> io::Result<Handle> {
        self.disk.create_new(&self.run(name)?)
    }

    /// Removes a file of this start's recording.
    ///
    /// # Errors
    /// `InvalidInput` for a name with a `/`; the disk's error.
    pub fn remove_run(&self, name: &str) -> io::Result<()> {
        self.disk.remove_file(&self.run(name)?)
    }

    fn run(&self, name: &str) -> io::Result<PathBuf> {
        match name.contains('/') {
            true => Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name} is no name of a folder"))),
            false => Ok(self.runs.join(name)),
        }
    }

    /// This start's recording folder, `runs/<time>/`.
    #[must_use]
    pub fn runs(&self) -> &Path {
        &self.runs
    }

    /// Renames one of this start's files to another name of this start.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another word; the disk's error.
    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.own(from)?;
        self.own(to)?;
        self.disk.rename(&self.folder.join(from), &self.folder.join(to))
    }

    /// Removes one of this start's files (`.14`, as its make).
    ///
    /// # Errors
    /// `InvalidInput` for a name of another word; the disk's error.
    pub fn remove(&self, name: &str) -> io::Result<()> {
        self.own(name)?;
        self.disk.remove_file(&self.folder.join(name))
    }

    /// Condemns the root after a failed write or flush (`journal.12`, SHELL
    /// 2.14): `<word>-condemned` made, flushed and the folder flushed, if
    /// it can be. Gives the stop's sentence, `why` first. A start the root
    /// was taken from makes no mark: its files count for nothing past the
    /// sizes its taker took, and its mark would refuse the root to every
    /// start after.
    #[must_use]
    pub fn condemn(&self, why: &str) -> String {
        if !self.look.lost() {
            if let Ok(h) = self.create(&self.name("condemned")) {
                let _ = self.disk.sync_all(&h);
                let _ = self.sync();
            }
        }
        format!("{why}; the dir {} is condemned", self.root.display())
    }

    /// The stop once the lock no longer names this start's file: `so` says
    /// what is not done for it.
    #[must_use]
    pub fn taken(&self, so: &str) -> Refused {
        let folder = self.folder.display();
        Refused::dir_held(format!(
            "the dir of {folder} was taken over: its lock no longer names this life's file, so {so}"
        ))
    }

    /// Flushes the folder's names.
    ///
    /// # Errors
    /// The disk's error.
    pub fn sync(&self) -> io::Result<()> {
        self.disk.sync_dir(&self.folder)
    }

    /// This start's names in the folder, sorted.
    ///
    /// # Errors
    /// The disk's error.
    pub fn list(&self) -> io::Result<Vec<String>> {
        Ok(self.disk.list(&self.folder)?.into_iter().filter(|n| root::word_of(n) == Some(self.word)).collect())
    }

    /// Opens one of this start's files to read only.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another word or with a `/`; the disk's
    /// error.
    pub fn open_read(&self, name: &str) -> io::Result<Handle> {
        self.own(name)?;
        self.disk.open_read(&self.folder.join(name))
    }
}

/// An earlier start's files, read only: never written, and never read past
/// the sizes the open took once (`.17`).
#[derive(Debug)]
pub struct Retired {
    disk: Arc<dyn Disk>,
    word: u64,
    epoch: u64,
    path: PathBuf,
    /// How far each file may be read: its size at the open.
    limits: BTreeMap<String, u64>,
}

/// A file of an earlier start, open to read.
#[derive(Debug)]
pub struct RetiredFile {
    name: String,
    handle: Handle,
}

impl Retired {
    /// Its word.
    #[must_use]
    pub const fn word(&self) -> u64 {
        self.word
    }

    /// The lock's epoch it held.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Where its files are, `data/#log/`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its names as the open found them, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.limits.keys().cloned().collect()
    }

    /// Opens one of its files, to read only. A name with a `/` in it, which
    /// could reach out of the folder, and a name that does not carry its
    /// word are refused before the disk is touched.
    ///
    /// # Errors
    /// `InvalidInput` for such a name; else the disk's error.
    pub fn open(&self, name: &str) -> io::Result<RetiredFile> {
        if name.contains('/') || root::word_of(name) != Some(self.word) {
            let why = format!("{name} is not a file of the server start {}", word_name(self.word));
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        Ok(RetiredFile { name: name.to_string(), handle: self.disk.open_read(&self.path.join(name))? })
    }

    /// How far a file may be read: its size at the open; nothing, for a
    /// file made after the open took the sizes.
    #[must_use]
    pub fn limit_of(&self, f: &RetiredFile) -> u64 {
        self.limits.get(&f.name).copied().unwrap_or(0)
    }

    /// Flushes a file through its read-only handle (`fdatasync` needs only
    /// an open file): boot flushes each segment it read before it hands out
    /// a row (SHELL 2.5 step 3).
    ///
    /// # Errors
    /// The disk's error.
    pub fn flush(&self, f: &RetiredFile) -> io::Result<()> {
        self.disk.sync_data(&f.handle)
    }

    /// Reads at `at` into `buf`, never past the file's limit; gives how
    /// many bytes it read, 0 at the limit or the end.
    ///
    /// # Errors
    /// The disk's error.
    pub fn read_at(&self, f: &RetiredFile, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        let limit = rule!("dir-lease.17", Some(self.limit_of(f)), off = None);
        let Some(limit) = limit else { return self.disk.read_at(&f.handle, at, buf) };
        let room = usize::try_from(limit.saturating_sub(at)).unwrap_or(usize::MAX);
        match buf.get_mut(..room.min(buf.len())) {
            Some(b) if !b.is_empty() => self.disk.read_at(&f.handle, at, b),
            _ => Ok(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u64 = 0x0123_4567_89ab_cdef;

    #[test]
    fn a_name_carries_its_word() {
        for good in ["0123456789abcdef", "0123456789abcdef-7", "0123456789abcdef-spare-1", "0123456789abcdef-reserve"] {
            assert_eq!(root::word_of(good), Some(W), "{good}");
        }
        for bad in ["0123456789abcdee-7", "0123456789abcdef7", "0123456789abcde-7", "x0123456789abcdef", "hold-1"] {
            assert_ne!(root::word_of(bad), Some(W), "{bad}");
        }
        assert_eq!(root::word_of("0123456789ABCDEF"), None);
        assert_eq!(root::word_of("0123456789abcdef.new"), None);
    }

    #[test]
    fn a_segment_name_gives_its_chain() {
        assert_eq!(chain_of("0123456789abcdef-170", W), Some(170));
        assert_eq!(chain_of("0123456789abcdee-170", W), None);
        assert_eq!(chain_of("0123456789abcdef-spare-1", W), None);
        assert_eq!(chain_of("0123456789abcdef-", W), None);
        assert_eq!(chain_of("0123456789abcdef", W), None);
    }
}
