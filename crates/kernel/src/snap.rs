//! A group's local snapshot, the kernel's half (spec/HEAL.md 2.10, "As
//! built in the kernel"): the cut, the load, the install row's apply and
//! the trim floor.
//!
//! - [`Cut`]: a cut of the row store at the applied index, opened between
//!   two steps and read one piece a step. Its rows come out in SHAPES 9's
//!   order (slot, then the key's bytes), with L2's tables as of the same
//!   index. Node hands it each entry before the group applies it
//!   ([`Cut::keep`]), and the cut saves each place the entry changes
//!   before its first edit, so the cut sees no edit made after its index.
//! - [`Load`]: a snapshot's head, its rows a piece a step, then its tables,
//!   in the file's order, into a new group with nothing in it.
//! - [`keeps`] and [`installed`]: the install row's apply.
//! - [`Trim`]: the least log index the group must keep, and which group
//!   segment and snapshot files may go.
//!
//! The rows are copied from the row store as key, version and bytes, and
//! loaded back into it, never through `data` (`row-store.5`, no switch:
//! nothing else could write them; the rows of `tests/snaps/` hold it).
//!
//! **The cut** copies the streams there at its open a piece a step, then
//! reads its rows in two passes, each a piece a step. The first walks the
//! places given before the open, a piece of places at a time, ended early
//! by its keys' bytes: it copies the key of each into the cut's own room
//! and sorts the piece's
//! rows into a run, by slot, then by the key's bytes, a 16-byte prefix
//! first (the slot and the key's first 14 bytes) so most compares never
//! leave the run's own list; the run's keys are then laid in its order.
//! The second merges the runs through a loser tree (one compare a level
//! for each row) and hands the rows out in order, each with its version
//! and value, a batch of 32 taken from the tree at a time so the reads of
//! their places overlap. A run's keys go once it has ended. The row store
//! keeps no order (a key's place is where its first apply put it), so a
//! sorted cut needs a sort, and runs sorted a piece at a time keep each
//! step bounded.
//!
//! **Copy before the first edit** (ROWSTORE part 3). The cut keeps a word
//! for each place given before its open: untouched, saved (with the
//! number of its copy) or passed. [`Cut::keep`] reads each entry before
//! the group applies it, as Node's picture does (`live.rs`), and saves the
//! version, presence and value of each place it changes that is still
//! untouched, with its end and its tie, and copies the applied layer of each stream it notes that
//! the pieces have not reached. A place the cut has handed out is passed,
//! so it is never saved again. Node hands it every entry: a piece checks
//! the group applied none the cut was not handed.
//!
//! **Absent rows** (SHAPES 9 field 7). A remove that takes a row out
//! leaves its key's place, with the remove's version, and a later remove
//! of the key answers that version (`judged-writes.4`). So the cut hands
//! out each place whose row is not there as an absent row, its key and
//! version with no value, and the load makes it a place with no row; a
//! copy loaded from a cut then answers and cuts as one that replayed the
//! log.
//!
//! Every read and every save is on the kernel thread, between two steps
//! (HEAL pick 8), so the cut needs no atomics and no lock: it relies on no
//! other thread reading the row store. Node cuts and loads a group's save
//! by `saves.rs`.

use alloc::vec;
use alloc::vec::Vec;

use rule::rule;
use wire::batch::Checked;
use wire::change::{Type, STEP_TEXT};
use wire::num::{ix, ix64, len32, len64};
use wire::record::Body;
use wire::slot::{slot_of, SLOT_MASK};
use wire::snapshot::{self, Answer, Extra, Fence, ReadHead, ReadTables, Row, Sealed, Stream, Writer};
use wire::snapshot::{HAS_CURRENT, HAS_VERSION};
use wire::value::{ARRAY, BYTES, OBJECT};
use wire::{Keys, Reader, Version};

use crate::apply::{parts, version};
use crate::chunks::Chunks;
use crate::effect::Notice;
use crate::group::Group;
use crate::index::Id;
use crate::input::Entry;
use crate::place::{KeyWords, Place};
use crate::streams::{Kept, Side};

/// How much one piece of a cut or a load may do in a step: a piece ends
/// after `rows` rows, or after the row that brings its bytes to `bytes` or
/// more, whichever comes first, and the cut's first pass walks `places`
/// places a step, or fewer if their keys reach `keys` bytes. A dial (HEAL
/// 7.2 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// The most rows a piece takes.
    pub rows: u32,
    /// A piece ends after the row that brings its bytes to this or more.
    pub bytes: u32,
    /// The places the cut's first pass walks a step. Each walk sorts its
    /// rows into a run, and the second pass merges the runs, so more
    /// places a step make fewer runs and a cheaper row in the second pass.
    /// The cut copies streams as many a step, before the walk.
    pub places: u32,
    /// A walk ends after the place whose key brings the keys it copied
    /// this step to this or more, since a key may be 16 MiB (SHAPES 5.2):
    /// a walk's room and time are bounded by its key bytes as well as by
    /// its places. One place's key is always taken whole.
    pub keys: u32,
}

/// The dial's first value, from the timed reading (HEAL 2.10,
/// `tests/snap_speed.rs`): a row handed out costs about four times a place
/// walked, so a piece hands out a quarter of the places a walk takes; and
/// pieces of 128 rows with walks of 512 places keep a step's 99th
/// percentile near 0.1 ms on 1,000,000 rows, where 256 and 1,024 took
/// about 0.15 to 0.2 ms.
pub const PIECE: Size = Size { rows: 128, bytes: 8 << 10, places: 512, keys: 32 << 10 };

/// One piece of a cut: its rows, in order, their bytes in one buffer the
/// caller owns and reuses.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Piece {
    bytes: Vec<u8>,
    rows: Vec<Cutted>,
}

/// One row of a piece: its key's length and its value's, its version, and
/// its end and tie.
type Cutted = (u32, u32, Version, Extra);

impl Piece {
    /// An empty piece.
    #[must_use]
    pub fn new() -> Piece {
        Piece::default()
    }

    /// Empties it, keeping its room.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.rows.clear();
    }

    /// How many rows it holds.
    #[must_use]
    pub fn len(&self) -> u32 {
        len32(&self.rows).unwrap_or(u32::MAX)
    }

    /// Whether it holds no row.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Its rows' bytes: each key's and value's, one after another.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        len64(&self.bytes)
    }

    /// Its rows, in order, as `wire`'s writer takes them.
    #[must_use]
    pub fn rows(&self) -> PieceRows<'_> {
        PieceRows { bytes: &self.bytes, rows: &self.rows }
    }

    /// Its room in bytes, for the room test.
    #[must_use]
    pub fn room(&self) -> u64 {
        room(&self.bytes) + room(&self.rows)
    }
}

