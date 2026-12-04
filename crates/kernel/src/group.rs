//! A group on one copy, and its door (DESIGN 2.4).
//!
//! [`Group::step`] is the one way in that changes a group: it matches the
//! [`Input`] and calls one function. A function the build has not reached
//! yet panics, naming its input and the step of DESIGN 6 that builds it,
//! so a run that reaches it stops there and says why. The read views are in
//! `view.rs`.

use alloc::vec::Vec;

use crate::apply::Room;
use crate::big::Big;
use crate::chunks::{Chunks, Share};
use crate::effect::{Effects, Notice};
use crate::index::Index;
use crate::input::{Ask, Entry, GroupOpts, Input};
#[cfg(feature = "tally")]
use crate::tally::Tally;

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
            share: Share::new(),
            index: Index::new(),
            big: Big::new(),
            window: Vec::new(),
            room: Room::default(),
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

    /// E2, E4: the judge (`judge.rs`).
    fn asks(&mut self, _: &mut Chunks, _: &[Ask<'_>], _: &mut Effects) {
        not_built("Asks", "B5");
    }

    /// E3: hand-ins (`hand.rs`).
    fn hand_in(&mut self, _: &mut Chunks, _: &[u8], _: &mut Effects) {
        not_built("HandIn", "D2");
    }

    /// E5: the seal (`batch.rs`).
    fn seal(&mut self, _: u64, _: &mut Effects) {
        not_built("Seal", "B6");
    }

    /// E5: the batch's place in the log (`tail.rs`).
    fn appended(&mut self, _: u64, _: u64) {
        not_built("Appended", "B6");
    }

    /// E5: a dropped proposal (`lead.rs`).
    fn dropped(&mut self, _: &mut Chunks, _: Option<u32>, _: &[Entry<'_>], _: &mut Effects) {
        not_built("Dropped", "B7");
    }

    /// E6: answers whose log end has committed (`tail.rs`).
    fn committed(&mut self, _: u64, _: &mut Effects) {
        not_built("Committed", "B6");
    }

    /// E7, E11: the apply (`apply.rs`): from bytes since B4, from tail
    /// rows at B6.
    fn apply(&mut self, c: &mut Chunks, e: Entry<'_>, fx: &mut Effects) {
        self.apply_bytes(c, e, fx);
    }

    /// E8: a gain folds the tail (`lead.rs`).
    fn gained(&mut self, _: &mut Chunks, _: u64, _: &[Entry<'_>]) {
        not_built("Gained", "B7");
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
