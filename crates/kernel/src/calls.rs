//! Calls (DESIGN 2.5; the leader-path page's E2, E5, E9 and E13): a call's
//! take, the calls that run, and what a take hands up.
//!
//! **The take.** A call comes by its own input ([`Input::Call`]) and goes
//! through the stream check a write goes through, the same code and the
//! same markers (`judge.rs`): at or below its stream's mark it is a
//! repeat, with a number before above the mark it is refused `gap`. Past
//! both, a call behind a live run of its stream to its partition is
//! refused `retry` (`run_stream.rs`). Else it is taken: the take record
//! goes into the open batch
//! (`stream-numbers.5`), an outcome with no change (SHAPES 5.2, record
//! kind 1) that holds the slot's next sequence, the call's stream, number
//! and floor, its path's row steps and the outcome byte 3. The same step
//! pushes a tail row with no place and no answer, raises the stream's mark
//! at the log end and keeps `skipped` as the number's answer. The take
//! itself answers nothing: a call's answer is its run's.
//!
//! **No table of running calls** (DESIGN 2.5 step 1; V5-45 item 3). A copy
//! of a taken call is not looked up anywhere: the take record has put the
//! call's number at the mark, so the copy is a repeat, told `skipped` once
//! that record has committed.
//!
//! **The running calls.** For each call taken in the term this copy leads
//! in, [`Calls`] keeps its reply token, its copy number and what the
//! newest record of its run rests on, in the order taken, in room it uses
//! again. The newest record is the take record, until a hand-in logs one
//! (`hand.rs`). It also keeps the call's stream and the name of its
//! partition, which the check for a live run reads (`run_stream.rs`): the
//! names sit in one buffer, end to end in the order taken, and when a call
//! leaves, the names after its own move down. A call leaves three ways:
//! - its handler's end, which comes in a hand-in: its answer, with the
//!   return value or the refusal's reason, once every record of its run
//!   has committed (`writer-judging.10`);
//! - a loss: `unknown`, after the answers that waited, in the order taken;
//! - a dropped proposal: a call whose newest record is in the batch
//!   dropped, or in the open batch behind it, answers `unknown` and
//!   leaves; one whose records were all appended stays (DESIGN 2.7).
//!
//! **A hand-in finds its call** by the link and the ask number of the
//! token the call was taken with, the two fields of a token the kernel
//! reads, by a walk of the running calls. Two running calls never share
//! both: the take checks it.
//!
//! **An end that waits.** When a handler ends before every record of its
//! run has committed, the answer's code and its value's bytes are kept
//! here, the bytes in a buffer used again, until the commit that reaches
//! the newest record. One commit answers the calls it frees in the order
//! taken, after the tail's answers.
//!
//! **A take** hands up each call taken since the last take and still
//! running, once, with the term ([`CallUp`]).
//!
//! [`Input::Call`]: crate::Input::Call

use alloc::vec::Vec;

use rule::rule;
use wire::change::Steps;
use wire::num::{ix, len32, len64};
use wire::record::{Numbers, Outcome};
use wire::{Reader, Version};

use crate::batch::{Fit, Put, RECORD_MOST};
use crate::effect::{Answer, CallUp, Effects, Reply, Verdict};
use crate::group::Group;
use crate::hand::{leave_out_own, OWN};
use crate::input::CallAsk;
use crate::judge::{count, judged, version_of, Sent, TOO_LARGE};
use crate::lead::UNKNOWN;
use crate::run_stream::{Part, RETRY};
use crate::streams::{Kept, Side};
use crate::tail::{Bytes, Kind, Row, Spot, Tail, BATCH};
#[cfg(feature = "tally")]
use crate::tally::{size, CallList};

/// Adds `$n` to CP11's count `$field` of the running calls `$calls`, when
/// the tally is built; off, it is nothing (DESIGN 2.5, "The running calls
/// at once").
macro_rules! listed {
    ($calls:expr, $field:ident, $n:expr) => {
        #[cfg(feature = "tally")]
        {
            let mut c = $calls.counts.get();
            c.$field += $n;
            $calls.counts.set(c);
        }
    };
}

/// Done (SHAPES 11.7: 0).
const DONE: u8 = 0;

/// How a handler ended, kept while the call's answer waits.
#[derive(Clone, Copy, Debug)]
struct End {
    /// The answer's code: 0 for an end with a return value, else the
    /// refusal's code as the hand-in gave it.
    code: u8,
    /// Which buffer of [`Calls::values`] holds the value's bytes.
    value: u32,
}

