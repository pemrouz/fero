//! Opening a dir: the lock, a new epoch, the old folder retired, the boot
//! record, and a life's own files: `dir-lease.2` and `.14` to `.18`
//! (spec/SHELL.md 2.4 and 2.5).
//!
//! The open, in order: refuse a dir whose `project` names another
//! project (`.19`); take the lock and start the lease thread (`.2`:
//! before any boot record is read); rename each live folder `e<k>/` to
//! `retired-<k>/` (`.15`) and flush the dir; take the size of each file of
//! each retired folder, once; read the member id, and refuse a dir whose
//! newest boot record names another project or another peer id, the dir
//! of another address (HEAL 2.4); work out the bound (the
//! renamed folder's journal segments, their sizes then summed in chain
//! order); make `e<E>/`; write and flush `boot-<E>`, then flush `e<E>/` and
//! the dir (`.16`); only then hand out the retired folders, each read only,
//! never past its bound (`.17`) nor past the sizes taken once. A life makes
//! only names of its own epoch (`.14`) and rolls a file by a new file and
//! an unlink (`.18`).
//!
//! **The sizes taken once** (SHELL 2.4). A paused holder may still grow a
//! file of its folder after the rename. Every read of a retired folder in
//! this life stops at the sizes the open took right after its renames, and
//! the bound is shared over those same sizes, so a segment's share never
//! moves within a life. A folder no boot record names is bounded so too;
//! across lives its end is the chain's (SHELL 2.5). A segment's size never
//! changes once it is named, since it is made at full size first
//! (`journal.18`).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rule::rule;
use wire::boot::{self, Boot};
use wire::file::Header;
use wire::{journal, Reader};

use crate::clock;
use crate::disk::{found, Disk, Handle};
use crate::lease::{self, Dials, Error, Lease, Look, Me, OnLost};
use crate::Refused;

/// What an open needs from its caller.
#[derive(Clone, Debug)]
pub struct Opts {
    /// The project the dir belongs to (the boot record's field 1).
    pub project: String,
    /// This server's member name (SHAPES 7.3 `HELLO` field 5). With the
    /// dir's disk id it makes the boot record's peer id (field 4), as
    /// SHAPES 2 draws a peer id.
    pub name: [u8; 16],
    /// The lease's dials.
    pub dials: Dials,
}

/// An open dir: this life's own files, and the folders earlier lives left.
#[derive(Debug)]
pub struct Opened {
    /// This life.
    pub life: Life,
    /// The retired folders, in epoch order.
    pub retired: Vec<Retired>,
}

/// A journal segment's chain number, from its name in the folder of epoch
/// `k` (`journal-<k>-<chain>`).
pub(crate) fn chain_of(name: &str, k: u64) -> Option<u64> {
    name.strip_prefix(&format!("journal-{k}-"))?.parse().ok()
}

/// The journal segments of the folder of epoch `k`, in chain order.
pub(crate) fn segments(disk: &dyn Disk, folder: &Path, k: u64) -> io::Result<Vec<String>> {
    let mut found: Vec<(u64, String)> =
        disk.list(folder)?.into_iter().filter_map(|n| chain_of(&n, k).map(|c| (c, n))).collect();
    found.sort_unstable();
    Ok(found.into_iter().map(|(_, n)| n).collect())
}

/// The folders of earlier lives: `retired-<k>/`, and `e<k>/` with k below
/// `below`, by epoch.
fn folders(disk: &dyn Disk, dir: &Path, below: u64) -> io::Result<Vec<(u64, PathBuf)>> {
    let mut out = Vec::new();
    for name in disk.list(dir)? {
        let k = match name.strip_prefix("retired-") {
            Some(k) => k.parse().ok(),
            None => name.strip_prefix('e').and_then(|k| k.parse().ok()).filter(|&k| k < below),
        };
        if let Some(k) = k {
            out.push((k, dir.join(name)));
        }
    }
    out.sort();
    Ok(out)
}

/// A whole file's bytes, read through a handle opened to read only.
fn read_file(disk: &dyn Disk, path: &Path) -> io::Result<Vec<u8>> {
    disk.read_all(&disk.open_read(path)?)
}

