//! What is judged whole, all or none (`writer-judging.6`; spec/SURFACE.md
//! 5.8 picks 3 to 8): a client's ask of two writes or more; the
//! writes of a step's question (`step.rs`); and one write that makes many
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
use wire::change::{put_index, put_step, Step, Type};
use wire::code::{DONE, TOO_LARGE};
use wire::edit::{names_inherited_but_proto, names_proto};
use wire::num::{ix64, len64, put_varint, Reader};
use wire::op::{of_whole, put_number};
use wire::record::Ending;
use wire::value::{part, Part, ARRAY, BYTES, UNDEFINED};
use wire::version::put_position;
use wire::Version;

use crate::batch::{Fit, OpenMark, RECORD_MOST};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Verdict};
use crate::end::{end_of, At, Store};
use crate::end_value::Sets;
use crate::fences::Probe;
use crate::group::Group;
use crate::index::Id;
use crate::input::{Ask, Held};
use crate::judge::{
    judged, leave_out, retry, spot_of, version_of, Seat, BAD_KEY, CROSS_PARTITION, FENCED, LEFT_OUT, ROOM_TOO_LARGE,
    UNENCODABLE,
};
use crate::place::KeyWords;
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
    /// A row's end and its length at the log end (`writer-time.4`): a
    /// place's or a key in the overlay's.
    Ending { spot: Spot, end: Ending },
    /// A row's tie at the log end, 0 for none (`presence-rows.4`; `ties.rs`).
    Tie { spot: Spot, tie: u64 },
}

/// What one taken item gives its answer, its version and its op's result,
/// and its judgement once the batch is taken: the verdict and the version
/// its record was stamped with, if it has one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Taken {
    pub(crate) version: Version,
    pub(crate) made: Option<Made>,
    /// Another record of the same item follows: a merge's or a push's, whose
    /// last gives its answer.
    pub(crate) part: bool,
    pub(crate) verdict: Verdict,
    pub(crate) stamped: Option<Version>,
}

impl Taken {
    pub(crate) fn of(version: Version, made: Option<Made>, verdict: Verdict, stamped: Option<Version>) -> Taken {
        Taken { version, made, part: false, verdict, stamped }
    }
}

/// The state of the batch being judged, kept in the group from batch to
/// batch so its room is made once.
#[derive(Debug, Default)]
pub(crate) struct Whole {
    /// A batch is being judged: an item's refusal is kept, not sent.
    pub(crate) on: bool,
    /// Its items are a client's batch's or a step's writes (`step.rs`): a
    /// merge's, a push's or a room write's records go on in it, and it
    /// puts back, or keeps, them all.
    pub(crate) within: bool,
    /// The first item not taken, and why.
    pub(crate) fail: Option<Fail>,
    /// While a client's batch is refused for one of its writes, that
    /// write's place, which the answer carries (spec/SURFACE.md 5.8 pick 12).
    pub(crate) item: Option<Made>,
    /// The log-end facts the items changed, as they were, in order.
    pub(crate) facts: Vec<Fact>,
    /// The stream notes the items made, each its stream's place, its floor
    /// and its kept answer, made once the batch is taken.
    pub(crate) notes: Vec<(u32, u64, Kept)>,
    /// What each item taken gives its answer, in order.
    pub(crate) taken: Vec<Taken>,
    /// Room for a client batch's answer list.
    pub(crate) list: Vec<u8>,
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
    /// Room for the keys a step's look at a partition reads, and for one.
    pub(crate) walked: (Vec<u8>, Vec<u8>),
}

/// The keys [`Group::room_held`] gathered, in order.
pub(crate) fn keys(mut held: &[u8]) -> impl Iterator<Item = &[u8]> {
    core::iter::from_fn(move || {
        let (len, rest) = held.split_first_chunk::<8>()?;
        let (key, rest) = rest.split_at_checked(ix64(u64::from_le_bytes(*len)))?;
        held = rest;
        Some(key)
    })
}

