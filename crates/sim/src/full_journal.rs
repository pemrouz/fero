//! The stand-in journal of the full-stack world (spec/RECORDER.md 2.3, and
//! 5.1, as built at R4; server/DESIGN.md 2.1, as built at S4a).
//!
//! Each server keeps one, across its crashes, as the memory disk keeps
//! Raft's log. It holds a row for each batch Raft saves there: its chain
//! number, counted from 1, its group, its index, its term and its bytes. A
//! Raft fact names its batches by the first one's chain number (SHAPES
//! 10.4's kind 18), so the tape holds a pointer, not the bytes.
//!
//! A tail a gain or a drop hands Node may hold batches saved at different
//! times, with other groups' rows between them; the world puts a tail's
//! batches in again, side by side, before it hands Node the fact, so one
//! pointer names them (the recorder page's 7.2 item 5, its draft taken).
//! The world's `journal` monitor checks each pointer it hands Node against
//! the rows ([`Journal::names`]).
//!
//! **Its bytes** (since R4). The journal is one buffer in SHAPES's bytes,
//! as a seed's trace holds it: one 6.6 segment a life, back to back, each
//! 6.2's header (the life as the epoch, the server's member id), the next
//! chain number and "from the reserve" 0, then the rows that life saved in
//! 6.3's form, kind 1, an entry row (`wire::journal`): its index, its term,
//! type 1 and the batch whole. Until slice 1b's H3 6.3 held no index and
//! the world kept it beside the bytes; since H3 (spec/SHELL.md 3.1) the
//! row holds it, and the world reads it from there. The trap table names a
//! cell the journal keeps up to date at each write, the buffer's address
//! and its length, so a runner reads the journal after a trap (RECORDER
//! 2.5).
//!
//! **A row gone bad** (since R5, the fault seed; RECORDER 2.7, as built at
//! R5). [`Rot`], a dial of the world, flips the last byte of one batch's
//! row, a byte of its checksum, as a disk whose bytes changed after the
//! write: the first batch one server's copy applies from its bytes, in the
//! row and in the entry Node is given alike, so the kernel faults naming
//! `batch-checksum.1` and a replay of the trace faults there too.

use crate::num::{addr, ix64, len64};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use wire::journal::{put_entry, put_segment, Entry, Segment, ROW_HEAD};
use wire::tape::{Group, Header};

/// One row: a batch as Raft saved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The resource's id.
    pub resource: [u8; 16],
    /// The group's number in it.
    pub group: u16,
    /// The entry's index in the group's log.
    pub index: u64,
    /// The entry's term.
    pub term: u64,
    /// The batch's bytes.
    pub bytes: Vec<u8>,
}

/// A row read in place: its resource, its group, its index and term, and
/// its batch.
type Part<'a> = ([u8; 16], u16, (u64, u64), &'a [u8]);

/// One server's journal.
#[derive(Debug, Default)]
pub struct Journal {
    /// The segments and their rows, in SHAPES's bytes.
    bytes: Vec<u8>,
    /// For each row, row `k` with chain number `k + 1`: where it starts in
    /// `bytes`.
    rows: Vec<u64>,
    /// The chain number of the last row written for each entry.
    latest: BTreeMap<([u8; 16], u16, u64), u64>,
    /// The buffer's address and length, kept up to date at each write: the
    /// trap table names this cell, which does not move while the journal
    /// lives.
    cell: Box<[u64; 2]>,
}

