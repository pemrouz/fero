//! A group segment (SHAPES 6.9; spec/HEAL.md 2.10, 3.1; `journal.9`),
//! slice 2's: one group's own journal rows, copied as they are out of
//! journal rows a flush covered, with an index by entry at the file's end.
//!
//! **The bytes.** The file header (6.2, file kind 5); the group (18
//! bytes); the rows (6.3) of every kind, one after another; the index, a
//! `u32` place an entry; then 24 fixed bytes at the file's end: the count
//! of places (`u32`), the first index (`u64`), where the rows end (`u64`)
//! and a `crc` over the group and those fields from the index on.
//!
//! **One legal form.** Each row reads as a row of any kind
//! ([`Reader::any_journal_row`]), names the file's group, and has a chain
//! number above the row before it, journal order. The first row is the
//! group's hard state row; an install row, and a cut that drops entries
//! below the first index, end the segment before, so each comes only right
//! after that hard state row. The index is the log the rows leave, as
//! their replay gives it: an entry row puts its entry at the log's end, and
//! at no other index, since a follower writes a cut before the entries
//! that replace its tail (6.5) and boot taints a group whose entries do not
//! follow on (`journal.8`); a repair row puts itself in place of the entry
//! its index and term name, and is skipped when they name none (6.7); a cut
//! drops every entry above the index it keeps, and keeps no more than the
//! log holds. An install that keeps the log names an index below the first
//! index; one that does not, the index just below it. The log has no hole
//! and starts at the first index; the index must be exactly that log's
//! places. Each refusal is named by [`Bad`].

use alloc::vec::Vec;

use crate::crc::{crc32, update};
use crate::file::{self, put_header, Header};
use crate::journal::{self, kind, Row};
use crate::num::{len64, put_u32, put_u64};
use crate::rows::Body;
use crate::tape::Group;
use crate::{Reader, Refused};

/// The file kind of a group segment (SHAPES 11.4).
pub const FILE_KIND: u8 = 5;
/// The header's format version this module writes and reads.
pub const FILE_VERSION: u16 = 1;
/// The fixed bytes at a segment's end: the count, the first index, the
/// rows' end and the checksum.
pub const TAIL: u64 = 24;

/// Why a group segment was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The file header's refusal (6.2).
    Header(file::Bad),
    /// A field's own refusal: bytes that end inside a field.
    Field(Refused),
    /// A row's own refusal (6.3), at its place in the file.
    Row(u64, journal::Bad),
    /// A row whose group is not the file's.
    Group,
    /// A row whose chain number is not above the one before it.
    Chain,
    /// No row, or a first row that is not a hard state.
    First,
    /// An install row past the second row, or a cut that would drop an
    /// entry below the first index: each ends the segment before.
    Ends,
    /// A rows' end outside the file, or an index whose length is not four
    /// bytes a place.
    Bounds,
    /// The checksum over the group and the index's fields does not hold.
    Crc,
    /// An index that is not the log the rows leave, or rows that leave no
    /// log: an entry anywhere but at the log's end, a cut that keeps more
    /// than the log holds, an install whose index does not fit the first
    /// index, or places that differ.
    Index,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

/// The replay of a segment's rows into the log they leave, with the
/// checks each row meets on its way in: the file's group, a chain number
/// above the last, and a hard state row first.
struct Replay {
    group: Group,
    first: u64,
    /// Each entry's place and term, from the first index.
    log: Vec<(u32, u64)>,
    rows: u64,
    last: Option<u64>,
}

impl Replay {
    /// A replay from the first index, its log's room for `entries` places
    /// made at once.
    fn new(group: Group, first: u64, entries: u64) -> Self {
        let log = Vec::with_capacity(crate::num::ix64(entries));
        Replay { group, first, log, rows: 0, last: None }
    }

    /// One row, read, at `place` in the file.
    fn take(&mut self, place: u64, row: &Row<'_>) -> Result<(), Bad> {
        if row.group != self.group {
            return Err(Bad::Group);
        }
        if self.last.is_some_and(|l| row.chain <= l) {
            return Err(Bad::Chain);
        }
        if self.last.is_none() && row.kind != kind::TERM_VOTE {
            return Err(Bad::First);
        }
        self.last = Some(row.chain);
        let body = row.any_body().ok_or(Bad::Row(place, journal::Bad::BodyLength))?;
        self.row(u32::try_from(place).map_err(|_| Bad::Field(Refused::TooBig))?, &body)
    }

