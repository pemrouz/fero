//! A group on one copy, and its door (DESIGN 2.4).
//!
//! [`Group::step`] is the one way in that changes a group: it matches the
//! [`Input`] and calls one function. The read views are in `view.rs`.

use crate::apply::Room;
use crate::batch::Open;
use crate::big::Big;
use crate::calls::Calls;
use crate::chunks::{Chunks, Share};
use crate::effect::Effects;
use crate::expiry::Expiry;
use crate::fences::Fences;
use crate::index::{place_key, Index};
use crate::input::{GroupOpts, Held, Input, NoneHeld};
use crate::lapse::Lapses;
use crate::overlay::Overlay;
use crate::seq::Seq;
use crate::shape::Walk;
use crate::streams::Streams;
use crate::tail::Tail;
#[cfg(feature = "tally")]
use crate::tally::Tally;
use crate::ties::Ties;
use crate::time::Time;
use crate::warm::Warm;
use crate::whole::Whole;
use crate::window::Window;

/// The most slots a resource has: a slot is a `u16`.
const SLOTS_MAX: u32 = 1 << 16;

/// One group's state on one copy (ROWSTORE's region).
#[derive(Debug)]
pub struct Group {
    pub(crate) opts: GroupOpts,
    /// The index of the last entry applied.
    pub(crate) applied: u64,
    /// The applied index at the last take.
    pub(crate) taken: u64,
    /// The offset of the next record to apply: one past the last record
    /// applied. Offsets count a group's records from 1 (SHAPES 5.3 field
    /// 5).
    pub(crate) next: u64,
    /// The offset the next batch sealed starts at: one past the last record
    /// sealed, or `next` when none is past the applied state.
    pub(crate) next_end: u64,
    /// The term this copy leads in, which a seal writes in the batch's head
    /// and the apply from tail rows checks; none on a copy that has gained
    /// no term.
    pub(crate) term: Option<u64>,
    /// The group's places: its share of the resource's chunks.
    pub(crate) share: Share,
    /// The key index: a key's hash to its row number.
    pub(crate) index: Index,
    /// Long rows' bytes.
    pub(crate) big: Big,
    /// The window: the notices made since the last take, in the order
    /// made, the listener's switch, and the copies of places saved before
    /// their first edit since the last take (`window.rs`).
    pub(crate) window: Window,
    /// The buffers the apply reuses.
    pub(crate) room: Room,
    /// Keys judged with no place yet.
    pub(crate) overlay: Overlay,
    /// The slot sequences, the stream table and writer time, applied and
    /// at the log end.
    pub(crate) seq: Seq,
    pub(crate) streams: Streams,
    /// The fence table: each lock's highest token, applied and at the log
    /// end (`fence-tokens.1`, `.2`; `fences.rs`).
    pub(crate) fences: Fences,
    pub(crate) time: Time,
    /// The open batch the judge writes its records into.
    pub(crate) open: Open,
    /// The tail: the records judged past the applied state, the batches
    /// sealed, and the answers waiting.
    pub(crate) tail: Tail,
    /// The judge's warming room.
    pub(crate) warm: Warm,
    /// The calls taken in the term this copy leads in whose run has not
    /// ended.
    pub(crate) calls: Calls,
    /// The judge's index of the tail and its kept folds, for
    /// `shape-rule.2` (`shape.rs`).
    pub(crate) walk: Walk,
    pub(crate) lapses: Lapses,
    /// The batch being judged whole, if any (`writer-judging.6`; `whole.rs`).
    pub(crate) whole: Whole,
    /// How often what the judge reads changed otherwise than by a record: a
    /// batch dropped, or a lapse fed (`check.rs`).
    pub(crate) shifts: u64,
    /// Whether the last question of a step stood (`step.rs`, "Behind").
    pub(crate) stood: bool,
    /// The rows' ends: the side table, the leader's heap and W
    /// (`writer-time.4`, `.5`; `expiry.rs`).
    pub(crate) expiry: Expiry,
    /// The rows' ties to sessions: the side tables, the index by session
    /// and the leader's queue (`presence-rows.4`, `.6`; `ties.rs`).
    pub(crate) ties: Ties,
    /// Whether the group keeps rows: false for a group of a resource opened
    /// with `rows: false` (`stream-rows.1`; `rowless.rs`).
    pub(crate) keeps_rows: bool,
    #[cfg(feature = "tally")]
    pub(crate) tally: Tally,
    /// For tests only, with the tally: whether the apply folds each record
    /// alone, never a run in one pass (`Group::fold_runs`).
    #[cfg(feature = "tally")]
    pub(crate) alone: bool,
    /// Whether every write the judge takes is entered at once in its row's
    /// pending value: another way, kept for one timed test (feature
    /// `overlay`).
    #[cfg(feature = "overlay")]
    pub(crate) entered: bool,
}

