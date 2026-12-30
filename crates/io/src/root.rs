//! A root read with no server (spec/DISK.md 2.11): each group of a table
//! by its newest `start`, as a taker reads it, with no hold made and no
//! file deleted. A person, the debugger and `unpack` read a root so.
//!
//! The disk form's tree is not built yet, so the read refuses for now; its
//! rows are `tests/common/hrows.rs`.

use std::io;
use std::path::Path;

use kernel::Row;

use crate::disk::Disk;

/// The rows of every group of `table` under `root`, each group's as its
/// newest `start` names them, read through `disk`.
///
/// # Errors
/// The disk's, and `Unsupported` while the disk form is not read.
pub fn read(disk: &dyn Disk, root: &Path, table: &str) -> io::Result<Vec<Row>> {
    let _ = (disk, root, table);
    Err(io::Error::new(io::ErrorKind::Unsupported, "a root's disk form is not read yet (spec/DISK.md 2.11)"))
}
