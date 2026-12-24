//! The judge (DESIGN 2.5; the leader-path page's E2 and E4): each ask
//! judged at the log end, in `writer-judging.7`'s order.
//!
//! **Warming.** [`Input::Asks`](crate::Input::Asks) hands a step's asks at
//! once. Before any is judged, their keys are hashed, each table given room
//! for the step's keys, each key counted once, then their first key index
//! entries found, then both cache lines of the places found touched, each
//! pass over all the asks before the next, so their cache misses overlap
//! (DESIGN 2.5, 5.6). The find each warming makes is the ask's one probe
//! of the key index: the judge goes on from where it stopped (`end.rs`,
//! CP3).
//!
//! **The order**, for each ask in turn:
//! 1. the stream: an ask at or below its stream's mark at the log end is a
//!    repeat, answered from its kept answer and never judged again
//!    (`stream-numbers.4`, `.7`, `.8`); then one of a session that lapsed
//!    (`client-sessions.5`, `lapse.rs`): the first of a session fed and not
//!    yet ended ends it, a refusal `lapsed` logged on a first send too, and
//!    each later one is refused `lapsed` with no record, resting on the log
//!    end (`client-sessions.9`); then one whose number before is above the
//!    mark is refused `gap` at once (`stream-numbers.6`);
//! 2. what is not built yet, refused at once with [`LEFT_OUT`]: a count of
//!    items not 1 on a single write, a bit 6 that does not match the
//!    stream's bit 63, an op whose operand or bound is not a number, a
//!    touch with no ttl, an insert or an order step, a write that would
//!    nest past 60, whatever its path names; then a path that
//!    names `__proto__`, refused `bad-key` from the path alone
//!    (`shape-rule.2`, V5-59), a final refusal; then a field path naming one
//!    of the other eleven names a JavaScript value inherits, left out too. A
//!    left-out ask changes nothing, not even the mark. Past `too-large`, a
//!    `lock` guard whose token is below its fence at the log end is
//!    refused `fenced` (`fence-tokens.1`, `fences.rs`);
//! 3. the shape checks: a field write whose path steps below bytes by a
//!    name that is not an index or `length` at the log end is refused
//!    `bad-shape` (`shape-rule.3`, V5-50); then `shape-rule.2`'s walk of a
//!    field write's or remove's parents at the log end (V5-59; `shape.rs`):
//!    a write below a text, a number or null, or an array stepped by a
//!    name, `length` or an index past its end, is refused `bad-shape`, a
//!    remove of an array's own item or `length` `sparse-hole`; then a field
//!    write to a row not there at the log end is refused `absent-row`
//!    (`judged-writes.6`);
//! 4. the guard at the log end (`judged-writes.1`): the row's version,
//!    else (0, 0); `absent` and `present` on the row (spec/SURFACE.md 5.5)
//!    or the field (5.6); `equals` (5.11); `expired` (5.13). A failed one
//!    is refused `conflict` with the version the row holds;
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
//! `bad-shape`, `bad-key`, `sparse-hole`; and `lapsed`, whose first refusal
//! of a session is that session's end and is logged on a first send too, as
//! step 1 says): a first send's leaves no record, and its answer rests on
//! the log end it was judged on (DESIGN 2.5): the open batch if it holds
//! records, else the newest batch not yet committed, else it goes at once;
//! a resend's is logged as an outcome record. A deriver's marked write
//! refused on the row is logged on every copy, its first send too, so it
//! raises the mark (`srchi-marks.6`; the deriver's design, 2.9). A
//! `skipped` rests the same way. Each record taken pushes a tail row, whose
//! answer waits for its batch's commit (`tail.rs`), and its kept answer
//! names that batch until the commit names its entry. A repeat whose kept
//! answer has not committed waits on it (`stream-numbers.8`).
use rule::rule;
use wire::answer::LAPSED;
use wire::ask::{check_mark, AskParts, Guard, Item, Write, TTL_KEPT};
use wire::change::{Steps, Type};
use wire::code::DONE;
use wire::edit::{names_inherited_but_proto, names_proto};
use wire::num::{ix, len64};
use wire::op::{number_of, put_number, Op};
use wire::record::{Ending, Lock, Numbers, Outcome};
use wire::value::{depth, BYTES, DEPTH_MAX, UNDEFINED};
use wire::Version;

use crate::batch::{Fit, Put, Written, RECORD_MOST, ROOM_MOST};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::end::{after, end_of, At, End, Store, Warmed};
use crate::end_value::{work, EndRead, Found, Sets, Want, ROW_NEAR};
use crate::fences::Probe;
use crate::group::Group;
use crate::index::Id;
use crate::input::{Ask, Held};
use crate::lapse::Lapse;
use crate::lead::MOVED;
use crate::place::KeyWords;
use crate::reckon::{keys_of, lock_more, most, write_most, TTL_MORE};
use crate::run_stream::RETRY;
use crate::streams::{committed, Kept, Side};
use crate::tail::{Kind, Made, Row, Spot, BATCH};
#[cfg(feature = "tally")]
use crate::tally::size;
use crate::whole::{Fact, Fail, Given, Taken};

pub use wire::code::{
    ABSENT_ROW, BAD_ARG, BAD_KEY, BAD_SHAPE, CONFLICT, CROSS_PARTITION, FENCED, FIELD_TTL, FORBIDDEN, GAP,
    ROOM_TOO_LARGE, SPARSE_HOLE, TOO_LARGE, UNENCODABLE,
};

/// The code the judge refuses what slice 1 leaves out with. It is no code
/// of SHAPES 11.7 and never ships: their names are owed to the slice's
/// page, and a name users read is the owner's (the kernel's design, 7.3
/// item 6).
pub const LEFT_OUT: u8 = 255;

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
    /// A write's, or a bare mark's.
    #[inline]
    fn of(ask: &Ask<'_>) -> Sent {
        let AskParts { stream, number, floor, copy, before, .. } = ask.parts;
        Sent { reply: ask.reply, copy, stream, number, floor, before, call: false }
    }

    /// The answer to the ask that says `code` and no more.
    #[inline]
    fn answer(&self, code: u8) -> Answer {
        Answer::plain(self.reply, self.copy, code)
    }

    /// An answer that goes at once, with no record and no change to the
    /// log end: `gap`, or `moved` for a slot the group's log does not hold
    /// open.
    fn at_once(&self, code: u8, fx: &mut Effects) {
        fx.answers.push(self.answer(code));
    }
}

