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
//! L2's seven tables: the streams, the fence table, the caller keys, the
//! last writer time, the sessions ended and, since G2's review, a
//! `#sessions` group's sessions lapsed and its leases' writer times. Then
//! the file ends.
//!
//! **Blocks.** The rows, and each table's entries, come in blocks: a
//! `varint` count, the rows, then a `crc` over the count's bytes and the
//! rows'; a block of count 0, with its `crc`, ends them. A block ends after
//! the first row that brings its bytes to 64 KiB or more, or after the last
//! row, so two copies cut the same rows into the same blocks; each block
//! but the ending one holds a row or more.
//!
//! **Absent rows** (since G2's review). A row a remove took out keeps its
//! key and the remove's version, and its bytes have length 0 in place of
//! a value: a value is one byte or more, so no row there is read as one.
//!
//! **One legal form.** The format is 1. Rows rise by slot, then by their
//! key's encoded bytes, and no key is there twice, absent or not. Streams
//! rise by slot then stream, a stream's kept answers by number, sessions
//! ended and lapsed by id, leases by their session's id. A kept
//! answer's code is one 11.7 names, its flags bits 0 to 2 with not both 1
//! and 2. The writer time table holds exactly one entry. The fence table
//! and the caller keys table are empty until slices 4 and 6, which draw
//! the order of their entries; until then an entry there is refused
//! ([`Bad::NotYet`]). Each refusal is named by [`Bad`].

use alloc::vec::Vec;

use crate::answer::is_named;
use crate::change::STEP_TEXT;
use crate::crc::{crc32, update, update_fnv};
use crate::cursor::{put_slots, Empty, Slots};
use crate::file::{self, put_header, Header};
use crate::num::{ix64, len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use crate::raft_heal::{put_peers, Peers};
use crate::slot::{SLOTS, SLOT_MASK};
use crate::tape::{Fnv, Group};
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
    /// Rows, streams, answers, sessions or leases out of their order, or a
    /// key, a session or a lease there twice.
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
/// its version and its value's bytes, none for an absent row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// The row key's list, its count first (5.1 field 2).
    pub key: &'a [u8],
    /// Its version.
    pub version: Version,
    /// Its value's bytes (section 4), or none for an absent row: a key a
    /// remove took out, kept with the remove's version (SHAPES 9 field 7,
    /// since G2's review). A value is never empty, so empty bytes say the
    /// row is absent.
    pub bytes: &'a [u8],
}

impl Row<'_> {
    /// Whether the row is there: false for an absent row.
    #[must_use]
    pub fn here(&self) -> bool {
        !self.bytes.is_empty()
    }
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

/// A snapshot, to write: all but its rows, which [`put_snapshot`] takes
/// apart, as they come.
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
    /// The streams, in their order.
    pub streams: &'a [Stream],
    /// The last writer time, milliseconds since 1970.
    pub writer_time: u64,
    /// The sessions ended in the group, rising.
    pub sessions: &'a [u64],
    /// In a group of `#sessions`, the sessions its log lapsed, rising;
    /// none in any other group (table 6, since G2's review).
    pub lapsed: &'a [u64],
    /// In a group of `#sessions`, each lease row's session id and the
    /// writer time of the batch that last wrote it, by id rising; none in
    /// any other group (table 7, since G2's review).
    pub leases: &'a [(u64, u64)],
}

/// Writes one run of entries in blocks, straight into `out`: each block's
/// count first, worked out from the entries' lengths (`len`), then its
/// entries (`put`), then the `crc` over the count and the entries; a block
/// of count 0 ends the run. A block ends after the entry that brings its
/// bytes to [`BLOCK`] or more. `digest`, when given, is carried on over
/// each block's bytes and checksum as each is written. The entries are
/// walked twice, once ahead for the counts, so no entry is copied but
/// into `out`.
fn put_run<T, I>(
    out: &mut Vec<u8>,
    items: I,
    len: impl Fn(&T) -> u64,
    put: impl Fn(&mut Vec<u8>, &T),
    digest: &mut Option<u64>,
) where
    I: Iterator<Item = T> + Clone,
{
    let mut ahead = items.clone();
    let mut items = items;
    loop {
        let (mut count, mut size) = (0u64, 0u64);
        while size < BLOCK {
            let Some(x) = ahead.next() else { break };
            size += len(&x);
            count += 1;
        }
        let mut sums = Sums { crc: 0, digest: *digest };
        let at = out.len();
        put_varint(out, count);
        sums.take(out.get(at..).unwrap_or_default());
        for x in items.by_ref().take(ix64(count)) {
            let at = out.len();
            put(out, &x);
            sums.take(out.get(at..).unwrap_or_default());
        }
        let at = out.len();
        put_u32(out, sums.crc);
        sums.take(out.get(at..).unwrap_or_default());
        *digest = sums.digest;
        if count == 0 {
            return;
        }
    }
}

