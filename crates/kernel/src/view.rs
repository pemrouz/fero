//! A group's read views (DESIGN 2.4): what a caller may read without
//! changing the group.
//!
//! The simulator's runs beside the plain model read them after each step and
//! compare them with the model's. Each view gives its items in the kernel's
//! own order: the runs compare them as sets, so the kernel sorts nothing. A
//! run's hash takes the rows in this order, so a change of it moves every
//! seed's line.
//!
//! A new group has no rows, and its tables and log end hold only each
//! slot's sequence and writer time, all 0.
//!
//! Most views show the rows as applied now. The reads ([`Group::read`],
//! [`Group::read_pass`], [`Group::key_at`], [`Group::count`]) show them as
//! of the last take instead: a row the open window changed is read from its saved copy, and
//! a row the window made is not there yet (`row-store.3`, `window.rs`).

use alloc::vec::Vec;

use wire::record::Ending;
use wire::Version;

use wire::num::ix;

use crate::chunks::Chunks;
use crate::effect::Answer;
use crate::group::Group;
use crate::index::{Id, Index};
use crate::input::GroupOpts;
use crate::place::KeyWords;
use crate::streams::Side;
#[cfg(feature = "tally")]
use crate::tally::Tally;
use crate::window::Then;

/// What [`Group::rows`] calls for each row: its key's bytes, its version
/// and its value's bytes.
pub type RowVisit<'f> = dyn FnMut(&[u8], Version, &[u8]) + 'f;

/// What [`Group::read_pass`] calls for each row: its row number, its key's
/// bytes, its version and its value's bytes.
pub type NumberedVisit<'f> = dyn FnMut(u32, &[u8], Version, &[u8]) + 'f;

/// What [`Group::read_pass_from`] calls for each row, as
/// [`NumberedVisit`]: false when it takes no more.
pub type PassVisit<'f> = dyn FnMut(u32, &[u8], Version, &[u8]) -> bool + 'f;

/// One fact of a group's tables, applied or at the log end the judge
/// reads: the rows (the log end's alone), the slot sequences, the stream
/// table and writer time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EndItem<'a> {
    /// A key's version and presence at the log end, and whether only the
    /// overlay holds it (the key has no place yet).
    Row { key: &'a [u8], version: Version, here: bool, overlay: bool },
    /// A slot's sequence.
    Seq { slot: u32, seq: u64 },
    /// A stream's mark.
    Mark { slot: u32, stream: u64, mark: u64 },
    /// An answer kept for a stream's number, applied or pending in the
    /// tail, and the index of the entry that holds its record.
    Kept {
        slot: u32,
        stream: u64,
        number: u64,
        code: u8,
        version: Option<Version>,
        current: Option<Version>,
        index: u64,
    },
    /// Writer time.
    Time(u64),
}

/// One fact of the applied tables, never a row.
pub type TableItem = EndItem<'static>;

/// A row at a place: its key, its version and its value, none when the row
/// is not there.
pub(crate) type PlaceRow<'a> = (&'a [u8], Version, Option<&'a [u8]>);

impl Group {
    /// What the group was made with.
    #[must_use]
    pub fn opts(&self) -> GroupOpts {
        self.opts
    }

    /// Whether the group keeps rows (`stream-rows.1`; `rowless.rs`).
    #[must_use]
    pub fn keeps_rows(&self) -> bool {
        self.keeps_rows
    }

    /// The index of the last entry applied.
    #[must_use]
    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// How many records the group has applied, outcome records among
    /// them: one less than the offset of the next record to apply (SHAPES
    /// 5.3 field 5). The meter's `records` under a thread a group
    /// (spec/SHELL.md 2.15).
    #[must_use]
    pub fn records(&self) -> u64 {
        self.next - 1
    }

    /// The applied index at the last take.
    #[must_use]
    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// How many calls taken since the last take are still running: the
    /// next take hands each up (the server page's 2.9, "In Node", item 4).
    /// Node reads it to know it holds an item.
    #[must_use]
    pub fn fresh_calls(&self) -> u32 {
        self.calls.fresh()
    }

    /// The earliest end of a row this copy leads, or one a moved end left
    /// in its heap (`expiry.rs`), for Node's own check that a step's end
    /// missed no group past its end.
    #[cfg(feature = "tally")]
    #[must_use]
    pub(crate) fn next_end(&self) -> Option<u64> {
        self.expiry.next()
    }

