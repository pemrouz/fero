//! A group on one copy, and its door (DESIGN 2.4).
//!
//! [`Group::step`] is the one way in that changes a group: it matches the
//! [`Input`] and calls one function. A function the build has not reached
//! yet panics, naming its input and the step of DESIGN 6 that builds it,
//! so a run that reaches it stops there and says why. The read views are in
//! `view.rs`.

use alloc::vec::Vec;

use crate::apply::Room;
use crate::batch::Open;
use crate::big::Big;
use crate::chunks::{Chunks, Share};
use crate::effect::{Effects, Notice};
use crate::index::Index;
use crate::input::{Entry, GroupOpts, Input};
use crate::judge::Warm;
use crate::overlay::Overlay;
use crate::seq::Seq;
use crate::streams::Streams;
use crate::tail::Tail;
#[cfg(feature = "tally")]
use crate::tally::Tally;
use crate::time::Time;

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
    /// The notices made since the last take, in the order made: the
    /// window. Step B8's take hands them on and empties it; until then
    /// nothing does.
    pub(crate) window: Vec<Notice>,
    /// The buffers the apply reuses.
    pub(crate) room: Room,
    /// Keys judged with no place yet (step B5).
    pub(crate) overlay: Overlay,
    /// The slot sequences, the stream table and writer time, applied and
    /// at the log end (step B5).
    pub(crate) seq: Seq,
    pub(crate) streams: Streams,
    pub(crate) time: Time,
    /// The open batch the judge writes its records into (step B5), sealed
    /// at step B6.
    pub(crate) open: Open,
    /// The tail: the records judged past the applied state, the batches
    /// sealed, and the answers waiting (step B6).
    pub(crate) tail: Tail,
    /// The judge's warming room.
    pub(crate) warm: Warm,
    #[cfg(feature = "tally")]
    pub(crate) tally: Tally,
}

impl Group {
    /// A new group with nothing applied: a first start or a restart.
    ///
    /// # Panics
    /// If `o.slots` is not a power of two from 1 to 65,536.
    #[must_use]
    pub fn new(o: &GroupOpts) -> Group {
        assert!(
            o.slots.is_power_of_two() && o.slots <= SLOTS_MAX,
            "kernel: a group's slots are a power of two from 1 to 65,536, not {}",
            o.slots
        );
        Group {
            opts: *o,
            applied: 0,
            taken: 0,
            next: 1,
            next_end: 1,
            term: None,
            share: Share::new(),
            index: Index::new(),
            big: Big::new(),
            window: Vec::new(),
            room: Room::default(),
            overlay: Overlay::default(),
            seq: Seq::new(o.slots),
            streams: Streams::new(),
            time: Time::default(),
            open: Open::default(),
            tail: Tail::default(),
            warm: Warm::default(),
            #[cfg(feature = "tally")]
            tally: Tally::default(),
        }
    }

    /// Takes one input. `fx` is cleared first, keeping its capacity, and
    /// holds what the step gave when it returns.
    ///
    /// # Panics
    /// On an input whose function is not built yet, naming the input and
    /// the step that builds it.
    pub fn step(&mut self, c: &mut Chunks, i: Input<'_>, fx: &mut Effects) {
        fx.clear();
        match i {
            Input::Asks(asks) => self.asks(c, asks, fx),
            Input::HandIn(bytes) => self.hand_in(c, bytes, fx),
            Input::Seal { clock } => self.seal(clock, fx),
            Input::Appended { index, term } => self.appended(index, term),
            Input::Dropped { target, tail } => self.dropped(c, target, tail, fx),
            Input::Committed { index } => self.committed(index, fx),
            Input::Apply(e) => self.apply(c, e, fx),
            Input::Gained { term, tail } => self.gained(c, term, tail),
            Input::Lost => self.lost(c, fx),
            Input::Cut { from } => self.cut(from),
            Input::Take => self.take(c, fx),
            Input::Listen(on) => self.listen(on),
        }
    }

    // Each input's function. One not built yet names the step of DESIGN 6
    // that builds it, and that step gives it its body.

    /// E3: hand-ins (`hand.rs`).
    fn hand_in(&mut self, _: &mut Chunks, _: &[u8], _: &mut Effects) {
        not_built("HandIn", "D2");
    }

    /// E5: the batch's place in the log (`tail.rs`).
    fn appended(&mut self, index: u64, term: u64) {
        self.tail.appended(index, term);
    }

    /// E5: a dropped proposal (`lead.rs`).
    fn dropped(&mut self, _: &mut Chunks, _: Option<u32>, _: &[Entry<'_>], _: &mut Effects) {
        not_built("Dropped", "B7");
    }

    /// E6: answers whose log end has committed (`tail.rs`).
    fn committed(&mut self, index: u64, fx: &mut Effects) {
        self.tail.committed(index, &mut self.streams, fx);
    }

    /// E8: a gain folds the tail (`lead.rs`). Step B6 builds only the gain
    /// with nothing to fold and nothing to build again: a copy that has
    /// applied no record and holds none past that, and whose tail's entries
    /// hold none, so its log end is a new group's, the applied state. The
    /// gain gives the term this copy leads in. Every other gain is step
    /// B7's: a follower's above all, since its apply moved only the applied
    /// layer, and its log end is built again from it (`writer-judging.5`).
    fn gained(&mut self, _: &mut Chunks, term: u64, tail: &[Entry<'_>]) {
        let past = !self.tail.is_empty() || self.open.count > 0 || self.next != 1;
        if past || tail.iter().any(|e| !e.data.is_empty()) {
            not_built("Gained", "B7");
        }
        self.next_end = self.next;
        self.term = Some(term);
    }

    /// E9: a loss (`lead.rs`).
    fn lost(&mut self, _: &mut Chunks, _: &mut Effects) {
        not_built("Lost", "B7");
    }

    /// E10: a cut (`lead.rs`).
    fn cut(&mut self, _: u64) {
        not_built("Cut", "B7");
    }

    /// E13: the take (`window.rs`).
    fn take(&mut self, _: &mut Chunks, _: &mut Effects) {
        not_built("Take", "B8");
    }

    /// E13: listen (`window.rs`).
    fn listen(&mut self, _: bool) {
        not_built("Listen", "B8");
    }
}

/// The panic of an input whose function is not built yet.
fn not_built(input: &str, step: &str) -> ! {
    panic!("kernel: Input::{input} is not built yet; step {step} builds it (DESIGN 6)")
}
