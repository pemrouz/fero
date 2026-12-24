//! The apply (DESIGN 2.2, 2.6; the leader-path page's E7 and E11): each
//! committed entry applied once, in index order, its records in offset
//! order (`fold-all.1`).
//!
//! **From bytes**. The apply reads the entry's own bytes with
//! `wire::batch::read`: the length, then the checksum, then the head and
//! every record strictly. It is the one check this copy makes of the
//! entry's bytes (`batch-checksum.1`), so the simulator's adapter makes
//! none. Then it checks the head against the entry and this group: the
//! resource, the group, the entry's term and the next record's offset. A
//! batch that fails a check is a kernel fault, named: Raft committed an
//! entry this group did not write, or the log lost an entry, and no
//! answer the kernel could give would be right.
//!
//! **Keys hashed first.** A follower hashes every change's key in the
//! batch first, then applies the records in order, each found in the key
//! index by its hash. The key is the row key's list of steps as the
//! record holds it, its count first (SHAPES 5.1 field 2), which is also
//! what a place holds as its key.
//!
//! **A new key** (`row-store.1`). A whole-row set looks its key up in the
//! key index before it makes a new place, so a key has one place. A key
//! with no place that a field write, a field remove or a remove names
//! changes nothing. A key the judge took with no place is in the overlay,
//! and the key index names its overlay id: its first whole-row set applied
//! makes its place, the index entry then names the place with no new hash,
//! and the key leaves the overlay (DESIGN 2.6). The judge takes no insert
//! (DESIGN 2.5), so an insert in an entry is a fault.
//!
//! **The tables.** Each record, a change or an outcome, moves its slot's
//! applied sequence and notes its number in its writer's stream, with the
//! answer a repeat of it gets (`stream-numbers.5`); the batch's writer
//! time moves the applied time. Only the applied layer moves: the judge's
//! layer at the log end is its own, which a gain builds again from the
//! applied one and the tail (`lead.rs`).
//!
//! **The log end** (DESIGN 2.6). The apply writes a place's log-end facts
//! only when they are not past the record: a follower, whose log end is
//! never past what it applies, writes both versions, the applied and the
//! log end's, and both presences, while a leader keeps the log end it
//! judged past the record. A leader's log end is never behind a record it applies:
//! a gain folds the whole log past the applied state, and a change's
//! version names that one record, so where the log end stands at the
//! record the write meets the facts already there. A key that leaves the
//! overlay takes the overlay's facts.
//!
//! **From the tail rows**. When the entry is the oldest batch this copy
//! sealed and appended, in the term it leads in (`row-store.9`), the apply
//! reads the judge's tail rows in place of the entry's bytes
//! (`row-store.2`): each row's place or overlay id, its kind, its version
//! and the spans of its field path and value in the entry. It hashes no
//! key and reads no record; the field path is read over its span once,
//! for the fold (CP4). Its rows, versions, notices and tables are those
//! the apply from bytes makes. The apply from bytes keeps its pass that
//! hashes a batch's keys first and warms nothing more: on a leader every
//! batch it judged applies from its tail rows, so that pass runs only on
//! followers and on entries of other terms, where nothing is judged.
//!
//! **Runs** (spec/SURFACE.md 5.14). A merge writes a run: two or more
//! records in a row in one entry, each a field set one text step deep, on
//! one row that is there. The apply folds the run's sets into the row in
//! one pass (`wire::edit::set_each`, `fold_run`), which reads the row once
//! and writes it once, then gives each record in turn what its own fold
//! gives beside the row: its slot's sequence, its number in its stream, its
//! version, its bytes flag, its log-end facts and its part of the row's
//! notice, from what its set did. Runs are looked for only in a batch that
//! may hold one: from tail rows, one a merge was judged into
//! (`Tail::may_run`); from bytes, one with two records in a row on one key,
//! seen by a pass over the keys' hashes once the first pass has hashed
//! them. Every other batch walks a loop with no look for a run (its `RUNS`
//! is false). In a loop that looks, a record pays one test, its path's step
//! count, on a row on a place, and from bytes the next record's key hash
//! too; the rest is away from the loop, in cold code. From bytes, a run's
//! later records are read once, as the pass takes their sets, and are not
//! looked up in the key index; from tail rows each later row's path is read
//! once.
//!
//! **Notices.** Each record that moved a row's version folds into its
//! row's one notice in the open window (spec/SURFACE.md 5.15): the change's
//! type, whether every record left the row as it was, whether they took the
//! row out, the row's number and its version (SHAPES 10.6). The take hands
//! them on, with each row's bytes while something listens (`window.rs`);
//! [`Effects::made`] counts the records folded.
//!
//! **Saved copies** (ROWSTORE part 2). Before the apply first edits a found
//! place in the open window, the window saves it as the last take left it,
//! so a read as of that take still finds it; a place made in the open
//! window is marked as not there then (`window.rs`). A record that can
//! change nothing, a field edit or a whole remove on a row not there,
//! saves nothing.

use alloc::vec::Vec;

use rule::rule;
use wire::answer::LAPSED;
use wire::batch::{open, read, Batch, Checked, Head, Records};
use wire::change::{Change, Steps, Type, STEP_TEXT};
use wire::edit::{FieldPath, Step};
use wire::num::ix;
#[cfg(feature = "tally")]
use wire::num::{len32, len64};
use wire::record::{Body, Numbers, Record};
use wire::{Keys, Reader, Refused, Version};

use crate::big::Big;
use crate::chunks::{Chunks, Share};
use crate::effect::{Effects, Notice};
use crate::expiry::Expiry;
use crate::fold::{fold, fold_run, run_set, Buffers, Folded};
use crate::group::Group;
use crate::index::{Hole, Id, Index};
use crate::input::{Entry, GroupOpts};
use crate::lapse::ends;
use crate::overlay::Overlay;
use crate::place::KeyWords;
use crate::seq::Seq;
use crate::streams::{Kept, Side, Streams};
use crate::tail::{Bytes as TailBytes, Kind, Row, Spot};
#[cfg(feature = "tally")]
use crate::tally::{size, Touched};
use crate::ties::Ties;
use crate::window::Window;

/// The buffers the apply reuses, entry after entry.
#[derive(Debug, Default)]
pub(crate) struct Room {
    /// Where a strict read keeps a wide object's keys: a batch's here, and
    /// a hand-in's (`hand.rs`); and where the judge's `equals` guard keeps
    /// the members it compares (spec/SURFACE.md 5.11).
    pub(crate) keys: Keys,
    /// The batch's changes' key hashes, in order.
    hashes: Vec<u32>,
    /// The fold's buffers.
    fold: Buffers,
    /// What each record of a run from bytes, after its first, needs once
    /// the run's pass has written the row (spec/SURFACE.md 5.14).
    runs: Vec<RunRec>,
    /// How many records [`Room::read`] read, counted there, when the tally
    /// is built (CP4).
    #[cfg(feature = "tally")]
    pub(crate) reads: u64,
}

impl Room {
    /// Its room in bytes, when the tally is built (CP1): the room for keys
    /// counts the members an `equals` guard's compare keeps beside a
    /// read's keys (spec/SURFACE.md 5.11).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        self.keys.room() + crate::tally::cap(&self.hashes) + self.fold.room() + crate::tally::cap(&self.runs)
    }

    /// Reads an entry's bytes as a batch, strictly: the length, the
    /// checksum, the head and every record (`wire::batch::read`). The
    /// kernel reads a batch's records only here, so with the tally it
    /// counts each record read, whoever reads: the apply from bytes reads
    /// each entry's, a gain's fold each entry of the tail (`lead.rs`), and
    /// the apply from tail rows none (CP4).
    pub(crate) fn read<'e>(&mut self, data: &'e [u8]) -> Result<Batch<'e>, Refused> {
        let batch = read(data, &mut self.keys)?;
        #[cfg(feature = "tally")]
        {
            self.reads += u64::from(batch.count());
        }
        Ok(batch)
    }

    /// One batch this process read strictly before, opened by that read's
    /// mark (`wire::batch::open`): no checksum is run and no record is
    /// read, so the tally counts none.
    pub(crate) fn open<'e>(data: &'e [u8], mark: Checked) -> Result<Batch<'e>, Refused> {
        open(data, mark)
    }
}

