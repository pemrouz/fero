//! The judge (DESIGN 2.5; the leader-path page's E2 and E4): each ask
//! judged at the log end, in `writer-judging.7`'s order.
//!
//! **Warming.** [`Input::Asks`](crate::Input::Asks) hands a step's asks at
//! once. Before any is judged, their keys are hashed, each table given room
//! for the step's keys, each key counted once, then their first key index
//! entries found, then both cache lines of the places found touched, each
//! pass over all the asks before the next, so their cache misses overlap
//! (DESIGN 0 pick 3, 5.6). The find each warming makes is the ask's one
//! probe of the key index: the judge goes on from where it stopped
//! (`end.rs`, CP3).
//!
//! **The order**, for each ask in turn:
//! 1. the stream: an ask at or below its stream's mark at the log end is
//!    a repeat, answered from its kept answer and never judged again
//!    (`stream-numbers.4`, `.7`, `.8`); then, since stage L, one of a
//!    session that lapsed (`client-sessions.5`, `lapse.rs`): the first of a
//!    session fed and not yet ended ends it, a refusal `lapsed` logged on a
//!    first send too, and each later one is refused `lapsed` with no
//!    record, resting on the log end (`client-sessions.9`); then one whose
//!    number before is above the mark is refused `gap` at once
//!    (`stream-numbers.6`);
//! 2. what slice 1 leaves out, refused at once with [`LEFT_OUT`]: a count
//!    of items not 1, a bit 6 that does not match the stream's bit 63, a
//!    guard past `version`, an insert or an order step, a write that would
//!    nest past 60, whatever its path names; then a path that names
//!    `__proto__`, refused `bad-key` from the path alone (`shape-rule.2`,
//!    V5-59), a final refusal; then a field path naming one of the other
//!    eleven names a JavaScript value inherits, left out too. A left-out
//!    ask changes nothing, not even the mark;
//! 3. the shape checks: a field write whose path steps below bytes by a
//!    name that is not an index or `length` at the log end is refused
//!    `bad-shape` (`shape-rule.3`, V5-50); then `shape-rule.2`'s walk of a
//!    field write's or remove's parents at the log end (V5-59; `shape.rs`):
//!    a write below a text, a number or null, or an array stepped by a
//!    name, `length` or an index past its end, is refused `bad-shape`, a
//!    remove of an array's own item or `length` `sparse-hole`; then a field
//!    write to a row not there at the log end is refused `absent-row`
//!    (`judged-writes.6`);
//! 4. the version guard against the log-end version, else (0, 0)
//!    (`judged-writes.1`); a failed one is refused `conflict` with the
//!    version the row holds;
//! 5. a remove of nothing: a record with no change, answered done with the
//!    row's version as it stands (`judged-writes.4`);
//! 6. the take: the record into the open batch, the log-end facts set on
//!    the place, or in the overlay for a key with no place, the mark
//!    raised and the answer kept.
//!
//! A call comes by its own input and goes through step 1 here, the same
//! code and the same markers as a write ([`Group::stream`]); its take is in
//! `calls.rs`. No table of running calls is built in slice 1, so a copy of
//! a taken call is a repeat like any other (DESIGN 2.5 step 1). Past step
//! 1, an ask behind a live run of its writer's call to its partition is
//! refused `retry` (`run_stream.rs`; DESIGN 2.5 step 4).
//!
//! **Marks** (the deriver's design, 2.9; stage M). A deriver's marked
//! write, bit 6 on a stream with bit 63, is judged as any write; its
//! record carries bit 6, which `wire`'s writer sets from the stream. A
//! **bare mark**, an item with no change, only an output slot, takes its
//! own path: its slot from the item, not from a key; the stream checks of
//! step 1; then its take, a record of its own, kind 2 (`srchi-marks.12`).
//! It has no key, so the warming passes over it: one stream-table probe,
//! no key index probe. A bare mark to a slot the group's resource does not
//! have, or past the 4,096 `wire` reads, is left out before its stream is
//! found; one to a slot outside the run the group's log holds open is
//! `moved` at once, as a write is (`slot-table.1`).
//!
//! **A final refusal** (`client-sessions.7`: `conflict`, `absent-row`,
//! `bad-shape`, and since V5-59 `bad-key` and `sparse-hole`; and since stage L `lapsed`, whose first refusal of a
//! session is that session's end and is logged on a first send too, as
//! step 1 says): a first send's leaves no
//! record, and its answer rests on the log end it was judged on (DESIGN
//! 2.5): the open batch if it holds records, else the newest batch not yet
//! committed, else it goes at once; a resend's is logged as an outcome
//! record. A deriver's marked write refused on the row is logged on every
//! copy, its first send too, so it raises the mark (`srchi-marks.6`; the
//! deriver's design, 2.9). A `skipped` rests the same way. Each record
//! taken pushes a tail row, whose answer waits for its batch's commit
//! (`tail.rs`), and its kept answer names that batch until the commit
//! names its entry. A repeat whose kept answer has not committed waits on
//! it (`stream-numbers.8`).
use rule::rule;
use wire::answer::LAPSED;
use wire::ask::{check_mark, AskParts, Guard, Item, Write};
use wire::change::{Steps, Type};
use wire::edit::{leaf_at, names_inherited_but_proto, names_proto, shape_at, FieldPath, Shape};
use wire::num::ix;
use wire::record::{Numbers, Outcome};
use wire::value::{depth, BYTES, DEPTH_MAX};
use wire::{Refused, Version};