/// The rows of a [`Piece`], in order.
#[derive(Clone, Debug)]
pub struct PieceRows<'a> {
    bytes: &'a [u8],
    rows: &'a [Cutted],
}

impl<'a> Iterator for PieceRows<'a> {
    type Item = (Row<'a>, Extra);

    fn next(&mut self) -> Option<(Row<'a>, Extra)> {
        let (&(key, value, version, extra), rest) = self.rows.split_first()?;
        let (k, after) = self.bytes.split_at(ix(key));
        let (v, after) = after.split_at(ix(value));
        self.rows = rest;
        self.bytes = after;
        Some((Row { key: k, version, bytes: v }, extra))
    }
}

/// One stream of a cut's tables: its kept answers are
/// `Tables::answers[from..to]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Noted {
    slot: u16,
    stream: u64,
    high: u64,
    from: u32,
    to: u32,
}

/// L2's tables as of a cut's index (`judging-state.1`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tables {
    cursor: Vec<(u16, Version)>,
    streams: Vec<Noted>,
    answers: Vec<Answer>,
    writer_time: u64,
    /// The sessions whose end the copy applied, rising.
    sessions: Vec<u64>,
    /// In a group of `#sessions`, as Node handed them in
    /// ([`Cut::sessions`]): the sessions its log lapsed, rising, and each
    /// lease row's session and writer time, by session rising.
    lapsed: Vec<u64>,
    leases: Vec<(u64, u64)>,
    /// The group's fences, each lock's name in `names`.
    fences: Vec<(u16, Span, Version)>,
    names: Vec<u8>,
    /// The system records in force, as Node handed them in
    /// ([`Cut::system`]), each with its index.
    system: Vec<(u64, Vec<u8>)>,
}

/// Where a name sits in its list's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) at: u64,
    pub(crate) len: u32,
}

impl Span {
    fn of<'b>(&self, bytes: &'b [u8]) -> &'b [u8] {
        &bytes[ix64(self.at)..ix64(self.at) + ix(self.len)]
    }
}

impl Tables {
    /// Each held slot's sequence, as a position: SHAPES 9 field 6.
    #[must_use]
    pub fn cursor(&self) -> &[(u16, Version)] {
        &self.cursor
    }

    /// Ends the file `w` writes: `out` gains its last rows and these
    /// tables. The cut copies the streams in the order it reaches them and
    /// the fences as the group made them, so they are put in SHAPES 9's
    /// order here, by the writer, off the cut's steps.
    #[must_use]
    pub fn end(mut self, w: Writer, out: &mut Vec<u8>) -> Sealed {
        let names = &self.names;
        self.streams.sort_unstable_by_key(|s| (s.slot, s.stream));
        self.fences.sort_unstable_by_key(|&(slot, name, _)| (slot, name.of(names)));
        let fences: Vec<Fence<'_>> = self
            .fences
            .iter()
            .map(|&(slot, name, token)| Fence {
                slot,
                name: core::str::from_utf8(name.of(names)).unwrap_or_default(),
                token,
            })
            .collect();
        let streams = self.streams.iter().map(|s| {
            let answers = &self.answers[ix(s.from)..ix(s.to)];
            // The kernel keeps no floor of its own, only the answers a
            // floor has not passed: the floor is the lowest of them.
            let floor = answers.first().map_or(0, |a| a.number);
            Stream { slot: s.slot, stream: s.stream, high: s.high, floor, answers }
        });
        let system: Vec<(u64, &[u8])> = self.system.iter().map(|(index, r)| (*index, &r[..])).collect();
        w.end(
            out,
            streams,
            &snapshot::Tables {
                fences: &fences,
                writer_time: self.writer_time,
                sessions: &self.sessions,
                lapsed: &self.lapsed,
                leases: &self.leases,
                system: &system,
            },
        )
    }

    /// Its room in bytes, for the room test.
    #[must_use]
    pub fn room(&self) -> u64 {
        room(&self.cursor)
            + room(&self.streams)
            + room(&self.answers)
            + room(&self.sessions)
            + room(&self.lapsed)
            + room(&self.leases)
            + room(&self.fences)
            + room(&self.names)
            + self.system.iter().map(|(_, r)| room(r)).sum::<u64>()
    }

    /// How many entries each table has, in SHAPES 9's order, and the writer
    /// time: what a tape's digest folds of them.
    pub(crate) fn counts(&self) -> [u64; 8] {
        [
            len64(&self.streams),
            len64(&self.fences),
            self.writer_time,
            len64(&self.sessions),
            len64(&self.lapsed),
            len64(&self.leases),
            len64(&self.system),
            len64(&self.answers),
        ]
    }

    /// The tables of `g` as applied now, with room for `streams` streams
    /// of one kept answer each, which the cut copies a piece a step. The
    /// room is asked for at the open and not touched there, so a step that
    /// copies streams moves a list to a bigger block only once the streams
    /// keep more than one answer each.
    fn of(g: &Group, streams: u32) -> Tables {
        let all = g.seq.applied_all();
        let (first, count) = g.opts.held;
        let cursor: Vec<(u16, Version)> = (first..first + count)
            .map(|slot| {
                let s = u16::try_from(slot).expect("kernel: a slot is a u16");
                (s, version(g.applied, all[ix(slot)]))
            })
            .collect();
        // The load gives every slot the sequence its cursor names, so a
        // record of a slot the group does not hold must not pass unseen.
        let held: u64 = cursor.iter().map(|&(_, v)| v.seq()).sum();
        let every: u64 = all.iter().sum();
        assert_eq!(held, every, "kernel: a cut at {}: a record of a slot the group does not hold", g.applied);
        // The judging state rides beside the rows (`judging-state.1`).
        // Off, the streams, the fences, the writer time and the ended
        // sessions are left out.
        if !rule!("judging-state.1", true, off = false) {
            return Tables { cursor, ..Tables::default() };
        }
        // The fences whole: two copies of plain lists.
        let (fences, names) = g.fences.applied();
        Tables {
            cursor,
            fences,
            names,
            // The streams are copied a piece a step, and each one an entry
            // notes first by `Cut::keep` (`Cut::copy_streams`).
            streams: Vec::with_capacity(ix(streams)),
            answers: Vec::with_capacity(ix(streams)),
            writer_time: g.time.applied,
            // The sessions the group's log has ended (`client-sessions.5`'s
            // need): a copy loaded after a trim has no log to find them in.
            sessions: g.lapses.applied().collect(),
            // A `#sessions` group's lapses and leases are Node's: handed in
            // by `Cut::sessions`.
            lapsed: Vec::new(),
            leases: Vec::new(),
            // And the system records by `Cut::system`.
            system: Vec::new(),
        }
    }
}

