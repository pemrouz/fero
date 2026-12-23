//! What is judged whole, all or none (`writer-judging.6`; spec/SURFACE.md
//! 5.8 picks 3 to 8): a client's ask of two writes or more; a hand-in
//! taken whole (SHAPES 10.2 field 3's bit 7); and one write that makes many
//! records, a room write or a merge on a row (5.9). Its items are judged in
//! order by the one judge (`judge.rs`), each put in the open batch as it is
//! taken, so each reads the log end with the items before it. While a batch
//! is judged ([`Whole::on`]), nothing of an item leaves the group: a
//! refusal is kept, not sent; the stream notes wait; and each log-end fact
//! an item changes is written down first. When an item is refused, or left
//! out, everything the items before it did is put back ([`Undo`]): their
//! records leave the open batch, the slot's sequence goes back, each
//! place's and overlay key's log-end facts go back, keys put in the overlay
//! and the key index leave them, and their tail rows go. Then the batch is
//! answered by that item's refusal. Taken, its notes are made and its
//! answers wait for the commit, as one write's do.
//!
//! Every item of a batch is in one partition, so in one slot: the slot's
//! sequence is the only one a batch moves.

use alloc::vec::Vec;

use rule::rule;
use wire::ask::{check_mark, AskParts, Guard, Item, Write};
use wire::change::{put_step, Step, Type};
use wire::code::DONE;
use wire::num::{ix64, len64, put_varint, Reader};
use wire::record::Numbers;
use wire::text::put_bytes;
use wire::value::{part, Part, ARRAY, BYTES, UNDEFINED};
use wire::version::put_position;
use wire::Version;

use crate::batch::{Fit, OpenMark, RECORD_MOST};
use crate::chunks::Chunks;
use crate::effect::{Effects, Verdict};
use crate::end::{end_of, Store};
use crate::group::Group;
use crate::index::Id;
use crate::input::{Ask, Held};
use crate::judge::{
    answer, judged, leave_out, spot_of, version_of, Sent, CROSS_PARTITION, ROOM_TOO_LARGE, UNENCODABLE,
};
use crate::place::KeyWords;
use crate::run_stream::RETRY;
use crate::streams::{Kept, Side};
use crate::tail::{Made, Mark, Spot};

/// Why an item of a batch was not taken, kept until the batch is put back.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fail {
    /// A final refusal by `code`. The row's version a `conflict` names,
    /// and where its key sits, are read again once the batch is put back.
    Refused { code: u8 },
    /// Left out: the whole ask is left out.
    LeftOut,
    /// Refused `retry` at once: an item with a ttl, or an `expired` guard
    /// on a row with an end, before the term's first seal (spec/SURFACE.md
    /// 5.13 pick 1).
    Retry,
}

/// One log-end fact an item of a batch changed, as it was before.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fact {
    /// A place's version and presence at the log end, and whether a record
    /// past its applied version may hold bytes.
    Place { row: u32, end: Version, here: bool, bytes: bool },
    /// The same of a key in the overlay.
    Overlay { id: u32, end: Version, here: bool, bytes: bool },
    /// A key the item put in the overlay and the key index, by its hash.
    Put { id: u32, hash: u32 },
    /// A row's end at the log end, 0 for none (`writer-time.4`): a place's
    /// or a key in the overlay's.
    Ending { spot: Spot, end: u64 },
}

/// What one taken item gives its answer, its version and its op's result,
/// and its judgement once the batch is taken: the verdict and the version
/// its record was stamped with, if it has one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Taken {
    pub(crate) version: Version,
    pub(crate) made: Option<Made>,
    pub(crate) verdict: Verdict,
    pub(crate) stamped: Option<Version>,
}

