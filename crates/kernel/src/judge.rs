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
//!    guard past `version` (but, since AV, a whole row's `absent` and
//!    `present`), an insert or an order step, a write that would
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
//!    (`judged-writes.1`); since AV (spec/SURFACE.md 5.5) a whole row's
//!    `absent` and `present` against the row's presence at the log end,
//!    under the same id; a failed one is refused `conflict` with the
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
use wire::change::{put_step, Step, Steps, Type};
use wire::edit::{leaf_at, names_inherited_but_proto, names_proto, set_at, shape_at, Edit, FieldPath, Leaf, Shape};
use wire::flow::ROW_CAP;
use wire::num::{ix, ix64, len64, Reader};
use wire::op::{add, less, max, min, number_of, of_i32, put_number, Op};
use wire::record::{key_bytes, Numbers, Outcome};
use wire::value::{depth, equals_in, part, Part, BYTES, DEPTH_MAX, UNDEFINED};
use wire::{Keys, Refused, Version};

use crate::batch::{Fit, Put, Written, CAP, RECORD_MOST, ROOM_MOST};
use crate::big::Big;
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::end::{after, end_of, may_hold, At, Store, Warmed};
use crate::group::Group;
use crate::index::Id;
use crate::input::{Ask, Held};
use crate::lapse::Lapse;
use crate::lead::MOVED;
use crate::overlay::Overlay;
use crate::place::{KeyWords, INLINE};
use crate::run_stream::RETRY;
use crate::shape::Ends;
use crate::streams::{committed, Kept, Side};
use crate::tail::{Kind, Made, Row, Spot, Tail, BATCH};
#[cfg(feature = "tally")]
use crate::tally::size;
use crate::whole::{Fact, Fail, Taken, Undo};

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

/// `cross-partition`: a batch whose writes are in two partitions or more
/// (SHAPES 7.5 field 13; spec/SURFACE.md 5.8 pick 3).
pub const CROSS_PARTITION: u8 = 13;

/// `unencodable` (2): a room write's row that is `undefined`, which the
/// leader refuses as API.md 3.4 says (spec/SURFACE.md 5.9).
pub const UNENCODABLE: u8 = 2;

/// `room-too-large` (12): a room write whose records could never fit one
/// empty batch (`room-write.2`; spec/SURFACE.md 5.9).
pub const ROOM_TOO_LARGE: u8 = 12;

/// The refusal of a ttl on a field write, a field batch item, a handler's
/// field change, or an op or a merge on a field (`field-records.2`; SHAPES
/// 11.7; spec/SURFACE.md 5.13 pick 9): a final refusal, logged on a
/// resend.
pub const FIELD_TTL: u8 = 8;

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
    /// An op's result, a number in its one legal form (slice 4's A2):
    /// made here, then copied into its record and its tail row.
    made: alloc::vec::Vec<u8>,
    /// The row after an op's result, made only to measure it when the
    /// row might pass 64 MiB (`writer-judging.8`).
    edit: alloc::vec::Vec<u8>,
    /// The key of one record a merge or a room write makes, made here and
    /// read strictly before it is judged (spec/SURFACE.md 5.9). A set's
    /// value is not copied here: it is the ask's own bytes, given apart
    /// ([`Given`]), so the record writer copies it once (CP2).
    pub(crate) expand: alloc::vec::Vec<u8>,
    /// A room write's rows given, each its second step's bytes, one after
    /// another (spec/SURFACE.md 5.9).
    steps: alloc::vec::Vec<u8>,
    /// Where each given row's step sits in [`Warm::steps`], sorted by its
    /// bytes, so a held row is looked up by a binary search.
    given: alloc::vec::Vec<(u64, u64)>,
    /// The keys of the rows a room write removes, each its length as a
    /// `u64` and its bytes, gathered by the walk before any is judged.
    held: alloc::vec::Vec<u8>,
}

impl Warm {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.hashes)
            + cap(&self.order)
            + cap(&self.found)
            + cap(&self.keyed)
            + cap(&self.made)
            + cap(&self.edit)
            + cap(&self.expand)
            + cap(&self.steps)
            + cap(&self.given)
            + cap(&self.held)
    }

    /// The room of the four buffers a merge or a room write takes out and
    /// puts back, in [`Warm`]'s order, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn expand_rooms(&self) -> [u64; 4] {
        use crate::tally::cap;
        [cap(&self.expand), cap(&self.steps), cap(&self.given), cap(&self.held)]
    }
}

