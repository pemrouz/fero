//! Hand-ins (DESIGN 2.5; the leader-path page's E3): what one turn of a
//! call's handler hands down, as SHAPES 10.2's bytes.
//!
//! **The read.** A hand-in comes whole, one a step ([`Input::HandIn`]),
//! and is read strictly with `wire::hand::read` before anything changes.
//! Bytes the read refuses, a hand-in for another resource or group, and
//! one for group "none" (a root call's end, which no group's kernel takes)
//! are the caller's fault: a panic that names the fault.
//!
//! **Its call.** A hand-in names its call by the link and the ask number
//! of the ask taken (field 2). The running calls are walked for a token
//! with both (`calls.rs`). A hand-in is late when this copy leads in no
//! term or no running call has them (`stream-numbers.13`): each of its
//! changes is answered `unknown` at once, judged `Dropped`, and leaves no
//! record, and its outcome is not read.
//!
//! **A handed-in write** is judged at the log end as an ask's write is,
//! by the judge's own code (`judge.rs`): each change is made an ask of one
//! write and given to the judge, one at a time. Its stream is the slot
//! leader's own, [`OWN`], and its number the slot's next sequence, the one
//! its record takes, with its floor that number (`stream-numbers.12`).
//! Only a hand-in's write is judged in that stream, so its mark is at or
//! below the slot's sequence and the write passes the stream check by
//! construction. Its guard is the one the change carries
//! (`writer-judging.9`). The rest is an ordinary write's, and a refusal is
//! a first send's.
//!
//! **The own stream is a hand-in's alone** (DESIGN 2.5, "An ask from
//! outside in the own stream"). An ask that comes in by the door's ask
//! inputs and names [`OWN`] is left out ([`leave_out_own`]): a write
//! where the judge walks a step's asks (`judge.rs`), a call in `calls.rs`.
//! It is refused at once `forbidden` (`judge::FORBIDDEN`), before the
//! stream check, so it
//! neither reads nor moves the stream's state. Else an outside ask
//! numbered above a slot's sequence would make each later handed-in write
//! to that slot a repeat, never logged, and one at the number of a
//! handler's record would be told that record's answer. SHAPES 5.2 field 5
//! says that only a handler's write goes in that stream.
//!
//! **Its answer** is an answer like any other, with the call's token and
//! copy 0, and [`Effects::hands`] names it with the change's number in
//! the run. One that waits is a rest of the tail (`tail.rs`), so a commit
//! sends it in the order judged, and a loss and a drop answer it
//! `unknown`.
//!
//! **Taken whole** (field 3's bit 7; `writer-judging.6`, spec/SURFACE.md
//! 5.8 pick 8): the changes are judged as one, all or none, by the
//! judge's batch (`whole.rs`). Each change is still numbered and judged
//! in the own stream, in order, each reading the log end with those
//! before it. Taken, each is answered on its own at the commit. Refused,
//! everything the changes before it did is put back and only the refused
//! change is answered, by its refusal; the run ends the others. A drop, a
//! loss or a late hand-in answers each change taken `unknown`, as for any
//! handed-in write, but only the refused change of one put back. Its
//! changes share a partition, or its first change is answered
//! `cross-partition`; one that could never fit an empty batch has its
//! first change answered `too-large`, whatever the open batch holds; one
//! that does not fit what is left of a batch waits for the seal whole. It is never split, so Node's
//! line, which rebuilds a hand-in stopped past its first change, never
//! rebuilds one without its bit.
//!
//! **The run.** Its numbers rise from one hand-in to the next: a hand-in
//! whose first number is not above the run's last is the caller's fault.
//! Each record a hand-in logs becomes the run's newest. An outcome of 1 or
//! 2 ends the run, after its changes: the call's answer leaves once every
//! record of the run has committed (`calls.rs`, `writer-judging.10`).
//!
//! **A refusal's code** (outcome 2) goes out in the call's answer as the
//! hand-in gave it. The kernel reads nothing into it. The read holds both
//! of its rules (SHAPES 10.2, field 4): the code is one SHAPES 11.7
//! names, and only `threw` comes with changes. So a code 11.7 does not
//! name never gets past the read, and neither does a change after
//! another code.
//!
//! [`Input::HandIn`]: crate::Input::HandIn

use rule::rule;
use wire::ask::{AskParts, Item, Write};
use wire::hand::{read, Head, Outcome, Writes};
use wire::num::{ix, len64};