/// The files of the folder of epoch `k` whose names carry its epoch, with
/// their sizes as they stand now. The open takes them once, right after
/// its renames.
fn sizes(disk: &dyn Disk, folder: &Path, k: u64) -> io::Result<Vec<(String, u64)>> {
    let mut out = Vec::new();
    for name in disk.list(folder)? {
        if !carries(&name, k) {
            continue;
        }
        if let Some(n) = found(disk.size_of(&folder.join(&name)))? {
            out.push((name, n));
        }
    }
    Ok(out)
}

/// A boot record as read: SHAPES 6.2's fields, the project owned.
struct Booted {
    header: Header,
    retired: u64,
    end: u64,
    project: String,
    peer: u64,
}

/// The boot record of the folder of epoch `k`, if it has one that reads.
fn boot_in(disk: &dyn Disk, folder: &Path, k: u64) -> io::Result<Option<Booted>> {
    let Some(bytes) = found(read_file(disk, &folder.join(format!("boot-{k}"))))? else { return Ok(None) };
    Ok(boot::read(&bytes).ok().map(|b| Booted {
        header: b.header,
        retired: b.retired,
        end: b.end,
        project: b.project.to_string(),
        peer: b.peer,
    }))
}

/// The project the dir's `project` file names, if it has one that reads:
/// the name's bytes in hex, one line (SHAPES 6.1).
fn project_file(disk: &dyn Disk, dir: &Path) -> io::Result<Option<String>> {
    let Some(bytes) = found(read_file(disk, &dir.join("project")))? else { return Ok(None) };
    let Some(hex) = bytes.strip_suffix(b"\n").filter(|h| h.len().is_multiple_of(2)) else { return Ok(None) };
    let name: Option<Vec<u8>> =
        hex.chunks(2).map(|d| core::str::from_utf8(d).ok().and_then(|d| u8::from_str_radix(d, 16).ok())).collect();
    Ok(name.and_then(|n| String::from_utf8(n).ok()))
}

/// Writes the dir's `project` file, whole, and flushes it and the dir: a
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

/// The refusal of a dir of another project, naming both (`dir-lease.19`).
fn other_project(dir: &Path, other: &str, opts: &Opts) -> Error {
    let why = format!("dir {}: it holds project {other:?}, not {:?}", dir.display(), opts.project);
    Refused::config(why).into()
}

/// The project and the peer id the newest boot record that reads names, if
/// one does.
fn last_boot(disk: &dyn Disk, dir: &Path) -> io::Result<Option<(String, u64)>> {
    for (k, folder) in folders(disk, dir, u64::MAX)?.iter().rev() {
        if let Some(b) = boot_in(disk, folder, *k)? {
            return Ok(Some((b.project, b.peer)));
        }
    }
    Ok(None)
}

/// A dir that was another address's (HEAL 2.4, "The config").
fn other_address(dir: &Path) -> Error {
    let why = format!(
        "dir {}: it was the dir of another address of this project, and its copies name that address's peer: start it at the address it had",
        dir.display()
    );
    Refused::config(why).into()
}

/// The dir's member id (SHAPES 6.2 field 6): from the newest folder's boot
/// record that reads, else from the newest journal segment's header that
/// reads, else 16 bytes drawn, since no row was ever written.
fn member_of(disk: &dyn Disk, dir: &Path) -> io::Result<[u8; 16]> {
    let found = folders(disk, dir, u64::MAX)?;
    for (k, folder) in found.iter().rev() {
        if let Some(b) = boot_in(disk, folder, *k)? {
            return Ok(b.header.member);
        }
    }
    for (k, folder) in found.iter().rev() {
        for name in segments(disk, folder, *k)?.iter().rev() {
            let h = disk.open_read(&folder.join(name))?;
            let mut head = vec![0u8; usize::try_from(wire::file::HEADER).unwrap_or(36)];
            let n = disk.read_at(&h, 0, &mut head)?;
            let head = head.get(..n).unwrap_or_default();
            if let Ok(h) = Reader::new(head).file_header(journal::FILE_KIND, journal::VERSION) {
                return Ok(h.member);
            }
        }
    }
    clock::random16()
}

