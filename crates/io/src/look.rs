//! The look at a table's holds (spec/DISK.md 2.5): `dir-lease.8`.
//!
//! A look at one hold is two `stat` calls, in this order: `hold-<n+1>` is
//! absent, then `hold-<n>` is the file this start keeps open, by its
//! device and inode. With them turned round, a taker that makes the next
//! hold and deletes this one between the two is missed. Any other answer,
//! an error of the disk's too, says the hold is lost.
//!
//! [`Watch`] is a table's looks for the journal's thread, which makes them
//! after a flush and before its marks, and before it answers a fresh read
//! (`journal.rs`).

use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use rule::rule;

use crate::disk::{found, Disk, FileId};
use crate::hold::Takes;

/// The look at one hold.
#[derive(Clone, Debug)]
pub struct Eye {
    /// `hold-<n+1>`.
    pub above: PathBuf,
    /// `hold-<n>`.
    pub own: PathBuf,
    /// The file this start keeps open there.
    pub id: FileId,
}

impl Eye {
    /// Whether the hold is still this start's.
    ///
    /// # Errors
    /// The disk's error.
    pub fn holds(&self, d: &dyn Disk) -> io::Result<bool> {
        // Each off form is a way `models/disk-form/search/look.py` breaks.
        let absent = || {
            let up = rule!("dir-lease.8/above", found(d.file_id_of(&self.above))?, off = None);
            Ok::<bool, io::Error>(up.is_none())
        };
        let own = || Ok::<bool, io::Error>(found(d.file_id_of(&self.own))? == Some(self.id));
        rule!("dir-lease.8/order", Ok(absent()? && own()?), off = Ok(own()? && absent()?))
    }
}

/// A table this start holds, as the journal's thread looks at it.
#[derive(Debug)]
pub struct Watch {
    takes: Takes,
    table: String,
    /// Each group's.
    eyes: Vec<Eye>,
    lost: Mutex<bool>,
}

impl Watch {
    /// The looks at `table`, held by `takes`.
    #[must_use]
    pub fn new(takes: Takes, table: &str, eyes: Vec<Eye>) -> Watch {
        Watch { takes, table: String::from(table), eyes, lost: Mutex::new(false) }
    }

    /// The table's name.
    #[must_use]
    pub fn table(&self) -> &str {
        &self.table
    }

    /// One look at group `g`'s hold.
    #[must_use]
    pub fn holds(&self, g: u16) -> bool {
        self.eyes.get(usize::from(g)).is_some_and(|e| e.holds(&*self.takes.disk).unwrap_or(false))
    }

    /// The address of the live server start that holds the table now, `""`
    /// when none is seen.
    #[must_use]
    pub fn holder(&self) -> String {
        let t = &self.takes;
        let of = |g| {
            let folder = t.folder(&self.table, g);
            t.live_holder(&folder, &t.disk.list(&folder).ok()?).ok()?
        };
        (0..2).find_map(of).unwrap_or_default()
    }

    /// Whether the table was lost.
    #[must_use]
    pub fn lost(&self) -> bool {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Loses the table, once `tell` told every kernel thread: who sees it
    /// lost ([`Watch::lost`]) answers a thread that was told already.
    pub fn lose(&self, tell: impl FnOnce()) {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        tell();
        *lost = true;
    }
}