use crate::batch::{Fit, Put, Written, RECORD_MOST, ROOM_MOST};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::end::{after, end_of, may_hold, At, Store, Warmed};
use crate::group::Group;
use crate::index::Id;
use crate::input::{Ask, Held};
use crate::lapse::Lapse;
use crate::lead::MOVED;
use crate::place::{KeyWords, INLINE};
use crate::run_stream::RETRY;
use crate::streams::{committed, Kept, Side};
use crate::tail::{Kind, Row, Spot, BATCH};
#[cfg(feature = "tally")]
use crate::tally::size;

/// The code the judge refuses what slice 1 leaves out with. It is no code
/// of SHAPES 11.7 and never ships: their names are owed to the slice's
/// page, and a name users read is the owner's (the kernel's design, 7.3
/// item 6).
pub const LEFT_OUT: u8 = 255;

/// SHAPES 11.7's `forbidden` (21): an ask from outside that names a slot
/// leader's own stream, a write or a call, the link's refusal name since
/// slice 1b's H6 (spec/SHELL.md 2.2, "As built at H6"; 2.14), where it was
/// [`LEFT_OUT`] (the kernel's design, 2.5).
pub const FORBIDDEN: u8 = 21;

/// Done (SHAPES 11.7: 0).
const DONE: u8 = 0;
/// `bad-key` (3): since V5-59, a path that names `__proto__`
/// (`shape-rule.2`).
pub const BAD_KEY: u8 = 3;
/// `bad-shape`: since V5-50, a field write below bytes by a name
/// (`shape-rule.3`); since V5-59, one below a text, a number or null, or an
/// array stepped by a name, `length` or an index past its end
/// (`shape-rule.2`).
pub const BAD_SHAPE: u8 = 5;
/// `sparse-hole` (17): since V5-59, a remove of an array's own item or its
/// `length` (`shape-rule.2`).
pub const SPARSE_HOLE: u8 = 17;
/// `absent-row`.
pub const ABSENT_ROW: u8 = 15;
/// `conflict`.
pub const CONFLICT: u8 = 50;
/// `gap`.
pub const GAP: u8 = 144;
/// `too-large`: since the leader's seal at 1 MiB, a write more than any
/// batch takes in (`links.4`; SHAPES 11.7 and question 27).
pub const TOO_LARGE: u8 = 11;

/// Counts one event in the group's tally, when it is built.
macro_rules! count {
    ($g:expr, $field:ident) => {
        #[cfg(feature = "tally")]
        {
            $g.tally.$field += 1;
        }
    };
}
pub(crate) use count;

/// What the stream check reads of an ask, a write's or a call's: who its
/// answer goes back to, its copy number, and its numbers (SHAPES 7.5
/// fields 5, 6, 8 and 10). `call`: the ask is a call, so an answer of its
/// own that rests on a batch is a call's copy's (DESIGN 2.7).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sent {
    pub(crate) reply: Reply,
    pub(crate) copy: u64,
    pub(crate) stream: u64,
    pub(crate) number: u64,
    pub(crate) floor: u64,
    pub(crate) before: u64,
    pub(crate) call: bool,
}

impl Sent {
    /// An answer to the ask.
    fn answer(&self, code: u8, version: Option<Version>, current: Option<Version>, skipped: bool) -> Answer {
        Answer { reply: self.reply, copy: self.copy, code, version, current, skipped, server: None }
    }

    /// An answer that goes at once, with no record and no change to the
    /// log end: `gap`, or `moved` for a slot the group's log does not hold
    /// open.
    fn at_once(&self, code: u8, fx: &mut Effects) {
        fx.answers.push(self.answer(code, None, None, false));
    }
}

/// The warming's room, reused step after step.
#[derive(Debug, Default)]
pub(crate) struct Warm {
    /// Each ask's key hash, in order.
    hashes: alloc::vec::Vec<u32>,
    /// Room for the key index to sort the step's asks by hash, when their
    /// count alone would grow a table (`Index::reserve`).
    order: alloc::vec::Vec<u64>,
    /// Each ask's first key index entry of that hash, with where a find
    /// goes on past it, or its hole.
    found: alloc::vec::Vec<Warmed>,
    /// In a step with a bare mark, the place among the step's asks of
    /// each ask with a key, in order; filled only in such a step.
    keyed: alloc::vec::Vec<u32>,
    /// What touching the places read, kept so the reads stay.
    touched: u64,
}

impl Warm {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.hashes) + cap(&self.order) + cap(&self.found) + cap(&self.keyed)
    }
}