impl Whole {
    /// A batch starts: nothing kept from the one before. Inside another
    /// nothing starts: its records are that one's.
    pub(crate) fn begin(&mut self) {
        if self.within {
            return;
        }
        self.on = true;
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
    /// its last record's, and, for an op, its result.
    pub(crate) fn make_list(&mut self) -> &[u8] {
        let Whole { taken, list, .. } = self;
        list.clear();
        let items = || taken.iter().filter(|t| !t.part);
        put_list(list, items().map(|_| 1).sum());
        for t in items() {
            put_item(list, Some(t.version), t.made.as_ref().map(Made::bytes));
        }
        list
    }

    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let four: u64 = self.made_rooms().iter().sum();
        cap(&self.facts) + cap(&self.notes) + cap(&self.taken) + cap(&self.list) + four
    }

    /// Of that, the room of each of the four buffers a merge or a room
    /// write takes out and puts back, in order.
    #[cfg(feature = "tally")]
    pub(crate) fn made_rooms(&self) -> [u64; 4] {
        use crate::tally::cap;
        [cap(&self.key), cap(&self.steps), cap(&self.given), cap(&self.going)]
    }
}

/// Begins a batch's answer list of `items` entries.
pub(crate) fn put_list(out: &mut Vec<u8>, items: u64) {
    out.push(ARRAY);
    put_varint(out, items);
}

/// Appends one entry of it: an item's version as bytes, as a position, or
/// no byte for one not known, and its result, a value, if it has one.
pub(crate) fn put_item(out: &mut Vec<u8>, version: Option<Version>, result: Option<&[u8]>) {
    out.push(ARRAY);
    out.push(if result.is_some() { 2 } else { 1 });
    out.push(BYTES);
    // A position is at most 20 bytes, so its length is one byte.
    let at = len64(out);
    out.push(0);
    if let Some(v) = version {
        put_position(out, v);
    }
    out[ix64(at)] = u8::try_from(len64(out) - at - 1).expect("kernel: a position is at most 20 bytes");
    out.extend_from_slice(result.unwrap_or_default());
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
    /// A merge's first key's: the probe of its merge's lock test.
    pub(crate) fence: Option<Probe>,
}