impl Group {
    /// A new group with nothing applied: a first start or a restart.
    ///
    /// # Panics
    /// If `o.slots` is not a power of two from 1 to 65,536, or `o.held` is
    /// empty or passes the last slot.
    #[must_use]
    pub fn new(o: &GroupOpts) -> Group {
        assert!(
            o.slots.is_power_of_two() && o.slots <= SLOTS_MAX,
            "kernel: a group's slots are a power of two from 1 to 65,536, not {}",
            o.slots
        );
        let (first, count) = o.held;
        assert!(
            count >= 1 && first < o.slots && count <= o.slots - first,
            "kernel: a group holds a run of one slot or more inside its {} slots, not {count} from {first}",
            o.slots
        );
        Group {
            opts: *o,
            applied: 0,
            taken: 0,
            next: 1,
            next_end: 1,
            term: None,
            share: Share::new(o.key),
            index: Index::new(o.key),
            big: Big::new(),
            window: Window::new(),
            room: Room::default(),
            overlay: Overlay::default(),
            seq: Seq::new(o.slots),
            streams: Streams::new(o.key),
            fences: Fences::new(o.key),
            time: Time::default(),
            open: Open::default(),
            tail: Tail::default(),
            warm: Warm::default(),
            calls: Calls::default(),
            walk: Walk::default(),
            lapses: Lapses::default(),
            whole: Whole::default(),
            shifts: 0,
            stood: false,
            expiry: Expiry::new(place_key(&o.key)),
            ties: Ties::new(place_key(&o.key)),
            keeps_rows: true,
            #[cfg(feature = "tally")]
            tally: Tally::default(),
            #[cfg(feature = "tally")]
            alone: false,
            #[cfg(feature = "overlay")]
            entered: false,
        }
    }

    /// The group begins again with nothing applied. Its rows stand as the
    /// main thread was told them, for what is applied next to change, and so
    /// does what its open and this life gave it.
    pub(crate) fn begins_again(&mut self) {
        let mut old = core::mem::replace(self, Group::new(&self.opts));
        core::mem::swap(&mut self.share, &mut old.share);
        core::mem::swap(&mut self.index, &mut old.index);
        core::mem::swap(&mut self.big, &mut old.big);
        core::mem::swap(&mut self.window, &mut old.window);
        self.keeps_rows = old.keeps_rows;
        self.lapses = old.lapses.again();
        self.open.level = old.open.level;
        self.shifts = old.shifts + 1;
    }

    /// Ends the group: its places go back to the resource's chunks.
    pub(crate) fn leave(self, c: &mut Chunks) {
        self.share.back(c);
    }

    /// For timing only (spec/SURFACE.md 5.6, "The overlay"): with
    /// `on`, every write the judge takes is entered at once in the pending
    /// value of its row, so a check finds the value made and walks
    /// nothing; off, as the judge ships, a row's value is made at the next
    /// read of it.
    #[cfg(feature = "overlay")]
    pub fn enter_at_judging(&mut self, on: bool) {
        self.entered = on;
    }

    /// For tests only, with the tally (spec/SURFACE.md 5.15): with
    /// `on` false, the apply folds each record alone, as before the run's
    /// pass, so a twin copy can hold what each record notes to the fold of
    /// each alone; on, as the apply ships.
    #[cfg(feature = "tally")]
    pub fn fold_runs(&mut self, on: bool) {
        self.alone = !on;
    }