/// The state of the batch being judged, kept in the group from batch to
/// batch so its room is made once.
#[derive(Debug, Default)]
pub(crate) struct Whole {
    /// A batch is being judged: an item's refusal is kept, not sent.
    pub(crate) on: bool,
    /// Its items' tail rows take no answer of their own: a client's batch,
    /// answered once. A hand-in's changes are each answered.
    pub(crate) quiet: bool,
    /// The first item not taken, and why.
    pub(crate) fail: Option<Fail>,
    /// The log-end facts the items changed, as they were, in order.
    pub(crate) facts: Vec<Fact>,
    /// The stream notes the items made, each its stream's place, its floor
    /// and its kept answer, made once the batch is taken.
    pub(crate) notes: Vec<(u32, u64, Kept)>,
    /// What each item taken gives its answer, in order.
    pub(crate) taken: Vec<Taken>,
    /// Room for a client batch's answer list.
    pub(crate) list: Vec<u8>,
    /// Room for one item's version as a position.
    at: Vec<u8>,
    /// The key of one record a merge or a room write makes, made here and
    /// read strictly before it is judged (spec/SURFACE.md 5.9). A set's
    /// value is not copied here: it is the ask's own bytes, given apart
    /// ([`Given`]), so the record writer copies it once (CP2).
    key: Vec<u8>,
    /// A room write's rows given, each its second step's bytes, one after
    /// another.
    steps: Vec<u8>,
    /// Where each given row's step sits in [`Whole::steps`], sorted by its
    /// bytes, so a row held is looked up by a binary search.
    given: Vec<(u64, u64)>,
    /// The keys of the rows a room write removes, each its length as a
    /// `u64` and its bytes, gathered by the walk before any is judged.
    going: Vec<u8>,
}

impl Whole {
    /// A batch starts: nothing kept from the one before.
    pub(crate) fn begin(&mut self, quiet: bool) {
        self.on = true;
        self.quiet = quiet;
        self.fail = None;
        self.facts.clear();
        self.notes.clear();
        self.taken.clear();
    }

    /// Keeps `f`, the first item's refusal met; a later one cannot come,
    /// since the batch stops at the first.
    pub(crate) fn refuse(&mut self, f: Fail) {
        if self.fail.is_none() {
            self.fail = Some(f);
        }
    }

    /// The answer list of a client's batch (spec/SURFACE.md 5.8 pick 2;
    /// SHAPES 7.5 `ANSWER` field 10): an array with one entry an item, in
    /// order, each an array of the item's version as bytes, as a position,
    /// and, for an op, its result.
    pub(crate) fn make_list(&mut self) -> &[u8] {
        let Whole { taken, list, at, .. } = self;
        list.clear();
        list.push(ARRAY);
        put_varint(list, len64(taken));
        for t in taken.iter() {
            list.push(ARRAY);
            put_varint(list, if t.made.is_some() { 2 } else { 1 });
            at.clear();
            put_position(at, t.version);
            list.push(BYTES);
            put_bytes(list, at);
            if let Some(m) = t.made {
                list.extend_from_slice(m.bytes());
            }
        }
        list
    }

    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let four: u64 = self.made_rooms().iter().sum();
        cap(&self.facts) + cap(&self.notes) + cap(&self.taken) + cap(&self.list) + cap(&self.at) + four
    }

    /// Of that, the room of each of the four buffers a merge or a room
    /// write takes out and puts back, in order.
    #[cfg(feature = "tally")]
    pub(crate) fn made_rooms(&self) -> [u64; 4] {
        use crate::tally::cap;
        [cap(&self.key), cap(&self.steps), cap(&self.given), cap(&self.going)]
    }
}

/// Where the group stood before a batch's first item: the open batch, the
/// slot's sequence at the log end, and the tail.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Undo {
    pub(crate) open: OpenMark,
    pub(crate) slot: u16,
    pub(crate) seq: u64,
    pub(crate) tail: Mark,
}

/// The value of a whole-row or field set a merge or a room write makes,
/// given apart from its change, which holds the record's key alone, read
/// as a remove's (spec/SURFACE.md 5.9; CP2). The value is a slice of the
/// ask, read strictly with it, so the record writer copies it once, from
/// the ask, as it copies a plain write's change.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Given<'a> {
    /// The value's bytes.
    pub(crate) value: &'a [u8],
    /// Whether it holds bytes at any depth (value tag `BYTES`).
    pub(crate) bytes: bool,
}