/// A kept answer as SHAPES 9 writes it.
fn answer(k: &Kept) -> Answer {
    let position = match (k.version(), k.current()) {
        (Some(v), _) => Some((HAS_VERSION, v)),
        (None, Some(c)) => Some((HAS_CURRENT, c)),
        (None, None) => None,
    };
    Answer { number: k.number, index: k.at, code: k.code, skipped: k.skipped, position }
}

/// A place's word in a cut: untouched, passed, or else its saved copy's
/// number plus 1.
const UNTOUCHED: u32 = 0;
const PASSED: u32 = u32::MAX;

/// A place's row as of the cut's index, saved before its first edit: its
/// version, whether it was there, and its value's bytes in `Cut::values`.
/// `at` is 64 bits: a group's values can pass 4 GiB, and while a cut is
/// open each may be edited.
#[derive(Clone, Copy, Debug)]
struct Saved {
    version: Version,
    here: bool,
    /// Its end and tie's number in `Cut::extras`, none for neither.
    extra: Option<u32>,
    at: u64,
    len: u32,
}

/// One row the first pass found, there or absent: its order's prefix (the
/// slot, then the key's first 14 bytes, zeros past its end), its run,
/// where its key sits in the run's keys, and its place.
#[derive(Clone, Copy, Debug)]
struct Found {
    pre: u128,
    run: u32,
    key: u32,
    len: u32,
    place: u32,
}

/// One sorted run of the first pass: `Cut::found[at..end]`, `at` the next
/// row to hand out, and its rows' keys laid in its order, so the second
/// pass reads each run's keys in turn. They go once the run has ended.
#[derive(Debug)]
struct Run {
    at: u32,
    end: u32,
    keys: Vec<u8>,
}

/// A run in the second pass's tree, with its next row's prefix beside it,
/// so a compare reads the tree's own list and leaves it only on a tie.
/// An ended run's prefix is [`ENDED`].
#[derive(Clone, Copy, Debug, Default)]
struct Head {
    pre: u128,
    run: u32,
}

/// An ended run's prefix: past every row's, whose top 16 bits, its slot,
/// are below 4096.
const ENDED: u128 = u128::MAX;

/// The rows the second pass takes from its heap at a time: it reads each
/// one's place before it copies any, so the reads of a batch's places
/// overlap.
const BATCH: u32 = 32;

/// A cut of one group's row store at its applied index.
#[derive(Debug)]
pub struct Cut {
    index: u64,
    /// The offset of the last record there.
    offset: u64,
    /// The last entry the group applied that the cut has seen: the
    /// applied index at the open, then each entry [`Cut::keep`] was
    /// handed. A piece checks the group has applied no other.
    seen: u64,
    /// The places given at the open: a place past them is not the cut's.
    to: u32,
    tables: Tables,
    /// The streams the table held at the open, `0..streams`, which the
    /// cut copies a piece a step from `streams_at` on; and a bit for each
    /// one `keep` copied first, before an entry noted it, which the pieces
    /// pass by. None when the tables are left out (`judging-state.1` off).
    streams: u32,
    streams_at: u32,
    streams_kept: Vec<u64>,
    /// A word for each of those places.
    state: Vec<u32>,
    saved: Vec<Saved>,
    values: Vec<u8>,
    extras: Vec<Extra>,
    /// The first pass's room: the keys of a piece's rows before their
    /// sort, and the rows found, sorted a run at a time.
    scratch: Vec<u8>,
    found: Vec<Found>,
    runs: Vec<Run>,
    /// The places walked by the first pass.
    walked: u32,
    /// The second pass: a tree of the runs, by their next rows, each
    /// node holding the run that lost there, the first the least of all
    /// (a loser tree: a row taken costs one compare a level); the rows
    /// taken from it and not yet handed out, `ready[next..]`, with a
    /// version and a presence for each; and the runs that ended in the
    /// last batch, whose keys go before the next.
    tree: Vec<Head>,
    ready: Vec<Found>,
    next: u32,
    versions: Vec<(Version, bool)>,
    ended: Vec<u32>,
    merging: bool,
}

impl Cut {
    /// Opens a cut of `g` at its applied index (`raft-snapshot.1`: a cut is
    /// only ever of what the group has applied), with its tables as of
    /// now. Node calls it between two steps.
    ///
    /// # Panics
    /// If the next record's offset is not one past the sum of the slots'
    /// sequences, or a slot the group does not hold has a sequence: a
    /// snapshot could not carry the offset (SHAPES 9).
    #[must_use]
    pub fn open(g: &Group) -> Cut {
        let to = g.share.given();
        let streams = if rule!("judging-state.1", true, off = false) { g.streams.count() } else { 0 };
        Cut {
            offset: g.next - 1,
            seen: g.applied,
            streams,
            streams_at: 0,
            // Zeroed room, so the open writes none of it.
            streams_kept: vec![0; ix(streams.div_ceil(64))],
            // `raft-snapshot.1`: the cut stands at the index its rows are
            // of, the applied one. Off, it names the next entry, which no
            // row of it holds.
            index: rule!("raft-snapshot.1", g.applied, off = g.applied + 1),
            to,
            tables: Tables::of(g, streams),
            // Zeroed room, so the open writes none of it.
            state: vec![UNTOUCHED; ix(to)],
            saved: Vec::new(),
            values: Vec::new(),
            extras: Vec::new(),
            scratch: Vec::new(),
            found: Vec::with_capacity(ix(to)),
            runs: Vec::new(),
            walked: 0,
            tree: Vec::new(),
            ready: Vec::new(),
            next: 0,
            versions: Vec::new(),
            ended: Vec::new(),
            merging: false,
        }
    }

