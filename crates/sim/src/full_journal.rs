//! The stand-in journal of the full-stack world (spec/RECORDER.md 2.3, and
//! 5.1; server/DESIGN.md 2.1).
//!
//! Each server keeps one, across its crashes, as `io`'s journal does. It
//! holds each row Node hands out, as `io`'s journal thread writes it
//! (spec/SHELL.md 2.5 and 5.1): its chain number, counted from 1, its
//! group, and an entry, a hard state or a cut. A log read, a read-back, a
//! boot piece and a frame in its pointer form name rows by chain number
//! (SHAPES 10.4), so the tape holds a pointer, not the bytes. The world's
//! `journal` monitor checks each log read's pointer it hands Node against
//! the rows ([`Journal::names`]).
//!
//! **Its bytes**. The journal is one buffer in SHAPES's bytes, as a seed's
//! trace holds it: one 6.6 segment a life, back to back, each 6.2's header
//! (the life as the epoch, the server's member id), the next chain number
//! and "from the reserve" 0, then the rows that life saved in 6.3's form,
//! kind 1, an entry row (`wire::journal`): its index, its term, type 1 and
//! the batch whole. The trap table names a cell the journal keeps up to
//! date at each write, the buffer's address and its length, so a runner
//! reads the journal after a trap (RECORDER 2.5).
//!
//! **A row gone bad** (the fault seed; RECORDER 2.7). [`Rot`], a dial of
//! the world, flips the last byte of one batch's row, a byte of its
//! checksum, as a disk whose bytes changed after the write: the first batch
//! a restore of one server hands its Node to apply that no Node of the
//! server read before, so the kernel faults naming `batch-checksum.1` and a
//! replay of the trace faults there too.

use crate::num::{addr, ix64, len64};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use kernel::RowBody;
use wire::journal::{kind, last_offset, put_entry, put_row, put_segment, Entry, Row as WireRow, Segment, ROW_HEAD};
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

/// One life's segment: the chain number of its first row, and where each
/// of its rows starts in the bytes, row `k` holding chain number `first +
/// k` (a segment's rows may pass the next segment's first chain number,
/// rows a crash lost, which a reader passes over).
#[derive(Debug, Default)]
struct Seg {
    first: u64,
    rows: Vec<u64>,
}

/// One server's journal.
#[derive(Debug, Default)]
pub struct Journal {
    /// The segments and their rows, in SHAPES's bytes.
    bytes: Vec<u8>,
    /// The segments, one a life, in order.
    segs: Vec<Seg>,
    /// Each group's record offsets, for a cut row's field 1.
    offsets: Offsets,
    /// The buffer's address and length, kept up to date at each write: the
    /// trap table names this cell, which does not move while the journal
    /// lives.
    cell: Box<[u64; 2]>,
}

