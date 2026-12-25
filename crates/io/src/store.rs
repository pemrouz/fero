//! The store thread's work (spec/HEAL.md 2.3, "Wired in Node and `io`"):
//! the dir's resource id files (SHAPES 6.10) and the store's id objects
//! (SHAPES 6.12), each ask done whole and flushed before it is answered.
//!
//! - [`Store::write`]: a resource id file, sealed: a part file in the life's
//!   folder, flushed, renamed onto `resource-<name hash>-<epoch>`, and the
//!   folder flushed. A candidate (state 1) and a kept id (state 2) are
//!   written alike, so a kept id replaces a candidate by a rename, never a
//!   write in place.
//! - [`Store::create`]: the look at the lock, then the exclusive create:
//!   the object written under a side name that carries the dir's member
//!   id, flushed, hard-linked onto `id-<name hash>` (which fails when the
//!   name is taken), the side name unlinked and the folder flushed. The
//!   answer is the id the store holds after it.
//! - [`boot`]: the ids the dir keeps, read from the newest retired folder
//!   that holds each name's file, and carried into this life's folder by a
//!   hard link.
//!
//! The name hash is SHAPES 6.1's: [`kernel::resource_id`]'s two FNV-1a 64
//! hashes over the project and the name, as 32 lowercase hex digits.

use std::io;
use std::path::{Path, PathBuf};

use kernel::found::Dir;
use rule::rule;
use wire::file::Header;
use wire::ids::{put_resource_id, put_store_id, read_resource_id, read_store_id, ResourceId, State, StoreId};

use crate::boot::read_whole;
use crate::dir::{Files, Retired};
use crate::disk::Disk;
use crate::lease::Look;

/// What a store ask may meet that is not the disk's error.
#[derive(Debug)]
pub enum Bad {
    /// The disk's error: the server stops, as the journal's does.
    Disk(io::Error),
    /// The look at the lock found this life no longer holds the dir: the
    /// create is not made.
    Lost,
    /// The object under the name's hash is another project's
    /// (`wrong-project`, SHAPES 6.12 field 2).
    Project(String),
    /// The file under the name's hash holds another name: a collision of
    /// the hash (SHAPES 6.10 field 4). Its refusal's name is the owner's
    /// (HEAL 7.3 item 9).
    Collision(String),
    /// A file that does not read.
    Unread(String),
}

impl From<io::Error> for Bad {
    fn from(e: io::Error) -> Self {
        Bad::Disk(e)
    }
}

/// A name's hash, as file names carry it.
#[must_use]
pub fn name_hash(project: &str, name: &str) -> String {
    kernel::resource_id(project, name).iter().map(|b| format!("{b:02x}")).collect()
}

/// The store thread's state: this life's folder, the lock's look, the
/// store's folder and the names counted in this life.
#[derive(Debug)]
pub struct Store {
    files: Files,
    look: Look,
    objects: PathBuf,
    project: String,
    /// The part files and side names made in this life.
    made: u64,
}

impl Store {
    /// The store of `project` at `objects`, for the life whose folder is
    /// `files`: the folder made if it is not there, and the side names an
    /// earlier life of this dir left behind unlinked.
    ///
    /// # Errors
    /// The disk's error.
    pub fn open(files: Files, look: Look, objects: &Path, project: &str) -> io::Result<Store> {
        make_folder(files.disk(), objects)?;
        let own = hex(&files.member());
        let mut gone = false;
        for name in files.disk().list(objects)? {
            if side_of(&name, &own).is_some_and(|e| e < files.epoch()) {
                files.disk().remove_file(&objects.join(&name))?;
                gone = true;
            }
        }
        if gone {
            files.disk().sync_dir(objects)?;
        }
        Ok(Store { files, look, objects: objects.to_path_buf(), project: project.into(), made: 0 })
    }

    fn header(&self) -> Header {
        Header { epoch: self.files.epoch(), member: self.files.member() }
    }

    /// Writes `name`'s resource id file, sealed: a candidate or a kept id.
    ///
    /// # Errors
    /// The disk's error.
    pub fn write(&mut self, name: &str, state: State, id: [u8; 16]) -> Result<(), Bad> {
        let mut bytes = Vec::new();
        put_resource_id(&mut bytes, &ResourceId { header: self.header(), state, id, name });
        self.made += 1;
        let e = self.files.epoch();
        let part = format!("part-{e}-{}", self.made);
        let d = self.files.disk();
        let h = self.files.create(&part)?;
        d.write_all_at(&h, 0, &bytes)?;
        d.sync_all(&h)?;
        drop(h);
        self.files.rename(&part, &format!("resource-{}-{e}", name_hash(&self.project, name)))?;
        self.files.sync()?;
        Ok(())
    }