    /// The index it stands at.
    #[must_use]
    pub fn index(&self) -> u64 {
        self.index
    }

    /// The offset of the last record there, 0 for none.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Each held slot's sequence, as a position: SHAPES 9 field 6.
    #[must_use]
    pub fn cursor(&self) -> &[(u16, Version)] {
        self.tables.cursor()
    }

    /// Its tables, once every row has been handed out.
    ///
    /// # Panics
    /// If a row has not been: the caller's fault, since a stream may not
    /// be copied yet either.
    #[must_use]
    pub fn into_tables(self) -> Tables {
        assert!(self.done(), "kernel: a cut's tables are taken once its last row is");
        self.tables
    }

    /// For a group of `#sessions`, what Node keeps of it from its log and
    /// the snapshot carries in its stead (SHAPES 9 field 8, tables 6 and
    /// 7): the sessions its log lapsed, rising, and each lease row's
    /// session id and writer time, by id rising, both as of the cut's
    /// index. Node hands them in at the open, from `sessions.rs`; the
    /// group itself holds neither. Off (`judging-state.1`), they are left
    /// out, as the group's own tables are.
    ///
    /// # Panics
    /// If either list is not rising: Node's fault.
    pub fn sessions(&mut self, lapsed: impl IntoIterator<Item = u64>, leases: impl IntoIterator<Item = (u64, u64)>) {
        if !rule!("judging-state.1", true, off = false) {
            return;
        }
        let t = &mut self.tables;
        t.lapsed.clear();
        t.lapsed.extend(lapsed);
        t.leases.clear();
        t.leases.extend(leases);
        assert!(
            t.lapsed.windows(2).all(|w| w[0] < w[1]) && t.leases.windows(2).all(|w| w[0].0 < w[1].0),
            "kernel: a snapshot's sessions lapsed and leases are handed in by id rising, once each"
        );
    }

    /// The system records in force as of the cut's index, each with its
    /// index, which rise: Node keeps them (`home.rs`), and hands them in at
    /// the open (SHAPES 9, "Table 9").
    pub fn system(&mut self, records: Vec<(u64, Vec<u8>)>) {
        self.tables.system = records;
    }

    /// Whether every row has been handed out.
    #[must_use]
    pub fn done(&self) -> bool {
        self.merging && self.tree.first().is_none_or(|h| h.pre == ENDED) && ix(self.next) == self.ready.len()
    }

    /// Whether it is in its second pass, handing rows out; in its first, a
    /// piece hands out none.
    #[must_use]
    pub fn handing_out(&self) -> bool {
        self.merging
    }

    /// Its room in bytes, for the room test.
    #[must_use]
    pub fn room(&self) -> u64 {
        self.tables.room()
            + room(&self.streams_kept)
            + room(&self.state)
            + room(&self.saved)
            + room(&self.values)
            + room(&self.extras)
            + room(&self.scratch)
            + room(&self.found)
            + room(&self.runs)
            + self.runs.iter().map(|r| room(&r.keys)).sum::<u64>()
            + room(&self.tree)
            + room(&self.ready)
            + room(&self.versions)
            + room(&self.ended)
    }

    /// One piece: in the first pass, `size.places` places walked and their
    /// rows sorted into a run; in the second, rows added to `out` in
    /// order, at most `size`'s. True once every row has been handed out.
    ///
    /// # Panics
    /// If the group has applied an entry the cut was not handed
    /// ([`Cut::keep`]): Node's fault, which would make the cut wrong
    /// with no sign.
    pub fn piece(&mut self, g: &Group, c: &Chunks, size: Size, out: &mut Piece) -> bool {
        assert!(
            g.applied == self.seen,
            "kernel: the group applied entry {} and its cut was handed entries only to {}: each entry goes to `Cut::keep` before it applies",
            g.applied,
            self.seen
        );
        if self.streams_at < self.streams {
            self.copy_streams(g, size.places.max(1));
            return false;
        }
        if !self.merging {
            self.walk(g, c, size.places.max(1), size.keys.max(1));
            if self.walked == self.to {
                self.merging = true;
                self.ready.reserve_exact(ix(BATCH));
                self.versions.reserve_exact(ix(BATCH));
                self.ended.reserve_exact(ix(BATCH));
                self.build();
            }
            return self.done();
        }
        self.hand_out(g, c, size, out);
        self.done()
    }

    /// The streams' pass, before the rows': the next `most` streams of
    /// those at the open copied, each with its applied layer as of the
    /// cut's index, but those `keep` copied first.
    fn copy_streams(&mut self, g: &Group, most: u32) {
        let end = self.streams_at.saturating_add(most).min(self.streams);
        for id in self.streams_at..end {
            if self.streams_kept[ix(id / 64)] & (1 << (id % 64)) == 0 {
                copy_stream(&mut self.tables, g, id);
            }
        }
        self.streams_at = end;
    }

    /// The first pass: the next `most` places walked, or fewer once their
    /// keys reach `keys` bytes, each one's row as of the cut's index found,
    /// there or absent, and the run sorted, its keys laid in its order.
    fn walk(&mut self, g: &Group, c: &Chunks, most: u32, keys: u32) {
        let end = self.walked.saturating_add(most).min(self.to);
        let start = len32(&self.found).expect("kernel: fewer than 2^32 rows");
        let run = len32(&self.runs).expect("kernel: fewer than 2^32 runs");
        self.scratch.clear();
        let mut walked = self.walked;
        for k in self.walked..end {
            let row = g.share.row(k).expect("kernel: a place given before the cut's open is there");
            let p = c.place(row);
            // A place whose row is not there is found too: it is handed
            // out as an absent row, its remove's version kept.
            let at = len32(&self.scratch).expect("kernel: a piece's keys are under 4 GiB");
            p.copy_key(&g.big, &mut self.scratch);
            let key = &self.scratch[ix(at)..];
            let len = len32(key).expect("kernel: a key is under 4 GiB");
            self.found.push(Found { pre: prefix(key), run, key: at, len, place: k });
            walked = k + 1;
            if len64(&self.scratch) >= u64::from(keys) {
                break;
            }
        }
        self.walked = walked;
        let Cut { found, scratch, runs, .. } = self;
        let rows = &mut found[ix(start)..];
        if rows.is_empty() {
            return;
        }
        rows.sort_unstable_by(|a, b| a.pre.cmp(&b.pre).then_with(|| key_of(scratch, a).cmp(key_of(scratch, b))));
        let mut keys = Vec::with_capacity(scratch.len());
        for f in rows.iter_mut() {
            let at = len32(&keys).expect("kernel: a piece's keys are under 4 GiB");
            keys.extend_from_slice(key_of(scratch, f));
            f.key = at;
        }
        let end = len32(found).expect("kernel: fewer than 2^32 rows");
        runs.push(Run { at: start, end, keys });
    }