impl Group {
    /// E7, E11: applies the next committed entry: from the judge's tail
    /// rows when it is the entry this copy appended in the term it leads in
    /// (`row-store.2`, `.9`), else from its own bytes. The match reads only
    /// the tail's oldest batch row. Then the batch rows of entries at or
    /// below it go, with their tail rows. An empty entry, a new leader's
    /// own, applies nothing, but the rows at or below it go there too, so
    /// a row an old leader kept for that index is never the oldest at the
    /// next entry. With every rule on the tail holds no such row, since a
    /// loss and a gain each clear it; with `row-store.9` off the loss keeps
    /// them, and this is where they go (the owner's answer on T4, DESIGN
    /// 7.2).
    ///
    /// # Panics
    /// When the entry is not the one after the last applied, and at each
    /// fault the two ways of reading name.
    pub(crate) fn apply(&mut self, c: &mut Chunks, e: Entry<'_>, mark: Option<Checked>, fx: &mut Effects) {
        assert!(
            e.index == self.applied + 1,
            "fold-all.1: entry {} comes to apply after entry {}; each is applied once, in order",
            e.index,
            self.applied
        );
        self.applied = e.index;
        // A new leader's own empty entry, as the simulator's Raft appends
        // it, holds no records. The tail rows at or below it go all the
        // same, as at any entry.
        if e.data.is_empty() {
            self.tail.applied(e.index, &mut self.overlay);
            return;
        }
        let term = self.term;
        // An entry this copy appended in the term it leads in applies from
        // the tail rows its judge kept. Off, always from bytes.
        let mine = self.tail.front().is_some_and(|b| {
            rule!(
                "row-store.2",
                b.index == e.index
                    // Only the entry judged in the term this copy leads
                    // in. Off, the tail rows are matched by index alone.
                    && rule!("row-store.9", term == Some(e.term) && b.term == e.term && b.mine, off = true),
                off = false
            )
        });
        if mine {
            // Runs are looked for only in a batch a merge was judged into
            // (spec/SURFACE.md 5.14), so every other batch walks a loop with
            // no look for one; whether or not something listens, since a
            // take's notices are one a row (5.15).
            if self.tail.front().is_some_and(|b| b.runs) && !self.alone() {
                self.apply_rows::<true>(c, e, fx);
            } else {
                self.apply_rows::<false>(c, e, fx);
            }
        } else {
            self.apply_bytes(c, e, mark, fx);
        }
        #[cfg(feature = "tally")]
        {
            if mine {
                self.tally.from_parts += 1;
            } else if term.is_some() {
                self.tally.earlier_from_bytes += 1;
            }
        }
        // A follower's log end is its applied state.
        self.next_end = self.next_end.max(self.next);
        self.tail.applied(e.index, &mut self.overlay);
        // The raises of the tail rows applied leave; applied from those
        // rows, each raises the applied layer as its record would
        // (`fence-tokens.2`).
        self.fences.applied_to(self.tail.popped(), mine);
    }

    /// Applies an entry from its own bytes: read strictly, or, with the
    /// mark of a strict read this process made of them before, opened by
    /// it (`batch-checksum.1`: each receiver runs the checksum once).
    ///
    /// # Panics
    /// When its bytes do not read as a batch, when the batch's head does
    /// not match the entry and this group, when a record's version has no
    /// number, on an insert, which no judge takes yet, or on a bare mark to
    /// a slot past the group's count or `wire`'s 4,096, which no judge of
    /// this group takes. Each is a kernel fault, and the panic names it.
    ///
    /// Never inline: inside [`Group::apply`] its walk made the leader's
    /// apply from tail rows count about 9 instructions a record more, by
    /// callgrind on the fat LTO build, and one call an entry costs nothing
    /// a record.
    #[inline(never)]
    fn apply_bytes(&mut self, c: &mut Chunks, e: Entry<'_>, mark: Option<Checked>, fx: &mut Effects) {
        let Group { opts, next, index, room, time, .. } = self;
        let batch = match mark {
            None => match room.read(e.data) {
                Ok(b) => b,
                Err(why) => panic!("batch-checksum.1: entry {} does not read as a batch: {why:?}", e.index),
            },
            Some(mark) => match Room::open(e.data, mark) {
                Ok(b) => b,
                Err(why) => panic!("batch-checksum.1: entry {} does not open by its read's mark: {why:?}", e.index),
            },
        };
        fx.checked = Some(batch.checked());
        let head = batch.head();
        check_head(opts, e, &head, *next, "to apply");
        time.apply(head.time);
        touch!(self.tally, time, 8);
        // Two records in a row on one key, which a run needs
        // (spec/SURFACE.md 5.14), are seen by their hashes, in a pass of its
        // own once the keys are hashed, so the loop that hashes them is as
        // it was before runs and the pass compares two numbers a record;
        // runs are looked for only in such a batch, so every other batch
        // walks a loop with no look for one.
        room.hashes.clear();
        for rec in batch.records() {
            if let Some((row, ..)) = parts(&rec.body) {
                room.hashes.push(index.hash(row.bytes()));
            }
        }
        let hashes = &room.hashes;
        let twice = hashes.iter().zip(hashes.iter().skip(1)).fold(false, |t, (a, b)| t | (a == b));
        if twice && !self.alone() {
            self.walk_bytes::<true>(c, e, &batch, fx);
        } else {
            self.walk_bytes::<false>(c, e, &batch, fx);
        }
    }