/// Opens the dir at `dir` for this process: see the module's page.
///
/// # Errors
/// `dir-held` when the dir is held (`crate::lease::take`); the disk's error;
/// `InvalidInput` for dials that do not hold together
/// (`crate::lease::Dials::check`), before any disk call.
pub fn open(disk: Arc<dyn Disk>, dir: &Path, opts: &Opts, on_lost: OnLost) -> Result<Opened, Error> {
    opts.dials.check()?;
    let d = &*disk;
    let me = Me::read(d)?;
    // `dir-lease.19`: a dir of another project is refused before its lock,
    // so nothing in it is taken, renamed or written. Off, it is opened.
    let kept = project_file(d, dir)?;
    if let Some(other) = kept.as_deref().filter(|p| *p != opts.project) {
        if rule!("dir-lease.19", true, off = false) {
            return Err(other_project(dir, other, opts));
        }
    }
    // `.2`'s off form reads the boot record before the lock is taken.
    let early = rule!("dir-lease.2", None, off = Some(member_of(d, dir)?));
    let held = lease::take(d, dir, &me, opts.dials)?;
    let epoch = held.record().epoch;
    let lease = Lease::start(Arc::clone(&disk), dir, held, opts.dials, on_lost)?;
    match after_the_lock(&disk, dir, opts, epoch, early, kept.is_some()) {
        Ok((folder, member, retired)) => Ok(Opened { life: Life { disk, folder, epoch, member, lease }, retired }),
        Err(e) => {
            // The open failed with the lock held: it goes, if still ours.
            let _ = lease.release();
            Err(e)
        }
    }
}

/// The open's steps after the lock is held and its lease thread runs.
fn after_the_lock(
    disk: &Arc<dyn Disk>,
    dir: &Path,
    opts: &Opts,
    epoch: u64,
    early: Option<[u8; 16]>,
    kept: bool,
) -> Result<(PathBuf, [u8; 16], Vec<Retired>), Error> {
    let d = &**disk;
    // `.15`: each live folder renamed before anything in it is read.
    let mut renamed = 0;
    for (k, folder) in folders(d, dir, epoch)? {
        if folder.file_name().is_some_and(|n| n.to_string_lossy().starts_with('e')) {
            rule!("dir-lease.15", {
                d.rename(&folder, &dir.join(format!("retired-{k}")))?;
            });
            renamed = renamed.max(k);
        }
    }
    d.sync_dir(dir)?;
    // The sizes, taken once, before anything else in the folders is read.
    let mut found = Vec::new();
    for (k, f) in folders(d, dir, epoch)? {
        let s = sizes(d, &f, k)?;
        found.push((k, f, s));
    }

    let member = match early {
        Some(m) => m,
        None => member_of(d, dir)?,
    };
    // `dir-lease.19`, in a dir with no `project`: one whose newest boot
    // record names another project is refused, naming both, before this
    // open writes a thing of its own. Off, it is opened as this project's.
    let last = last_boot(d, dir)?;
    if let Some((other, _)) = last.as_ref().filter(|(p, _)| *p != opts.project) {
        if rule!("dir-lease.19", true, off = false) {
            return Err(other_project(dir, other, opts));
        }
    }
    let peer = kernel::members::peer_id(&opts.name, &member);
    if peer == 0 {
        // SHAPES 2: Raft takes a peer id of 0 for none (one chance in 2^64).
        let why = format!("dir {}: its disk id and this member name make a peer id of 0", dir.display());
        return Err(Refused::config(why).into());
    }
    // HEAL 2.4, "The config": the same disk under another peer id is the
    // dir of another address, whose copies' configs name the old peer.
    if last.is_some_and(|(p, was)| p == opts.project && was != peer) {
        return Err(other_address(dir));
    }
    // The bound: the renamed folder's segments, their sizes at the rename
    // laid end to end.
    let end = found
        .iter()
        .filter(|(k, ..)| renamed > 0 && *k == renamed)
        .flat_map(|(k, _, s)| s.iter().filter(|(n, _)| chain_of(n, *k).is_some()))
        .map(|(_, size)| size)
        .sum();

    if !kept {
        rule!("dir-lease.19", {
            put_project(d, dir, &opts.project)?;
        });
    }
    let folder = dir.join(format!("e{epoch}"));
    d.create_dir(&folder)?;
    let mut bytes = Vec::new();
    let header = Header { epoch, member };
    boot::put_boot(&mut bytes, &Boot { header, project: &opts.project, retired: renamed, end, peer });
    let h = d.create_new(&folder.join(format!("boot-{epoch}")))?;
    d.write_all_at(&h, 0, &bytes)?;
    rule!("dir-lease.16", {
        d.sync_all(&h)?;
        d.sync_dir(&folder)?;
        d.sync_dir(dir)?;
    });

    // Each folder's bound: the boot record that names it.
    let mut bounds = BTreeMap::new();
    if renamed > 0 {
        bounds.insert(renamed, end);
    }
    for (k, f, _) in &found {
        if let Some(Booted { retired: named, end, .. }) = boot_in(d, f, *k)? {
            if named > 0 {
                bounds.entry(named).or_insert(end);
            }
        }
    }
    let retired =
        found.into_iter().map(|(k, f, s)| Retired::new(Arc::clone(disk), k, f, bounds.get(&k).copied(), &s)).collect();
    Ok((folder, member, retired))
}