    /// Whether Node is owed this group's earliest end as its wake, so a
    /// group that takes no write still seals once a row's end passes
    /// (spec/SURFACE.md 5.13, "A quiet group"; `expiry.rs`). A group whose
    /// rows have no end never owes one.
    #[inline]
    #[must_use]
    pub(crate) fn owes_wake(&self) -> bool {
        self.expiry.owes()
    }

    /// Node takes the wake it is owed: the group's earliest end, if any.
    /// A lapsed session's tied rows need none: each step that leaves them
    /// waiting is one Node notes (`ties.rs`, "The removes").
    pub(crate) fn take_wake(&mut self) -> Option<u64> {
        self.expiry.take_wake()
    }

    /// Whether a lapsed session's tied rows wait to go on this copy, which
    /// leads (`presence-rows.6`; `ties.rs`): its next seal removes them.
    #[inline]
    #[must_use]
    pub(crate) fn ties_wait(&self) -> bool {
        self.ties.waiting()
    }

    /// The group's wake passed: its next seal owes Node its earliest end.
    pub(crate) fn owe_wake(&mut self) {
        self.expiry.owe_wake();
    }

    /// How many records the open batch holds, for Node's own check that a
    /// step's end missed no group.
    #[cfg(feature = "tally")]
    pub(crate) fn unsealed(&self) -> u32 {
        self.open.count
    }

    /// Each row there, applied: its key's bytes (SHAPES 5.1's row-key
    /// list, its count first), its version and its value's bytes. Rows
    /// come in the order their places were given. Cold code: it unpacks
    /// each row into buffers of its own.
    pub fn rows(&self, c: &Chunks, f: &mut RowVisit<'_>) {
        let (mut key, mut value) = (Vec::new(), Vec::new());
        for k in 0..self.share.given() {
            let Some(row) = self.share.row(k) else { break };
            let p = c.place(row);
            if p.here_applied() {
                f(p.key(&self.big, &mut key), p.applied(), p.value(&self.big, &mut value));
            }
        }
    }

    /// Where the row of `key`'s bytes is, or none for a key the index does
    /// not hold. It finds the key as the apply does.
    pub(crate) fn find(&self, c: &Chunks, key: &[u8]) -> Option<Id> {
        let kw = KeyWords::pack(key);
        let is = |id| match id {
            Id::Row(r) => c.place(r).key_is(&self.big, &kw),
            Id::Overlay(o) => self.overlay.key_is(o, key),
        };
        self.index.find(self.index.hash(key), is).ok()
    }

    /// The place of a key's row, counted from 0 in the order places were
    /// given, or none for a key with no place: a picture held across steps
    /// reads it (client/DESIGN.md 2.10, "A picture across steps").
    pub(crate) fn place_of(&self, c: &Chunks, key: &[u8]) -> Option<u32> {
        let Some(Id::Row(r)) = self.find(c, key) else { return None };
        self.share.number(r)
    }

