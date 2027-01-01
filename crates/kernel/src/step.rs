//! A method that acts alone, in the judge (`method-steps.2` to `.5`;
//! spec/STEPS.md): one question of a step, as SHAPES 10.2 draws it.
//!
//! **A question is judged as a batch is** (`whole.rs`): the step's writes
//! so far, in order, each in the slot leader's own stream, each reading the
//! log end with those before it. A look then reads its rows and everything
//! is put back. An end that stands is kept: its records are one batch's,
//! none of them has an answer of its own, and the call is answered once the
//! log end it was judged on has committed, also when it wrote nothing. A
//! write refused stops the question, which is put back whole, so a merge or
//! a room write in it puts nothing back by itself.
//!
//! **The watch** ([`Watch`]). A step's first question puts its call on the
//! open batch's list, with its slot. From then on each record with a change
//! that joins the slot's log end marks it, whoever wrote it, and a dropped
//! batch marks every step on the list, since what it took back was at the
//! log end each of them read. A question of a step so marked is a clash,
//! before anything of it is judged. A record put back takes its mark with
//! it, so a batch refused, and the step's own looks, mark nothing. A plain
//! write pays one test, that the list is empty.
//!
//! **Behind.** A question may go behind the one before it, the end of the
//! step before it in its line: it is skipped when that one did not stand.
//!
//! **What it says** goes in [`Effects::said`], as the main thread reads it.

use alloc::vec::Vec;

use rule::rule;
use wire::ask::{AskParts, Item, Write};
use wire::change::Steps;
use wire::code::DONE;
use wire::edit::reach;
use wire::num::{ix, len64, put_varint};
use wire::step::{said, Question};
use wire::value::UNDEFINED;
use wire::version::put_position;
use wire::Version;

use crate::batch::{Fit, Watch, ROOM_MOST};
use crate::chunks::Chunks;
use crate::effect::Effects;
use crate::end::{end_of, Store};
use crate::end_value::end_value;
use crate::group::Group;
use crate::input::{Ask, Held};
use crate::judge::{count, judged, version_of, CONFLICT, CROSS_PARTITION, FENCED, LEFT_OUT, TOO_LARGE};
use crate::place::{KeyWords, INLINE};
use crate::reckon::item_most;
use crate::run_stream::{Part, RETRY};
use crate::streams::{Side, OWN};
use crate::whole::Fail;

/// Why a question does not stand.
enum Not {
    /// By what is said, with nothing after it.
    Said(u8),
    /// Its write at this place is refused by a code, with the version a
    /// `conflict` or a `fenced` names.
    Refused(u64, u8, Version),
    /// The open batch has no room for it now, and is to be sealed first.
    Full,
}

impl Group {
    /// One question of a step. What it says is in `fx.said`; none, with
    /// `fx.full`, when the open batch must be sealed first and the same
    /// question asked again.
    ///
    /// # Panics
    /// On a look that reads past its call's partition: the caller's fault.
    pub(crate) fn question(&mut self, c: &mut Chunks, q: &Question<'_>, held: &dyn Held, fx: &mut Effects) {
        let stood = core::mem::replace(&mut self.stood, false);
        // Behind an end that did not stand, a step goes no further: its
        // handler runs again after that one's.
        let done = if q.behind && !stood { Err(Not::Said(said::SKIPPED)) } else { self.asked(c, q, held, fx) };
        match done {
            Ok(()) => self.stood = true,
            Err(Not::Said(what)) => fx.said.push(what),
            Err(Not::Refused(at, code, version)) => {
                fx.said.clear();
                fx.said.push(said::REFUSED);
                put_varint(&mut fx.said, at);
                fx.said.push(code);
                let named = matches!(code, CONFLICT | FENCED);
                fx.said.push(u8::from(named));
                if named {
                    put_position(&mut fx.said, version);
                }
            }
            Err(Not::Full) => {
                fx.said.clear();
                fx.full = Some(0);
                self.stood = stood;
            }
        }
    }