/// One running call.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// The token and the copy number of the ask taken, for its answer. A
    /// hand-in names the call by the token's link and ask number.
    reply: Reply,
    copy: u64,
    /// What the newest record of its run rests on, as a rest names it
    /// (`tail.rs`): the number of its batch tagged with [`BATCH`], or an
    /// entry's index; 0 when it has no record to wait for.
    on: u64,
    /// The last number in the run a hand-in gave; 0 before the first.
    last: u64,
    /// The call's stream and number. `stream-numbers.12`'s off form reads
    /// both, and the check for a live run reads the stream
    /// (`run_stream.rs`).
    stream: u64,
    number: u64,
    /// Where the name of the call's partition sits in [`Calls::names`]:
    /// its first byte, and how many bytes.
    name: (u32, u32),
    /// How its handler ended, once it has, while the answer waits.
    end: Option<End>,
}

impl Run {
    /// The call's answer by `code`.
    fn answer(&self, code: u8) -> Answer {
        Answer { reply: self.reply, copy: self.copy, code, version: None, current: None, skipped: false, server: None }
    }

    /// The answer of a call whose run this copy can no longer end.
    fn unknown(&self) -> Answer {
        self.answer(UNKNOWN)
    }
}

/// The calls taken in the term this copy leads in that have not been
/// answered, in the order taken.
#[derive(Debug, Default)]
pub(crate) struct Calls {
    runs: Vec<Run>,
    /// How many of them no take has handed up yet: the last ones.
    fresh: u32,
    /// How many of them have ended and wait for their records' commit.
    ended: u32,
    /// The values kept for ends that wait, each in a buffer used again.
    values: Vec<Vec<u8>>,
    /// The buffers of `values` that no end holds.
    free: Vec<u32>,
    /// The names of the partitions the running calls are on
    /// (`run_stream.rs`), end to end in the order taken.
    names: Vec<u8>,
    /// What the list cost, when the tally is built (CP11). A cell, so a
    /// walk keeps taking the list unchanged.
    #[cfg(feature = "tally")]
    counts: core::cell::Cell<CallList>,
}

