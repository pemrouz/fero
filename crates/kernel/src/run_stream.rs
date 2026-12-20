//! `retry` behind a live call (DESIGN 2.5 step 4; `stream-numbers.16`).
//!
//! While a run of a writer's call to a partition is live in the term this
//! copy leads in, a later ask of that writer to that partition is refused
//! `retry`: it changes nothing, and the writer sends it again
//! (`route-smart.2`).
//!
//! **Live.** A run is live when it is among the running calls
//! (`calls.rs`) and no hand-in has ended it. The running calls hold only
//! the calls taken in the term the copy leads in. A run that left is not
//! live: at its end, at a loss, at a drop that took its newest record. A
//! run whose handler has ended and whose answer waits for a commit is
//! still among them, and is not live. A gain makes no run.
//!
//! **A writer and a partition.** A writer is a stream. A partition is
//! named by the first step of a row key, its tag and its payload
//! ([`Part`]). Two partitions can share a slot, and a text and a number
//! can share a payload, so neither the slot nor the payload alone names
//! one. Each running call keeps its stream and its partition's name.
//!
//! **The check** is the judge's step 4: after the stream check's repeat
//! and `gap`, before a call's take and before everything a write goes
//! through after. A write and a call from outside are checked alike
//! (`judge.rs`, `calls.rs`). A hand-in's write is not: it is the run's
//! own. When no call runs the check makes no walk: it is one test in the
//! source, and as compiled a write's path tests the hand-in's flag and
//! then the running calls' count (DESIGN 2.5, point 3). While calls
//! run, an ask walks them once: each run's stream is compared first, then
//! its end, then its partition's name. Before the walk the ask's own
//! partition is read from its row key, whether or not a run has its
//! stream: a cost every ask from outside pays while any call runs, and a
//! cut of it that was counted and not kept (DESIGN 2.5, "The walk an
//! outside ask pays").
//!
//! **The answer** is `retry`, at once, to the ask's own reply token and
//! copy number, with no version. It rests on nothing and waits for no
//! commit. The judgement is [`Verdict::Retry`], with no stamp, its mark
//! the stream's log-end mark as it stands. Nothing changes: no record, no
//! sequence, no mark, no kept answer, no tail row, and for a call no run.
//! So a copy of the ask is judged afresh: `retry` again while the run is
//! live, and by the steps below once it is not.
//!
//! **Off**, the guard is false and no walk is made: the ask is judged by
//! the steps below. For a whole run that is the control `ka-c0`; in a run
//! of `kag-c0` it is the leader-path page's plant s19.

use alloc::vec::Vec;

use rule::rule;
use wire::change::{Step, Steps, STEP_NUMBER, STEP_TEXT};

use crate::effect::{Answer, Effects, Verdict};
use crate::group::Group;
use crate::judge::{judged, Sent};

/// Retry (SHAPES 11.7: 142).
pub(crate) const RETRY: u8 = 142;

/// A partition's name: the tag and the payload of a row key's first step
/// (SHAPES 5.1). The payload is a text's UTF-8 or a number's `varint`,
/// with no length. A kept name is its tag, then its payload to the end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part<'a> {
    tag: u8,
    payload: &'a [u8],
}

impl<'a> Part<'a> {
    /// The partition of the row key `rows`, a list not walked; none for a
    /// key with no step.
    pub(crate) fn of(rows: &Steps<'a>) -> Option<Part<'a>> {
        let mut walk = *rows;
        let tag = match walk.next()? {
            Step::Text(_) => STEP_TEXT,
            Step::Number(_) => STEP_NUMBER,
        };
        Some(Part { tag, payload: rows.payload()? })
    }

    /// Puts the name after what `names` holds.
    pub(crate) fn keep(&self, names: &mut Vec<u8>) {
        names.push(self.tag);
        names.extend_from_slice(self.payload);
    }

    /// Whether `kept` is this partition's name.
    pub(crate) fn is(&self, kept: &[u8]) -> bool {
        kept.split_first().is_some_and(|(tag, payload)| *tag == self.tag && payload == self.payload)
    }
}

impl Group {
    /// Step 4 of the judge's order, for an ask past the stream check:
    /// `rows` gives its row key, `s` what the stream check read of it, and
    /// `mark` its stream's log-end mark. `own`: the ask is a hand-in's
    /// write, the run's own, which is never refused here. True when the
    /// ask is refused `retry`: it is answered and judged, and the caller
    /// judges it no further.
    ///
    /// `rows` is a closure, called only once a run of the ask's own stream
    /// is live: a row key's steps handed in ready were copied before that
    /// test, on every write (DESIGN 2.5, point 3), and an ask from any
    /// other stream reads no partition name (D's cut; DESIGN 2.5, "The
    /// running calls at once").
    #[inline]
    pub(crate) fn behind<'a>(
        &self,
        rows: impl FnOnce() -> Steps<'a>,
        s: &Sent,
        own: bool,
        mark: u64,
        fx: &mut Effects,
    ) -> bool {
        // The test an ask pays when no call runs. As compiled, a write's
        // path reads the hand-in's flag before it.
        if self.calls.none() {
            return false;
        }
        !own && self.calls.runs_of(s.stream) && self.refuse_behind(&rows(), s, mark, fx)
    }

    /// The walk of the running calls, and the refusal.
    fn refuse_behind(&self, rows: &Steps<'_>, s: &Sent, mark: u64, fx: &mut Effects) -> bool {
        // A later ask of a writer to a partition, while a run of that
        // writer's call to it is live, is refused. Off, it is not: the
        // steps below judge it (the leader-path page's plant s19; for a
        // whole run, the control `ka-c0`).
        let live =
            rule!("stream-numbers.16", Part::of(rows).is_some_and(|p| self.calls.live(s.stream, &p)), off = false);
        if !live {
            return false;
        }
        fx.answers.push(Answer {
            reply: s.reply,
            copy: s.copy,
            code: RETRY,
            version: None,
            current: None,
            skipped: false,
            server: None,
        });
        judged(fx, Verdict::Retry, None, mark);
        true
    }
}