/// What the stream check gives of an ask past it: its slot, its stream's
/// number in the stream table, and its stream's mark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seat {
    pub(crate) slot: u16,
    pub(crate) sid: u32,
    pub(crate) mark: u64,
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
    /// An op's result, a number in its one legal form: made here, then
    /// copied into its record and its tail row.
    pub(crate) made: alloc::vec::Vec<u8>,
    /// The row after an op's result, a plain field write or a merge, made
    /// only to measure it when the row might pass 64 MiB
    /// (`writer-judging.8`).
    pub(crate) edit: alloc::vec::Vec<u8>,
    /// The room a merge's keys are set in, to measure its row so.
    pub(crate) each: wire::edit::EachRoom,
}

impl Warm {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let made = cap(&self.made) + cap(&self.edit) + self.each.room();
        cap(&self.hashes) + cap(&self.order) + cap(&self.found) + cap(&self.keyed) + made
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
            // The cap (`links.4`'s batch half; spec/SHELL.md 2.6), before
            // anything of the ask is judged: one that does not fit what is
            // left of a batch that holds records stops the step, to be
            // stepped again once the batch is sealed, or is refused
            // `retry` while the batch before waits for its place. A
            // hand-in's writes were reckoned together (`hand.rs`), so only
            // one that could never fit is told here.
            let fit = self.fit(most(ask));
            if !own {
                match fit {
                    Fit::Full => {
                        fx.full = Some(i);
                        return;
                    }
                    Fit::Wait => {
                        retry(ask.reply, ask.parts.copy, 0, fx);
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
                    } else if self.open.level != crate::full::Level::Room && crate::full::refused(ask, w, fx) {
                        // A full disk (spec/HEAL.md 2.11): a data write is
                        // refused at once, before its stream is read.
                    } else if ask.parts.count != 1
                        || (w.room | (w.ttl != 0) | w.tie | matches!(w.guard, Guard::Lock(..)))
                    {
                        // A batch, or a room write (spec/SURFACE.md 5.9),
                        // whose records the walk of its room tells: one
                        // that fills the batch while the open batch holds
                        // records stops the step, as `Fit::Full` does.
                        // And a write with a ttl, whose record holds the
                        // row's end too (5.13 pick 8), a touch with none
                        // among them (`TTL_KEPT`, pick 7), a tied one
                        // (5.17), or one under a lock, whose first record
                        // holds the lock (5.16).
                        if self.cold(c, ask, w, k, own, fit == Fit::Never, held, fx) {
                            fx.full = Some(i);
                            return;
                        }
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

    /// The steps before a write is judged, `ask`'s write `w`: its stream's
    /// check, then the one for a live run it is behind, which a hand-in's
    /// own write passes over (`run_stream.rs`). Gives what the first gave,
    /// or none once the ask is answered.
    #[inline]
    pub(crate) fn admit(&mut self, ask: &Ask<'_>, w: &Write<'_>, own: bool, fx: &mut Effects) -> Option<Seat> {
        let sent = Sent::of(ask);
        let seat = self.stream(&w.change.rows(), &sent, fx)?;
        if self.behind(|| w.change.rows(), &sent, own, seat.mark, fx) {
            return None;
        }
        Some(seat)
    }

    /// The stream check, the first step for a write and for a call alike
    /// (DESIGN 2.5 steps 2 and 3): `rows` is the ask's row key, a write's
    /// change's or a call's path's. An ask at or below its stream's mark is
    /// a repeat, and one whose number before is above the mark is refused
    /// `gap`; each is answered here, and the check gives nothing. For an
    /// ask past both it gives the slot, the stream's number in the stream
    /// table and its mark.
    pub(crate) fn stream(&mut self, rows: &Steps<'_>, s: &Sent, fx: &mut Effects) -> Option<Seat> {
        let mask = self.opts.mask();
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
        Some(Seat { slot, sid, mark })
    }

    /// An attempt of a session ended at the log end: `lapsed`, with no
    /// record, its answer resting on the log end as a first send's final
    /// refusal's does, so it never goes before the end has committed. Off,
    /// it goes at once (`client-sessions.9`).
    fn lapsed(&mut self, s: &Sent, fx: &mut Effects) {
        let a = s.answer(LAPSED);
        if rule!("client-sessions.9", true, off = false) {
            self.tail.rest(a, self.open.count, s.call, fx);
        } else {
            fx.answers.push(a);
        }
    }

    /// The first attempt past its repeats of a fed session the log end has
    /// not ended: it ends the session in the group's log. Its
    /// record is the refusal outcome with code 60 and the attempt's
    /// numbers, logged on a first send too. It raises no mark and keeps no
    /// answer. Its answer, `lapsed`, waits for the record's
    /// commit, as a logged refusal's does; a call's waits as an answer to
    /// a copy of a call.
    fn end_session(&mut self, rows: &Steps<'_>, s: &Sent, slot: u16, sid: u32, mark: u64, fx: &mut Effects) {
        let n = Numbers { stream: s.stream, number: s.number, floor: s.floor };
        let w = self.open.put(&mut self.seq, slot, &n, Put::Outcome(rows, Outcome::Refusal(LAPSED)));
        touch!(self.tally, seqs, 8);
        self.lapses.ended_at_end(s.stream);
        let row = Row::new(w.seq, &n, sid, slot, Kind::Refusal(LAPSED));
        let stand = self.tail.stand();
        self.tail.push(row, s.reply, s.copy, None, fx);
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
        let Some(seat) = self.admit(ask, w, own, fx) else { return };
        let found = (self.warm.hashes[ix(k)], self.warm.found[ix(k)]);
        self.judge_one::<false, false, false>(c, ask, w, None, seat, found, never, held, fx);
    }

    /// A write whose record holds more fields, `ask`'s one write `w`, off
    /// the plain write's path: a ttl, the row's end (`writer-time.4`;
    /// spec/SURFACE.md 5.13 picks 1, 6, 8 and 9), or a lock, on its first
    /// record (5.16; SHAPES 5.2 field 13). The cap is reckoned again with
    /// their bytes ([`TTL_MORE`], [`lock_more`]), then the write is judged
    /// as [`Group::judge`] judges, with its ttl and its lock. Gives whether
    /// the step stops here, as the door's cap stops it ([`Fit::Full`]). A
    /// hand-in's writes were reckoned together (`hand.rs`), so for one only
    /// a write that could never fit is told here, as the door tells it. It
    /// is the `k`th of the step's asks with a key, whose hash and find the
    /// warming made, as [`Group::judge`] takes them.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn one(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        k: u32,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let mut never = never;
        if !never {
            let more = if w.ttl != 0 { TTL_MORE } else { 0 } + lock_more(w) + u64::from(w.tie);
            match self.fit(write_most(w) + more) {
                Fit::Never => never = true,
                _ if own => {}
                Fit::Full => return true,
                Fit::Wait => {
                    retry(ask.reply, ask.parts.copy, 0, fx);
                    return false;
                }
                Fit::Fits => {}
            }
        }
        let Some(seat) = self.admit(ask, w, own, fx) else { return false };
        let found = (self.warm.hashes[ix(k)], self.warm.found[ix(k)]);
        if w.ttl != 0 {
            self.judge_one::<false, true, true>(c, ask, w, None, seat, found, never, held, fx);
        } else {
            self.judge_one::<false, false, true>(c, ask, w, None, seat, found, never, held, fx);
        }
        false
    }

    /// The judge of one write past its stream's check, which gave `seat`,
    /// with its key's hash and what a find of it gave in `found`: an ask's
    /// one write, or with `B` an item of a batch (`whole.rs`), whose
    /// refusal is kept, not sent, whose log-end facts are written down
    /// before each change, and whose stream note waits for the batch's end. With `B`, `given` is the value of a set a
    /// merge or a room write makes, `w`'s change its key alone ([`Given`]).
    /// With `T`, `w` has a ttl, or is a touch with none ([`TTL_KEPT`]): a
    /// field write's is refused, and a whole-row set's record holds the
    /// row's end, W + ttl, and its length (`writer-time.4`;
    /// spec/SURFACE.md 5.13). Without it, the plain
    /// write's path pays one test of a bit its place's word 4 holds, for a
    /// whole-row write on a row with an end, which it clears. With `L`,
    /// `w` may be under a lock (5.16): tested against its fence, and its
    /// first record raises it and carries the lock. Without it, the plain
    /// write's path holds none of that.
    #[inline(always)]
    #[allow(clippy::too_many_arguments, clippy::inline_always)]
    pub(crate) fn judge_one<const B: bool, const T: bool, const L: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        given: Option<Given<'_>>,
        seat: Seat,
        (h, found): (u32, Warmed),
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        let ch = w.change;
        let numbers = ask.numbers();
        let Seat { slot, sid, mark } = seat;
        // What slice 1 leaves out by anything but a name of the path: left
        // out whatever the path names, so it changes nothing, not even the
        // mark (DESIGN 2.5).
        if left_out(p, w) {
            self.out::<B>(ask, mark, fx);
            return;
        }
        // A merge as a batch's item or a whole hand-in's change is not
        // built: left out (spec/SURFACE.md 5.9, merges, item 1).
        if B && w.op == Some(Op::Merge) {
            self.out::<B>(ask, mark, fx);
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
            self.refuse(ask, w, seat, Spot::None, BAD_KEY, Version::ZERO, fx);
            return;
        }
        if T || (L && w.tie) {
            // A ttl or a tie on a field write, or on an op or a merge on a
            // field (a merge makes field records, its row there or not),
            // from the ask alone: refused `field-ttl`, a final refusal,
            // logged on a resend (5.17 pick 1). Off, the write is judged as
            // if it had neither.
            if ch.path().left() != 0 || w.op == Some(Op::Merge) {
                if rule!("field-records.2", true, off = false) {
                    self.refuse(ask, w, seat, Spot::None, FIELD_TTL, Version::ZERO, fx);
                } else {
                    let plain = Write { ttl: 0, tie: false, ..*w };
                    self.judge_one::<B, false, L>(c, ask, &plain, given, seat, (h, found), never, held, fx);
                }
                return;
            }
            // No W before the term's first seal (5.13 pick 1): `retry`.
            if T && self.expiry.hook.now.is_none() {
                self.retry::<B>(ask, mark, fx);
                return;
            }
        }
        if names_inherited_but_proto(ch.path()) {
            self.out::<B>(ask, mark, fx);
            return;
        }
        // A set given apart reads its change as a remove's: its key alone.
        // Each use of `given` sits behind `B`, so a plain write's judge is
        // built as if it were not there.
        let remove = if B && given.is_some() { false } else { ch.ty() == Type::Remove };
        let whole = ch.path().left() == 0;
        let key = KeyWords::pack(ch.rows().bytes());
        touch!(self.tally, index, 0);
        let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
        let end = end_of(store, h, &key, found, remove);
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
        // refusal, logged on a resend (spec/SHELL.md 2.6; SHAPES question
        // 27).
        if never {
            self.too_large(ask, w, seat, spot_of(end.at), fx);
            return;
        }
        // A lock's token below its fence at the log end (`fence-tokens.1`;
        // spec/SURFACE.md 5.16 pick 1): `fenced`, naming the fence, a final
        // refusal, from the ask and the table before any read of the row,
        // since a fence is about the writer. A token equal to it passes.
        // Off, every token passes. The probe is kept for the raise, so the
        // name is hashed once; a merge's first key was tested as its merge,
        // whose probe it is given.
        let mut probe = None;
        if L {
            if let Guard::Lock(name, token) = w.guard {
                probe = given.and_then(|g| g.fence);
                if probe.is_none() {
                    let (fence, p) = self.fences.at_end(slot, name);
                    if rule!("fence-tokens.1", token < fence, off = false) {
                        self.refuse(ask, w, seat, spot_of(end.at), FENCED, fence, fx);
                        return;
                    }
                    probe = Some(p);
                }
            }
        }
        // The value at the log end, read once for every rule that needs it
        // (2.5; spec/SURFACE.md 5.6, pick 1): for a field write or
        // remove, `shape-rule.3` first, a write whose path steps below
        // bytes by a name that is not an index or `length`, refused
        // `bad-shape` (V5-50); then `shape-rule.2`'s kinds on the path. The
        // same read gives a field guard the field, and an op what it works
        // on.
        // An `equals` guard's operand is compared with the row's value, or
        // the field's, at the log end (spec/SURFACE.md 5.11, the guard's
        // pick 4), so a row's `equals` widens the read to a whole row's
        // value. Its operand is taken inside the branch: taken before it,
        // a plain write's step counted 19 instructions a record more, by
        // callgrind, where now it counts 2 (5.11).
        //
        // A set given apart reads nothing (spec/SURFACE.md 5.12). A room
        // write's is a whole row with no op, which reads nothing anyway. A
        // merge's is one step on its row, which the merge read at the log
        // end as an object, and each set before it keeps one: at one step
        // on an object neither shape rule refuses, and the set has no
        // guard and no op. So a merge reads its row once, not once a key,
        // and every record, answer and refusal is as before.
        let given_apart = B && given.is_some();
        let read = if end.here && (!whole || w.op.is_some() || matches!(w.guard, Guard::Equals(_))) && !given_apart {
            let field_guard = !whole && matches!(w.guard, Guard::Absent | Guard::Present | Guard::Equals(_));
            let equals = if let Guard::Equals(operand) = w.guard { Some(operand) } else { None };
            let want = Want { shape, field: field_guard, op: w.op.is_some(), equals };
            let read = self.read_end(c, end.at, ch.path(), remove, want, held);
            // A plain field write's row after it at most 64 MiB, else
            // `too-large`, a final refusal (`writer-judging.8`;
            // spec/SURFACE.md 5.16 pick 5): the row is made and measured
            // only past one compare of the sizes of the row read and the
            // change. Here, where only a write that reads its row comes, so
            // a whole-row write's path holds none of it.
            if !whole && w.op.is_none() && read.row + len64(ch.bytes()) > ROW_NEAR {
                self.plain_past(c, w, &end, read, held)
            } else {
                read
            }
        } else {
            EndRead::NOTHING
        };
        if read.gave_back {
            count!(self, compares_given_back);
        }
        if let Some(code) = read.refusal {
            self.refuse(ask, w, seat, spot_of(end.at), code, end.version, fx);
            return;
        }
        // The shape check, before the guard: a field write to a row not
        // there. Off, the field write is taken.
        if rule!("judged-writes.6", !whole && !remove && !end.here, off = false) {
            count!(self, absent);
            self.refuse(ask, w, seat, spot_of(end.at), ABSENT_ROW, end.version, fx);
            return;
        }
        // The guard, tested at the log end: whether it fails.
        if let Guard::Version(g) = w.guard {
            if g == Version::ZERO && end.version == Version::ZERO {
                count!(self, never_written);
            }
        }
        let Some(failed) = self.fails(c, w, &end, &read, whole) else {
            self.retry::<B>(ask, mark, fx);
            return;
        };
        // Off, every guard passes.
        if rule!("judged-writes.1", failed, off = false) {
            count!(self, conflicts);
            self.refuse(ask, w, seat, spot_of(end.at), CONFLICT, end.version, fx);
            return;
        }
        if remove && !end.here {
            count!(self, nothing);
            self.nothing(ask, w, seat, spot_of(end.at), end.version, probe, fx);
            return;
        }
        // An op (`judged-writes.2`; spec/SURFACE.md 5.6, picks 3 to 9):
        // its result, worked out on what the path holds at the log end,
        // is what the record sets. A bound crossed, or what is there not a
        // number, is refused `conflict`, a final refusal. Off, the operand
        // is logged as a plain set and the op is not worked out.
        // A touch's record sets the row's value at the log end, copied into
        // the judge's room; whether it may hold bytes.
        let mut touched: Option<bool> = None;
        // The end's length: the ttl, or a touch's with none, the row's.
        let mut length = w.ttl;
        let made = match w.op {
            // A touch (`judged-writes.5`; spec/SURFACE.md 5.13 pick 7), a
            // whole-row write with a ttl: on a row there, a whole-row set
            // of its value at the log end with a new end; a row not there
            // is `absent-row`. Its record is reckoned once the value is
            // read: past an empty batch's room `too-large`, not fitting
            // what is left `retry`. Off, it is left out.
            Some(Op::Touch) if T => {
                if !rule!("judged-writes.5", true, off = false) {
                    self.out::<B>(ask, mark, fx);
                    return;
                }
                if !end.here {
                    count!(self, absent);
                    self.refuse(ask, w, seat, spot_of(end.at), ABSENT_ROW, end.version, fx);
                    return;
                }
                // With no ttl, the row's length at the log end; a row with
                // no end there is `bad-arg`, a final refusal as
                // `absent-row` is.
                if w.ttl == TTL_KEPT {
                    length = self.end_at(c, end.at).length;
                    if length == 0 {
                        self.refuse(ask, w, seat, spot_of(end.at), BAD_ARG, end.version, fx);
                        return;
                    }
                }
                let more = if L { lock_more(w) } else { 0 };
                match self.touch_value(c, &ch, end.at, more, held) {
                    Ok(holds) => touched = Some(holds),
                    Err(RETRY) => {
                        self.retry::<B>(ask, mark, fx);
                        return;
                    }
                    Err(code) => {
                        self.refuse(ask, w, seat, spot_of(end.at), code, end.version, fx);
                        return;
                    }
                }
                None
            }
            // A merge (`field-records.1`; spec/SURFACE.md 5.8 pick 13, 5.9):
            // on a row there that is an object, expanded into a field set
            // a key, all or none; on a row not there, the operand set as
            // the whole row, by this one record; on a row there that is
            // not an object, `conflict`. Off, the operand is logged as a
            // whole-row set on any row (plant M1).
            Some(Op::Merge) => {
                if end.here {
                    match read.found {
                        Found::Object if rule!("field-records.1", true, off = false) => {
                            self.merge(c, ask, w, seat, (end.at, read.row), probe, held, fx);
                            return;
                        }
                        Found::Object => {}
                        _ => {
                            count!(self, conflicts);
                            self.refuse(ask, w, seat, spot_of(end.at), CONFLICT, end.version, fx);
                            return;
                        }
                    }
                }
                None
            }
            Some(op) if rule!("judged-writes.2", true, off = false) => {
                let operand = ch.value().and_then(number_of).unwrap_or_default();
                match work(op, operand, read.found) {
                    Ok(bits) => {
                        self.warm.made.clear();
                        put_number(&mut self.warm.made, bits);
                        // `writer-judging.8`: the record the result makes at
                        // most 1 MiB, and the row after it at most 64 MiB;
                        // else `too-large`, a final refusal.
                        if self.too_big(c, &ch, Sets::Result, end.at, read.row, held) {
                            self.refuse(ask, w, seat, spot_of(end.at), TOO_LARGE, end.version, fx);
                            return;
                        }
                        Some(Made::of(&self.warm.made))
                    }
                    Err(code) => {
                        count!(self, conflicts);
                        self.refuse(ask, w, seat, spot_of(end.at), code, end.version, fx);
                        return;
                    }
                }
            }
            // A plain write, whose row's size the read judged.
            _ => None,
        };
        // With a ttl, a whole-row set's record holds the row's end, W +
        // ttl, and its length (`writer-time.4`; 5.13 picks 1, 4 and 6).
        let ending = T && !remove && !(B && given.is_some());
        let ends = if ending {
            Ending { end: self.expiry.hook.now.unwrap_or_default().saturating_add(length), length }
        } else {
            Ending::NONE
        };
        let lock = if L { lock_of(w) } else { None };
        // A tied whole-row set's record ties its row to its stream
        // (`presence-rows.4`; 5.17 pick 1), which a stream's own check
        // made sure is a session's (`wire`). So does a touch's, of a row
        // tied at the log end to the touch's own stream, so every copy
        // keeps the tie; from another stream a touch unties, as any
        // whole-row set without `while`. Off, it ties nothing.
        let ties = w.tie || (touched.is_some() && self.tie_at(c, spot_of(end.at)) == numbers.stream);
        let tie = if L && ties && !remove && rule!("presence-rows.4", true, off = false) { numbers.stream } else { 0 };
        let w = if L && (lock.is_some() || tie != 0) {
            let set = made.is_some() || touched.is_some();
            self.put_under(slot, &numbers, &ch, given, (ending, ends), set, (tie != 0, lock, probe))
        } else if B && given.is_some() {
            // A merge's or a room write's set: its key, made in the judge's
            // room, and its value, the ask's own bytes (CP2).
            let value = given.map_or(&[][..], |g| g.value);
            self.open.put(&mut self.seq, slot, &numbers, Put::Set(&ch, value))
        } else if ending {
            let body = if made.is_some() || touched.is_some() {
                Put::SetEnding(&ch, &self.warm.made, ends)
            } else {
                Put::Ending(&ch, ends)
            };
            self.open.put(&mut self.seq, slot, &numbers, body)
        } else {
            match made {
                Some(_) => self.open.put(&mut self.seq, slot, &numbers, Put::Set(&ch, &self.warm.made)),
                None => self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch)),
            }
        };
        touch!(self.tally, seqs, 8);
        let v = version_of(w.seq);
        let mut spot = spot_of(end.at);
        // An op's record sets a number, which holds no bytes.
        let holds = if B && given.is_some() {
            given.is_some_and(|g| g.bytes)
        } else if let Some(t) = touched {
            t
        } else {
            made.is_none() && ch.holds(BYTES)
        };
        if let Some((ve, here)) = after(end.here, whole, remove, v) {
            match end.at {
                At::Row(r) => {
                    let p = c.place_mut(r);
                    if B {
                        let fact =
                            Fact::Place { row: r, end: p.end(), here: p.here_at_end(), bytes: p.bytes_pending() };
                        self.whole.facts.push(fact);
                    }
                    // The row's end and its tie at the log end move on a
                    // whole-row write: set with a ttl or a tie, else
                    // cleared, when it has one (5.13 pick 6, 5.17 pick 1).
                    // One test of word 4 on a plain write.
                    let moved = T || tie != 0 || (whole && p.whole_moves());
                    p.move_end(ve, here, holds);
                    // Word 1 and word 4 (DESIGN 2.3).
                    touch!(self.tally, places, 16);
                    if moved {
                        self.end_moved::<B>(c, spot, ends, tie);
                    }
                }
                At::Overlay(o) => {
                    if B {
                        let (end, here) = self.overlay.end(o);
                        self.whole.facts.push(Fact::Overlay { id: o, end, here, bytes: self.overlay.bytes(o) });
                    }
                    self.overlay.move_end(o, ve, here, holds);
                    touch!(self.tally, overlay, 0);
                    if T || tie != 0 || (whole && (self.expiry.ending(o).end | self.ties.ending(o)) != 0) {
                        self.end_moved::<B>(c, spot, ends, tie);
                    }
                }
                At::Hole(hole) => {
                    let id = self.overlay.put(key.key(), h, ve, here);
                    self.overlay.set_bytes(id, holds);
                    self.index.put(hole, Id::Overlay(id));
                    if B {
                        self.whole.facts.push(Fact::Put { id, hash: h });
                    }
                    spot = Spot::Overlay(id);
                    touch!(self.tally, overlay, 0);
                    touch!(self.tally, index, 0);
                    if T || tie != 0 {
                        self.end_moved::<B>(c, spot, ends, tie);
                    }
                }
            }
        }
        let at = self.tail.open_mark();
        let kept = Kept::new(p.number, DONE, false, Some(v), None, at);
        if B {
            self.whole.notes.push((sid, p.floor, kept));
            self.whole.taken.push(Taken { version: v, made, verdict: Verdict::Taken(v), stamped: Some(v) });
        } else {
            self.streams.note(sid, Side::End, p.floor, kept, true);
        }
        // The mark and the kept answer.
        touch!(self.tally, streams, 8 + size::<Kept>());
        let kind = if remove { Kind::Remove } else { Kind::set(holds, ending, tie != 0, ending && lock.is_some()) };
        self.keep(ask, seat, kind, spot, w, v, made, fx);
        #[cfg(feature = "overlay")]
        if self.entered {
            self.enter(c, spot, held);
        }
        if !B {
            judged(fx, Verdict::Taken(v), Some(v), p.number);
        }
    }

    /// Leaves out `ask`, or with `B` keeps that its batch is left out.
    fn out<const B: bool>(&mut self, ask: &Ask<'_>, mark: u64, fx: &mut Effects) {
        if B {
            self.whole.refuse(Fail::LeftOut);
        } else {
            leave_out(ask, mark, fx);
        }
    }

    /// Refuses `ask` `retry` at once, with nothing changed, or with `B`
    /// keeps that its batch is (spec/SURFACE.md 5.13 picks 1 and 7).
    #[cold]
    fn retry<const B: bool>(&mut self, ask: &Ask<'_>, mark: u64, fx: &mut Effects) {
        if B {
            self.whole.refuse(Fail::Retry);
        } else {
            retry(ask.reply, ask.parts.copy, mark, fx);
        }
    }

    /// Whether `w`'s guard fails at the log end `end`, where `read` read
    /// the row's value or the field's (step 7). None for an `expired` guard
    /// on a row with an end before the term's first seal, which is `retry`.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn fails(&self, c: &Chunks, w: &Write<'_>, end: &End, read: &EndRead, whole: bool) -> Option<bool> {
        Some(match w.guard {
            Guard::Version(g) => g != end.version,
            // A row's `absent` and `present` (spec/SURFACE.md 5.5),
            // tested on the row's presence at the log end, not on its
            // version: a removed row is not there, though its version is
            // not (0, 0).
            Guard::Absent | Guard::Present => {
                let want = matches!(w.guard, Guard::Present);
                // A field's (`field-guards.1`; spec/SURFACE.md 5.6, A2's
                // pick 2): the field at the log end, there when JavaScript
                // reads anything but `undefined` at its path, and on a row
                // not there no field is. Off, the row's presence, as a
                // whole row's guard reads it.
                let there =
                    if whole { end.here } else { rule!("field-guards.1", end.here && read.there, off = end.here) };
                there != want
            }
            // `expired` (spec/SURFACE.md 5.13 pick 10), on the row's end at
            // the log end, on a field write too: it passes on a row not
            // there, and on one whose end is below W, whose expiry waits;
            // a row with no end, or an end not passed, is `conflict`. A row
            // with an end before the term's first seal is `retry`.
            Guard::Expired => {
                let ends = if end.here { self.end_at(c, end.at).end } else { 0 };
                let now = self.expiry.hook.now;
                if ends != 0 && now.is_none() {
                    return None;
                }
                end.here && !now.is_some_and(|now| ends != 0 && ends < now)
            }
            // `equals` (spec/SURFACE.md 5.11, the guard's picks 1 to 3):
            // the operand against what JavaScript reads at the log end, the
            // row's value or the field's, compared deeply with an object's
            // keys in any order (`wire::value::equals_in`); a row not there
            // reads `undefined`.
            Guard::Equals(operand) => !(if end.here { read.equal } else { operand == [UNDEFINED] }),
            _ => false,
        })
    }

    /// The read of a plain field write `w` whose row and change could pass
    /// 64 MiB together ([`ROW_NEAR`]), which the judge judges as it reads
    /// the row (`writer-judging.8`; spec/SURFACE.md 5.16 pick 5): refused
    /// `too-large` when the row after it passes 64 MiB. A refusal of the
    /// read comes first, and a guard that fails or waits does too, so the
    /// write is still `conflict` or `retry` (steps 6 and 7 before 9).
    #[cold]
    fn plain_past(&mut self, c: &Chunks, w: &Write<'_>, end: &End, read: EndRead, held: &dyn Held) -> EndRead {
        if read.refusal.is_some() || self.fails(c, w, end, &read, false) != Some(false) {
            return read;
        }
        if self.too_big(c, &w.change, Sets::Value, end.at, read.row, held) {
            return EndRead { refusal: Some(TOO_LARGE), ..read };
        }
        read
    }

    /// The end and its length at the log end of the key found at `at`
    /// (`writer-time.4`).
    fn end_at(&self, c: &Chunks, at: At) -> Ending {
        match at {
            At::Row(r) => self.expiry.at_end(c, r),
            At::Overlay(o) => self.expiry.ending(o),
            At::Hole(_) => Ending::NONE,
        }
    }

    /// The row at `spot`'s end and length at the log end move to `ends`,
    /// and its tie to `tie`, 0 for none (5.13 pick 6, 5.17 pick 1;
    /// `ties.rs`), and with `B` what each was is written down first, so a
    /// batch put back puts it back (`writer-judging.6`).
    #[cold]
    fn end_moved<const B: bool>(&mut self, c: &mut Chunks, spot: Spot, ends: Ending, tie: u64) {
        match spot {
            Spot::Row(r) => {
                let was = self.expiry.put_end(c, r, ends);
                if B {
                    self.whole.facts.push(Fact::Ending { spot, end: was });
                }
            }
            Spot::Overlay(o) => {
                let was = self.expiry.put_overlay(o, ends);
                if B {
                    self.whole.facts.push(Fact::Ending { spot, end: was });
                }
            }
            Spot::None => {}
        }
        self.tie_moved::<B>(c, spot, tie);
    }

    /// A batch, a room write, or a write with a ttl or a lock, off the
    /// plain write's path: gives whether the step stops here, a room write
    /// that fills the open batch while it holds records
    /// ([`Group::room_write`]), or a write with a ttl or a lock that does
    /// not fit what is left of it ([`Group::one`]).
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn cold(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        k: u32,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        if w.room {
            return self.room_write(c, ask, w, own, never, held, fx);
        }
        if ask.parts.count == 1 {
            return self.one(c, ask, w, k, own, never, held, fx);
        }
        self.batch(c, ask, w, own, never, held, fx);
        false
    }

    /// Puts the first record of a write taken under `lock`, or with `tie`
    /// a tied one (5.17), into the open batch, the record
    /// [`Group::judge_one`] makes for it (a set `given` apart, one with the
    /// row's end, `set` the judge's own value in `warm.made`, or the change
    /// as the ask holds it), with the lock and the tie; and first raises
    /// the lock's fence at the log end to its token, kept with the place
    /// of the tail row the record is about to push (`fence-tokens.2`;
    /// spec/SURFACE.md 5.16 pick 2), by the test's `probe`.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn put_under(
        &mut self,
        slot: u16,
        n: &Numbers,
        ch: &wire::change::Change<'_>,
        given: Option<Given<'_>>,
        (ending, ends): (bool, Ending),
        set: bool,
        (tie, lock, probe): (bool, Option<Lock<'_>>, Option<Probe>),
    ) -> Written {
        if let Some(lock) = lock {
            self.fences.raise_end(slot, lock.name, lock.token, self.tail.pushed(), probe);
        }
        let Group { open, seq, warm, .. } = self;
        let body = match given {
            Some(g) => Put::Set(ch, g.value),
            None if ending && set => Put::SetEnding(ch, &warm.made, ends),
            None if ending => Put::Ending(ch, ends),
            None if set => Put::Set(ch, &warm.made),
            None => Put::Change(ch),
        };
        open.put_more(seq, slot, n, body, (tie, lock))
    }

    /// Pushes the tail row of a record just taken, whose answer names
    /// `version`, and with `made` the result an op made, and holds the
    /// overlay entry it names.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &mut self,
        ask: &Ask<'_>,
        seat: Seat,
        kind: Kind,
        spot: Spot,
        w: Written,
        version: Version,
        made: Option<Made>,
        fx: &mut Effects,
    ) {
        if let Spot::Overlay(o) = spot {
            self.overlay.hold(o);
        }
        let row = Row::new(w.seq, &ask.numbers(), seat.sid, seat.slot, kind);
        let row = Row { spot, path: w.path, value: w.value, version, ..row };
        // An item of a client's batch has no answer of its own: the batch's
        // goes on its last row (`whole.rs`).
        if self.whole.on && self.whole.quiet {
            self.tail.push_silent(row);
        } else {
            self.tail.push(row, ask.reply, ask.parts.copy, made, fx);
        }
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
                let (version, current) = (k.version(), k.current());
                let a = Answer { version, current, skipped: k.skipped, ..s.answer(k.code) };
                if committed(&k, commit) {
                    fx.answers.push(a);
                } else {
                    self.tail.hold(a, k.at, s.call);
                }
            }
            None => {
                let a = Answer { skipped: true, ..s.answer(DONE) };
                self.tail.rest(a, self.open.count, s.call, fx);
            }
        }
        judged(fx, Verdict::Repeat, None, mark);
    }

    /// A final refusal by `code` of `ask`, whose item is the write `w`;
    /// `current` is the row's log-end version, which a `conflict` names, or
    /// the fence a `fenced` names. A first send's leaves no record; a
    /// resend's is logged, and so is a deriver's marked write's on any
    /// copy (`srchi-marks.6`), but for `fenced`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn refuse(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        spot: Spot,
        code: u8,
        current: Version,
        fx: &mut Effects,
    ) {
        // An item of a batch: kept, and the batch answers it once put back
        // (`whole.rs`).
        if self.whole.on {
            self.whole.refuse(Fail::Refused { code });
            return;
        }
        let current = matches!(code, CONFLICT | FENCED).then_some(current);
        let verdict = match current {
            Some(v) if code == CONFLICT => Verdict::Conflict(v),
            _ => Verdict::Refused(code),
        };
        // A deriver's marked write refused on the row is logged on every
        // copy, the first included, so its mark commits with the refusal
        // (`left_out` let through a bit 6 only on a bit-63 stream). Off, it
        // is logged as a plain refusal. Any other first send's refusal is
        // left out of the log. Off, every refusal is logged. A marked
        // write refused `fenced` is logged on no copy, a resend's included,
        // so its mark does not rise and the lock holder's copy of the same
        // number lands (spec/SURFACE.md 5.16 pick 3; V5-20 item 16).
        let logged = !(w.marked && code == FENCED)
            && (rule!("srchi-marks.6", w.marked, off = false)
                || rule!("client-sessions.7", ask.parts.copy != 0, off = true));
        if !logged {
            self.rest(Answer { current, ..ask.answer(code) }, fx);
            judged(fx, verdict, None, seat.mark);
            return;
        }
        let rows = w.change.rows();
        let n = ask.numbers();
        let w = self.open.put(&mut self.seq, seat.slot, &n, Put::Outcome(&rows, Outcome::Refusal(code)));
        touch!(self.tally, seqs, 8);
        // The kept answer names a `conflict`'s version and no fence: no
        // copy reads a fence from a refusal's record, which holds no lock
        // (SHAPES 5.2), so every copy keeps the same answer, and a repeat
        // is told `fenced` with none. The tail row keeps the fence for the
        // answer its commit sends.
        let kept = Kept::new(n.number, code, false, None, current.filter(|_| code == CONFLICT), self.tail.open_mark());
        self.streams.note(seat.sid, Side::End, n.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, seat, Kind::Refusal(code), spot, w, current.unwrap_or(Version::ZERO), None, fx);
        judged(fx, verdict, Some(version_of(w.seq)), n.number);
    }

    /// A write more than any batch takes in, `ask`'s `w`: refused
    /// `too-large` as any final refusal is, its resend's record the row
    /// steps alone. One whose row steps alone could never fit an empty
    /// batch either is not logged, on a resend too: it is answered as a
    /// first send's is, and a resend is refused again (spec/SHELL.md 2.6).
    #[cold]
    pub(crate) fn too_large(&mut self, ask: &Ask<'_>, w: &Write<'_>, seat: Seat, spot: Spot, fx: &mut Effects) {
        if !self.whole.on && RECORD_MOST + len64(w.change.rows().bytes()) > ROOM_MOST {
            self.rest(ask.answer(TOO_LARGE), fx);
            judged(fx, Verdict::Refused(TOO_LARGE), None, seat.mark);
            return;
        }
        self.refuse(ask, w, seat, spot, TOO_LARGE, Version::ZERO, fx);
    }

    /// A remove of a row not there at the log end, `ask`'s write `w`: a
    /// record with no change, answered done with the row's version as it
    /// stands. Off, nothing is logged, and the answer rests on the log end.
    /// Under a lock, `probe` is its test's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn nothing(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        spot: Spot,
        v: Version,
        probe: Option<Probe>,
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
            // An item of a client's batch: its answer is the batch's
            // (`whole.rs`). A whole hand-in's change rests its own.
            if self.whole.on {
                self.whole.taken.push(Taken { version: v, made: None, verdict: Verdict::Nothing(v), stamped: None });
                if self.whole.quiet {
                    return;
                }
            }
            self.rest(Answer { version: Some(v), ..ask.answer(DONE) }, fx);
            if self.whole.on {
                return;
            }
            judged(fx, Verdict::Nothing(v), None, seat.mark);
            return;
        }
        let rows = w.change.rows();
        // A room write's has a code of its own, so every copy keeps its
        // answer, the record's own version, where a remove of nothing's is
        // its row's version before it (spec/SURFACE.md 5.9, "The answers").
        let room = w.room;
        let outcome = if room { Outcome::RoomNothing } else { Outcome::Nothing };
        let n = ask.numbers();
        // Under a lock, its outcome carries the lock and raises its fence,
        // since a deriver's bump is a fenced write that may change nothing
        // (`fence-tokens.2`; spec/SURFACE.md 5.16 pick 2). A room write
        // takes no guard.
        let w = match lock_of(w) {
            Some(lock) => {
                self.fences.raise_end(seat.slot, lock.name, lock.token, self.tail.pushed(), probe);
                self.open.put_more(&mut self.seq, seat.slot, &n, Put::Outcome(&rows, outcome), (false, Some(lock)))
            }
            None => self.open.put(&mut self.seq, seat.slot, &n, Put::Outcome(&rows, outcome)),
        };
        touch!(self.tally, seqs, 8);
        let at = self.tail.open_mark();
        let kept = Kept::new(n.number, DONE, false, Some(v), None, at);
        if self.whole.on {
            self.whole.notes.push((seat.sid, n.floor, kept));
            let stamped = Some(version_of(w.seq));
            self.whole.taken.push(Taken { version: v, made: None, verdict: Verdict::Nothing(v), stamped });
        } else {
            self.streams.note(seat.sid, Side::End, n.floor, kept, true);
        }
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, seat, Kind::Nothing(room), spot, w, v, None, fx);
        if !self.whole.on {
            judged(fx, Verdict::Nothing(v), Some(version_of(w.seq)), n.number);
        }
    }

    /// A deriver's bare mark for output slot `slot` (`srchi-marks.12`; the
    /// deriver's design, 2.5 and 2.9): a mark with no change. It is judged
    /// by a write's take rule on its stream and taken as a record of its
    /// own, kind 2, with its slot and no key, so its mark commits with it.
    /// Its answer is done with no version.
    fn bare(&mut self, ask: &Ask<'_>, slot: u16, fx: &mut Effects) {
        let p = &ask.parts;
        let sent = Sent::of(ask);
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
        let numbers = ask.numbers();
        let kept = Kept::new(p.number, DONE, false, None, None, self.tail.open_mark());
        // The mark lands in a record of its own, so it commits with that
        // record. Off, the log end's mark is raised and no record is put.
        if !rule!("srchi-marks.12", true, off = false) {
            self.streams.note(sid, Side::End, p.floor, kept, true);
            self.rest(ask.answer(DONE), fx);
            judged(fx, Verdict::Taken(Version::ZERO), None, p.number);
            return;
        }
        let w = self.open.put(&mut self.seq, slot, &numbers, Put::Mark(slot));
        touch!(self.tally, seqs, 8);
        let v = version_of(w.seq);
        self.streams.note(sid, Side::End, p.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, Seat { slot, sid, mark }, Kind::Mark, Spot::None, w, Version::ZERO, None, fx);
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
pub(crate) fn spot_of(at: At) -> Spot {
    match at {
        At::Row(r) => Spot::Row(r),
        At::Overlay(o) => Spot::Overlay(o),
        At::Hole(_) => Spot::None,
    }
}

/// The bytes of an ask's row key: its write's row steps. A bare mark has
/// none.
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

/// Whether `p`'s write `w` is left out by anything but a name of its path:
/// the judge refuses it by [`LEFT_OUT`] before it looks at the path's names
/// or the row, so `bad-key` never wins over it (DESIGN 2.5). An op whose
/// operand or a bound is not a number is left out (5.6, held back 6), and
/// a touch with a ttl of 0, which no read gives: one with none reads as
/// [`TTL_KEPT`]. A path naming one of the other eleven inherited names is
/// left out after `bad-key`, by the caller. A
/// deriver's marked write is judged as any write, but a bit 6 that does
/// not match the stream's bit 63 is left out, as the whole ask's read
/// refuses it (`check_mark`): the record writers set bit 6 from the stream
/// (the deriver's design, 2.9).
fn left_out(p: &AskParts<'_>, w: &Write<'_>) -> bool {
    let ch = &w.change;
    if p.count != 1 || check_mark(p.stream, w.marked).is_err() {
        return true;
    }
    if ch.ty() == Type::Insert || ch.at().is_some() {
        return true;
    }
    if let Some(op) = w.op {
        if op_left_out(op, ch, w.ttl) {
            return true;
        }
    }
    let Some(value) = ch.value() else { return false };
    // A whole-row value read strictly nests 60 deep at most; a field write
    // adds an object for each step of its path.
    let steps = ch.path().left();
    steps > 0 && depth(value).map_or(true, |d| steps.saturating_add(u64::from(d)) > u64::from(DEPTH_MAX))
}

/// Whether `left_out` leaves out the op `op` on the change `ch`: its
/// operand or a bound is not a number, or a touch has a ttl of 0. Apart,
/// so the plain write's check stays small.
#[cold]
fn op_left_out(op: Op<'_>, ch: &wire::change::Change<'_>, ttl: u64) -> bool {
    let bound = |b: Option<&[u8]>| b.is_none_or(|b| number_of(b).is_some());
    let bounds = match op {
        Op::Bounded { min, max } => bound(min) && bound(max),
        Op::Add | Op::Max | Op::Min => true,
        // A merge: on a row, its operand an object with a key
        // (spec/SURFACE.md 5.9, merges, items 1 and 2). One on a
        // field with a ttl is judged on, to be refused `field-ttl` from the
        // ask alone, as any field write with one (5.13 pick 9).
        Op::Merge => {
            return (ch.path().left() != 0 && ttl == 0) || keys_of(ch.value()).is_none_or(|k| k == 0);
        }
        // A touch with no ttl reads as `TTL_KEPT` (spec/SURFACE.md 5.13
        // pick 7), so a 0 is a write made by hand.
        Op::Touch => return ttl == 0,
    };
    !bounds || ch.value().and_then(number_of).is_none()
}

/// The lock `w` is under, if it is (spec/SURFACE.md 5.16).
pub(crate) fn lock_of<'a>(w: &Write<'a>) -> Option<Lock<'a>> {
    match w.guard {
        Guard::Lock(name, token) => Some(Lock { name, token }),
        _ => None,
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
pub(crate) fn leave_out(ask: &Ask<'_>, mark: u64, fx: &mut Effects) {
    fx.answers.push(ask.answer(LEFT_OUT));
    judged(fx, Verdict::Refused(LEFT_OUT), None, mark);
}

/// Answers copy `copy` of `reply`'s ask `retry` at once, with no record
/// and no change to the log end; `mark` is its stream's.
#[cold]
pub(crate) fn retry(reply: Reply, copy: u64, mark: u64, fx: &mut Effects) {
    fx.answers.push(Answer::plain(reply, copy, RETRY));
    judged(fx, Verdict::Retry, None, mark);
}

/// The judgement the simulator's runs beside the plain model read, when the
/// tally is built.
#[cfg(feature = "tally")]
pub(crate) fn judged(fx: &mut Effects, verdict: Verdict, stamped: Option<Version>, mark: u64) {
    fx.judged.push(crate::effect::Judged { verdict, stamped, mark });
}

#[cfg(not(feature = "tally"))]
#[inline]
pub(crate) fn judged(_: &mut Effects, _: Verdict, _: Option<Version>, _: u64) {}
