//! A table that was dropped (spec/DROP.md 4): its id marked in the store,
//! for good, and its files freed.
//!
//! - **The mark** is a file `gone.<id>`, made by exclusive create in the
//!   store's folder, or in `data/#gone/` for a root alone, which has no
//!   store until others join it (DISK 2.9). No mark is ever taken away.
//! - **The files.** The table's folder leaves `data/` by one rename, to
//!   `data/#gone/<table>-<id>/`, and is emptied there. What was moved there
//!   keeps the file `gone`, and a rename onto a folder that holds something
//!   fails: so a folder moves once for an id, and a start that looked, hung
//!   and wakes moves nothing, not even a newer table of the name.
//! - **Who.** Each start lets its own holds of the table go and comes here;
//!   the last of them finds none held by another live one, and frees it.

use std::io;
use std::path::{Path, PathBuf};

use rule::rule;
use wire::start::Table;

use crate::disk::found;
use crate::hold::{id_of, newest_in, Takes};
use crate::root::{folder_name, hex, make_dir, DATA, GONE};
use crate::store::make_folder;

/// The one file that stays in a folder of `#gone/`.
const LEFT: &str = "gone";

/// What a mark's name begins with, before its id.
const MARK: &str = "gone.";

/// Whether `name`, one of `#gone/`, is a mark's: a folder's ends in `-` and
/// an id.
fn is_mark(name: &str) -> bool {
    name.strip_prefix(MARK).is_some_and(|id| id.len() == 32)
}

impl Takes {
    /// Whether the table `id` is marked gone.
    ///
    /// # Errors
    /// The disk's error.
    pub fn is_marked(&self, id: [u8; 16]) -> io::Result<bool> {
        Ok(found(self.disk.file_id_of(&self.mark_of(id)))?.is_some())
    }

    fn mark_of(&self, id: [u8; 16]) -> PathBuf {
        self.marks().join(format!("{MARK}{}", hex(&id)))
    }

    /// The marks' folder.
    fn marks(&self) -> PathBuf {
        self.objects.clone().unwrap_or_else(|| self.gone())
    }

    /// The folder of what was dropped.
    fn gone(&self) -> PathBuf {
        self.root.join(DATA).join(GONE)
    }

    /// Marks the table `id` gone, for good; flushed whoever made the mark, who
    /// may have been killed before its flush.
    ///
    /// # Errors
    /// The disk's error.
    pub fn mark_gone(&self, id: [u8; 16]) -> io::Result<()> {
        self.put_mark(&self.mark_of(id))
    }

    fn put_mark(&self, path: &Path) -> io::Result<()> {
        let folder = self.marks();
        make_folder(&*self.disk, &folder)?;
        self.make_empty(path)?;
        self.disk.sync_dir(&folder)
    }

    /// Makes the empty file `path`, if it is not there.
    fn make_empty(&self, path: &Path) -> io::Result<()> {
        match self.disk.create_new(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            made => self.disk.sync_all(&made?),
        }
    }

    /// Where the files of `table`, whose id is `id`, go.
    fn place(&self, table: &str, id: [u8; 16]) -> PathBuf {
        self.gone().join(format!("{}-{}", folder_name(table), hex(&id)))
    }

    /// Whether the folder of `table`, whose id was `id`, was moved away by a
    /// drop, and not deleted under its servers.
    pub(crate) fn moved(&self, table: &str, id: [u8; 16]) -> io::Result<bool> {
        Ok(found(self.disk.file_id_of(&self.place(table, id)))?.is_some())
    }

    /// Frees the files of `table`, whose id is `id` and which is dropped,
    /// unless another live start still holds a group of it: then that one's
    /// address, and it does so at its own close. Nothing for a folder whose
    /// `start` names another id, a newer table's.
    ///
    /// # Errors
    /// The disk's error.
    pub fn free(&self, table: &str, id: [u8; 16]) -> io::Result<Option<String>> {
        let named = match newest_in(&*self.disk, &self.folder(table, 0)) {
            // What does not read is its table's fault, which a take finds.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => None,
            read => read?.filter(|s| s.name == table).and_then(|s| id_of(s.table)),
        };
        if rule!("resource-drop.1/free", named == Some(id), off = false) {
            if let Some(h) = (0..2).find_map(|g| self.holder(table, g)) {
                return Ok(Some(h.address));
            }
            self.move_away(table, id)?;
        }
        // One moved and not emptied too: its start found no room, or hangs.
        if self.moved(table, id)? {
            self.empty(&self.place(table, id))?;
        }
        Ok(None)
    }

    /// Moves the folder of `table`, whose id is `id`, out of `data/`, unless
    /// another start did so since the look.
    fn move_away(&self, table: &str, id: [u8; 16]) -> io::Result<()> {
        use io::ErrorKind::{AlreadyExists, DirectoryNotEmpty, NotFound};
        let (d, gone) = (&*self.disk, self.gone());
        make_dir(d, &gone)?;
        match d.rename(&self.table(table), &self.place(table, id)) {
            Err(e) if matches!(e.kind(), NotFound | AlreadyExists | DirectoryNotEmpty) => return Ok(()),
            moved => moved?,
        }
        d.sync_dir(&gone)?;
        d.sync_dir(&self.root.join(DATA))
    }

    /// Deletes what the folder `of` of `#gone/` holds, but for the one file
    /// that says it was moved, which is there first.
    fn empty(&self, of: &Path) -> io::Result<()> {
        self.make_empty(&of.join(LEFT))?;
        self.disk.sync_dir(of)?;
        for name in self.disk.list(of)?.iter().filter(|n| *n != LEFT) {
            self.delete(&of.join(name))?;
        }
        Ok(())
    }

    /// Deletes `path`, a folder with all it holds.
    fn delete(&self, path: &Path) -> io::Result<()> {
        let d = &*self.disk;
        loop {
            let gone = match d.list(path) {
                Err(e) if e.kind() == io::ErrorKind::NotADirectory => d.remove_file(path),
                Err(e) => Err(e),
                Ok(names) => {
                    for name in names {
                        self.delete(&path.join(name))?;
                    }
                    d.remove_dir(path)
                }
            };
            match gone {
                // A take that began before the move still writes in it.
                Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                gone => return found(gone).map(|_| ()),
            }
        }
    }

    /// At a server start: the marks this root made alone are put in the store
    /// it has now, each drop that one before left undone is done, and the
    /// tables of this root and their ids are read ([`Takes::known`]).
    ///
    /// # Errors
    /// The disk's error.
    pub fn boot(&self) -> io::Result<Vec<(String, Table)>> {
        self.finish()?;
        let mut known = Vec::new();
        for (name, mark) in self.known()? {
            match id_of(mark) {
                Some(id) if self.is_marked(id)? => _ = self.free(&name, id)?,
                _ => known.push((name, mark)),
            }
        }
        Ok(known)
    }

    /// Puts each mark of `#gone/` in the store, if there is one, and empties
    /// each folder there that holds more than its one file.
    fn finish(&self) -> io::Result<()> {
        let gone = self.gone();
        for name in found(self.disk.list(&gone))?.unwrap_or_default() {
            let of = gone.join(&name);
            if !is_mark(&name) {
                if self.disk.list(&of)?.iter().any(|n| n != LEFT) {
                    self.empty(&of)?;
                }
            } else if let Some(objects) = &self.objects {
                self.put_mark(&objects.join(&name))?;
            }
        }
        Ok(())
    }
}
