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
//! 3. the shape check: a field write to a row not there at the log end is
//!    refused `absent-row` (`judged-writes.6`);
//! 4. the version guard against the log-end version, else (0, 0)
//!    (`judged-writes.1`); a failed one is refused `conflict` with the
//!    version the row holds;
//! 5. a remove of nothing: a record with no change, answered done with the
//!    row's version as it stands (`judged-writes.4`);
//! 6. the take: the record into the open batch, the log-end facts set on
//!    the place, or in the overlay for a key with no place, the mark
//!    raised and the answer kept.
//!
//! A call, step 1 of the design's order, and a live run's `retry`, step 4,
//! are stage D: no ask the door takes is a call yet.
//!
//! **A final refusal** (`client-sessions.7`): a first send's leaves no
//! record, and its answer rests on the log end it was judged on; a
//! resend's is logged as an outcome record. A `skipped` rests the same way.
//! Until step B6 seals batches, the log end's newest records are the open
//! batch's: an answer that rests on them waits in the group
//! ([`crate::Group::waiting`]), and one that rests on no record goes at
//! once. Nothing empties the open batch before step B6, so once a record
//! is open every such answer waits. Nor does anything count as committed:
//! the judge keeps each answer at `OPEN`, naming no entry, and only step
//! B6's append and commit give it one, so a repeat always waits before
//! B6, even once its record's entry is applied (`stream-numbers.8`).
use rule::rule;
use wire::ask::{AskParts, Guard};
use wire::change::Type;
use wire::edit::names_inherited;
use wire::num::{ix, len64};
use wire::record::{Numbers, Outcome};
use wire::value::{depth, find_tag, ARRAY, BYTES, DEPTH_MAX};
use wire::Version;

use crate::batch::Put;
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Verdict};
use crate::end::{after, end_of, At, Store, Warmed};
use crate::group::Group;
use crate::index::{hash, Id};
use crate::input::Ask;
use crate::place::KeyWords;
use crate::streams::{committed, Kept, OPEN};

/// The code the judge refuses what slice 1 leaves out with. It is no code
/// of SHAPES 11.7 and never ships: their names are owed to the slice's
/// page, and a name users read is the owner's (the kernel's design, 7.3
/// item 6).
pub const LEFT_OUT: u8 = 255;

/// Done (SHAPES 11.7: 0).
const DONE: u8 = 0;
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

impl Group {
    /// E2, E4: warms the asks, then judges each in order.
    pub(crate) fn asks(&mut self, c: &mut Chunks, asks: &[Ask<'_>], fx: &mut Effects) {
        self.warm(c, asks);
        for (ask, k) in asks.iter().zip(0u32..) {
            self.judge(c, ask, k, fx);
        }
    }

    /// The passes of the warming.
    fn warm(&mut self, c: &Chunks, asks: &[Ask<'_>]) {
        let Group { index, warm, .. } = self;
        warm.hashes.clear();
        warm.found.clear();
        for a in asks {
            warm.hashes.push(hash(key_of(a)));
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

    /// Judges the `k`th ask of the step.
    fn judge(&mut self, c: &mut Chunks, ask: &Ask<'_>, k: u32, fx: &mut Effects) {
        let p = &ask.parts;
        let ch = p.write.change;
        let mask = u16::try_from(self.opts.slots - 1).expect("kernel: at most 65,536 slots");
        // The slot from the partition's step alone. Off, from the whole row
        // key, so two rows of one partition may part.
        let slot = rule!("record-key.1", ch.slot(mask), off = wire::slot::slot_of(ch.rows().bytes(), mask));
        let sid = self.streams.find(slot, p.stream);
        let mark = self.streams.mark(sid);
        // A repeat is never judged again. Off, it is judged as new.
        if rule!("stream-numbers.7", p.number <= mark, off = false) {
            self.repeat(ask, sid, mark, fx);
            return;
        }
        // A number before above the mark: a number between is missing.
        // Off, no gap check.
        if rule!("stream-numbers.6", p.before > mark, off = false) {
            count!(self, gaps);
            fx.answers.push(answer(ask, GAP, None, None, false));
            judged(fx, Verdict::Gap, None, mark);
            return;
        }
        if left_out(p) {
            fx.answers.push(answer(ask, LEFT_OUT, None, None, false));
            judged(fx, Verdict::Refused(LEFT_OUT), None, mark);
            return;
        }
        let remove = ch.ty() == Type::Remove;
        let whole = ch.path().left() == 0;
        let key = KeyWords::pack(ch.rows().bytes());
        let h = self.warm.hashes[ix(k)];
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
        // The shape check, before the guard: a field write to a row not
        // there. Off, the field write is taken.
        if rule!("judged-writes.6", !whole && !remove && !end.here, off = false) {
            count!(self, absent);
            self.refuse(ask, slot, sid, &numbers, ABSENT_ROW, end.version, mark, fx);
            return;
        }
        if let Guard::Version(g) = p.write.guard {
            if g == Version::ZERO && end.version == Version::ZERO {
                count!(self, never_written);
            }
            // The guard is tested at the log end. Off, every guard passes.
            if rule!("judged-writes.1", g != end.version, off = false) {
                count!(self, conflicts);
                self.refuse(ask, slot, sid, &numbers, CONFLICT, end.version, mark, fx);
                return;
            }
        }
        if remove && !end.here {
            count!(self, nothing);
            self.nothing(ask, slot, sid, &numbers, end.version, mark, fx);
            return;
        }
        let (s, wrote) = self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch));
        written(self, wrote, len64(ch.bytes()));
        let v = version_of(s);
        if let Some((ve, here)) = after(end.here, whole, remove, v) {
            match end.at {
                At::Row(r) => c.place_mut(r).set_end(ve, here),
                At::Overlay(o) => self.overlay.set_end(o, ve, here),
                At::Hole(hole) => {
                    let id = self.overlay.put(key.key(), h, ve, here);
                    self.index.put(hole, Id::Overlay(id));
                }
            }
        }
        let kept = Kept { number: p.number, code: DONE, skipped: false, version: Some(v), current: None, at: OPEN };
        self.streams.get_mut(sid).end.note(p.floor, kept, true);
        self.waits.push(answer(ask, DONE, Some(v), None, false));
        judged(fx, Verdict::Taken(v), Some(v), p.number);
    }

    /// An ask at or below its stream's mark: its kept answer once that has
    /// committed, or `skipped` once it is not kept.
    fn repeat(&mut self, ask: &Ask<'_>, sid: u32, mark: u64, fx: &mut Effects) {
        count!(self, repeats);
        match self.streams.get(sid).end.kept(ask.parts.number) {
            Some(k) => {
                if k.at == OPEN || k.at > self.applied {
                    count!(self, repeats_tail);
                }
                let a = answer(ask, k.code, k.version, k.current, k.skipped);
                if committed(&k, self.applied) {
                    fx.answers.push(a);
                } else {
                    self.waits.push(a);
                }
            }
            None => self.rest(answer(ask, DONE, None, None, true), fx),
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
        let (s, wrote) = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Refusal(code)));
        written(self, wrote, 0);
        let kept = Kept { number: n.number, code, skipped: false, version: None, current, at: OPEN };
        self.streams.get_mut(sid).end.note(n.floor, kept, true);
        self.waits.push(answer(ask, code, None, current, false));
        judged(fx, verdict, Some(version_of(s)), n.number);
    }

    /// A remove of a row not there at the log end: a record with no change,
    /// answered done with the row's version as it stands. Off, nothing is
    /// logged, and the answer rests on the log end (plant G2).
    #[allow(clippy::too_many_arguments)]
    fn nothing(&mut self, ask: &Ask<'_>, slot: u16, sid: u32, n: &Numbers, v: Version, mark: u64, fx: &mut Effects) {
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
        let (s, wrote) = self.open.put(&mut self.seq, slot, n, Put::Outcome(&rows, Outcome::Nothing));
        written(self, wrote, 0);
        let kept = Kept { number: n.number, code: DONE, skipped: false, version: Some(v), current: None, at: OPEN };
        self.streams.get_mut(sid).end.note(n.floor, kept, true);
        self.waits.push(answer(ask, DONE, Some(v), None, false));
        judged(fx, Verdict::Nothing(v), Some(version_of(s)), n.number);
    }

    /// Sends an answer that rests on the log end it was judged on: it
    /// waits while the open batch holds records, and goes at once when no
    /// record is past the applied index.
    fn rest(&mut self, a: Answer, fx: &mut Effects) {
        if self.open.count > 0 {
            self.waits.push(a);
        } else {
            fx.answers.push(a);
        }
    }
}

/// The bytes of an ask's row key: its change's row steps.
fn key_of<'a>(a: &Ask<'a>) -> &'a [u8] {
    a.parts.write.change.rows().bytes()
}

