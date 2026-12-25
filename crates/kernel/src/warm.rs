//! The warming (DESIGN 2.5, 5.6; the leader-path page's E2).
//! [`Input::Asks`](crate::Input::Asks) hands a step's asks at once. Before
//! any is judged, their keys are hashed, each table given room for the
//! step's keys, each key counted once, then their first key index entries
//! found, then both cache lines of the places found touched, each pass over
//! all the asks before the next, so their cache misses overlap. The find
//! each warming makes is the ask's one probe of the key index: the judge
//! goes on from where it stopped (`end.rs`, CP3). A group that keeps no rows
//! reads no key, so it warms none (`stream-rows.1`; `rowless.rs`).

use wire::num::ix;

use crate::chunks::Chunks;
use crate::end::Warmed;
use crate::group::Group;
use crate::index::Id;
use crate::input::Ask;
use crate::judge::key_of;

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
    /// In a step with a bare mark, the place among the step's asks of
    /// each ask with a key, in order; filled only in such a step.
    keyed: alloc::vec::Vec<u32>,
    /// What touching the places read, kept so the reads stay.
    touched: u64,
    /// An op's result, a number in its one legal form: made here, then
    /// copied into its record and its tail row.
    pub(crate) made: alloc::vec::Vec<u8>,
    /// The row after an op's result, a plain field write or a merge, made
    /// only to measure it when the row might pass 64 MiB
    /// (`writer-judging.8`).
    pub(crate) edit: alloc::vec::Vec<u8>,
    /// The room a merge's keys are set in, to measure its row so.
    pub(crate) each: wire::edit::EachRoom,
}

impl Warm {
    /// The hash and the find of the step's `k`th ask with a key.
    #[inline(always)]
    pub(crate) fn of(&self, k: u32) -> (u32, Warmed) {
        (self.hashes[ix(k)], self.found[ix(k)])
    }

    /// Its room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let made = cap(&self.made) + cap(&self.edit) + self.each.room();
        cap(&self.hashes) + cap(&self.order) + cap(&self.found) + cap(&self.keyed) + made
    }
}

impl Group {
    /// The passes of the warming, over a step's `asks`.
    pub(crate) fn warm(&mut self, c: &Chunks, asks: &[Ask<'_>]) {
        if !self.keeps_rows {
            return;
        }
        let Group { index, warm, .. } = self;
        warm.hashes.clear();
        warm.found.clear();
        // A bare mark has no key: it is not hashed, given room, found or
        // touched.
        for key in asks.iter().filter_map(key_of) {
            warm.hashes.push(index.hash(key));
        }
        let all = warm.hashes.len() == asks.len();
        if !all {
            warm.keyed.clear();
            warm.keyed.extend((0u32..).zip(asks).filter_map(|(i, a)| key_of(a).map(|_| i)));
        }
        let at = &warm.keyed;
        index.reserve(&warm.hashes, &mut warm.order, |i, j| keyed(asks, all, at, i) == keyed(asks, all, at, j));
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
}

/// The `i`th key of a step's asks, counting only the asks with a key:
/// the `i`th ask's when `all` of them have one, else the ask at `at`'s
/// `i`th place.
fn keyed<'a>(asks: &[Ask<'a>], all: bool, at: &[u32], i: u32) -> &'a [u8] {
    let place = if all { i } else { at[ix(i)] };
    key_of(&asks[ix(place)]).unwrap_or_default()
}