impl Group {
    /// E2, E4: warms the asks, then judges each in order. `own`: they are
    /// a hand-in's writes, the only asks judged in the slot leader's own
    /// stream; an ask from outside that names it is left out before the
    /// stream check (`hand.rs`; DESIGN 2.5).
    pub(crate) fn asks(&mut self, c: &mut Chunks, asks: &[Ask<'_>], own: bool, held: &dyn Held, fx: &mut Effects) {
        self.warm(c, asks);
        // The warming's lists hold the asks with a key; `k` counts them.
        let mut k = 0u32;
        for (i, ask) in (0u32..).zip(asks) {
            // The cap (`links.4`'s batch half; spec/SHELL.md 2.6, "Before
            // H4c's switch"), before anything of the ask is judged: one that
            // does not fit what is left of a batch that holds records stops
            // the step, to be stepped again once the batch is sealed, or is
            // refused `retry` while the batch before waits for its place. A
            // hand-in's writes were reckoned together (`hand.rs`), so only
            // one that could never fit is told here.
            let fit = self.fit(most(ask));
            // The sketch: a slot held for one step takes no one else's write meanwhile.
            if !own
                && self.sketch.hold.is_some()
                && key_of(ask).and_then(|k| wire::Reader::new(k).steps().ok()?.slot(4095)) == self.sketch.hold
            {
                fx.answers.push(answer(ask, RETRY, None, None, false));
                judged(fx, Verdict::Retry, None, 0);
                k += 1;
                continue;
            }
            if !own {
                match fit {
                    Fit::Full => {
                        fx.full = Some(i);
                        return;
                    }
                    Fit::Wait => {
                        fx.answers.push(answer(ask, RETRY, None, None, false));
                        judged(fx, Verdict::Retry, None, 0);
                        k += u32::from(key_of(ask).is_some());
                        continue;
                    }
                    Fit::Fits | Fit::Never => {}
                }
            }
            // The own stream is a hand-in's alone: an ask from outside that
            // names it, a write or a bare mark, is left out before anything
            // of the stream is read.
            let outside = ask.parts.stream == crate::hand::OWN && !own;
            match &ask.parts.item {
                Item::Write(w) => {
                    if outside {
                        crate::hand::leave_out_own(ask.reply, ask.parts.copy, fx);
                    } else {
                        self.judge(c, ask, w, k, own, fit == Fit::Never, held, fx);
                    }
                    k += 1;
                }
                Item::Mark(_) if outside => crate::hand::leave_out_own(ask.reply, ask.parts.copy, fx),
                Item::Mark(slot) => self.bare(ask, *slot, fx),
            }
        }
    }

    /// The passes of the warming.
    fn warm(&mut self, c: &Chunks, asks: &[Ask<'_>]) {
        let Group { index, warm, .. } = self;
        warm.hashes.clear();
        warm.found.clear();
        // A bare mark has no key: it is not hashed, given room, found or
        // touched.
        for key in asks.iter().filter_map(key_of) {
            warm.hashes.push(index.hash(key));
        }
        let all = warm.hashes.len() == asks.len();
        if !all {
            warm.keyed.clear();
            warm.keyed.extend((0u32..).zip(asks).filter_map(|(i, a)| key_of(a).map(|_| i)));
        }
        let at = &warm.keyed;
        index.reserve(&warm.hashes, &mut warm.order, |i, j| keyed(asks, all, at, i) == keyed(asks, all, at, j));
        for &h in &warm.hashes {
            warm.found.push(index.first(h));
        }
        let mut acc = 0;
        for f in &warm.found {
            if let Ok((Id::Row(r), _)) = *f {
                let p = c.place(r);
                acc ^= p.word(4) ^ p.word(15);
            }
        }
        warm.touched ^= acc;
    }

    /// The stream check, the first step for a write and for a call alike
    /// (DESIGN 2.5 steps 2 and 3): `rows` is the ask's row key, a write's
    /// change's or a call's path's. An ask at or below its stream's mark is
    /// a repeat, and one whose number before is above the mark is refused
    /// `gap`; each is answered here, and the check gives nothing. For an
    /// ask past both it gives the slot, the stream's number in the stream
    /// table and its mark.
    pub(crate) fn stream(&mut self, rows: &Steps<'_>, s: &Sent, fx: &mut Effects) -> Option<(u16, u32, u64)> {
        let mask = u16::try_from(self.opts.slots - 1).expect("kernel: at most 65,536 slots");
        // The slot from the partition's step alone. Off, from the whole row
        // key, so two rows of one partition may part.
        let slot =
            rule!("record-key.1", rows.slot(mask).unwrap_or_default(), off = wire::slot::slot_of(rows.bytes(), mask));
        // `slot-table.1`: a group takes a write, and a call, only for a slot
        // its log holds open; any other is `moved`, at once, with no record,
        // naming no server, before its stream is found. No switch: a unit
        // test holds it (DESIGN 4.3), and Node routes by the layout, so in
        // slice 1 none comes (server/DESIGN.md 2.4).
        let (first, count) = self.opts.held;
        if u32::from(slot).wrapping_sub(first) >= count {
            s.at_once(MOVED, fx);
            judged(fx, Verdict::Moved, None, 0);
            return None;
        }
        let sid = self.streams.find(slot, s.stream);
        touch!(self.tally, streams, 0);
        let mark = self.streams.mark(sid);
        // A repeat is never judged again. Off, it is judged as new.
        if rule!("stream-numbers.7", s.number <= mark, off = false) {
            self.repeat(s, sid, mark, fx);
            return None;
        }
        // A session's lapse (V5-54; DESIGN 6, stage L), after the repeat
        // check and before the gap check, so the old session's numbers
        // never meet `gap`. Off, a fed or ended session's attempt goes on
        // as before V5-54 (`client-sessions.5`'s kernel half).
        match rule!("client-sessions.5", self.lapses.of(s.stream), off = Lapse::No) {
            Lapse::No => {}
            Lapse::Ended => {
                self.lapsed(s, fx);
                judged(fx, Verdict::Refused(LAPSED), None, mark);
                return None;
            }
            Lapse::Fed => {
                self.end_session(rows, s, slot, sid, mark, fx);
                return None;
            }
        }
        // A number before above the mark: a number between is missing.
        // Off, no gap check.
        if rule!("stream-numbers.6", s.before > mark, off = false) {
            count!(self, gaps);
            s.at_once(GAP, fx);
            judged(fx, Verdict::Gap, None, mark);
            return None;
        }
        Some((slot, sid, mark))
    }

    /// An attempt of a session ended at the log end: `lapsed`, with no
    /// record, its answer resting on the log end as a first send's final
    /// refusal's does, so it never goes before the end has committed. Off,
    /// it goes at once (`client-sessions.9`).
    fn lapsed(&mut self, s: &Sent, fx: &mut Effects) {
        let a = s.answer(LAPSED, None, None, false);
        if rule!("client-sessions.9", true, off = false) {
            self.tail.rest(a, self.open.count, s.call, fx);
        } else {
            fx.answers.push(a);
        }
    }

    /// The first attempt past its repeats of a fed session the log end has
    /// not ended: it ends the session in the group's log (L1's pick 4). Its
    /// record is the refusal outcome with code 60 and the attempt's
    /// numbers, logged on a first send too. It raises no mark and keeps no
    /// answer (L1's pick 5). Its answer, `lapsed`, waits for the record's
    /// commit, as a logged refusal's does; a call's waits as an answer to
    /// a copy of a call.
    fn end_session(&mut self, rows: &Steps<'_>, s: &Sent, slot: u16, sid: u32, mark: u64, fx: &mut Effects) {
        let n = Numbers { stream: s.stream, number: s.number, floor: s.floor };
        let w = self.open.put(&mut self.seq, slot, &n, Put::Outcome(rows, Outcome::Refusal(LAPSED)));
        touch!(self.tally, seqs, 8);
        self.lapses.ended_at_end(s.stream);
        let row = Row {
            seq: w.seq,
            number: n.number,
            floor: n.floor,
            sid,
            slot,
            kind: Kind::Refusal(LAPSED),
            spot: Spot::None,
            path: w.path,
            value: w.value,
            version: Version::ZERO,
            reply: None,
        };
        let stand = self.tail.stand();
        self.tail.push(row, s.reply, s.copy, fx);
        // A call's: an answer to a copy of a call, `unknown` at a drop, as
        // every other such answer is (2.7's table).
        if s.call {
            self.tail.hand(stand, 0);
        }
        // The mark as it stands: the end raises none.
        judged(fx, Verdict::Refused(LAPSED), Some(version_of(w.seq)), mark);
    }

    /// Judges `ask`, whose item is the write `w`, the `k`th of the step's
    /// asks with a key. `own`: it is a hand-in's write, which the check
    /// for a live run passes over (`run_stream.rs`). `never`: it is more
    /// than any batch takes in, so it is refused `too-large` (`links.4`).
    #[allow(clippy::too_many_arguments)]
    fn judge(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        k: u32,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        // The sketch: another writer's op becomes a plain set of its result.
        let worked = if own { None } else { self.worked(c, w, held) };
        if let Some((_, v, false)) = &worked {
            // Its answer carries the result, as a hand-in's does.
            self.op_note(ask.reply.link, ask.reply.ask, 0, v.clone());
        }
        let mut op_keys = wire::value::Keys::default();
        let w = &match &worked {
            None => *w,
            Some((_, _, true)) => {
                let never = Version::new(wire::version::EPOCH_MAX, wire::version::SEQ_MAX);
                Write { guard: Guard::Version(never.expect("sketch: a version")), ..*w }
            }
            Some((bytes, _, false)) => {
                let change = wire::Reader::new(bytes).change(Type::Update, false, &mut op_keys);
                Write { change: change.expect("sketch: an op's change reads"), ..*w }
            }
        };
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
        let Some((slot, sid, mark)) = self.stream(&ch.rows(), &sent, fx) else { return };
        if self.behind(|| ch.rows(), &sent, own, mark, fx) {
            return;
        }
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        // What slice 1 leaves out by anything but a name of the path: left
        // out whatever the path names, so it changes nothing, not even the
        // mark (DESIGN 2.5, as corrected at SR2b's review).
        if left_out(p, w) {
            leave_out(ask, mark, fx);
            return;
        }
        // `shape-rule.2` (DESIGN 2.5, V5-59), one site for its three names:
        // `bad-key` here, from the path alone, just before the other
        // inherited names are left out; `bad-shape` and `sparse-hole` by
        // the walk of the write's parents at the log end, after
        // `shape-rule.3`. Each is a final refusal, logged on a resend. Off,
        // the write or remove is taken, and the apply's fold does what
        // `wire`'s edits do.
        let shape = rule!("shape-rule.2", true, off = false);
        if shape && names_proto(ch.path()) {
            self.refuse(ask, w, slot, sid, &numbers, Spot::None, BAD_KEY, Version::ZERO, mark, fx);
            return;
        }
        if names_inherited_but_proto(ch.path()) {
            leave_out(ask, mark, fx);
            return;
        }
        let remove = ch.ty() == Type::Remove;
        let whole = ch.path().left() == 0;
        let key = KeyWords::pack(ch.rows().bytes());
        let h = self.warm.hashes[ix(k)];
        touch!(self.tally, index, 0);
        let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
        let end = end_of(store, h, &key, self.warm.found[ix(k)], remove);
        #[cfg(feature = "tally")]
        {
            if end.differs {
                self.tally.end_differs += 1;
            }
            if matches!(end.at, At::Overlay(_)) {
                self.tally.overlay_only += 1;
            }
        }
        // More than any batch takes in: refused `too-large`, a final
        // refusal, logged on a resend (spec/SHELL.md 2.6, "Before H4c's
        // switch"; SHAPES question 27).
        if never {
            self.too_large(ask, w, slot, sid, &numbers, spot_of(end.at), mark, fx);
            return;
        }
        // A field write or remove read at the log end, one value for both
        // rules (2.5): `shape-rule.3` first, a write whose path steps below
        // bytes by a name that is not an index or `length`, refused
        // `bad-shape` (V5-50); then `shape-rule.2`'s kinds on the path.
        if !whole && end.here {
            if let Some(code) = self.end_refusal(c, end.at, ch.path(), remove, shape, held) {
                self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), code, end.version, mark, fx);
                return;
            }
        }
        // The shape check, before the guard: a field write to a row not
        // there. Off, the field write is taken.
        if rule!("judged-writes.6", !whole && !remove && !end.here, off = false) {
            count!(self, absent);
            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), ABSENT_ROW, end.version, mark, fx);
            return;
        }
        if let Guard::Version(g) = w.guard {
            if g == Version::ZERO && end.version == Version::ZERO {
                count!(self, never_written);
            }
            // The guard is tested at the log end. Off, every guard passes.
            if rule!("judged-writes.1", g != end.version, off = false) {
                count!(self, conflicts);
                self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
                return;
            }
        }
        // The sketch's other guards, at the log end.
        if !matches!(w.guard, Guard::None | Guard::Version(_)) && !self.guard_holds(c, &end, w, held) {
            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
            return;
        }
        if remove && !end.here {
            count!(self, nothing);
            self.nothing(ask, w, slot, sid, &numbers, spot_of(end.at), end.version, mark, fx);
            return;
        }
        let w = self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch));
        touch!(self.tally, seqs, 8);
        self.sketch.moved(slot, w.seq);
        let v = version_of(w.seq);
        let mut spot = spot_of(end.at);
        let holds = ch.holds(BYTES);
        // Whether bytes may sit in the key's records past its applied
        // version (`bp`, 2.3, 2.5).
        if let Some((ve, here)) = after(end.here, whole, remove, v) {
            match end.at {
                At::Row(r) => {
                    let p = c.place_mut(r);
                    let settled = p.end() == p.applied();
                    let bytes = may_hold(p.bytes_applied(), p.bytes_pending(), settled, holds);
                    p.set_end(ve, here);
                    p.set_bytes_pending(bytes);
                    // Word 1 and word 4 (DESIGN 2.3).
                    touch!(self.tally, places, 16);
                }
                At::Overlay(o) => {
                    let bytes = may_hold(false, self.overlay.bytes(o), false, holds);
                    self.overlay.set_end(o, ve, here);
                    self.overlay.set_bytes(o, bytes);
                    touch!(self.tally, overlay, 0);
                }
                At::Hole(hole) => {
                    let id = self.overlay.put(key.key(), h, ve, here);
                    self.sketch.part(key.key());
                    self.overlay.set_bytes(id, holds);
                    self.index.put(hole, Id::Overlay(id));
                    spot = Spot::Overlay(id);
                    touch!(self.tally, overlay, 0);
                    touch!(self.tally, index, 0);
                }
            }
        }
        let at = self.tail.open_mark();
        let kept = Kept::new(p.number, DONE, false, Some(v), None, at);
        self.streams.note(sid, Side::End, p.floor, kept, true);
        // The mark and the kept answer.
        touch!(self.tally, streams, 8 + size::<Kept>());
        let kind = if remove { Kind::Remove } else { Kind::Update(holds) };
        self.keep(ask, slot, sid, &numbers, kind, spot, w, v, fx);
        judged(fx, Verdict::Taken(v), Some(v), p.number);
    }

    /// Pushes the tail row of a record just taken, whose answer names
    /// `version`, and holds the overlay entry it names.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &mut self,
        ask: &Ask<'_>,
        slot: u16,
        sid: u32,
        n: &Numbers,
        kind: Kind,
        spot: Spot,
        w: Written,
        version: Version,
        fx: &mut Effects,
    ) {
        if let Spot::Overlay(o) = spot {
            self.overlay.hold(o);
        }
        let row = Row {
            seq: w.seq,
            number: n.number,
            floor: n.floor,
            sid,
            slot,
            kind,
            spot,
            path: w.path,
            value: w.value,
            version,
            reply: None,
        };
        self.tail.push(row, ask.reply, ask.parts.copy, fx);
    }

    /// An ask at or below its stream's mark: its kept answer once that has
    /// committed, or `skipped` once it is not kept. A copy of a taken call
    /// comes here too: its kept answer is the take record's `skipped`.
    fn repeat(&mut self, s: &Sent, sid: u32, mark: u64, fx: &mut Effects) {
        count!(self, repeats);
        match self.streams.kept(sid, Side::End, s.number) {
            Some(k) => {
                let commit = self.tail.commit;
                if k.at & BATCH != 0 || k.at > commit {
                    count!(self, repeats_tail);
                }
                let a = s.answer(k.code, k.version(), k.current(), k.skipped);
                if committed(&k, commit) {
                    fx.answers.push(a);
                } else {
                    self.tail.hold(a, k.at, s.call);
                }
            }
            None => self.tail.rest(s.answer(DONE, None, None, true), self.open.count, s.call, fx),
        }
        judged(fx, Verdict::Repeat, None, mark);
    }

    /// A final refusal by `code` of `ask`, whose item is the write `w`;
    /// `current` is the row's log-end version, which a `conflict` names. A
    /// first send's leaves no record; a resend's is logged, and so is a
    /// deriver's marked write's on any copy (`srchi-marks.6`).
    #[allow(clippy::too_many_arguments)]
    fn refuse(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        slot: u16,
        sid: u32,
        n: &Numbers,
        spot: Spot,
        code: u8,
        current: Version,
        mark: u64,
        fx: &mut Effects,
    ) {
        let current = (code == CONFLICT).then_some(current);
        let verdict = match current {
            Some(v) => Verdict::Conflict(v),
            None => Verdict::Refused(code),
        };
        // A deriver's marked write refused on the row is logged on every
        // copy, the first included, so its mark commits with the refusal
        // (`left_out` let through a bit 6 only on a bit-63 stream). Off, it
        // is logged as a plain refusal. Any other first send's refusal is
        // left out of the log. Off, every refusal is logged.
        let logged = rule!("srchi-marks.6", w.marked, off = false)
            || rule!("client-sessions.7", ask.parts.copy != 0, off = true);
        if !logged {
            self.rest(answer(ask, code, None, current, false), fx);
            judged(fx, verdict, None, mark);
            return;
        }
        let rows = w.change.rows();
        let w = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Refusal(code)));
        touch!(self.tally, seqs, 8);
        let kept = Kept::new(n.number, code, false, None, current, self.tail.open_mark());
        self.streams.note(sid, Side::End, n.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, n, Kind::Refusal(code), spot, w, current.unwrap_or(Version::ZERO), fx);
        judged(fx, verdict, Some(version_of(w.seq)), n.number);
    }

    /// A write more than any batch takes in, `ask`'s `w`: refused
    /// `too-large` as any final refusal is, its resend's record the row
    /// steps alone. One whose row steps alone could never fit an empty
    /// batch either is not logged, on a resend too: it is answered as a
    /// first send's is, and a resend is refused again (spec/SHELL.md 2.6,
    /// "Before H4c's switch").
    #[allow(clippy::too_many_arguments)]
    #[cold]
    fn too_large(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        slot: u16,
        sid: u32,
        n: &Numbers,
        spot: Spot,
        mark: u64,
        fx: &mut Effects,
    ) {
        if RECORD_MOST + wire::num::len64(w.change.rows().bytes()) > ROOM_MOST {
            self.rest(answer(ask, TOO_LARGE, None, None, false), fx);
            judged(fx, Verdict::Refused(TOO_LARGE), None, mark);
            return;
        }
        self.refuse(ask, w, slot, sid, n, spot, TOO_LARGE, Version::ZERO, mark, fx);
    }

    /// A remove of a row not there at the log end, `ask`'s write `w`: a
    /// record with no change, answered done with the row's version as it
    /// stands. Off, nothing is logged, and the answer rests on the log end
    /// (plant G2).
    #[allow(clippy::too_many_arguments)]
    fn nothing(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        slot: u16,
        sid: u32,
        n: &Numbers,
        spot: Spot,
        v: Version,
        mark: u64,
        fx: &mut Effects,
    ) {
        // Without the switch the block always runs, so the first value is
        // never read.
        #[allow(unused_assignments)]
        let mut logged = false;
        rule!("judged-writes.4", {
            logged = true;
        });
        if !logged {
            self.rest(answer(ask, DONE, Some(v), None, false), fx);
            judged(fx, Verdict::Nothing(v), None, mark);
            return;
        }
        let rows = w.change.rows();
        let w = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Nothing));
        touch!(self.tally, seqs, 8);
        let at = self.tail.open_mark();
        let kept = Kept::new(n.number, DONE, false, Some(v), None, at);
        self.streams.note(sid, Side::End, n.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, n, Kind::Nothing, spot, w, v, fx);
        judged(fx, Verdict::Nothing(v), Some(version_of(w.seq)), n.number);
    }

    /// A deriver's bare mark for output slot `slot` (`srchi-marks.12`; the
    /// deriver's design, 2.5 and 2.9): a mark with no change. It is judged
    /// by a write's take rule on its stream and taken as a record of its
    /// own, kind 2, with its slot and no key, so its mark commits with it.
    /// Its answer is done with no version.
    fn bare(&mut self, ask: &Ask<'_>, slot: u16, fx: &mut Effects) {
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
        // A slot the group's resource does not have, or one past the 4,096
        // a record's slot holds, is left out before the stream table, so
        // no stream is made (the deriver's design, 2.9).
        if u32::from(slot) >= self.opts.bare_slots() {
            leave_out(ask, 0, fx);
            return;
        }
        // `slot-table.1`, as for a write: a bare mark for a slot outside
        // the run the group's log holds open is `moved`, at once, with no
        // record, before its stream is found. No switch, as the write's.
        let (first, count) = self.opts.held;
        if u32::from(slot).wrapping_sub(first) >= count {
            sent.at_once(MOVED, fx);
            judged(fx, Verdict::Moved, None, 0);
            return;
        }
        let sid = self.streams.find(slot, p.stream);
        touch!(self.tally, streams, 0);
        let mark = self.streams.mark(sid);
        // A repeat is never judged again. Off, it is judged as new.
        if rule!("stream-numbers.7", p.number <= mark, off = false) {
            self.repeat(&sent, sid, mark, fx);
            return;
        }
        // A number before above the mark: a number between is missing.
        // Off, no gap check.
        if rule!("stream-numbers.6", p.before > mark, off = false) {
            count!(self, gaps);
            sent.at_once(GAP, fx);
            judged(fx, Verdict::Gap, None, mark);
            return;
        }
        // One item an ask, and a bare mark is always marked, so its stream
        // must be a deriver reader's, bit 63 set (`check_mark`).
        if p.count != 1 || check_mark(p.stream, true).is_err() {
            leave_out(ask, mark, fx);
            return;
        }
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        let kept = Kept::new(p.number, DONE, false, None, None, self.tail.open_mark());
        // The mark lands in a record of its own, so it commits with that
        // record. Off, the log end's mark is raised and no record is put.
        if !rule!("srchi-marks.12", true, off = false) {
            self.streams.note(sid, Side::End, p.floor, kept, true);
            self.rest(answer(ask, DONE, None, None, false), fx);
            judged(fx, Verdict::Taken(Version::ZERO), None, p.number);
            return;
        }
        let w = self.open.put(&mut self.seq, slot, &numbers, Put::Mark(slot));
        touch!(self.tally, seqs, 8);
        let v = version_of(w.seq);
        self.streams.note(sid, Side::End, p.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, &numbers, Kind::Mark, Spot::None, w, Version::ZERO, fx);
        judged(fx, Verdict::Taken(v), Some(v), p.number);
    }

    /// Sends a write's answer, or a bare mark's, that rests on the log end
    /// it was judged on (DESIGN 2.5): the open batch if it holds records,
    /// else the newest batch not yet committed, else it goes at once.
    fn rest(&mut self, a: Answer, fx: &mut Effects) {
        self.tail.rest(a, self.open.count, false, fx);
    }
}