    /// The apply from bytes' walk of `batch`'s records, its keys hashed in
    /// `room.hashes`. With `RUNS`, a run of field sets is looked for and
    /// folded in one pass (spec/SURFACE.md 5.14).
    fn walk_bytes<const RUNS: bool>(&mut self, c: &mut Chunks, e: Entry<'_>, batch: &Batch<'_>, fx: &mut Effects) {
        let Group {
            opts,
            next,
            share,
            index,
            big,
            window,
            room,
            overlay,
            seq,
            streams,
            lapses,
            expiry,
            ties,
            fences,
            ..
        } = self;
        let mask = opts.mask();
        let sides = expiry.in_overlay() | ties.in_overlay();
        let mut made = 0u32;
        let mut k = 0u32;
        let mut recs = batch.records();
        while let Some(rec) = recs.next() {
            if let Body::Mark { numbers, slot } = rec.body {
                // A bare mark changes no row: its slot's sequence and its
                // stream are noted, as from tail rows, and it makes no
                // notice (the deriver's design, 2.9).
                assert!(
                    u32::from(slot) < opts.bare_slots(),
                    "srchi-marks.12: entry {}'s bare mark names slot {slot}, past this group's {}",
                    e.index,
                    opts.bare_slots()
                );
                seq.apply(slot, rec.seq);
                let sid = streams.find(slot, numbers.stream);
                touch!(self.tally, seqs, 8);
                touch!(self.tally, streams, 8 + size::<Kept>());
                let v = version(e.index, rec.seq);
                note(streams, sid, numbers.floor, kept(&rec.body, numbers.number, v, Version::ZERO, e.index));
                continue;
            }
            let Some((row, numbers, change)) = parts(&rec.body) else { continue };
            let h = room.hashes[ix(k)];
            k += 1;
            let v = version(e.index, rec.seq);
            // The slot from the partition's step alone, as the judge took
            // it. Off, from the whole row key.
            let slot =
                rule!("record-key.1", row.slot(mask).unwrap_or_default(), off = wire::slot::slot_of(row.bytes(), mask));
            seq.apply(slot, rec.seq);
            let key = row.bytes();
            // The key index is looked at before a new place is made, so a
            // key has one place. Off, a whole-row set skips it and makes a
            // place of its own.
            let looked =
                rule!("row-store.1", true, off = !change.is_some_and(|c| c.path().left() == 0 && c.value().is_some()));
            if looked {
                touch!(self.tally, index, 0);
            }
            let found = looked.then(|| {
                let kw = KeyWords::pack(key);
                index.find(h, |id| match id {
                    Id::Row(r) => c.place(r).key_is(big, &kw),
                    Id::Overlay(o) => overlay.key_is(o, key),
                })
            });
            // The record's number in its writer's stream, with the answer a
            // repeat of it gets: the change's own version, or for an
            // outcome the row's applied version just before it.
            let before = match found {
                Some(Ok(Id::Row(r))) => c.place(r).applied(),
                _ => Version::ZERO,
            };
            let sid = streams.find(slot, numbers.stream);
            touch!(self.tally, seqs, 8);
            touch!(self.tally, streams, 8 + size::<Kept>());
            // A session's end raises no mark and keeps no answer: the
            // session is ended here (DESIGN 6).
            if let Some(session) = ends(&rec.body) {
                lapses.ended_applied(session);
                continue;
            }
            note(streams, sid, numbers.floor, kept(&rec.body, numbers.number, v, before, e.index));
            let Some(change) = change else {
                // A remove of nothing under a lock raises its fence.
                if !rec.more.is_empty() {
                    fences.applied_from(slot, &rec);
                }
                continue;
            };
            assert!(
                change.ty() != Type::Insert,
                "kernel: entry {} holds an insert, which this group's judge never takes (DESIGN 2.5)",
                e.index
            );
            let to = match found {
                Some(Ok(Id::Row(r))) => To::Row(r),
                Some(Ok(Id::Overlay(o))) => To::Overlay(o),
                Some(Err(hole)) => To::New(Some(hole)),
                None => To::New(None),
            };
            let mut rows = Rows {
                share,
                index,
                big,
                fold: &mut room.fold,
                overlay,
                window,
                expiry,
                ties,
                sides,
                #[cfg(feature = "tally")]
                touched: &mut self.tally.touched,
            };
            let bytes = change.holds(wire::value::BYTES);
            // In a walk that looks for runs, a run of field sets one text
            // step deep on this row starts here when the next record is one
            // too (spec/SURFACE.md 5.14): a record whose path is not one
            // step is past at the first test; the next is looked for by its
            // key's hash first, then the run is folded in one pass, away from
            // this loop. A record with a lock is no run's: it is applied
            // alone, so its fence rises.
            if let (true, To::Row(r), 1) = (RUNS, to, change.path().left()) {
                if room.hashes.get(ix(k)) == Some(&h) && rec.more.is_empty() {
                    let at = Here { c: &mut *c, e, row: r, slot, seq: &mut *seq, streams: &mut *streams };
                    if let Some((n, taken)) = rows.run_bytes(at, key, change, v, &mut recs, &mut room.runs) {
                        #[cfg(feature = "tally")]
                        {
                            self.tally.apply_runs += 1;
                        }
                        made += n;
                        k += taken - 1;
                        continue;
                    }
                }
            }
            // Only a record with more flags has an end, field 12 (`writer-time.4`), a lock,
            // field 13, which raises the fence (`fence-tokens.2`), or a tie, bit 1 (`presence-rows.4`).
            let more = if rec.more.is_empty() {
                None
            } else {
                Some((fences.applied_from(slot, &rec), if rec.tied() { numbers.stream } else { 0 }))
            };
            made +=
                u32::from(rows.change(c, to, key, change.ty(), change.path(), change.value(), bytes, v, more.as_ref()));
        }
        *next += u64::from(batch.count());
        fx.made = made;
    }

    /// Applies the oldest batch row's entry from its tail rows: each row's
    /// place or overlay id, numbers and spans, with no hash and no parse of
    /// a record (`row-store.2`, CP4). The field path's bytes are read once,
    /// strictly, from the entry; the value's are handed to the fold as
    /// they sit.
    ///
    /// With `RUNS`, a run of field sets is looked for and folded in one
    /// pass (spec/SURFACE.md 5.14).
    ///
    /// # Panics
    /// When a tail row's span is not inside the entry, or its path does not
    /// read: the entry is not the batch this copy sealed (`row-store.2`).
    fn apply_rows<const RUNS: bool>(&mut self, c: &mut Chunks, e: Entry<'_>, fx: &mut Effects) {
        let Group {
            next,
            share,
            index,
            big,
            window,
            room,
            overlay,
            seq,
            streams,
            time,
            tail,
            lapses,
            expiry,
            ties,
            ..
        } = self;
        let Some(b) = tail.front() else { return };
        time.apply(b.time);
        touch!(self.tally, time, 8);
        // What a change on a row reaches, made once for the batch.
        let sides = expiry.in_overlay() | ties.in_overlay();
        let mut rows = Rows {
            share,
            index,
            big,
            fold: &mut room.fold,
            overlay,
            window,
            expiry,
            ties,
            sides,
            #[cfg(feature = "tally")]
            touched: &mut self.tally.touched,
        };
        let mut made = 0u32;
        let mut rows_left = tail.front_rows();
        while let Some(r) = rows_left.next() {
            let v = version(e.index, r.seq);
            seq.apply(r.slot, r.seq);
            // Where the key is now: a key that left the overlay since it was
            // judged has the place its overlay entry names.
            let spot = match r.spot {
                Spot::Overlay(o) => rows.overlay.moved(o).map_or(Spot::Overlay(o), Spot::Row),
                s => s,
            };
            let before = match spot {
                Spot::Row(p) => c.place(p).applied(),
                Spot::Overlay(_) | Spot::None => Version::ZERO,
            };
            touch!(rows, seqs, 8);
            touch!(rows, streams, 8 + size::<Kept>());
            // A session's end raises no mark and keeps no answer (DESIGN
            // 6).
            if matches!(r.kind, Kind::Refusal(LAPSED)) {
                lapses.ended_applied(streams.stream_of(r.sid));
                continue;
            }
            note(streams, r.sid, r.floor, kept_of(r.kind, r.number, v, before, e.index));
            let (ty, bytes, more) = match r.kind {
                Kind::Update(bytes) => (Type::Update, bytes, None),
                // A whole-row set with the row's end, field 12, right after its value
                // (`writer-time.4`), or a tie to its stream (`presence-rows.4`), or both.
                Kind::Ending(f) => (Type::Update, f & Kind::HOLDS != 0, Some(more_of(e, r, f, streams))),
                Kind::Remove => (Type::Remove, false, None),
                // A bare mark changes no row: its slot's sequence and its
                // stream are noted, and it makes no notice.
                Kind::Nothing(_) | Kind::Refusal(_) | Kind::Call | Kind::Mark => continue,
            };
            let path = match Reader::new(span(e, r.path)).steps() {
                Ok(p) => p,
                Err(why) => {
                    panic!("row-store.2: entry {}'s field path at {:?} does not read: {why:?}", e.index, r.path)
                }
            };
            let value = (ty == Type::Update).then(|| span(e, r.value));
            let to = match spot {
                // In a walk that looks for runs, a run of field sets one
                // text step deep on this row may start here
                // (spec/SURFACE.md 5.14): a row whose path is not one step,
                // or that is not on a place, is past at the one test this
                // loop pays; the rest is looked at away from it.
                Spot::Row(p) if RUNS && path.left() == 1 => {
                    let at = Here { c: &mut *c, e, row: p, slot: r.slot, seq: &mut *seq, streams: &mut *streams };
                    if let Some(n) = rows.run_rows(at, r, path, value, &mut rows_left) {
                        #[cfg(feature = "tally")]
                        {
                            self.tally.apply_runs += 1;
                        }
                        made += n;
                        continue;
                    }
                    To::Row(p)
                }
                Spot::Row(p) => To::Row(p),
                Spot::Overlay(o) => To::Overlay(o),
                // A change on a key with no place and no overlay entry: a
                // field write the judge took on a row not there, with
                // `judged-writes.6` off. It changes nothing, as from bytes.
                Spot::None => continue,
            };
            made += u32::from(rows.change(c, to, &[], ty, path, value, bytes, v, more.as_ref()));
        }
        *next += u64::from(b.rows);
        fx.made = made;
    }
}

