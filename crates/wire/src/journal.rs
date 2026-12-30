//! A journal segment and its rows (SHAPES 6.3, 6.6, 11.5): what a server's
//! journal holds on disk, and the stand-in journal the world keeps for the
//! recorder's pointers (`spec/RECORDER.md` 2.3).
//!
//! **A segment.** SHAPES 6.2's header, file kind 2, then the first row's
//! chain number (`u64`), the "from the reserve" byte (0 or 1), then rows.
//!
//! **A row.** A 40-byte head: the kind (`u8`, 1 an entry, 2 a term and
//! vote, 3 a cut), 3 reserved bytes, the body's length (`u32`), the chain
//! number (`u64`), the group (18 bytes, SHAPES 2), 2 reserved bytes, then a
//! CRC. The CRC covers the head's first 36 bytes, and more by kind: for
//! kinds 2 and 3 the body, whose length is fixed: 24 bytes (term, vote,
//! commit, each a `u64`) and 16 (the last offset and index kept); for kind
//! 1, an entry (spec/SHELL.md 3.1), the entry's index and term (`u64` each)
//! and its type (`u8`: 0 Raft's own empty entry, 1 a batch), the body's
//! first 17 bytes. A type 1 entry's body goes on with the batch whole,
//! which has its own checksum: this module does not read it, since finding
//! a damaged batch is the batch checksum's job (`batch-checksum`), not the
//! row's.
//!
//! **The reader.** Strict: each row's chain number is one more than the row
//! before it, from the segment's first. Bytes that end inside a row's head
//! or body, at the very end, are a torn last row: [`read`] cuts them and
//! counts them, as boot does (`journal.5`). A row's head checksum is
//! checked before the rest of its body is taken, so a length gone wrong in
//! a whole row is refused, never read as a torn end.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, Header};
use crate::num::{ix, ix64, len32, len64, put_u16, put_u32, put_u64};
use crate::tape::Group;
use crate::{Reader, Refused};

/// SHAPES 11.4: a journal segment is file kind 2.
pub const FILE_KIND: u8 = 2;

/// SHAPES 6.2 field 3: the segment's format version, 3 since the header's
/// epoch field holds the server start's word and its member field the
/// root's id (spec/DISK.md 3), 2 before since a record that sets an end
/// holds its length (SHAPES 5.2 field 15). A reader refuses any other, 1
/// and 2 among them, so a root of the older tree is refused, not misread.
pub const VERSION: u16 = 3;

/// A row's head: kind 1, reserved 3, length 4, chain 8, group 18, reserved
/// 2, checksum 4.
pub const ROW_HEAD: u32 = 40;

/// SHAPES 11.5: the row kinds.
pub mod kind {
    /// An entry: its index, its term and its type, then for type 1 a batch
    /// (SHAPES 6.3 field 8, 5.3).
    pub const ENTRY: u8 = 1;
    /// A term and vote (SHAPES 6.4).
    pub const TERM_VOTE: u8 = 2;
    /// A cut (SHAPES 6.5).
    pub const CUT: u8 = 3;
}

/// The body's length of a term and vote row: term, vote and commit.
pub const TERM_VOTE_LEN: u32 = 24;

/// The body's length of a cut row: the last offset and the last index kept.
pub const CUT_LEN: u32 = 16;

/// The first bytes of an entry row's body, under the row's checksum: the
/// index, the term and the type.
pub const ENTRY_HEAD: u32 = 17;

/// SHAPES 6.3 field 8: an entry's type.
pub mod entry {
    /// Raft's own empty entry, which holds no batch.
    pub const EMPTY: u8 = 0;
    /// A batch, whole, after the type.
    pub const BATCH: u8 = 1;
}

/// An entry row's body, read: its index, its term, and its batch, none for
/// Raft's own empty entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// The entry's Raft index.
    pub index: u64,
    /// Its Raft term.
    pub term: u64,
    /// Its batch, whole; `None` for type 0.
    pub batch: Option<&'a [u8]>,
}