/// Where a record's key sits for its tail row.
fn spot_of(at: At) -> Spot {
    match at {
        At::Row(r) => Spot::Row(r),
        At::Overlay(o) => Spot::Overlay(o),
        At::Hole(_) => Spot::None,
    }
}

/// The bytes of an ask's row key: its write's row steps. A bare mark has
/// none.
/// The most bytes `a` can add to the open batch (`links.4`): a record's
/// most past its body, and the bytes it copies, a write's change or a
/// bare mark's slot.
fn most(a: &Ask<'_>) -> u64 {
    match &a.parts.item {
        Item::Write(w) => RECORD_MOST + wire::num::len64(w.change.bytes()),
        Item::Mark(_) => RECORD_MOST + 2,
    }
}

fn key_of<'a>(a: &Ask<'a>) -> Option<&'a [u8]> {
    match &a.parts.item {
        Item::Write(w) => Some(w.change.rows().bytes()),
        Item::Mark(_) => None,
    }
}

/// The `i`th key of a step's asks, counting only the asks with a key:
/// the `i`th ask's when `all` of them have one, else the ask at `at`'s
/// `i`th place.
fn keyed<'a>(asks: &[Ask<'a>], all: bool, at: &[u32], i: u32) -> &'a [u8] {
    let place = if all { i } else { at[ix(i)] };
    key_of(&asks[ix(place)]).unwrap_or_default()
}

