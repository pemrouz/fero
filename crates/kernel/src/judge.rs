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
//!    (`stream-numbers.4`, `.7`, `.8`); one whose number before is above
//!    the mark is refused `gap` at once (`stream-numbers.6`);
//! 2. what slice 1 leaves out, refused at once with [`LEFT_OUT`]: a count
//!    of writes not 1, a mark, a guard past `version`, an insert or an
//!    order step, a field path naming what a JavaScript value inherits,
//!    value tags 9 and 10 at any depth (6 never reads), a write that would
//!    nest past 60. Nothing changes, not even the mark;
//! 3. the shape checks: a field write whose path steps below bytes by a
//!    name that is not an index or `length` at the log end is refused
//!    `bad-shape` (`shape-rule.3`, V5-50); a field write to a row not there
//!    at the log end is refused `absent-row` (`judged-writes.6`);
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
//! **A final refusal** (`client-sessions.7`: `conflict`, `absent-row` and
//! `bad-shape`): a first send's leaves no
//! record, and its answer rests on the log end it was judged on (DESIGN
//! 2.5): the open batch if it holds records, else the newest batch not yet
//! committed, else it goes at once; a resend's is logged as an outcome
//! record. A `skipped` rests the same way. Each record taken pushes a tail
//! row, whose answer waits for its batch's commit (`tail.rs`), and its
//! kept answer names that batch until the commit names its entry. A repeat
//! whose kept answer has not committed waits on it (`stream-numbers.8`).
use rule::rule;
use wire::ask::{AskParts, Guard};
use wire::change::{Steps, Type};
use wire::edit::{leaf_at, names_inherited};
use wire::num::ix;
use wire::record::{Numbers, Outcome, MARK_STREAM};
use wire::value::{depth, BYTES, DEPTH_MAX};
use wire::{Refused, Version};

use crate::batch::{Put, Written};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::end::{after, end_of, logs, At, Store, Warmed};
use crate::group::Group;
use crate::index::Id;
use crate::input::Ask;
use crate::lead::MOVED;
use crate::place::{KeyWords, INLINE};
use crate::streams::{committed, Kept, Side};
use crate::tail::{Kind, Row, Spot, BATCH};
#[cfg(feature = "tally")]
use crate::tally::size;

/// The code the judge refuses what slice 1 leaves out with. It is no code
/// of SHAPES 11.7 and never ships: their names are owed to the slice's
/// page, and a name users read is the owner's (the kernel's design, 7.3
/// item 6).
pub const LEFT_OUT: u8 = 255;

/// Done (SHAPES 11.7: 0).
const DONE: u8 = 0;
/// `bad-shape`: since V5-50, a field write below bytes by a name
/// (`shape-rule.3`).
pub const BAD_SHAPE: u8 = 5;
/// `absent-row`.
pub const ABSENT_ROW: u8 = 15;
/// `conflict`.
pub const CONFLICT: u8 = 50;
/// `gap`.
pub const GAP: u8 = 144;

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
    /// What touching the places read, kept so the reads stay.
    touched: u64,
}

impl Warm {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.hashes) + cap(&self.order) + cap(&self.found)
    }
}