/// Whether slice 1 leaves this ask out: the judge refuses it by
/// [`LEFT_OUT`] before it looks at the row.
fn left_out(p: &AskParts<'_>) -> bool {
    let w = &p.write;
    let ch = &w.change;
    if p.count != 1 || w.mark.is_some() || !matches!(w.guard, Guard::None | Guard::Version(_)) {
        return true;
    }
    if ch.ty() == Type::Insert || ch.at().is_some() || names_inherited(ch.path()) {
        return true;
    }
    let Some(value) = ch.value() else { return false };
    if !matches!(find_tag(value, &[ARRAY, BYTES]), Ok(None)) {
        return true;
    }
    // A whole-row value read strictly nests 60 deep at most; a field write
    // adds an object for each step of its path.
    let steps = ch.path().left();
    steps > 0 && depth(value).map_or(true, |d| steps.saturating_add(u64::from(d)) > u64::from(DEPTH_MAX))
}

/// A record's version: its slot sequence under epoch 0 (`row-version.1`).
fn version_of(seq: u64) -> Version {
    match Version::new(0, seq) {
        Ok(v) => v,
        Err(why) => panic!("row-version.1: a slot's sequence {seq} has no version: {why:?}"),
    }
}

/// An answer to `ask`.
fn answer(ask: &Ask<'_>, code: u8, version: Option<Version>, current: Option<Version>, skipped: bool) -> Answer {
    Answer { reply: ask.reply, copy: ask.parts.copy, code, version, current, skipped, server: None }
}

/// The judgement the simulator's `judge` monitor reads, when the tally is
/// built.
#[cfg(feature = "tally")]
fn judged(fx: &mut Effects, verdict: Verdict, stamped: Option<Version>, mark: u64) {
    fx.judged.push(crate::effect::Judged { verdict, stamped, mark });
}

#[cfg(not(feature = "tally"))]
#[inline]
fn judged(_: &mut Effects, _: Verdict, _: Option<Version>, _: u64) {}

/// Counts the bytes a record wrote into the open batch, and the change's
/// bytes it copied from the ask (CP2), when the tally is built.
#[cfg(feature = "tally")]
fn written(g: &mut Group, wrote: u64, copied: u64) {
    g.tally.batch_bytes += wrote;
    g.tally.change_bytes += copied;
    g.tally.records += 1;
}

#[cfg(not(feature = "tally"))]
#[inline]
fn written(_: &mut Group, _: u64, _: u64) {}