    /// The row at place `k`, applied now: its key, its version and its
    /// value, the value none when the row is not there; none past the
    /// places given. A key or a value inline is unpacked into `key` or
    /// `value`.
    pub(crate) fn place_at<'a>(
        &'a self,
        c: &'a Chunks,
        k: u32,
        key: &'a mut Vec<u8>,
        value: &'a mut Vec<u8>,
    ) -> Option<PlaceRow<'a>> {
        let p = c.place(self.share.row(k)?);
        let here = p.here_applied();
        Some((p.key(&self.big, key), p.applied(), here.then(|| p.value(&self.big, value))))
    }

    /// The first place at `from` or past it, counted from 0 in the order
    /// given, of the rows `one` names: a partition's key, of one step, its
    /// row's place alone, or in groups each of its room's; a row's in a
    /// room, of two, its place alone; of the whole group with `one` empty.
    /// None past the last. [`Group::after`] goes on from it.
    pub(crate) fn from(&self, c: &Chunks, one: &[u8], from: u32) -> Option<u32> {
        match one {
            [] => Some(from).filter(|&k| k < self.share.given()),
            [1, ..] if self.share.has_rooms() => self.share.room_from(c, &self.big, one, from),
            _ => self.place_of(c, one).filter(|&k| k >= from),
        }
    }

    /// The place after `k` in the walk [`Group::from`] began.
    pub(crate) fn after(&self, one: &[u8], k: u32) -> Option<u32> {
        if one.is_empty() {
            return Some(k + 1).filter(|&k| k < self.share.given());
        }
        self.share.room_after(k).filter(|_| one.first() == Some(&1))
    }

    /// How many places the group has given: a walk's end, past which a
    /// place was made since.
    pub(crate) fn places(&self) -> u32 {
        self.share.given()
    }

    /// The applied tables: each slot's sequence, in slot order; each
    /// stream the apply has noted, its mark and its kept answers by rising
    /// number, each with the index of the entry that holds its record;
    /// then writer time. A new group shows each slot's sequence and the
    /// time, all 0.
    pub fn table(&self, f: &mut dyn FnMut(TableItem)) {
        self.facts(Side::Applied, f);
    }

    /// The facts of one side but its rows, as [`Group::table`] orders them.
    fn facts(&self, side: Side, f: &mut dyn FnMut(TableItem)) {
        let (seqs, time) = match side {
            Side::Applied => (self.seq.applied_all(), self.time.applied),
            Side::End => (self.seq.end_all(), self.time.end),
        };
        for (slot, &seq) in (0u32..).zip(seqs) {
            f(EndItem::Seq { slot, seq });
        }
        for (i, s) in (0u32..).zip(self.streams.all()) {
            let layer = if side == Side::End { &s.end } else { &s.applied };
            if !layer.noted {
                continue;
            }
            let (slot, stream) = (u32::from(s.slot), s.stream);
            f(EndItem::Mark { slot, stream, mark: layer.mark });
            for k in self.streams.each(i, side) {
                let (number, code, version, current) = (k.number, k.code, k.version(), k.current());
                let index = self.tail.index_of(k.at);
                f(EndItem::Kept { slot, stream, number, code, version, current, index });
            }
        }
        f(EndItem::Time(time));
    }

    /// The fence table (DESIGN 2.5, "Fences"): each lock its slot, its
    /// name, and its fence applied and at the log end, in the order the
    /// locks were first raised. A follower's log end is stale until a gain
    /// builds it again from the applied layer.
    pub fn fences(&self, f: &mut dyn FnMut(u16, &str, Version, Version)) {
        self.fences.each(f);
    }

    /// The log end the judge reads: each place's key with its log-end
    /// version and presence, in the order places were given; each key in
    /// the overlay, in the order judged; each slot's sequence; each stream
    /// the judge has noted, its mark and its kept answers, a kept answer
    /// whose record's batch has no place in the log yet with index 0; then
    /// writer time. Cold code: it unpacks each place's key into a buffer of
    /// its own.
    pub fn log_end(&self, c: &Chunks, f: &mut dyn FnMut(EndItem<'_>)) {
        let mut key = Vec::new();
        for k in 0..self.share.given() {
            let Some(row) = self.share.row(k) else { break };
            let p = c.place(row);
            let (version, here) = (p.end(), p.here_at_end());
            f(EndItem::Row { key: p.key(&self.big, &mut key), version, here, overlay: false });
        }
        self.overlay.each(|key, version, here| f(EndItem::Row { key, version, here, overlay: true }));
        self.facts(Side::End, &mut |i| f(i));
    }

    /// A deriver's marks (call 6; the deriver's design, 2.9): each deriver
    /// reader's stream whose name part, bits 12 to 62, is `h`, as its slot,
    /// its stream and its applied mark, in the order the streams were made.
    /// A mark still in the tail is never given (`srchi-marks.14`), and a
    /// stream is given only once a record of it has applied, so the marks
    /// are the applied log's on any copy.
    pub fn marks(&self, h: u64, f: &mut dyn FnMut(u16, u64, u64)) {
        self.streams.marks_of(h, f);
    }

    /// The open batch: its records as SHAPES 5.2 writes them, one after
    /// another, and how many there are. The seal hands the batch on; until
    /// then a check reads the judge's records here.
    #[must_use]
    pub fn open(&self) -> (&[u8], u32) {
        let at = if self.open.count == 0 { self.open.bytes.len() } else { ix(wire::batch::HEAD) };
        (&self.open.bytes[at..], self.open.count)
    }

    /// Each answer waiting: each answer of a record not yet committed, in
    /// the order judged, then each repeat or rest held until what it names
    /// commits (`tail.rs`). The commit hands them on.
    pub fn waiting(&self, f: &mut dyn FnMut(Answer)) {
        self.tail.waiting(f);
    }

    /// The key index, for a check of its tables: how many keys each holds
    /// and in how many slots.
    #[must_use]
    pub fn key_index(&self) -> &Index {
        &self.index
    }

    /// A row by its key's bytes (SHAPES 5.1's row-key list, its count
    /// first), as of the last take (`row-store.3`): its version and its
    /// value's bytes, or none if it was not there then. A row inline is
    /// unpacked into `out`, emptied first; a long row's bytes and a saved
    /// copy's are read where they sit. A key the judge took with no place
    /// yet was not there.
    #[must_use]
    pub fn read<'a>(&'a self, c: &'a Chunks, key: &[u8], out: &'a mut Vec<u8>) -> Option<(Version, &'a [u8])> {
        self.read_row(c, key, out).map(|(_, version, bytes)| (version, bytes))
    }

    /// [`Group::read`], with the row's number too (SHAPES 10.1 call 6,
    /// form 1).
    #[must_use]
    pub fn read_row<'a>(&'a self, c: &'a Chunks, key: &[u8], out: &'a mut Vec<u8>) -> Option<(u32, Version, &'a [u8])> {
        let Some(Id::Row(r)) = self.find(c, key) else { return None };
        let p = c.place(r);
        match self.window.then_by_key(p) {
            Then::Now => p.here_applied().then(|| (r, p.applied(), p.value(&self.big, out))),
            Then::Saved(s) => s.here.then(|| (r, s.version, self.window.bytes_of(&s))),
            Then::Not => None,
        }
    }

    /// Each row there as of the last take, with its row number, key,
    /// version and value's bytes, in the order places were given. Cold
    /// code: it unpacks each row into buffers of its own.
    pub fn read_pass(&self, c: &Chunks, f: &mut NumberedVisit<'_>) {
        self.read_pass_from(c, &[], 0, &mut |row, key, version, value| {
            f(row, key, version, value);
            true
        });
    }

    /// [`Group::read_pass`] over the partition of `one`, a key of one step,
    /// or every row with `one` empty, from the place `from` in the order
    /// places were given, until `f` says no more by giving false: the place
    /// of the row it refused, or none once each was passed (SHAPES 10.1
    /// call 6, form 3). Places are counted from 0.
    pub fn read_pass_from(&self, c: &Chunks, one: &[u8], from: u32, f: &mut PassVisit<'_>) -> Option<u32> {
        let (mut key, mut value) = (Vec::new(), Vec::new());
        let mut at = self.from(c, one, from);
        while let Some(k) = at {
            let Some(row) = self.share.row(k) else { break };
            let p = c.place(row);
            let more = match self.window.then(p) {
                Then::Now if p.here_applied() => {
                    f(row, p.key(&self.big, &mut key), p.applied(), p.value(&self.big, &mut value))
                }
                Then::Saved(s) if s.here => f(row, p.key(&self.big, &mut key), s.version, self.window.bytes_of(&s)),
                Then::Now | Then::Saved(_) | Then::Not => true,
            };
            if !more {
                return Some(k);
            }
            at = self.after(one, k);
        }
        None
    }

    /// How many rows were there as of the last take (SHAPES 10.1 call 6,
    /// form 4): the window keeps the count, so it costs no pass.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.window.count()
    }

    /// A row's key by its row number, as of the last take: the key of a
    /// place the region had given then, there or not, and none for a place
    /// made since or never given. A key inline is unpacked into `out`,
    /// emptied first.
    #[must_use]
    pub fn key_at<'a>(&'a self, c: &'a Chunks, row: u32, out: &'a mut Vec<u8>) -> Option<&'a [u8]> {
        if !self.share.holds(row) {
            return None;
        }
        let p = c.place(row);
        match self.window.then(p) {
            Then::Not => None,
            Then::Now | Then::Saved(_) => Some(p.key(&self.big, out)),
        }
    }

    /// The ends of the row whose key's bytes are `key` (`writer-time.4`),
    /// applied and at the log end, each 0 for none, as [`Group::endings`]
    /// gives them with their lengths.
    #[must_use]
    pub fn ends(&self, c: &Chunks, key: &[u8]) -> Option<(u64, u64)> {
        self.endings(c, key).map(|(a, e)| (a.end, e.end))
    }

    /// The ends and their lengths of the row whose key's bytes are `key`
    /// (`writer-time.4`; spec/SURFACE.md 5.13 pick 4), applied and at the
    /// log end: a place's from the group's tables of ends, a key in the
    /// overlay's log end alone (it has no applied end). None for a key the
    /// index does not hold.
    #[must_use]
    pub fn endings(&self, c: &Chunks, key: &[u8]) -> Option<(Ending, Ending)> {
        match self.find(c, key)? {
            Id::Row(r) => Some(self.expiry.of(c, r)),
            Id::Overlay(o) => Some((Ending::NONE, self.expiry.ending(o))),
        }
    }

    /// The entries of the tables of the log end's own ends and ties, by
    /// place (`side.rs`): the rows whose log end the judge moved past what
    /// they applied, until the apply catches up or a loss or a drop puts
    /// them back. Always empty on a follower.
    #[must_use]
    pub fn moved(&self) -> [u64; 2] {
        [self.expiry.entries().1, self.ties.entries().1]
    }

    /// The ties of the row whose key's bytes are `key` (`presence-rows.4`),
    /// applied and at the log end, each a session, 0 for none, as
    /// [`Group::ends`] gives its ends.
    #[must_use]
    pub fn ties(&self, c: &Chunks, key: &[u8]) -> Option<(u64, u64)> {
        match self.find(c, key)? {
            Id::Row(r) => Some(self.ties.of(c, r)),
            Id::Overlay(o) => Some((0, self.ties.ending(o))),
        }
    }

    /// The ties' tables as they stand (`ties.rs`): the places tied in
    /// either layer, the entries by overlay id, the rows the index by
    /// session holds, and the sessions the leader's queue holds.
    #[must_use]
    pub fn tied(&self) -> [u64; 4] {
        self.ties.held()
    }

    /// The table of ends as it stands (`expiry.rs`): W, the largest writer
    /// time of the leader's seals in its term (none before the first); the
    /// pairs its heap holds, live or not; the places with an end in either
    /// layer and the overlay keys with one; and the live ends the heap
    /// counts.
    #[must_use]
    pub fn expiry(&self) -> (Option<u64>, u64, u64, u64) {
        let (pairs, entries, live) = self.expiry.held();
        (self.expiry.hook.now, pairs, entries, live)
    }

    /// The notices made since the last take, in the order made, when the
    /// tally is built, for a check that two ways of applying make the same:
    /// the take hands them on.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn window(&self) -> &[crate::Notice] {
        &self.window.notices
    }

    /// The room each of the group's buffers holds, when the tally is built,
    /// for CP1's check: no buffer gives its block back, so a heap call
    /// shows as more room (`tally.rs`).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> crate::tally::Room {
        crate::tally::Room {
            open: crate::tally::cap(&self.open.bytes),
            index: self.index.room(),
            big: self.big.room(),
            overlay: self.overlay.room(),
            streams: self.streams.room(),
            tail: self.tail.room(),
            apply: self.room.room(),
            warm: self.warm.room(),
            whole: self.whole.room(),
            made: self.whole.made_rooms(),
            share: self.share.room(),
            window: self.window.room(),
            calls: self.calls.room(),
            walk: self.walk.room(),
            fences: self.fences.room(),
        }
    }

    /// What the group counted, for the simulator's runs.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn tally(&self) -> Tally {
        // The two tables count their own finds, where they are made, the
        // key index its hashes and the apply's room its reads, inside
        // them, the stream table the streams it hands out and the slots'
        // table the sequences read or written, the open batch what it
        // writes, as it writes, the walk of the log end what it indexes
        // and folds, and the running calls' list what it walks and moves.
        let w = self.open.wrote;
        Tally {
            index_finds: self.index.finds(),
            index_slots: self.index.slots_read(),
            stream_finds: self.streams.finds,
            stream_slots: self.streams.slots_read,
            records: w.records,
            batch_bytes: w.bytes,
            change_bytes: w.changes,
            hashes: self.index.hashes(),
            apply_reads: self.room.reads,
            streams_reached: self.streams.handed(),
            slots_reached: self.seq.reached(),
            walk_indexed: self.walk.indexed,
            walk_dropped: self.walk.dropped,
            walk_folded: self.walk.folded,
            walk_runs: self.walk.runs,
            touched: self.tally.touched.plus(self.tail.touched).plus(self.window.touched),
            call_list: self.calls.counted(),
            let_go: self.window.let_go,
            ..self.tally
        }
    }
}
