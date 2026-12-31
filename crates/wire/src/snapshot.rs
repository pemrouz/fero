//! A local snapshot's file (SHAPES 6.8 and 9; spec/HEAL.md 2.10, 3.5),
//! slice 2's: the file header (6.2, file kind 4), what the file says of its
//! copy alone ([`Own`]: the mark, the term and the vote, `u64` each, then
//! their `crc`), then section 9 from its field 2 on.
//!
//! **The bytes, in order.** The format (`u16`, 1: rows as key, version and
//! bytes, 11.9); the group (18 bytes); the last index, its term and the
//! last record's offset there (`u64` each); the members, voters then
//! learners, each a `varint` count then a peer id `u64` each, rising; the
//! cursor, one position a slot held (3.3 fields 4 to 6); then fields 9 and 10, which SHAPES puts before the rows
//! so a reader checks the head before it reads a row: the digest (`u64`,
//! FNV-1a 64 over field 7's bytes, its blocks and checksums, the ending
//! block among them) and the head's checksum (`crc` over fields 2 to 6
//! and 9, which lie side by side). Then field 7, the rows, and field 8,
//! L2's nine tables: the streams, the fence table, the caller keys, the
//! last writer time, the sessions ended, a `#sessions` group's sessions
//! lapsed and its leases' writer times, the rows' ends and ties, and the
//! system records in force. Then the file ends.
//!
//! **Blocks.** The rows, and each table's entries, come in blocks: a
//! `varint` count, the rows, then a `crc` over the count's bytes and the
//! rows'; a block of count 0, with its `crc`, ends them. A block ends after
//! the first row that brings its bytes to 64 KiB or more, or after the last
//! row, so two copies cut the same rows into the same blocks; each block
//! but the ending one holds a row or more.
//!
//! **In parts.** A file may be larger than its writer or its reader wants
//! to hold: [`Writer`] gives each block as it fills, and [`head`],
//! [`RowBlocks`] and [`tables`] read a file a run of bytes at a time.
//! [`put_snapshot`] and [`read`] do the same over a file held whole.
//!
//! **Absent rows**. A row a remove took out keeps its key and the
//! remove's version, and its bytes have length 0 in place of a value: a
//! value is one byte or more, so no row there is read as one.
//!
//! **One legal form.** The format is 1. Rows rise by slot, then by their
//! key's encoded bytes, and no key is there twice, absent or not. Streams
//! rise by slot then stream, a stream's kept answers by number, sessions
//! ended and lapsed by id, leases by their session's id, fences by slot
//! then name, the rows' ends and ties by their rows' places, system
//! records by index. A kept answer's code is one 11.7 names, its flags bits
//! 0 to 2 with not both 1 and 2. The writer time table holds exactly one
//! entry. The caller keys table is empty until slice 6, which draws the
//! order of its entries; until then an entry there is refused
//! ([`Bad::NotYet`]). Each refusal is named by [`Bad`].

use alloc::vec::Vec;

use crate::ask::TTL_MOST;
use crate::change::STEP_TEXT;
use crate::code::is_named;
use crate::crc::{crc32, update, update_fnv};
use crate::cursor::{put_slots, Empty, Slots};
use crate::file::{self, put_header, Header};
use crate::num::{ix64, len64, put_u16, put_u64, put_varint};
use crate::raft_heal::{put_peers, Peers};
use crate::record::Ending;
use crate::slot::{SLOTS, SLOT_MASK};
use crate::tape::{Fnv, Group};
use crate::text::{put_bytes, put_text};
use crate::value::Keys;
use crate::version::put_position;
use crate::{Reader, Refused, Version};