use crate::batch::{Fit, RECORD_MOST, ROOM_MOST};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::group::Group;
use crate::input::{Ask, Held};
use crate::judge::{count, judged, version_of, CROSS_PARTITION, FORBIDDEN, TOO_LARGE};
use crate::lead::UNKNOWN;
use crate::reckon::{hand_most, OP_MORE, TTL_MORE};
use crate::streams::Side;

/// The id of a slot leader's own stream, in which a handler's writes to
/// its own group go (`stream-numbers.12`; SHAPES 5.2, field 5).
pub(crate) const OWN: u64 = 0;

impl Group {
    /// E3: one hand-in, as SHAPES 10.2's bytes.
    ///
    /// # Panics
    /// On bytes that do not read as a hand-in; on a hand-in for group
    /// "none", or for another resource or group than this one; and on one
    /// whose first number is not above the last its run was given. Each
    /// before anything changes.
    pub(crate) fn hand_in(&mut self, c: &mut Chunks, bytes: &[u8], held: &dyn Held, fx: &mut Effects) {
        let h = match read(bytes, &mut self.room.keys) {
            Ok(h) => h,
            Err(why) => panic!("kernel: a hand-in does not read as SHAPES 10.2's bytes: {why:?}"),
        };
        let head = h.head();
        assert!(
            !head.no_group(),
            "kernel: a hand-in that names no group (SHAPES 10.2 field 1) is a root call's end, which no group's \
             kernel takes"
        );
        let o = self.opts;
        assert!(
            head.resource == o.resource && head.group == o.group,
            "kernel: a hand-in for group {} of resource {:02x?} (SHAPES 10.2 field 1) reached group {} of resource \
             {:02x?}",
            head.group,
            head.resource,
            o.group,
            o.resource
        );
        let run = self.calls.find(head.link, head.ask);
        // A hand-in whose call does not run here in this term is dropped.
        // Off, it is judged all the same while the copy leads.
        let late = self.term.is_none() || rule!("stream-numbers.13", run.is_none(), off = false);
        if late {
            self.drop_hand(&head, h.writes().map(|w| w.number), fx);
            return;
        }
        let first = h.writes().next().map(|w| w.number);
        if let (Some(i), Some(first)) = (run, first) {
            let last = self.calls.runs[ix(i)].last;
            assert!(
                first > last,
                "kernel: a hand-in's first change is numbered {first} in its run (SHAPES 10.2 field 6), not above \
                 {last}, the last number an earlier hand-in of the run gave"
            );
        }
        // The cap (`links.4`'s batch half; spec/SHELL.md 2.6): the
        // hand-in's writes together, first by its bytes and each write's
        // most past them, which is never under the sum of their bounds (an
        // op's 8 and a ttl's end and length, `TTL_MORE`, counted on every
        // write), and only when that does not fit by the sum. One that does
        // not fit what is left of a batch that holds records waits for the
        // seal, nothing of it judged; one that could never fit an empty
        // batch is judged write by write, or, taken whole, refused.
        let writes = h.writes();
        let quick = len64(writes.bytes()) + writes.left() * (RECORD_MOST + OP_MORE + TTL_MORE);
        // A merge or a room write makes more records than its bytes say,
        // and a touch's holds its row's value, so a hand-in with one is
        // reckoned change by change (spec/SURFACE.md 5.9, merges, item 3).
        let (fit, most) = match self.fit(quick) {
            Fit::Fits if !h.grows() => (Fit::Fits, quick),
            _ => {
                let most = writes.map(|w| hand_most(&w.write)).sum();
                (self.fit(most), most)
            }
        };
        if fit == Fit::Full {
            fx.full = Some(0);
            return;
        }
        // And each change is held to what is left as it is judged, since
        // the change before may have logged more than was reckoned
        // (spec/METHODS.md pick 23).
        let split = fit == Fit::Never || h.grows();
        // The token a write's answer carries: its call's, or the hand-in's
        // two numbers alone when no call runs.
        let reply = run.map_or_else(|| token(&head), |i| self.calls.runs[ix(i)].reply);
        let mut last = 0;
        let mut stopped = false;
        if h.whole() {
            // Taken whole: never split (`writer-judging.6`). One that could
            // never fit an empty batch is refused `too-large` whatever the
            // open batch holds: while the batch before waits, the cap's
            // check says `Wait`, not `Never`, for one past any batch too.
            // Read only once that check, which holds `links.4`, has found
            // it does not fit.
            let never = fit == Fit::Never || (fit == Fit::Wait && most > ROOM_MOST);
            // One test of the group's flag a hand-in, none an item.
            last = if self.keeps_rows {
                self.hand_whole::<false>(c, reply, run, h.writes(), never, held, fx)
            } else {
                self.hand_whole::<true>(c, reply, run, h.writes(), never, held, fx)
            };
        } else {
            for (k, w) in (0u32..).zip(h.writes()) {
                // Past an empty batch's room, the hand-in stops before the
                // first write that does not fit what is left of a batch
                // that holds records, its place said; the caller seals,
                // and hands in the writes left with the outcome. A touch or
                // a room write says so itself, once its rows are read.
                if split && self.fit(hand_most(&w.write)) == Fit::Full
                    || self.hand_write(c, reply, run, w.number, &w.write, held, fx)
                {
                    fx.full = Some(k);
                    stopped = true;
                    break;
                }
                last = w.number;
            }
        }
        let Some(i) = run else { return };
        if last != 0 {
            self.calls.runs[ix(i)].last = last;
        }
        if stopped {
            return;
        }
        match h.outcome() {
            Outcome::Goes => {}
            Outcome::Ended(value) => {
                if let Some(places) = h.places() {
                    self.calls.wrote(i, places);
                }
                self.calls.end(i, 0, value, &self.tail, fx);
            }
            Outcome::Refused { code, reason } => self.calls.end(i, code, reason, &self.tail, fx),
        }
    }