    /// The log the rows left, once every row is in: a segment holds one
    /// row or more.
    fn end(self) -> Result<Vec<(u32, u64)>, Bad> {
        if self.last.is_none() {
            return Err(Bad::First);
        }
        Ok(self.log)
    }

    /// One row at `place`, its body `body`.
    fn row(&mut self, place: u32, body: &Body<'_>) -> Result<(), Bad> {
        self.rows += 1;
        let (index, term) = match *body {
            Body::Entry(e) => (e.index, e.term),
            Body::Member { index, term, .. } => (index, term),
            Body::HardState { .. } => return Ok(()),
            // An install ends the segment before it: it comes right after
            // the hard state row. With the whole log gone the first index
            // is the snapshot's next; with the log kept, it held the
            // snapshot's entry, so the first index is past it.
            Body::Install { index, kept, .. } => {
                if self.rows != 2 {
                    return Err(Bad::Ends);
                }
                let fits = if kept { index < self.first } else { index.checked_add(1) == Some(self.first) };
                if !fits {
                    return Err(Bad::Index);
                }
                return Ok(());
            }
            // A cut keeps the log to its index; one that would drop an
            // entry below the first index ended an earlier segment, and
            // one that keeps past the log's end keeps entries never
            // written.
            Body::Cut { index, .. } => {
                let keep = index.checked_add(1).and_then(|n| n.checked_sub(self.first)).ok_or(Bad::Ends)?;
                if keep > len64(&self.log) {
                    return Err(Bad::Index);
                }
                self.log.truncate(crate::num::ix64(keep));
                return Ok(());
            }
            Body::Repair { index, term, .. } => {
                let at = index.checked_sub(self.first).map(crate::num::ix64);
                if let Some(e) = at.and_then(|at| self.log.get_mut(at)) {
                    if e.1 == term {
                        e.0 = place;
                    }
                }
                return Ok(());
            }
        };
        // An entry goes at the log's end: one that would write over an
        // index the log holds comes only after a cut that dropped it.
        if index.checked_sub(self.first) != Some(len64(&self.log)) {
            return Err(Bad::Index);
        }
        self.log.push((place, term));
        Ok(())
    }
}

/// Appends a whole group segment: the header, the group, each row's bytes
/// as they are, then the index the rows leave and the fixed tail.
///
/// Each of `rows` is one whole journal row (6.3), its head and body, as
/// the journal holds it: it is copied, never written again. Its head and
/// body are read in place for the replay, with the checks [`read`] makes
/// but one: a row's own checksum is not worked out again here, since the
/// read checks it.
///
/// # Errors
/// As the replay: [`Bad::Group`], [`Bad::Chain`] and [`Bad::First`] as
/// [`read`] names them; [`Bad::Index`] for an entry anywhere but at the
/// log's end, a cut that keeps past it, or an install whose index does not
/// fit `first`; [`Bad::Ends`] for an install row past the second row or a
/// cut below `first`; [`Bad::Row`] for bytes that are not one whole row
/// or whose body does not read; [`Bad::Field`] with [`Refused::TooBig`]
/// for a file past 4 GiB, which a `u32` place cannot name. The bytes are
/// left as far as they were written.
pub fn put_segment<'r>(
    out: &mut Vec<u8>,
    header: &Header,
    group: &Group,
    first: u64,
    rows: impl IntoIterator<Item = &'r [u8]>,
) -> Result<(), Bad> {
    let start = len64(out);
    put_header(out, FILE_KIND, FILE_VERSION, header);
    let mut g = [0u8; 18];
    g[..16].copy_from_slice(&group.resource);
    g[16..].copy_from_slice(&group.group.to_le_bytes());
    out.extend_from_slice(&g);
    let rows = rows.into_iter();
    let mut replay = Replay::new(*group, first, rows.size_hint().0.try_into().unwrap_or(0));
    for bytes in rows {
        let place = len64(out) - start;
        out.extend_from_slice(bytes);
        let row = row_of(bytes).map_err(|e| Bad::Row(place, e))?;
        replay.take(place, &row)?;
    }
    let log = replay.end()?;
    let rows_end = len64(out) - start;
    let index_at = out.len();
    for (place, _) in &log {
        put_u32(out, *place);
    }
    put_u32(out, u32::try_from(log.len()).map_err(|_| Bad::Field(Refused::TooBig))?);
    put_u64(out, first);
    put_u64(out, rows_end);
    let crc = update(crc32(&g), out.get(index_at..).unwrap_or_default());
    put_u32(out, crc);
    Ok(())
}