    /// Whether the apply folds each record alone: only a test's twin
    /// (`Group::fold_runs`), never as the apply ships.
    #[inline(always)]
    pub(crate) fn alone(&self) -> bool {
        #[cfg(feature = "tally")]
        return self.alone;
        #[cfg(not(feature = "tally"))]
        false
    }

    /// Takes one input. `fx` is cleared first, keeping its capacity, and
    /// holds what the step gave when it returns.
    ///
    /// # Panics
    /// On a caller's fault or a kernel fault, as each input's function
    /// names it.
    pub fn step(&mut self, c: &mut Chunks, i: Input<'_>, fx: &mut Effects) {
        self.step_held(c, i, &NoneHeld, fx);
    }

    /// Takes one input, as [`Group::step`] does, with `held` the batches
    /// the caller holds sealed and not yet applied, which the judge reads
    /// for `shape-rule.2` (DESIGN 2.5; [`Held`]). Only an ask and a
    /// step's question read it.
    ///
    /// # Panics
    /// As [`Group::step`], and when the judge needs a batch `held` does
    /// not give: the caller's fault.
    pub fn step_held(&mut self, c: &mut Chunks, i: Input<'_>, held: &dyn Held, fx: &mut Effects) {
        fx.clear();
        match i {
            Input::Asks(asks) => self.asks(c, asks, held, fx),
            Input::Call(call) => self.call(&call, fx),
            Input::Step(q) => self.question(c, &q, held, fx),
            Input::Look(asks) => self.look_at(c, asks, held, fx),
            Input::Refuse(ask, code, row) => self.refuse_checked(c, ask, code, row, fx),
            Input::Seal { clock } => self.seal(c, clock, fx),
            Input::Appended { index, term } => self.appended(index, term),
            Input::Dropped { target, tail } => self.dropped(c, target, tail, fx),
            Input::Committed { index } => self.committed(index, fx),
            Input::Apply(e) => self.apply(c, e, None, fx),
            Input::Opened(e, mark) => self.apply(c, e, Some(mark), fx),
            Input::Gained { term, tail } => self.gained(c, term, tail),
            Input::Lost => self.lost(c, fx),
            Input::Cut { from } => self.cut(from),
            Input::Take => {
                self.take(c, fx);
                self.window.taken(c);
            }
            Input::Ahead => {
                self.take(c, fx);
                self.window.ahead(fx);
            }
            Input::Taken => self.window.taken(c),
            Input::Listen(on) => self.listen(on),
            Input::Lapsed { session } => self.lapse_fed(session),
        }
    }

    // Each input's function: the judge's in `judge.rs`, a call's in
    // `calls.rs`, a question's in `step.rs`, the seal's in `batch.rs`, the
    // apply's in `apply.rs`, a gain's, a loss's, a drop's and a cut's in
    // `lead.rs`, and the rest below.

    /// E5: the batch's place in the log (`tail.rs`).
    fn appended(&mut self, index: u64, term: u64) {
        self.tail.appended(index, term);
    }

    /// E6: answers whose log end has committed (`tail.rs`), then each
    /// call whose handler ended and whose records have all committed
    /// (`calls.rs`).
    fn committed(&mut self, index: u64, fx: &mut Effects) {
        self.tail.committed(index, &mut self.streams, fx);
        self.calls.committed(&self.tail, fx);
    }

    /// E13: the take (`window.rs`): the window handed on, or its rows to
    /// read again, and the reads as of the applied state from now. Each
    /// call taken since the last take and still running goes up
    /// (`calls.rs`).
    fn take(&mut self, c: &Chunks, fx: &mut Effects) {
        self.window.take(c, &self.big, fx);
        self.calls.take(self.term, fx);
        self.taken = self.applied;
    }

    /// E13: a listener comes or goes, from the next take (`window.rs`).
    fn listen(&mut self, on: bool) {
        self.window.listen(on);
    }
}
