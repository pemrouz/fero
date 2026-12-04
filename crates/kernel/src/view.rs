//! A group's read views (DESIGN 2.4, 2.8): what a caller may read without
//! changing the group.
//!
//! The simulator's monitors read them after each event and compare them with
//! the plain model's. Each view gives its items in the kernel's own order:
//! the monitors compare them as sets, so neither the kernel nor the
//! simulator's adapter sorts them. The simulator's trace hashes the rows
//! in this order, so its hash differs from the model's path for the same
//! rows; no gate compares the two.
//!
//! A view of state no step has built yet gives nothing: a group whose
//! inputs all stop before they change it has no rows, no table and no log
//! end. Each later step that builds the state makes its view read it.

use alloc::vec::Vec;

use wire::Version;

use crate::chunks::Chunks;
use crate::group::Group;
use crate::input::GroupOpts;
#[cfg(feature = "tally")]
use crate::tally::Tally;

/// What [`Group::rows`] calls for each row: its key's bytes, its version
/// and its value's bytes.
pub type RowVisit<'f> = dyn FnMut(&[u8], Version, &[u8]) + 'f;

/// What [`Group::read_pass`] calls for each row: its row number, its key's
/// bytes, its version and its value's bytes.
pub type NumberedVisit<'f> = dyn FnMut(u32, &[u8], Version, &[u8]) + 'f;

/// One fact of the applied tables: the slot sequences, the stream table
/// and writer time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableItem {
    /// A slot's sequence.
    Seq { slot: u32, seq: u64 },
    /// A stream's mark.
    Mark { slot: u32, stream: u64, mark: u64 },
    /// An answer kept for a stream's number, and the index of the entry
    /// that holds its record.
    Kept {
        slot: u32,
        stream: u64,
        number: u64,
        code: u8,
        version: Option<Version>,
        current: Option<Version>,
        index: u64,
    },
    /// Writer time.
    Time(u64),
}

/// One fact of the log end the judge reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EndItem<'a> {
    /// A key's version and presence at the log end, and whether only the
    /// overlay holds it (the key has no place yet).
    Row { key: &'a [u8], version: Version, here: bool, overlay: bool },
    /// A slot's sequence at the log end.
    Seq { slot: u32, seq: u64 },
    /// A stream's mark at the log end.
    Mark { slot: u32, stream: u64, mark: u64 },
    /// An answer kept for a stream's number, applied or pending in the
    /// tail, and the index of the entry that holds its record.
    Kept {
        slot: u32,
        stream: u64,
        number: u64,
        code: u8,
        version: Option<Version>,
        current: Option<Version>,
        index: u64,
    },
    /// Writer time at the log end.
    Time(u64),
}

impl Group {
    /// What the group was made with.
    #[must_use]
    pub fn opts(&self) -> GroupOpts {
        self.opts
    }

    /// The index of the last entry applied.
    #[must_use]
    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// The applied index at the last take.
    #[must_use]
    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// Each row there, applied: its key's bytes (SHAPES 5.1's row-key
    /// list, its count first), its version and its value's bytes. Rows
    /// come in the order their places were given. Cold code: it unpacks
    /// each row into buffers of its own.
    pub fn rows(&self, c: &Chunks, f: &mut RowVisit<'_>) {
        let (mut key, mut value) = (Vec::new(), Vec::new());
        for k in 0..self.share.given() {
            let Some(row) = self.share.row(k) else { break };
            let p = c.place(row);
            if p.here_applied() {
                f(p.key(&self.big, &mut key), p.applied(), p.value(&self.big, &mut value));
            }
        }
    }

    /// The applied slot sequences, stream table and writer time. They come
    /// with the apply, at steps B5 and B6.
    pub fn table(&self, _: &mut dyn FnMut(TableItem)) {}

    /// The log end the judge reads: each key's version and presence, the
    /// sequences, the marks and the time. It comes with the judge, at step
    /// B5.
    pub fn log_end(&self, _: &Chunks, _: &mut dyn FnMut(EndItem<'_>)) {}

    /// A row by its key's bytes, as of the last take (`row-store.3`): its
    /// version and its value's bytes, or none if it was not there. Reads
    /// come with the take, at step B8.
    #[must_use]
    pub fn read<'a>(&'a self, _: &'a Chunks, _: &[u8]) -> Option<(Version, &'a [u8])> {
        None
    }

    /// Each row there as of the last take, with its row number, key,
    /// version and value's bytes. Step B8.
    pub fn read_pass(&self, _: &Chunks, _: &mut NumberedVisit<'_>) {}

    /// A row's key by its row number, as of the last take. Step B8.
    #[must_use]
    pub fn key_at<'a>(&'a self, _: &'a Chunks, _: u32) -> Option<&'a [u8]> {
        None
    }

    /// What the group counted, for the simulator's coverage minima.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn tally(&self) -> Tally {
        self.tally
    }
}