    /// The second pass: rows handed out in order into `out`, at most
    /// `size`'s, a batch taken from the heap at a time.
    fn hand_out(&mut self, g: &Group, c: &Chunks, size: Size, out: &mut Piece) {
        let from = len64(&out.bytes);
        let mut rows = 0u32;
        loop {
            if ix(self.next) == self.ready.len() {
                self.take();
                if self.ready.is_empty() {
                    return;
                }
            }
            // Each place's version and presence first, and with them a read
            // of the place, so the reads overlap; each row then copied from
            // it. A row taken in an earlier step is read again, since an
            // entry applied since may have saved its place.
            let Cut { state, saved, values, extras, runs, ready, next, versions, .. } = self;
            versions.clear();
            versions.extend(ready[ix(*next)..].iter().map(|f| match state[ix(f.place)] {
                UNTOUCHED => g.share.row(f.place).map_or((Version::default(), false), |row| {
                    let p = c.place(row);
                    (p.applied(), p.here_applied())
                }),
                s => {
                    let s = saved[ix(s - 1)];
                    (s.version, s.here)
                }
            }));
            for &(v, here) in &*versions {
                if rows >= size.rows.max(1) || len64(&out.bytes) - from >= u64::from(size.bytes.max(1)) {
                    return;
                }
                let f = ready[ix(*next)];
                out.bytes.extend_from_slice(key_of(&runs[ix(f.run)].keys, &f));
                // An absent row's value is none: a length of 0, which no
                // value has (SHAPES 9 field 7).
                let (len, extra) = match state[ix(f.place)] {
                    _ if !here => (0, Extra::default()),
                    UNTOUCHED => {
                        let row = g.share.row(f.place).expect("kernel: a cut's place is given");
                        let p = c.place(row);
                        let at = len64(&out.bytes);
                        p.copy_value(&g.big, &mut out.bytes);
                        let len = u32::try_from(len64(&out.bytes) - at).expect("kernel: a value is under 4 GiB");
                        (len, extra_of(g, p, row).unwrap_or_default())
                    }
                    s => {
                        let s = saved[ix(s - 1)];
                        out.bytes.extend_from_slice(&values[ix64(s.at)..ix64(s.at) + ix(s.len)]);
                        (s.len, s.extra.map_or(Extra::default(), |x| extras[ix(x)]))
                    }
                };
                out.rows.push((f.len, len, v, extra));
                state[ix(f.place)] = PASSED;
                *next += 1;
                rows += 1;
            }
        }
    }

    /// The tree built over the runs: run `r` is leaf `k + r` of `k`, node
    /// `n`'s children are `2n` and `2n + 1`, and each node `1..k` holds the
    /// loser of its children's winners; node 0 holds the winner of all.
    fn build(&mut self) {
        let k = self.runs.len();
        let mut win = Vec::with_capacity(2 * k);
        win.resize(2 * k, Head::default());
        for (r, run) in (0u32..).zip(&self.runs) {
            win[k + ix(r)] = Head { pre: self.found[ix(run.at)].pre, run: r };
        }
        self.tree = vec![Head { pre: ENDED, run: 0 }; k.max(1)];
        for n in (1..k).rev() {
            let (a, b) = (win[2 * n], win[2 * n + 1]);
            let (w, l) = if self.before(b, a) { (b, a) } else { (a, b) };
            win[n] = w;
            self.tree[n] = l;
        }
        if k > 0 {
            self.tree[0] = win[1];
        }
    }

    /// The next batch of rows taken from the tree into `ready`, the keys
    /// of the runs that ended in the last batch let go first.
    fn take(&mut self) {
        for &r in &self.ended {
            self.runs[ix(r)].keys = Vec::new();
        }
        self.ended.clear();
        self.ready.clear();
        self.next = 0;
        let k = len32(&self.runs).expect("kernel: fewer than 2^32 runs");
        while len32(&self.ready).is_some_and(|n| n < BATCH) {
            let Some(&top) = self.tree.first().filter(|h| h.pre != ENDED) else { return };
            let run = &mut self.runs[ix(top.run)];
            self.ready.push(self.found[ix(run.at)]);
            run.at += 1;
            let mut up = if run.at == run.end {
                self.ended.push(top.run);
                Head { pre: ENDED, run: top.run }
            } else {
                Head { pre: self.found[ix(run.at)].pre, run: top.run }
            };
            // From the run's leaf to the root, one compare a node: the
            // row taken was the winner, so only its path changes.
            let mut n = (k + top.run) >> 1;
            while n > 0 {
                let there = self.tree[ix(n)];
                if self.before(there, up) {
                    self.tree[ix(n)] = up;
                    up = there;
                }
                n >>= 1;
            }
            self.tree[0] = up;
        }
    }

    /// Whether run `a`'s next row comes before run `b`'s: by their
    /// prefixes, and on a tie by their whole keys; an ended run comes
    /// after every row.
    fn before(&self, a: Head, b: Head) -> bool {
        a.pre < b.pre || a.pre == b.pre && a.pre != ENDED && self.key_at(a) < self.key_at(b)
    }

    /// A run's next row's key.
    fn key_at(&self, h: Head) -> &[u8] {
        let run = &self.runs[ix(h.run)];
        key_of(&run.keys, &self.found[ix(run.at)])
    }