/// Where a change goes.
#[derive(Clone, Copy, Debug)]
enum To {
    /// The place of this row number.
    Row(u32),
    /// The overlay entry of this id: the key has no place yet.
    Overlay(u32),
    /// No place and no overlay entry: the key index's hole for it, or none
    /// when the index was not looked at.
    New(Option<Hole>),
}

/// A field path's first two bytes when it is one text step: a count of 1,
/// then a text step's tag. The leader looks at no more of the next tail
/// row's path to know it may be a run's.
const TEXT_STEP: [u8; 2] = [1, STEP_TEXT];

/// Where a run of field sets is folded (spec/SURFACE.md 5.14): the chunks,
/// the entry, the place of the run's row and its slot, and what each
/// record of the run notes beside its row, as the apply's loop notes it.
struct Here<'h, 'e> {
    c: &'h mut Chunks,
    e: Entry<'e>,
    row: u32,
    slot: u16,
    seq: &'h mut Seq,
    streams: &'h mut Streams,
}

/// What the fold of a run's record from bytes, after its first, needs
/// once the run's pass has written the row: its sequence, whether its
/// value holds bytes, and, when the tally is built, its value's length.
#[derive(Clone, Copy, Debug)]
struct RunRec {
    seq: u64,
    #[cfg(feature = "tally")]
    len: u32,
    bytes: bool,
}

/// What a change on a row reaches.
struct Rows<'a> {
    share: &'a mut Share,
    index: &'a mut Index,
    big: &'a mut Big,
    fold: &'a mut Buffers,
    overlay: &'a mut Overlay,
    window: &'a mut Window,
    /// The rows' ends (`expiry.rs`) and ties (`ties.rs`).
    expiry: &'a mut Expiry,
    ties: &'a mut Ties,
    /// Whether an overlay key may have an end or a tie: false while neither side table holds
    /// one, which no apply adds, so a key leaving the overlay pays one test for both (V5-70).
    sides: bool,
    /// CP9's counts, when the tally is built.
    #[cfg(feature = "tally")]
    touched: &'a mut Touched,
}