/// A segment's head: its file header, the first row's chain number, and
/// whether it was opened from the reserve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// SHAPES 6.2's header.
    pub header: Header,
    /// The chain number of the first row.
    pub first: u64,
    /// Opened from the reserve (`journal.14`; slice 2).
    pub reserve: bool,
}

/// One row, its body a slice of the bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// SHAPES 11.5's kind.
    pub kind: u8,
    /// Its chain number.
    pub chain: u64,
    /// The group it belongs to.
    pub group: Group,
    /// The body: a batch, a term and vote, or a cut.
    pub body: &'a [u8],
}

impl<'a> Row<'a> {
    /// An entry row's index, term and batch, read from its body; `None` for
    /// a row of another kind, or a body [`Reader::journal_row`] would refuse.
    #[must_use]
    pub fn entry(&self) -> Option<Entry<'a>> {
        if self.kind != kind::ENTRY {
            return None;
        }
        let (fields, batch) = self.body.split_at_checked(ix(ENTRY_HEAD))?;
        let index = u64::from_le_bytes(fields.get(..8)?.try_into().ok()?);
        let term = u64::from_le_bytes(fields.get(8..16)?.try_into().ok()?);
        match (fields.get(16), batch.is_empty()) {
            (Some(&entry::EMPTY), true) => Some(Entry { index, term, batch: None }),
            (Some(&entry::BATCH), false) => Some(Entry { index, term, batch: Some(batch) }),
            _ => None,
        }
    }
}

/// Why journal bytes were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// A field's own refusal: bytes that end inside a field.
    Field(Refused),
    /// A header whose first four bytes are not the magic.
    Magic,
    /// A header whose file kind is not [`FILE_KIND`].
    FileKind,
    /// A header whose format version this reader cannot read.
    Version,
    /// A header whose reserved byte is not zero.
    Reserved,
    /// A header whose checksum is not the CRC of its fields 1 to 6.
    HeaderCrc,
    /// A segment's "from the reserve" byte that is not 0 or 1.
    Reserve,
    /// A row's kind that SHAPES 11.5 does not give: 0, or past 3.
    Kind,
    /// A row whose reserved bytes are not zero.
    RowReserved,
    /// A term and vote, or a cut, whose body is not its fixed length; an
    /// entry shorter than its index, term and type, of type 0 with more, or
    /// of type 1 with no batch.
    BodyLength,
    /// An entry whose type is not 0 or 1.
    EntryType,
    /// A row whose checksum is not the CRC of what it covers.
    RowCrc,
    /// A chain number that is not one more than the row before it, or a
    /// segment whose first chain number is 0 or whose rows run past 2^64.
    Chain,
    /// An install row's "log kept" byte that is not 0 or 1 (SHAPES 6.7;
    /// slice 2's, read by [`crate::rows`]).
    LogKept,
    /// A member change's kind that is not 0, 1 or 3 (SHAPES 7.4, an entry
    /// of type 2), or a joint change's count or kinds that do not decode
    /// (type 3; slice 2's, read by [`crate::rows`]).
    Change,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

impl From<file::Bad> for Bad {
    fn from(b: file::Bad) -> Self {
        match b {
            file::Bad::Field(r) => Bad::Field(r),
            file::Bad::Magic => Bad::Magic,
            file::Bad::FileKind => Bad::FileKind,
            file::Bad::Version => Bad::Version,
            file::Bad::Reserved => Bad::Reserved,
            file::Bad::HeaderCrc => Bad::HeaderCrc,
        }
    }
}

/// Appends a segment's head: the file header (file kind 2, version 3), the
/// first chain number and the "from the reserve" byte.
pub fn put_segment(out: &mut Vec<u8>, s: &Segment) {
    file::put_header(out, FILE_KIND, VERSION, &s.header);
    put_u64(out, s.first);
    out.push(u8::from(s.reserve));
}

/// Appends one row: its head, with the checksum over what SHAPES 6.3 says,
/// then its body. An entry's body is its index, term and type, then its
/// batch ([`put_entry`] writes one from its parts).
///
/// # Panics
/// When the body is 2^32 bytes or more, which a `u32` length cannot hold.
pub fn put_row(out: &mut Vec<u8>, r: &Row<'_>) {
    let len = len32(r.body).expect("a journal row's body is below 2^32 bytes");
    let covered = if r.kind == kind::ENTRY { r.body.get(..ix(ENTRY_HEAD)).unwrap_or(r.body) } else { r.body };
    put_head(out, r.kind, len, r.chain, &r.group, covered);
    out.extend_from_slice(r.body);
}

