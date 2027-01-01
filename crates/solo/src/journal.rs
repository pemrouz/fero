//! The rows a live server's disk would hold, in memory: each by its chain
//! number, and each group's log as an index over them. Rows are only ever
//! added: a lone copy's log is never cut.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use kernel::{Row, RowBody};
use wire::journal::{kind, put_entry, put_row, Entry};
use wire::num::{ix64, len64};
use wire::rows::put_member;
use wire::tape::{Ends, Group};

/// The most bytes of rows one piece of a reopen holds, as a live server
/// reads them.
const PIECE: u64 = 1 << 20;

/// An entry of a log: its index, its term, its batch and its row's chain
/// number.
pub(crate) type Held = (u64, u64, Vec<u8>, u64);

/// The rows, from chain number 1.
#[derive(Debug, Default)]
pub struct Journal {
    rows: Vec<Row>,
    /// Each group's entries, by index from 1: each one's chain number.
    logs: BTreeMap<([u8; 16], u16), Vec<u64>>,
}

impl Journal {
    /// The rows written so far, in order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Appends every row in the bytes a live journal has of it (SHAPES
    /// 6.3).
    pub fn put(&self, out: &mut Vec<u8>) {
        for Row { chain, group, body } in &self.rows {
            match body {
                RowBody::Entry { index, term, batch } => {
                    let batch = (!batch.is_empty()).then_some(batch.as_slice());
                    put_entry(out, *chain, group, &Entry { index: *index, term: *term, batch });
                }
                RowBody::Member { index, term, change } => put_member(out, *chain, group, *index, *term, *change),
                RowBody::Hard { term, vote, commit } => {
                    let body: Vec<u8> = [term, vote, commit].iter().flat_map(|v| v.to_le_bytes()).collect();
                    put_row(
                        out,
                        &wire::journal::Row { kind: kind::TERM_VOTE, chain: *chain, group: *group, body: &body },
                    );
                }
                RowBody::Cut { .. } => unreachable!("solo: a lone copy's log is never cut"),
            }
        }
    }

    /// Writes rows, and gives the last one's chain number; none for no row.
    pub(crate) fn write(&mut self, rows: impl Iterator<Item = Row>) -> Option<u64> {
        let mut last = None;
        for row in rows {
            assert!(row.chain == len64(&self.rows) + 1, "solo: a row's number follows the last one's");
            let log = self.logs.entry((row.group.resource, row.group.group)).or_default();
            match row.body {
                RowBody::Entry { index, .. } | RowBody::Member { index, .. } => {
                    assert!(index == len64(log) + 1, "solo: an entry's index follows the last one's");
                    log.push(row.chain);
                }
                RowBody::Hard { .. } => {}
                RowBody::Cut { .. } => unreachable!("solo: a lone copy's log is never cut"),
            }
            last = Some(row.chain);
            self.rows.push(row);
        }
        last
    }

    /// Entry `index` of a group's log: its term, its batch, empty for one
    /// that is Raft's own, and its row's chain number.
    pub(crate) fn entry(&self, group: Group, index: u64) -> Option<(u64, &[u8], u64)> {
        let log = self.logs.get(&(group.resource, group.group))?;
        let &chain = log.get(ix64(index.checked_sub(1)?))?;
        match &self.rows[ix64(chain - 1)].body {
            RowBody::Entry { term, batch, .. } => Some((*term, batch, chain)),
            RowBody::Member { term, .. } => Some((*term, &[], chain)),
            RowBody::Cut { .. } | RowBody::Hard { .. } => unreachable!("solo: a log's index names entries"),
        }
    }

    /// A group's entries from `first` to `last`, those it holds.
    pub(crate) fn entries(&self, group: Group, first: u64, last: u64) -> Vec<Held> {
        let held = |i: u64| self.entry(group, i).map(|(term, batch, chain)| (i, term, batch.to_vec(), chain));
        (first..=last).map_while(held).collect()
    }

    /// Every row to chain number `last` in a reopen's pieces: each its first
    /// and last number, what comes after it, and its rows.
    pub(crate) fn pieces(&self, last: u64) -> Vec<(u64, u64, Ends, Vec<Row>)> {
        let mut out: Vec<(u64, u64, Ends, Vec<Row>)> = Vec::new();
        let mut bytes = 0;
        for row in &self.rows[..ix64(last)] {
            bytes += row.bytes();
            match out.last_mut() {
                Some(p) if bytes <= PIECE => {
                    p.1 = row.chain;
                    p.3.push(row.clone());
                }
                _ => {
                    bytes = row.bytes();
                    out.push((row.chain, row.chain, Ends::More, alloc::vec![row.clone()]));
                }
            }
        }
        if let Some(p) = out.last_mut() {
            p.2 = Ends::Last;
        }
        out
    }
}