/// A block's checksum, and the digest when the run has one, carried on
/// over bytes as they are written or read.
struct Sums {
    crc: u32,
    digest: Option<u64>,
}

impl Sums {
    fn take(&mut self, bytes: &[u8]) {
        match self.digest {
            Some(h) => {
                let (crc, h) = update_fnv(self.crc, h, bytes);
                self.crc = crc;
                self.digest = Some(h);
            }
            None => self.crc = update(self.crc, bytes),
        }
    }
}

/// A row's bytes as field 7 holds it: its key, its version as a position,
/// and its value as `bytes`.
fn row_len(r: &Row<'_>) -> u64 {
    let value = len64(r.bytes);
    let position = varint_len(u64::from(r.version.epoch())) + varint_len(r.version.seq());
    len64(r.key) + u64::from(position + varint_len(value)) + value
}

fn put_row(out: &mut Vec<u8>, r: &Row<'_>) {
    out.extend_from_slice(r.key);
    put_position(out, r.version);
    put_bytes(out, r.bytes);
}

fn answer_len(a: &Answer) -> u64 {
    let position = a.position.map_or(0, |(_, v)| varint_len(u64::from(v.epoch())) + varint_len(v.seq()));
    u64::from(varint_len(a.number) + position) + 10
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

fn stream_len(st: &&Stream) -> u64 {
    let counts = varint_len(st.high) + varint_len(st.floor) + varint_len(len64(&st.answers));
    st.answers.iter().map(answer_len).sum::<u64>() + u64::from(counts) + 10
}

fn put_stream(out: &mut Vec<u8>, st: &&Stream) {
    put_u16(out, st.slot);
    put_u64(out, st.stream);
    put_varint(out, st.high);
    put_varint(out, st.floor);
    put_varint(out, len64(&st.answers));
    for a in &st.answers {
        put_answer(out, a);
    }
}

/// Appends a whole snapshot file: the header, the head with its digest
/// and checksum filled once the rows are written, the rows and the seven
/// tables in blocks. It writes what it is given; the read is the check.
///
/// `rows` are walked twice, once ahead to cut each block, so their
/// iterator is cloned; each row's bytes are copied once, into `out`, and
/// the block's checksum and the digest are worked out over them there.
pub fn put_snapshot<'r, I>(out: &mut Vec<u8>, s: &Snapshot<'_>, rows: I)
where
    I: IntoIterator<Item = Row<'r>>,
    I::IntoIter: Clone,
{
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
    let mut digest = Some(Fnv::new().value());
    put_run(out, rows.into_iter(), row_len, put_row, &mut digest);
    put_run(out, s.streams.iter(), stream_len, put_stream, &mut None);
    // The fence table and the caller keys: empty until slices 4 and 6.
    for _ in 0..2 {
        put_run(out, core::iter::empty::<u64>(), |_| 8, |o, x| put_u64(o, *x), &mut None);
    }
    put_run(out, core::iter::once(s.writer_time), |_| 8, |o, x| put_u64(o, *x), &mut None);
    put_run(out, s.sessions.iter().copied(), |_| 8, |o, x| put_u64(o, *x), &mut None);
    put_run(out, s.lapsed.iter().copied(), |_| 8, |o, x| put_u64(o, *x), &mut None);
    put_run(
        out,
        s.leases.iter().copied(),
        |_| 16,
        |o, &(id, time)| {
            put_u64(o, id);
            put_u64(o, time);
        },
        &mut None,
    );
    let digest = digest.unwrap_or_default();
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
    /// Table 6's blocks.
    pub lapsed: &'a [u8],
    /// Table 7's blocks.
    pub leases: &'a [u8],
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
    /// The rows, in order, walked over the bytes [`read`] checked.
    #[must_use]
    pub fn rows(&self) -> Rows<'a> {
        let mut r = Reader::new(self.rows);
        let left = r.varint().unwrap_or(0);
        Rows { r, left }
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

    /// The sessions a `#sessions` group's log lapsed, rising.
    #[must_use]
    pub fn lapsed(&self) -> Vec<u64> {
        entries(self.lapsed, |r| Ok(r.u64()?))
    }

    /// A `#sessions` group's leases: each one's session id and writer
    /// time, by id rising.
    #[must_use]
    pub fn leases(&self) -> Vec<(u64, u64)> {
        entries(self.leases, |r| Ok((r.u64()?, r.u64()?)))
    }
}