/// Whether slice 1 leaves out `p`'s write `w` by anything but a name of
/// its path: the judge refuses it by [`LEFT_OUT`] before it looks at the
/// path's names or the row, so `bad-key` never wins over it (DESIGN 2.5).
/// A path naming one of the other eleven inherited names is left out
/// after `bad-key`, by the caller. A deriver's marked write is judged as
/// any write, but a bit 6 that does not match the stream's bit 63 is left
/// out, as the whole ask's read refuses it (`check_mark`): the record
/// writers set bit 6 from the stream (the deriver's design, 2.9).
fn left_out(p: &AskParts<'_>, w: &Write<'_>) -> bool {
    let ch = &w.change;
    if p.count != 1
        || check_mark(p.stream, w.marked).is_err()
        || !matches!(w.guard, Guard::None | Guard::Version(_) | Guard::Equals(_) | Guard::Absent | Guard::Present)
    {
        return true;
    }
    if ch.ty() == Type::Insert || ch.at().is_some() {
        return true;
    }
    let Some(value) = ch.value() else { return false };
    // A whole-row value read strictly nests 60 deep at most; a field write
    // adds an object for each step of its path.
    let steps = ch.path().left();
    steps > 0 && depth(value).map_or(true, |d| steps.saturating_add(u64::from(d)) > u64::from(DEPTH_MAX))
}