    /// The entry `e`, which the group applies next: each place it changes
    /// that the cut has not handed out or passed is saved first, as it
    /// stands at the cut's index. `mark` is the mark of an earlier strict
    /// read of its bytes, if any; gives the mark of this one. An entry
    /// that does not read changes no row, and is passed by. Node hands the
    /// cut every entry, empty ones too, so a piece can check it missed
    /// none.
    ///
    /// # Panics
    /// If `e` is not the entry after the last one the cut saw: Node's
    /// fault.
    pub fn keep(
        &mut self,
        g: &Group,
        c: &Chunks,
        e: Entry<'_>,
        mark: Option<Checked>,
        keys: &mut Keys,
    ) -> Option<Checked> {
        assert!(
            e.index == self.seen + 1 && g.applied == self.seen,
            "kernel: a cut that saw entries to {} is handed entry {}, the group having applied {}: each entry goes to `Cut::keep` once, in order, before it applies",
            self.seen,
            e.index,
            g.applied
        );
        self.seen = e.index;
        let data = e.data;
        if data.is_empty() || self.done() {
            return mark;
        }
        let read = match mark {
            Some(m) => wire::batch::open(data, m),
            None => wire::batch::read(data, keys),
        };
        let Ok(b) = read else { return mark };
        let mask = g.opts.mask();
        for rec in b.records() {
            // The streams the record notes, copied first if the pieces
            // have not reached them: a bare mark's, and a row record's by
            // its partition's slot, or by its whole key's when the two
            // differ (the apply's off form of `record-key.1`), so the
            // cut copies the stream the apply notes either way.
            match (&rec.body, parts(&rec.body)) {
                (&Body::Mark { numbers, slot }, _) => self.keep_stream(g, slot, numbers.stream),
                (_, Some((row, numbers, _))) => {
                    let (a, b) = (row.slot(mask).unwrap_or_default(), slot_of(row.bytes(), mask));
                    self.keep_stream(g, a, numbers.stream);
                    if b != a {
                        self.keep_stream(g, b, numbers.stream);
                    }
                }
                _ => {}
            }
            let Some((row, _, Some(_))) = parts(&rec.body) else { continue };
            let Some(k) = g.place_of(c, row.bytes()) else { continue };
            if k >= self.to || self.state[ix(k)] != UNTOUCHED {
                continue;
            }
            let Some(row) = g.share.row(k) else { continue };
            let p = c.place(row);
            let at = len64(&self.values);
            p.copy_value(&g.big, &mut self.values);
            let extra = extra_of(g, p, row).map(|x| {
                self.extras.push(x);
                len32(&self.extras).expect("kernel: fewer saved copies than places") - 1
            });
            self.saved.push(Saved { version: p.applied(), here: p.here_applied(), extra, at, len: p.value_len() });
            self.state[ix(k)] = len32(&self.saved).expect("kernel: fewer saved copies than places");
        }
        Some(b.checked())
    }

    /// The stream `(slot, stream)` copied with its applied layer as it
    /// stands, before an entry notes it, if the cut's pieces have not
    /// copied it yet and it was there at the open.
    fn keep_stream(&mut self, g: &Group, slot: u16, stream: u64) {
        let Some(id) = g.streams.id_of(slot, stream) else { return };
        if id < self.streams_at || id >= self.streams {
            return;
        }
        let (word, bit) = (ix(id / 64), 1u64 << (id % 64));
        if self.streams_kept[word] & bit == 0 {
            self.streams_kept[word] |= bit;
            copy_stream(&mut self.tables, g, id);
        }
    }
}

/// What the place `p`, row number `r`, holds beside its value as applied:
/// its end and its tie, none for a row with neither, which costs one test.
fn extra_of(g: &Group, p: &Place, r: u32) -> Option<Extra> {
    if !p.side_tables() {
        return None;
    }
    let tie = g.ties.applied_of(p, r);
    let x = Extra { ending: g.expiry.applied_of(p, r), tie: (tie != 0).then_some(tie) };
    // Off (`judging-state.1`), they are left out, as the tables are.
    (rule!("judging-state.1", true, off = false) && !x.is_none()).then_some(x)
}

/// Stream `id` of `g` into `t`, with its applied layer as it stands: its
/// high mark and its kept answers, if the apply has noted it.
fn copy_stream(t: &mut Tables, g: &Group, id: u32) {
    let s = g.streams.layers(id);
    if !s.applied.noted {
        return;
    }
    let from = len32(&t.answers).expect("kernel: fewer than 2^32 kept answers");
    t.answers.extend(g.streams.each(id, Side::Applied).map(answer));
    let to = len32(&t.answers).expect("kernel: fewer than 2^32 kept answers");
    t.streams.push(Noted { slot: s.slot, stream: s.stream, high: s.applied.mark, from, to });
}

/// A found row's key.
fn key_of<'k>(keys: &'k [u8], f: &Found) -> &'k [u8] {
    &keys[ix(f.key)..ix(f.key) + ix(f.len)]
}

/// A key's order prefix: its slot (SHAPES 9 orders by it first), then the
/// key's first 14 bytes, zeros past its end. Two keys whose prefixes
/// differ are in the prefixes' order; two whose prefixes are equal are in
/// their whole bytes' order.
fn prefix(key: &[u8]) -> u128 {
    let mut b = [0u8; 16];
    let n = key.len().min(14);
    b[2..2 + n].copy_from_slice(&key[..n]);
    b[..2].copy_from_slice(&key_slot(key).to_be_bytes());
    u128::from_be_bytes(b)
}

/// The slot of a row key's list, as SHAPES 9 orders rows: its first
/// step's payload's, as `wire::change::Steps::payload` gives it, read by
/// structure, since the key was read strictly when it was applied.
fn key_slot(key: &[u8]) -> u16 {
    let mut r = Reader::new(key);
    let payload = (|| {
        r.varint().ok()?;
        if r.u8().ok()? == STEP_TEXT {
            r.bytes().ok()
        } else {
            let from = r;
            r.varint().ok()?;
            Some(r.since(from))
        }
    })();
    payload.map_or(0, |p| slot_of(p, SLOT_MASK))
}

/// A snapshot loaded into a group, a piece a step: a new one, or one whose
/// rows were too far behind to be brought up by its log (spec/DISK.md 2.15).
#[derive(Debug, Default)]
pub struct Load {
    rows: u64,
    /// The room a value's tags are read with.
    keys: Keys,
    /// Into a group the main thread was told of, whose rows then change as by
    /// records: the row number of each of the snapshot's rows, in its order,
    /// which a new group's places follow by themselves.
    over: Option<Vec<u32>>,
}