impl Calls {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let values = cap(&self.values) + cap(&self.free) + self.values.iter().map(cap).sum::<u64>();
        cap(&self.runs) + values + cap(&self.names)
    }

    /// What the list cost, when the tally is built (CP11).
    #[cfg(feature = "tally")]
    pub(crate) fn counted(&self) -> CallList {
        self.counts.get()
    }

    /// How many calls taken since the last take are still running.
    #[inline]
    pub(crate) fn fresh(&self) -> u32 {
        self.fresh
    }

    /// Whether no call runs.
    #[inline]
    pub(crate) fn none(&self) -> bool {
        self.runs.is_empty()
    }

    /// Whether a run of a call of `stream` to the partition `part` is
    /// live: among the running calls, its handler not ended
    /// (`run_stream.rs`). Each run's stream is compared first, then its
    /// end, then its partition's name.
    pub(crate) fn live(&self, stream: u64, part: &Part<'_>) -> bool {
        listed!(self, names, 1);
        self.runs.iter().any(|r| {
            listed!(self, walked, 1);
            let (from, len) = r.name;
            r.stream == stream && r.end.is_none() && {
                listed!(self, compared, 1);
                part.is(&self.names[ix(from)..ix(from + len)])
            }
        })
    }

    /// Whether a run of a call of `stream` is live, its handler not ended:
    /// the pass before the walk that reads an ask's partition name, so an
    /// ask from any other stream reads none (D's cut; DESIGN 2.5, "The
    /// running calls at once"). Each run's stream is compared, then its
    /// end, and no name.
    pub(crate) fn runs_of(&self, stream: u64) -> bool {
        self.runs.iter().any(|r| {
            listed!(self, walked, 1);
            r.stream == stream && r.end.is_none()
        })
    }

    /// Keeps the name of the partition of `rows`, the row key of a call
    /// taken, after the names kept: where it sits.
    fn name(&mut self, rows: &Steps<'_>) -> (u32, u32) {
        let fits = "kernel: the running calls' partition names fit 2^32 bytes";
        let from = len32(&self.names).expect(fits);
        if let Some(part) = Part::of(rows) {
            part.keep(&mut self.names);
        }
        (from, len32(&self.names).expect(fits) - from)
    }

    /// Calls left: the name of each call that stays moves down, so the
    /// names sit end to end again, in the order taken.
    fn close_up(&mut self) {
        let mut end = 0;
        for r in &mut self.runs {
            listed!(self, names_moved, 1);
            let (from, len) = r.name;
            self.names.copy_within(ix(from)..ix(from + len), ix(end));
            r.name.0 = end;
            end += len;
        }
        self.names.truncate(ix(end));
    }

    /// The running call a hand-in names by `link` and `ask`, the link and
    /// the ask number of the ask taken (SHAPES 10.2 field 2): its place.
    pub(crate) fn find(&self, link: u32, ask: u64) -> Option<u32> {
        self.runs
            .iter()
            .zip(0u32..)
            .find(|(r, _)| {
                listed!(self, walked, 1);
                r.reply.link == link && r.reply.ask == ask
            })
            .map(|(_, i)| i)
    }

    /// The token of the running call at `i`.
    pub(crate) fn reply(&self, i: u32) -> Reply {
        self.runs[ix(i)].reply
    }

    /// The last number in the run a hand-in gave the call at `i`; 0 before
    /// the first.
    pub(crate) fn last(&self, i: u32) -> u64 {
        self.runs[ix(i)].last
    }

    /// A hand-in gave the call at `i` changes up to number `last`.
    pub(crate) fn numbered(&mut self, i: u32, last: u64) {
        self.runs[ix(i)].last = last;
    }

    /// The numbers a write carries as the call at `i` itself: the call's
    /// stream and number, and a floor of 0. Only `stream-numbers.12`'s off
    /// form reads them.
    #[cfg_attr(not(feature = "switch"), allow(dead_code))]
    pub(crate) fn as_call(&self, i: u32) -> (u64, u64, u64) {
        let r = &self.runs[ix(i)];
        (r.stream, r.number, 0)
    }

    /// A hand-in of the call at `i` logged a record, which rests on `on`:
    /// the run's newest.
    pub(crate) fn logged(&mut self, i: u32, on: u64) {
        self.runs[ix(i)].on = on;
    }

    /// Whether every record of a run has committed, `on` naming what its
    /// newest rests on.
    fn due(tail: &Tail, on: u64) -> bool {
        // A call's answer leaves only once every record of its run has
        // committed. Off, at its handler's end (the leader-path page's
        // plant s15).
        rule!("writer-judging.10", tail.due(on), off = true)
    }

    /// The buffer that holds an end's value goes back for the next.
    fn release(&mut self, e: End) {
        self.values[ix(e.value)].clear();
        self.free.push(e.value);
    }

    /// The call at `i` leaves the running calls, the others in their
    /// order.
    fn leave(&mut self, i: u32) -> Run {
        if ix(i) >= self.runs.len() - ix(self.fresh) {
            self.fresh -= 1;
        }
        listed!(self, moved, u64::from(len32(&self.runs).unwrap_or(0) - i - 1));
        let r = self.runs.remove(ix(i));
        self.close_up();
        r
    }

    /// A buffer of [`Calls::values`] that no end holds: one given back, or
    /// a new one when more ends wait at once than ever before.
    fn buffer(&mut self) -> u32 {
        if let Some(at) = self.free.pop() {
            return at;
        }
        self.values.push(Vec::new());
        len32(&self.values).expect("kernel: fewer than 2^32 calls wait at once") - 1
    }

    /// E3: the handler of the call at `i` ended, with `code` and its
    /// value's bytes: the return value with code 0, else the refusal's
    /// reason. If every record of the run has committed the call is
    /// answered now and leaves; else the code and the value are kept for
    /// the commit that reaches its newest record. A second end takes the
    /// first one's place.
    pub(crate) fn end(&mut self, i: u32, code: u8, value: &[u8], tail: &Tail, fx: &mut Effects) {
        if let Some(e) = self.runs[ix(i)].end.take() {
            self.release(e);
            self.ended -= 1;
        }
        if Calls::due(tail, self.runs[ix(i)].on) {
            let r = self.leave(i);
            fx.end(r.answer(code), value);
            return;
        }
        let at = self.buffer();
        self.values[ix(at)].extend_from_slice(value);
        self.runs[ix(i)].end = Some(End { code, value: at });
        self.ended += 1;
    }

    /// E6: a commit. Each call whose handler ended and whose records have
    /// now all committed is answered, with its value, and leaves, in the
    /// order taken.
    pub(crate) fn committed(&mut self, tail: &Tail, fx: &mut Effects) {
        if self.ended == 0 {
            return;
        }
        let all = self.runs.len();
        let first_fresh = all - ix(self.fresh);
        let (mut kept, mut fresh) = (0, 0u32);
        for i in 0..all {
            listed!(self, walked, 1);
            let r = self.runs[i];
            if let Some(e) = r.end {
                if Calls::due(tail, r.on) {
                    fx.end(r.answer(e.code), &self.values[ix(e.value)]);
                    self.release(e);
                    self.ended -= 1;
                    continue;
                }
            }
            listed!(self, moved, u64::from(kept != i));
            self.runs[kept] = r;
            kept += 1;
            fresh += u32::from(i >= first_fresh);
        }
        self.runs.truncate(kept);
        self.fresh = fresh;
        if kept < all {
            self.close_up();
        }
    }

    /// E13: each call taken since the last take and still running goes up,
    /// in the order taken, with the term this copy leads in.
    pub(crate) fn take(&mut self, term: Option<u64>, fx: &mut Effects) {
        if self.fresh == 0 {
            return;
        }
        let term = term.expect("kernel: a call runs only on a copy that leads");
        let from = self.runs.len() - ix(self.fresh);
        for r in &self.runs[from..] {
            fx.calls.push(CallUp { reply: r.reply, term });
        }
        self.fresh = 0;
    }

    /// E9: this copy leads no more, so it can end no run: each running
    /// call answers `unknown`, in the order taken, ended or not, and the
    /// set is empty. Its room stays, and each buffer that held a value.
    pub(crate) fn lost(&mut self, fx: &mut Effects) {
        for i in 0..self.runs.len() {
            let r = self.runs[i];
            fx.answers.push(r.unknown());
            if let Some(e) = r.end {
                self.release(e);
            }
        }
        self.runs.clear();
        self.names.clear();
        self.fresh = 0;
        self.ended = 0;
    }

    /// E5: Raft dropped batch `dropped` (its local number). A call whose
    /// newest record is in it, or in the open batch behind it, its take
    /// record or a handed-in write's, answers `unknown` and leaves, ended
    /// or not, so no take hands it up after and its later hand-ins are
    /// late. Each other call's records were all appended: it stays, and
    /// from now it names its newest record's entry by its index, as a
    /// rest does, since the drop gives every batch left a new number.
    /// Called before the tail's batch rows go.
    pub(crate) fn dropped(&mut self, dropped: u64, tail: &Tail, fx: &mut Effects) {
        let all = self.runs.len();
        let first_fresh = all - ix(self.fresh);
        let (mut kept, mut fresh) = (0, 0u32);
        for i in 0..all {
            listed!(self, walked, 1);
            let mut r = self.runs[i];
            if r.on & BATCH != 0 && r.on & !BATCH >= dropped {
                fx.answers.push(r.unknown());
                if let Some(e) = r.end {
                    self.release(e);
                    self.ended -= 1;
                }
                continue;
            }
            r.on = tail.index_of(r.on);
            listed!(self, moved, u64::from(kept != i));
            self.runs[kept] = r;
            kept += 1;
            fresh += u32::from(i >= first_fresh);
        }
        self.runs.truncate(kept);
        self.fresh = fresh;
        if kept < all {
            self.close_up();
        }
    }
}

