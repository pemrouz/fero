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
//! It is refused at once `forbidden` (`judge::FORBIDDEN`, since slice 1b's
//! H6; before, the code that never ships, `judge::LEFT_OUT`), before the
//! stream check, so it neither reads nor
//! moves the stream's state. Else an outside ask numbered above a
//! slot's sequence would make each later handed-in write to that slot a
//! repeat, never logged, and one at the number of a handler's record would
//! be told that record's answer. SHAPES 5.2 field 5 says that only a
//! handler's write goes in that stream; the link's refusal of such an ask
//! by name is still owed (the design, 7.2).
//!
//! **Its answer** is an answer like any other, with the call's token and
//! copy 0, and [`Effects::hands`] names it with the change's number in
//! the run. One that waits is a rest of the tail (`tail.rs`), so a commit
//! sends it in the order judged, and a loss and a drop answer it
//! `unknown`.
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
use wire::hand::{read, Head, Outcome};
use wire::num::len64;

use crate::batch::{Fit, RECORD_MOST};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects, Reply, Verdict};
use crate::group::Group;
use crate::input::{Ask, Held};
use crate::judge::{count, judged, FORBIDDEN};
use crate::lead::UNKNOWN;

/// The id of a slot leader's own stream, in which a handler's writes to
/// its own group go (`stream-numbers.12`): the model's pick, which SHAPES
/// 5.2 drafts (its field 5).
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
        // Off, it is judged all the same while the copy leads (the
        // leader-path page's plant X4).
        let late = self.term.is_none() || rule!("stream-numbers.13", run.is_none(), off = false);
        if late {
            self.drop_hand(&head, h.writes().map(|w| w.number), fx);
            return;
        }
        let first = h.writes().next().map(|w| w.number);
        if let (Some(i), Some(first)) = (run, first) {
            let last = self.calls.last(i);
            assert!(
                first > last,
                "kernel: a hand-in's first change is numbered {first} in its run (SHAPES 10.2 field 6), not above \
                 {last}, the last number an earlier hand-in of the run gave"
            );
        }
        // The cap (`links.4`'s batch half; spec/SHELL.md 2.6, "Before H4c's
        // switch"): the hand-in's writes together, first by its bytes, which
        // is never under the sum of their bounds, and only when that does
        // not fit by the sum. One that does not fit what is left of a batch
        // that holds records waits for the seal, nothing of it judged; one
        // that could never fit an empty batch is judged write by write.
        let writes = h.writes();
        let fit = match self.fit(len64(writes.bytes()) + writes.left() * RECORD_MOST) {
            Fit::Fits => Fit::Fits,
            _ => self.fit(writes.map(|w| RECORD_MOST + len64(w.write.change.bytes())).sum()),
        };
        if fit == Fit::Full {
            fx.full = Some(0);
            return;
        }
        let split = fit == Fit::Never;
        // The token a write's answer carries: its call's, or the hand-in's
        // two numbers alone when no call runs.
        let reply = run.map_or_else(|| token(&head), |i| self.calls.reply(i));
        let mut last = 0;
        let mut stopped = false;
        for (k, w) in (0u32..).zip(h.writes()) {
            // Past an empty batch's room, the hand-in stops before the
            // first write that does not fit what is left of a batch that
            // holds records, its place said; the caller seals, and hands
            // in the writes left with the outcome.
            if split && self.fit(RECORD_MOST + len64(w.write.change.bytes())) == Fit::Full {
                fx.full = Some(k);
                stopped = true;
                break;
            }
            self.hand_write(c, reply, run, w.number, &w.write, held, fx);
            last = w.number;
        }
        let Some(i) = run else { return };
        if last != 0 {
            self.calls.numbered(i, last);
        }
        if stopped {
            return;
        }
        match h.outcome() {
            Outcome::Goes => {}
            Outcome::Ended(value) => self.calls.end(i, 0, value, &self.tail, fx),
            Outcome::Refused { code, reason } => self.calls.end(i, code, reason, &self.tail, fx),
        }
    }

    /// A late hand-in: each change, by its number in the run, is answered
    /// `unknown` at once and judged `Dropped`. Nothing is logged.
    pub(crate) fn drop_hand(&mut self, head: &Head, numbers: impl Iterator<Item = u64>, fx: &mut Effects) {
        let reply = token(head);
        for number in numbers {
            count!(self, hands_dropped);
            fx.hand(fx.count(), number);
            fx.answers.push(Answer {
                reply,
                copy: 0,
                code: UNKNOWN,
                version: None,
                current: None,
                skipped: false,
                server: None,
            });
            judged(fx, Verdict::Dropped, None, 0);
        }
    }

    /// One change of a hand-in, numbered `number` in its run, judged at
    /// the log end as an ask of one write. `run`: its call's place in the
    /// running calls, none when a late hand-in is judged.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn hand_write(
        &mut self,
        c: &mut Chunks,
        reply: Reply,
        run: Option<u32>,
        number: u64,
        w: &Write<'_>,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        // The sketch: an op becomes a plain set of its result.
        let worked = self.worked(c, w, held);
        let mut op_keys = wire::value::Keys::default();
        let (w, result) = match &worked {
            None => (*w, None),
            Some((_, _, true)) => {
                let never = wire::Version::new(wire::version::EPOCH_MAX, wire::version::SEQ_MAX);
                (Write { guard: wire::ask::Guard::Version(never.expect("sketch: a version")), ..*w }, None)
            }
            Some((bytes, v, false)) => {
                let change = wire::Reader::new(bytes)
                    .change(wire::change::Type::Update, false, &mut op_keys)
                    .expect("sketch: an op's change reads");
                (Write { change, ..*w }, Some(v.clone()))
            }
        };
        let w = &w;
        if let Some(v) = result {
            self.op_note(reply.link, reply.ask, number, v);
        }
        let mask = u16::try_from(self.opts.slots - 1).expect("kernel: at most 65,536 slots");
        // The slot's next sequence, which the record takes if the write is
        // taken (`batch.rs` holds the rule's site).
        let next = self.seq.end(w.change.slot(mask)) + 1;
        // The slot leader's own stream, numbered by the slot sequence, its
        // floor that number. Off, the call's stream and number (the
        // leader-path page's plant s04).
        let own = (OWN, next, next);
        let (stream, n, floor) = rule!("stream-numbers.12", own, off = run.map_or(own, |i| self.calls.as_call(i)));
        // Only the guard the write carries. Off, not even that (the
        // leader-path page's plant M5).
        let guard = rule!("writer-judging.9", w.guard, off = wire::ask::Guard::None);
        let write = Write { change: w.change, guard, marked: w.marked };
        let parts = AskParts { stream, number: n, floor, copy: 0, before: 0, count: 1, item: Item::Write(write) };
        let (answers, records, stand) = (fx.count(), self.open.count, self.tail.stand());
        self.asks(c, core::slice::from_ref(&Ask { reply, parts }), true, held, fx);
        if fx.count() > answers {
            // Answered at once.
            fx.hand(answers, number);
        } else {
            self.tail.hand(stand, number);
        }
        if let (Some(i), true) = (run, self.open.count > records) {
            // The record just logged is the run's newest.
            self.calls.logged(i, self.tail.open_mark());
        }
    }
}

/// Leaves out an ask from outside that names the own stream, a write or a
/// call: refused at once `forbidden` ([`FORBIDDEN`], since slice 1b's H6;
/// before, [`crate::judge::LEFT_OUT`]), with no record and no change to the
/// log end. Nothing of the stream is read, so the judgement's mark is 0.
/// The world never sends one, so the path that calls this is cold.
#[cold]
pub(crate) fn leave_out_own(reply: Reply, copy: u64, fx: &mut Effects) {
    fx.answers.push(Answer {
        reply,
        copy,
        code: FORBIDDEN,
        version: None,
        current: None,
        skipped: false,
        server: None,
    });
    judged(fx, Verdict::Refused(FORBIDDEN), None, 0);
}

/// The token of a hand-in with no running call: its link and ask number
/// alone.
fn token(head: &Head) -> Reply {
    Reply { link: head.link, tag: 0, ask: head.ask, session: 0 }
}