/// The file kind of a local snapshot (SHAPES 11.4).
pub const FILE_KIND: u8 = 4;
/// The header's format version this module writes and reads.
pub const FILE_VERSION: u16 = 1;
/// Section 9 field 2's format: rows as key, version and bytes (11.9).
pub const FORMAT: u16 = 1;
/// Where section 9's field 2 begins in a file, after its header and its
/// own part.
pub const FIELDS: u64 = file::HEADER as u64 + 28;
/// A block ends after the row that brings its bytes to this or more.
pub const BLOCK: u64 = 1 << 16;

/// A row's extra's flag bit 0: its end and its length follow.
const ENDS: u8 = 1;
/// A row's extra's flag bit 1: the session it is tied to follows.
const TIED: u8 = 1 << 1;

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
    /// An own part whose checksum is not its fields'.
    OwnCrc,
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
    /// An entry in the caller keys table, whose order a later slice draws.
    NotYet,
    /// A row's end or tie past the last row.
    NoRow,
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
    /// remove took out, kept with the remove's version (SHAPES 9 field
    /// 7). A value is never empty, so empty bytes say the row is absent.
    pub bytes: &'a [u8],
}

impl Row<'_> {
    /// Whether the row is there: false for an absent row.
    #[must_use]
    pub fn here(&self) -> bool {
        !self.bytes.is_empty()
    }
}

/// What a row holds beside its value (field 8, table 8): most rows have
/// neither, and the file then holds nothing for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    /// Its end and its length, or none.
    pub ending: Ending,
    /// The session it is tied to, if any.
    pub tie: Option<u64>,
}

impl Extra {
    /// Whether the row holds neither.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.ending.is_none() && self.tie.is_none()
    }
}

/// One lock's fence (field 8, table 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence<'a> {
    /// Its slot.
    pub slot: u16,
    /// The lock's name.
    pub name: &'a str,
    /// The highest token the group's log raised it to.
    pub token: Version,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream<'a> {
    /// Its slot.
    pub slot: u16,
    /// Its stream.
    pub stream: u64,
    /// Its high mark.
    pub high: u64,
    /// Its floor.
    pub floor: u64,
    /// Its kept answers, by number rising.
    pub answers: &'a [Answer],
}

/// What a file says of its copy alone, which two copies' files of one index
/// need not share (SHAPES 9 field 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Own {
    /// A chain number of the log of the header's server start: every line of
    /// the group up to it is in the rows (spec/DISK.md 2.7).
    pub mark: u64,
    /// The copy's Raft term.
    pub term: u64,
    /// Its vote in that term, 0 for none.
    pub vote: u64,
}

/// A snapshot's head, to write: what is known before its first row.
#[derive(Clone, Copy, Debug)]
pub struct Head<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// What it says of its copy alone.
    pub own: Own,
    /// Whose rows.
    pub group: Group,
    /// The last index it holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The offset of the last record there, 0 for none.
    pub offset: u64,
    /// The voters there, rising.
    pub voters: &'a [u64],
    /// The learners there, rising.
    pub learners: &'a [u64],
    /// The index of the entry that made that config, 0 for none.
    pub config_at: u64,
    /// One position a slot held, the slots rising.
    pub cursor: &'a [(u16, Version)],
}

/// L2's tables, to write but for the streams, which come one at a time,
/// and the rows' ends and ties, which come with their rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tables<'a> {
    /// The fences, by slot then name.
    pub fences: &'a [Fence<'a>],
    /// The last writer time, milliseconds since 1970.
    pub writer_time: u64,
    /// The sessions ended in the group, rising.
    pub sessions: &'a [u64],
    /// In a group of `#sessions`, the sessions its log lapsed, rising;
    /// none in any other group (table 6).
    pub lapsed: &'a [u64],
    /// In a group of `#sessions`, each lease row's session id and the
    /// writer time of the batch that last wrote it, by id rising; none in
    /// any other group (table 7).
    pub leases: &'a [(u64, u64)],
    /// The system records in force, each with its index and its bytes as a
    /// log holds them, the indexes rising (SHAPES 9, "Table 9").
    pub system: &'a [(u64, &'a [u8])],
}

