//! A journal segment and its rows (SHAPES 6.3, 6.6, 11.5): what a server's
//! journal holds on disk, and, in slice 1a, the stand-in journal the world
//! keeps for the recorder's pointers (`spec/RECORDER.md` 2.3, as built at
//! R4).
//!
//! **A segment.** SHAPES 6.2's header, file kind 2, then the first row's
//! chain number (`u64`), the "from the reserve" byte (0 or 1), then rows.
//!
//! **A row.** A 40-byte head: the kind (`u8`, 1 a batch, 2 a term and vote,
//! 3 a cut), 3 reserved bytes, the body's length (`u32`), the chain number
//! (`u64`), the group (18 bytes, SHAPES 2), 2 reserved bytes, then a CRC.
//! The CRC covers the head's first 36 bytes; for kinds 2 and 3 it covers
//! the body after them too, whose length is fixed: 24 bytes (term, vote,
//! commit, each a `u64`) and 16 (the last offset and index kept). A batch's
//! body is the batch whole, which has its own checksum: this module does not
//! read it, since finding a damaged batch is the batch checksum's job
//! (`batch-checksum`), not the row's.
//!
//! **The reader.** Strict: each row's chain number is one more than the row
//! before it, from the segment's first. Bytes that end inside a row's head
//! or body, at the very end, are a torn last row: [`read`] cuts them and
//! counts them, as boot does (`journal.5`). A kind 1 row's head checksum is
//! checked before its body is taken, so a length gone wrong in a whole row
//! is refused, never read as a torn end.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, Header};
use crate::num::{len32, len64, put_u16, put_u32, put_u64};
use crate::tape::Group;
use crate::{Reader, Refused};

/// SHAPES 11.4: a journal segment is file kind 2.
pub const FILE_KIND: u8 = 2;

/// SHAPES 6.2 field 3: the segment's format version.
pub const VERSION: u16 = 1;

/// A row's head: kind 1, reserved 3, length 4, chain 8, group 18, reserved
/// 2, checksum 4.
pub const ROW_HEAD: u32 = 40;

/// SHAPES 11.5: the row kinds.
pub mod kind {
    /// A batch (SHAPES 5.3).
    pub const BATCH: u8 = 1;
    /// A term and vote (SHAPES 6.4).
    pub const TERM_VOTE: u8 = 2;
    /// A cut (SHAPES 6.5).
    pub const CUT: u8 = 3;
}

/// The body's length of a term and vote row: term, vote and commit.
pub const TERM_VOTE_LEN: u32 = 24;

/// The body's length of a cut row: the last offset and the last index kept.
pub const CUT_LEN: u32 = 16;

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
    /// A term and vote, or a cut, whose body is not its fixed length.
    BodyLength,
    /// A row whose checksum is not the CRC of what it covers.
    RowCrc,
    /// A chain number that is not one more than the row before it, or a
    /// segment whose first chain number is 0 or whose rows run past 2^64.
    Chain,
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

/// Appends a segment's head: the file header (file kind 2, version 1), the
/// first chain number and the "from the reserve" byte.
pub fn put_segment(out: &mut Vec<u8>, s: &Segment) {
    file::put_header(out, FILE_KIND, VERSION, &s.header);
    put_u64(out, s.first);
    out.push(u8::from(s.reserve));
}

/// Appends one row: its head, with the checksum over what SHAPES 6.3 says,
/// then its body.
///
/// # Panics
/// When the body is 2^32 bytes or more, which a `u32` length cannot hold.
pub fn put_row(out: &mut Vec<u8>, r: &Row<'_>) {
    let len = len32(r.body).expect("a journal row's body is below 2^32 bytes");
    let mut head = Vec::with_capacity(40);
    head.push(r.kind);
    head.extend_from_slice(&[0, 0, 0]);
    put_u32(&mut head, len);
    put_u64(&mut head, r.chain);
    head.extend_from_slice(&r.group.resource);
    put_u16(&mut head, r.group.group);
    head.extend_from_slice(&[0, 0]);
    let crc = if r.kind == kind::BATCH { crc32(&head) } else { crc_over(&head, r.body) };
    out.extend_from_slice(&head);
    put_u32(out, crc);
    out.extend_from_slice(r.body);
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
        if !(kind::BATCH..=kind::CUT).contains(&k) {
            return Err(Bad::Kind);
        }
        if reserved != [0, 0, 0] || reserved2 != [0, 0] {
            return Err(Bad::RowReserved);
        }
        if k == kind::BATCH {
            if crc32(covered) != crc {
                return Err(Bad::RowCrc);
            }
        } else if len != if k == kind::TERM_VOTE { TERM_VOTE_LEN } else { CUT_LEN } {
            return Err(Bad::BodyLength);
        }
        let body = r.take(u64::from(len))?;
        if k != kind::BATCH && crc_over(covered, body) != crc {
            return Err(Bad::RowCrc);
        }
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
