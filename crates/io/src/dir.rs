//! Opening a root for one server start (spec/DISK.md 2.1, 2.2): the
//! root's id, the start's word and record, and its files in `data/#log/`:
//! `.14`, `.18` and `.19` of `dir-lease`.
//!
//! The open, in order: refuse a root of the older tree, whose `e<k>/` and
//! `retired-<k>/` folders hold journal format 2 (`journal.17`), and a root
//! whose `project` names another project (`.19`), each before anything is
//! made; refuse a network or synced `data/` (2.12); make `data/`,
//! `data/#log/` and the root's id; draw the word and write the record
//! `#log/<word>` whole (a side name, a rename, the file and the folder
//! flushed), then start the lease thread that touches it; raise the soft
//! limit of open files to the hard one. Nothing of another start is read
//! here: a table is read by its take (`hold.rs`). A start makes only names
//! that carry its word (`.14`) and rolls a file by a new file and an
//! unlink (`.18`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rule::rule;

use crate::disk::{found, Disk, Handle};
use crate::lease::{Dials, Error, Lease, Look, Me, OnLost, Record};
use crate::read::Refusal;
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

/// Opens the root at `dir` for this process: see the module's page.
///
/// # Errors
/// `dir-version` for the older tree; `config` for another project or a
/// network file system; the disk's error; `InvalidInput` for dials that do
/// not hold together (`crate::lease::Dials::check`), before any disk call.
pub fn open(disk: Arc<dyn Disk>, dir: &Path, opts: &Opts, on_lost: OnLost) -> Result<Life, Error> {
    opts.dials.check()?;
    let d = &*disk;
    let me = Me::read(d)?;
    older(d, dir)?;
    // `dir-lease.19`: a root of another project is refused before anything
    // in it is made or written. Off, it is opened.
    let ours = |kept: Option<String>| {
        if rule!("dir-lease.19", kept.as_deref() == Some(&*opts.project), off = true) {
            return Ok(());
        }
        let held = kept.map_or_else(|| "a project file that does not read".into(), |k| format!("project {k:?}"));
        Err(Refused::config(format!("dir {}: it holds {held}, not {:?}", dir.display(), opts.project)))
    };
    let kept = project_file(d, dir)?;
    let none = kept.is_none();
    if !none {
        ours(kept)?;
    }
    root::refuse_shared(d, dir)?;
    let word = crate::clock::word()?;
    if none {
        rule!("dir-lease.19", {
            let hex: String = opts.project.bytes().map(|b| format!("{b:02x}")).collect();
            // Another start at the same moment may make it first.
            if root::make_file(d, &dir.join("project"), word, format!("{hex}\n").as_bytes(), false)?.is_none() {
                ours(project_file(d, dir)?)?;
            }
        });
    }
    let log = root::make(d, dir)?;
    let member = root::id(d, dir, word)?;
    // The record, whole before its name (DISK 2.2): written to a side
    // name, flushed, renamed, and the folder flushed.
    let record = Record::now(&me);
    let path = log.join(word_name(word));
    let side = log.join(format!("{}.new", word_name(word)));
    let h = d.create_new(&side)?;
    d.write_all_at(&h, 0, record.start_line(&opts.address).as_bytes())?;
    d.sync_all(&h)?;
    d.rename(&side, &path)?;
    let made = record.made;
    let started = d
        .sync_dir(&log)
        .and_then(|()| Lease::start(Arc::clone(&disk), (path.clone(), record, h), &opts.address, opts.dials, on_lost));
    let lease = match started {
        Ok(l) => l,
        Err(e) => {
            // A start that never ran leaves no record behind.
            if found(d.remove_file(&path)).is_ok() {
                let _ = d.sync_dir(&log);
            }
            return Err(e.into());
        }
    };
    let files = (|| -> io::Result<Files> {
        root::raise_files()?;
        let runs = root::run(d, dir, made)?;
        let look = lease.look()?;
        Ok(Files { disk: Arc::clone(&disk), root: dir.to_path_buf(), folder: log, runs, word, member, look })
    })();
    match files {
        Ok(files) => Ok(Life { files, lease }),
        Err(e) => {
            let _ = lease.release();
            Err(e.into())
        }
    }
}

/// This start: its word, the root's id, its folders, and its record's
/// lease.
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

    /// This start's record's lease.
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

    /// Ends this start: the lease thread stops and the record goes, if its
    /// name still names this start's file (DISK 2.6: after every let-go
    /// line).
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
    member: [u8; 16],
    look: Look,
}

impl Files {
    /// This start's word.
    #[must_use]
    pub const fn word(&self) -> u64 {
        self.word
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

    /// Whether this start's record is gone or another's ([`Look::lost`]).
    #[must_use]
    pub fn lost(&self) -> bool {
        self.look.lost()
    }

    /// Condemns the root after a failed write or flush (`journal.12`, SHELL
    /// 2.14): `<word>-condemned` made, flushed and the folder flushed, if
    /// it can be. Gives the stop's sentence, `why` first. A start whose
    /// record is gone or another's makes no mark.
    #[must_use]
    pub fn condemn(&self, why: &str) -> String {
        if !self.lost() {
            if let Ok(h) = self.create(&self.name("condemned")) {
                let _ = self.disk.sync_all(&h);
                let _ = self.sync();
            }
        }
        format!("{why}; the dir {} is condemned", self.root.display())
    }

    /// The stop once the record no longer names this start's file: `so`
    /// says what is not done for it.
    #[must_use]
    pub fn taken(&self, so: &str) -> Refused {
        self.gone("the record of this server start", so)
    }

    /// The same for `what`, one of this start's files, as its log file.
    #[must_use]
    pub fn gone(&self, what: &str, so: &str) -> Refused {
        Refused::dir_held(format!("{what} in {} no longer names its file, so {so}", self.folder.display()))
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