impl Journal {
    /// Empties the journal, for a new seed.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.segs.clear();
        self.offsets = Offsets::default();
        self.mark();
    }

    /// Begins a life's segment whose first chain number is `first`, at most
    /// one past the last row: the world gives one past the last row a flush
    /// covered (spec/SHELL.md 5.1). The rows from `first` on in the
    /// segments before are a crash's loss: no reader takes them from here
    /// on, and the cut rows' offsets are worked out again from the rows
    /// that stay.
    ///
    /// # Panics
    /// When `first` is 0 or past one more than the last row.
    pub fn segment_at(&mut self, life: u64, member: [u8; 16], first: u64) {
        assert!(
            first >= 1 && first <= self.next(),
            "full: a segment's first chain number {first} past the journal's next"
        );
        put_segment(&mut self.bytes, &Segment { header: Header { epoch: life, member }, first, reserve: false });
        if first < self.next() {
            self.offsets = Offsets::default();
            for chain in 1..first {
                if let Some(row) = self.node_row(chain) {
                    self.offsets.see(&row);
                }
            }
        }
        self.segs.push(Seg { first, rows: Vec::new() });
        self.mark();
    }

    /// What the rows before the last segment hold of resource `id`'s home
    /// group, as `io`'s boot reads it (spec/HEAL.md 2.3, "What the journal
    /// holds of a group").
    #[must_use]
    pub fn home(&self, id: [u8; 16]) -> kernel::found::Held {
        match self.offsets.0.get(&(id, 0)) {
            None => kernel::found::Held::Nothing,
            Some(k) if k.batch => kernel::found::Held::First,
            Some(_) => kernel::found::Held::Copy,
        }
    }

    /// The chain number the next row takes: one past the last row of the
    /// last segment, 1 for none.
    #[must_use]
    pub fn next(&self) -> u64 {
        self.segs.last().map_or(1, |s| s.first + len64(&s.rows))
    }

    /// The first chain number of each segment, one a life, in order.
    #[must_use]
    pub fn firsts(&self) -> Vec<u64> {
        self.segs.iter().map(|s| s.first).collect()
    }

    /// The last segment, made with no head when there is none: a test's
    /// journal written with no life.
    fn last_seg(&mut self) -> &mut Seg {
        if self.segs.is_empty() {
            self.segs.push(Seg { first: 1, rows: Vec::new() });
        }
        self.segs.last_mut().expect("a segment is here")
    }

    /// Writes one of Node's rows as `io`'s journal thread
    /// writes it (spec/SHELL.md 2.5): an entry row whole, a hard state as
    /// kind 2, and a cut as kind 3 with the last record offset kept, worked
    /// out from the batches as `io`'s `Offsets` does, in the world's own
    /// code (5.1).
    ///
    /// The journal gives the row its chain number as it takes it, its next,
    /// in the order rows come (spec/SHELL.md 2.15), and gives that number
    /// back: under `one` a Node's own numbers are its chain numbers, which
    /// the world checks.
    pub fn put_node_row(&mut self, row: &kernel::Row) -> u64 {
        let chain = self.next();
        let row = &kernel::Row { chain, ..row.clone() };
        let at = len64(&self.bytes);
        match &row.body {
            RowBody::Entry { index, term, batch } => {
                let e = Entry { index: *index, term: *term, batch: (!batch.is_empty()).then_some(batch.as_slice()) };
                put_entry(&mut self.bytes, row.chain, &row.group, &e);
            }
            RowBody::Member { index, term, change } => {
                wire::rows::put_member(&mut self.bytes, row.chain, &row.group, *index, *term, *change);
            }
            RowBody::Hard { term, vote, commit } => {
                let body: Vec<u8> = [term, vote, commit].iter().flat_map(|v| v.to_le_bytes()).collect();
                put_row(
                    &mut self.bytes,
                    &WireRow { kind: kind::TERM_VOTE, chain: row.chain, group: row.group, body: &body },
                );
            }
            RowBody::Cut { from } => {
                let (offset, index) = self.offsets.cut(&row.group, *from);
                let body: Vec<u8> = [offset, index].iter().flat_map(|v| v.to_le_bytes()).collect();
                put_row(&mut self.bytes, &WireRow { kind: kind::CUT, chain: row.chain, group: row.group, body: &body });
            }
        }
        self.offsets.see(row);
        self.last_seg().rows.push(at);
        self.mark();
        chain
    }

    /// Puts the buffer's address and length in the cell.
    fn mark(&mut self) {
        *self.cell = [addr(self.bytes.as_ptr()), len64(&self.bytes)];
    }

    /// Where the row of `chain` starts in the bytes, as the journal is read
    /// now: in the last segment whose first chain number is at or below it
    /// (each segment ends at the next one's first chain number less one).
    fn at(&self, chain: u64) -> Option<u64> {
        let s = self.segs.iter().rev().find(|s| s.first <= chain)?;
        s.rows.get(ix64(chain - s.first)).copied()
    }

    /// Flips the last byte of a row's body, a byte of a batch's checksum
    /// (SHAPES 5.3 field 10). A kind 1 row's checksum covers its head and
    /// its entry's index, term and type, not its batch, so the row still
    /// reads. Gives whether the journal holds that row.
    pub fn rot(&mut self, chain: u64) -> bool {
        let Some(at) = self.at(chain) else {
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

    /// A row's bytes, head and body, as the journal is read now.
    fn raw(&self, chain: u64) -> Option<&[u8]> {
        let at = self.at(chain)?;
        let head = self.bytes.get(ix64(at)..ix64(at + u64::from(ROW_HEAD)))?;
        let len = u32::from_le_bytes(head.get(4..8)?.try_into().ok()?);
        self.bytes.get(ix64(at)..ix64(at + u64::from(ROW_HEAD) + u64::from(len)))
    }

    /// An entry row's resource, group, index, term and batch, read from its
    /// bytes, a config change's batch empty; none for a row of another
    /// kind. The row is not checked: a rotten one reads as it is.
    fn part(&self, chain: u64) -> Option<Part<'_>> {
        let raw = self.raw(chain)?;
        let (head, body) = raw.split_at_checked(ix64(u64::from(ROW_HEAD)))?;
        if head.first() != Some(&kind::ENTRY) {
            return None;
        }
        let resource: [u8; 16] = head.get(16..32)?.try_into().ok()?;
        let group = u16::from_le_bytes(head.get(32..34)?.try_into().ok()?);
        let (fields, batch) = body.split_at_checked(17)?;
        let index = u64::from_le_bytes(fields.get(..8)?.try_into().ok()?);
        let term = u64::from_le_bytes(fields.get(8..16)?.try_into().ok()?);
        let config = matches!(fields.get(16), Some(&(wire::rows::MEMBER | wire::rows::JOINT)));
        let batch = if config { &[] } else { batch };
        Some((resource, group, (index, term), batch))
    }

    /// The entry row of a chain number, copied out.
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

    /// The batch of an entry row, in place; empty for an entry with none.
    #[must_use]
    pub fn batch(&self, chain: u64) -> Option<&[u8]> {
        self.part(chain).map(|p| p.3)
    }

    /// The row of a chain number, as Node's, of any kind, as `io`'s reader
    /// gives it: an entry with its batch (empty for none), a hard state, a
    /// cut from one past the last index it keeps. Its batch is not checked.
    #[must_use]
    pub fn node_row(&self, chain: u64) -> Option<kernel::Row> {
        let raw = self.raw(chain)?;
        node_row(raw)
    }

    /// The group a row names, read from its head alone.
    pub(crate) fn group_of(&self, chain: u64) -> Option<Group> {
        let raw = self.raw(chain)?;
        let group = u16::from_le_bytes(raw.get(32..34)?.try_into().ok()?);
        Some(Group { resource: raw.get(16..32)?.try_into().ok()?, group })
    }

    /// Every row from chain 1 to `last`, as the journal is read now; none
    /// when one is missing.
    #[must_use]
    pub fn rows_to(&self, last: u64) -> Option<Vec<kernel::Row>> {
        (1..=last).map(|c| self.node_row(c)).collect()
    }

    /// The rows written so far, as the journal is read now.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.next() - 1
    }

    /// True when no row is written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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

    /// The `journal` monitor's check of one pointer handed Node, a log
    /// read's (server/DESIGN.md 5.2): the entries that hold a batch, in
    /// order, are the rows from `first` on, each of this resource, group and
    /// index, with these bytes; a read with no batch names 0. Its text names
    /// what differs: the row's group and index, or its bytes.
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
            return Err(format!("a read with no batch names chain {first}"));
        }
        Ok(())
    }
}