/// The rows of a snapshot read, in order ([`Read::rows`]). Their bytes
/// were read strictly once, by [`read`], so each row is walked by its
/// structure alone: its key's steps by their tags and lengths, its value
/// by its length. No row is checked again and no room for keys is made.
#[derive(Clone, Copy, Debug)]
pub struct Rows<'a> {
    r: Reader<'a>,
    /// The rows left in the block the walk is in.
    left: u64,
}

impl<'a> Iterator for Rows<'a> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        while self.left == 0 {
            // Past the block's checksum, the next block's count; the
            // ending block's count of 0 leaves the walk at its checksum,
            // and the bytes end after it.
            self.r.take(4).ok()?;
            self.left = self.r.varint().ok()?;
        }
        self.left -= 1;
        let mut r = self.r;
        let from = r;
        for _ in 0..r.varint().ok()? {
            if r.u8().ok()? == STEP_TEXT {
                r.bytes().ok()?;
            } else {
                r.varint().ok()?;
            }
        }
        let key = r.since(from);
        let version = r.position().ok()?;
        let bytes = r.bytes().ok()?;
        self.r = r;
        Some(Row { key, version, bytes })
    }
}

/// One row, read strictly: its key's list (a step or more), version and
/// bytes, which hold one value or, for an absent row, nothing; with its
/// partition's slot, from the steps as they were read.
fn row<'a>(r: &mut Reader<'a>, keys: &mut Keys) -> Result<(Row<'a>, u16), Bad> {
    let steps = r.steps()?;
    // A list of no step has no partition, so no slot.
    let slot = steps.slot(SLOT_MASK).ok_or(Bad::Field(Refused::EmptyKey))?;
    let version = r.position()?;
    let len = r.varint()?;
    if len == 0 {
        return Ok((Row { key: steps.bytes(), version, bytes: &[] }, slot));
    }
    let mut v = Reader::new(r.take(len)?);
    let bytes = v.value(keys)?;
    if !v.is_done() {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok((Row { key: steps.bytes(), version, bytes }, slot))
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
/// above it is out of order. `digest`, when given, is carried on over each
/// block's bytes and checksum in the same pass as the checksum. Gives the
/// run's bytes.
fn run<'a, K: Ord + Copy>(
    r: &mut Reader<'a>,
    digest: &mut Option<u64>,
    mut item: impl FnMut(&mut Reader<'a>) -> Result<K, Bad>,
) -> Result<&'a [u8], Bad> {
    let from = *r;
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
        let held = r.u32()?;
        let mut sums = Sums { crc: 0, digest: *digest };
        sums.take(covered);
        if held != sums.crc {
            return Err(Bad::BlockCrc);
        }
        sums.take(&held.to_le_bytes());
        *digest = sums.digest;
        if count == 0 {
            break;
        }
        // A block that ends short of BLOCK holds the last row: the ending
        // block must follow it.
        if size < BLOCK && { *r }.varint()? != 0 {
            return Err(Bad::Cut);
        }
    }
    Ok(r.since(from))
}

/// Reads a whole snapshot file, `bytes` holding it and nothing more.
///
/// # Errors
/// As [`Bad`] names: the header's refusal; a field's; a format other than
/// 1; a head, block or digest that does not check; a block not cut by the
/// rule; entries out of order; a writer time table without one entry; a
/// fence or caller key entry; and bytes after the leases table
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
    let mut sum = Some(Fnv::new().value());
    let rows = run(&mut r, &mut sum, |r| {
        let (row, slot) = row(r, &mut keys)?;
        Ok((slot, row.key))
    })?;
    if sum != Some(digest) {
        return Err(Bad::Digest);
    }
    let streams = run(&mut r, &mut None, |r| {
        let s = stream(r)?;
        Ok((s.slot, s.stream))
    })?;
    for _ in 0..2 {
        run(&mut r, &mut None, |_| Err::<u8, Bad>(Bad::NotYet))?;
    }
    let (mut writer_time, mut n) = (0, 0u64);
    run(&mut r, &mut None, |r| {
        writer_time = r.u64()?;
        n += 1;
        Ok(n)
    })?;
    if n != 1 {
        return Err(Bad::WriterTime);
    }
    let sessions = run(&mut r, &mut None, |r| Ok(r.u64()?))?;
    let lapsed = run(&mut r, &mut None, |r| Ok(r.u64()?))?;
    // A lease is ordered by its session's id alone, so an id twice is out
    // of order whatever its times.
    let leases = run(&mut r, &mut None, |r| {
        let id = r.u64()?;
        r.u64()?;
        Ok(id)
    })?;
    if !r.is_done() {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(Read {
        header,
        group,
        index,
        term,
        voters,
        learners,
        cursor,
        digest,
        rows,
        streams,
        writer_time,
        sessions,
        lapsed,
        leases,
    })
}