impl Load {
    /// Begins the load of the snapshot whose head is `s` into `g`: the
    /// applied index and the commit, each slot's sequence and the offset of
    /// the next record. Of a group with rows only those stay. Once the main
    /// thread was `told` of the group, each row the snapshot has otherwise
    /// changes as by a record of its own; before that it reads them from the
    /// open's answer on. Node steps no other input of the group until
    /// [`Load::end`].
    ///
    /// # Panics
    /// If `g` applied an entry past `s`, `s` is another group's, or a
    /// cursor's slot is not one `g` holds: each the caller's fault, or a file
    /// `wire`'s checks passed that no cut wrote.
    #[must_use]
    pub fn begin(g: &mut Group, s: &ReadHead<'_>, told: bool) -> Load {
        assert!(
            g.applied <= s.index && g.overlay.is_empty(),
            "kernel: a snapshot at {} loads into a group that is not past it and judges nothing, not one at {}",
            s.index,
            g.applied
        );
        assert!(
            s.group.resource == g.opts.resource && s.group.group == g.opts.group,
            "kernel: a snapshot of group {} of another resource or group loads into group {}",
            s.group.group,
            g.opts.group
        );
        let over = (told || g.share.given() > 0).then(Vec::new);
        g.begins_again();
        let (first, count) = g.opts.held;
        for (slot, v) in s.cursor {
            assert!(
                u32::from(slot).wrapping_sub(first) < count,
                "kernel: a snapshot's cursor names slot {slot}, which group {} does not hold",
                g.opts.group
            );
            g.seq.apply(slot, v.seq());
        }
        g.seq.reset_ends();
        // What a snapshot holds is committed: the commit starts at its
        // index, as an install resets it (`raft-snapshot.10`, slice 1's).
        g.applied = s.index;
        g.tail.commit = g.tail.commit.max(s.index);
        g.next = s.offset + 1;
        g.next_end = g.next;
        Load { over, ..Load::default() }
    }

    /// Ends the load, every row in its place: the rows' ends and ties, the
    /// streams with their kept answers, the fences, the writer time and the
    /// ended sessions. A `#sessions` group's lapses and leases
    /// (`t.lapsed()`, `t.leases()`) are Node's, not the group's: Node takes
    /// them up from `t`.
    ///
    /// # Panics
    /// If a stream's high mark is not its highest kept answer, or an end or
    /// a tie is of no row: a file `wire`'s checks passed that no cut wrote.
    pub fn end(self, g: &mut Group, c: &mut Chunks, t: &ReadTables<'_>) {
        t.extras(|place, x| {
            let row = u32::try_from(place).ok().and_then(|k| match &self.over {
                None => g.share.row(k),
                Some(rows) => rows.get(ix(k)).copied(),
            });
            let row = row.expect("kernel: a snapshot's end or tie is of a row it holds");
            let p = c.place_mut(row);
            assert!(p.here_applied(), "kernel: a snapshot's end or tie is of a row that is there");
            if !x.ending.is_none() {
                g.expiry.made(p, row, x.ending);
            }
            if let Some(session) = x.tie {
                g.ties.made(p, row, session);
            }
        });
        t.fences(|f| g.fences.raise_applied(f.slot, f.name, f.token));
        g.fences.reset_ends();
        t.streams(|st| {
            let id = g.streams.find(st.slot, st.stream);
            for a in st.answers {
                let (version, current) = match a.position {
                    Some((HAS_VERSION, v)) => (Some(v), None),
                    Some((_, c)) => (None, Some(c)),
                    None => (None, None),
                };
                let k = Kept::new(a.number, a.code, a.skipped, version, current, a.index);
                g.streams.note(id, Side::Applied, 0, k, true);
            }
            let mark = g.streams.all()[ix(id)].applied.mark;
            assert!(
                mark == st.high,
                "kernel: a snapshot's stream {} of slot {} has high mark {} and highest kept answer {mark}",
                st.stream,
                st.slot,
                st.high
            );
        });
        g.streams.reset_ends();
        g.time.applied = t.writer_time;
        g.time.end = t.writer_time;
        for session in t.sessions() {
            g.lapses.ended_applied(session);
        }
        // What changed over a group with rows is the next take's to tell.
        if self.over.is_none() {
            g.window.loaded();
            g.taken = g.applied;
        }
    }

    /// One piece of rows from `rows` into `g`, at most `size`'s: each into
    /// a new place and the key index, made in the open window, with no
    /// notice. True once `rows` has ended.
    ///
    /// # Panics
    /// If a key comes twice: a file `wire`'s checks passed that no cut
    /// wrote.
    pub fn piece<'a>(
        &mut self,
        g: &mut Group,
        c: &mut Chunks,
        rows: &mut impl Iterator<Item = Row<'a>>,
        size: Size,
    ) -> bool {
        let (mut n, mut bytes) = (0u32, 0u64);
        while n < size.rows.max(1) && bytes < u64::from(size.bytes.max(1)) {
            let Some(r) = rows.next() else { return true };
            self.put(g, c, r);
            n += 1;
            bytes += len64(r.key) + len64(r.bytes);
        }
        false
    }

    /// One row into its place, a new one or the one its key has: a row there,
    /// or an absent row as a place with no row that keeps its remove's
    /// version (SHAPES 9 field 7).
    fn put(&mut self, g: &mut Group, c: &mut Chunks, r: Row<'_>) {
        let h = g.index.hash(r.key);
        let found = g.index.find(h, |id| match id {
            Id::Row(x) => c.place(x).key_is(&g.big, &KeyWords::pack(r.key)),
            Id::Overlay(_) => false,
        });
        let row = match found {
            Err(hole) => {
                let row = g.share.give(c, &g.big, r.key);
                self.make(g, c.place_mut(row), row, r);
                g.index.put(hole, Id::Row(row));
                row
            }
            Ok(Id::Row(row)) if self.over.is_some() => {
                self.change(g, c.place_mut(row), row, r);
                row
            }
            Ok(_) => panic!("kernel: a snapshot holds a key twice, the row of version {:?}", r.version),
        };
        self.rows += 1;
        if let Some(rows) = &mut self.over {
            rows.push(row);
        }
    }

    /// A key's first place, `p`.
    fn make(&mut self, g: &mut Group, p: &mut Place, row: u32, r: Row<'_>) {
        let here = r.here();
        p.make(&mut g.big, r.key, r.bytes, r.version, (r.version, here));
        g.window.made(p);
        if here {
            p.set_bytes_applied(holds_bytes(r.bytes, &mut self.keys));
            if self.over.is_some() {
                g.window.notice(p, row, Type::Update.code(), true);
            }
        } else {
            // As a remove leaves it: the key and the version, no value, no
            // row. Made in the open window, so as of the last take it was
            // not there, and no row is counted.
            p.set_applied(r.version, false);
            g.window.moved(false);
        }
    }

    /// The place `p` its key has, as the snapshot's row leaves it. A row of
    /// the version it has is the row it has. Its end and its tie come with
    /// the tables.
    fn change(&mut self, g: &mut Group, p: &mut Place, row: u32, r: Row<'_>) {
        p.set_ends_applied(false);
        p.set_ends_at_end(false);
        p.set_tied(false);
        let (was, here) = (p.here_applied(), r.here());
        if (p.applied(), was) != (r.version, here) {
            let fresh = g.window.save(p, &g.big);
            p.set_value(&mut g.big, r.bytes);
            p.set_applied(r.version, here);
            p.set_bytes_applied(here && holds_bytes(r.bytes, &mut self.keys));
            if was != here {
                g.window.moved(here);
            }
            let flags = if here { Type::Update.code() } else { Type::Remove.code() | Notice::GONE };
            if was || here {
                g.window.notice(p, row, flags, fresh);
            }
        }
        p.set_end(r.version, here);
    }

    /// How many rows it has loaded, absent rows among them.
    #[must_use]
    pub fn rows(&self) -> u64 {
        self.rows
    }
}