    fn asked(&mut self, c: &mut Chunks, q: &Question<'_>, held: &dyn Held, fx: &mut Effects) -> Result<(), Not> {
        // A question whose call does not run here in this term is late: a
        // loss empties the runs (`stream-numbers.13`).
        let run = self.calls.find(q.link, q.ask).filter(|i| self.calls.goes(*i));
        let Some(i) = run else { return Err(Not::Said(said::LATE)) };
        let slot = self.calls.at(i).1;
        self.watched(q, slot)?;
        let (mut most, mut outside, mut last) = (0, None, 0);
        let (mut walk, mut k) = (q.writes, 0);
        while let Some(w) = walk.write() {
            most += item_most(&w);
            if outside.is_none() && !Part::of(&w.change.rows()).is_some_and(|p| self.calls.is_on(i, &p)) {
                outside = Some(k);
            }
            last += u64::from(most <= ROOM_MOST);
            k += 1;
        }
        if let Some(at) = outside {
            return Err(Not::Refused(at, CROSS_PARTITION, Version::ZERO));
        }
        // It is never split (`links.4`): it waits for the seal whole, or is
        // refused at the write past any batch's room.
        match self.fit(most) {
            Fit::Fits => {}
            _ if most > ROOM_MOST => return Err(Not::Refused(last, TOO_LARGE, Version::ZERO)),
            _ => return Err(Not::Full),
        }
        if self.open.level != crate::full::Level::Room {
            if let Some(at) = crate::full::first(q.writes) {
                return Err(Not::Refused(at, crate::full::DISK_FULL, Version::ZERO));
            }
        }
        let undo = self.undo_mark(slot);
        fx.said.push(said::STANDS);
        self.whole.begin();
        self.whole.within = true;
        // One test of the group's flag a question, none a write.
        let refused = if self.keeps_rows {
            self.tried::<false>(c, i, q, held, fx)
        } else {
            self.tried::<true>(c, i, q, held, fx)
        };
        self.whole.within = false;
        self.whole.on = false;
        if let Some((at, w)) = refused {
            self.undo_batch(c, undo);
            return Err(match self.whole.fail {
                // It wrote more than its bytes say (a touch, a room write).
                // From an empty batch it never fits.
                None if undo.open.count() == 0 => {
                    Not::Refused(at, if w.room { crate::judge::ROOM_TOO_LARGE } else { TOO_LARGE }, Version::ZERO)
                }
                None => Not::Full,
                Some(Fail::LeftOut) => Not::Refused(at, LEFT_OUT, Version::ZERO),
                Some(Fail::Retry) => Not::Refused(at, RETRY, Version::ZERO),
                Some(Fail::Refused { code }) => Not::Refused(at, code, self.named(c, &w, slot, code).1),
            });
        }
        let Some(end) = q.end else {
            let wrote = self.tail.pushed() > undo.tail.pushed();
            // A step's own writes are on what it reads. Off, they are not.
            let own = rule!("method-steps.2", true, off = false);
            if wrote && !own {
                self.undo_batch(c, undo);
            }
            self.look(c, i, q, undo.seq, held, fx);
            if wrote && own {
                self.undo_batch(c, undo);
            }
            return Ok(());
        };
        self.open.watch.retain(|w| (w.link, w.ask) != (q.link, q.ask));
        // The last note is the stream's: each one's floor is its number.
        if let Some(&(sid, floor, kept)) = self.whole.notes.last() {
            self.streams.note(sid, Side::End, floor, kept, true);
        }
        for t in &self.whole.taken {
            judged(fx, t.verdict, t.stamped, t.stamped.map_or(0, Version::seq));
        }
        let logged = self.tail.pushed() > undo.tail.pushed();
        if logged {
            self.calls.wrote(i, version_of(self.seq.end(slot)));
        }
        // The answer waits for the log end the step was judged on. Off, a
        // step that wrote nothing is answered at once.
        if rule!("method-steps.5", true, off = logged) {
            self.calls.rest(i, self.tail.newest(self.open.count));
        }
        self.calls.end(i, end.code, end.value, &self.tail, fx);
        Ok(())
    }

    /// The watch: a try's first question starts it again, and one of a step
    /// whose slot has changed since is a clash (`method-steps.4`).
    fn watched(&mut self, q: &Question<'_>, slot: u16) -> Result<(), Not> {
        let watch = &mut self.open.watch;
        let new = Watch { link: q.link, ask: q.ask, slot, moved: 0 };
        let Some(w) = watch.iter_mut().find(|w| (w.link, w.ask) == (q.link, q.ask)) else {
            watch.push(new);
            return Ok(());
        };
        if q.first {
            *w = new;
        }
        if rule!("method-steps.4", w.moved != 0, off = false) {
            count!(self, steps_clashed);
            return Err(Not::Said(said::CLASH));
        }
        Ok(())
    }