impl Rows<'_> {
    /// Applies one change of type `ty`, field path `path` and value
    /// `value`, which holds bytes if `bytes`, at version `v`, to the row
    /// `to` names, whose key is `key` when `to` is new. `more`, for a record with more flags
    /// only, holds its end, field 12, and its tie, each 0 for none: the row's applied end and
    /// tie follow a whole-row record and stay on a field record (`expiry.rs`, `ties.rs`).
    /// Gives whether it moved the row's version, folded into the row's notice in the open
    /// window (spec/SURFACE.md 5.15).
    ///
    /// This and [`Rows::ran`] are one law (spec/SURFACE.md 5.14): for a
    /// field set one text step deep on a row there, `ran` does for a run's
    /// record what this does beside the fold of its row. A step added here
    /// for such a record must be mirrored in `ran`, or must make
    /// [`Rows::can_run`] false wherever it applies, so no run starts there.
    /// The row's end and tie are such steps (`expiry.applied`, `ties.applied` on a field
    /// record of a row with one), so `can_run` is false on a row with an end or a tie.
    #[allow(clippy::too_many_arguments)]
    fn change<'s>(
        &mut self,
        c: &mut Chunks,
        to: To,
        key: &[u8],
        ty: Type,
        path: impl FieldPath<'s>,
        value: Option<&[u8]>,
        bytes: bool,
        v: Version,
        more: Option<&(u64, u64)>,
    ) -> bool {
        let whole = path.step_count() == 0;
        let whole_set = whole && value.is_some();
        // What the row's end needs once the change is made (`writer-time.4`)
        // is read in each arm from what it reads already, and done there, in
        // one cold call on the place the arm holds.
        // `fresh`: the open window saved or made the row in this record, so
        // the row has no notice yet (spec/SURFACE.md 5.15).
        let (row, folded, fresh) = match to {
            To::Row(r) => {
                let p = c.place_mut(r);
                // Only a record that can move the row saves it: a whole set,
                // or any change on a row there.
                let was = p.here_applied();
                let fresh = (whole_set || was) && self.window.save(p, self.big);
                let folded = fold(p, self.big, self.fold, path, value, v);
                // A row that came or went moves the window's count.
                if p.here_applied() != was {
                    self.window.moved(!was);
                }
                // Bytes may sit in the value: a whole-row set's or a whole
                // remove's say alone, a field change adds to what was.
                p.set_bytes_applied(if whole { bytes } else { bytes || p.bytes_applied() });
                // Word 0, word 4 and the change's value (DESIGN 2.3).
                touch!(self, places, 16 + value.map_or(0, len64));
                // A log end the judge moved past this record stays; a
                // follower's is never past it, and meets the applied
                // facts.
                let met = p.end() <= v;
                if met {
                    p.set_end(p.applied(), p.here_applied());
                }
                // When the record has more flags or the row had an end or a tie: one test of
                // word 4 on a plain write, taken with the record's, not after it.
                if more.is_some() | p.side_tables() {
                    let (end, tie) = more.copied().unwrap_or_default();
                    self.expiry.applied(p, r, whole, end, met);
                    self.ties.applied(p, r, whole, tie, met);
                }
                (r, folded, fresh)
            }
            To::Overlay(o) => {
                // The key leaves the overlay for a place of its own, with
                // the overlay's log-end facts: its index entry names the
                // place, with no new hash.
                let Some(value) = value.filter(|_| whole_set) else { return false };
                let r = self.share.give(c);
                let p = c.place_mut(r);
                p.make(self.big, self.overlay.key_of(o), value, v, self.overlay.end(o));
                p.set_bytes_applied(bytes);
                p.set_bytes_pending(self.overlay.bytes(o));
                self.window.made(p);
                // Its end and tie applied, and at the log end, which the overlay key held.
                if more.is_some() | self.sides {
                    let (end, tie) = more.copied().unwrap_or_default();
                    self.expiry.moved_in(p, r, end, o);
                    self.ties.moved_in(p, r, tie, o);
                }
                self.index.swap(self.overlay.hash(o), Id::Overlay(o), Id::Row(r));
                self.overlay.leave(o, r);
                touch!(self, places, 0);
                touch!(self, index, 0);
                touch!(self, overlay, 0);
                (r, Folded::Moved { same: false }, true)
            }
            To::New(hole) => {
                let Some(value) = value.filter(|_| whole_set) else { return false };
                let r = self.share.give(c);
                let p = c.place_mut(r);
                p.make(self.big, key, value, v, (v, true));
                p.set_bytes_applied(bytes);
                self.window.made(p);
                if let Some(&(end, tie)) = more {
                    if end != 0 {
                        self.expiry.made(p, r, end);
                    }
                    if tie != 0 {
                        self.ties.made(p, r, tie);
                    }
                }
                if let Some(hole) = hole {
                    self.index.put(hole, Id::Row(r));
                }
                touch!(self, places, 0);
                touch!(self, index, 0);
                (r, Folded::Moved { same: false }, true)
            }
        };
        #[cfg(feature = "tally")]
        if !c.place(row).is_inline() {
            self.touched.big += 1;
        }
        let Folded::Moved { same } = folded else { return false };
        let p = c.place_mut(row);
        // Only a whole remove takes the row out: a field remove leaves it
        // there.
        let gone = !p.here_applied();
        let flags = ty.code() | if same { Notice::SAME } else { 0 } | if gone { Notice::GONE } else { 0 };
        self.window.notice(p, row, flags, fresh);
        true
    }

    /// Whether a run may be folded in one pass on the place of row number
    /// `row` (spec/SURFACE.md 5.14): it is there as applied, with no end
    /// and no tie (`expiry.rs`, `ties.rs`). This is the
    /// one test of a run's start on its place, beside its records' shape
    /// (`one_set`, `run_rec`, [`TEXT_STEP`]), and both walks ask it: a
    /// step [`Rows::change`] takes for a field set on such a place that
    /// [`Rows::ran`] does not mirror makes it false here, in one place. A
    /// walk looks for runs whether or not something listens: a take's
    /// notices are one a row, so no notice carries a row inside the run
    /// (spec/SURFACE.md 5.15). Off,
    /// each of `fold-all.1` and `row-version.1` folds the run a record at a
    /// time, where that id's own site in the fold breaks the rule as before
    /// the run's pass.
    fn can_run(&self, c: &Chunks, row: u32) -> bool {
        let p = c.place(row);
        // A row with an end or a tie folds a record at a time: `change` moves its log-end end
        // and tie on each field record (`expiry.applied`, `ties.applied`), which `ran` does not.
        rule!("fold-all.1", rule!("row-version.1", true, off = false), off = false)
            && p.here_applied()
            && !p.side_tables()
    }

    /// The run of field sets from tail rows that starts at row `first`,
    /// whose path and value are `path` and `value`, on the place `at`
    /// names (spec/SURFACE.md 5.14): `first`, then each row `rows_left`
    /// gives next while it is a field set one text step deep on the same
    /// row as the judge took it. A run starts only when the next row is of
    /// it, looked at by its spot, its kind and its path's first two bytes. Each later row's path is read once,
    /// strictly, as the pass takes its set. The window saves the place
    /// before the pass, as before the fold of `first` alone; then each row
    /// in turn is noted and folded as the apply's loop does, but that its
    /// row is written already. Leaves `rows_left` past the run.
    /// Gives the notices made, or `None` when no run starts here, and the
    /// caller folds `first` alone. When the row is not an object, each
    /// record of the run is folded alone here.
    #[cold]
    #[inline(never)]
    fn run_rows<'t>(
        &mut self,
        at: Here<'_, '_>,
        first: &Row,
        path: Steps<'_>,
        value: Option<&[u8]>,
        rows_left: &mut (impl Iterator<Item = &'t Row> + Clone),
    ) -> Option<u32> {
        let Here { c, e, row, seq, streams, .. } = at;
        let next = rows_left.clone().next().is_some_and(|n| {
            n.spot == first.spot
                && matches!(n.kind, Kind::Update(_))
                && span(e, n.path).get(..2) == Some(&TEXT_STEP[..])
        });
        if !next || !self.can_run(c, row) {
            return None;
        }
        let set = one_set(path, value?)?;
        // The later rows of the run, taken from a copy of the walk.
        let more = rows_left.clone().map_while(|n| match n.kind {
            Kind::Update(_) if n.spot == first.spot => one_set(path_of(e, n), span(e, n.value)),
            _ => None,
        });
        let p = c.place_mut(row);
        let fresh = self.window.save(p, self.big);
        let taken = fold_run(p, self.big, self.fold, core::iter::once(set).chain(more));
        let (mut made, mut at) = (0u32, if fresh { RunNotice::Fresh } else { RunNotice::Find });
        let (Ok(count) | Err(count)) = taken;
        for i in 0..count {
            let r = if i == 0 {
                first
            } else {
                // A later row of the run, noted as the apply's loop notes a
                // tail row: a change's kept answer is its own version.
                let Some(r) = rows_left.next() else { break };
                let v = version(e.index, r.seq);
                seq.apply(r.slot, r.seq);
                touch!(self, seqs, 8);
                touch!(self, streams, 8 + size::<Kept>());
                note(streams, r.sid, r.floor, kept_of(r.kind, r.number, v, Version::ZERO, e.index));
                r
            };
            let v = version(e.index, r.seq);
            let bytes = r.kind == Kind::Update(true);
            made += u32::from(match taken {
                Ok(_) => {
                    touch!(self, places, 16 + u64::from(r.value.len));
                    self.ran(c, row, i, bytes, v, &mut at)
                }
                // The row is not an object: each record alone. A run's
                // records are field sets, which carry no end.
                Err(_) => {
                    let path = if i == 0 { path } else { path_of(e, r) };
                    self.change(c, To::Row(row), &[], Type::Update, path, Some(span(e, r.value)), bytes, v, None)
                }
            });
        }
        Some(made)
    }

    /// The run of field sets from bytes that starts at the record the
    /// apply is at, `change` on key `key`, of version `v`, on the place
    /// `at` names (spec/SURFACE.md 5.14): that record, then each record
    /// `recs` gives next while it is a field set one text step deep on the
    /// same key. Each later record is read once, as the pass takes its
    /// set, and is noted there as the apply's loop notes a record, its
    /// sequence and what its fold needs kept in `runs`; it needs no look
    /// at the key index, since its key is the first's. The window saves
    /// the place before the pass, as before the fold of the first record
    /// alone; then each record in turn is folded as the apply's loop
    /// does, but that its row is written already. Leaves `recs` past the
    /// run. Gives the notices made and the run's records, or `None` when
    /// no run starts here, and the caller folds the record alone. When the
    /// row is not an object, each record of the run is folded alone here,
    /// read once more.
    #[cold]
    #[inline(never)]
    fn run_bytes<'b>(
        &mut self,
        at: Here<'_, '_>,
        key: &[u8],
        change: Change<'b>,
        v: Version,
        recs: &mut Records<'b>,
        runs: &mut Vec<RunRec>,
    ) -> Option<(u32, u32)> {
        let Here { c, e, row, slot, seq, streams } = at;
        if !self.can_run(c, row) {
            return None;
        }
        let set = one_set(change.path(), change.value()?)?;
        let mut peek = *recs;
        peek.next().and_then(|n| run_rec(&n, key))?;
        runs.clear();
        let mut after = *recs;
        let more = core::iter::from_fn(|| {
            let mut probe = after;
            let n = probe.next()?;
            let (set, numbers, change) = run_rec(&n, key)?;
            after = probe;
            // Noted as the apply's loop notes a record: a change's kept
            // answer is its own version.
            let v = version(e.index, n.seq);
            seq.apply(slot, n.seq);
            let sid = streams.find(slot, numbers.stream);
            note(streams, sid, numbers.floor, kept(&n.body, numbers.number, v, Version::ZERO, e.index));
            runs.push(RunRec {
                seq: n.seq,
                #[cfg(feature = "tally")]
                len: change.value().and_then(len32).unwrap_or(u32::MAX),
                bytes: change.holds(wire::value::BYTES),
            });
            Some(set)
        });
        let p = c.place_mut(row);
        let fresh = self.window.save(p, self.big);
        let taken = fold_run(p, self.big, self.fold, core::iter::once(set).chain(more));
        let (mut made, mut at) = (0u32, if fresh { RunNotice::Fresh } else { RunNotice::Find });
        let (Ok(count) | Err(count)) = taken;
        let mut again = *recs;
        for i in 0..count {
            let (v, r) = match i.checked_sub(1) {
                None => (
                    v,
                    RunRec {
                        seq: 0,
                        #[cfg(feature = "tally")]
                        len: 0,
                        bytes: change.holds(wire::value::BYTES),
                    },
                ),
                Some(j) => {
                    let r = runs[ix(j)];
                    touch!(self, seqs, 8);
                    touch!(self, streams, 8 + size::<Kept>());
                    (version(e.index, r.seq), r)
                }
            };
            made += u32::from(match taken {
                Ok(_) => {
                    #[cfg(feature = "tally")]
                    let len = if i == 0 { change.value().map_or(0, len64) } else { u64::from(r.len) };
                    touch!(self, places, 16 + len);
                    self.ran(c, row, i, r.bytes, v, &mut at)
                }
                // The row is not an object: each record alone, read again.
                Err(_) => {
                    let change = match i {
                        0 => Some(change),
                        _ => again.next().and_then(|n| run_rec(&n, key)).map(|(.., change)| change),
                    };
                    let Some(change) = change else { break };
                    self.change(c, To::Row(row), key, Type::Update, change.path(), change.value(), r.bytes, v, None)
                }
            });
        }
        *recs = after;
        Some((made, count))
    }

    /// Applies set `i` of the run the fold folded last, on the place of row
    /// number `row`, a field set whose value holds bytes if `bytes`, at
    /// version `v`, as [`Rows::change`] applies it alone: the run's pass
    /// wrote the row, so only what that record does beside the row is done
    /// here, from what its set did. Gives whether it moved the version,
    /// folded into the run's notice, which `at` finds. Its caller counts
    /// the place's touch, with the value's length.
    ///
    /// This and `change` are one law: each step here mirrors one of
    /// `change`'s for a field set on a row there, and a step added to
    /// `change` for such a record is mirrored here or stops a run in
    /// [`Rows::can_run`].
    fn ran(&mut self, c: &mut Chunks, row: u32, i: u32, bytes: bool, v: Version, at: &mut RunNotice) -> bool {
        let p = c.place_mut(row);
        let folded = run_set(p, self.fold, i, v);
        p.set_bytes_applied(bytes || p.bytes_applied());
        if p.end() <= v {
            p.set_end(p.applied(), p.here_applied());
        }
        #[cfg(feature = "tally")]
        if !p.is_inline() {
            self.touched.big += 1;
        }
        let Folded::Moved { same } = folded else { return false };
        let flags = Type::Update.code() | if same { Notice::SAME } else { 0 };
        let p = c.place_mut(row);
        *at = RunNotice::At(match *at {
            RunNotice::At(k) => self.window.notice_at(p, k, row, flags),
            RunNotice::Fresh => self.window.notice(p, row, flags, i == 0),
            RunNotice::Find => self.window.notice(p, row, flags, false),
        });
        true
    }
}

