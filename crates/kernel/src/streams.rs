//! The stream table (DESIGN 2.2): per `(slot, stream)`, the mark applied
//! and at the log end, and the answers kept for its numbers.
//!
//! A writer numbers its asks in a stream (`stream-numbers.1`). The judge
//! reads the stream's mark at the log end (`stream-numbers.4`): an ask at
//! or below it is a repeat, answered from its kept answer and never judged
//! again (`stream-numbers.7`, `.8`). Each record noted raises the mark and
//! keeps its answer, and drops the answers below the writer's floor
//! (`stream-numbers.9`).
//!
//! **Two layers, as the model's two tables.** Each stream keeps its mark
//! and its kept answers twice: as applied, which the apply notes, and at
//! the log end, which the judge and a gain's fold note. A loss and a drop
//! set the log end of each stream a tail row names back to the applied
//! layer, and a gain's start every stream's (step B7), so the applied layer
//! keeps what the judge's floors pruned from the log end. A stream shows
//! in a layer's view only once that layer has noted it.
//!
//! **Its own index.** `(slot, stream)` finds a stream's number in an open
//! addressing table of its own, linear probing, entries `id + 1`, 0 empty,
//! that doubles past half full. Streams are never taken out in slice 1.
//! The hash multiplies the stream, puts the slot in the low bits,
//! multiplies again and starts at the top bits, so slots and streams that
//! count up spread; a unit test pins how few entries finds step past.
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use rule::rule;
use wire::num::{ix, len32};
use wire::Version;

use crate::tail::BATCH;

/// An answer kept for one number of a stream: what a repeat of that number
/// is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) number: u64,
    pub(crate) code: u8,
    pub(crate) skipped: bool,
    pub(crate) version: Option<Version>,
    pub(crate) current: Option<Version>,
    /// The index of the log entry that holds its record. On the log-end
    /// layer, until the commit reaches its record, the local number of the
    /// batch that holds it, tagged with [`BATCH`] (`tail.rs`).
    pub(crate) at: u64,
}

/// One stream of one slot, in both layers.
#[derive(Debug)]
pub(crate) struct Stream {
    pub(crate) slot: u16,
    pub(crate) stream: u64,
    pub(crate) applied: Layer,
    pub(crate) end: Layer,
}

/// One layer of a stream: whether it has noted the stream, its mark, and
/// its kept answers by rising number.
#[derive(Debug, Default)]
pub(crate) struct Layer {
    pub(crate) noted: bool,
    pub(crate) mark: u64,
    pub(crate) kept: VecDeque<Kept>,
}

impl Layer {
    /// Notes a record of number `k.number` with the writer's `floor`: the
    /// mark rises to it unless `raise` is off, the answers below the floor
    /// go, and its answer is kept.
    pub(crate) fn note(&mut self, floor: u64, k: Kept, raise: bool) {
        self.noted = true;
        if raise {
            self.mark = self.mark.max(k.number);
        }
        // An answer is kept until the writer's floor passes it. Off, every
        // answer kept before goes.
        let keep = rule!("stream-numbers.9", floor, off = u64::MAX);
        while self.kept.front().is_some_and(|f| f.number < keep) {
            self.kept.pop_front();
        }
        match self.kept.back() {
            Some(b) if b.number >= k.number => match self.kept.binary_search_by_key(&k.number, |f| f.number) {
                Ok(i) => self.kept[i] = k,
                Err(i) => self.kept.insert(i, k),
            },
            _ => self.kept.push_back(k),
        }
    }

    /// The answer kept for `number`, if any.
    pub(crate) fn kept(&self, number: u64) -> Option<Kept> {
        self.kept.binary_search_by_key(&number, |f| f.number).ok().map(|i| self.kept[i])
    }

    /// The commit reached the record of `number`: its kept answer, if it
    /// still names the record by `from`, names it by `index` from now on.
    pub(crate) fn settle(&mut self, number: u64, from: u64, index: u64) {
        if let Ok(i) = self.kept.binary_search_by_key(&number, |f| f.number) {
            let k = &mut self.kept[i];
            if k.at == from {
                k.at = index;
            }
        }
    }
}

impl Stream {
    /// Sets the log-end layer back to the applied one: its noting, its
    /// mark and its kept answers (a loss, a drop and a gain's start, step
    /// B7).
    pub(crate) fn reset_end(&mut self) {
        let Stream { applied, end, .. } = self;
        end.noted = applied.noted;
        end.mark = applied.mark;
        end.kept.clear();
        end.kept.extend(applied.kept.iter().copied());
    }
}