    /// Judges the question's writes in order, each at the log end with
    /// those before it, and says each one's result. Gives the first that is
    /// not taken: its refusal is in `whole.fail`, or none when it does not
    /// fit the open batch.
    fn tried<'q, const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        i: u32,
        q: &Question<'q>,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> Option<(u64, Write<'q>)> {
        let (mut walk, mut at) = (q.writes, 0);
        while let Some(w) = walk.write() {
            // Only the guard the write carries. Off, not even that.
            let w = Write { guard: rule!("writer-judging.9", w.guard, off = wire::ask::Guard::None), ..w };
            let ask = self.own_ask(i, w);
            let from = len64(&self.whole.taken);
            if w.room && !ROWLESS {
                self.room_write(c, &ask, &w, false, held, fx);
            } else if !self.step_item::<ROWLESS>(c, &ask, &w, held, fx) {
                // Its stream's check passes a write in the own stream. Off
                // (`stream-numbers.12`), it may answer it.
                self.whole.refuse(Fail::LeftOut);
            }
            if fx.full.take().is_some() || self.whole.fail.is_some() {
                return Some((at, w));
            }
            let made = self.whole.taken.last().filter(|_| len64(&self.whole.taken) > from).and_then(|t| t.made);
            fx.said.extend_from_slice(made.as_ref().map_or(&[UNDEFINED][..], |m| m.bytes()));
            at += 1;
        }
        None
    }

    /// The ask one write of a step is judged as: with the token of its call,
    /// at `i`, in the slot leader's own stream, numbered by the slot's next
    /// sequence, which its record takes, its floor that number.
    #[cfg_attr(not(feature = "switch"), allow(unused_variables))]
    fn own_ask<'w>(&self, i: u32, w: Write<'w>) -> Ask<'w> {
        let (reply, slot) = self.calls.at(i);
        let next = self.seq.end(slot) + 1;
        // Off, it has its call's stream and number, and a floor of 0.
        let as_call = || self.calls.numbers(i);
        let (stream, number, floor) = rule!("stream-numbers.12", (OWN, next, next), off = as_call());
        Ask { reply, parts: AskParts { stream, number, floor, copy: 0, before: 0, count: 1, item: Item::Write(w) } }
    }

    /// What a look reads, at the log end as it stands: `before` is the
    /// slot's last sequence before the step's own writes.
    fn look(&mut self, c: &Chunks, i: u32, q: &Question<'_>, before: u64, held: &dyn Held, fx: &mut Effects) {
        let mut walk = q.reads;
        while let Some(l) = walk.look() {
            assert!(
                Part::of(&l.key).is_some_and(|p| self.calls.is_on(i, &p)),
                "kernel: a step's read past the partition its call is on is the caller's fault (method-steps.9)"
            );
            let key = l.key.bytes();
            if !l.partition {
                self.put_row(c, key, l.path, before, held, &mut fx.said);
                continue;
            }
            let (mut keys, mut room) = core::mem::take(&mut self.whole.walked);
            self.room_held(c, &key[1..], (&[], &[]), &mut keys, &mut room);
            put_varint(&mut fx.said, crate::whole::keys(&keys).map(|_| 1).sum());
            for key in crate::whole::keys(&keys) {
                fx.said.extend_from_slice(key);
                self.put_row(c, key, Steps::NONE, before, held, &mut fx.said);
            }
            self.whole.walked = (keys, room);
        }
    }

    /// Appends the row of `key` whole, with no version, as a check reads it.
    pub(crate) fn put_whole(&mut self, c: &Chunks, key: &[u8], held: &dyn Held, out: &mut Vec<u8>) {
        self.put_row(c, key, Steps::NONE, 0, held, out);
    }

    /// Appends the row of `key`, a row key's bytes, at the log end, as a
    /// step reads it (SHAPES 10.2): not there; or its version and value; or
    /// its value alone when its newest record is past `before`, the slot's
    /// last sequence before the step's own writes. With a `path`, how much
    /// of it is left and the value it reaches, in place of the row's.
    fn put_row(&mut self, c: &Chunks, key: &[u8], path: Steps<'_>, before: u64, held: &dyn Held, out: &mut Vec<u8>) {
        let h = self.index.hash(key);
        let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
        let end = end_of(store, h, &KeyWords::pack(key), self.index.first(h), false);
        let Group { walk, big, overlay, tail, open, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (value, _) = end_value(c, end.at, end.here, walk, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value.filter(|_| end.here) else { return out.push(said::GONE) };
        if end.version.seq() > before {
            out.push(said::WROTE);
        } else {
            out.push(said::ROW);
            put_position(out, end.version);
        }
        if path.left() == 0 {
            return out.extend_from_slice(value);
        }
        let (left, value) = reach(value, path).expect("a row's bytes parse (strict decode)");
        put_varint(out, left);
        out.extend_from_slice(value);
    }
}

const _: () = assert!(DONE == 0, "an end's code 0 is a return value (SHAPES 10.2)");