/// Where a run's notice is (spec/SURFACE.md 5.15): its first set's goes
/// where the pass's save noted, when the pass saved the row (`Fresh`), or
/// is found (`Find`); once a set made it, at its place (`At`), where each
/// later set folds.
#[derive(Clone, Copy)]
enum RunNotice {
    Fresh,
    Find,
    At(u32),
}

/// A field set one text step deep: its name and its value.
type Set<'a> = (&'a [u8], &'a [u8]);

/// The name and value of a field set at `path`, of value `value`, if the
/// path is one text step: a set a run folds (spec/SURFACE.md 5.14).
fn one_set<'a>(mut path: Steps<'a>, value: &'a [u8]) -> Option<Set<'a>> {
    if path.left() != 1 {
        return None;
    }
    match path.next()? {
        Step::Text(name) => Some((name.as_bytes(), value)),
        Step::Number(_) => None,
    }
}

/// The name and value of record `rec`, with its numbers and its change, if
/// it is a field set one text step deep on the row of key `key`: a later
/// record of a run.
fn run_rec<'a>(rec: &Record<'a>, key: &[u8]) -> Option<(Set<'a>, Numbers, Change<'a>)> {
    // A record with a lock ends the run, to raise its fence alone.
    let (Body::Change { numbers, change, .. }, true) = (rec.body, rec.more.is_empty()) else { return None };
    if change.ty() != Type::Update || change.rows().bytes() != key {
        return None;
    }
    Some((one_set(change.path(), change.value()?)?, numbers, change))
}

/// A tail row's field path, read strictly over its span in entry `e`.
///
/// # Panics
/// When it does not read: the entry is not the batch this copy sealed
/// (`row-store.2`).
fn path_of<'e>(e: Entry<'e>, r: &Row) -> Steps<'e> {
    match Reader::new(span(e, r.path)).steps() {
        Ok(p) => p,
        Err(why) => panic!("row-store.2: entry {}'s field path at {:?} does not read: {why:?}", e.index, r.path),
    }
}

/// Checks a batch's head against entry `e` and this group: the resource
/// and the group, the entry's term, and `base`, the offset of the next
/// record `what` names (one to apply, or one at the log end).
///
/// # Panics
/// When one does not match: Raft holds an entry this group did not write,
/// or the log lost an entry. Each is a kernel fault, and the panic names
/// it.
pub(crate) fn check_head(opts: &GroupOpts, e: Entry<'_>, head: &Head, base: u64, what: &str) {
    assert!(
        head.resource == opts.resource && head.group == opts.group,
        "kernel: entry {} holds a batch of group {} of another resource or group, not this group's {}",
        e.index,
        head.group,
        opts.group
    );
    assert!(
        head.term == e.term,
        "kernel: entry {} is of term {}, and its batch says term {}",
        e.index,
        e.term,
        head.term
    );
    assert!(
        head.base == base,
        "kernel: entry {}'s batch starts at offset {}, and the next record {what} has offset {base}",
        e.index,
        head.base
    );
}

/// Notes a record applied in its writer's stream, with its kept answer.
fn note(streams: &mut Streams, sid: u32, floor: u64, k: Kept) {
    // The mark rises with each record applied. Off, it stays.
    let raise = rule!("stream-numbers.5", true, off = false);
    streams.note(sid, Side::Applied, floor, k, raise);
}

/// A record's version: its slot sequence under epoch 0.
pub(crate) fn version(index: u64, seq: u64) -> Version {
    match Version::new(0, seq) {
        Ok(v) => v,
        Err(why) => panic!("row-version.1: entry {index}'s record of sequence {seq} has no version: {why:?}"),
    }
}

/// The bytes of an entry a tail row's span names.
fn span<'e>(e: Entry<'e>, b: TailBytes) -> &'e [u8] {
    let (at, end) = (ix(b.at), ix(b.at) + ix(b.len));
    match e.data.get(at..end) {
        Some(bytes) => bytes,
        None => panic!("row-store.2: a tail row's span {at}..{end} is not inside entry {}", e.index),
    }
}

/// A [`Kind::Ending`] tail row `r`'s end and tie, flags `f`, 0 for none:
/// the end read after its value, the tie its stream (`ties.rs`).
#[cold]
fn more_of(e: Entry<'_>, r: &Row, f: u8, streams: &Streams) -> (u64, u64) {
    let end = if f & Kind::ENDS != 0 { end_after(e, r.value) } else { 0 };
    (end, if f & Kind::TIES != 0 { streams.stream_of(r.sid) } else { 0 })
}

/// The end, field 12, a tail row's whole-row set carries right after its
/// value at `value` (`Kind::Ending`; `writer-time.4`).
///
/// # Panics
/// When it does not read: the entry is not the batch this copy sealed
/// (`row-store.2`).
#[cold]
fn end_after(e: Entry<'_>, value: TailBytes) -> u64 {
    let at = ix(value.at) + ix(value.len);
    match e.data.get(at..).map(|rest| Reader::new(rest).varint()) {
        Some(Ok(end)) => end,
        _ => panic!("row-store.2: entry {}'s end after the value at {at} does not read", e.index),
    }
}

/// The answer kept for a tail row's record, as [`kept`] gives it for the
/// same record read from bytes.
fn kept_of(kind: Kind, number: u64, v: Version, before: Version, index: u64) -> Kept {
    let (code, version, current, skipped) = kind.told(v, before);
    Kept::new(number, code, skipped, version, current, index)
}

/// A record's row steps, its numbers and its change, or `None` for a
/// record with no row: a bare mark (stage M's), or a kind a reader skips.
pub(crate) fn parts<'a>(body: &Body<'a>) -> Option<(Steps<'a>, Numbers, Option<Change<'a>>)> {
    match *body {
        Body::Change { numbers, change, .. } => Some((change.rows(), numbers, Some(change))),
        Body::Outcome { numbers, row, .. } => Some((row, numbers, None)),
        _ => None,
    }
}

