//! A local snapshot's file (SHAPES 6.8 and 9; spec/HEAL.md 2.10, 3.5),
//! slice 2's: the file header (6.2, file kind 4), then section 9 from its
//! field 2 on.
//!
//! **The bytes, in order.** The format (`u16`, 1: rows as key, version and
//! bytes, 11.9); the group (18 bytes); the last index and term (`u64`
//! each); the members, voters then learners, each a `varint` count then a
//! peer id `u64` each, rising; the cursor, one position a slot held (3.3
//! fields 4 to 6); then fields 9 and 10, which SHAPES puts before the rows
//! so a reader checks the head before it reads a row: the digest (`u64`,
//! FNV-1a 64 over field 7's bytes, its blocks and checksums, the ending
//! block among them) and the head's checksum (`crc` over fields 2 to 6
//! and 9, which lie side by side). Then field 7, the rows, and field 8,
//! L2's five tables: the streams, the fence table, the caller keys, the
//! last writer time and the sessions ended. Then the file ends.
//!
//! **Blocks.** The rows, and each table's entries, come in blocks: a
//! `varint` count, the rows, then a `crc` over the count's bytes and the
//! rows'; a block of count 0, with its `crc`, ends them. A block ends after
//! the first row that brings its bytes to 64 KiB or more, or after the last
//! row, so two copies cut the same rows into the same blocks; each block
//! but the ending one holds a row or more.
//!
//! **One legal form.** The format is 1. Rows rise by slot, then by their
//! key's encoded bytes, and no key is there twice. Streams rise by slot
//! then stream, a stream's kept answers by number, sessions by id. A kept
//! answer's code is one 11.7 names, its flags bits 0 to 2 with not both 1
//! and 2. The writer time table holds exactly one entry. The fence table
//! and the caller keys table are empty until slices 4 and 6, which draw
//! the order of their entries; until then an entry there is refused
//! ([`Bad::NotYet`]). Each refusal is named by [`Bad`].

use alloc::vec::Vec;

use crate::answer::is_named;
use crate::crc::crc32;
use crate::cursor::{put_slots, Empty, Slots};
use crate::file::{self, put_header, Header};
use crate::num::{len64, put_u16, put_u32, put_u64, put_varint};
use crate::raft_heal::{put_peers, Peers};
use crate::slot::{fnv1a64, SLOTS, SLOT_MASK};
use crate::tape::Group;
use crate::text::put_bytes;
use crate::value::Keys;
use crate::version::put_position;
use crate::{Reader, Refused, Version};

/// The file kind of a local snapshot (SHAPES 11.4).
pub const FILE_KIND: u8 = 4;
/// The header's format version this module writes and reads.
pub const FILE_VERSION: u16 = 1;
/// Section 9 field 2's format: rows as key, version and bytes (11.9).
pub const FORMAT: u16 = 1;
/// A block ends after the row that brings its bytes to this or more.
pub const BLOCK: u64 = 1 << 16;

/// A kept answer's flag bit 0: skipped.
pub const SKIPPED: u8 = 1;
/// A kept answer's flag bit 1: the version follows.
pub const HAS_VERSION: u8 = 1 << 1;
/// A kept answer's flag bit 2: the current version follows.
pub const HAS_CURRENT: u8 = 1 << 2;

/// Why a snapshot file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The file header's refusal (6.2).
    Header(file::Bad),
    /// A field's own refusal: bytes that end inside a field, or a field
    /// not in its one form.
    Field(Refused),
    /// A format other than 1.
    Format,
    /// A head checksum that is not the CRC of fields 2 to 6 and 9.
    HeadCrc,
    /// A block's checksum that is not the CRC of its count and rows.
    BlockCrc,
    /// A block not cut where the rule cuts it.
    Cut,
    /// Rows, streams, answers or sessions out of their order, or a key
    /// there twice.
    Order,
    /// A digest that is not the FNV-1a 64 of the rows' bytes.
    Digest,
    /// A writer time table without exactly one entry.
    WriterTime,
    /// An entry in the fence table or the caller keys table, whose order
    /// a later slice draws.
    NotYet,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

/// One row (field 7): its key's list as encoded (a count, then the steps),
/// its version and its value's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// The row key's list, its count first (5.1 field 2).
    pub key: &'a [u8],
    /// Its version.
    pub version: Version,
    /// Its value's bytes (section 4).
    pub bytes: &'a [u8],
}