impl Group {
    /// E2, E4: warms the asks, then judges each in order. `own`: they are
    /// a hand-in's writes, the only asks judged in the slot leader's own
    /// stream; an ask from outside that names it is left out before the
    /// stream check (`hand.rs`; DESIGN 2.5).
    pub(crate) fn asks(&mut self, c: &mut Chunks, asks: &[Ask<'_>], own: bool, fx: &mut Effects) {
        self.warm(c, asks);
        for (ask, k) in asks.iter().zip(0u32..) {
            if ask.parts.stream == crate::hand::OWN && !own {
                crate::hand::leave_out_own(ask.reply, ask.parts.copy, fx);
                continue;
            }
            self.judge(c, ask, k, own, fx);
        }
    }

    /// The passes of the warming.
    fn warm(&mut self, c: &Chunks, asks: &[Ask<'_>]) {
        let Group { index, warm, .. } = self;
        warm.hashes.clear();
        warm.found.clear();
        for a in asks {
            warm.hashes.push(index.hash(key_of(a)));
        }
        index.reserve(&warm.hashes, &mut warm.order, |i, j| key_of(&asks[ix(i)]) == key_of(&asks[ix(j)]));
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

    /// Judges the `k`th ask of the step. `own`: it is a hand-in's write,
    /// which the check for a live run passes over (`run_stream.rs`).
    fn judge(&mut self, c: &mut Chunks, ask: &Ask<'_>, k: u32, own: bool, fx: &mut Effects) {
        let p = &ask.parts;
        let ch = p.write.change;
        let sent =
            Sent { reply: ask.reply, copy: p.copy, stream: p.stream, number: p.number, before: p.before, call: false };
        let Some((slot, sid, mark)) = self.stream(&ch.rows(), &sent, fx) else { return };
        if self.behind(|| ch.rows(), &sent, own, mark, fx) {
            return;
        }
        if left_out(p) {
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
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        // A field write whose path steps below bytes by a name that is not
        // an index or `length` at the log end: refused `bad-shape`, a final
        // refusal, logged on a resend (2.5, V5-50). Off, the field write is
        // taken, and the apply's fold refuses it and changes nothing.
        if rule!("shape-rule.3", !whole && !remove && end.here && self.below_bytes(c, end.at, ch.path()), off = false) {
            self.refuse(ask, slot, sid, &numbers, spot_of(end.at), BAD_SHAPE, end.version, mark, fx);
            return;
        }
        // The shape check, before the guard: a field write to a row not
        // there. Off, the field write is taken.
        if rule!("judged-writes.6", !whole && !remove && !end.here, off = false) {
            count!(self, absent);
            self.refuse(ask, slot, sid, &numbers, spot_of(end.at), ABSENT_ROW, end.version, mark, fx);
            return;
        }
        if let Guard::Version(g) = p.write.guard {
            if g == Version::ZERO && end.version == Version::ZERO {
                count!(self, never_written);
            }
            // The guard is tested at the log end. Off, every guard passes.
            if rule!("judged-writes.1", g != end.version, off = false) {
                count!(self, conflicts);
                self.refuse(ask, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
                return;
            }
        }
        if remove && !end.here {
            count!(self, nothing);
            self.nothing(ask, slot, sid, &numbers, spot_of(end.at), end.version, mark, fx);
            return;
        }
        let w = self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch));
        touch!(self.tally, seqs, 8);
        let v = version_of(w.seq);
        let mut spot = spot_of(end.at);
        let holds = ch.holds(BYTES);
        // Whether the change goes into the bytes log (2.5).
        let mut logged = false;
        if let Some((ve, here)) = after(end.here, whole, remove, v) {
            match end.at {
                At::Row(r) => {
                    let p = c.place_mut(r);
                    let settled = p.end() == p.applied();
                    logged = logs(p.bytes_applied(), p.bytes_pending(), settled, holds);
                    p.set_end(ve, here);
                    p.set_bytes_pending(logged);
                    // Word 1 and word 4 (DESIGN 2.3).
                    touch!(self.tally, places, 16);
                }
                At::Overlay(o) => {
                    logged = logs(false, self.overlay.bytes(o), false, holds);
                    self.overlay.set_end(o, ve, here);
                    self.overlay.set_bytes(o, logged);
                    touch!(self.tally, overlay, 0);
                }
                At::Hole(hole) => {
                    logged = holds;
                    let id = self.overlay.put(key.key(), h, ve, here);
                    self.overlay.set_bytes(id, logged);
                    self.index.put(hole, Id::Overlay(id));
                    spot = Spot::Overlay(id);
                    touch!(self.tally, overlay, 0);
                    touch!(self.tally, index, 0);
                }
            }
        }
        if logged {
            let wrote = self.log.log(self.tail.pushed(), spot, whole, ch.path().bytes(), ch.value());
            touch!(self.tally, log, wrote);
            #[cfg(not(feature = "tally"))]
            let _ = wrote;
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

    /// A final refusal by `code`; `current` is the row's log-end version,
    /// which a `conflict` names. A first send's leaves no record; a
    /// resend's is logged.
    #[allow(clippy::too_many_arguments)]
    fn refuse(
        &mut self,
        ask: &Ask<'_>,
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
        // A first send's refusal is left out of the log. Off, every
        // refusal is logged.
        let logged = rule!("client-sessions.7", ask.parts.copy != 0, off = true);
        if !logged {
            self.rest(answer(ask, code, None, current, false), fx);
            judged(fx, verdict, None, mark);
            return;
        }
        let rows = ask.parts.write.change.rows();
        let w = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Refusal(code)));
        touch!(self.tally, seqs, 8);
        let kept = Kept::new(n.number, code, false, None, current, self.tail.open_mark());
        self.streams.note(sid, Side::End, n.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, n, Kind::Refusal(code), spot, w, current.unwrap_or(Version::ZERO), fx);
        judged(fx, verdict, Some(version_of(w.seq)), n.number);
    }

    /// A remove of a row not there at the log end: a record with no change,
    /// answered done with the row's version as it stands. Off, nothing is
    /// logged, and the answer rests on the log end (plant G2).
    #[allow(clippy::too_many_arguments)]
    fn nothing(
        &mut self,
        ask: &Ask<'_>,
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
        let rows = ask.parts.write.change.rows();
        let w = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Nothing));
        touch!(self.tally, seqs, 8);
        let at = self.tail.open_mark();
        let kept = Kept::new(n.number, DONE, false, Some(v), None, at);
        self.streams.note(sid, Side::End, n.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, n, Kind::Nothing, spot, w, v, fx);
        judged(fx, Verdict::Nothing(v), Some(version_of(w.seq)), n.number);
    }

    /// Sends a write's answer that rests on the log end it was judged on
    /// (DESIGN 2.5): the open batch if it holds records, else the newest
    /// batch not yet committed, else it goes at once.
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

/// The bytes of an ask's row key: its change's row steps.
fn key_of<'a>(a: &Ask<'a>) -> &'a [u8] {
    a.parts.write.change.rows().bytes()
}