/// Whether a value holds bytes (value tag 10) at any depth, as the apply
/// marks a whole-row set's. A scalar's tag is its first byte; an object or
/// an array is walked, strictly, since `wire`'s walk by structure alone
/// is its own (owed to `wire`, HEAL 2.10).
fn holds_bytes(value: &[u8], keys: &mut Keys) -> bool {
    match value.first() {
        Some(&BYTES) => true,
        Some(&(OBJECT | ARRAY)) => Reader::new(value).value_tags(keys).is_ok_and(|(_, tags)| tags & (1 << BYTES) != 0),
        _ => false,
    }
}

/// A group's log: entries `first` to `last`, none when `last` is below
/// `first`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Log {
    /// Its first entry's index.
    pub first: u64,
    /// Its last entry's index.
    pub last: u64,
}

/// Whether an install of a snapshot at `index` and `term` keeps the log
/// after it: only when the log holds `index` with `term`
/// (`raft-snapshot.9`). `term_at` is the term of the log's entry at
/// `index`, none when it holds none.
#[must_use]
pub fn keeps(term_at: Option<u64>, term: u64) -> bool {
    // Off, an entry at the index keeps the log whatever its term.
    rule!("raft-snapshot.9", term_at == Some(term), off = term_at.is_some())
}

/// The group's log once an install row of a snapshot at `index` is
/// applied, at the install and at boot: it starts after `index`, with the
/// entries after it when the row says they are kept, and none when not.
#[must_use]
pub fn installed(log: Log, index: u64, kept: bool) -> Log {
    let first = index + 1;
    if kept {
        Log { first, last: log.last.max(index) }
    } else {
        Log { first, last: index }
    }
}

/// What holds a group's log and files back beside its snapshot: the
/// start of the history window, as a log index, and the indexes readers
/// and pins still need.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keep<'a> {
    /// The index the history window starts at, if the resource keeps a
    /// history: a plain index, since the history setting's words for users
    /// are the owner's (HEAL 7.3 item 9). The caller passes the index of
    /// the snapshot it keeps at the window's start, not any index inside
    /// the window: the log is kept back to it, and
    /// [`Trim::snapshot_goes`] keeps the snapshot file at exactly that
    /// index, and no other, as the window's.
    pub history: Option<u64>,
    /// The lowest index each reader and pin still needs, and the index of
    /// each snapshot a send still reads.
    pub pins: &'a [u64],
}

/// A group's trim: the newest snapshot file `io` has flushed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trim {
    written: u64,
}

impl Trim {
    /// No snapshot written.
    #[must_use]
    pub fn new() -> Trim {
        Trim::default()
    }

    /// `io` flushed a snapshot file at `index`: a cut in flight never
    /// counts, and an older one never moves the floor back.
    pub fn written(&mut self, index: u64) {
        self.written = self.written.max(index);
    }

    /// The newest snapshot flushed, 0 for none.
    #[must_use]
    pub fn snapshot(&self) -> u64 {
        self.written
    }

    /// The least log index the group must keep: entries below it may go.
    #[must_use]
    pub fn floor(&self, keep: &Keep<'_>) -> u64 {
        // Log goes only below the flushed snapshot's index
        // (`raft-snapshot.5`). Off, its own entry goes too.
        let flushed = rule!("raft-snapshot.5", self.written, off = self.written + 1);
        // No log goes before a snapshot is flushed (`raft-snapshot.4`).
        // Off, with none flushed every entry may go.
        let mut floor =
            rule!("raft-snapshot.4", flushed.max(1), off = if self.written == 0 { u64::MAX } else { flushed });
        // The history setting holds the log back to its window's start.
        // Off, the window holds nothing.
        if let Some(h) = keep.history {
            floor = rule!("tier.8", floor.min(h), off = floor);
        }
        // A reader or a pin holds the log back to what it needs. Off, they
        // hold nothing.
        let pinned = keep.pins.iter().copied().min().unwrap_or(u64::MAX);
        rule!("tier.10", floor.min(pinned), off = floor)
    }

    /// Whether a group segment whose last entry is `last` may go: never
    /// the newest, which holds the group's newest hard state, and else
    /// only once no entry it holds is one the group keeps (`tier.10`).
    #[must_use]
    pub fn segment_goes(&self, keep: &Keep<'_>, last: u64, newest: bool) -> bool {
        !newest && last < self.floor(keep)
    }

    /// Whether the snapshot file at `index` may go: never the newest
    /// flushed one or one being written, never the history window's (the
    /// one at `keep.history`'s index, which the caller sets to that
    /// snapshot's index), and never one a pin names.
    #[must_use]
    pub fn snapshot_goes(&self, keep: &Keep<'_>, index: u64) -> bool {
        if index >= self.written || keep.history == Some(index) {
            return false;
        }
        // A snapshot a pin names stays (`tier.10`). Off, a pin holds none.
        !rule!("tier.10", keep.pins.contains(&index), off = false)
    }
}

/// A buffer's room in bytes.
fn room<T>(v: &Vec<T>) -> u64 {
    let each = u64::try_from(size_of::<T>()).unwrap_or(u64::MAX);
    u64::try_from(v.capacity()).unwrap_or(u64::MAX).saturating_mul(each)
}