/// The value of a whole-row or field set a merge or a room write makes,
/// given apart from its change, which holds the record's key alone, read
/// as a remove's (spec/SURFACE.md 5.9; CP2). The value is a slice of the
/// ask, read strictly with it, so the record writer copies it once, from
/// the ask, as it copies a plain write's change.
#[derive(Clone, Copy, Debug)]
struct Given<'a> {
    /// The value's bytes.
    value: &'a [u8],
    /// Whether it holds bytes at any depth (value tag `BYTES`).
    bytes: bool,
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
                    } else if self.open.short && crate::full::refused(ask, w, fx) {
                        // A full disk (spec/HEAL.md 2.11): a data write is
                        // refused at once, before its stream is read.
                    } else if ask.parts.count != 1 || (w.room | (w.ttl != 0)) {
                        // A batch, or a room write (spec/SURFACE.md 5.9),
                        // whose records the walk of its room tells: one
                        // that fills the batch while the open batch holds
                        // records stops the step, as `Fit::Full` does. And
                        // since slice 4's A3, a write with a ttl, whose
                        // record holds the row's end too (5.13 pick 8).
                        if self.cold(c, ask, w, own, fit == Fit::Never, held, fx) {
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
        let Some((slot, sid, mark)) = self.stream(&ch.rows(), &sent, fx) else { return };
        if self.behind(|| ch.rows(), &sent, own, mark, fx) {
            return;
        }
        let found = (self.warm.hashes[ix(k)], self.warm.found[ix(k)]);
        self.judge_one::<false, false>(c, ask, w, None, (slot, sid, mark), found, never, held, fx);
    }

    /// A write with a ttl, `ask`'s one write `w` (`writer-time.4`;
    /// spec/SURFACE.md 5.13 picks 1, 6, 8 and 9), off the plain write's
    /// path: the cap reckoned again with the end's bytes ([`TTL_MORE`]),
    /// then judged as [`Group::judge`] judges, with its ttl. Gives whether
    /// the step stops here, as the door's cap stops it ([`Fit::Full`]). A
    /// hand-in's writes were reckoned together (`hand.rs`), so for one only
    /// a write that could never fit is told here, as the door tells it.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn ttl_write(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let mut never = never;
        if !never {
            match self.fit(write_most(w) + TTL_MORE) {
                Fit::Never => never = true,
                _ if own => {}
                Fit::Full => return true,
                Fit::Wait => {
                    fx.answers.push(answer(ask, RETRY, None, None, false));
                    judged(fx, Verdict::Retry, None, 0);
                    return false;
                }
                Fit::Fits => {}
            }
        }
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
        let Some((slot, sid, mark)) = self.stream(&ch.rows(), &sent, fx) else { return false };
        if self.behind(|| ch.rows(), &sent, own, mark, fx) {
            return false;
        }
        let h = self.index.hash(ch.rows().bytes());
        let found = self.index.first(h);
        self.judge_one::<false, true>(c, ask, w, None, (slot, sid, mark), (h, found), never, held, fx);
        false
    }

    /// The judge of one write past its stream's check, `(slot, sid, mark)`
    /// as the check gave them, its key's hash and what a find of it gave
    /// in `found`: an ask's one write, or with `B` an item of a batch
    /// (`whole.rs`), whose refusal is kept, not sent, whose log-end facts
    /// are written down before each change, and whose stream note waits
    /// for the batch's end. With `B`, `given` is the value of a set a
    /// merge or a room write makes, `w`'s change its key alone ([`Given`]).
    /// With `T` (since slice 4's A3), `w` has a ttl: a field write's is
    /// refused, and a whole-row set's record holds the row's end, W + ttl
    /// (`writer-time.4`; spec/SURFACE.md 5.13). Without it, the plain
    /// write's path pays one test of a bit its place's word 4 holds, for a
    /// whole-row write on a row with an end, which it clears.
    #[inline(always)]
    #[allow(clippy::too_many_arguments, clippy::inline_always)]
    fn judge_one<const B: bool, const T: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        given: Option<Given<'_>>,
        (slot, sid, mark): (u16, u32, u64),
        (h, found): (u32, Warmed),
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        let ch = w.change;
        let numbers = Numbers { stream: p.stream, number: p.number, floor: p.floor };
        // What slice 1 leaves out by anything but a name of the path: left
        // out whatever the path names, so it changes nothing, not even the
        // mark (DESIGN 2.5, as corrected at SR2b's review).
        if left_out(p, w) {
            self.out::<B>(ask, mark, fx);
            return;
        }
        // A merge as a batch's item or a whole hand-in's change is not
        // built: left out (spec/SURFACE.md 5.9, what changed, item 1).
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
            self.refuse(ask, w, slot, sid, &numbers, Spot::None, BAD_KEY, Version::ZERO, mark, fx);
            return;
        }
        if T {
            // A ttl on a field write, or on an op or a merge on a field (a
            // merge makes field records, its row there or not), from the
            // ask alone: refused `field-ttl`, a final refusal, logged on a
            // resend. Off, the write is judged as if it had no ttl.
            if ch.path().left() != 0 || w.op == Some(Op::Merge) {
                if rule!("field-records.2", true, off = false) {
                    self.refuse(ask, w, slot, sid, &numbers, Spot::None, FIELD_TTL, Version::ZERO, mark, fx);
                } else {
                    let plain = Write { ttl: 0, ..*w };
                    self.judge_one::<B, false>(c, ask, &plain, given, (slot, sid, mark), (h, found), never, held, fx);
                }
                return;
            }
            // No W before the term's first seal (5.13 pick 1): `retry`.
            if self.expiry.now.is_none() {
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
        // built as before it (counted at the merges' and rooms' review).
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
        // refusal, logged on a resend (spec/SHELL.md 2.6, "Before H4c's
        // switch"; SHAPES question 27).
        if never {
            self.too_large(ask, w, slot, sid, &numbers, spot_of(end.at), mark, fx);
            return;
        }
        // The value at the log end, read once for every rule that needs it
        // (2.5; spec/SURFACE.md 5.6, A2's pick 1): for a field write or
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
        // callgrind, where now it counts 2 (5.11, "As built").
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
            self.read_end(c, end.at, ch.path(), remove, want, held)
        } else {
            EndRead::NOTHING
        };
        if read.gave_back {
            count!(self, compares_given_back);
        }
        if let Some(code) = read.refusal {
            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), code, end.version, mark, fx);
            return;
        }
        // The shape check, before the guard: a field write to a row not
        // there. Off, the field write is taken.
        if rule!("judged-writes.6", !whole && !remove && !end.here, off = false) {
            count!(self, absent);
            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), ABSENT_ROW, end.version, mark, fx);
            return;
        }
        match w.guard {
            Guard::Version(g) => {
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
            // A row's `absent` and `present` (spec/SURFACE.md 5.5, AV),
            // tested on the row's presence at the log end, not on its
            // version: a removed row is not there, though its version is
            // not (0, 0). Off, every guard passes.
            Guard::Absent | Guard::Present => {
                let want = matches!(w.guard, Guard::Present);
                // A field's (`field-guards.1`; spec/SURFACE.md 5.6, A2's
                // pick 2): the field at the log end, there when JavaScript
                // reads anything but `undefined` at its path, and on a row
                // not there no field is. Off, the row's presence, as a
                // whole row's guard reads it.
                let there =
                    if whole { end.here } else { rule!("field-guards.1", end.here && read.there, off = end.here) };
                if rule!("judged-writes.1", there != want, off = false) {
                    count!(self, conflicts);
                    self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
                    return;
                }
            }
            // `expired` (spec/SURFACE.md 5.13 pick 10), on the row's end at
            // the log end, on a field write too: it passes on a row not
            // there, and on one whose end is below W, whose expiry waits;
            // a row with no end, or an end not passed, is `conflict`. A row
            // with an end before the term's first seal is `retry`. Off,
            // every guard passes.
            Guard::Expired => {
                let ends = if end.here { self.end_at(c, end.at) } else { 0 };
                let now = self.expiry.now;
                if ends != 0 && now.is_none() {
                    self.retry::<B>(ask, mark, fx);
                    return;
                }
                let passed = !end.here || now.is_some_and(|now| ends != 0 && ends < now);
                if rule!("judged-writes.1", !passed, off = false) {
                    count!(self, conflicts);
                    self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
                    return;
                }
            }
            // `equals` (spec/SURFACE.md 5.11, the guard's picks 1 to 3):
            // the operand against what JavaScript reads at the log end, the
            // row's value or the field's, compared deeply with an object's
            // keys in any order (`wire::value::equals_in`); a row not there
            // reads `undefined`. Off, every guard passes.
            Guard::Equals(operand) => {
                let equal = if end.here { read.equal } else { operand == [UNDEFINED] };
                if rule!("judged-writes.1", !equal, off = false) {
                    count!(self, conflicts);
                    self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
                    return;
                }
            }
            _ => {}
        }
        if remove && !end.here {
            count!(self, nothing);
            self.nothing(ask, w, slot, sid, &numbers, spot_of(end.at), end.version, mark, fx);
            return;
        }
        // An op (`judged-writes.2`; spec/SURFACE.md 5.6, A2's picks 3 to 9):
        // its result, worked out on what the path holds at the log end,
        // is what the record sets. A bound crossed, or what is there not a
        // number, is refused `conflict`, a final refusal. Off, the operand
        // is logged as a plain set and the op is not worked out.
        // A touch's record sets the row's value at the log end, copied into
        // the judge's room; whether it may hold bytes.
        let mut touched: Option<bool> = None;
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
                    self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), ABSENT_ROW, end.version, mark, fx);
                    return;
                }
                match self.touch_value(c, &ch, end.at, held) {
                    Ok(holds) => touched = Some(holds),
                    Err(RETRY) => {
                        self.retry::<B>(ask, mark, fx);
                        return;
                    }
                    Err(code) => {
                        self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), code, end.version, mark, fx);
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
                            self.merge(c, ask, w, (slot, sid, mark), held, fx);
                            return;
                        }
                        Found::Object => {}
                        _ => {
                            count!(self, conflicts);
                            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), CONFLICT, end.version, mark, fx);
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
                        // else `too-large`, a final refusal. Off, nothing
                        // is checked.
                        if rule!("writer-judging.8", self.too_big(c, &ch, end.at, read.row, held), off = false) {
                            self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), TOO_LARGE, end.version, mark, fx);
                            return;
                        }
                        Some(Made::of(&self.warm.made))
                    }
                    Err(code) => {
                        count!(self, conflicts);
                        self.refuse(ask, w, slot, sid, &numbers, spot_of(end.at), code, end.version, mark, fx);
                        return;
                    }
                }
            }
            _ => None,
        };
        // With a ttl, a whole-row set's record holds the row's end, W +
        // ttl (`writer-time.4`; 5.13 picks 1 and 6).
        let ending = T && !remove && !(B && given.is_some());
        let ends = if ending { self.expiry.now.unwrap_or_default().saturating_add(w.ttl) } else { 0 };
        let w = if B && given.is_some() {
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
        // Whether bytes may sit in the key's records past its applied
        // version (`bp`, 2.3, 2.5).
        if let Some((ve, here)) = after(end.here, whole, remove, v) {
            match end.at {
                At::Row(r) => {
                    let p = c.place_mut(r);
                    if B {
                        let fact =
                            Fact::Place { row: r, end: p.end(), here: p.here_at_end(), bytes: p.bytes_pending() };
                        self.whole.facts.push(fact);
                    }
                    let settled = p.end() == p.applied();
                    let bytes = may_hold(p.bytes_applied(), p.bytes_pending(), settled, holds);
                    // The row's end at the log end moves on a whole-row
                    // write: set with a ttl, else cleared, when it has one
                    // (5.13 pick 6). One test of word 4 on a plain write.
                    let moved = T || (whole && p.ends_at_end());
                    p.set_end(ve, here);
                    p.set_bytes_pending(bytes);
                    // Word 1 and word 4 (DESIGN 2.3).
                    touch!(self.tally, places, 16);
                    if moved {
                        self.end_moved::<B>(c, spot, ends);
                    }
                }
                At::Overlay(o) => {
                    if B {
                        let (end, here) = self.overlay.end(o);
                        self.whole.facts.push(Fact::Overlay { id: o, end, here, bytes: self.overlay.bytes(o) });
                    }
                    let bytes = may_hold(false, self.overlay.bytes(o), false, holds);
                    self.overlay.set_end(o, ve, here);
                    self.overlay.set_bytes(o, bytes);
                    touch!(self.tally, overlay, 0);
                    if T || (whole && self.expiry.ending(o) != 0) {
                        self.end_moved::<B>(c, spot, ends);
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
                    if T {
                        self.end_moved::<B>(c, spot, ends);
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
        let kind = if remove {
            Kind::Remove
        } else if ending {
            Kind::Ending(holds)
        } else {
            Kind::Update(holds)
        };
        self.keep(ask, slot, sid, &numbers, kind, spot, w, v, made, fx);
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
            fx.answers.push(answer(ask, RETRY, None, None, false));
            judged(fx, Verdict::Retry, None, mark);
        }
    }

    /// The end at the log end of the key found at `at`, 0 for none
    /// (`writer-time.4`).
    fn end_at(&self, c: &Chunks, at: At) -> u64 {
        match at {
            At::Row(r) => self.expiry.at_end(c, r),
            At::Overlay(o) => self.expiry.ending(o),
            At::Hole(_) => 0,
        }
    }

    /// The row at `spot`'s end at the log end moves to `ends`, 0 for none
    /// (5.13 pick 6), and with `B` what it was is written down first, so a
    /// batch put back puts it back (`writer-judging.6`).
    #[cold]
    fn end_moved<const B: bool>(&mut self, c: &mut Chunks, spot: Spot, ends: u64) {
        match spot {
            Spot::Row(r) => {
                let (a, was) = self.expiry.of(c, r);
                if B {
                    self.whole.facts.push(Fact::Ending { spot, end: was });
                }
                self.expiry.put(c, r, (a, ends));
            }
            Spot::Overlay(o) => {
                if B {
                    self.whole.facts.push(Fact::Ending { spot, end: self.expiry.ending(o) });
                }
                self.expiry.put_overlay(o, ends);
            }
            Spot::None => {}
        }
    }

    /// A touch's value: the row's value at the log end at `at`, copied
    /// into the judge's room (`warm.made`), for a whole-row set of it with
    /// a new end (spec/SURFACE.md 5.13 pick 7). Gives whether it may hold
    /// bytes, or the refusal of its record, reckoned once the value is
    /// read: `too-large` past an empty batch's room (`writer-judging.8`),
    /// `retry` when it does not fit what is left.
    #[cold]
    fn touch_value(&mut self, c: &Chunks, ch: &wire::change::Change<'_>, at: At, held: &dyn Held) -> Result<bool, u8> {
        let Group { ends, big, overlay, tail, open, warm, room: apply, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (value, may) = end_value(c, at, true, ends, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value else { return Err(ABSENT_ROW) };
        // The one copy of the value, from the log end: the record writer
        // copies it into the batch from here.
        warm.made.clear();
        warm.made.extend_from_slice(value);
        let holds = may
            && Reader::new(&warm.made).value_tags(&mut apply.keys).map_or(true, |(_, tags)| tags & (1 << BYTES) != 0);
        let most = RECORD_MOST + len64(key_bytes(ch)) + len64(&warm.made) + TTL_MORE;
        if rule!("writer-judging.8", most > ROOM_MOST, off = false) {
            return Err(TOO_LARGE);
        }
        if self.fit(most) != Fit::Fits {
            return Err(RETRY);
        }
        Ok(holds)
    }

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
    fn batch(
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

    /// A batch, a room write or a write with a ttl, off the plain write's
    /// path: gives whether the step stops here, a room write that fills
    /// the open batch while it holds records ([`Group::room_write`]), or a
    /// write with a ttl that does not fit what is left of it
    /// ([`Group::ttl_write`]).
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn cold(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        if w.room {
            return self.room_write(c, ask, w, own, never, held, fx);
        }
        if ask.parts.count == 1 {
            return self.ttl_write(c, ask, w, own, never, held, fx);
        }
        self.batch(c, ask, w, own, never, held, fx);
        false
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
    fn room_write(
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
        let too_large = rule!("room-write.2", ROOM_TOO_LARGE, off = TOO_LARGE);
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
        let mut buf = core::mem::take(&mut self.warm.expand);
        let mut steps = core::mem::take(&mut self.warm.steps);
        let mut given = core::mem::take(&mut self.warm.given);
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
            let mut keys = core::mem::take(&mut self.warm.held);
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
            self.warm.held = keys;
        }
        self.warm.expand = buf;
        self.warm.steps = steps;
        self.warm.given = given;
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
        out: &mut alloc::vec::Vec<u8>,
        key: &mut alloc::vec::Vec<u8>,
    ) {
        out.clear();
        let take = |key: &[u8], here: bool, out: &mut alloc::vec::Vec<u8>| {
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
    fn merge(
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
        let mut buf = core::mem::take(&mut self.warm.expand);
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
        self.warm.expand = buf;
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

    /// The overlay A2 timed (feature `overlay`): the write just kept at
    /// `spot` entered at once in its row's pending value, the walk's kept
    /// value of the row, made from the row as applied if it is not yet.
    #[cfg(feature = "overlay")]
    fn enter(&mut self, c: &Chunks, spot: Spot, held: &dyn Held) {
        let at = match spot {
            Spot::Row(r) => At::Row(r),
            Spot::Overlay(o) => At::Overlay(o),
            Spot::None => return,
        };
        let Group { ends, big, overlay, tail, open, .. } = self;
        let mut room = [0; ix(INLINE)];
        end_value(c, at, true, ends, big, overlay, tail, &open.bytes, &mut room, held);
    }

    /// Pushes the tail row of a record just taken, whose answer names
    /// `version`, and with `made` the result an op made, and holds the
    /// overlay entry it names.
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
        made: Option<Made>,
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
        // An item of a client's batch has no answer of its own: the batch's
        // goes on its last row (`whole.rs`).
        if self.whole.on && self.whole.quiet {
            self.tail.push_quiet(row);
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
        // An item of a batch: kept, and the batch answers it once put back
        // (`whole.rs`).
        if self.whole.on {
            self.whole.refuse(Fail::Refused { code });
            return;
        }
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
        self.keep(ask, slot, sid, n, Kind::Refusal(code), spot, w, current.unwrap_or(Version::ZERO), None, fx);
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
        if !self.whole.on && RECORD_MOST + len64(w.change.rows().bytes()) > ROOM_MOST {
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
            // An item of a client's batch: its answer is the batch's
            // (`whole.rs`). A whole hand-in's change rests its own.
            if self.whole.on {
                self.whole.taken.push(Taken { version: v, made: None, verdict: Verdict::Nothing(v), stamped: None });
                if self.whole.quiet {
                    return;
                }
            }
            self.rest(answer(ask, DONE, Some(v), None, false), fx);
            if self.whole.on {
                return;
            }
            judged(fx, Verdict::Nothing(v), None, mark);
            return;
        }
        let rows = w.change.rows();
        // A room write's has a code of its own, so every copy keeps its
        // answer, the record's own version, where a remove of nothing's is
        // its row's version before it (spec/SURFACE.md 5.9, "The answers").
        let room = w.room;
        let outcome = if room { Outcome::RoomNothing } else { Outcome::Nothing };
        let w = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, outcome));
        touch!(self.tally, seqs, 8);
        let at = self.tail.open_mark();
        let kept = Kept::new(n.number, DONE, false, Some(v), None, at);
        if self.whole.on {
            self.whole.notes.push((sid, n.floor, kept));
            let stamped = Some(version_of(w.seq));
            self.whole.taken.push(Taken { version: v, made: None, verdict: Verdict::Nothing(v), stamped });
        } else {
            self.streams.note(sid, Side::End, n.floor, kept, true);
        }
        touch!(self.tally, streams, 8 + size::<Kept>());
        self.keep(ask, slot, sid, n, Kind::Nothing(room), spot, w, v, None, fx);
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
        self.keep(ask, slot, sid, &numbers, Kind::Mark, Spot::None, w, Version::ZERO, None, fx);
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

/// The most bytes `a` can add to the open batch (`links.4`): a record's
/// most past its body, and the bytes it copies, a write's change or a
/// bare mark's slot.
fn most(a: &Ask<'_>) -> u64 {
    match &a.parts.item {
        Item::Write(w) if !w.next.is_empty() || w.room => cold_most(w),
        Item::Write(w) => write_most(w),
        Item::Mark(_) => RECORD_MOST + 2,
    }
}

/// [`most`] of a batch or of a room write, off the plain write's path.
#[cold]
fn cold_most(w: &Write<'_>) -> u64 {
    if w.room {
        room_most(w)
    } else {
        batch_most(w)
    }
}

/// [`most`] of a room write (spec/SURFACE.md 5.9, sizes): for each row
/// given a record's most, the room's step, the row's step and the list's
/// count and the path's, and the row's value, which the change's bytes
/// hold with its key; and a record's most for the outcome record one that
/// makes no record logs. The removes are reckoned as they are made.
fn room_most(w: &Write<'_>) -> u64 {
    let n = keys_of(w.change.value()).unwrap_or(0);
    let room = len64(w.change.rows().bytes());
    RECORD_MOST * (n + 1) + len64(w.change.bytes()) + n * (room + 3)
}

/// [`most`] of a batch, `w` its first write: reckoned whole, each write as
/// alone (spec/SURFACE.md 5.8 pick 6). A write that does not read is left
/// out, so counts nothing. Cold, so a plain write's `most` stays small
/// enough to sit inline in the judge's walk of a step's asks (counted at
/// the batches' review).
#[cold]
fn batch_most(w: &Write<'_>) -> u64 {
    hand_most(w) + w.more().map(|m| m.map_or(0, |m| hand_most(&m))).sum::<u64>()
}

/// The bytes a write's record holds past [`write_most`] when it has a ttl
/// (since slice 4's A3; spec/SURFACE.md 5.13 pick 8): its more-flags byte
/// and its end's `varint`, at most 10.
pub(crate) const TTL_MORE: u64 = 11;

/// [`write_most`] and, for a write with a ttl, [`TTL_MORE`]: a batch's
/// item's and a hand-in's change's most. A single write's ttl is reckoned
/// off the plain write's path (`Group::ttl_write`).
pub(crate) fn hand_most(w: &Write<'_>) -> u64 {
    write_most(w) + if w.ttl != 0 { TTL_MORE } else { 0 }
}

/// The most bytes a write's result can add over its operand: a number is
/// at most a tag and 8 bytes, and an operand at least a tag and 1 byte, so
/// 7 at most, reckoned as 8 (spec/SURFACE.md 5.6, A2's pick 9).
pub(crate) const OP_MORE: u64 = 8;

/// The most bytes the write `w` can add to the open batch: a record's most
/// past its body and its change's bytes, and for an op [`OP_MORE`], since
/// its record holds the result, not the operand. So the record an op makes
/// fits the batch it is judged into (`writer-judging.8`'s first half; off,
/// an op is reckoned as a plain write, and its record may pass the cap).
pub(crate) fn write_most(w: &Write<'_>) -> u64 {
    let more = match w.op {
        None => 0,
        Some(Op::Merge) => return merge_most(w),
        Some(_) => rule!("writer-judging.8", OP_MORE, off = 0),
    };
    RECORD_MOST + len64(w.change.bytes()) + more
}

/// The bytes a merge's field set adds past its key's own value bytes: its
/// path's count and its step's tag (spec/SURFACE.md 5.9, what changed,
/// item 3).
const FIELD_MORE: u64 = 2;

/// [`write_most`] of a merge: a record's most and its change's bytes, for
/// the one record it makes on a row not there, and for each key of its
/// operand a record's most, the row key's bytes and [`FIELD_MORE`], for
/// the field set it makes on a row that is an object (`field-records.1`;
/// spec/SURFACE.md 5.9). So its records fit the batch it is judged into.
/// Off, it is reckoned as a plain write.
#[cold]
fn merge_most(w: &Write<'_>) -> u64 {
    let plain = RECORD_MOST + len64(w.change.bytes());
    let keys = keys_of(w.change.value()).unwrap_or(0);
    let each = RECORD_MOST + len64(w.change.rows().bytes()) + FIELD_MORE;
    rule!("field-records.1", plain + keys * each, off = plain)
}

/// How many keys the object at the front of `value` has; `None` for no
/// value, or one that is not an object.
fn keys_of(value: Option<&[u8]>) -> Option<u64> {
    match part(value?) {
        Ok(Part::Object(f)) => Some(f.left()),
        _ => None,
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

/// Whether slice 1 leaves out `p`'s write `w` by anything but a name of
/// its path: the judge refuses it by [`LEFT_OUT`] before it looks at the
/// path's names or the row, so `bad-key` never wins over it (DESIGN 2.5).
/// Of the guards, `lock` is left out: its bytes and state are A3's fences'
/// (spec/SURFACE.md 5.11, what waits, item 1); `equals` is judged since its
/// bar was met (5.11), and `expired` since A3's first part (5.13 pick 10).
/// An op whose operand or a bound is not a number is left out, and a touch
/// with no ttl (5.13 pick 7):
/// A2 builds ops on numbers (item 6 there). A path naming one of the
/// other eleven inherited names is left out after `bad-key`, by the
/// caller. A deriver's marked write is judged as any write, but a bit 6
/// that does not match the stream's bit 63 is left out, as the whole
/// ask's read refuses it (`check_mark`): the record writers set bit 6
/// from the stream (the deriver's design, 2.9).
fn left_out(p: &AskParts<'_>, w: &Write<'_>) -> bool {
    let ch = &w.change;
    if p.count != 1 || check_mark(p.stream, w.marked).is_err() {
        return true;
    }
    // The guards judged: none, `version`, and since AV a row's `absent`
    // and `present` (spec/SURFACE.md 5.5), since A2 a field's too
    // (`field-guards.1`), since A2's last part `equals` on either (5.11),
    // and since A3's first part `expired` (5.13 pick 10): all but `lock`.
    if matches!(w.guard, Guard::Lock(..)) {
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
/// operand or a bound is not a number. Apart, so the plain write's check
/// stays small.
#[cold]
fn op_left_out(op: Op<'_>, ch: &wire::change::Change<'_>, ttl: u64) -> bool {
    let bound = |b: Option<&[u8]>| b.is_none_or(|b| number_of(b).is_some());
    let bounds = match op {
        Op::Bounded { min, max } => bound(min) && bound(max),
        Op::Add | Op::Max | Op::Min => true,
        // A merge: on a row, its operand an object with a key
        // (spec/SURFACE.md 5.9, what changed, items 1 and 2). One on a
        // field with a ttl is judged on, to be refused `field-ttl` from the
        // ask alone, as any field write with one (5.13 pick 9).
        Op::Merge => {
            return (ch.path().left() != 0 && ttl == 0) || keys_of(ch.value()).is_none_or(|k| k == 0);
        }
        // A touch with no ttl, which would keep the ttl the row was given,
        // which no record holds (spec/SURFACE.md 5.13 pick 7; 7.3 item 26).
        Op::Touch => return ttl == 0,
    };
    !bounds || ch.value().and_then(number_of).is_none()
}

/// What a write's path holds at the log end, as an op reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// Nothing: the row is not there, or the field is missing, its parent
    /// is, or it holds `undefined` (spec/SURFACE.md 5.6, A2's pick 5).
    Missing,
    /// A number, as its bits.
    Number(u64),
    /// An object, which a merge works on (spec/SURFACE.md 5.9).
    Object,
    /// Anything else: a text, an array, bytes, null or a boolean, or a
    /// part of a text or of bytes.
    Other,
}

/// What the judge needs of the value at the log end (`Group::read_end`).
#[derive(Clone, Copy, Debug)]
struct Want<'o> {
    /// `shape-rule.2` is on.
    shape: bool,
    /// A field's `absent`, `present` or `equals` reads the field.
    field: bool,
    /// An op reads what its path holds.
    op: bool,
    /// An `equals` guard's operand, compared with what the path holds.
    equals: Option<&'o [u8]>,
}

/// One read of a key's value at the log end, for every rule that needs
/// it (spec/SURFACE.md 5.6, A2's pick 1).
#[derive(Clone, Copy, Debug)]
struct EndRead {
    /// What `shape-rule.3` or `shape-rule.2` refuses a field write or
    /// remove by.
    refusal: Option<u8>,
    /// Whether the field at the path is there: JavaScript reads anything
    /// but `undefined` there.
    there: bool,
    /// What the path holds, for an op.
    found: Found,
    /// The row's value's length at the log end, 0 when it was not read.
    row: u64,
    /// Whether an `equals` guard's operand is what the path holds.
    equal: bool,
    /// Whether the compare gave its blocks back after it ([`give_back`]),
    /// for the tally.
    gave_back: bool,
}

impl EndRead {
    /// Nothing read: a row not there, or no rule that needs its value.
    const NOTHING: EndRead =
        EndRead { refusal: None, there: false, found: Found::Missing, row: 0, equal: false, gave_back: false };
}

/// The value at the log end of the key found at `at`, when `need` asks for
/// one, and whether bytes may sit in it (DESIGN 2.5, "How the judge reads
/// the log end for `shape-rule.2`" and its correction). A place at its
/// applied version is read in place, its applied value being its log end;
/// a key past it, a place or a key in the overlay, by the walk's fold of
/// its records in the tail (`shape.rs`), whose bytes sit in the open batch
/// or in a batch the caller holds sealed and not yet applied, given by
/// `held`. Past the applied version, `need` false reads only a key whose
/// records may hold bytes, which `shape-rule.3` reads. `None` for no row.
#[allow(clippy::too_many_arguments)]
fn end_value<'a>(
    c: &'a Chunks,
    at: At,
    need: bool,
    ends: &'a mut Ends,
    big: &'a Big,
    overlay: &'a Overlay,
    tail: &'a Tail,
    open: &'a [u8],
    room: &'a mut [u8; ix(INLINE)],
    held: &dyn Held,
) -> (Option<&'a [u8]>, bool) {
    match at {
        At::Row(r) => {
            let p = c.place(r);
            let applied = p.here_applied().then(|| p.value_in(big, room));
            if p.end() == p.applied() {
                (applied, p.bytes_applied())
            } else if need || p.bytes_pending() {
                (ends.fold(Spot::Row(r), applied, tail, overlay, open, held), p.bytes_pending())
            } else {
                (None, false)
            }
        }
        At::Overlay(o) => {
            let bytes = overlay.bytes(o);
            if need || bytes {
                (ends.fold(Spot::Overlay(o), None, tail, overlay, open, held), bytes)
            } else {
                (None, false)
            }
        }
        At::Hole(_) => (None, false),
    }
}

impl Group {
    /// The value at the log end of a key there, found at `at`, read once
    /// for what `want` asks of a write or (with `remove`) a remove at
    /// `path` (spec/SURFACE.md 5.6, A2's pick 1). For a field: what
    /// `shape-rule.3` and `shape-rule.2` refuse (DESIGN 2.5): `bad-shape`
    /// for a write that steps below bytes by a name that is not an index
    /// or `length`, which `wire`'s edits refuse (`Inherited`) and `data` 5
    /// does not (`shape-rule.3`, V5-50, judged first); then, with `shape`
    /// on, `bad-shape` or `sparse-hole` by the kinds of the path's parents
    /// (`shape-rule.2`, V5-59). `shape-rule.3` reads only where bytes may
    /// sit: `ba` for a place at its applied version, `bp` or the overlay's
    /// flag past it. So the judge refuses exactly what the log end refuses
    /// (V5-48). Then whether the field is there, and what it holds for an
    /// op, or for a whole row what the row holds; and whether an `equals`
    /// guard's operand is what the path holds (5.11), compared in the
    /// group's room for keys, which after the compare gives back what it
    /// kept past [`COMPARED_KEPT`] ([`give_back`]).
    fn read_end<'s>(
        &mut self,
        c: &Chunks,
        at: At,
        path: impl FieldPath<'s>,
        remove: bool,
        want: Want<'_>,
        held: &dyn Held,
    ) -> EndRead {
        let Group { ends, big, overlay, tail, open, room: apply, .. } = self;
        let mut room = [0; ix(INLINE)];
        let need = want.shape || want.field || want.op || want.equals.is_some();
        let (value, bytes) = end_value(c, at, need, ends, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value else { return EndRead::NOTHING };
        let mut read = EndRead { row: len64(value), ..EndRead::NOTHING };
        if path.step_count() == 0 {
            read.found = found(Ok(Leaf::Value(value)));
            if let Some(operand) = want.equals {
                read.equal = equals_in(value, operand, &mut apply.keys);
                read.gave_back = give_back(&mut apply.keys);
            }
            return read;
        }
        // What JavaScript reads at the path, read only when a rule needs
        // it. Off, the field write is taken, and the apply's fold refuses
        // it and changes nothing.
        let field = want.field || want.op;
        let leaf = ((!remove && bytes) || field).then(|| leaf_at(value, path));
        if rule!("shape-rule.3", !remove && bytes && matches!(leaf, Some(Err(Refused::Inherited))), off = false) {
            read.refusal = Some(BAD_SHAPE);
            return read;
        }
        if want.shape {
            read.refusal = match shape_at(value, path, remove) {
                Ok(Shape::Fits) => None,
                Ok(Shape::BadShape) => Some(BAD_SHAPE),
                Ok(Shape::SparseHole) => Some(SPARSE_HOLE),
                Err(why) => panic!("shape-rule.2: a row at the log end does not read: {why:?}"),
            };
        }
        // The field is there when JavaScript reads a value but
        // `undefined`, or a part of a text or of bytes. A name below bytes
        // that is not an index or `length` reads a prototype's, which is
        // there.
        if let (true, Some(leaf)) = (field, leaf) {
            read.there = match leaf {
                Ok(Leaf::Undefined) => false,
                Ok(Leaf::Value(v)) => v != [UNDEFINED],
                Ok(Leaf::Number(_) | Leaf::Unit(_)) | Err(_) => true,
            };
            read.found = found(leaf);
            // A field's `equals` (`field-guards.1`; 5.11, the guard's pick
            // 3): what JavaScript reads at the path. Off, the row's value,
            // as a row's `equals` reads it.
            if let Some(operand) = want.equals {
                let keys = &mut apply.keys;
                read.equal =
                    rule!("field-guards.1", equal_at(leaf, operand, keys), off = equals_in(value, operand, keys));
                read.gave_back = give_back(keys);
            }
        }
        read
    }

    /// Whether an op's result, in `self.warm.made`, would make a record
    /// past 1 MiB, or for the field write `ch` a row past 64 MiB, the
    /// units V5-59 read (`writer-judging.8`; spec/SURFACE.md 5.6, A2's
    /// pick 9). The row's value at the log end was `row` bytes long. A
    /// field's result grows the row by at most its path's names, a few
    /// bytes a step and the result; only when that could pass 64 MiB is
    /// the row after it made, to measure. The record's half is reached only
    /// by a hand-in's op that could never fit any batch, judged while the
    /// batch before waits (spec/SHELL.md 2.6, item 5): everywhere else the
    /// cap has reckoned the op's change and 8 bytes more ([`OP_MORE`]),
    /// which holds the record (`tests/cap.rs`).
    fn too_big(&mut self, c: &Chunks, ch: &wire::change::Change<'_>, at: At, row: u64, held: &dyn Held) -> bool {
        let made = len64(&self.warm.made);
        if RECORD_MOST + len64(key_bytes(ch)) + made > CAP {
            return true;
        }
        let path = ch.path();
        if path.left() == 0 {
            return made > ROW_CAP;
        }
        // A step adds at most its name's length's varint, the object's
        // tag and its count's varint growing, past the name itself.
        if row + len64(path.bytes()) + path.left() * STEP_MORE + made <= ROW_CAP {
            return false;
        }
        self.row_after(c, path, at, held) > ROW_CAP
    }

    /// The length of the row at `at` after the op's result in
    /// `self.warm.made` is set at `path`, as the apply's fold makes it.
    #[cold]
    fn row_after<'s>(&mut self, c: &Chunks, path: impl FieldPath<'s>, at: At, held: &dyn Held) -> u64 {
        let Group { ends, big, overlay, tail, open, warm, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (value, _) = end_value(c, at, true, ends, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value else { return len64(&warm.made) };
        warm.edit.clear();
        match set_at(value, path, &warm.made, &mut warm.edit) {
            Ok(Edit::Changed) => len64(&warm.edit),
            // The same value, or one the fold refuses: the row as it is.
            Ok(Edit::Same) | Err(_) => len64(value),
        }
    }
}

/// What a group's room for keys keeps warm of the blocks an `equals`
/// compare keeps there, its members and their order: 64 KiB, about 2,000
/// keys out of step at 32 bytes a key past 16 keys an object, or 4,000 in
/// objects of 16 keys or fewer at 16 bytes a key (spec/SURFACE.md 5.11,
/// "Fixed at `equals`' review"). The builder's: a compare of any size runs,
/// and past this one gives its blocks back after it, so one large compare
/// does not hold them for good. Not a cap a user reads.
pub const COMPARED_KEPT: u64 = 64 << 10;

/// The most bytes one step of a field path adds to a row past its name:
/// its name's length (a varint, at most 5), the object's tag, and its
/// count's varint growing (at most 5).
const STEP_MORE: u64 = 16;

/// After an `equals` compare in `keys`, the group's room for keys: what the
/// compare kept there past [`COMPARED_KEPT`] goes back, and whether it did,
/// for the tally (CP1), so one large compare does not hold its blocks for
/// the group's life (spec/SURFACE.md 5.11, "Fixed at `equals`' review"). A
/// smaller one keeps them warm. Called inside the read, where its answer
/// is made: called by the caller after it, the step moved the read's
/// answer across the call, 13 instructions a guarded write more.
#[inline]
fn give_back(keys: &mut Keys) -> bool {
    keys.give_back_past(COMPARED_KEPT)
}

/// Whether `operand`, an `equals` guard's value, is what JavaScript reads
/// at a field's path (spec/SURFACE.md 5.11, the guard's pick 3): a value
/// compared deeply, an object's keys in any order; `undefined` where the
/// field is missing or below a parent that holds no such name; a part of a
/// text or of bytes (a `length`, a unit, a byte) as `Object.is` compares
/// it. A name a prototype holds never equals.
fn equal_at(leaf: Result<Leaf<'_>, Refused>, operand: &[u8], keys: &mut Keys) -> bool {
    match leaf {
        Ok(Leaf::Value(v)) => equals_in(v, operand, keys),
        Ok(leaf) => leaf.is(operand),
        Err(_) => false,
    }
}

/// What an op reads in what JavaScript reads at its path.
fn found(leaf: Result<Leaf<'_>, Refused>) -> Found {
    match leaf {
        Ok(Leaf::Undefined) => Found::Missing,
        Ok(Leaf::Value(v)) => match part(v) {
            Ok(Part::Undefined) => Found::Missing,
            Ok(Part::Int(n)) => Found::Number(of_i32(n)),
            Ok(Part::Float(bits)) => Found::Number(bits),
            Ok(Part::Object(_)) => Found::Object,
            _ => Found::Other,
        },
        // A text's `length` or unit, bytes' `length` or byte: a part of a
        // value, which a write there does not keep as the number it is.
        Ok(Leaf::Number(_) | Leaf::Unit(_)) | Err(_) => Found::Other,
    }
}

/// The number the op `op` makes with `operand`, the change's value, on
/// `found`, what its path holds at the log end, as JavaScript's numbers
/// do (`wire::op`); or the code it is refused by (spec/SURFACE.md 5.6, A2's
/// picks 3 to 6).
fn work(op: Op<'_>, operand: u64, found: Found) -> Result<u64, u8> {
    let now = match found {
        Found::Number(n) => Some(n),
        // `judged-writes.3`: what is missing starts from its identity: add
        // from 0, max and min from the operand. Off, it is refused
        // `conflict`.
        Found::Missing => {
            if rule!("judged-writes.3", false, off = true) {
                return Err(CONFLICT);
            }
            None
        }
        // What is not a number: `conflict`, the lean of the kernel page's
        // 7.3 item 11 until the owner answers.
        Found::Other | Found::Object => return Err(CONFLICT),
    };
    let made = match (op, now) {
        (Op::Add | Op::Bounded { .. }, n) => add(n.unwrap_or(0), operand),
        (Op::Max, Some(n)) => max(n, operand),
        (Op::Min, Some(n)) => min(n, operand),
        (Op::Max | Op::Min, None) => operand,
        // A merge is expanded by the judge, and a touch logs the row as it
        // stands: neither is worked here.
        (Op::Merge | Op::Touch, _) => return Err(CONFLICT),
    };
    // A bound crossed by JavaScript's `<` and `>`: a result equal to one is
    // taken, and `NaN` crosses none; a `min` above the `max` refuses every
    // result.
    if let Op::Bounded { min: lo, max: hi } = op {
        let (lo, hi) = (lo.and_then(number_of), hi.and_then(number_of));
        let empty = matches!((lo, hi), (Some(l), Some(h)) if less(h, l));
        if empty || lo.is_some_and(|l| less(made, l)) || hi.is_some_and(|h| less(h, made)) {
            return Err(CONFLICT);
        }
    }
    Ok(made)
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