/// One whole row's bytes, read by its head alone: no check of its
/// checksum, its kind or its reserved bytes, which the segment's read
/// makes.
fn row_of(bytes: &[u8]) -> Result<Row<'_>, journal::Bad> {
    let mut r = Reader::new(bytes);
    let kind = r.u8()?;
    r.take(3)?;
    let len = r.u32()?;
    let chain = r.u64()?;
    let group = Group { resource: r.take16()?, group: r.u16()? };
    // The reserved bytes and the checksum.
    r.take(6)?;
    let body = r.take(u64::from(len))?;
    if !r.is_done() {
        return Err(journal::Bad::Field(Refused::Trailing));
    }
    Ok(Row { kind, chain, group, body })
}

/// A group segment, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// Whose rows.
    pub group: Group,
    /// The first index.
    pub first: u64,
    /// The rows' bytes, from the first row to the index.
    pub rows: &'a [u8],
    /// The index: a `u32` place an entry, from the first index.
    pub index: &'a [u8],
}

impl<'a> Segment<'a> {
    /// The rows, in order, each with its place in the file.
    pub fn rows(&self) -> impl Iterator<Item = Row<'a>> + 'a {
        let mut r = Reader::new(self.rows);
        core::iter::from_fn(move || r.any_journal_row().ok())
    }

    /// The places the index holds, from the first index.
    pub fn places(&self) -> impl Iterator<Item = u32> + 'a {
        let mut r = Reader::new(self.index);
        core::iter::from_fn(move || r.u32().ok())
    }
}

/// Reads a whole group segment, `bytes` holding it and nothing more.
///
/// # Errors
/// As [`Bad`] names.
pub fn read(bytes: &[u8]) -> Result<Segment<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(FILE_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let at_group = r;
    let group = Group { resource: r.take16()?, group: r.u16()? };
    let group_bytes = r.since(at_group);
    let head = len64(bytes) - r.left();
    // The fixed tail first: it says where the rows end.
    let tail_at = r.left().checked_sub(TAIL).ok_or(Bad::Field(Refused::PastEnd))?;
    let mut t = r;
    t.take(tail_at)?;
    let entries = t.u32()?;
    let first = t.u64()?;
    let rows_end = t.u64()?;
    let crc = t.u32()?;
    let index_len = u64::from(entries) * 4;
    if rows_end < head || rows_end.checked_add(index_len) != Some(len64(bytes) - TAIL) {
        return Err(Bad::Bounds);
    }
    let rows = r.take(rows_end - head)?;
    // The index and the tail's fields before the checksum lie side by
    // side, so the checksum takes them in one run after the group.
    let at_index = r;
    let index = r.take(index_len)?;
    r.take(TAIL - 4)?;
    if update(crc32(group_bytes), r.since(at_index)) != crc {
        return Err(Bad::Crc);
    }
    let mut rr = Reader::new(rows);
    let mut replay = Replay::new(group, first, u64::from(entries));
    while !rr.is_done() {
        let place = head + len64(rows) - rr.left();
        let row = rr.any_journal_row().map_err(|e| Bad::Row(place, e))?;
        replay.take(place, &row)?;
    }
    let log = replay.end()?;
    let mut ix = Reader::new(index);
    if len64(&log) != u64::from(entries) || log.iter().any(|(p, _)| ix.u32() != Ok(*p)) {
        return Err(Bad::Index);
    }
    Ok(Segment { header, group, first, rows, index })
}