/// This life: its epoch, its folder `e<E>/`, the dir's member id, and the
/// lease it holds the dir by.
#[derive(Debug)]
pub struct Life {
    disk: Arc<dyn Disk>,
    folder: PathBuf,
    epoch: u64,
    member: [u8; 16],
    lease: Lease,
}

/// Whether a file name carries epoch `e`: `<kind>-<e>` or `<kind>-<e>-<n>`,
/// or a resource id file's `resource-<name hash>-<e>` (SHAPES 6.1).
fn carries(name: &str, e: u64) -> bool {
    if let Some((hash, epoch)) = name.strip_prefix("resource-").and_then(|n| n.split_once('-')) {
        return hash.len() == 32 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && epoch == e.to_string();
    }
    let mut parts = name.split('-');
    let kind = parts.next().unwrap_or_default();
    !kind.is_empty() && parts.next() == Some(&e.to_string()) && parts.all(|p| p.parse::<u64>().is_ok())
}

impl Life {
    /// This life's epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The dir's member id, written into every file this life makes.
    #[must_use]
    pub const fn member(&self) -> [u8; 16] {
        self.member
    }

    /// This life's folder, `e<epoch>/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The lease this life holds the dir by.
    #[must_use]
    pub const fn lease(&self) -> &Lease {
        &self.lease
    }

    /// Makes a new file in this life's folder. Only a name that carries
    /// this life's epoch (`.14`); any other is refused before the disk is
    /// touched.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another epoch; the disk's error.
    pub fn create(&self, name: &str) -> io::Result<Handle> {
        self.files().create(name)
    }

    /// This life's folder for another thread (the journal's, the segment
    /// maker's): it makes and names only files of this life's epoch.
    #[must_use]
    pub fn files(&self) -> Files {
        Files { disk: Arc::clone(&self.disk), folder: self.folder.clone(), epoch: self.epoch, member: self.member }
    }

    /// A look at the lock for another thread ([`Lease::look`]).
    ///
    /// # Errors
    /// The disk's error.
    pub fn look(&self) -> io::Result<Look> {
        self.lease.look()
    }

    /// Rolls the file `old` of this folder to its first `keep` bytes: a new
    /// file `new` with them, flushed, the folder flushed, then `old`
    /// removed (`.18`). A reader of `old` keeps reading it whole.
    ///
    /// # Errors
    /// As [`Life::create`]; the disk's error.
    pub fn roll(&self, old: &str, new: &str, keep: u64) -> io::Result<Handle> {
        rule!("dir-lease.18", self.roll_by_new_file(old, new, keep), off = self.cut_in_place(old, keep))
    }