/// A row's bytes, head and body, as Node's row, as `io`'s reader turns a
/// row into one (`io::boot`'s `node_row`): the body is not checked past its
/// kind's fields, so a batch gone bad reads as it is.
#[must_use]
pub fn node_row(raw: &[u8]) -> Option<kernel::Row> {
    kernel::Row::of(&wire::Reader::new(raw).log_row().ok()?)
}

/// One group's record offsets, for a cut row's field 1: the last offset
/// through the entry at the group's commit (or the highest entry kept at
/// or below it), and through each entry above it. The world's own form of
/// `io`'s (spec/SHELL.md 2.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Kept {
    base: (u64, u64),
    above: VecDeque<(u64, u64)>,
    /// Whether a row held an entry with a batch (spec/HEAL.md 2.3, `Held`).
    batch: bool,
}

impl Kept {
    /// The last offset through entry `index`.
    fn through(&self, index: u64) -> u64 {
        self.above.iter().rev().find(|(i, _)| *i <= index).map_or(self.base.1, |(_, o)| *o)
    }

    /// Entry `index`, of `batch`, empty for Raft's own entry or a member
    /// change: it replaces the entries from its index up.
    fn entry(&mut self, index: u64, batch: &[u8]) {
        self.batch |= !batch.is_empty();
        let before = self.through(index.saturating_sub(1));
        self.above.retain(|(i, _)| *i < index);
        let through = last_offset(batch).unwrap_or(before);
        self.above.push_back((index, through));
    }
}