/// Appends an entry row from its parts, with no body made first: the
/// index, the term, the type (1 with a batch, 0 with none), then the batch.
///
/// # Panics
/// When the batch is 2^32 - 17 bytes or more.
pub fn put_entry(out: &mut Vec<u8>, chain: u64, group: &Group, e: &Entry<'_>) {
    let batch = e.batch.unwrap_or_default();
    let len = len32(batch).and_then(|n| n.checked_add(ENTRY_HEAD)).expect("a journal row's body is below 2^32 bytes");
    let mut fields = [0u8; 17];
    fields[..8].copy_from_slice(&e.index.to_le_bytes());
    fields[8..16].copy_from_slice(&e.term.to_le_bytes());
    fields[16] = if e.batch.is_some() { entry::BATCH } else { entry::EMPTY };
    put_head(out, kind::ENTRY, len, chain, group, &fields);
    out.extend_from_slice(&fields);
    out.extend_from_slice(batch);
}

/// Appends a row's head: fields 1 to 6, then the checksum over them and
/// `covered`, the part of the body the kind puts under it.
fn put_head(out: &mut Vec<u8>, k: u8, len: u32, chain: u64, group: &Group, covered: &[u8]) {
    let from = put_head_fields(out, k, len, chain, group);
    let crc = out.get(ix64(from)..).map_or(0, |head| crc_over(head, covered));
    put_u32(out, crc);
}

/// Appends a row head's fields 1 to 6, and gives where they start: the
/// checksum after them is the caller's to work out and write. Slice 2's
/// rows ([`crate::rows`]) write their heads by it too.
pub(crate) fn put_head_fields(out: &mut Vec<u8>, k: u8, len: u32, chain: u64, group: &Group) -> u64 {
    let from = len64(out);
    out.push(k);
    out.extend_from_slice(&[0, 0, 0]);
    put_u32(out, len);
    put_u64(out, chain);
    out.extend_from_slice(&group.resource);
    put_u16(out, group.group);
    out.extend_from_slice(&[0, 0]);
    from
}

/// The index of the last record a batch holds: SHAPES 5.3's base offset
/// (field 5) plus its count (field 8), less one; `None` for bytes too
/// short to hold them or a count of 0. A journal's cut row names the last
/// offset it keeps by it (SHAPES 6.5 field 1). The checksum is not read.
#[must_use]
pub fn last_offset(batch: &[u8]) -> Option<u64> {
    let base = u64::from_le_bytes(batch.get(30..38)?.try_into().ok()?);
    let count = u32::from_le_bytes(batch.get(47..51)?.try_into().ok()?);
    base.checked_add(u64::from(count))?.checked_sub(1).filter(|_| count > 0)
}

/// The CRC of `head` then `body`, as one run of bytes.
fn crc_over(head: &[u8], body: &[u8]) -> u32 {
    crate::crc::combine(crc32(head), crc32(body), len64(body))
}