/// What a merge on a row not there is refused by for a key of its operand
/// `value`: the first that names what a value inherits, `__proto__` as
/// `bad-key` while `shape` is on, another of the names as left out
/// (`shape-rule.2`; spec/SURFACE.md 5.9, merges, item 2). On a row there,
/// the judge of each key's field set gives the same.
#[cold]
pub(crate) fn inherits(value: Option<&[u8]>, shape: bool) -> Option<u8> {
    let Some(Ok(Part::Object(fields))) = value.map(part) else { return None };
    fields.map_while(Result::ok).find_map(|(key, _)| {
        let path = [Step::Text(key)];
        if shape && names_proto(&path[..]) {
            Some(BAD_KEY)
        } else {
            names_inherited_but_proto(&path[..]).then_some(LEFT_OUT)
        }
    })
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
    /// whole or refused whole (`whole.rs`). With `ROWLESS`, a batch of a
    /// group that keeps no rows, each item by [`Group::publish`]: the
    /// step's one test picked it, so no item tests the group's flag.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn batch<const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let Some(seat) = self.admit(ask, w, fx) else { return };
        let p = &ask.parts;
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
            leave_out(ask, seat.mark, fx);
            return;
        }
        if cross {
            self.refuse(ask, w, seat, Spot::None, CROSS_PARTITION, Version::ZERO, fx);
            return;
        }
        if never {
            self.too_large(ask, w, seat, Spot::None, fx);
            return;
        }
        let undo = self.undo_mark(seat.slot);
        self.whole.begin();
        self.whole.within = true;
        let mut refused = None;
        for (n, m) in (0u64..).zip(core::iter::once(Ok(*w)).chain(w.more())) {
            let Ok(m) = m else { continue };
            let one = Write { next: &[], ..m };
            let a = Ask { reply: ask.reply, parts: AskParts { count: 1, item: Item::Write(one), ..*p } };
            self.item::<ROWLESS>(c, &a, &one, seat, held, fx);
            if self.whole.fail.is_some() {
                refused = Some((n, one));
                break;
            }
        }
        self.whole.within = false;
        self.whole.on = false;
        // Taken, its answer with each write's version and an op's result
        // (pick 2).
        let (Some(f), Some((n, one))) = (self.whole.fail, refused) else {
            return self.taken_whole(ask, &undo, true, fx);
        };
        self.undo_batch(c, undo);
        self.refuse_nth(c, ask, (n, one), seat, f, fx);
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
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let Some(seat) = self.admit(ask, w, fx) else { return false };
        let p = &ask.parts;
        // A room write has no mark: the reads refuse one, so this is a
        // guard.
        if check_mark(p.stream, w.marked).is_err() {
            leave_out(ask, seat.mark, fx);
            return false;
        }
        let too_large = rule!("room-write.2", ROOM_TOO_LARGE, off = TOO_LARGE);
        if never {
            self.refuse(ask, w, seat, Spot::None, too_large, Version::ZERO, fx);
            return false;
        }
        let rows = w.change.rows().bytes();
        let fields = match w.change.value().map(part) {
            Some(Ok(Part::Object(f))) => Some(f),
            Some(_) => {
                leave_out(ask, seat.mark, fx);
                return false;
            }
            None => None,
        };
        let undo = self.undo_mark(seat.slot);
        let held_records = self.open.count != 0;
        self.whole.begin();
        let mut buf = core::mem::take(&mut self.whole.key);
        let mut steps = core::mem::take(&mut self.whole.steps);
        let mut given = core::mem::take(&mut self.whole.given);
        steps.clear();
        given.clear();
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
            let set = Given { value, bytes: self.holds_bytes(&w.change, value), fence: None };
            if !self.room_one(c, ask, w, &buf, Some(set), seat, held, fx) {
                break;
            }
        }
        // The removes, one a row held and not given, gathered first.
        let mut stop = None;
        if self.whole.fail.is_none() && rule!("room-write.1", true, off = false) {
            given.sort_unstable_by(|a, b| steps[ix64(a.0)..ix64(a.1)].cmp(&steps[ix64(b.0)..ix64(b.1)]));
            let mut keys = core::mem::take(&mut self.whole.going);
            self.room_held(c, rows, (&steps, &given), &mut keys, &mut buf);
            for key in self::keys(&keys) {
                buf.clear();
                buf.extend_from_slice(key);
                buf.push(0);
                // The cap, record by record (`links.4`).
                let fit = self.fit(RECORD_MOST + len64(&buf));
                if fit != Fit::Fits {
                    stop = Some(fit);
                    break;
                }
                if !self.room_one(c, ask, w, &buf, None, seat, held, fx) {
                    break;
                }
            }
            self.whole.going = keys;
        }
        self.whole.key = buf;
        self.whole.steps = steps;
        self.whole.given = given;
        self.whole.on = self.whole.within;
        let nothing = self.open.count == undo.open.count() && stop.is_none() && self.whole.fail.is_none();
        if nothing {
            // No record: one outcome record, as a remove of nothing logs,
            // answered with its own version (`judged-writes.4`).
            let v = version_of(self.seq.end(seat.slot) + 1);
            self.nothing(ask, w, seat, Spot::None, v, None, fx);
        }
        if nothing || self.whole.within {
            fx.full = stop.map(|_| 0);
            return false;
        }
        if let Some(fit) = stop {
            self.undo_batch(c, undo);
            if !held_records || fit == Fit::Never {
                self.refuse(ask, w, seat, Spot::None, too_large, Version::ZERO, fx);
                return false;
            }
            if fit == Fit::Wait {
                retry(ask.reply, ask.parts.copy, 0, fx);
                return false;
            }
            return true;
        }
        if let Some(f) = self.whole.fail {
            self.undo_batch(c, undo);
            self.refuse_item(c, ask, w, seat, f, fx);
            return false;
        }
        self.taken_whole(ask, &undo, false, fx);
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
        seat: Seat,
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
        self.judge_one::<true, false, true>(c, &a, &one, set, seat, (h, found), false, held, fx);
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
    /// put in `out`, each its length as a `u64` and its bytes: each place
    /// of the room first, then each key of it in the overlay, in the order
    /// judged. A step is compared by its bytes, so a number step is never a
    /// given row's. `one` is the room's key, one step; `key` is room to
    /// read a place's key into, when it is not in place.
    pub(crate) fn room_held(
        &self,
        c: &Chunks,
        one: &[u8],
        (steps, given): (&[u8], &[(u64, u64)]),
        out: &mut Vec<u8>,
        key: &mut Vec<u8>,
    ) {
        out.clear();
        let take = |key: &[u8], here: bool, out: &mut Vec<u8>| {
            let Some((&2, rest)) = key.split_first() else { return };
            let Some(row) = rest.strip_prefix(&one[1..]) else { return };
            if !here || given.binary_search_by(|g| steps[ix64(g.0)..ix64(g.1)].cmp(row)).is_ok() {
                return;
            }
            out.extend_from_slice(&len64(key).to_le_bytes());
            out.extend_from_slice(key);
        };
        let mut at = self.from(c, one, 0);
        while let Some(row) = at.and_then(|k| self.share.row(k)) {
            let p = c.place(row);
            let here = p.here_at_end();
            take(p.key(&self.big, key), here, out);
            at = at.and_then(|k| self.after(one, k));
        }
        self.overlay.each(|key, _, here| take(key, here, out));
    }

    /// A merge on a row there that is an object, or a push on an array
    /// (`field-records.1`; spec/SURFACE.md 5.8 pick 13, 5.9; 5.6 pick 15),
    /// `ask`'s one write `w`, past its stream's check and its guard: one
    /// field set a key of its operand, at path `[key]`, or an item, at the
    /// write's path and the index past the last, in the order its bytes
    /// hold them. Each is judged as a batch's item with the guard none and
    /// the ask's numbers, so the records go in one entry, all or none
    /// (`whole.rs`); the first keeps a `lock` guard, so it raises the fence
    /// and carries the lock (spec/SURFACE.md 5.16 pick 2), its fence passed
    /// already. Taken, it is answered at the commit with its last record's
    /// version and, for a push, the array's new length (5.8 pick 15);
    /// refused, put back and answered by that key's refusal, as the whole
    /// write's. As an item of a batch or a step it gives them its records
    /// and its refusal instead. Its row, found at `at` and `row` bytes long
    /// at the log end, is at most 64 MiB after it, else it is `too-large`
    /// whole (`writer-judging.8`; spec/SURFACE.md 5.16 pick 5). `sets` says
    /// which of the two it is, and its first set is given `probe`, its lock
    /// test's.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn expand(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        (at, row, sets): (At, u64, Sets),
        mut probe: Option<Probe>,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        let (mut fields, mut items) = match w.change.value().map(part) {
            Some(Ok(Part::Object(fields))) => (Some(fields), None),
            Some(Ok(Part::Array(items))) => (None, Some(items)),
            // `op_left_out` let through only one of these.
            _ => return leave_out(ask, seat.mark, fx),
        };
        // The row's size is reckoned on the row before the first record,
        // and told once every key is judged, so a key refused or left out
        // by its name comes first, as a field write's path does (DESIGN
        // 2.5's order).
        let past = self.too_big(c, &w.change, sets, at, row, held);
        let undo = self.undo_mark(seat.slot);
        self.whole.begin();
        let from = self.whole.taken.len();
        let mut index = if let Sets::Push(len) = sets { len } else { 0 };
        if fields.is_some() {
            // A merge's sets, one text step deep on one row, are a run the
            // apply from tail rows folds in one pass (spec/SURFACE.md 5.14).
            self.tail.may_run();
        }
        let mut buf = core::mem::take(&mut self.whole.key);
        let (rows, path) = (w.change.rows().bytes(), w.change.path().bytes());
        let mut guard = if matches!(w.guard, Guard::Lock(..)) { w.guard } else { Guard::None };
        loop {
            // The record's key, the row's and the write's path with one
            // step more, read as a remove's change; its value is the
            // operand's, given apart, so the record writer copies it once,
            // from the ask (CP2). A path's count is one byte, at most 60.
            buf.clear();
            buf.extend_from_slice(rows);
            buf.push(path[0] + 1);
            buf.extend_from_slice(&path[1..]);
            let next = match (&mut fields, &mut items) {
                (Some(f), _) => f.next().map(|f| f.map(|(key, value)| (put_step(&mut buf, Step::Text(key)), value).1)),
                (_, Some(i)) => i.next().inspect(|_| put_index(&mut buf, index)),
                _ => None,
            };
            let Some(value) = next else { break };
            let (Ok(value), Ok(change)) = (value, Reader::new(&buf).change(Type::Remove, false, &mut self.room.keys))
            else {
                self.whole.refuse(Fail::LeftOut);
                break;
            };
            index += 1;
            let set = Given { value, bytes: self.holds_bytes(&w.change, value), fence: probe.take() };
            let one = Write { change, guard, op: None, ttl: 0, next: &[], ..*w };
            guard = Guard::None;
            let a = Ask { reply: ask.reply, parts: AskParts { count: 1, item: Item::Write(one), ..*p } };
            let h = self.index.hash(rows);
            let found = self.index.first(h);
            self.judge_one::<true, false, true>(c, &a, &one, Some(set), seat, (h, found), false, held, fx);
            if self.whole.fail.is_some() {
                break;
            }
        }
        if past {
            self.whole.refuse(Fail::Refused { code: TOO_LARGE });
        }
        self.whole.key = buf;
        self.whole.on = self.whole.within;
        let length = items.map(|_| self.length_made(index));
        if let Some((last, before)) = self.whole.taken.get_mut(from..).and_then(|t| t.split_last_mut()) {
            before.iter_mut().for_each(|t| t.part = true);
            last.made = length;
        }
        match self.whole.fail {
            _ if self.whole.within => {}
            Some(f) => {
                self.undo_batch(c, undo);
                self.refuse_item(c, ask, w, seat, f, fx);
            }
            None => self.taken_whole(ask, &undo, false, fx),
        }
    }

    /// Notes `kept`, a taken write's answer, under its stream `sid`, its
    /// floor `floor`; `on`, as an item of a batch, once that is taken, with
    /// what `taken` gives the batch's answer.
    #[inline(always)]
    pub(crate) fn noted(&mut self, on: bool, sid: u32, floor: u64, kept: Kept, taken: Taken) {
        if on {
            self.whole.notes.push((sid, floor, kept));
            self.whole.taken.push(taken);
        } else {
            self.streams.note(sid, Side::End, floor, kept, true);
        }
    }

    /// An array's length `n` as an answer gives it, a push's.
    pub(crate) fn length_made(&mut self, n: u64) -> Made {
        self.warm.made.clear();
        put_number(&mut self.warm.made, of_whole(n));
        Made::of(&self.warm.made)
    }

    /// The end of a batch, a merge, a push or a room write taken
    /// (spec/SURFACE.md 5.9): its stream noted once, its kept answer its
    /// last record's, and one answer on its last tail row, given at the
    /// commit: with `listed` a batch's list of its writes, else done with
    /// the last record's version and what it gives, a push's length. `undo` is where the group stood before its
    /// first record.
    fn taken_whole(&mut self, ask: &Ask<'_>, undo: &Undo, listed: bool, fx: &mut Effects) {
        let p = &ask.parts;
        if let Some(&(sid, floor, kept)) = self.whole.notes.last() {
            self.streams.note(sid, Side::End, floor, kept, true);
        }
        let (last, made) = self.whole.taken.last().map_or((Version::ZERO, None), |t| (t.version, t.made));
        if self.tail.pushed() > undo.tail.pushed() {
            let made = if listed { Some(self.tail.keep_list(self.whole.make_list())) } else { made };
            self.tail.reply_last(ask.reply, p.copy, made, fx);
        } else {
            // No record (a remove of nothing with its record's rule off):
            // the answer rests on the log end, as alone.
            let a = Answer { version: Some(last), ..ask.answer(DONE) };
            self.tail.rest(a, self.open.count, false, None, fx);
        }
        judged(fx, Verdict::Taken(last), Some(last), p.number);
    }

    /// A step's write (`step.rs`), as an ask in the slot leader's own
    /// stream: the stream's check, then the judge as a batch's item, with
    /// `ROWLESS` a group's that keeps no rows. Gives whether it was judged:
    /// not when the check answered it.
    pub(crate) fn step_item<const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let Some(seat) = self.admit(ask, w, fx) else { return false };
        self.item::<ROWLESS>(c, ask, w, seat, held, fx);
        true
    }

    /// Judges `w`, an item of a batch or of a step's question, past its
    /// stream's check, which gave `seat`: its key found, then the judge as
    /// a batch's item; with `ROWLESS`, a group's that keeps no rows, with
    /// no key read ([`Group::publish`]).
    pub(crate) fn item<const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        if ROWLESS {
            return self.publish::<true>(ask, w, seat, false, fx);
        }
        let h = self.index.hash(w.change.rows().bytes());
        let found = self.index.first(h);
        if w.ttl != 0 {
            self.judge_one::<true, true, true>(c, ask, w, None, seat, (h, found), false, held, fx);
        } else {
            self.judge_one::<true, false, true>(c, ask, w, None, seat, (h, found), false, held, fx);
        }
    }

    /// Answers `ask`, whose write `w` was a batch's refused item, once the
    /// batch is put back: by `f`, its refusal, as a final refusal of the
    /// ask, or left out. `seat` as its stream's check gave.
    /// The item's key is found again at the log end put back, so a
    /// `conflict` names the row's version as it stands, never one an item
    /// before it gave and the put back took away, and a logged refusal's
    /// tail row names where the key sits now. So does a `fenced`'s fence.
    pub(crate) fn refuse_item(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        f: Fail,
        fx: &mut Effects,
    ) {
        match f {
            Fail::LeftOut => leave_out(ask, seat.mark, fx),
            Fail::Retry => retry(ask.reply, ask.parts.copy, seat.mark, fx),
            Fail::Refused { code } => {
                // A group that keeps no rows has no key to find.
                let none = (Spot::None, Version::ZERO);
                let (spot, current) = if self.keeps_rows { self.named(c, w, seat.slot, code) } else { none };
                self.refuse(ask, w, seat, spot, code, current, fx);
            }
        }
    }

    /// [`Group::refuse_item`] of a client's batch, for its item `n`, which
    /// the answer names (spec/SURFACE.md 5.8 pick 12).
    pub(crate) fn refuse_nth(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        (n, w): (u64, Write<'_>),
        seat: Seat,
        f: Fail,
        fx: &mut Effects,
    ) {
        self.whole.item = Some(Made::place(n));
        self.refuse_item(c, ask, &Write { next: &[], ..w }, seat, f, fx);
        self.whole.item = None;
    }

    /// Where the key of `w`, refused by `code`, sits at the log end as it
    /// stands, and the version its refusal may name: its row's, or a
    /// `fenced`'s fence.
    pub(crate) fn named(&self, c: &Chunks, w: &Write<'_>, slot: u16, code: u8) -> (Spot, Version) {
        let rows = w.change.rows().bytes();
        let h = self.index.hash(rows);
        let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
        let end = end_of(store, h, &KeyWords::pack(rows), self.index.first(h), w.change.ty() == Type::Remove);
        let current = match w.guard {
            Guard::Lock(name, _) if code == FENCED => self.fences.at_end(slot, name).0,
            _ => end.version,
        };
        (spot_of(end.at), current)
    }

    /// Where the group stands before a batch's first item, in slot `slot`.
    pub(crate) fn undo_mark(&self, slot: u16) -> Undo {
        Undo { open: self.open.mark(), slot, seq: self.seq.end(slot), tail: self.tail.mark() }
    }

    /// Puts the group back where `u` was taken, in `u`'s slot: the batch's
    /// records leave the open batch, the slot's sequence goes back, each
    /// log-end fact goes back, last first, the fences the records raised go
    /// back (spec/SURFACE.md 5.16 pick 2), and the tail rows go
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
        self.fences.undo(u.tail.pushed());
        self.tail.undo(u.tail, &mut self.overlay);
        self.open.undo(u.open);
        self.seq.set_end(u.slot, u.seq);
        // A record put back takes the mark it made with it (`step.rs`).
        for w in self.open.watch.iter_mut().filter(|w| w.slot == u.slot && w.moved > u.seq) {
            w.moved = 0;
        }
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
                    self.expiry.put_end(c, row, end);
                }
                Fact::Ending { spot: Spot::Overlay(id), end } => {
                    self.expiry.put_overlay(id, end);
                }
                Fact::Ending { spot: Spot::None, .. } | Fact::Tie { spot: Spot::None, .. } => {}
                Fact::Tie { spot: Spot::Row(row), tie } => {
                    self.ties.put_end(c, row, tie);
                }
                Fact::Tie { spot: Spot::Overlay(id), tie } => {
                    self.ties.put_overlay(id, tie);
                }
            }
        }
    }
}
