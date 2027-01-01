//! The look at a table's holds (spec/DISK.md 2.5): `dir-lease.8`.
//!
//! A look at one hold is two `stat` calls, in this order: `hold-<n+1>` is
//! absent, then `hold-<n>` is the file this start keeps open, by its
//! device and inode. With them turned round, a taker that makes the next
//! hold and deletes this one between the two is missed. Any other answer,
//! an error of the disk's too, says the hold is lost.
//!
//! [`Watch`] is the looks at a group held for the journal's thread, which
//! makes them after a flush and before its marks, and before it answers a
//! fresh read (`journal.rs`).

use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use rule::rule;
use wire::tape::Group;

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

/// A group lost, as the kernel threads are told (spec/DISK.md 2.3, 2.10),
/// group 0 for a table held whole, and the address of the live server that
/// holds it, `""` for none or a broken one. By the table's id, since its name
/// may be a newer table's by then.
pub type Told = (Group, String);

/// A group this start holds, as the journal's thread looks at it: both of
/// a table held whole.
#[derive(Debug)]
pub struct Watch {
    takes: Takes,
    table: String,
    /// Each group, and its hold's.
    eyes: Vec<(u16, Eye)>,
    lost: Mutex<bool>,
}

impl Watch {
    /// The looks at the groups of `table` in `eyes`, held by `takes`.
    #[must_use]
    pub fn new(takes: Takes, table: &str, eyes: Vec<(u16, Eye)>) -> Watch {
        Watch { takes, table: String::from(table), eyes, lost: Mutex::new(false) }
    }

    /// The table's name.
    #[must_use]
    pub fn table(&self) -> &str {
        &self.table
    }

    /// The groups, rising.
    pub fn groups(&self) -> impl Iterator<Item = u16> + '_ {
        self.eyes.iter().map(|(g, _)| *g)
    }

    /// One look at group `g`'s hold.
    #[must_use]
    pub fn holds(&self, g: u16) -> bool {
        self.eyes.iter().any(|(of, e)| *of == g && e.holds(&*self.takes.disk).unwrap_or(false))
    }

    /// The address of the live server start that holds one of the groups
    /// now, `""` when none is seen.
    #[must_use]
    pub fn holder(&self) -> String {
        self.groups().find_map(|g| self.takes.holder(&self.table, g)).map(|h| h.address).unwrap_or_default()
    }

    /// Whether the groups were lost.
    #[must_use]
    pub fn lost(&self) -> bool {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Loses the groups, once `tell` told every kernel thread: who sees them
    /// lost ([`Watch::lost`]) answers a thread that was told already.
    pub fn lose(&self, tell: impl FnOnce()) {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        tell();
        *lost = true;
    }
}