/// Whether slice 1 leaves this ask out: the judge refuses it by
/// [`LEFT_OUT`] before it looks at the row. A deriver's ask, marked or on
/// a deriver's stream (bit 63), is left out until the kernel takes marks
/// (the deriver's design, step M2), so no record carries bit 6 before.
fn left_out(p: &AskParts<'_>) -> bool {
    let w = &p.write;
    let ch = &w.change;
    if p.count != 1 || w.marked || p.stream & MARK_STREAM != 0 || !matches!(w.guard, Guard::None | Guard::Version(_)) {
        return true;
    }
    if ch.ty() == Type::Insert || ch.at().is_some() || names_inherited(ch.path()) {
        return true;
    }
    let Some(value) = ch.value() else { return false };
    // A whole-row value read strictly nests 60 deep at most; a field write
    // adds an object for each step of its path.
    let steps = ch.path().left();
    steps > 0 && depth(value).map_or(true, |d| steps.saturating_add(u64::from(d)) > u64::from(DEPTH_MAX))
}

impl Group {
    /// Whether a field write on a key there at the log end, found at `at`,
    /// steps below bytes by a name that is not an index or `length` there,
    /// which `wire`'s edits refuse (`Inherited`) and `data` 5 does not
    /// (DESIGN 2.5, 3.6). The log end is the applied value and every record
    /// judged past it, in order. A key whose records past the applied
    /// version are logged (`bp`, or the overlay's flag) is read through the
    /// bytes log; else the applied value is read, walked only when it may
    /// hold bytes (`ba`). So the judge refuses exactly what the log end
    /// refuses (V5-48).
    fn below_bytes<'s>(&mut self, c: &Chunks, at: At, path: impl wire::edit::FieldPath<'s>) -> bool {
        let Group { log, big, overlay, .. } = self;
        match at {
            At::Row(r) => {
                let p = c.place(r);
                let mut room = [0; ix(INLINE)];
                if p.bytes_pending() && p.end() != p.applied() {
                    let applied = p.here_applied().then(|| p.value_in(big, &mut room));
                    let mine = |s: Spot| match s {
                        Spot::Row(x) => x == r,
                        Spot::Overlay(o) => overlay.moved(o) == Some(r),
                        Spot::None => false,
                    };
                    return log.below(Spot::Row(r), mine, applied, path);
                }
                if !p.bytes_applied() {
                    return false;
                }
                matches!(leaf_at(p.value_in(big, &mut room), path), Err(Refused::Inherited))
            }
            At::Overlay(o) => overlay.bytes(o) && log.below(Spot::Overlay(o), |s| s == Spot::Overlay(o), None, path),
            At::Hole(_) => false,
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