    /// The exclusive create of `name` with `id`: the id the store holds
    /// after it, `id` itself when the name was free.
    ///
    /// # Errors
    /// [`Bad::Lost`] when this life no longer holds the dir; another
    /// project's object or another name's; the disk's error.
    pub fn create(&mut self, name: &str, id: [u8; 16]) -> Result<[u8; 16], Bad> {
        if !self.look.holds() {
            return Err(Bad::Lost);
        }
        let mut bytes = Vec::new();
        let object = StoreId { header: self.header(), project: &self.project, name, id };
        put_store_id(&mut bytes, &object);
        let hash = name_hash(&self.project, name);
        let target = self.objects.join(format!("id-{hash}"));
        let d = self.files.disk();
        // `store-calls.1`: the object is whole before it is named. Off, it
        // is written under its own name, so a cut can leave it torn.
        if !rule!("store-calls.1", true, off = false) {
            return match d.create_new(&target) {
                Ok(h) => {
                    d.write_all_at(&h, 0, &bytes)?;
                    d.sync_all(&h)?;
                    d.sync_dir(&self.objects)?;
                    Ok(id)
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.stored(&target, name),
                Err(e) => Err(e.into()),
            };
        }
        self.made += 1;
        let side =
            self.objects.join(format!("id-{hash}.{}.{}.{}", hex(&self.files.member()), self.files.epoch(), self.made));
        let h = d.create_new(&side)?;
        d.write_all_at(&h, 0, &bytes)?;
        d.sync_all(&h)?;
        drop(h);
        // `genesis-conditional-create.1`: the create takes only a free
        // name. Off, it is put over what the name held.
        let linked = rule!("genesis-conditional-create.1", d.hard_link(&side, &target), off = d.rename(&side, &target));
        let answer = match linked {
            Ok(()) => Ok(id),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.stored(&target, name),
            Err(e) => Err(e.into()),
        };
        // The side name goes whatever the answer; the off form of `.1`
        // moved it already.
        remove_if_there(d, &side)?;
        d.sync_dir(&self.objects)?;
        answer
    }

    /// The id the store's object `target` holds for `name`.
    fn stored(&self, target: &Path, name: &str) -> Result<[u8; 16], Bad> {
        let d = self.files.disk();
        let bytes = d.read_all(&d.open_read(target)?)?;
        let o = read_store_id(&bytes).map_err(|e| Bad::Unread(format!("{}: {e:?}", target.display())))?;
        if o.project != self.project {
            return Err(Bad::Project(format!(
                "{} holds project {:?}, not {:?}",
                target.display(),
                o.project,
                self.project
            )));
        }
        if o.name != name {
            return Err(Bad::Collision(format!("{} holds the name {:?}, not {name:?}", target.display(), o.name)));
        }
        Ok(o.id)
    }
}

/// The ids this dir keeps, by name: each name's file from the newest
/// retired folder that holds one that reads, hard-linked into this life's
/// folder under this life's epoch, which is then flushed.
///
/// # Errors
/// The disk's error; [`Bad::Unread`] for a file that does not read.
pub fn boot(retired: &[Retired], files: &Files) -> Result<Vec<(String, Dir)>, Bad> {
    let mut kept: Vec<(String, String, Dir)> = Vec::new();
    for folder in retired.iter().rev() {
        let tail = format!("-{}", folder.epoch());
        for file in folder.names() {
            let Some(hash) = file.strip_prefix("resource-").and_then(|n| n.strip_suffix(&tail)) else { continue };
            if kept.iter().any(|k| k.0 == hash) {
                continue;
            }
            let bytes = read_whole(folder, &folder.open(&file)?)?;
            let f = read_resource_id(&bytes).map_err(|e| Bad::Unread(format!("{file}: {e:?}")))?;
            let dir = match f.state {
                State::Candidate => Dir::Candidate(f.id),
                State::Id => Dir::Id(f.id),
            };
            files.disk().hard_link(
                &folder.path().join(&file),
                &files.folder().join(format!("resource-{hash}-{}", files.epoch())),
            )?;
            kept.push((hash.into(), f.name.into(), dir));
        }
    }
    if !kept.is_empty() {
        files.sync()?;
    }
    Ok(kept.into_iter().map(|(_, name, dir)| (name, dir)).collect())
}

/// Bytes as lowercase hex digits.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The epoch of a side name `id-<hash>.<member>.<epoch>.<n>` of member
/// `own`; none for any other name.
fn side_of(name: &str, own: &str) -> Option<u64> {
    let mut parts = name.strip_prefix("id-")?.split('.');
    let (_, member, epoch, n) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (member == own && parts.next().is_none() && n.parse::<u64>().is_ok()).then(|| epoch.parse().ok()).flatten()
}

fn remove_if_there(d: &dyn Disk, path: &Path) -> io::Result<()> {
    match d.remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Makes `path` and each folder above it that is not there.
fn make_folder(d: &dyn Disk, path: &Path) -> io::Result<()> {
    match d.create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Some(up) = path.parent() {
                make_folder(d, up)?;
            }
            d.create_dir(path)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        r => r,
    }
}
