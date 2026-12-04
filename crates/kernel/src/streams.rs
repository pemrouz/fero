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
//! the log end, which the judge notes. A loss sets the log end back to the
//! applied layer (step B7), so the applied layer keeps what the judge's
//! floors pruned from the log end. A stream shows in a layer's view only
//! once that layer has noted it.
//!
//! **Its own index.** `(slot, stream)` finds a stream's number in an open
//! addressing table of its own, linear probing, entries `id + 1`, 0 empty,
//! that doubles past half full. Streams are never taken out in slice 1.
//! The hash mixes the slot into the stream and multiplies, so streams that
//! count up spread.
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use rule::rule;
use wire::num::{ix, len32};
use wire::Version;

/// A kept answer's place while its record is in the open batch, not yet in
/// an entry of the log.
pub(crate) const OPEN: u64 = 0;

/// An answer kept for one number of a stream: what a repeat of that number
/// is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) number: u64,
    pub(crate) code: u8,
    pub(crate) skipped: bool,
    pub(crate) version: Option<Version>,
    pub(crate) current: Option<Version>,
    /// The index of the log entry that holds its record, or [`OPEN`].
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
}

/// The group's streams.
#[derive(Debug)]
pub(crate) struct Streams {
    /// The index: `id + 1` per slot of the table, 0 empty.
    slots: Vec<u32>,
    /// How many slots the index has, a power of two.
    size: u32,
    list: Vec<Stream>,
}

/// The first size of the index.
const START: u32 = 16;

impl Streams {
    pub(crate) fn new() -> Streams {
        Streams { slots: vec![0; ix(START)], size: START, list: Vec::new() }
    }

    /// The number of `(slot, stream)`, made if the table has no such
    /// stream yet: one probe of the table's own index.
    pub(crate) fn find(&mut self, slot: u16, stream: u64) -> u32 {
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
        &self.list[ix(id)]
    }

    /// The stream numbered `id`, to change.
    pub(crate) fn get_mut(&mut self, id: u32) -> &mut Stream {
        &mut self.list[ix(id)]
    }

    /// The mark the judge reads: the stream's at the log end. Off, the
    /// applied one (the leader-path page's plant M1m).
    pub(crate) fn mark(&self, id: u32) -> u64 {
        let s = &self.list[ix(id)];
        rule!("stream-numbers.4", s.end.mark, off = s.applied.mark)
    }

    /// Every stream, in the order they were made.
    pub(crate) fn all(&self) -> &[Stream] {
        &self.list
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
/// `commit` have: a record in the open batch has not. Off, every kept
/// answer is taken as committed (the leader-path page's plant s10).
pub(crate) fn committed(k: &Kept, commit: u64) -> bool {
    rule!("stream-numbers.8", k.at != OPEN && k.at <= commit, off = true)
}

/// Where `(slot, stream)` starts its probe in an index of `mask + 1`
/// slots.
fn start(slot: u16, stream: u64, mask: u32) -> u32 {
    let h = (stream ^ (u64::from(slot) << 48)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let [.., b4, b5, b6, b7] = h.to_le_bytes();
    u32::from_le_bytes([b4, b5, b6, b7]) & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(number: u64) -> Kept {
        let version = Some(Version::new(0, number).unwrap());
        Kept { number, code: 0, skipped: false, version, current: None, at: OPEN }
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