impl<'a> Reader<'a> {
    /// A segment's head, checked whole. The reader moves only when it reads.
    ///
    /// # Errors
    /// The [`Bad`] that names the first field that is wrong.
    pub fn journal_segment(&mut self) -> Result<Segment, Bad> {
        let mut r = *self;
        let header = r.file_header(FILE_KIND, VERSION)?;
        let first = r.u64()?;
        let reserve = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err(Bad::Reserve),
        };
        if first == 0 {
            return Err(Bad::Chain);
        }
        *self = r;
        Ok(Segment { header, first, reserve })
    }

    /// One row, read strictly. The reader moves only when it reads.
    ///
    /// # Errors
    /// The [`Bad`] that names what was wrong; [`Bad::Field`] of
    /// [`Refused::PastEnd`] when the bytes end inside the row.
    pub fn journal_row(&mut self) -> Result<Row<'a>, Bad> {
        let mut r = *self;
        let head = r.take(u64::from(ROW_HEAD))?;
        let mut h = Reader::new(head);
        let k = h.u8()?;
        let reserved = h.take(3)?;
        let len = h.u32()?;
        let chain = h.u64()?;
        let resource = h.take(16)?;
        let group = h.u16()?;
        let reserved2 = h.take(2)?;
        let covered = h.since(Reader::new(head));
        let crc = h.u32()?;
        if !(kind::ENTRY..=kind::CUT).contains(&k) {
            return Err(Bad::Kind);
        }
        if reserved != [0, 0, 0] || reserved2 != [0, 0] {
            return Err(Bad::RowReserved);
        }
        let fixed = match k {
            kind::ENTRY if len < ENTRY_HEAD => return Err(Bad::BodyLength),
            kind::ENTRY => ENTRY_HEAD,
            kind::TERM_VOTE => TERM_VOTE_LEN,
            _ => CUT_LEN,
        };
        if k != kind::ENTRY && len != fixed {
            return Err(Bad::BodyLength);
        }
        let at_body = r;
        let under = r.take(u64::from(fixed))?;
        if crc_over(covered, under) != crc {
            return Err(Bad::RowCrc);
        }
        if k == kind::ENTRY {
            match under.get(16) {
                Some(&entry::EMPTY) if len != ENTRY_HEAD => return Err(Bad::BodyLength),
                Some(&entry::BATCH) if len == ENTRY_HEAD => return Err(Bad::BodyLength),
                Some(&entry::EMPTY | &entry::BATCH) => {}
                _ => return Err(Bad::EntryType),
            }
        }
        r.take(u64::from(len.saturating_sub(fixed)))?;
        let body = r.since(at_body);
        let mut id = [0u8; 16];
        id.copy_from_slice(resource);
        *self = r;
        Ok(Row { kind: k, chain, group: Group { resource: id, group }, body })
    }
}

/// A segment read whole and strictly by [`read`]: its head, its rows'
/// bytes, and how many bytes of a torn last row were cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read<'a> {
    /// The segment's head.
    pub segment: Segment,
    /// Every whole row, each already read strictly.
    pub rows: &'a [u8],
    /// How many rows.
    pub count: u64,
    /// How many bytes at the end were a torn last row, and cut.
    pub torn: u64,
}

/// Where a segment was refused, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The byte offset where the head, or the row, that is wrong starts.
    pub at: u64,
    /// What was wrong.
    pub why: Bad,
}

/// Reads a segment file whole and strictly: the head, then every row, each
/// chain number one more than the last. A torn last row is cut and counted
/// ([`Read::torn`]); any other wrong byte refuses the segment, saying where.
///
/// # Errors
/// A [`Refusal`]: the offset of the head or row that is wrong, and why.
pub fn read(bytes: &[u8]) -> Result<Read<'_>, Refusal> {
    let mut r = Reader::new(bytes);
    let segment = r.journal_segment().map_err(|why| Refusal { at: 0, why })?;
    let start = r;
    let mut next = Some(segment.first);
    let mut count = 0;
    loop {
        let at = len64(bytes) - r.left();
        if r.is_done() {
            return Ok(Read { segment, rows: r.since(start), count, torn: 0 });
        }
        match r.journal_row() {
            Ok(row) => {
                if Some(row.chain) != next {
                    return Err(Refusal { at, why: Bad::Chain });
                }
                next = row.chain.checked_add(1);
                count += 1;
            }
            Err(Bad::Field(Refused::PastEnd)) => {
                return Ok(Read { segment, rows: r.since(start), count, torn: r.left() });
            }
            Err(why) => return Err(Refusal { at, why }),
        }
    }
}

impl<'a> Read<'a> {
    /// The rows, in order. They were read strictly by [`read`].
    #[must_use]
    pub const fn iter(&self) -> Rows<'a> {
        Rows(Reader::new(self.rows))
    }
}

/// The rows of a [`Read`], in order.
#[derive(Clone, Copy, Debug)]
pub struct Rows<'a>(Reader<'a>);

impl<'a> Iterator for Rows<'a> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        self.0.journal_row().ok()
    }
}