/// The answer kept for the record `body`, read from entry `index`'s bytes,
/// with its version `v` and its key's `before` it.
pub(crate) fn kept(body: &Body<'_>, number: u64, v: Version, before: Version, index: u64) -> Kept {
    kept_of(Kind::of(body), number, v, before, index)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use wire::batch::{begin, seal, Head};
    use wire::change::{put_change, Type};
    use wire::edit::Step;
    use wire::record::{put_change_record, put_mark_record, Numbers, MARK_STREAM};
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader, Version};

    use crate::streams::Side;
    use crate::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice, Span};

    const OPTS: GroupOpts =
        GroupOpts { resource: [7; 16], group: 0, slots: 16, held: (0, 16), key: crate::index::Key::FIXED };

    /// One record on row `"r"`: its type, its field path, and its value's
    /// bytes or none.
    type Rec<'a> = (Type, &'a [Step<'a>], Option<&'a [u8]>);

    /// A batch at `base` of term 1, its records' sequences from `base` on.
    fn batch(base: u64, recs: &[Rec<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        begin(&mut out);
        for (seq, &(ty, path, value)) in (base..).zip(recs) {
            let mut bytes = Vec::new();
            let mut keys = Keys::new();
            put_change(&mut bytes, &[Step::Text("r")], path, None, value);
            let change = Reader::new(&bytes).change(ty, false, &mut keys).unwrap();
            put_change_record(&mut out, seq, &Numbers { stream: 1, number: seq, floor: 0 }, &change);
        }
        let count = u32::try_from(recs.len()).unwrap();
        seal(&mut out, &Head { resource: OPTS.resource, group: 0, term: 1, base, time: 0 }, count).unwrap();
        out
    }

    fn v(seq: u64) -> Version {
        Version::new(0, seq).unwrap()
    }

    /// A batch at `base` of term 1: one change on row `"r"`, then a
    /// deriver's bare mark to output slot `slot`, numbered `number`.
    fn with_bare_mark(base: u64, slot: u16, number: u64) -> Vec<u8> {
        let mut out = batch(base, &[(Type::Update, &[][..], Some(&[5, 2][..]))]);
        // The checksum off, to seal again with the bare mark.
        out.truncate(out.len() - 4);
        let stream = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;
        put_mark_record(&mut out, base + 1, &Numbers { stream, number, floor: 0 }, slot);
        seal(&mut out, &Head { resource: OPTS.resource, group: 0, term: 1, base, time: 0 }, 2).unwrap();
        out
    }

    /// `batch-checksum.1` at the apply (spec/SHELL.md 2.6): an entry that
    /// came with no mark (a restore's row, a batch this copy sealed) is
    /// still read strictly, so a bad checksum there is a fault.
    #[test]
    #[should_panic(expected = "batch-checksum.1: entry 1 does not read as a batch: BadCrc")]
    fn an_unmarked_batch_with_a_bad_checksum_is_a_fault_at_its_apply() {
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let mut data = batch(1, &[(Type::Update, &[][..], Some(&[5, 2][..]))]);
        *data.last_mut().unwrap() ^= 1;
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
    }

    /// A batch opened by the mark of a strict read made before applies as
    /// the read would, and the apply reads no record again (the tally's
    /// count of records read); it hands the mark on for `flow`.
    #[test]
    fn a_batch_opened_by_its_mark_applies_without_a_second_read() {
        let data = batch(1, &[(Type::Update, &[][..], Some(&[5, 2][..])), (Type::Update, &[][..], Some(&[5, 4][..]))]);
        let mark = wire::batch::read(&data, &mut Keys::new()).unwrap().checked();
        let (mut by_read, mut by_mark) = (Group::new(&OPTS), Group::new(&OPTS));
        let (mut c1, mut c2, mut fx) = (Chunks::new(), Chunks::new(), Effects::new());
        by_read.step(&mut c1, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        assert_eq!(fx.checked, Some(mark), "a strict read's mark, for flow");
        by_mark.step(&mut c2, Input::Opened(Entry { index: 1, term: 1, data: &data }, mark), &mut fx);
        assert_eq!(fx.checked, Some(mark), "the mark it opened by, for flow");
        assert_eq!(by_read.applied(), by_mark.applied());
        assert_eq!(by_read.window.notices.len(), by_mark.window.notices.len());
        #[cfg(feature = "tally")]
        assert_eq!((by_read.tally().apply_reads, by_mark.tally().apply_reads), (2, 0));
    }

    /// `Input::Opened` with a mark that is not the bytes' (another batch's
    /// read) is a fault: the open compares the mark's length and checksum
    /// with the bytes'.
    #[test]
    #[should_panic(expected = "batch-checksum.1: entry 1 does not open by its read's mark")]
    fn a_batch_opened_by_another_batch_s_mark_is_a_fault() {
        let data = batch(1, &[(Type::Update, &[][..], Some(&[5, 2][..]))]);
        let other = batch(1, &[(Type::Update, &[][..], Some(&[5, 3][..]))]);
        let mark = wire::batch::read(&other, &mut Keys::new()).unwrap().checked();
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        g.step(&mut c, Input::Opened(Entry { index: 1, term: 1, data: &data }, mark), &mut fx);
    }

    /// A follower applies a bare mark from its entry's bytes as the leader
    /// does from its tail rows: its slot's sequence and its stream's
    /// applied mark, with a kept answer done and no version, and no notice
    /// (the deriver's design, 2.9).
    #[test]
    fn a_bare_mark_from_bytes_raises_its_slot_and_mark_and_makes_no_notice() {
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let data = with_bare_mark(1, 3, 5 * 256 + 255);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        assert_eq!((fx.made, g.window.notices.len()), (1, 1), "the change's notice alone");
        assert_eq!(g.seq.applied_all()[3], 2, "the bare mark's slot");
        let stream = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;
        let sid = g.streams.find(3, stream);
        let s = g.streams.get(sid);
        assert_eq!((s.applied.noted, s.applied.mark), (true, 5 * 256 + 255));
        let k = g.streams.kept(sid, Side::Applied, 5 * 256 + 255).expect("its answer kept");
        assert_eq!((k.code, k.version(), k.current(), k.skipped, k.at), (0, None, None, false, 1));
        assert_eq!(g.next, 3, "both records counted");
    }

    /// A committed entry whose bare mark names a slot past the group's count
    /// is no batch this group's judge could write: a kernel fault, named.
    #[test]
    #[should_panic(expected = "srchi-marks.12: entry 1's bare mark names slot 16, past this group's 16")]
    fn a_bare_mark_to_a_slot_past_the_count_is_a_named_fault() {
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let data = with_bare_mark(1, 16, 255);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
    }

    /// A notice as a test reads it: its flags, row, version and bytes.
    type Told = (u8, u32, Version, Option<Span>);

    /// Applies each of `recs` as an entry of its own, the first of
    /// sequence `base` and index `index`, with a take after each: the
    /// records that moved a version, and each take's notices, its flags,
    /// row, version and bytes, in order. A take after each record shows
    /// what that record does to its row's notice alone (spec/SURFACE.md
    /// 5.15).
    fn each_alone(
        g: &mut Group,
        c: &mut Chunks,
        fx: &mut Effects,
        base: u64,
        index: u64,
        recs: &[Rec<'_>],
    ) -> (u32, Vec<Told>) {
        let (mut made, mut got) = (0, Vec::new());
        for ((seq, index), rec) in (base..).zip(index..).zip(recs) {
            let data = batch(seq, &[*rec]);
            g.step(c, Input::Apply(Entry { index, term: 1, data: &data }), fx);
            made += fx.made;
            g.step(c, Input::Take, fx);
            got.extend(fx.notices.iter().map(|n| (n.flags, n.row, n.version, n.bytes)));
        }
        (made, got)
    }

    /// Each record that moves a version, alone in its take, makes its
    /// row's notice: its flags, row and version. In one entry the same
    /// records fold into the row's one notice, and a row made and removed
    /// in one take gets none (spec/SURFACE.md 5.15).
    #[test]
    fn each_record_that_moves_a_version_makes_its_rows_notice() {
        let a = [Step::Text("a")];
        let b = [Step::Text("b")];
        let one: &[u8] = &[8, 1, 1, b'a', 5, 2];
        let two: &[u8] = &[5, 4];
        let recs = [
            // Before the row is there: nothing.
            (Type::Update, &a[..], Some(two)),
            (Type::Remove, &[][..], None),
            // The row made, written, written the same, a field removed,
            // a missing field removed, then the row removed.
            (Type::Update, &[][..], Some(one)),
            (Type::Update, &a[..], Some(two)),
            (Type::Update, &a[..], Some(two)),
            (Type::Remove, &a[..], None),
            (Type::Remove, &b[..], None),
            (Type::Remove, &[][..], None),
        ];
        let (u, r, same, gone) = (Type::Update.code(), Type::Remove.code(), Notice::SAME, Notice::GONE);
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let (made, got) = each_alone(&mut g, &mut c, &mut fx, 1, 1, &recs);
        let want = [
            (u, 0, v(3), None),
            (u, 0, v(4), None),
            (u | same, 0, v(5), None),
            (r, 0, v(6), None),
            (r | same, 0, v(7), None),
            (r | gone, 0, v(8), None),
        ];
        assert_eq!((made, &got[..]), (6, &want[..]));
        // In one entry: one notice in the window, let go at the take, since
        // the row was not there as the last take left it and is not now.
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        assert_eq!((fx.made, g.window.notices.len()), (6, 1));
        g.step(&mut c, Input::Take, &mut fx);
        assert!(fx.notices.is_empty(), "made and removed: no notice");
        // A second entry, and a whole set brings the row back in its old
        // place.
        let data = batch(9, &[(Type::Update, &[][..], Some(two))]);
        g.step(&mut c, Input::Apply(Entry { index: 2, term: 1, data: &data }), &mut fx);
        assert_eq!((fx.made, g.window.notices.len()), (1, 1));
        assert_eq!(g.window.notices[0], Notice { flags: u, row: 0, version: v(9), bytes: None });
    }

    /// A field remove shares a whole remove's change type, but only a whole
    /// remove takes the row out, so only its notice says the row is gone.
    /// Alone in its take each record shows it; in one entry the row's one
    /// notice says what the last record left (spec/SURFACE.md
    /// 5.15).
    #[test]
    fn a_notice_says_the_row_is_gone_only_after_a_whole_remove() {
        let a = [Step::Text("a")];
        let z = [Step::Text("z")];
        let row: &[u8] = &[8, 2, 1, b'a', 5, 2, 1, b'b', 5, 4];
        let recs = [
            (Type::Update, &[][..], Some(row)),
            (Type::Remove, &a[..], None),
            (Type::Remove, &z[..], None),
            (Type::Remove, &[][..], None),
            (Type::Remove, &[][..], None),
            (Type::Update, &[][..], Some(row)),
        ];
        let (u, r) = (Type::Update.code(), Type::Remove.code());
        let read = |n: Notice| (n.flags & Notice::TYPE, n.same(), n.removed());
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let (made, got) = each_alone(&mut g, &mut c, &mut fx, 1, 1, &recs);
        let got: Vec<_> =
            got.into_iter().map(|n| read(Notice { flags: n.0, row: n.1, version: n.2, bytes: n.3 })).collect();
        let want = [(u, false, false), (r, false, false), (r, true, false), (r, false, true), (u, false, false)];
        assert_eq!((made, &got[..]), (5, &want[..]), "a field remove reads as a removed row");
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        g.step(&mut c, Input::Take, &mut fx);
        let got: Vec<_> = fx.notices.iter().map(|n| read(*n)).collect();
        assert_eq!(got, [(u, false, false)], "made, removed and made again: one notice, the row there");
    }

    /// A whole-row set leaves the row as it was when the row is there and
    /// its whole value is the value set, by `Object.is` (SHAPES 10.6), as
    /// `data` 5's lane reads it: a null over a null, the same number. An
    /// equal object is a change, and a set that makes the row is never the
    /// same, even of undefined. Each record alone in its take.
    #[test]
    fn a_whole_set_of_the_rows_own_value_leaves_it_as_it_was() {
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let null: &[u8] = &[1];
        let undefined: &[u8] = &[2];
        let two: &[u8] = &[5, 4];
        let obj: &[u8] = &[8, 1, 1, b'a', 5, 2];
        let whole = |value| (Type::Update, &[][..], Some(value));
        let recs = [
            whole(null),
            whole(null),
            whole(two),
            whole(two),
            whole(obj),
            whole(obj),
            (Type::Remove, &[][..], None),
            whole(undefined),
            whole(undefined),
        ];
        let (made, got) = each_alone(&mut g, &mut c, &mut fx, 1, 1, &recs);
        let (u, r, same) = (Type::Update.code(), Type::Remove.code(), Notice::SAME);
        let got: Vec<_> = got.into_iter().map(|n| (n.0, n.2)).collect();
        let flags = [u, u | same, u, u | same, u, u, r | Notice::GONE, u, u | same];
        let want: Vec<_> = (1..).zip(flags).map(|(seq, f)| (f, v(seq))).collect();
        assert_eq!((made, got), (9, want));
        // The row holds the value set, at the last version.
        let mut out = Vec::new();
        let p = c.place(0);
        assert_eq!((p.value(&g.big, &mut out), p.applied(), p.here_applied()), (undefined, v(9), true));
    }

    /// A value's bytes (SHAPES 4).
    fn enc(value: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        put_value(&mut out, value);
        out
    }

    /// Each way a fold can go gives its notice's flags and version: a leaf
    /// written as it was, one written in place, `undefined` over a missing
    /// field (the same, through `set_at`'s copy), one of another length, a
    /// missing field removed, a field removed, and a whole remove. A
    /// refused edit, a second whole remove and a field edit on the removed
    /// row make no notice and keep the row's version. Each record alone in
    /// its take.
    #[test]
    fn each_way_a_fold_goes_gives_its_flags_and_version() {
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let list = Value::Array(vec![Value::Int(1)]);
        let row = enc(&Value::Object(vec![("a".into(), Value::Int(1)), ("l".into(), list)]));
        let (one, two, undefined) = (enc(&Value::Int(1)), enc(&Value::Int(2)), enc(&Value::Undefined));
        let long = enc(&Value::Text("a longer leaf".into()));
        let (a, b, z) = ([Step::Text("a")], [Step::Text("b")], [Step::Text("z")]);
        let item = [Step::Text("l"), Step::Number(0)];
        let recs = [
            (Type::Update, &[][..], Some(&row[..])),
            (Type::Update, &a[..], Some(&one[..])),
            (Type::Update, &a[..], Some(&two[..])),
            (Type::Update, &b[..], Some(&undefined[..])),
            (Type::Update, &a[..], Some(&long[..])),
            (Type::Remove, &z[..], None),
            (Type::Remove, &a[..], None),
            // An array's item removed: refused.
            (Type::Remove, &item[..], None),
        ];
        let (made, got) = each_alone(&mut g, &mut c, &mut fx, 1, 1, &recs);
        let (u, r, same) = (Type::Update.code(), Type::Remove.code(), Notice::SAME);
        let got: Vec<_> = got.into_iter().map(|n| (n.0, n.2, n.0 & Notice::GONE != 0)).collect();
        let want = [
            (u, v(1), false),
            (u | same, v(2), false),
            (u, v(3), false),
            (u | same, v(4), false),
            (u, v(5), false),
            (r | same, v(6), false),
            (r, v(7), false),
        ];
        assert_eq!((made, &got[..]), (7, &want[..]));
        let p = c.place(0);
        let mut out = Vec::new();
        let kept = enc(&Value::Object(vec![("l".into(), Value::Array(vec![Value::Int(1)]))]));
        assert_eq!((p.value(&g.big, &mut out), p.applied(), p.here_applied()), (&kept[..], v(7), true));
        let recs = [
            (Type::Remove, &[][..], None),
            (Type::Remove, &[][..], None),
            (Type::Update, &a[..], Some(&one[..])),
            (Type::Remove, &a[..], None),
        ];
        let (made, got) = each_alone(&mut g, &mut c, &mut fx, 9, 9, &recs);
        assert_eq!((made, &got[..]), (1, &[(r | Notice::GONE, 0, v(9), None)][..]));
        let p = c.place(0);
        assert_eq!((p.applied(), p.here_applied()), (v(9), false));
    }
}