/// The group's streams.
#[derive(Debug)]
pub(crate) struct Streams {
    /// The index: `id + 1` per slot of the table, 0 empty.
    slots: Vec<u32>,
    /// How many slots the index has, a power of two.
    size: u32,
    list: Vec<Stream>,
    /// How many finds it made, when the tally is built (CP3).
    #[cfg(feature = "tally")]
    pub(crate) finds: u64,
    /// How many streams it handed out, to read or to write, when the tally
    /// is built (PK7). A read takes the table shared, so the count is a
    /// cell.
    #[cfg(feature = "tally")]
    handed: core::cell::Cell<u64>,
}

/// The first size of the index.
const START: u32 = 16;

impl Streams {
    /// Its index's, its list's and every kept answer's room in bytes, when
    /// the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let kept = self.list.iter().map(|s| cap(&s.applied.kept) + cap(&s.end.kept)).sum::<u64>();
        cap(&self.slots) + cap(&self.list) + kept
    }

    pub(crate) fn new() -> Streams {
        Streams {
            slots: vec![0; ix(START)],
            size: START,
            list: Vec::new(),
            #[cfg(feature = "tally")]
            finds: 0,
            #[cfg(feature = "tally")]
            handed: core::cell::Cell::new(0),
        }
    }

    /// How many streams it handed out, to read or to write, counted inside
    /// each way out of the table, whoever asked (PK7): one for each
    /// [`Streams::get`], [`Streams::get_mut`] and [`Streams::mark`], and
    /// every stream for each [`Streams::all`] and [`Streams::reset_ends`].
    /// Those are the only ways to a stream's layers but the tally's own
    /// measure of room, so a walk of every stream's layers shows here,
    /// wherever it is made. A find's probe reads streams' names, not their
    /// layers, and counts as finds (CP3).
    #[cfg(feature = "tally")]
    pub(crate) fn handed(&self) -> u64 {
        self.handed.get()
    }

    /// Counts `n` streams handed out, when the tally is built (PK7).
    #[cfg(feature = "tally")]
    fn hand(&self, n: u64) {
        self.handed.set(self.handed.get() + n);
    }

    #[cfg(not(feature = "tally"))]
    #[inline]
    fn hand(&self, _: u64) {}

    /// How many streams the table holds, as a count of streams handed out.
    fn every(&self) -> u64 {
        u64::from(len32(&self.list).unwrap_or(u32::MAX))
    }

    /// The number of `(slot, stream)`, made if the table has no such
    /// stream yet: one probe of the table's own index.
    pub(crate) fn find(&mut self, slot: u16, stream: u64) -> u32 {
        #[cfg(feature = "tally")]
        {
            self.finds += 1;
        }
        let mask = self.size - 1;
        let mut at = start(slot, stream, mask);
        loop {
            match self.slots[ix(at)] {
                0 => break,
                e => {
                    let s = &self.list[ix(e - 1)];
                    if s.slot == slot && s.stream == stream {
                        return e - 1;
                    }
                }
            }
            at = (at + 1) & mask;
        }
        let id = len32(&self.list).filter(|&n| n < u32::MAX).expect("kernel: fewer than 2^32 streams in a group");
        self.list.push(Stream { slot, stream, applied: Layer::default(), end: Layer::default() });
        self.slots[ix(at)] = id + 1;
        if u64::from(id + 1) * 2 > u64::from(self.size) {
            self.grow();
        }
        id
    }

    /// The stream numbered `id`.
    pub(crate) fn get(&self, id: u32) -> &Stream {
        self.hand(1);
        &self.list[ix(id)]
    }

    /// The stream numbered `id`, to change.
    pub(crate) fn get_mut(&mut self, id: u32) -> &mut Stream {
        self.hand(1);
        &mut self.list[ix(id)]
    }

    /// The mark the judge reads: the stream's at the log end. Off, the
    /// applied one (the leader-path page's plant M1m).
    pub(crate) fn mark(&self, id: u32) -> u64 {
        self.hand(1);
        let s = &self.list[ix(id)];
        rule!("stream-numbers.4", s.end.mark, off = s.applied.mark)
    }

    /// Every stream, in the order they were made.
    pub(crate) fn all(&self) -> &[Stream] {
        self.hand(self.every());
        &self.list
    }

    /// Sets every stream's log-end layer back to its applied one: a gain's
    /// start, since a follower's apply notes only the applied layer.
    pub(crate) fn reset_ends(&mut self) {
        self.hand(self.every());
        for s in &mut self.list {
            s.reset_end();
        }
    }

    /// Doubles the index and puts each stream in again.
    fn grow(&mut self) {
        let size = self.size.checked_mul(2).expect("kernel: a stream index below 2^32 slots");
        let mask = size - 1;
        let mut slots = vec![0; ix(size)];
        for (id, s) in (1u32..).zip(&self.list) {
            let mut at = start(s.slot, s.stream, mask);
            while slots[ix(at)] != 0 {
                at = (at + 1) & mask;
            }
            slots[ix(at)] = id;
        }
        self.slots = slots;
        self.size = size;
    }
}