impl Group {
    /// What `shape-rule.3` and `shape-rule.2` refuse of a field write
    /// (or, with `remove`, a field remove) at `path` on a key there at the
    /// log end, found at `at`, read on one value (DESIGN 2.5, "How the
    /// judge reads the log end for `shape-rule.2`" and its correction):
    /// `bad-shape` for a write that steps below bytes by a name that is not
    /// an index or `length`, which `wire`'s edits refuse (`Inherited`) and
    /// `data` 5 does not (`shape-rule.3`, V5-50, judged first); then, with
    /// `shape` on, `bad-shape` or `sparse-hole` by the kinds of the path's
    /// parents (`shape-rule.2`, V5-59). A place at its applied version is
    /// read in place, its applied value being its log end; a key past it,
    /// a place or a key in the overlay, by the walk's fold of its records
    /// in the tail (`shape.rs`), whose bytes sit in the open batch or in a
    /// batch the caller holds sealed and not yet applied, given by `held`.
    /// `shape-rule.3` reads only where bytes may sit: `ba` for a place at
    /// its applied version, `bp` or the overlay's flag past it. So the
    /// judge refuses exactly what the log end refuses (V5-48).
    fn end_refusal<'s>(
        &mut self,
        c: &Chunks,
        at: At,
        path: impl FieldPath<'s>,
        remove: bool,
        shape: bool,
        held: &dyn Held,
    ) -> Option<u8> {
        let Group { ends, big, overlay, tail, open, .. } = self;
        let mut room = [0; ix(INLINE)];
        // The value at the log end, read when a rule needs it, and whether
        // bytes may sit in it.
        let (value, bytes) = match at {
            At::Row(r) => {
                let p = c.place(r);
                let applied = p.here_applied().then(|| p.value_in(big, &mut room));
                if p.end() == p.applied() {
                    (applied, p.bytes_applied())
                } else if shape || p.bytes_pending() {
                    (ends.fold(Spot::Row(r), applied, tail, overlay, &open.bytes, held), p.bytes_pending())
                } else {
                    (None, false)
                }
            }
            At::Overlay(o) => {
                let bytes = overlay.bytes(o);
                if shape || bytes {
                    (ends.fold(Spot::Overlay(o), None, tail, overlay, &open.bytes, held), bytes)
                } else {
                    (None, false)
                }
            }
            At::Hole(_) => (None, false),
        };
        let value = value?;
        // Off, the field write is taken, and the apply's fold refuses it
        // and changes nothing.
        if rule!(
            "shape-rule.3",
            !remove && bytes && matches!(leaf_at(value, path), Err(Refused::Inherited)),
            off = false
        ) {
            return Some(BAD_SHAPE);
        }
        if !shape {
            return None;
        }
        match shape_at(value, path, remove) {
            Ok(Shape::Fits) => None,
            Ok(Shape::BadShape) => Some(BAD_SHAPE),
            Ok(Shape::SparseHole) => Some(SPARSE_HOLE),
            Err(why) => panic!("shape-rule.2: a row at the log end does not read: {why:?}"),
        }
    }
}