impl Journal {
    /// Empties the journal, for a new seed.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.rows.clear();
        self.latest.clear();
        self.mark();
    }

    /// Begins a life's segment: from here, rows are that life's.
    pub fn segment(&mut self, life: u64, member: [u8; 16]) {
        let first = len64(&self.rows) + 1;
        put_segment(&mut self.bytes, &Segment { header: Header { epoch: life, member }, first, reserve: false });
        self.mark();
    }

    /// Writes an entry's row and gives its chain number.
    pub fn put(&mut self, resource: [u8; 16], group: u16, (index, term): (u64, u64), bytes: &[u8]) -> u64 {
        let chain = len64(&self.rows) + 1;
        let at = len64(&self.bytes);
        let entry = Entry { index, term, batch: Some(bytes) };
        put_entry(&mut self.bytes, chain, &Group { resource, group }, &entry);
        self.rows.push(at);
        self.latest.insert((resource, group, index), chain);
        self.mark();
        chain
    }

    /// Puts the buffer's address and length in the cell.
    fn mark(&mut self) {
        *self.cell = [addr(self.bytes.as_ptr()), len64(&self.bytes)];
    }

    /// Flips the last byte of a row's body, a byte of a batch's checksum
    /// (SHAPES 5.3 field 10). A kind 1 row's checksum covers its head and
    /// its entry's index, term and type, not its batch, so the row still
    /// reads. Gives whether the journal holds that row.
    pub fn rot(&mut self, chain: u64) -> bool {
        let Some(&at) = chain.checked_sub(1).and_then(|k| self.rows.get(ix64(k))) else {
            return false;
        };
        let head = ix64(at);
        let Some(len) = self.bytes.get(head + 4..head + 8).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes)
        else {
            return false;
        };
        let end = at + u64::from(ROW_HEAD) + u64::from(len);
        match end.checked_sub(1).filter(|_| len > 0).and_then(|last| self.bytes.get_mut(ix64(last))) {
            Some(b) => {
                *b ^= 0xff;
                true
            }
            None => false,
        }
    }

    /// The chain number of the last row written for an entry; 0 for none,
    /// as for Raft's own empty entry.
    #[must_use]
    pub fn chain_of(&self, resource: [u8; 16], group: u16, index: u64) -> u64 {
        self.latest.get(&(resource, group, index)).copied().unwrap_or(0)
    }

    /// A row's resource, group, index, term and batch, read from its
    /// bytes. The row is not checked: a rotten one reads as it is.
    fn part(&self, chain: u64) -> Option<Part<'_>> {
        let &at = self.rows.get(ix64(chain.checked_sub(1)?))?;
        let head = self.bytes.get(ix64(at)..ix64(at + u64::from(ROW_HEAD)))?;
        let len = u32::from_le_bytes(head.get(4..8)?.try_into().ok()?);
        let resource: [u8; 16] = head.get(16..32)?.try_into().ok()?;
        let group = u16::from_le_bytes(head.get(32..34)?.try_into().ok()?);
        let from = at + u64::from(ROW_HEAD);
        let body = self.bytes.get(ix64(from)..ix64(from + u64::from(len)))?;
        let (fields, batch) = body.split_at_checked(17)?;
        let index = u64::from_le_bytes(fields.get(..8)?.try_into().ok()?);
        let term = u64::from_le_bytes(fields.get(8..16)?.try_into().ok()?);
        Some((resource, group, (index, term), batch))
    }

    /// The row of a chain number, copied out.
    #[must_use]
    pub fn row(&self, chain: u64) -> Option<Row> {
        self.part(chain).map(|(resource, group, (index, term), b)| Row {
            resource,
            group,
            index,
            term,
            bytes: b.to_vec(),
        })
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

    /// The journal's bytes: its segments, one a life, back to back.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The cell's address, for the trap table.
    #[must_use]
    pub fn cell(&self) -> u64 {
        addr(self.cell.as_ptr().cast())
    }

    /// The `journal` monitor's check of one fact's pointer (server/DESIGN.md
    /// 5.2): the entries that hold a batch, in order, are the rows from
    /// `first` on, each of this resource, group and index, with these bytes;
    /// a fact with no batch names 0. Its text names what differs: the row's
    /// group and index, or its bytes.
    ///
    /// # Errors
    /// What is wrong, in words.
    pub fn names<'a>(
        &self,
        resource: [u8; 16],
        group: u16,
        first: u64,
        entries: impl Iterator<Item = (u64, &'a [u8])>,
    ) -> Result<(), String> {
        let mut any = false;
        for (chain, (index, bytes)) in (first..).zip(entries.filter(|e| !e.1.is_empty())) {
            any = true;
            let Some((r_resource, r_group, (r_index, _), r_bytes)) = self.part(chain) else {
                return Err(format!("index {index} names chain {chain}, which holds no row"));
            };
            if r_resource != resource || r_group != group || r_index != index {
                return Err(format!("index {index} names chain {chain}, the row of group {r_group} index {r_index}"));
            }
            if r_bytes != bytes {
                return Err(format!("index {index} names chain {chain}, whose row holds other bytes than the batch"));
            }
        }
        if !any && first != 0 {
            return Err(format!("a fact with no batch names chain {first}"));
        }
        Ok(())
    }
}

/// The fault seed's dial (spec/RECORDER.md 2.7, as built at R5): on one
/// server, the first batch its copy of a group applies from its bytes goes
/// bad on the disk. A copy applies from its bytes every entry of a term it
/// never led in, so an entry of a term the server led in, in any life, is
/// passed over: a leader applies its own batches from its tail rows, and
/// only its `flow` would read the bad bytes.
#[derive(Debug, Default)]
pub struct Rot {
    /// The server whose disk goes bad, if any; kept across seeds.
    server: Option<u32>,
    /// Whether this seed's batch went bad.
    done: bool,
    /// The terms each group of that server led in, this seed.
    led: BTreeSet<([u8; 16], u16, u64)>,
}