/// One run of entries on its way out in blocks: the entries of the block
/// not cut yet, and how many they are. A block ends after the entry that
/// brings its bytes to [`BLOCK`] or more, and goes out as its count, its
/// entries and their `crc`. `digest`, when the run has one, is carried on
/// over each block's bytes and checksum.
#[derive(Debug)]
struct Blocks {
    open: Vec<u8>,
    count: u64,
    digest: Option<u64>,
}

impl Blocks {
    fn put(&mut self, out: &mut Vec<u8>, entry: impl FnOnce(&mut Vec<u8>)) {
        entry(&mut self.open);
        self.count += 1;
        if len64(&self.open) >= BLOCK {
            self.cut(out);
        }
    }

    /// The open block goes out, and an empty one is open.
    fn cut(&mut self, out: &mut Vec<u8>) {
        let at = out.len();
        put_varint(out, self.count);
        out.extend_from_slice(&self.open);
        let mut sums = Sums { crc: 0, digest: self.digest };
        sums.take(out.get(at..).unwrap_or_default());
        let crc = sums.crc.to_le_bytes();
        out.extend_from_slice(&crc);
        sums.take(&crc);
        self.digest = sums.digest;
        self.count = 0;
        self.open.clear();
    }

    /// The run ends: the open block, if it holds an entry, then the ending
    /// block of count 0.
    fn end(&mut self, out: &mut Vec<u8>) {
        if self.count > 0 {
            self.cut(out);
        }
        self.cut(out);
    }