    /// A late hand-in: each change, by its number in the run, is answered
    /// `unknown` at once and judged `Dropped`. Nothing is logged.
    fn drop_hand(&mut self, head: &Head, numbers: impl Iterator<Item = u64>, fx: &mut Effects) {
        let reply = token(head);
        for number in numbers {
            count!(self, hands_dropped);
            fx.hand(fx.count(), number);
            fx.answers.push(Answer::plain(reply, 0, UNKNOWN));
            judged(fx, Verdict::Dropped, None, 0);
        }
    }

    /// A hand-in taken whole, its changes `writes` (`writer-judging.6`;
    /// the module's "Taken whole"): judged as one, all or none, never
    /// split. `never`: it could never fit an empty batch. `ROWLESS`: the
    /// group keeps no rows. Gives the last change's number in the run.
    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn hand_whole<const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        reply: Reply,
        run: Option<u32>,
        writes: Writes<'_>,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> u64 {
        let last = writes.map(|w| w.number).last().unwrap_or(0);
        let Some(first) = { writes }.next() else { return 0 };
        let part = first.write.change.rows().next();
        let code = if { writes }.any(|w| w.write.change.rows().next() != part) {
            Some(CROSS_PARTITION)
        } else if never {
            Some(TOO_LARGE)
        } else if self.open.level != crate::full::Level::Room && crate::full::whole(writes) {
            // A full disk (spec/HEAL.md 2.11): refused whole, at its first
            // change, as `too-large` is.
            Some(crate::full::DISK_FULL)
        } else {
            None
        };
        if let Some(code) = code {
            // A first send's final refusal rests on the log end, as a
            // handed-in write's does; `disk-full`'s not now goes at once, as
            // at the door (spec/HEAL.md 2.11). Neither leaves a record.
            let (answers, stand) = (fx.count(), self.tail.stand());
            let a = Answer::plain(reply, 0, code);
            if code == crate::full::DISK_FULL {
                fx.answers.push(a);
            } else {
                self.tail.rest(a, self.open.count, false, fx);
            }
            if fx.count() > answers {
                fx.hand(answers, first.number);
            } else {
                self.tail.hand(stand, first.number);
            }
            judged(fx, Verdict::Refused(code), None, 0);
            return last;
        }
        let mask = self.opts.mask();
        let undo = self.undo_mark(first.write.change.slot(mask));
        let records = self.open.count;
        self.whole.begin(false);
        let mut refused = None;
        for w in writes {
            let (answers, stand) = (fx.count(), self.tail.stand());
            let ask = self.hand_ask(reply, run, &w.write);
            let Item::Write(one) = ask.parts.item else { continue };
            let at = self.hand_item::<ROWLESS>(c, &ask, &one, held, fx);
            if self.whole.fail.is_some() || at.is_none() {
                refused = Some((w.number, ask, at, answers));
                break;
            }
            self.tail.hand(stand, w.number);
        }
        self.whole.on = false;
        let Some((number, ask, at, answers)) = refused else {
            // Taken: each change's note, and its answer waits on its row.
            for i in 0..self.whole.notes.len() {
                let (sid, floor, kept) = self.whole.notes[i];
                self.streams.note(sid, Side::End, floor, kept, true);
            }
            for t in &self.whole.taken {
                judged(fx, t.verdict, t.stamped, t.stamped.map_or(0, wire::Version::seq));
            }
            self.hand_logged(run, records, first.write.change.slot(mask));
            return last;
        };
        // Refused: everything put back, and only the refused change is
        // answered, by its refusal or by its stream's check.
        self.undo_batch(c, undo);
        let stand = self.tail.stand();
        if let (Some(at), Some(f), Item::Write(one)) = (at, self.whole.fail, ask.parts.item) {
            self.refuse_item(c, &ask, &one, at, f, fx);
        }
        if fx.count() > answers {
            fx.hand(answers, number);
        } else {
            self.tail.hand(stand, number);
        }
        last
    }

    /// The ask of one write a hand-in's change `w` is judged as. `run`:
    /// its call's place in the running calls, none when a late hand-in is
    /// judged; read only with the rule off.
    #[cfg_attr(not(feature = "switch"), allow(unused_variables))]
    fn hand_ask<'a>(&self, reply: Reply, run: Option<u32>, w: &Write<'a>) -> Ask<'a> {
        let mask = self.opts.mask();
        // The slot's next sequence, which the record takes if the write is
        // taken (`batch.rs` holds the rule's site).
        let next = self.seq.end(w.change.slot(mask)) + 1;
        // The slot leader's own stream, numbered by the slot sequence, its
        // floor that number. Off, the call's stream and number.
        let own = (OWN, next, next);
        // Off, the call's own numbers, and a floor of 0.
        let as_call = |i| (self.calls.runs[ix(i)].stream, self.calls.runs[ix(i)].number, 0);
        let (stream, n, floor) = rule!("stream-numbers.12", own, off = run.map_or(own, as_call));
        // Only the guard the write carries. Off, not even that.
        let guard = rule!("writer-judging.9", w.guard, off = wire::ask::Guard::None);
        let write = Write {
            change: w.change,
            guard,
            marked: w.marked,
            op: w.op,
            room: w.room,
            ttl: w.ttl,
            tie: w.tie,
            next: &[],
        };
        let parts = AskParts { stream, number: n, floor, copy: 0, before: 0, count: 1, item: Item::Write(write) };
        Ask { reply, parts }
    }

    /// One change of a hand-in, numbered `number` in its run, judged at
    /// the log end as an ask of one write. `run`: its call's place in the
    /// running calls, none when a late hand-in is judged. Gives whether it
    /// does not fit what is left of the open batch, with nothing of it
    /// done: a touch or a room write, measured by the rows it reads.
    #[allow(clippy::too_many_arguments)]
    fn hand_write(
        &mut self,
        c: &mut Chunks,
        reply: Reply,
        run: Option<u32>,
        number: u64,
        w: &Write<'_>,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let ask = self.hand_ask(reply, run, w);
        let (answers, records, stand) = (fx.count(), self.open.count, self.tail.stand());
        self.asks(c, core::slice::from_ref(&ask), true, held, fx);
        if fx.full.is_some() {
            return true;
        }
        if fx.count() > answers {
            // Answered at once.
            fx.hand(answers, number);
        } else {
            self.tail.hand(stand, number);
        }
        self.hand_logged(run, records, w.change.slot(self.opts.mask()));
        false
    }

    /// After a hand-in's write, or its batch, to `slot`: if it logged past
    /// `records`, the last is the newest of `run`, and the slot's end where
    /// it wrote.
    fn hand_logged(&mut self, run: Option<u32>, records: u32, slot: u16) {
        if let (Some(i), true) = (run, self.open.count > records) {
            self.calls.runs[ix(i)].on = self.tail.open_mark();
            self.calls.wrote(i, core::iter::once((slot, version_of(self.seq.end(slot)))));
        }
    }
}

/// Leaves out an ask from outside that names the own stream, a write or a
/// call: refused at once `forbidden` ([`FORBIDDEN`]), with no record and
/// no change to the log end. Nothing of the stream is read, so the judgement's mark is 0. The
/// world never sends one, so the path that calls this is cold.
#[cold]
pub(crate) fn leave_out_own(reply: Reply, copy: u64, fx: &mut Effects) {
    fx.answers.push(Answer::plain(reply, copy, FORBIDDEN));
    judged(fx, Verdict::Refused(FORBIDDEN), None, 0);
}

/// The token of a hand-in with no running call: its link and ask number
/// alone.
fn token(head: &Head) -> Reply {
    Reply { link: head.link, tag: 0, ask: head.ask, session: 0 }
}