impl Group {
    /// A client's batch (`writer-judging.6`; spec/SURFACE.md 5.8 picks 1 to
    /// 6): an ask of `count` writes, `w` its first, the others' bytes in
    /// `w.next`. The stream check runs once, on the first. Its writes must
    /// be as many as its count and none marked, else it is left out, as
    /// slice 1 left out every ask of more than one; and in one partition,
    /// else it is refused `cross-partition`, a final refusal. One that
    /// could never fit an empty batch is refused `too-large` whole; `asks`
    /// reckoned it whole, so it never splits. Then its writes are judged in
    /// order, each as an ask of one write with the ask's numbers, each
    /// reading the log end with those before it, and the batch is taken
    /// whole or refused whole (`whole.rs`).
    #[cold]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn batch(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        let sent = Sent {
            reply: ask.reply,
            copy: p.copy,
            stream: p.stream,
            number: p.number,
            floor: p.floor,
            before: p.before,
            call: false,
        };
        let Some((slot, sid, mark)) = self.stream(&w.change.rows(), &sent, fx) else { return };
        if self.behind(|| w.change.rows(), &sent, own, mark, fx) {
            return;
        }
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        let first = w.change.rows().next();
        let (mut n, mut cross, mut bad) = (1u64, false, w.marked);
        for m in w.more() {
            match m {
                Ok(m) => {
                    bad |= m.marked;
                    cross |= m.change.rows().next() != first;
                }
                Err(_) => bad = true,
            }
            n += 1;
        }
        if bad || n != p.count {
            leave_out(ask, mark, fx);
            return;
        }
        if cross {
            self.refuse(ask, w, slot, sid, &numbers, Spot::None, CROSS_PARTITION, Version::ZERO, mark, fx);
            return;
        }
        if never {
            self.too_large(ask, w, slot, sid, &numbers, Spot::None, mark, fx);
            return;
        }
        let undo = self.undo_mark(slot);
        self.whole.begin(true);
        let mut refused = None;
        for m in core::iter::once(Ok(*w)).chain(w.more()) {
            let Ok(m) = m else { continue };
            let one = Write { next: &[], ..m };
            let a = Ask { reply: ask.reply, parts: AskParts { count: 1, item: Item::Write(one), ..*p } };
            let h = self.index.hash(one.change.rows().bytes());
            let found = self.index.first(h);
            if one.ttl != 0 {
                self.judge_one::<true, true>(c, &a, &one, None, (slot, sid, mark), (h, found), false, held, fx);
            } else {
                self.judge_one::<true, false>(c, &a, &one, None, (slot, sid, mark), (h, found), false, held, fx);
            }
            if self.whole.fail.is_some() {
                refused = Some(one);
                break;
            }
        }
        self.whole.on = false;
        match (self.whole.fail, refused) {
            (Some(f), Some(one)) => {
                self.undo_batch(c, undo);
                self.refuse_item(c, ask, &one, (slot, sid, mark), f, fx);
            }
            _ => {
                // Taken: one note, the last write's kept answer, and one
                // answer, on the last tail row, with each write's version
                // and an op's result (pick 2).
                if let Some(&(sid, floor, kept)) = self.whole.notes.last() {
                    self.streams.note(sid, Side::End, floor, kept, true);
                }
                let last = self.whole.taken.last().map_or(Version::ZERO, |t| t.version);
                let list = self.whole.make_list();
                if self.tail.pushed() > undo.tail.pushed() {
                    self.tail.reply_last(ask.reply, p.copy, list, fx);
                } else {
                    // No record (a remove of nothing with its record's rule
                    // off): the answer rests on the log end, as alone.
                    let a = answer(ask, DONE, Some(last), None, false);
                    self.tail.rest(a, self.open.count, false, fx);
                }
                judged(fx, Verdict::Taken(last), Some(last), p.number);
            }
        }
    }

    /// A room write (`room-write.1`, `.2`; spec/SURFACE.md 5.9): `room.set
    /// (rows)`, an update of the room's one step whose value is an object
    /// of the rows, or `room.remove()`, a remove of it. Past its stream's
    /// check, it makes, all or none and in one entry, a whole-row set of
    /// each row given, in the order its bytes hold them, then a remove of
    /// each row held in the room at the log end and not given, in the
    /// walk's order: every place, then every key of the overlay. Each is
    /// judged as a batch's item with the ask's numbers. A row given that
    /// is `undefined` refuses the whole write `unencodable`. One that makes
    /// no record logs one outcome record, as a remove of nothing does.
    ///
    /// The cap: the asks' loop reckoned the sets and the outcome record
    /// ([`room_most`]); each remove is reckoned as it is made. One whose
    /// records pass what is left while the open batch held records before
    /// it is put back, and stops the step (gives true) or is refused
    /// `retry` while the batch before waits for its place, to be judged
    /// again whole, its walk made again; one that passes an empty batch is
    /// refused `room-too-large` whole (`room-write.2`; off, `too-large`).
    #[cold]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn room_write(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let p = &ask.parts;
        let sent = Sent {
            reply: ask.reply,
            copy: p.copy,
            stream: p.stream,
            number: p.number,
            floor: p.floor,
            before: p.before,
            call: false,
        };
        let Some((slot, sid, mark)) = self.stream(&w.change.rows(), &sent, fx) else { return false };
        if self.behind(|| w.change.rows(), &sent, own, mark, fx) {
            return false;
        }
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        // A hand-in carries no room write, and a room write no mark: the
        // reads refuse both, so this is a guard.
        if own || check_mark(p.stream, w.marked).is_err() {
            leave_out(ask, mark, fx);
            return false;
        }
        let too_large = rule!("room-write.2", ROOM_TOO_LARGE, off = wire::code::TOO_LARGE);
        if never {
            self.refuse(ask, w, slot, sid, &numbers, Spot::None, too_large, Version::ZERO, mark, fx);
            return false;
        }
        let rows = w.change.rows().bytes();
        let fields = match w.change.value().map(part) {
            Some(Ok(Part::Object(f))) => Some(f),
            Some(_) => {
                leave_out(ask, mark, fx);
                return false;
            }
            None => None,
        };
        let undo = self.undo_mark(slot);
        let held_records = self.open.count != 0;
        self.whole.begin(true);
        let mut buf = core::mem::take(&mut self.whole.key);
        let mut steps = core::mem::take(&mut self.whole.steps);
        let mut given = core::mem::take(&mut self.whole.given);
        steps.clear();
        given.clear();
        let at = (slot, sid, mark);
        // The sets, one a row given.
        for field in fields.into_iter().flatten() {
            let Ok((key, value)) = field else {
                self.whole.refuse(Fail::LeftOut);
                break;
            };
            if value == [UNDEFINED] {
                self.whole.refuse(Fail::Refused { code: UNENCODABLE });
                break;
            }
            let from = len64(&steps);
            put_step(&mut steps, Step::Text(key));
            given.push((from, len64(&steps)));
            // The record's key, `[room, row]` with no field path; its value
            // is the row as the ask holds it, given apart (CP2).
            buf.clear();
            buf.push(2);
            buf.extend_from_slice(&rows[1..]);
            buf.extend_from_slice(&steps[ix64(from)..]);
            buf.push(0);
            let set = Given { value, bytes: self.holds_bytes(&w.change, value) };
            if !self.room_one(c, ask, w, &buf, Some(set), at, held, fx) {
                break;
            }
        }
        // The removes, one a row held and not given, gathered first.
        let mut stop = None;
        if self.whole.fail.is_none() && rule!("room-write.1", true, off = false) {
            given.sort_unstable_by(|a, b| steps[ix64(a.0)..ix64(a.1)].cmp(&steps[ix64(b.0)..ix64(b.1)]));
            let mut keys = core::mem::take(&mut self.whole.going);
            self.room_held(c, &rows[1..], (&steps, &given), &mut keys, &mut buf);
            let mut rest = &keys[..];
            while let Some((len, more)) = rest.split_first_chunk::<8>() {
                let Some((key, more)) = more.split_at_checked(ix64(u64::from_le_bytes(*len))) else { break };
                rest = more;
                buf.clear();
                buf.extend_from_slice(key);
                buf.push(0);
                // The cap, record by record (`links.4`).
                let fit = self.fit(RECORD_MOST + len64(&buf));
                if fit != Fit::Fits {
                    stop = Some(fit);
                    break;
                }
                if !self.room_one(c, ask, w, &buf, None, at, held, fx) {
                    break;
                }
            }
            self.whole.going = keys;
        }
        self.whole.key = buf;
        self.whole.steps = steps;
        self.whole.given = given;
        self.whole.on = false;
        if let Some(fit) = stop {
            self.undo_batch(c, undo);
            if !held_records || fit == Fit::Never {
                self.refuse(ask, w, slot, sid, &numbers, Spot::None, too_large, Version::ZERO, mark, fx);
                return false;
            }
            if fit == Fit::Wait {
                fx.answers.push(answer(ask, RETRY, None, None, false));
                judged(fx, Verdict::Retry, None, 0);
                return false;
            }
            return true;
        }
        if let Some(f) = self.whole.fail {
            self.undo_batch(c, undo);
            self.refuse_item(c, ask, w, at, f, fx);
            return false;
        }
        if self.whole.taken.is_empty() {
            // No record: one outcome record, as a remove of nothing logs,
            // answered with its own version (`judged-writes.4`).
            let v = version_of(self.seq.end(slot) + 1);
            self.nothing(ask, w, slot, sid, &numbers, Spot::None, v, mark, fx);
            return false;
        }
        self.taken_whole(ask, &undo, fx);
        false
    }

    /// One record of a room write, its key's bytes `key`, judged as a
    /// batch's item: a whole-row set of the row `set` gives, or with none a
    /// remove. Gives whether the write goes on.
    #[allow(clippy::too_many_arguments)]
    fn room_one(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        key: &[u8],
        set: Option<Given<'_>>,
        at: (u16, u32, u64),
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        // The key alone, read as a remove's change; a set's value is given
        // apart.
        let Ok(change) = Reader::new(key).change(Type::Remove, false, &mut self.room.keys) else {
            self.whole.refuse(Fail::LeftOut);
            return false;
        };
        let one = Write { change, guard: Guard::None, op: None, room: false, ttl: 0, next: &[], ..*w };
        let a = Ask { reply: ask.reply, parts: AskParts { count: 1, item: Item::Write(one), ..ask.parts } };
        let h = self.index.hash(change.rows().bytes());
        let found = self.index.first(h);
        self.judge_one::<true, false>(c, &a, &one, set, at, (h, found), false, held, fx);
        self.whole.fail.is_none()
    }

    /// Whether `value`, one value inside `change`'s, holds bytes at any
    /// depth: never when the whole value holds none, which its read found;
    /// else by a read of `value` alone, which copies nothing.
    fn holds_bytes(&mut self, change: &wire::change::Change<'_>, value: &[u8]) -> bool {
        change.holds(BYTES)
            && Reader::new(value).value_tags(&mut self.room.keys).map_or(true, |(_, tags)| tags & (1 << BYTES) != 0)
    }

    /// The walk of a room (`room-write.1`; spec/SURFACE.md 5.9): the key of
    /// each row there at the log end whose key is two steps, the first
    /// `room` (the room's step's bytes) and the second none of `given`'s,
    /// put in `out`, each its length as a `u64` and its bytes: every place
    /// first, then every key of the overlay, in the order judged. A step
    /// is compared by its bytes, so a number step is never a given row's.
    /// `key` is room to read a place's key into, when it is not in place.
    fn room_held(
        &self,
        c: &Chunks,
        room: &[u8],
        (steps, given): (&[u8], &[(u64, u64)]),
        out: &mut Vec<u8>,
        key: &mut Vec<u8>,
    ) {
        out.clear();
        let take = |key: &[u8], here: bool, out: &mut Vec<u8>| {
            let Some((&2, rest)) = key.split_first() else { return };
            let Some(row) = rest.strip_prefix(room) else { return };
            if !here || given.binary_search_by(|g| steps[ix64(g.0)..ix64(g.1)].cmp(row)).is_ok() {
                return;
            }
            out.extend_from_slice(&len64(key).to_le_bytes());
            out.extend_from_slice(key);
        };
        for k in 0..self.share.given() {
            let Some(row) = self.share.row(k) else { break };
            let p = c.place(row);
            let here = p.here_at_end();
            take(p.key(&self.big, key), here, out);
        }
        self.overlay.each(|key, _, here| take(key, here, out));
    }

    /// A merge on a row there that is an object (`field-records.1`;
    /// spec/SURFACE.md 5.8 pick 13, 5.9), `ask`'s one write `w`, past its
    /// stream's check and its guard: one field set a key of its operand,
    /// at path `[key]`, in the order its bytes hold them, each judged as a
    /// batch's item with the guard none and the ask's numbers, so the
    /// records go in one entry, all or none (`whole.rs`). Taken, it is
    /// answered at the commit with its last record's version and no value
    /// (5.8 pick 15); refused, put back and answered by that key's
    /// refusal, as the whole merge's.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn merge(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        at: (u16, u32, u64),
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let (slot, _, mark) = at;
        let p = &ask.parts;
        let Some(Ok(Part::Object(fields))) = w.change.value().map(part) else {
            // `op_left_out` let through only an object with a key.
            leave_out(ask, mark, fx);
            return;
        };
        let undo = self.undo_mark(slot);
        self.whole.begin(true);
        // Its field sets, one text step deep on one row, are a run the
        // apply from tail rows folds in one pass (spec/SURFACE.md 5.14).
        self.tail.may_run();
        let mut buf = core::mem::take(&mut self.whole.key);
        let rows = w.change.rows().bytes();
        for field in fields {
            let Ok((key, value)) = field else {
                self.whole.refuse(Fail::LeftOut);
                break;
            };
            // The record's key, the row's and the path `[key]`, read as a
            // remove's change; its value is the operand's, given apart, so
            // the record writer copies it once, from the ask (CP2).
            buf.clear();
            buf.extend_from_slice(rows);
            buf.push(1);
            put_step(&mut buf, Step::Text(key));
            let Ok(change) = Reader::new(&buf).change(Type::Remove, false, &mut self.room.keys) else {
                self.whole.refuse(Fail::LeftOut);
                break;
            };
            let set = Given { value, bytes: self.holds_bytes(&w.change, value) };
            let one = Write { change, guard: Guard::None, op: None, ttl: 0, next: &[], ..*w };
            let a = Ask { reply: ask.reply, parts: AskParts { count: 1, item: Item::Write(one), ..*p } };
            let h = self.index.hash(rows);
            let found = self.index.first(h);
            self.judge_one::<true, false>(c, &a, &one, Some(set), at, (h, found), false, held, fx);
            if self.whole.fail.is_some() {
                break;
            }
        }
        self.whole.key = buf;
        self.whole.on = false;
        if let Some(f) = self.whole.fail {
            self.undo_batch(c, undo);
            self.refuse_item(c, ask, w, at, f, fx);
            return;
        }
        self.taken_whole(ask, &undo, fx);
    }

    /// The end of a merge or a room write taken (spec/SURFACE.md 5.9): its
    /// stream noted once, its kept answer its last record's, and one
    /// answer, done with that record's version and no value, on its last
    /// tail row, given at the commit. `undo` is where the group stood
    /// before its first record.
    fn taken_whole(&mut self, ask: &Ask<'_>, undo: &Undo, fx: &mut Effects) {
        let p = &ask.parts;
        if let Some(&(sid, floor, kept)) = self.whole.notes.last() {
            self.streams.note(sid, Side::End, floor, kept, true);
        }
        let last = self.whole.taken.last().map_or(Version::ZERO, |t| t.version);
        if self.tail.pushed() > undo.tail.pushed() {
            self.tail.reply_plain(ask.reply, p.copy, fx);
        } else {
            // No record (a remove of nothing with its record's rule off):
            // the answer rests on the log end, as alone.
            let a = answer(ask, DONE, Some(last), None, false);
            self.tail.rest(a, self.open.count, false, fx);
        }
        judged(fx, Verdict::Taken(last), Some(last), p.number);
    }

    /// An item of a whole hand-in (`hand.rs`), an ask of one write in the
    /// slot leader's own stream: the stream's check, then the judge as a
    /// batch's item. Gives what the check gave, or none when it answered.
    pub(crate) fn hand_item(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> Option<(u16, u32, u64)> {
        let p = &ask.parts;
        let ch = w.change;
        let sent = Sent {
            reply: ask.reply,
            copy: p.copy,
            stream: p.stream,
            number: p.number,
            floor: p.floor,
            before: p.before,
            call: false,
        };
        let (slot, sid, mark) = self.stream(&ch.rows(), &sent, fx)?;
        if self.behind(|| ch.rows(), &sent, true, mark, fx) {
            return None;
        }
        let h = self.index.hash(ch.rows().bytes());
        let found = self.index.first(h);
        if w.ttl != 0 {
            self.judge_one::<true, true>(c, ask, w, None, (slot, sid, mark), (h, found), false, held, fx);
        } else {
            self.judge_one::<true, false>(c, ask, w, None, (slot, sid, mark), (h, found), false, held, fx);
        }
        Some((slot, sid, mark))
    }

    /// Answers `ask`, whose write `w` was a batch's refused item, once the
    /// batch is put back: by `f`, its refusal, as a final refusal of the
    /// ask, or left out. `(slot, sid, mark)` as its stream's check gave.
    /// The item's key is found again at the log end put back, so a
    /// `conflict` names the row's version as it stands, never one an item
    /// before it gave and the put back took away, and a logged refusal's
    /// tail row names where the key sits now.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn refuse_item(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        at: (u16, u32, u64),
        f: Fail,
        fx: &mut Effects,
    ) {
        let (slot, sid, mark) = at;
        let p = &ask.parts;
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        match f {
            Fail::LeftOut => leave_out(ask, mark, fx),
            Fail::Retry => {
                fx.answers.push(answer(ask, RETRY, None, None, false));
                judged(fx, Verdict::Retry, None, mark);
            }
            Fail::Refused { code } => {
                let rows = w.change.rows().bytes();
                let h = self.index.hash(rows);
                let found = self.index.first(h);
                let key = KeyWords::pack(rows);
                let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
                let end = end_of(store, h, &key, found, w.change.ty() == Type::Remove);
                self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), code, end.version, mark, fx);
            }
        }
    }

    /// Where the group stands before a batch's first item, in slot `slot`.
    pub(crate) fn undo_mark(&self, slot: u16) -> Undo {
        Undo { open: self.open.mark(), slot, seq: self.seq.end(slot), tail: self.tail.mark() }
    }

    /// Puts the group back where `u` was taken, in `u`'s slot: the batch's
    /// records leave the open batch, the slot's sequence goes back, each
    /// log-end fact goes back, last first, and the tail rows go
    /// (`writer-judging.6`). Off, nothing is put back, so the items before
    /// the refused one stay logged, their notes made (plant B1).
    pub(crate) fn undo_batch(&mut self, c: &mut Chunks, u: Undo) {
        if !rule!("writer-judging.6", true, off = false) {
            for i in 0..self.whole.notes.len() {
                let (sid, floor, kept) = self.whole.notes[i];
                self.streams.note(sid, Side::End, floor, kept, true);
            }
            return;
        }
        self.tail.undo(u.tail, &mut self.overlay);
        self.open.undo(u.open);
        self.seq.set_end(u.slot, u.seq);
        while let Some(f) = self.whole.facts.pop() {
            match f {
                Fact::Place { row, end, here, bytes } => {
                    let p = c.place_mut(row);
                    p.set_end(end, here);
                    p.set_bytes_pending(bytes);
                }
                Fact::Overlay { id, end, here, bytes } => {
                    self.overlay.set_end(id, end, here);
                    self.overlay.set_bytes(id, bytes);
                }
                Fact::Put { id, hash } => {
                    self.index.remove(hash, Id::Overlay(id));
                    self.overlay.unput(id);
                }
                Fact::Ending { spot: Spot::Row(row), end } => {
                    let (a, _) = self.expiry.of(c, row);
                    self.expiry.put(c, row, (a, end));
                }
                Fact::Ending { spot: Spot::Overlay(id), end } => self.expiry.put_overlay(id, end),
                Fact::Ending { spot: Spot::None, .. } => {}
            }
        }
    }
}