    /// A whole run of `items`.
    fn run<T>(&mut self, out: &mut Vec<u8>, items: impl IntoIterator<Item = T>, put: impl Fn(&mut Vec<u8>, T)) {
        for x in items {
            self.put(out, |o| put(o, x));
        }
        self.end(out);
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

fn put_extra(out: &mut Vec<u8>, place: u64, x: &Extra) {
    put_varint(out, place);
    let ends = !x.ending.is_none();
    out.push(if ends { ENDS } else { 0 } | if x.tie.is_some() { TIED } else { 0 });
    if ends {
        put_varint(out, x.ending.end);
        put_varint(out, x.ending.length);
    }
    if let Some(session) = x.tie {
        put_u64(out, session);
    }
}

fn put_stream(out: &mut Vec<u8>, st: Stream<'_>) {
    put_u16(out, st.slot);
    put_u64(out, st.stream);
    put_varint(out, st.high);
    put_varint(out, st.floor);
    put_varint(out, len64(st.answers));
    for a in st.answers {
        put_answer(out, a);
    }
}

/// Where fields 9 and 10 go in a file, and their bytes: the writer leaves
/// their place empty and gives them once the last row is written.
pub type Sealed = (u64, [u8; 12]);

/// Writes a snapshot file in parts: the head at once, each row as it comes,
/// whole blocks going out as they fill, then the tables. It writes what it
/// is given; the read is the check.
#[derive(Debug)]
pub struct Writer {
    /// Fields 2 to 6, which field 10 covers.
    head: Vec<u8>,
    rows: Blocks,
    /// How many rows came.
    count: u64,
    /// The rows' ends and ties so far, and the whole blocks of them.
    extras: Blocks,
    extra: Vec<u8>,
}

impl Writer {
    /// Begins a file: `out` gains its header and its head, with 12 bytes
    /// empty for fields 9 and 10.
    pub fn new(out: &mut Vec<u8>, h: &Head<'_>) -> Writer {
        put_header(out, FILE_KIND, FILE_VERSION, &h.header);
        let own = out.len();
        for v in [h.own.mark, h.own.term, h.own.vote] {
            put_u64(out, v);
        }
        let crc = crc32(out.get(own..).unwrap_or_default());
        out.extend_from_slice(&crc.to_le_bytes());
        let mut head = Vec::new();
        put_u16(&mut head, FORMAT);
        head.extend_from_slice(&h.group.resource);
        put_u16(&mut head, h.group.group);
        put_u64(&mut head, h.index);
        put_u64(&mut head, h.term);
        put_u64(&mut head, h.offset);
        put_peers(&mut head, h.voters);
        put_peers(&mut head, h.learners);
        put_u64(&mut head, h.config_at);
        put_slots(&mut head, h.cursor);
        out.extend_from_slice(&head);
        out.extend_from_slice(&[0; 12]);
        let rows = Blocks { open: Vec::new(), count: 0, digest: Some(Fnv::new().value()) };
        let extras = Blocks { open: Vec::new(), count: 0, digest: None };
        Writer { head, rows, count: 0, extras, extra: Vec::new() }
    }

    /// The next row and what it holds beside its value: `out` gains its
    /// block once the block is full.
    pub fn row(&mut self, out: &mut Vec<u8>, r: &Row<'_>, x: &Extra) {
        if !x.is_none() {
            let place = self.count;
            self.extras.put(&mut self.extra, |o| put_extra(o, place, x));
        }
        self.count += 1;
        self.rows.put(out, |o| {
            o.extend_from_slice(r.key);
            put_position(o, r.version);
            put_bytes(o, r.bytes);
        });
    }

    /// Ends the file: `out` gains the last rows and the tables, and what is
    /// given back is to be written over the head's empty place.
    #[must_use]
    pub fn end<'s>(
        mut self,
        out: &mut Vec<u8>,
        streams: impl IntoIterator<Item = Stream<'s>>,
        t: &Tables<'_>,
    ) -> Sealed {
        self.rows.end(out);
        self.extras.end(&mut self.extra);
        let digest = self.rows.digest.unwrap_or_default();
        let mut b = Blocks { digest: None, ..self.rows };
        let id = |o: &mut Vec<u8>, x: &u64| put_u64(o, *x);
        b.run(out, streams, put_stream);
        b.run(out, t.fences, |o, f| {
            put_u16(o, f.slot);
            put_text(o, f.name);
            put_position(o, f.token);
        });
        // The caller keys: empty until slice 6.
        b.end(out);
        b.run(out, [&t.writer_time], id);
        b.run(out, t.sessions, id);
        b.run(out, t.lapsed, id);
        b.run(out, t.leases, |o, &(session, time)| {
            put_u64(o, session);
            put_u64(o, time);
        });
        out.extend_from_slice(&self.extra);
        b.run(out, t.system, |o, &(index, record)| {
            put_u64(o, index);
            put_bytes(o, record);
        });
        let at = FIELDS + len64(&self.head);
        let mut sealed = [0; 12];
        put_u64(&mut self.head, digest);
        sealed[..8].copy_from_slice(&digest.to_le_bytes());
        sealed[8..].copy_from_slice(&crc32(&self.head).to_le_bytes());
        (at, sealed)
    }
}

/// Appends a whole snapshot file ([`Writer`]), its fields 9 and 10 in
/// place.
pub fn put_snapshot<'r, 's>(
    out: &mut Vec<u8>,
    h: &Head<'_>,
    rows: impl IntoIterator<Item = (Row<'r>, Extra)>,
    streams: impl IntoIterator<Item = Stream<'s>>,
    t: &Tables<'_>,
) {
    let from = out.len();
    let mut w = Writer::new(out, h);
    for (r, x) in rows {
        w.row(out, &r, &x);
    }
    let sealed = w.end(out, streams, t);
    seal(&mut out[from..], &sealed);
}

/// Writes fields 9 and 10 into their place in `file`, held whole.
pub fn seal(file: &mut [u8], (at, sealed): &Sealed) {
    if let Some(d) = file.get_mut(ix64(*at)..ix64(*at) + sealed.len()) {
        d.copy_from_slice(sealed);
    }
}

/// A snapshot's head, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadHead<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// What it says of its copy alone.
    pub own: Own,
    /// Whose rows.
    pub group: Group,
    /// The last index it holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The offset of the last record there, 0 for none.
    pub offset: u64,
    /// The voters there.
    pub voters: Peers<'a>,
    /// The learners there.
    pub learners: Peers<'a>,
    /// The index of the entry that made that config, 0 for none.
    pub config_at: u64,
    /// The cursor.
    pub cursor: Slots<'a>,
    /// The digest the rows are held to.
    pub digest: u64,
}

/// L2's tables, read: each run of entries as its blocks' bytes, walked by
/// the functions below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadTables<'a> {
    /// Table 1's blocks.
    streams: &'a [u8],
    /// Table 2's blocks.
    fences: &'a [u8],
    /// Table 4's one entry.
    pub writer_time: u64,
    /// Table 5's blocks.
    sessions: &'a [u8],
    /// Table 6's blocks.
    lapsed: &'a [u8],
    /// Table 7's blocks.
    leases: &'a [u8],
    /// Table 8's blocks.
    extras: &'a [u8],
    /// Table 9's blocks.
    system: &'a [u8],
}