impl Rot {
    /// The server whose disk goes bad in the seeds to come, or none.
    pub fn set(&mut self, server: Option<u32>) {
        self.server = server;
    }

    /// A new seed: no batch gone bad yet, no term led.
    pub fn reset(&mut self) {
        self.done = false;
        self.led.clear();
    }

    /// A group of `server` gained leadership in `term`.
    pub fn gained(&mut self, server: u32, resource: [u8; 16], group: u16, term: u64) {
        if self.server == Some(server) {
            self.led.insert((resource, group, term));
        }
    }

    /// An `Apply` that `server` is about to hand Node: when it is the one,
    /// its row in `journal` goes bad and the bad bytes are given, else none.
    pub fn apply(
        &mut self,
        server: u32,
        (resource, group): ([u8; 16], u16),
        (term, chain, data): (u64, u64, &[u8]),
        journal: &mut Journal,
    ) -> Option<Vec<u8>> {
        let one = self.server == Some(server) && !self.done && !data.is_empty() && chain != 0;
        if !one || self.led.contains(&(resource, group, term)) {
            return None;
        }
        assert!(journal.rot(chain), "full: an apply names chain {chain}, which the journal does not hold");
        self.done = true;
        let mut bad = data.to_vec();
        if let Some(b) = bad.last_mut() {
            *b ^= 0xff;
        }
        Some(bad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn a_row_gone_bad_flips_its_last_byte_and_still_reads() {
        let mut j = Journal::default();
        j.segment(1, [1; 16]);
        j.put([1; 16], 0, (1, 1), b"abc");
        j.put([1; 16], 0, (2, 1), b"de");
        assert!(j.rot(1));
        assert_eq!(j.row(1).map(|r| r.bytes), Some(vec![b'a', b'b', b'c' ^ 0xff]));
        assert_eq!(j.row(2).map(|r| r.bytes), Some(b"de".to_vec()), "the next row is as it was");
        assert!(!j.rot(0) && !j.rot(3));
        let mut r = wire::Reader::new(j.bytes());
        assert!(r.journal_segment().is_ok());
        let batch = r.journal_row().ok().and_then(|x| x.entry()).and_then(|e| e.batch);
        assert_eq!(batch, Some(&[b'a', b'b', b'c' ^ 0xff][..]));
    }

    #[test]
    fn rot_takes_the_first_apply_of_a_term_the_server_never_led_in() {
        let mut j = Journal::default();
        j.segment(1, [2; 16]);
        j.put([1; 16], 0, (1, 1), b"xy");
        j.put([1; 16], 0, (2, 1), b"zw");
        let mut rot = Rot::default();
        let g = ([1; 16], 0);
        assert_eq!(rot.apply(1, g, (3, 1, b"xy"), &mut j), None, "no server named");
        rot.set(Some(1));
        rot.gained(1, [1; 16], 0, 3);
        rot.gained(0, [1; 16], 0, 4);
        assert_eq!(rot.apply(0, g, (4, 1, b"xy"), &mut j), None, "another server");
        assert_eq!(rot.apply(1, g, (3, 1, b"xy"), &mut j), None, "a term it led in");
        assert_eq!(rot.apply(1, g, (4, 0, b""), &mut j), None, "Raft's own entry");
        assert_eq!(rot.apply(1, g, (4, 2, b"zw"), &mut j), Some(vec![b'z', b'w' ^ 0xff]));
        assert_eq!(j.row(2).map(|r| r.bytes), Some(vec![b'z', b'w' ^ 0xff]));
        assert_eq!(rot.apply(1, g, (4, 1, b"xy"), &mut j), None, "one a seed");
        rot.reset();
        assert_eq!(rot.apply(1, g, (4, 1, b"xy"), &mut j), Some(vec![b'x', b'y' ^ 0xff]), "a new seed");
    }

    #[test]
    fn rows_are_numbered_from_1_and_the_last_write_of_an_entry_wins() {
        let mut j = Journal::default();
        assert!(j.is_empty());
        assert_eq!(j.put([1; 16], 0, (1, 1), b"a"), 1);
        assert_eq!(j.put([1; 16], 1, (1, 1), b"b"), 2);
        assert_eq!(j.put([1; 16], 0, (1, 1), b"a"), 3, "a tail's batch written again");
        assert_eq!(j.chain_of([1; 16], 0, 1), 3);
        assert_eq!(j.chain_of([1; 16], 1, 1), 2);
        assert_eq!(j.chain_of([1; 16], 0, 2), 0);
        assert_eq!(j.row(2).map(|r| r.bytes.clone()), Some(b"b".to_vec()));
        assert_eq!((j.row(0), j.row(4)), (None, None));
        assert_eq!(j.len(), 3);
        j.clear();
        assert!(j.is_empty() && j.row(1).is_none());
    }

    /// The bytes are one SHAPES 6.6 segment a life, each row in 6.3's form,
    /// and the cell holds the buffer's address and length after each write.
    #[test]
    fn the_bytes_are_a_segment_a_life_and_the_cell_follows_them() {
        use wire::journal::kind;
        use wire::Reader;
        let mut j = Journal::default();
        j.segment(1, [7; 16]);
        assert_eq!(j.put([1; 16], 0, (1, 1), b"a"), 1);
        assert_eq!(j.put([1; 16], 1, (1, 1), b"bc"), 2);
        j.segment(2, [7; 16]);
        j.segment(3, [7; 16]);
        assert_eq!(j.put([1; 16], 0, (2, 1), b"d"), 3);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
        let mut r = Reader::new(j.bytes());
        let mut seen = Vec::new();
        for life in 1..=3 {
            let seg = r.journal_segment().expect("a segment");
            assert_eq!((seg.header.epoch, seg.header.member, seg.reserve), (life, [7; 16], false));
            assert_eq!(seg.first, [1, 3, 3][ix64(life - 1)]);
            while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                let row = r.journal_row().expect("a row");
                assert_eq!(row.kind, kind::ENTRY);
                let e = row.entry().expect("an entry");
                seen.push((row.chain, row.group.group, e.index, e.batch.unwrap_or_default().to_vec()));
            }
        }
        assert!(r.is_done());
        assert_eq!(seen, [(1, 0, 1, b"a".to_vec()), (2, 1, 1, b"bc".to_vec()), (3, 0, 2, b"d".to_vec())]);
        assert_eq!(j.row(2).map(|r| (r.index, r.term, r.bytes)), Some((1, 1, b"bc".to_vec())));
        j.clear();
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), 0]);
    }

    /// A trap between a restart and its first row reads the journal through the cell, so a bare
    /// segment moves the cell too: its length holds the header, and its address is the buffer's.
    #[test]
    fn the_cell_follows_a_bare_segment() {
        let mut j = Journal::default();
        j.segment(1, [7; 16]);
        assert!(len64(j.bytes()) > 0);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
        j.put([1; 16], 0, (1, 1), b"a");
        j.segment(2, [7; 16]);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
    }

    /// The `journal` check: a pointer names the rows of its batches, side
    /// by side, and 0 when it has none.
    #[test]
    fn a_pointer_names_the_rows_of_its_batches_or_0() {
        let mut j = Journal::default();
        j.put([1; 16], 0, (2, 1), b"a");
        j.put([1; 16], 1, (2, 1), b"x");
        j.put([1; 16], 0, (3, 1), b"b");
        j.put([1; 16], 0, (2, 1), b"a");
        j.put([1; 16], 0, (3, 1), b"b");
        let es: [(u64, &[u8]); 3] = [(1, b""), (2, b"a"), (3, b"b")];
        assert_eq!(j.names([1; 16], 0, 4, es.iter().copied()), Ok(()), "the tail put in again");
        assert!(j.names([1; 16], 0, 1, es.iter().copied()).is_err(), "row 2 is another group's");
        assert!(j.names([1; 16], 0, 0, es.iter().copied()).is_err(), "chain 0 holds no row");
        assert!(j.names([1; 16], 0, 5, es.iter().copied()).is_err(), "past the last row");
        assert!(j.names([1; 16], 1, 2, [(2, &b"x"[..])].into_iter()).is_ok());
        assert!(j.names([1; 16], 1, 2, [(3, &b"x"[..])].into_iter()).is_err(), "another index");
        assert_eq!(
            j.names([1; 16], 1, 2, [(2, &b"xy"[..])].into_iter()),
            Err(String::from("index 2 names chain 2, whose row holds other bytes than the batch")),
            "the row's own group and index, other bytes"
        );
        assert!(j.names([1; 16], 0, 0, [(1, &b""[..])].into_iter()).is_ok(), "Raft's own entry");
        assert!(j.names([1; 16], 0, 1, [(1, &b""[..])].into_iter()).is_err(), "no batch, a chain");
    }
}