    fn roll_by_new_file(&self, old: &str, new: &str, keep: u64) -> io::Result<Handle> {
        let d = &*self.disk;
        let src = d.open_read(&self.folder.join(old))?;
        let mut bytes = d.read_all(&src)?;
        bytes.truncate(usize::try_from(keep).unwrap_or(usize::MAX));
        let h = self.create(new)?;
        d.write_all_at(&h, 0, &bytes)?;
        d.sync_data(&h)?;
        d.sync_dir(&self.folder)?;
        d.remove_file(&self.folder.join(old))?;
        d.sync_dir(&self.folder)?;
        Ok(h)
    }

    /// `.18`'s off form: the file cut short in place.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    fn cut_in_place(&self, old: &str, keep: u64) -> io::Result<Handle> {
        let h = self.disk.open_write(&self.folder.join(old))?;
        self.disk.cut(&h, keep)?;
        Ok(h)
    }

    /// Ends this life's hold on the dir: the lease thread stops and the
    /// lock goes, if its record is still this life's (`.12`).
    ///
    /// # Errors
    /// The disk's error.
    pub fn release(self) -> io::Result<bool> {
        self.lease.release()
    }
}

/// This life's folder, as a thread other than the open's holds it: it
/// makes, renames and flushes only names that carry this life's epoch
/// (`.14`).
#[derive(Clone, Debug)]
pub struct Files {
    disk: Arc<dyn Disk>,
    folder: PathBuf,
    epoch: u64,
    member: [u8; 16],
}

impl Files {
    /// This life's epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The dir's member id.
    #[must_use]
    pub const fn member(&self) -> [u8; 16] {
        self.member
    }

    /// The folder, `e<epoch>/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The disk.
    #[must_use]
    pub fn disk(&self) -> &dyn Disk {
        &*self.disk
    }

    /// Whether a name is one this life may make: it carries the epoch.
    fn own(&self, name: &str) -> io::Result<()> {
        if !rule!("dir-lease.14", carries(name, self.epoch), off = true) {
            let why = format!("{name} does not carry this life's epoch, {}", self.epoch);
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        Ok(())
    }

    /// Makes a new file in this life's folder (`.14`, as [`Life::create`]).
    ///
    /// # Errors
    /// `InvalidInput` for a name of another epoch; the disk's error.
    pub fn create(&self, name: &str) -> io::Result<Handle> {
        self.own(name)?;
        self.disk.create_new(&self.folder.join(name))
    }

    /// Renames one of this life's files to another name of this life.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another epoch; the disk's error.
    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.own(from)?;
        self.own(to)?;
        self.disk.rename(&self.folder.join(from), &self.folder.join(to))
    }

    /// Removes one of this life's files (`.14`, as its make).
    ///
    /// # Errors
    /// `InvalidInput` for a name of another epoch; the disk's error.
    pub fn remove(&self, name: &str) -> io::Result<()> {
        self.own(name)?;
        self.disk.remove_file(&self.folder.join(name))
    }

    /// Condemns the dir after a failed write or flush (`journal.12`, SHELL
    /// 2.14): `condemned-<E>` made, flushed and the folder flushed, if it
    /// can be. Gives the stop's sentence, `why` first.
    #[must_use]
    pub fn condemn(&self, why: &str) -> String {
        if let Ok(h) = self.create(&format!("condemned-{}", self.epoch)) {
            let _ = self.disk.sync_all(&h);
            let _ = self.sync();
        }
        format!("{why}; the dir {} is condemned", self.folder.display())
    }

    /// The stop once the lock no longer names this life's file: `so` says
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

    /// The names in the folder, sorted.
    ///
    /// # Errors
    /// The disk's error.
    pub fn list(&self) -> io::Result<Vec<String>> {
        self.disk.list(&self.folder)
    }

    /// Opens one of this life's files to read only.
    ///
    /// # Errors
    /// `InvalidInput` for a name of another epoch or with a `/`; the
    /// disk's error.
    pub fn open_read(&self, name: &str) -> io::Result<Handle> {
        if name.contains('/') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name} is no name of a folder")));
        }
        self.own(name)?;
        self.disk.open_read(&self.folder.join(name))
    }
}