/// One kept answer of a stream (field 8, table 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Its number in the stream.
    pub number: u64,
    /// The Raft index of the entry that holds its record.
    pub index: u64,
    /// Its code (11.7), 0 for done.
    pub code: u8,
    /// Flag bit 0.
    pub skipped: bool,
    /// The version (bit 1) or the current version (bit 2) that follows.
    pub position: Option<(u8, Version)>,
}

/// One stream (field 8, table 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// Its slot.
    pub slot: u16,
    /// Its stream.
    pub stream: u64,
    /// Its high mark.
    pub high: u64,
    /// Its floor.
    pub floor: u64,
    /// Its kept answers, by number rising.
    pub answers: Vec<Answer>,
}

/// A snapshot, to write.
#[derive(Clone, Copy, Debug)]
pub struct Snapshot<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// Whose rows.
    pub group: Group,
    /// The last index it holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The voters there, rising.
    pub voters: &'a [u64],
    /// The learners there, rising.
    pub learners: &'a [u64],
    /// One position a slot held, the slots rising.
    pub cursor: &'a [(u16, Version)],
    /// The rows, in their order.
    pub rows: &'a [Row<'a>],
    /// The streams, in their order.
    pub streams: &'a [Stream],
    /// The last writer time, milliseconds since 1970.
    pub writer_time: u64,
    /// The sessions ended in the group, rising.
    pub sessions: &'a [u64],
}

/// The blocks of one run of entries, as the writer cuts them.
struct Blocks {
    block: Vec<u8>,
    count: u64,
}

impl Blocks {
    const fn new() -> Self {
        Blocks { block: Vec::new(), count: 0 }
    }

    /// Writes the block held, if it holds a row, or the ending block.
    fn flush(&mut self, out: &mut Vec<u8>) {
        let from = out.len();
        put_varint(out, self.count);
        out.extend_from_slice(&self.block);
        let crc = crc32(out.get(from..).unwrap_or_default());
        put_u32(out, crc);
        self.block.clear();
        self.count = 0;
    }

    /// Adds one entry, written by `put`; ends the block once its bytes
    /// reach [`BLOCK`].
    fn entry(&mut self, out: &mut Vec<u8>, put: impl FnOnce(&mut Vec<u8>)) {
        put(&mut self.block);
        self.count += 1;
        if len64(&self.block) >= BLOCK {
            self.flush(out);
        }
    }

    /// Ends the run: the block held, then the ending block.
    fn end(mut self, out: &mut Vec<u8>) {
        if self.count != 0 {
            self.flush(out);
        }
        self.flush(out);
    }
}

fn put_answer(out: &mut Vec<u8>, a: &Answer) {
    put_varint(out, a.number);
    put_u64(out, a.index);
    out.push(a.code);
    let bit = a.position.map_or(0, |(bit, _)| bit);
    out.push(u8::from(a.skipped) | bit);
    if let Some((_, v)) = a.position {
        put_position(out, v);
    }
}

/// Appends a whole snapshot file: the header, the head with its digest
/// and checksum filled once the rows are written, the rows and the five
/// tables in blocks. It writes what it is given; the read is the check.
pub fn put_snapshot(out: &mut Vec<u8>, s: &Snapshot<'_>) {
    put_header(out, FILE_KIND, FILE_VERSION, &s.header);
    let head = out.len();
    put_u16(out, FORMAT);
    out.extend_from_slice(&s.group.resource);
    put_u16(out, s.group.group);
    put_u64(out, s.index);
    put_u64(out, s.term);
    put_peers(out, s.voters);
    put_peers(out, s.learners);
    put_slots(out, s.cursor);
    let digest_at = out.len();
    put_u64(out, 0);
    put_u32(out, 0);
    let rows_at = out.len();
    let mut rows = Blocks::new();
    for r in s.rows {
        rows.entry(out, |b| {
            b.extend_from_slice(r.key);
            put_position(b, r.version);
            put_bytes(b, r.bytes);
        });
    }
    rows.end(out);
    let digest = fnv1a64(out.get(rows_at..).unwrap_or_default());
    let mut streams = Blocks::new();
    for st in s.streams {
        streams.entry(out, |b| {
            put_u16(b, st.slot);
            put_u64(b, st.stream);
            put_varint(b, st.high);
            put_varint(b, st.floor);
            put_varint(b, len64(&st.answers));
            for a in &st.answers {
                put_answer(b, a);
            }
        });
    }
    streams.end(out);
    // The fence table and the caller keys: empty until slices 4 and 6.
    Blocks::new().end(out);
    Blocks::new().end(out);
    let mut time = Blocks::new();
    time.entry(out, |b| put_u64(b, s.writer_time));
    time.end(out);
    let mut sessions = Blocks::new();
    for &id in s.sessions {
        sessions.entry(out, |b| put_u64(b, id));
    }
    sessions.end(out);
    if let Some(d) = out.get_mut(digest_at..digest_at + 8) {
        d.copy_from_slice(&digest.to_le_bytes());
    }
    let crc = crc32(out.get(head..digest_at + 8).unwrap_or_default());
    if let Some(c) = out.get_mut(digest_at + 8..digest_at + 12) {
        c.copy_from_slice(&crc.to_le_bytes());
    }
}

