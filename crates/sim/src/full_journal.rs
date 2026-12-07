//! The stand-in journal of the full-stack world (spec/RECORDER.md 2.3;
//! server/DESIGN.md 2.1, as built at S4a).
//!
//! Each server keeps one, across its crashes, as the memory disk keeps
//! Raft's log. It holds a row for each batch Raft saves there: its chain
//! number, counted from 1, its group, its index and its bytes. A Raft fact
//! names its batches by the first one's chain number (SHAPES 10.4's kind
//! 18), so the tape holds a pointer, not the bytes.
//!
//! A tail a gain or a drop hands Node may hold batches saved at different
//! times, with other groups' rows between them; the world puts a tail's
//! batches in again, side by side, before it hands Node the fact, so one
//! pointer names them (the recorder page's 7.2 item 5, its draft taken).
//! R4 writes the rows in SHAPES 6.3's form and checks every pointer.

use crate::num::{ix64, len64};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// One row: a batch as Raft saved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The resource's id.
    pub resource: [u8; 16],
    /// The group's number in it.
    pub group: u16,
    /// The entry's index in the group's log.
    pub index: u64,
    /// The batch's bytes.
    pub bytes: Vec<u8>,
}

/// One server's journal.
#[derive(Debug, Default)]
pub struct Journal {
    /// The rows; row `k` has chain number `k + 1`.
    rows: Vec<Row>,
    /// The chain number of the last row written for each entry.
    latest: BTreeMap<([u8; 16], u16, u64), u64>,
}

impl Journal {
    /// Empties the journal, for a new seed.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.latest.clear();
    }

    /// Writes a row and gives its chain number.
    pub fn put(&mut self, resource: [u8; 16], group: u16, index: u64, bytes: &[u8]) -> u64 {
        self.rows.push(Row { resource, group, index, bytes: bytes.to_vec() });
        let chain = len64(&self.rows);
        self.latest.insert((resource, group, index), chain);
        chain
    }

    /// The chain number of the last row written for an entry; 0 for none,
    /// as for Raft's own empty entry.
    #[must_use]
    pub fn chain_of(&self, resource: [u8; 16], group: u16, index: u64) -> u64 {
        self.latest.get(&(resource, group, index)).copied().unwrap_or(0)
    }

    /// The row of a chain number.
    #[must_use]
    pub fn row(&self, chain: u64) -> Option<&Row> {
        chain.checked_sub(1).and_then(|k| self.rows.get(ix64(k)))
    }

    /// The rows written so far.
    #[must_use]
    pub fn len(&self) -> u64 {
        len64(&self.rows)
    }

    /// True when no row is written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_numbered_from_1_and_the_last_write_of_an_entry_wins() {
        let mut j = Journal::default();
        assert!(j.is_empty());
        assert_eq!(j.put([1; 16], 0, 1, b"a"), 1);
        assert_eq!(j.put([1; 16], 1, 1, b"b"), 2);
        assert_eq!(j.put([1; 16], 0, 1, b"a"), 3, "a tail's batch written again");
        assert_eq!(j.chain_of([1; 16], 0, 1), 3);
        assert_eq!(j.chain_of([1; 16], 1, 1), 2);
        assert_eq!(j.chain_of([1; 16], 0, 2), 0);
        assert_eq!(j.row(2).map(|r| r.bytes.clone()), Some(b"b".to_vec()));
        assert_eq!((j.row(0), j.row(4)), (None, None));
        assert_eq!(j.len(), 3);
        j.clear();
        assert!(j.is_empty() && j.row(1).is_none());
    }
}
