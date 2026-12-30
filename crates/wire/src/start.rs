//! A group's `start-<n>-<word>` (spec/DISK.md 2.4, 3): what hold `n`
//! stands on, written whole by its taker.
//!
//! The file header (SHAPES 6.2, file kind 10: the epoch field holds the
//! taker's word, the member field the root's id), then the fields of
//! DISK 2.4 under one `crc`: the table's name (`text`), so a folder two
//! names share on a file system that does not tell them apart is never
//! taken for both; the copy's id (`id16`); the table's id, a
//! mark (`u8`: 0 none yet, 1 a candidate, 2 kept) and the id (`id16`, zero
//! with no mark); the hold's number and word (`u64` each); the term, the
//! vote and the commit at the take or the last save (`u64` each); the
//! newest saved rows, a flag (`u8`: 0 none, 1 some) and, with some, the
//! rows file's hold number, word, index and term (`u64` each); the older
//! ranges, a count (`u32`) and for each in the order of the holds a server
//! start's word, the first chain number that counts and the last (`u64`
//! each); and the chain number from which this holder's own lines begin
//! (`u64`).
//!
//! The file is the whole of its bytes: bytes after the checksum are
//! refused, and so is a count of ranges the bytes left cannot hold.

use alloc::string::String;
use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, put_header, Header};
use crate::num::{ix64, len64, put_u32, put_u64};
use crate::text::put_text;
use crate::{Reader, Refused};

/// The file kind of a group's `start` (the builder's pick: the next free
/// kind, SHAPES 11.4 gains it).
pub const FILE_KIND: u8 = 10;
/// The header's format version this module writes and reads.
pub const VERSION: u16 = 1;

/// The bytes of one older range: its word and two chain numbers.
const RANGE: u64 = 24;

/// Why a `start` was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The file header's refusal (6.2).
    Header(file::Bad),
    /// A field's own refusal: bytes that end inside a field, a count of
    /// ranges past the bytes left ([`Refused::BadCount`]), a name that is
    /// not UTF-8 ([`Refused::NotUtf8`]), a mark or flag out of its codes
    /// ([`Refused::BadCode`]), or bytes after the checksum
    /// ([`Refused::Trailing`]).
    Field(Refused),
    /// A checksum that is not the CRC of the fields it covers.
    Crc,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

/// The table's id as a `start` holds it (DISK 2.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    /// No id yet.
    None,
    /// A candidate, written before the store is asked.
    Candidate([u8; 16]),
    /// The table's id, kept.
    Kept([u8; 16]),
}

/// The newest saved rows: `rows-<hold>-<word>-<index>`, and the term at
/// that index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The hold number of the holder that saved them.
    pub hold: u64,
    /// That holder's word.
    pub word: u64,
    /// The index the rows stand at.
    pub index: u64,
    /// The term there.
    pub term: u64,
}

/// An older holder's lines that still count: its server start's word, and
/// its chain numbers from `lo` to `hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// The server start's word.
    pub word: u64,
    /// The first chain number that counts.
    pub lo: u64,
    /// The last.
    pub hi: u64,
}

/// A group's `start`, read or to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// The header: the taker's word and the root's id.
    pub header: Header,
    /// The table's name.
    pub name: String,
    /// The copy's id.
    pub copy: [u8; 16],
    /// The table's id.
    pub table: Table,
    /// The hold's number.
    pub hold: u64,
    /// The hold's word.
    pub word: u64,
    /// The term at the take or the last save.
    pub term: u64,
    /// The vote then: the peer voted for, 0 for none.
    pub vote: u64,
    /// The commit then.
    pub commit: u64,
    /// The newest saved rows, if any.
    pub saved: Option<Saved>,
    /// The older ranges, in the order of the holds.
    pub ranges: Vec<Range>,
    /// Where this holder's own lines begin.
    pub own_from: u64,
}

/// Appends a `start`: the header, the fields and the CRC over them.
pub fn put_start(out: &mut Vec<u8>, s: &Start) {
    put_header(out, FILE_KIND, VERSION, &s.header);
    let from = len64(out);
    put_text(out, &s.name);
    out.extend_from_slice(&s.copy);
    let (mark, id) = match s.table {
        Table::None => (0, [0; 16]),
        Table::Candidate(id) => (1, id),
        Table::Kept(id) => (2, id),
    };
    out.push(mark);
    out.extend_from_slice(&id);
    for v in [s.hold, s.word, s.term, s.vote, s.commit] {
        put_u64(out, v);
    }
    match s.saved {
        None => out.push(0),
        Some(r) => {
            out.push(1);
            for v in [r.hold, r.word, r.index, r.term] {
                put_u64(out, v);
            }
        }
    }
    put_u32(out, u32::try_from(s.ranges.len()).unwrap_or(u32::MAX));
    for r in &s.ranges {
        for v in [r.word, r.lo, r.hi] {
            put_u64(out, v);
        }
    }
    put_u64(out, s.own_from);
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
}

/// A `start`, read whole.
///
/// # Errors
/// The [`Bad`] that names the first thing that is wrong: the header, a
/// field that ends early or a count of ranges past the bytes left
/// ([`Refused::BadCount`]), the checksum, then a mark or a flag.
pub fn read_start(bytes: &[u8]) -> Result<Start, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(FILE_KIND, VERSION).map_err(Bad::Header)?;
    let from = r;
    let name = String::from(r.text()?);
    let copy = r.take16()?;
    let mark = r.u8()?;
    let id = r.take16()?;
    let [hold, word, term, vote, commit] = [r.u64()?, r.u64()?, r.u64()?, r.u64()?, r.u64()?];
    let flag = r.u8()?;
    let saved = match flag {
        0 => None,
        _ => Some(Saved { hold: r.u64()?, word: r.u64()?, index: r.u64()?, term: r.u64()? }),
    };
    let count = u64::from(r.u32()?);
    if count.saturating_mul(RANGE) > r.left() {
        return Err(Bad::Field(Refused::BadCount));
    }
    let mut ranges = Vec::with_capacity(ix64(count));
    for _ in 0..count {
        ranges.push(Range { word: r.u64()?, lo: r.u64()?, hi: r.u64()? });
    }
    let own_from = r.u64()?;
    let covered = r.since(from);
    if crc32(covered) != r.u32()? {
        return Err(Bad::Crc);
    }
    if r.left() != 0 {
        return Err(Bad::Field(Refused::Trailing));
    }
    let table = match mark {
        0 if id == [0; 16] => Table::None,
        1 => Table::Candidate(id),
        2 => Table::Kept(id),
        _ => return Err(Bad::Field(Refused::BadCode)),
    };
    if flag > 1 {
        return Err(Bad::Field(Refused::BadCode));
    }
    Ok(Start { header, name, copy, table, hold, word, term, vote, commit, saved, ranges, own_from })
}