/// A whole snapshot file, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read<'a> {
    /// Its head.
    pub head: ReadHead<'a>,
    /// Field 7's bytes: the rows' blocks, the ending block among them.
    pub rows: &'a [u8],
    /// Its tables.
    pub tables: ReadTables<'a>,
}

/// Each entry of one run of blocks, read again: each block's count, then
/// its entries, each taken by `item`, then its checksum.
fn each<'a>(bytes: &'a [u8], mut item: impl FnMut(&mut Reader<'a>) -> Result<(), Bad>) {
    let mut r = Reader::new(bytes);
    while let Ok(count) = r.varint() {
        for _ in 0..count {
            if item(&mut r).is_err() {
                return;
            }
        }
        if r.u32().is_err() {
            return;
        }
    }
}

impl<'a> ReadTables<'a> {
    /// Gives `f` each stream, in order, its kept answers in one list used
    /// again for the next.
    pub fn streams(&self, mut f: impl FnMut(Stream<'_>)) {
        let mut answers = Vec::new();
        each(self.streams, |r| {
            f(stream(r, &mut answers)?);
            Ok(())
        });
    }

    /// Gives `f` each fence, in order.
    pub fn fences(&self, mut f: impl FnMut(Fence<'a>)) {
        each(self.fences, |r| {
            f(fence(r)?);
            Ok(())
        });
    }

    /// Gives `f` each row that has an end or a tie, by its place among the
    /// rows, from 0.
    pub fn extras(&self, mut f: impl FnMut(u64, Extra)) {
        each(self.extras, |r| {
            let (place, x) = extra(r)?;
            f(place, x);
            Ok(())
        });
    }

    /// Gives `f` each system record in force and its entry's index, in log
    /// order.
    pub fn system(&self, mut f: impl FnMut(u64, &'a [u8])) {
        each(self.system, |r| {
            f(r.u64()?, r.bytes()?);
            Ok(())
        });
    }

    fn ids(bytes: &'a [u8]) -> Vec<u64> {
        let mut out = Vec::new();
        each(bytes, |r| {
            out.push(r.u64()?);
            Ok(())
        });
        out
    }

    /// The sessions ended, rising.
    #[must_use]
    pub fn sessions(&self) -> Vec<u64> {
        Self::ids(self.sessions)
    }

    /// The sessions a `#sessions` group's log lapsed, rising.
    #[must_use]
    pub fn lapsed(&self) -> Vec<u64> {
        Self::ids(self.lapsed)
    }

    /// A `#sessions` group's leases: each one's session id and writer
    /// time, by id rising.
    #[must_use]
    pub fn leases(&self) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        each(self.leases, |r| {
            out.push((r.u64()?, r.u64()?));
            Ok(())
        });
        out
    }
}

/// The rows of a run of whole blocks, in order. Their bytes were read
/// strictly once, by [`RowBlocks::take`], so each row is walked by its
/// structure alone: its key's steps by their tags and lengths, its value
/// by its length. No row is checked again and no room for keys is made.
#[derive(Clone, Copy, Debug)]
pub struct Rows<'a> {
    r: Reader<'a>,
    /// The rows left in the block the walk is in.
    left: u64,
}

impl<'a> Rows<'a> {
    /// The rows of `blocks`, whole blocks [`RowBlocks::take`] passed.
    #[must_use]
    pub fn new(blocks: &'a [u8]) -> Rows<'a> {
        let mut r = Reader::new(blocks);
        let left = r.varint().unwrap_or(0);
        Rows { r, left }
    }
}

impl<'a> Iterator for Rows<'a> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        while self.left == 0 {
            // Past the block's checksum, the next block's count, until the
            // bytes end.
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

/// One fence.
fn fence<'a>(r: &mut Reader<'a>) -> Result<Fence<'a>, Bad> {
    let slot = r.u16()?;
    if slot >= SLOTS {
        return Err(Bad::Field(Refused::BadSlot));
    }
    Ok(Fence { slot, name: r.text()?, token: r.position()? })
}

/// One row's end or tie, or both, and its place.
fn extra(r: &mut Reader<'_>) -> Result<(u64, Extra), Bad> {
    let place = r.varint()?;
    let flags = r.u8()?;
    if flags == 0 || flags & !(ENDS | TIED) != 0 {
        return Err(Bad::Field(Refused::BadFlags));
    }
    let mut x = Extra::default();
    if flags & ENDS != 0 {
        x.ending = Ending { end: r.varint()?, length: r.varint()? };
        if x.ending.end == 0 || !(1..=TTL_MOST).contains(&x.ending.length) {
            return Err(Bad::Field(Refused::BadTtl));
        }
    }
    if flags & TIED != 0 {
        x.tie = Some(r.u64()?);
    }
    Ok((place, x))
}

/// One stream, its kept answers in `answers`.
fn stream<'v>(r: &mut Reader<'_>, answers: &'v mut Vec<Answer>) -> Result<Stream<'v>, Bad> {
    answers.clear();
    let slot = r.u16()?;
    if slot >= SLOTS {
        return Err(Bad::Field(Refused::BadSlot));
    }
    let stream = r.u64()?;
    let high = r.varint()?;
    let floor = r.varint()?;
    let count = r.varint()?;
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

/// How far a run of blocks has been read.
#[derive(Clone, Copy, Debug)]
struct Seen<K> {
    /// The last entry's place in the run's order.
    last: Option<K>,
    /// Whether the last block was cut short of [`BLOCK`]: it holds the last
    /// entry, so the ending block must follow it.
    short: bool,
    /// The digest over the blocks' bytes and checksums, when the run has
    /// one.
    digest: Option<u64>,
}

impl<K: Ord + Copy> Seen<K> {
    /// One block, each entry read by `item`, which gives the entry's place
    /// in its order: an entry not above the last one is out of order.
    /// Whether it was the ending block.
    fn block<'a>(
        &mut self,
        r: &mut Reader<'a>,
        mut item: impl FnMut(&mut Reader<'a>) -> Result<K, Bad>,
    ) -> Result<bool, Bad> {
        let start = *r;
        let count = r.varint()?;
        if self.short && count != 0 {
            return Err(Bad::Cut);
        }
        let mut size = 0u64;
        for i in 0..count {
            // A block ends after the row that brings it to BLOCK or more:
            // a row after that is a cut missed.
            if i > 0 && size >= BLOCK {
                return Err(Bad::Cut);
            }
            let at = *r;
            let key = item(r)?;
            if self.last.is_some_and(|l| key <= l) {
                return Err(Bad::Order);
            }
            self.last = Some(key);
            size += len64(r.since(at));
        }
        let covered = r.since(start);
        let held = r.u32()?;
        let mut sums = Sums { crc: 0, digest: self.digest };
        sums.take(covered);
        if held != sums.crc {
            return Err(Bad::BlockCrc);
        }
        sums.take(&held.to_le_bytes());
        self.digest = sums.digest;
        self.short = size < BLOCK;
        Ok(count == 0)
    }
}

/// One whole run of a table's blocks: its bytes.
fn run<'a, K: Ord + Copy>(
    r: &mut Reader<'a>,
    mut item: impl FnMut(&mut Reader<'a>) -> Result<K, Bad>,
) -> Result<&'a [u8], Bad> {
    let from = *r;
    let mut seen = Seen { last: None, short: false, digest: None };
    while !seen.block(r, &mut item)? {}
    Ok(r.since(from))
}

/// Reads a snapshot's head from the start of its file: the head and how
/// many bytes it takes, or [`Refused::PastEnd`] when `bytes` end inside it.
///
/// # Errors
/// As [`Bad`] names: the file header's refusal, a field's, an own part
/// or a head that does not check, a format other than 1.
pub fn head(bytes: &[u8]) -> Result<(ReadHead<'_>, u64), Bad> {
    let mut r = Reader::new(bytes);
    let from = r;
    let header = r.file_header(FILE_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let first = r;
    let own = Own { mark: r.u64()?, term: r.u64()?, vote: r.u64()? };
    let covered = r.since(first);
    if r.u32()? != crc32(covered) {
        return Err(Bad::OwnCrc);
    }
    let fields = r;
    if r.u16()? != FORMAT {
        return Err(Bad::Format);
    }
    let group = Group { resource: r.take16()?, group: r.u16()? };
    let index = r.u64()?;
    let term = r.u64()?;
    let offset = r.u64()?;
    let voters = r.peers()?;
    let learners = r.peers()?;
    if !voters.apart(&learners) {
        return Err(Bad::Field(Refused::BadList));
    }
    let config_at = r.u64()?;
    let cursor = r.slots(Empty::Refused)?;
    let digest = r.u64()?;
    let covered = r.since(fields);
    if r.u32()? != crc32(covered) {
        return Err(Bad::HeadCrc);
    }
    Ok((
        ReadHead { header, own, group, index, term, offset, voters, learners, config_at, cursor, digest },
        len64(r.since(from)),
    ))
}

/// The rows' blocks of a snapshot whose head was read, checked a run of
/// bytes at a time.
#[derive(Clone, Debug)]
pub struct RowBlocks {
    /// The last row's slot and key.
    last: Option<(u16, Vec<u8>)>,
    /// Whether the last block was cut short of [`BLOCK`].
    short: bool,
    /// The digest so far.
    sum: u64,
    /// The head's digest.
    digest: u64,
    /// How many rows passed.
    count: u64,
    keys: Keys,
}

impl RowBlocks {
    /// The rows after `head`.
    #[must_use]
    pub fn new(head: &ReadHead<'_>) -> RowBlocks {
        RowBlocks {
            last: None,
            short: false,
            sum: Fnv::new().value(),
            digest: head.digest,
            count: 0,
            keys: Keys::new(),
        }
    }

    /// How many rows the blocks taken hold.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Checks each block `bytes` begin with and hold whole: how many bytes
    /// they take, and whether the ending block is one of them, the digest
    /// checked. Bytes that end inside a block leave it to be given again,
    /// whole. Not called again once the rows have ended.
    ///
    /// # Errors
    /// As [`Bad`] names: a field's refusal, a block that does not check or
    /// is not cut by the rule, rows out of order, a digest that is not the
    /// head's.
    pub fn take(&mut self, bytes: &[u8]) -> Result<(u64, bool), Bad> {
        let mut r = Reader::new(bytes);
        let from = r;
        let last = self.last.as_ref().map(|(slot, key)| (*slot, key.as_slice()));
        let mut seen = Seen { last, short: self.short, digest: Some(self.sum) };
        let ended = loop {
            let (mut to, mut next, mut count) = (r, seen, self.count);
            match next.block(&mut to, |r| {
                let (row, slot) = row(r, &mut self.keys)?;
                count += 1;
                Ok((slot, row.key))
            }) {
                Err(Bad::Field(Refused::PastEnd)) => break false,
                got => {
                    (r, seen, self.count) = (to, next, count);
                    if got? {
                        break true;
                    }
                }
            }
        };
        let last = seen.last.map(|(slot, key)| (slot, key.to_vec()));
        (self.short, self.sum) = (seen.short, seen.digest.unwrap_or_default());
        self.last = last;
        if ended && self.sum != self.digest {
            return Err(Bad::Digest);
        }
        Ok((len64(r.since(from)), ended))
    }
}

/// Reads a snapshot's tables, `bytes` holding what follows its `rows` rows
/// to the file's end.
///
/// # Errors
/// As [`Bad`] names: a field's refusal; a block that does not check or is
/// not cut by the rule; entries out of order; a writer time table without
/// one entry; a caller key entry; an end or a tie of no row; and bytes
/// after the last table ([`Refused::Trailing`]).
pub fn tables(bytes: &[u8], rows: u64) -> Result<ReadTables<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let mut answers = Vec::new();
    let streams = run(&mut r, |r| {
        let s = stream(r, &mut answers)?;
        Ok((s.slot, s.stream))
    })?;
    let fences = run(&mut r, |r| {
        let f = fence(r)?;
        Ok((f.slot, f.name))
    })?;
    run(&mut r, |_| Err::<u8, Bad>(Bad::NotYet))?;
    let (mut writer_time, mut n) = (0, 0u64);
    run(&mut r, |r| {
        writer_time = r.u64()?;
        n += 1;
        Ok(n)
    })?;
    if n != 1 {
        return Err(Bad::WriterTime);
    }
    let sessions = run(&mut r, |r| Ok(r.u64()?))?;
    let lapsed = run(&mut r, |r| Ok(r.u64()?))?;
    // A lease is ordered by its session's id alone, so an id twice is out
    // of order whatever its times.
    let leases = run(&mut r, |r| {
        let id = r.u64()?;
        r.u64()?;
        Ok(id)
    })?;
    let extras = run(&mut r, |r| match extra(r)?.0 {
        place if place < rows => Ok(place),
        _ => Err(Bad::NoRow),
    })?;
    // Records of one index come in the kernel's order, so an index twice
    // is in order: the second part counts them.
    let (mut last, mut n) = (0, 0u64);
    let system = run(&mut r, |r| {
        let index = r.u64()?;
        let mut record = Reader::new(r.bytes()?);
        record.system_record()?;
        if !record.is_done() {
            return Err(Bad::Field(Refused::Trailing));
        }
        n = if index == last { n + 1 } else { 0 };
        last = index;
        Ok((index, n))
    })?;
    if !r.is_done() {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(ReadTables { streams, fences, writer_time, sessions, lapsed, leases, extras, system })
}

/// Reads a whole snapshot file, `bytes` holding it and nothing more.
///
/// # Errors
/// As [`head`], [`RowBlocks::take`] and [`tables`] give; a file that ends
/// inside its rows is refused [`Refused::PastEnd`].
pub fn read(bytes: &[u8]) -> Result<Read<'_>, Bad> {
    let (head, at) = head(bytes)?;
    let (_, rest) = bytes.split_at(ix64(at));
    let mut blocks = RowBlocks::new(&head);
    let (len, ended) = blocks.take(rest)?;
    if !ended {
        return Err(Bad::Field(Refused::PastEnd));
    }
    let (rows, rest) = rest.split_at(ix64(len));
    Ok(Read { head, rows, tables: tables(rest, blocks.count())? })
}