/// A snapshot file, read: the head's fields, and each run of entries as
/// its blocks' bytes, walked by the iterators below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// Whose rows.
    pub group: Group,
    /// The last index it holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The voters there.
    pub voters: Peers<'a>,
    /// The learners there.
    pub learners: Peers<'a>,
    /// The cursor.
    pub cursor: Slots<'a>,
    /// The digest, checked.
    pub digest: u64,
    /// Field 7's bytes: the rows' blocks, the ending block among them.
    pub rows: &'a [u8],
    /// Table 1's blocks.
    pub streams: &'a [u8],
    /// Table 4's one entry.
    pub writer_time: u64,
    /// Table 5's blocks.
    pub sessions: &'a [u8],
}

/// The entries of one run of blocks, read again: each block's count, then
/// its entries, each read by `item`, then its checksum.
fn entries<'a, T>(bytes: &'a [u8], mut item: impl FnMut(&mut Reader<'a>) -> Result<T, Bad>) -> Vec<T> {
    let mut out = Vec::new();
    let mut r = Reader::new(bytes);
    while let Ok(count) = r.varint() {
        for _ in 0..count {
            match item(&mut r) {
                Ok(x) => out.push(x),
                Err(_) => return out,
            }
        }
        if r.u32().is_err() {
            break;
        }
    }
    out
}

impl<'a> Read<'a> {
    /// The rows, in order.
    #[must_use]
    pub fn rows(&self) -> Vec<Row<'a>> {
        entries(self.rows, |r| row(r, &mut Keys::new()))
    }

    /// The streams, in order.
    #[must_use]
    pub fn streams(&self) -> Vec<Stream> {
        entries(self.streams, stream)
    }

    /// The sessions ended, rising.
    #[must_use]
    pub fn sessions(&self) -> Vec<u64> {
        entries(self.sessions, |r| Ok(r.u64()?))
    }
}

/// One row: its key's list (a step or more), version and bytes.
fn row<'a>(r: &mut Reader<'a>, keys: &mut Keys) -> Result<Row<'a>, Bad> {
    let steps = r.steps()?;
    if steps.left() == 0 {
        return Err(Bad::Field(Refused::EmptyKey));
    }
    let version = r.position()?;
    let len = r.varint()?;
    let mut v = Reader::new(r.take(len)?);
    let bytes = v.value(keys)?;
    if !v.is_done() {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(Row { key: steps.bytes(), version, bytes })
}

/// One stream and its kept answers.
fn stream(r: &mut Reader<'_>) -> Result<Stream, Bad> {
    let slot = r.u16()?;
    if slot >= SLOTS {
        return Err(Bad::Field(Refused::BadSlot));
    }
    let stream = r.u64()?;
    let high = r.varint()?;
    let floor = r.varint()?;
    let count = r.varint()?;
    let mut answers = Vec::new();
    let mut last = None;
    for _ in 0..count {
        let number = r.varint()?;
        if last.is_some_and(|l| number <= l) {
            return Err(Bad::Order);
        }
        last = Some(number);
        let index = r.u64()?;
        let code = r.u8()?;
        if !is_named(code) {
            return Err(Bad::Field(Refused::BadCode));
        }
        let flags = r.u8()?;
        if flags & !(SKIPPED | HAS_VERSION | HAS_CURRENT) != 0 || flags & HAS_VERSION != 0 && flags & HAS_CURRENT != 0 {
            return Err(Bad::Field(Refused::BadFlags));
        }
        let bit = flags & (HAS_VERSION | HAS_CURRENT);
        let position = if bit == 0 { None } else { Some((bit, r.position()?)) };
        answers.push(Answer { number, index, code, skipped: flags & SKIPPED != 0, position });
    }
    Ok(Stream { slot, stream, high, floor, answers })
}

