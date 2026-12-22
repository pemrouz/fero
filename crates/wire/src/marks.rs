//! Slice 2's two marks on a group copy (SHAPES 6.11; spec/HEAL.md 2.12,
//! 3.1; `disk-incarnation.1`, `par-repair.6`).
//!
//! **The bad marks** (file kind 7). The file header (6.2); the group (18
//! bytes); the count (`varint`, 1 or more); for each mark the index and
//! the term of a bad batch (`u64` each), the index rising; then a `crc`
//! over the group, the count and the marks.
//!
//! **The unsure mark** (file kind 8). The file header, the group and a
//! `crc` over the group. Its being there is the mark, so a checksum that
//! fails, the header's own or the group's, does not refuse it: the read
//! says the bytes are not sound ([`Unsure::sound`]), and a copy that cannot
//! tell stays unsure. A header of another kind or version is still
//! refused: it is not this mark's file.
//!
//! Each file is the whole of its bytes: bytes after the checksum are
//! refused.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, put_header, Header};
use crate::num::{ix64, len64, put_u16, put_u32, put_u64, put_varint};
use crate::tape::Group;
use crate::{Reader, Refused};

/// The file kind of the bad marks (SHAPES 11.4).
pub const BAD_KIND: u8 = 7;
/// The file kind of the unsure mark (SHAPES 11.4).
pub const UNSURE_KIND: u8 = 8;
/// The header's format version this module writes and reads, for both
/// files.
pub const FILE_VERSION: u16 = 1;

/// Why a mark file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The file header's refusal (6.2).
    Header(file::Bad),
    /// A field's own refusal: bytes that end inside a field, a count of
    /// none ([`Refused::BadCount`]), or bytes after the checksum
    /// ([`Refused::Trailing`]).
    Field(Refused),
    /// A bad marks' checksum that is not the CRC of the fields it covers.
    Crc,
    /// Marks whose indexes do not rise.
    Order,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

/// One bad batch, named as its row's head names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The batch's Raft index.
    pub index: u64,
    /// The batch's Raft term.
    pub term: u64,
}

/// The bad marks (SHAPES 6.11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadMarks {
    /// The file header's epoch and member id.
    pub header: Header,
    /// Field 2: whose marks.
    pub group: Group,
    /// Field 4: the marks, one or more, the index rising.
    pub marks: Vec<Mark>,
}

/// The unsure mark (SHAPES 6.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsure {
    /// The file header's epoch and member id. Trust them only when
    /// [`Unsure::sound`].
    pub header: Header,
    /// The group the bytes name. Trust it only when [`Unsure::sound`].
    pub group: Group,
    /// Whether both checksums hold: the header's own, and the one over the
    /// group. A mark whose bytes are not sound is still the mark.
    pub sound: bool,
}

fn put_group(out: &mut Vec<u8>, g: &Group) {
    out.extend_from_slice(&g.resource);
    put_u16(out, g.group);
}

fn group(r: &mut Reader<'_>) -> Result<Group, Refused> {
    Ok(Group { resource: r.take16()?, group: r.u16()? })
}

/// Marks that the file holds in its one form: one or more, the index
/// rising.
fn check(marks: &[Mark]) -> Result<(), Bad> {
    if marks.is_empty() {
        return Err(Bad::Field(Refused::BadCount));
    }
    if marks.windows(2).any(|w| w.first().map(|m| m.index) >= w.get(1).map(|m| m.index)) {
        return Err(Bad::Order);
    }
    Ok(())
}

/// Appends the bad marks: the header (file kind 7), the group, the count,
/// the marks and the CRC over them.
///
/// # Errors
/// [`Bad::Field`] with [`Refused::BadCount`] for no mark, and
/// [`Bad::Order`] for marks whose indexes do not rise; nothing is written
/// then.
pub fn put_bad_marks(out: &mut Vec<u8>, m: &BadMarks) -> Result<(), Bad> {
    check(&m.marks)?;
    put_header(out, BAD_KIND, FILE_VERSION, &m.header);
    let from = len64(out);
    put_group(out, &m.group);
    put_varint(out, len64(&m.marks));
    for mark in &m.marks {
        put_u64(out, mark.index);
        put_u64(out, mark.term);
    }
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
    Ok(())
}

/// Appends the unsure mark: the header (file kind 8), the group and the
/// CRC over it.
pub fn put_unsure(out: &mut Vec<u8>, header: &Header, g: &Group) {
    put_header(out, UNSURE_KIND, FILE_VERSION, header);
    let from = len64(out);
    put_group(out, g);
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
}

/// The bad marks, read whole.
///
/// # Errors
/// The [`Bad`] that names the first thing that is wrong: the header, a
/// field that ends early, the checksum, then the count and the order.
pub fn read_bad_marks(bytes: &[u8]) -> Result<BadMarks, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(BAD_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let from = r;
    let group = group(&mut r)?;
    let count = r.varint()?;
    // Each mark is 16 bytes: a count past what is left ends inside a mark,
    // so it is refused before anything is kept for it.
    if count > r.left() / 16 {
        return Err(Bad::Field(Refused::PastEnd));
    }
    let mut marks = Vec::new();
    for _ in 0..count {
        marks.push(Mark { index: r.u64()?, term: r.u64()? });
    }
    let covered = r.since(from);
    let crc = r.u32()?;
    if crc32(covered) != crc {
        return Err(Bad::Crc);
    }
    if r.left() != 0 {
        return Err(Bad::Field(Refused::Trailing));
    }
    check(&marks)?;
    Ok(BadMarks { header, group, marks })
}

/// A header [`Reader::file_header`] refused for its own checksum alone, so
/// whole, of the kind and version asked: its epoch and member id, read with
/// no check, the reader moved past it.
fn header_unchecked(r: &mut Reader<'_>) -> Result<Header, Refused> {
    // The magic, the kind, the version and the reserved byte.
    r.take(8)?;
    let epoch = r.u64()?;
    let member = r.take16()?;
    r.u32()?;
    Ok(Header { epoch, member })
}

/// The unsure mark, read whole. A checksum that fails, the header's own or
/// the group's, gives the mark with `sound` false, never a refusal.
///
/// # Errors
/// The header's refusal for a wrong magic, kind, version or reserved byte,
/// or bytes that end inside it; bytes that end inside the group or the
/// checksum, or bytes after it.
pub fn read_unsure(bytes: &[u8]) -> Result<Unsure, Bad> {
    let mut r = Reader::new(bytes);
    let (header, head_sound) = match r.file_header(UNSURE_KIND, FILE_VERSION) {
        Ok(h) => (h, true),
        // Every other field was read and judged first, so the header is
        // whole and the mark's: its checksum alone failed.
        Err(file::Bad::HeaderCrc) => (header_unchecked(&mut r)?, false),
        Err(e) => return Err(Bad::Header(e)),
    };
    let from = r;
    let group = group(&mut r)?;
    let covered = r.since(from);
    let crc = r.u32()?;
    if r.left() != 0 {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(Unsure { header, group, sound: head_sound && crc32(covered) == crc })
}