/// Whether a kept answer's record has committed, when entries up to
/// `commit` have: one named by its batch has not. Off, every kept answer
/// is taken as committed (the leader-path page's plant s10).
pub(crate) fn committed(k: &Kept, commit: u64) -> bool {
    rule!("stream-numbers.8", k.at & BATCH == 0 && k.at <= commit, off = true)
}

/// Where `(slot, stream)` starts its probe in an index of `mask + 1`
/// slots, a power of two: the stream mixed by a multiply, the slot put in
/// its low bits, both mixed by a second multiply, and the start taken from
/// the top bits, which every bit below them moves. (A slot put in the high
/// bits before one multiply moved none of the bits a start was taken from,
/// so all of one stream's slots started in one place.)
fn start(slot: u16, stream: u64, mask: u32) -> u32 {
    let h = (stream.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(slot)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let top = h.checked_shr(64 - mask.count_ones()).unwrap_or(0);
    u32::try_from(top).unwrap_or(0) & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(number: u64) -> Kept {
        let version = Some(Version::new(0, number).unwrap());
        Kept { number, code: 0, skipped: false, version, current: None, at: BATCH }
    }

    #[test]
    fn a_stream_keeps_its_number_as_the_index_grows() {
        let mut s = Streams::new();
        let ids: Vec<u32> = (0..200u64).map(|n| s.find(u16::try_from(n % 2).unwrap(), n / 2)).collect();
        assert_eq!(ids, (0..200).collect::<Vec<u32>>());
        assert!(s.size >= 512, "grown past half full: {}", s.size);
        for n in 0..200u64 {
            let slot = u16::try_from(n % 2).unwrap();
            let id = s.find(slot, n / 2);
            assert_eq!(id, u32::try_from(n).unwrap());
            assert_eq!((s.get(id).slot, s.get(id).stream), (slot, n / 2));
        }
        assert_eq!(s.all().len(), 200, "a find of a stream it holds makes none");
    }

    /// How many entries finds step past before each stream's own, summed
    /// over every stream the table holds, and the most for one.
    fn walks(s: &Streams) -> (u64, u32) {
        let mask = s.size - 1;
        let (mut sum, mut most) = (0, 0);
        for st in &s.list {
            let mut at = start(st.slot, st.stream, mask);
            let mut n = 0u32;
            loop {
                let e = s.slots[ix(at)];
                let held = &s.list[ix(e - 1)];
                if (held.slot, held.stream) == (st.slot, st.stream) {
                    break;
                }
                n += 1;
                at = (at + 1) & mask;
            }
            sum += u64::from(n);
            most = most.max(n);
        }
        (sum, most)
    }

    /// The hash spreads the slot as well as the stream: one writer's stream
    /// in each of SHAPES' 4,096 slots, 64 writers in 64 slots, and 4,096
    /// streams counting up in one slot each step past fewer entries than
    /// streams, summed. A hash that left the slot out started all of one
    /// stream's slots in one place, and a find walked about 2,048 of them.
    #[test]
    fn finds_walk_few_entries_whatever_the_slots_and_streams() {
        let shapes: [&[(u16, u64)]; 3] = [
            &(0..4096u16).map(|slot| (slot, 1)).collect::<Vec<_>>(),
            &(0..4096u16).map(|n| (n / 64, u64::from(n % 64) + 1)).collect::<Vec<_>>(),
            &(0..4096u64).map(|stream| (0, stream)).collect::<Vec<_>>(),
        ];
        for (k, shape) in shapes.iter().enumerate() {
            let mut s = Streams::new();
            for &(slot, stream) in *shape {
                s.find(slot, stream);
            }
            let (sum, most) = walks(&s);
            assert!(sum < 4096, "shape {k}: {sum} entries stepped past for 4,096 streams, the most {most}");
        }
    }

    #[test]
    fn a_layer_raises_its_mark_keeps_answers_in_order_and_prunes_below_the_floor() {
        let mut l = Layer::default();
        l.note(0, kept(3), true);
        l.note(0, kept(1), true);
        l.note(0, kept(2), false);
        assert_eq!((l.noted, l.mark), (true, 3));
        assert_eq!(l.kept.iter().map(|k| k.number).collect::<Vec<_>>(), [1, 2, 3]);
        // A number noted again replaces its answer.
        let again = Kept { code: 50, ..kept(2) };
        l.note(0, again, true);
        assert_eq!(l.kept(2), Some(again));
        // The floor drops what is below it, never the mark.
        l.note(3, kept(5), true);
        assert_eq!(l.kept.iter().map(|k| k.number).collect::<Vec<_>>(), [3, 5]);
        assert_eq!((l.mark, l.kept(1)), (5, None));
    }
}