/// One run of blocks, each entry read by `item`, which also gives the
/// entry's place in its order: `seen` is the last one, and an entry not
/// above it is out of order. Gives the run's bytes and its entry count.
fn run<'a, K: Ord + Copy>(
    r: &mut Reader<'a>,
    mut item: impl FnMut(&mut Reader<'a>) -> Result<K, Bad>,
) -> Result<(&'a [u8], u64), Bad> {
    let from = *r;
    let mut total = 0u64;
    let mut last: Option<K> = None;
    loop {
        let start = *r;
        let count = r.varint()?;
        let mut size = 0u64;
        for i in 0..count {
            // A block ends after the row that brings it to BLOCK or more:
            // a row after that is a cut missed.
            if i > 0 && size >= BLOCK {
                return Err(Bad::Cut);
            }
            let at = *r;
            let key = item(r)?;
            if last.is_some_and(|l| key <= l) {
                return Err(Bad::Order);
            }
            last = Some(key);
            size += len64(r.since(at));
        }
        let covered = r.since(start);
        if r.u32()? != crc32(covered) {
            return Err(Bad::BlockCrc);
        }
        total += count;
        if count == 0 {
            break;
        }
        // A block that ends short of BLOCK holds the last row: the ending
        // block must follow it.
        if size < BLOCK && { *r }.varint()? != 0 {
            return Err(Bad::Cut);
        }
    }
    Ok((r.since(from), total))
}

/// Reads a whole snapshot file, `bytes` holding it and nothing more.
///
/// # Errors
/// As [`Bad`] names: the header's refusal; a field's; a format other than
/// 1; a head, block or digest that does not check; a block not cut by the
/// rule; entries out of order; a writer time table without one entry; a
/// fence or caller key entry; and bytes after the sessions table
/// ([`Refused::Trailing`]).
pub fn read(bytes: &[u8]) -> Result<Read<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(FILE_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let head = r;
    if r.u16()? != FORMAT {
        return Err(Bad::Format);
    }
    let group = Group { resource: r.take16()?, group: r.u16()? };
    let index = r.u64()?;
    let term = r.u64()?;
    let voters = r.peers()?;
    let learners = r.peers()?;
    if voters.iter().any(|p| learners.holds(p)) {
        return Err(Bad::Field(Refused::BadList));
    }
    let cursor = r.slots(Empty::Refused)?;
    let digest = r.u64()?;
    let covered = r.since(head);
    if r.u32()? != crc32(covered) {
        return Err(Bad::HeadCrc);
    }
    let mut keys = Keys::new();
    let (rows, _) = run(&mut r, |r| {
        let row = row(r, &mut keys)?;
        let slot = Reader::new(row.key).steps().ok().and_then(|s| s.slot(SLOT_MASK)).unwrap_or(0);
        Ok((slot, row.key))
    })?;
    if fnv1a64(rows) != digest {
        return Err(Bad::Digest);
    }
    let (streams, _) = run(&mut r, |r| {
        let s = stream(r)?;
        Ok((s.slot, s.stream))
    })?;
    for _ in 0..2 {
        run(&mut r, |_| Err::<u8, Bad>(Bad::NotYet))?;
    }
    let (mut writer_time, mut n) = (0, 0u64);
    run(&mut r, |r| {
        writer_time = r.u64()?;
        n += 1;
        Ok(n)
    })?;
    if n != 1 {
        return Err(Bad::WriterTime);
    }
    let (sessions, _) = run(&mut r, |r| Ok(r.u64()?))?;
    if !r.is_done() {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(Read { header, group, index, term, voters, learners, cursor, digest, rows, streams, writer_time, sessions })
}