/// A record's version: its slot sequence under epoch 0 (`row-version.1`).
pub(crate) fn version_of(seq: u64) -> Version {
    match Version::new(0, seq) {
        Ok(v) => v,
        Err(why) => panic!("row-version.1: a slot's sequence {seq} has no version: {why:?}"),
    }
}

/// Refuses `ask` at once by [`LEFT_OUT`], with no record and no change to
/// the log end; `mark` is its stream's.
fn leave_out(ask: &Ask<'_>, mark: u64, fx: &mut Effects) {
    fx.answers.push(answer(ask, LEFT_OUT, None, None, false));
    judged(fx, Verdict::Refused(LEFT_OUT), None, mark);
}

/// An answer to `ask`.
fn answer(ask: &Ask<'_>, code: u8, version: Option<Version>, current: Option<Version>, skipped: bool) -> Answer {
    Answer { reply: ask.reply, copy: ask.parts.copy, code, version, current, skipped, server: None }
}

/// The judgement the simulator's `judge` monitor reads, when the tally is
/// built.
#[cfg(feature = "tally")]
pub(crate) fn judged(fx: &mut Effects, verdict: Verdict, stamped: Option<Version>, mark: u64) {
    fx.judged.push(crate::effect::Judged { verdict, stamped, mark });
}

#[cfg(not(feature = "tally"))]
#[inline]
pub(crate) fn judged(_: &mut Effects, _: Verdict, _: Option<Version>, _: u64) {}