impl Group {
    /// E2: judges one call at the log end: the stream check, then the
    /// check for a live run of its stream to its partition, which refuses
    /// it `retry` (`run_stream.rs`), then its take. A call that names the
    /// slot leader's own stream is left out before the stream check, and
    /// starts no run (`hand.rs`).
    ///
    /// # Panics
    /// On a call whose row steps were walked; on a call with no row
    /// step, a root call, which no group's kernel takes; on a copy that
    /// leads in no term; and on a call taken while a running call has
    /// its token's link and ask number, since a hand-in could not tell
    /// the two apart.
    pub(crate) fn call(&mut self, call: &CallAsk<'_>, fx: &mut Effects) {
        // The slot and the partition's name are read from the list's next
        // step (`Group::stream`, `Part::of`), so none may have been
        // walked: the steps left are all the list holds, the count its
        // bytes start with.
        let count = Reader::new(call.rows.bytes()).varint();
        assert!(
            count == Ok(call.rows.left()),
            "kernel: a call's row steps must be a list not yet walked (CallAsk.rows): {} of {count:?} are left, and \
             the slot and the partition are read from the next one",
            call.rows.left()
        );
        assert!(
            call.rows.left() > 0,
            "kernel: a call with no row step is a root call, which no group's kernel takes (SHAPES 7.5 field 5)"
        );
        assert!(self.term.is_some(), "kernel: a call on a copy that leads in no term; Input::Gained comes first");
        // The cap (`links.4`'s batch half; spec/SHELL.md 2.6, "Before H4c's
        // switch"), before anything of the call is judged: its take record
        // is its row steps. One that does not fit what is left of a batch
        // that holds records waits for the seal, or is refused `retry`
        // while the batch before waits for its place.
        let fit = self.fit(RECORD_MOST + len64(call.rows.bytes()));
        match fit {
            Fit::Full => {
                fx.full = Some(0);
                return;
            }
            Fit::Wait => {
                let a = Answer {
                    reply: call.reply,
                    copy: call.copy,
                    code: RETRY,
                    version: None,
                    current: None,
                    skipped: false,
                    server: None,
                };
                fx.answers.push(a);
                judged(fx, Verdict::Retry, None, 0);
                return;
            }
            Fit::Fits | Fit::Never => {}
        }
        if call.stream == OWN {
            leave_out_own(call.reply, call.copy, fx);
            return;
        }
        let sent = Sent {
            reply: call.reply,
            copy: call.copy,
            stream: call.stream,
            number: call.number,
            floor: call.floor,
            before: call.before,
            call: true,
        };
        let Some((slot, sid, mark)) = self.stream(&call.rows, &sent, fx) else { return };
        if self.behind(|| call.rows, &sent, false, mark, fx) {
            return;
        }
        // More than any batch takes in: refused `too-large`, a final
        // refusal. Its record would be its row steps, which could never fit
        // either, so it is never logged: it rests on the log end as a first
        // send's does, and starts no run.
        if fit == Fit::Never {
            let a = Answer {
                reply: call.reply,
                copy: call.copy,
                code: TOO_LARGE,
                version: None,
                current: None,
                skipped: false,
                server: None,
            };
            self.tail.rest(a, self.open.count, true, fx);
            judged(fx, Verdict::Refused(TOO_LARGE), None, mark);
            return;
        }
        let (link, ask) = (call.reply.link, call.reply.ask);
        assert!(
            self.calls.find(link, ask).is_none(),
            "kernel: a call is taken on link {link} with ask number {ask}, and a running call has both; no two \
             asks a server holds share a link and an ask number (SHAPES 10.2 field 2)"
        );
        count!(self, calls_taken);
        let numbers = Numbers { stream: call.stream, number: call.number, floor: call.floor };
        let at = self.tail.open_mark();
        // Without the switch the block always runs, so the first values
        // are never read.
        #[allow(unused_assignments)]
        let (mut stamped, mut on) = (None, 0);
        // The take record: the call's number is logged in the step that
        // takes it. Off, no take record: the number is kept in memory
        // alone (the leader-path page's plant s03).
        rule!("stream-numbers.5", {
            let w = self.open.put(&mut self.seq, slot, &numbers, Put::Outcome(&call.rows, Outcome::CallTaken));
            touch!(self.tally, seqs, 8);
            self.tail.push_call(Row {
                seq: w.seq,
                number: call.number,
                floor: call.floor,
                sid,
                slot,
                kind: Kind::Call,
                spot: Spot::None,
                path: Bytes::default(),
                value: Bytes::default(),
                version: Version::ZERO,
                reply: None,
            });
            stamped = Some(version_of(w.seq));
            on = at;
        });
        // The mark, and the answer a repeat of the call gets: `skipped`.
        let kept = Kept::new(call.number, DONE, true, None, None, at);
        self.streams.note(sid, Side::End, call.floor, kept, true);
        touch!(self.tally, streams, 8 + size::<Kept>());
        let (stream, number) = (call.stream, call.number);
        let name = self.calls.name(&call.rows);
        self.calls.runs.push(Run { reply: call.reply, copy: call.copy, on, last: 0, stream, number, name, end: None });
        self.calls.fresh += 1;
        judged(fx, Verdict::Call, stamped, call.number);
    }
}