/// Each group's offsets, kept as rows go by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Offsets(BTreeMap<([u8; 16], u16), Kept>);

impl Offsets {
    /// A cut from `from`: the last offset kept and the last index kept.
    fn cut(&self, group: &Group, from: u64) -> (u64, u64) {
        let index = from.saturating_sub(1);
        let offset = self.0.get(&(group.resource, group.group)).map_or(0, |k| k.through(index));
        (offset, index)
    }

    /// Takes in one row, as written or read.
    fn see(&mut self, row: &kernel::Row) {
        let k = self.0.entry((row.group.resource, row.group.group)).or_default();
        match &row.body {
            RowBody::Entry { index, batch, .. } => k.entry(*index, batch),
            RowBody::Member { index, .. } => k.entry(*index, &[]),
            RowBody::Cut { from } => k.above.retain(|(i, _)| i < from),
            RowBody::Hard { commit, .. } => {
                while k.above.front().is_some_and(|(i, _)| i <= commit) {
                    if let Some(e) = k.above.pop_front() {
                        k.base = e;
                    }
                }
            }
        }
    }
}

/// The fault seed's dial (spec/RECORDER.md 2.7; spec/SHELL.md 5.1): on one
/// server, the first batch a restore hands its Node to apply that no Node
/// of the server was handed before goes bad on the disk.
#[derive(Debug, Default)]
pub struct Rot {
    /// The server whose disk goes bad, if any; kept across seeds.
    server: Option<u32>,
    /// Whether this seed's batch went bad.
    done: bool,
    /// The rows that server's Nodes were handed this seed:
    /// every row up to `read_to` (a restore reads from chain 1), and each
    /// row of a read-back or a log read, by chain number.
    read_to: u64,
    read: BTreeSet<u64>,
}

impl Rot {
    /// The server whose disk goes bad in the seeds to come, or none.
    pub fn set(&mut self, server: Option<u32>) {
        self.server = server;
    }

    /// A new seed: no batch gone bad yet, no row handed.
    pub fn reset(&mut self) {
        self.done = false;
        self.read_to = 0;
        self.read.clear();
    }

    /// `server`'s disk answered a restore to `last`.
    pub fn read_to(&mut self, server: u32, last: u64) {
        if self.armed(server) {
            self.read_to = self.read_to.max(last);
        }
    }

    /// `server`'s Node is handed the row at `chain`, by a
    /// read-back or a log read.
    pub fn read(&mut self, server: u32, chain: u64) {
        if self.armed(server) {
            self.read.insert(chain);
        }
    }

    /// Whether the rot server's Nodes were never handed the
    /// row at `chain` this seed: a row one of them read before would go bad
    /// in a replay of that earlier input too, which the run read whole.
    #[must_use]
    pub fn unread(&self, chain: u64) -> bool {
        chain > self.read_to && !self.read.contains(&chain)
    }

    /// Whether `server`'s disk is the one to go bad and no batch has yet.
    #[must_use]
    pub fn armed(&self, server: u32) -> bool {
        self.server == Some(server) && !self.done
    }

