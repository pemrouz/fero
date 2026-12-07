//! Calls (DESIGN 2.5; the leader-path page's E2, E5, E9 and E13): a call's
//! take, the calls that run, and what a take hands up.
//!
//! **The take.** A call comes by its own input ([`Input::Call`]) and goes
//! through the stream check a write goes through, the same code and the
//! same markers (`judge.rs`): at or below its stream's mark it is a
//! repeat, with a number before above the mark it is refused `gap`. Past
//! both it is taken: the take record goes into the open batch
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
//! in, [`Calls`] keeps its reply token, its copy number and what its take
//! record rests on, in the order taken, in room it uses again. A call
//! leaves three ways:
//! - its handler's end, which comes in a hand-in: step D2;
//! - a loss: `unknown`, after the answers that waited, in the order taken;
//! - a dropped proposal: a call whose take record is in the batch dropped,
//!   or in the open batch behind it, answers `unknown` and leaves; one
//!   whose take record was appended stays (DESIGN 2.7).
//!
//! **A take** hands up each call taken since the last take and still
//! running, once, with the term ([`CallUp`]).
//!
//! [`Input::Call`]: crate::Input::Call

use alloc::vec::Vec;

use rule::rule;
use wire::num::ix;
use wire::record::{Numbers, Outcome};
use wire::Version;

use crate::batch::Put;
use crate::effect::{Answer, CallUp, Effects, Reply, Verdict};
use crate::group::Group;
use crate::input::CallAsk;
use crate::judge::{count, judged, version_of, Sent};
use crate::lead::UNKNOWN;
use crate::streams::{Kept, Side};
use crate::tail::{Bytes, Kind, Row, Spot, Tail, BATCH};
#[cfg(feature = "tally")]
use crate::tally::size;

/// Done (SHAPES 11.7: 0).
const DONE: u8 = 0;

/// One running call.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// The token and the copy number of the ask taken, for its answer.
    reply: Reply,
    copy: u64,
    /// What its take record rests on, as a rest names it (`tail.rs`): the
    /// number of its batch tagged with [`BATCH`], or an entry's index; 0
    /// when it has no take record to wait for.
    on: u64,
}

impl Run {
    /// The answer of a call whose run this copy can no longer end.
    fn unknown(&self) -> Answer {
        Answer {
            reply: self.reply,
            copy: self.copy,
            code: UNKNOWN,
            version: None,
            current: None,
            skipped: false,
            server: None,
        }
    }
}

/// The calls taken in the term this copy leads in whose run has not ended,
/// in the order taken.
#[derive(Debug, Default)]
pub(crate) struct Calls {
    runs: Vec<Run>,
    /// How many of them no take has handed up yet: the last ones.
    fresh: u32,
}

impl Calls {
    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        crate::tally::cap(&self.runs)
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
    /// call answers `unknown`, in the order taken, and the set is empty.
    /// Its room stays.
    pub(crate) fn lost(&mut self, fx: &mut Effects) {
        for r in &self.runs {
            fx.answers.push(r.unknown());
        }
        self.runs.clear();
        self.fresh = 0;
    }

    /// E5: Raft dropped batch `dropped` (its local number). A call whose
    /// take record is in it, or in the open batch behind it, answers
    /// `unknown` and leaves, so no take hands it up after. Each other
    /// call's take record was appended: it stays, and from now it names
    /// its entry's index, as a rest does, since the drop gives every
    /// batch left a new number. Called before the tail's batch rows go.
    pub(crate) fn dropped(&mut self, dropped: u64, tail: &Tail, fx: &mut Effects) {
        let all = self.runs.len();
        let first_fresh = all - ix(self.fresh);
        let (mut kept, mut fresh) = (0, 0u32);
        for i in 0..all {
            let mut r = self.runs[i];
            if r.on & BATCH != 0 && r.on & !BATCH >= dropped {
                fx.answers.push(r.unknown());
                continue;
            }
            r.on = tail.index_of(r.on);
            self.runs[kept] = r;
            kept += 1;
            fresh += u32::from(i >= first_fresh);
        }
        self.runs.truncate(kept);
        self.fresh = fresh;
    }
}

impl Group {
    /// E2: judges one call at the log end: the stream check, then its
    /// take.
    ///
    /// # Panics
    /// On a call with no row step, a root call, which no group's kernel
    /// takes, and on a copy that leads in no term.
    pub(crate) fn call(&mut self, call: &CallAsk<'_>, fx: &mut Effects) {
        assert!(
            call.rows.left() > 0,
            "kernel: a call with no row step is a root call, which no group's kernel takes (SHAPES 7.5 field 5)"
        );
        assert!(self.term.is_some(), "kernel: a call on a copy that leads in no term; Input::Gained comes first");
        let sent = Sent {
            reply: call.reply,
            copy: call.copy,
            stream: call.stream,
            number: call.number,
            before: call.before,
            call: true,
        };
        let Some((slot, sid, _)) = self.stream(&call.rows, &sent, fx) else { return };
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
        self.calls.runs.push(Run { reply: call.reply, copy: call.copy, on });
        self.calls.fresh += 1;
        judged(fx, Verdict::Call, stamped, call.number);
    }
}