/// An earlier life's folder, read only: never written, never read past the
/// bound the boot record that names it gives (`.17`), and never past the
/// sizes the open took once.
#[derive(Debug)]
pub struct Retired {
    disk: Arc<dyn Disk>,
    epoch: u64,
    path: PathBuf,
    bound: Option<u64>,
    /// How far each file may be read: its size at the open, and for a
    /// journal segment of a bounded folder its share of the bound, in chain
    /// order.
    limits: BTreeMap<String, u64>,
}

/// A file of a retired folder, open to read.
#[derive(Debug)]
pub struct RetiredFile {
    name: String,
    handle: Handle,
}

impl Retired {
    /// A folder with the sizes the open took once, `sizes`, and its bound.
    fn new(disk: Arc<dyn Disk>, epoch: u64, path: PathBuf, bound: Option<u64>, sizes: &[(String, u64)]) -> Retired {
        let mut limits: BTreeMap<String, u64> = sizes.iter().cloned().collect();
        if let Some(bound) = bound {
            let mut segs: Vec<(u64, &str, u64)> =
                sizes.iter().filter_map(|(n, size)| chain_of(n, epoch).map(|c| (c, n.as_str(), *size))).collect();
            segs.sort_unstable();
            let mut used = 0u64;
            for (_, name, size) in segs {
                let share = size.min(bound - used);
                used += share;
                limits.insert(name.to_string(), share);
            }
        }
        Retired { disk, epoch, path, bound, limits }
    }

    /// The epoch of the life that wrote it.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Where it is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The bound a boot record names for it, if one does.
    #[must_use]
    pub const fn bound(&self) -> Option<u64> {
        self.bound
    }

    /// The names in it that carry its epoch, as the open found them, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.limits.keys().cloned().collect()
    }

    /// Opens one of its files, to read only. A name with a `/` in it, which
    /// could reach out of the folder, and a name that does not carry the
    /// folder's epoch are refused before the disk is touched.
    ///
    /// # Errors
    /// `InvalidInput` for such a name; else the disk's error.
    pub fn open(&self, name: &str) -> io::Result<RetiredFile> {
        if name.contains('/') || !carries(name, self.epoch) {
            let why = format!("{name} is not a file of the retired folder of epoch {}", self.epoch);
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        Ok(RetiredFile { name: name.to_string(), handle: self.disk.open_read(&self.path.join(name))? })
    }

    /// How far a file may be read: its size at the open, or a journal
    /// segment's share of the bound where that is less; nothing, for a
    /// file made after the open took the sizes.
    fn limit(&self, name: &str) -> Option<u64> {
        Some(self.limits.get(name).copied().unwrap_or(0))
    }

    /// How far a file may be read (`.17`): its limit, as [`Retired::read_at`]
    /// keeps to it.
    #[must_use]
    pub fn limit_of(&self, f: &RetiredFile) -> u64 {
        self.limit(&f.name).unwrap_or(0)
    }

    /// Flushes a file of the folder through its read-only handle
    /// (`fdatasync` needs only an open file): boot flushes each segment it
    /// read before it hands out a row (SHELL 2.5 step 3).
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
        let limit = rule!("dir-lease.17", self.limit(&f.name), off = None);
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

    #[test]
    fn a_name_carries_its_epoch() {
        for good in ["journal-4-7", "spare-4-1", "tape-4-9", "condemned-4", "boot-4"] {
            assert!(carries(good, 4), "{good}");
        }
        for bad in ["journal-3-7", "journal-44-7", "boot-4x", "-4", "boot", "journal-4-x", "e4"] {
            assert!(!carries(bad, 4), "{bad}");
        }
    }

    #[test]
    fn a_segment_name_gives_its_chain() {
        assert_eq!(chain_of("journal-3-170", 3), Some(170));
        assert_eq!(chain_of("journal-3-170", 4), None);
        assert_eq!(chain_of("boot-3", 3), None);
    }
}