    /// A restore `server`'s disk is about to answer, whose first batch applied that
    /// no Node of the server was handed before is the row at `chain`
    /// ([`crate::full_disk::first_applied`], [`Rot::unread`]). When it is
    /// the one, that row goes bad in `journal`, so the restore hands Node
    /// its bad bytes. Gives whether it did.
    pub fn restore(&mut self, server: u32, chain: Option<u64>, journal: &mut Journal) -> bool {
        let Some(chain) = chain.filter(|_| self.armed(server)) else { return false };
        assert!(journal.rot(chain), "full: a restore names chain {chain}, which the journal does not hold");
        self.done = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Writes an entry row of `bytes` as Node hands one out, at the next
    /// chain number, and gives that number.
    fn put(j: &mut Journal, resource: [u8; 16], group: u16, (index, term): (u64, u64), bytes: &[u8]) -> u64 {
        let chain = j.next();
        let body = RowBody::Entry { index, term, batch: bytes.to_vec() };
        j.put_node_row(&kernel::Row { chain, group: Group { resource, group }, body });
        chain
    }

    /// Begins a life's segment one past the last row.
    fn segment(j: &mut Journal, life: u64, member: [u8; 16]) {
        let first = j.next();
        j.segment_at(life, member, first);
    }

    #[test]
    fn a_row_gone_bad_flips_its_last_byte_and_still_reads() {
        let mut j = Journal::default();
        segment(&mut j, 1, [1; 16]);
        put(&mut j, [1; 16], 0, (1, 1), b"abc");
        put(&mut j, [1; 16], 0, (2, 1), b"de");
        assert!(j.rot(1));
        assert_eq!(j.row(1).map(|r| r.bytes), Some(vec![b'a', b'b', b'c' ^ 0xff]));
        assert_eq!(j.row(2).map(|r| r.bytes), Some(b"de".to_vec()), "the next row is as it was");
        assert!(!j.rot(0) && !j.rot(3));
        let mut r = wire::Reader::new(j.bytes());
        assert!(r.journal_segment().is_ok());
        let batch = r.log_row().ok().and_then(|x| x.entry()).and_then(|e| e.batch);
        assert_eq!(batch, Some(&[b'a', b'b', b'c' ^ 0xff][..]));
    }

    /// A config change's row, simple or joint or the leave, reads as an
    /// entry with no batch, as `#sessions`' monitor takes its entries: the
    /// change's bytes are no batch.
    #[test]
    fn a_config_change_s_row_has_no_batch() {
        use wire::rows::{Change, Conf, MemberChange};
        let mut j = Journal::default();
        segment(&mut j, 1, [1; 16]);
        let simple = Conf::Simple(MemberChange { change: Change::Learner, peer: 5 });
        for (k, change) in [simple, Conf::Enter([5, 6]), Conf::Leave].into_iter().enumerate() {
            let chain = j.next();
            let index = 4 + u64::try_from(k).unwrap();
            let body = RowBody::Member { index, term: 2, change };
            j.put_node_row(&kernel::Row { chain, group: Group { resource: [1; 16], group: 0 }, body });
            assert_eq!(j.batch(chain), Some(&[][..]), "{change:?}");
            assert_eq!(j.row(chain).map(|r| (r.index, r.term)), Some((index, 2)));
        }
    }

    #[test]
    fn rows_are_numbered_from_1() {
        let mut j = Journal::default();
        assert!(j.is_empty());
        assert_eq!(put(&mut j, [1; 16], 0, (1, 1), b"a"), 1);
        assert_eq!(put(&mut j, [1; 16], 1, (1, 1), b"b"), 2);
        assert_eq!(put(&mut j, [1; 16], 0, (2, 1), b"c"), 3);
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
        segment(&mut j, 1, [7; 16]);
        assert_eq!(put(&mut j, [1; 16], 0, (1, 1), b"a"), 1);
        assert_eq!(put(&mut j, [1; 16], 1, (1, 1), b"bc"), 2);
        segment(&mut j, 2, [7; 16]);
        segment(&mut j, 3, [7; 16]);
        assert_eq!(put(&mut j, [1; 16], 0, (2, 1), b"d"), 3);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
        let mut r = Reader::new(j.bytes());
        let mut seen = Vec::new();
        for life in 1..=3 {
            let seg = r.journal_segment().expect("a segment");
            assert_eq!((seg.header.epoch, seg.header.member, seg.reserve), (life, [7; 16], false));
            assert_eq!(seg.first, [1, 3, 3][ix64(life - 1)]);
            while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                let row = r.log_row().expect("a row");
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
        segment(&mut j, 1, [7; 16]);
        assert!(len64(j.bytes()) > 0);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
        put(&mut j, [1; 16], 0, (1, 1), b"a");
        segment(&mut j, 2, [7; 16]);
        assert_eq!(*j.cell, [addr(j.bytes().as_ptr()), len64(j.bytes())]);
    }

    /// Bytes that read as a batch's head to `last_offset`: base offset
    /// `base`, `count` records.
    fn fake_batch(base: u64, count: u32) -> Vec<u8> {
        let mut b = vec![0u8; 60];
        b[30..38].copy_from_slice(&base.to_le_bytes());
        b[47..51].copy_from_slice(&count.to_le_bytes());
        b
    }

    /// The rows of spec/SHELL.md 5.1: Node's rows of three kinds read back
    /// as Node's, a cut row's field 1 worked out from the batches; a
    /// crash's loss: the next segment starts one past the durable mark, a
    /// reader takes each segment only up to the next one's first chain
    /// number less one, the lost rows' bytes stay, and the offsets are
    /// worked out again from the rows that stay.
    #[test]
    fn node_rows_and_a_crash_s_loss_read_as_io_reads_them() {
        use kernel::Row as NodeRow;
        let g = Group { resource: [4; 16], group: 0 };
        let entry = |chain, index, base, count| NodeRow {
            chain,
            group: g,
            body: RowBody::Entry { index, term: 1, batch: fake_batch(base, count) },
        };
        let mut j = Journal::default();
        j.segment_at(1, [7; 16], 1);
        let first = [
            entry(1, 1, 0, 3),
            entry(2, 2, 3, 2),
            NodeRow { chain: 3, group: g, body: RowBody::Hard { term: 1, vote: 2, commit: 1 } },
            entry(4, 3, 5, 4),
        ];
        for r in &first {
            j.put_node_row(r);
        }
        let cut = NodeRow { chain: 5, group: g, body: RowBody::Cut { from: 3 } };
        j.put_node_row(&cut);
        assert_eq!(j.node_row(5), Some(cut.clone()), "a cut from 3 keeps up to index 2");
        let raw = j.raw(5).unwrap();
        assert_eq!(&raw[40..48], &4u64.to_le_bytes(), "the last offset kept: entry 2's, 3 + 2 - 1");
        for r in &first {
            assert_eq!(j.node_row(r.chain).as_ref(), Some(r));
        }
        assert_eq!(j.rows_to(5).map(|v| v.len()), Some(5));
        // A crash with the flush at 3: life 2 starts at chain 4.
        j.segment_at(2, [7; 16], 4);
        assert_eq!((j.next(), j.len()), (4, 3), "rows 4 and 5 are lost");
        assert!(j.node_row(4).is_none() && j.rows_to(4).is_none());
        j.put_node_row(&entry(4, 3, 5, 1));
        let cut = NodeRow { chain: 5, group: g, body: RowBody::Cut { from: 3 } };
        j.put_node_row(&cut);
        let raw = j.raw(5).unwrap();
        assert_eq!(&raw[40..48], &4u64.to_le_bytes(), "worked out again from the rows that stay");
        assert_eq!(j.row(4).map(|r| r.bytes), Some(fake_batch(5, 1)), "life 2's row, not the lost one");
        let mut r = wire::Reader::new(j.bytes());
        let mut chains = Vec::new();
        while !r.is_done() {
            let seg = r.journal_segment().expect("a segment");
            chains.push(seg.first);
            while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                chains.push(r.log_row().expect("a row").chain);
            }
        }
        assert_eq!(chains, [1, 1, 2, 3, 4, 5, 4, 4, 5], "the lost rows' bytes stay in life 1's segment");
    }

    /// The `journal` check: a pointer names the rows of its batches, side
    /// by side, and 0 when it has none.
    #[test]
    fn a_pointer_names_the_rows_of_its_batches_or_0() {
        let mut j = Journal::default();
        put(&mut j, [1; 16], 0, (2, 1), b"a");
        put(&mut j, [1; 16], 1, (2, 1), b"x");
        put(&mut j, [1; 16], 0, (3, 1), b"b");
        put(&mut j, [1; 16], 0, (2, 1), b"a");
        put(&mut j, [1; 16], 0, (3, 1), b"b");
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
