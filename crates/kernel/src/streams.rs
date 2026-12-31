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
//! **Two layers.** Each stream keeps its mark
//! and its kept answers twice: as applied, which the apply notes, and at
//! the log end, which the judge and a gain's fold note. A loss and a drop
//! set the log end of each stream a tail row names back to the applied
//! layer, and a gain's start every stream's, so the applied layer keeps
//! what the judge's floors pruned from the log end. A stream shows in a
//! layer's view only once that layer has noted it.
//!
//! **Kept answers at home** (DESIGN 2.2, 5.6 cut 1). A stream is two
//! cache lines: its name and its log-end layer, which the judge reads, in
//! the first, and its applied layer, which the apply writes, in the
//! second. Each layer keeps its first [`HOME`] answers in the stream's own
//! record and spills the rest to a list beside the streams, read only when
//! the layer says it holds some, so a steady note reaches no block of its
//! own (CP10). A heap block a layer cost two misses one after the other
//! with many writers: the stream's line, then its block.
//!
//! **Its own index.** `(slot, stream)` finds a stream's number in an open
//! addressing table of its own, linear probing, entries `id + 1`, 0 empty,
//! that doubles past half full. Streams are never taken out in slice 1.
//! A probe starts at SipHash-1-3 of the stream and the slot under the
//! group's key, the one its key index hashes by, so ids a client picks
//! cannot be made to start in one place (DESIGN 2.2, "The stream table's
//! start, keyed"); unit tests pin how few entries finds step past.
//!
//! **A deriver's marks** (the deriver's design, 2.9; stage M). A deriver
//! reader's stream has bit 63 set and its name's part in bits 12 to 62.
//! [`Streams::marks_of`] gives each such stream of one name part with its
//! applied mark, never the log end's (`srchi-marks.14`).
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use rule::rule;
use wire::num::{ix, ix8, len32};
use wire::record::MARK_STREAM;
use wire::Version;

use crate::index::{stream_hash, Key};
use crate::tail::BATCH;

/// The id of a slot leader's own stream, in which a step's writes go
/// (`stream-numbers.12`; SHAPES 5.2, field 5) and the removes fero makes
/// by itself (`expiry.rs`).
pub(crate) const OWN: u64 = 0;

/// How many kept answers a layer holds in its stream's own record before
/// the rest go to the stream's spill: the pool's dial (DESIGN 7.2), first
/// value 1, since a writer's numbers in one slot's stream jump by about
/// the slot count, so a layer in steady state holds one.
pub(crate) const HOME: u8 = 1;

/// An answer kept for one number of a stream: what a repeat of that number
/// is answered. 32 bytes: the version a done answer names and the version
/// a `conflict` names are never both there, so one word holds whichever
/// is, as its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) number: u64,
    /// The index of the log entry that holds its record. On the log-end
    /// layer, until the commit reaches its record, the local number of the
    /// batch that holds it, tagged with [`BATCH`] (`tail.rs`).
    pub(crate) at: u64,
    /// The number of `version` or of `current`, as `which` says.
    ver: u64,
    pub(crate) code: u8,
    pub(crate) skipped: bool,
    /// 0 neither, 1 `version`, 2 `current`.
    which: u8,
}

impl Kept {
    /// An empty room for a kept answer.
    const NONE: Kept = Kept { number: 0, at: 0, ver: 0, code: 0, skipped: false, which: 0 };

    /// A kept answer. At most one of `version` and `current` is given.
    ///
    /// # Panics
    /// When both are given, which no answer names.
    pub(crate) fn new(
        number: u64,
        code: u8,
        skipped: bool,
        version: Option<Version>,
        current: Option<Version>,
        at: u64,
    ) -> Kept {
        let (ver, which) = match (version, current) {
            (None, None) => (0, 0),
            (Some(v), None) => (v.number(), 1),
            (None, Some(c)) => (c.number(), 2),
            (Some(_), Some(_)) => panic!("kernel: a kept answer names one version at most"),
        };
        Kept { number, at, ver, code, skipped, which }
    }

    /// The version a done answer names.
    pub(crate) fn version(&self) -> Option<Version> {
        (self.which == 1).then(|| back(self.ver))
    }

    /// The row's version a `conflict` names.
    pub(crate) fn current(&self) -> Option<Version> {
        (self.which == 2).then(|| back(self.ver))
    }
}

/// A version from its number, which [`Version::number`] gave: a kept
/// answer's ([`Kept::new`]) or a fence's (`fences.rs`).
pub(crate) fn back(n: u64) -> Version {
    match Version::from_number(n) {
        Ok(v) => v,
        Err(why) => panic!("kernel: a version kept as its number {n} reads back: {why:?}"),
    }
}

/// One stream of one slot, in both layers. Two cache lines: its name and
/// its log-end layer, which the judge reads, in the first; its applied
/// layer, which the apply writes, in the second.
#[derive(Debug)]
#[repr(C, align(64))]
pub(crate) struct Stream {
    pub(crate) slot: u16,
    pub(crate) stream: u64,
    pub(crate) end: Layer,
    pub(crate) applied: Layer,
}

/// One layer of a stream: whether it has noted the stream, its mark, and
/// its kept answers by rising number: up to [`HOME`] in the layer itself,
/// then, only once those are full, the rest in its spill.
#[derive(Debug)]
pub(crate) struct Layer {
    pub(crate) mark: u64,
    home: [Kept; ix8(HOME)],
    /// How many of `home` hold an answer.
    n: u8,
    pub(crate) noted: bool,
    /// Whether its spill holds any answer: only when `home` is full.
    more: bool,
}

impl Default for Layer {
    fn default() -> Layer {
        Layer { mark: 0, home: [Kept::NONE; ix8(HOME)], n: 0, noted: false, more: false }
    }
}

/// A stream's spills, one a layer: the kept answers past [`HOME`], each
/// above every answer at home. Apart from the stream's record, so a
/// stream whose layers hold no more than [`HOME`] never reads them.
#[derive(Debug, Default)]
pub(crate) struct Spill {
    end: VecDeque<Kept>,
    applied: VecDeque<Kept>,
}

/// Which layer of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// At the log end: the judge's and a gain's fold.
    End,
    /// As applied.
    Applied,
}

/// A layer's spill, to change, found only when it is read: a layer that
/// holds no answer past its home never reads its stream's spills.
pub(crate) struct SpillOf<'a> {
    spills: &'a mut [Spill],
    id: u32,
    side: Side,
}

impl SpillOf<'_> {
    fn get(&mut self) -> &mut VecDeque<Kept> {
        self.spills[ix(self.id)].of(self.side)
    }
}

/// A layer's spill, to read, found only when it is read.
pub(crate) struct SpillAt<'a> {
    spills: &'a [Spill],
    id: u32,
    side: Side,
}

impl<'a> SpillAt<'a> {
    fn get(&self) -> &'a VecDeque<Kept> {
        let s = &self.spills[ix(self.id)];
        match self.side {
            Side::End => &s.end,
            Side::Applied => &s.applied,
        }
    }
}

impl Layer {
    /// Its answers at home, by rising number.
    fn home(&self) -> &[Kept] {
        &self.home[..ix8(self.n)]
    }

    /// Drops the lowest answer, filling its home from the spill.
    fn pop_front(&mut self, spill: &mut SpillOf<'_>) {
        let n = ix8(self.n);
        self.home.copy_within(1..n, 0);
        self.n -= 1;
        if self.more {
            let far = spill.get();
            if let Some(k) = far.pop_front() {
                self.home[n - 1] = k;
                self.n += 1;
            }
            self.more = !far.is_empty();
        }
    }

    /// Notes a record of number `k.number` with the writer's `floor`: the
    /// mark rises to it unless `raise` is off, the answers below the floor
    /// go, and its answer is kept.
    pub(crate) fn note(&mut self, mut spill: SpillOf<'_>, floor: u64, k: Kept, raise: bool) {
        self.noted = true;
        if raise {
            self.mark = self.mark.max(k.number);
        }
        // An answer is kept until the writer's floor passes it. Off, every
        // answer kept before goes.
        let keep = rule!("stream-numbers.9", floor, off = u64::MAX);
        while self.n > 0 && self.home[0].number < keep {
            self.pop_front(&mut spill);
        }
        let n = ix8(self.n);
        match self.home().iter().position(|h| h.number >= k.number) {
            // Its number again: its answer is replaced.
            Some(i) if self.home[i].number == k.number => self.home[i] = k,
            // Below an answer at home: it goes in there, and a full home's
            // last answer goes to the front of the spill.
            Some(i) => {
                if n == ix8(HOME) {
                    spill.get().push_front(self.home[n - 1]);
                    self.more = true;
                    self.home.copy_within(i..n - 1, i + 1);
                } else {
                    self.home.copy_within(i..n, i + 1);
                    self.n += 1;
                }
                self.home[i] = k;
            }
            // Above every answer, with room at home, so the spill is empty.
            None if n < ix8(HOME) => {
                self.home[n] = k;
                self.n += 1;
            }
            // Above every answer at home, which is full: into the spill.
            None => {
                let far = spill.get();
                match far.binary_search_by_key(&k.number, |f| f.number) {
                    Ok(j) => far[j] = k,
                    Err(j) => far.insert(j, k),
                }
                self.more = true;
            }
        }
    }

    /// The answer kept for `number`, if any.
    pub(crate) fn kept(&self, spill: SpillAt<'_>, number: u64) -> Option<Kept> {
        if let Some(h) = self.home().iter().find(|h| h.number >= number) {
            return (h.number == number).then_some(*h);
        }
        if !self.more {
            return None;
        }
        let far = spill.get();
        far.binary_search_by_key(&number, |f| f.number).ok().map(|j| far[j])
    }

    /// The commit reached the record of `number`: its kept answer, if it
    /// still names the record by `from`, names it by `index` from now on.
    pub(crate) fn settle(&mut self, mut spill: SpillOf<'_>, number: u64, from: u64, index: u64) {
        let k = match self.home().iter().position(|h| h.number >= number) {
            Some(i) => &mut self.home[i],
            None if self.more => {
                let far = spill.get();
                match far.binary_search_by_key(&number, |f| f.number) {
                    Ok(j) => &mut far[j],
                    Err(_) => return,
                }
            }
            None => return,
        };
        if k.number == number && k.at == from {
            k.at = index;
        }
    }

    /// Each kept answer, by rising number.
    pub(crate) fn each<'a>(&'a self, spill: SpillAt<'a>) -> impl Iterator<Item = &'a Kept> + 'a {
        let far = if self.more { Some(spill.get()) } else { None };
        self.home().iter().chain(far.into_iter().flatten())
    }
}

impl Spill {
    fn of(&mut self, side: Side) -> &mut VecDeque<Kept> {
        match side {
            Side::End => &mut self.end,
            Side::Applied => &mut self.applied,
        }
    }
}

impl Stream {
    fn layer(&mut self, side: Side) -> &mut Layer {
        match side {
            Side::End => &mut self.end,
            Side::Applied => &mut self.applied,
        }
    }

    /// Sets the log-end layer back to the applied one: its noting, its
    /// mark and its kept answers (a loss, a drop and a gain's start).
    fn reset_end(&mut self, spill: &mut Spill) {
        let Stream { applied, end, .. } = self;
        end.noted = applied.noted;
        end.mark = applied.mark;
        end.home = applied.home;
        end.n = applied.n;
        if end.more {
            spill.end.clear();
        }
        end.more = applied.more;
        if applied.more {
            spill.end.extend(spill.applied.iter().copied());
        }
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
    /// Each stream's spills, by its number.
    spills: Vec<Spill>,
    /// The key its probes start by: the group's ([`GroupOpts::key`]).
    ///
    /// [`GroupOpts::key`]: crate::GroupOpts::key
    key: Key,
    /// How many finds it made, when the tally is built (CP3).
    #[cfg(feature = "tally")]
    pub(crate) finds: u64,
    /// How many slots of the index those finds read, when the tally is
    /// built (CP3, as the key index counts its own).
    #[cfg(feature = "tally")]
    pub(crate) slots_read: u64,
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
        let kept = self.spills.iter().map(|s| cap(&s.applied) + cap(&s.end)).sum::<u64>();
        cap(&self.slots) + cap(&self.list) + cap(&self.spills) + kept
    }

    /// An empty table whose probes start by `key`.
    pub(crate) fn new(key: Key) -> Streams {
        Streams {
            slots: vec![0; ix(START)],
            size: START,
            list: Vec::new(),
            spills: Vec::new(),
            key,
            #[cfg(feature = "tally")]
            finds: 0,
            #[cfg(feature = "tally")]
            slots_read: 0,
            #[cfg(feature = "tally")]
            handed: core::cell::Cell::new(0),
        }
    }

    /// How many streams it handed out, to read or to write, counted inside
    /// each way out of the table, whoever asked (PK7): one for each
    /// [`Streams::note`], [`Streams::kept`], [`Streams::settle`],
    /// [`Streams::reset_end`], [`Streams::each`] and [`Streams::mark`], and
    /// every stream for each [`Streams::all`], [`Streams::reset_ends`] and
    /// [`Streams::marks_of`].
    /// Those are the only ways to a stream's layers but the tally's own
    /// measure of room and a `{:?}` of the table, which no step makes, so a
    /// walk of every stream's layers shows here, wherever it is made. A
    /// find's probe reads streams' names, not their layers, and counts as
    /// finds (CP3). The list is held by a scan, not by its names alone:
    /// `tests/rules.rs` reads this file and wants each function that names
    /// the table's streams or spills to count as it lists, and to be called
    /// by the unit test of each way's count, or to be named there with why
    /// it hands out no layer.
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
        let mut at = start(&self.key, slot, stream, mask);
        loop {
            #[cfg(feature = "tally")]
            {
                self.slots_read += 1;
            }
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
        self.spills.push(Spill::default());
        self.slots[ix(at)] = id + 1;
        if u64::from(id + 1) * 2 > u64::from(self.size) {
            self.grow();
        }
        id
    }

    /// The number of `(slot, stream)` if the table has it, with no stream
    /// made: the probe of [`Streams::find`], read only. A cut's `keep`
    /// finds by it the streams an entry notes before the apply does
    /// (HEAL 2.10, "As built in the kernel").
    pub(crate) fn id_of(&self, slot: u16, stream: u64) -> Option<u32> {
        let mask = self.size - 1;
        let mut at = start(&self.key, slot, stream, mask);
        loop {
            match self.slots[ix(at)] {
                0 => return None,
                e => {
                    let s = &self.list[ix(e - 1)];
                    if s.slot == slot && s.stream == stream {
                        return Some(e - 1);
                    }
                }
            }
            at = (at + 1) & mask;
        }
    }

    /// How many streams the table holds: a cut copies those its open
    /// finds, a piece at a time (HEAL 2.10).
    pub(crate) fn count(&self) -> u32 {
        len32(&self.list).unwrap_or(u32::MAX)
    }

    /// The stream numbered `id`, its name and both layers, to read: a cut
    /// copies its applied layer from it (HEAL 2.10).
    pub(crate) fn layers(&self, id: u32) -> &Stream {
        self.hand(1);
        &self.list[ix(id)]
    }

    /// The stream numbered `id`.
    #[cfg(test)]
    pub(crate) fn get(&self, id: u32) -> &Stream {
        self.hand(1);
        &self.list[ix(id)]
    }

    /// The writer's stream id of the stream numbered `id`: a session's end
    /// applied from its tail row names the session by it (DESIGN 6, stage
    /// L).
    pub(crate) fn stream_of(&self, id: u32) -> u64 {
        self.hand(1);
        self.list[ix(id)].stream
    }

    /// Notes a record in a layer of the stream numbered `id`
    /// ([`Layer::note`]).
    pub(crate) fn note(&mut self, id: u32, side: Side, floor: u64, k: Kept, raise: bool) {
        self.hand(1);
        let spill = SpillOf { spills: self.spills.as_mut_slice(), id, side };
        self.list[ix(id)].layer(side).note(spill, floor, k, raise);
    }

    /// The answer a layer of the stream numbered `id` keeps for `number`.
    pub(crate) fn kept(&self, id: u32, side: Side, number: u64) -> Option<Kept> {
        self.hand(1);
        let (s, spill) = (&self.list[ix(id)], SpillAt { spills: &self.spills, id, side });
        match side {
            Side::End => s.end.kept(spill, number),
            Side::Applied => s.applied.kept(spill, number),
        }
    }

    /// The commit reached a record of the stream numbered `id`
    /// ([`Layer::settle`]).
    pub(crate) fn settle(&mut self, id: u32, side: Side, number: u64, from: u64, index: u64) {
        self.hand(1);
        let spill = SpillOf { spills: self.spills.as_mut_slice(), id, side };
        self.list[ix(id)].layer(side).settle(spill, number, from, index);
    }

    /// Sets the stream numbered `id`'s log-end layer back to its applied
    /// one: its noting, its mark and its kept answers (a loss, a drop and
    /// a gain's start).
    pub(crate) fn reset_end(&mut self, id: u32) {
        self.hand(1);
        self.list[ix(id)].reset_end(&mut self.spills[ix(id)]);
    }

    /// Each answer a layer of the stream numbered `id` keeps, by rising
    /// number. Counted as one stream handed out, as [`Streams::kept`] is,
    /// though the views reach it from [`Streams::all`], which counts every
    /// stream: it takes any stream's number, so a walk through it shows
    /// whoever makes it (PK7).
    pub(crate) fn each(&self, id: u32, side: Side) -> impl Iterator<Item = &Kept> + '_ {
        self.hand(1);
        let (s, spill) = (&self.list[ix(id)], SpillAt { spills: &self.spills, id, side });
        let l = match side {
            Side::End => &s.end,
            Side::Applied => &s.applied,
        };
        l.each(spill)
    }

    /// The mark the judge reads: the stream's at the log end. Off, the
    /// applied one.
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

    /// Each deriver reader's stream whose name part, bits 12 to 62, is
    /// `h`, given to `f` as its slot, its stream and its mark, in the order
    /// the streams were made (call 6; the deriver's design, 2.9). The mark
    /// is the applied layer's, so a mark whose record is still in the tail
    /// is never read, and a stream is given only when its mark is above 0:
    /// a real record's never is, and a leader's table also holds streams
    /// its judge made for asks that put no record, which a follower of the
    /// same log does not, so the view reads the applied log alone. A walk
    /// of every stream, counted so (PK7).
    pub(crate) fn marks_of(&self, h: u64, f: &mut dyn FnMut(u16, u64, u64)) {
        self.hand(self.every());
        for s in self.list.iter().filter(|s| s.stream & MARK_STREAM != 0 && (s.stream & !MARK_STREAM) >> 12 == h) {
            // Committed marks only. Off, the log end's, tail included.
            let mark = rule!("srchi-marks.14", s.applied.mark, off = s.end.mark);
            if mark != 0 {
                f(s.slot, s.stream, mark);
            }
        }
    }

    /// Sets every stream's log-end layer back to its applied one: a gain's
    /// start, since a follower's apply notes only the applied layer.
    pub(crate) fn reset_ends(&mut self) {
        self.hand(self.every());
        for (s, spill) in self.list.iter_mut().zip(&mut self.spills) {
            s.reset_end(spill);
        }
    }

    /// Doubles the index and puts each stream in again.
    fn grow(&mut self) {
        let size = self.size.checked_mul(2).expect("kernel: a stream index below 2^32 slots");
        let mask = size - 1;
        let mut slots = vec![0; ix(size)];
        for (id, s) in (1u32..).zip(&self.list) {
            let mut at = start(&self.key, s.slot, s.stream, mask);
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
/// is taken as committed.
pub(crate) fn committed(k: &Kept, commit: u64) -> bool {
    rule!("stream-numbers.8", k.at & BATCH == 0 && k.at <= commit, off = true)
}

/// Where `(slot, stream)` starts its probe in an index of `mask + 1`
/// slots, a power of two: the low bits of SipHash-1-3 of the stream and
/// the slot under `key` (DESIGN 2.2, "The stream table's start, keyed").
/// Until V5-61 it was two fixed multiplies of the pair, which can be run
/// backwards, so a client that picks its session ids could start them all
/// in one place.
fn start(key: &Key, slot: u16, stream: u64, mask: u32) -> u32 {
    let [a, b, c, d, ..] = stream_hash(key, stream, slot).to_le_bytes();
    u32::from_le_bytes([a, b, c, d]) & mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeSet;

    fn kept(number: u64) -> Kept {
        let version = Some(Version::new(0, number).unwrap());
        Kept::new(number, 0, false, version, None, BATCH)
    }

    /// The spill of a layer alone, to change and to read.
    fn far(spills: &mut [Spill]) -> SpillOf<'_> {
        SpillOf { spills, id: 0, side: Side::End }
    }

    fn near(spills: &[Spill]) -> SpillAt<'_> {
        SpillAt { spills, id: 0, side: Side::End }
    }

    fn numbers(l: &Layer, spills: &[Spill]) -> Vec<u64> {
        l.each(near(spills)).map(|k| k.number).collect()
    }

    #[test]
    fn a_stream_keeps_its_number_as_the_index_grows() {
        let mut s = Streams::new(Key::FIXED);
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
            let mut at = start(&s.key, st.slot, st.stream, mask);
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
            let mut s = Streams::new(Key::FIXED);
            for &(slot, stream) in *shape {
                s.find(slot, stream);
            }
            let (sum, most) = walks(&s);
            assert!(sum < 4096, "shape {k}: {sum} entries stepped past for 4,096 streams, the most {most}");
        }
    }

    /// The start before V5-61: two fixed multiplies, the top bits taken.
    fn unkeyed(slot: u16, stream: u64, mask: u32) -> u32 {
        let h = (stream.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(slot)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let top = h.checked_shr(64 - mask.count_ones()).unwrap_or(0);
        u32::try_from(top).unwrap_or(0) & mask
    }

    /// The inverse of an odd number, mod 2^64 (Newton's steps).
    fn inverse(c: u64) -> u64 {
        let mut x = c;
        for _ in 0..6 {
            x = x.wrapping_mul(2u64.wrapping_sub(c.wrapping_mul(x)));
        }
        x
    }

    /// DESIGN 2.2, "The stream table's start, keyed": 4,096 ids in slot
    /// 0 made by running the old start's two multiplies backwards from the
    /// numbers 1 to 4,096, so that under it they all start in one place at
    /// every size of the table, and a find walked about 2,048 entries. Under
    /// the keyed start they no longer share a start: summed, they step past
    /// fewer entries than streams, as the table's other shapes do.
    #[test]
    fn ids_that_crowd_the_old_start_spread_under_the_keyed_one() {
        let back = inverse(0xbf58_476d_1ce4_e5b9).wrapping_mul(inverse(0x9e37_79b9_7f4a_7c15));
        let ids: Vec<u64> = (1..=4096u64).map(|h| h.wrapping_mul(back)).collect();
        for mask in [15, 1023, 8191] {
            assert!(ids.iter().all(|&id| unkeyed(0, id, mask) == 0), "the old start crowds them at {mask}");
        }
        for key in [Key::FIXED, Key::new([0x3c; 16])] {
            let mut s = Streams::new(key);
            for &id in &ids {
                s.find(0, id);
            }
            let starts: BTreeSet<u32> = ids.iter().map(|&id| start(&key, 0, id, s.size - 1)).collect();
            let (sum, most) = walks(&s);
            assert!(sum < 4096, "{sum} entries stepped past for 4,096 crowding ids, the most {most}");
            assert!(starts.len() > 3000, "{} starts for 4,096 ids in {} slots", starts.len(), s.size);
        }
    }

    /// A start crowds only under the key it was picked for: 64 ids picked
    /// to share a start under one key, the most a client that held the key
    /// could do, walk about 2,016 entries in a table keyed by it, and few in
    /// one keyed by another.
    #[test]
    fn ids_picked_under_one_key_spread_under_another() {
        let (held, other) = (Key::new([0x5e; 16]), Key::new([0xa1; 16]));
        let picked: Vec<u64> = (1u64..).filter(|&id| start(&held, 3, id, 1023) == 0).take(64).collect();
        let mut crowded = Streams::new(held);
        let mut spread = Streams::new(other);
        for &id in &picked {
            crowded.find(3, id);
            spread.find(3, id);
        }
        assert_eq!(walks(&crowded), (64 * 63 / 2, 63), "under the key they were picked by, one start");
        let (sum, most) = walks(&spread);
        assert!(sum < 128, "under another key {sum} entries stepped past, the most {most}");
    }

    #[test]
    fn a_layer_raises_its_mark_keeps_answers_in_order_and_prunes_below_the_floor() {
        let (mut l, mut sp) = (Layer::default(), vec![Spill::default()]);
        l.note(far(&mut sp), 0, kept(3), true);
        l.note(far(&mut sp), 0, kept(1), true);
        l.note(far(&mut sp), 0, kept(2), false);
        assert_eq!((l.noted, l.mark), (true, 3));
        assert_eq!(numbers(&l, &sp), [1, 2, 3]);
        // A number noted again replaces its answer.
        let again = Kept { code: 50, ..kept(2) };
        l.note(far(&mut sp), 0, again, true);
        assert_eq!(l.kept(near(&sp), 2), Some(again));
        // The floor drops what is below it, never the mark.
        l.note(far(&mut sp), 3, kept(5), true);
        assert_eq!(numbers(&l, &sp), [3, 5]);
        assert_eq!((l.mark, l.kept(near(&sp), 1)), (5, None));
    }

    /// Every way into a layer, against a plain sorted list: answers noted
    /// in and out of order, replaced, pruned by floors, settled and read,
    /// across the home's edge and the spill's.
    #[test]
    fn a_layer_holds_its_answers_at_home_and_in_its_spill_as_one_list() {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut draw = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _ in 0..200 {
            let (mut l, mut sp) = (Layer::default(), vec![Spill::default()]);
            let mut want: Vec<Kept> = Vec::new();
            let mut floor = 0;
            for step in 0..60u64 {
                let number = floor + draw(12);
                let k = Kept::new(number, u8::try_from(step % 7).unwrap(), false, None, None, BATCH | step);
                if draw(5) == 0 {
                    floor += draw(4);
                }
                l.note(far(&mut sp), floor, k, true);
                want.retain(|w| w.number >= floor);
                match want.binary_search_by_key(&number, |w| w.number) {
                    Ok(i) => want[i] = k,
                    Err(i) => want.insert(i, k),
                }
                if draw(3) == 0 {
                    let n = floor + draw(12);
                    l.settle(far(&mut sp), n, BATCH | (step.saturating_sub(1)), 7);
                    if let Ok(i) = want.binary_search_by_key(&n, |w| w.number) {
                        if want[i].at == BATCH | (step.saturating_sub(1)) {
                            want[i].at = 7;
                        }
                    }
                }
                assert_eq!(l.each(near(&sp)).copied().collect::<Vec<_>>(), want);
                for n in 0..floor + 14 {
                    let w = want.binary_search_by_key(&n, |w| w.number).ok().map(|i| want[i]);
                    assert_eq!(l.kept(near(&sp), n), w);
                }
                assert_eq!(ix8(l.n), want.len().min(ix8(HOME)), "the home fills first");
                assert_eq!(l.more, want.len() > ix8(HOME), "the spill holds only what the home cannot");
                assert_eq!(l.more, !sp[0].end.is_empty(), "the layer knows whether its spill holds any");
            }
        }
    }

    /// PK7's count, way by way: each way to a stream's layers hands out
    /// one stream, and each walk of the table every stream, counted inside
    /// it, whoever asks. A way that counted nothing would let a walk of
    /// every stream's kept answers pass PK7 unseen, as `each`, reached by
    /// a stream's number, once did.
    #[cfg(feature = "tally")]
    #[test]
    fn each_way_to_a_layer_counts_the_streams_it_hands_out() {
        let mut s = Streams::new(Key::FIXED);
        for slot in 0..5u16 {
            s.find(slot, 7);
        }
        // A way's name, a call of it on stream 2, and the streams it hands out.
        type Way = (&'static str, fn(&mut Streams), u64);
        let ways: [Way; 13] = [
            ("note", |s| s.note(2, Side::End, 0, kept(1), true), 1),
            ("kept", |s| assert!(s.kept(2, Side::End, 1).is_some()), 1),
            ("settle", |s| s.settle(2, Side::End, 1, BATCH, 4), 1),
            ("reset_end", |s| s.reset_end(2), 1),
            ("each, at the log end", |s| assert_eq!(s.each(2, Side::End).count(), 0), 1),
            ("each, as applied", |s| assert_eq!(s.each(2, Side::Applied).count(), 0), 1),
            ("mark", |s| assert_eq!(s.mark(2), 0), 1),
            ("get, in tests", |s| assert_eq!(s.get(2).slot, 2), 1),
            ("layers", |s| assert_eq!(s.layers(2).slot, 2), 1),
            ("stream_of", |s| assert_eq!(s.stream_of(2), 7), 1),
            ("all", |s| assert_eq!(s.all().len(), 5), 5),
            ("reset_ends", Streams::reset_ends, 5),
            ("marks_of", |s| s.marks_of(0, &mut |_, _, _| ()), 5),
        ];
        for (way, walk, want) in ways {
            let was = s.handed();
            walk(&mut s);
            assert_eq!(s.handed() - was, want, "{way}");
        }
    }

    /// A deriver's marks: only the bit-63 streams of the name part asked
    /// for, each with its applied mark, and none whose mark is 0, so a
    /// mark the log end holds alone is never given (`srchi-marks.14`), nor
    /// a stream found with no record noted.
    #[test]
    fn marks_of_gives_one_name_part_s_streams_with_their_applied_marks() {
        let (h, other) = (0x3_9cf6_1f15_2e4a_u64, 0x1_0000_0000_0001_u64);
        let mut s = Streams::new(Key::FIXED);
        let ours = |slot: u64| MARK_STREAM | (h << 12) | slot;
        let a = s.find(1, ours(7));
        let b = s.find(3, ours(9));
        let c = s.find(1, MARK_STREAM | (other << 12) | 7);
        let plain = s.find(1, h << 12);
        let _found = s.find(2, ours(11));
        for id in [a, b, c, plain] {
            s.note(id, Side::End, 0, kept(2 * 256 + 255), true);
        }
        for id in [a, c, plain] {
            s.note(id, Side::Applied, 0, kept(256 + 255), true);
        }
        let mut got = Vec::new();
        s.marks_of(h, &mut |slot, stream, mark| got.push((slot, stream, mark)));
        assert_eq!(got, [(1, ours(7), 256 + 255)], "the log end's marks are not given, nor a mark of 0");
        got.clear();
        s.marks_of(h + 1, &mut |slot, stream, mark| got.push((slot, stream, mark)));
        assert!(got.is_empty(), "no stream of that name part");
    }

    /// CP10's count: notes on both layers of 64 streams, each floor
    /// passing the answer before, as the bench's writers' floors do, keep
    /// every answer at home, so the table's room does not move. A note that
    /// reached a block of its own would show as room.
    #[cfg(feature = "tally")]
    #[test]
    fn steady_notes_keep_their_answers_in_the_stream_record() {
        let mut s = Streams::new(Key::FIXED);
        let ids: Vec<u32> = (0..64u16).map(|slot| s.find(slot, 7)).collect();
        let room = s.room();
        for n in 1..=1_000u64 {
            for &id in &ids {
                s.note(id, Side::End, n, kept(n), true);
                s.settle(id, Side::End, n, BATCH, n);
                s.note(id, Side::Applied, n, Kept { at: n, ..kept(n) }, true);
            }
        }
        assert_eq!(s.room(), room, "a steady note made room");
        for &id in &ids {
            for side in [Side::End, Side::Applied] {
                let held: Vec<u64> = s.each(id, side).map(|k| k.number).collect();
                assert_eq!(held, [1_000], "one answer kept, at home");
            }
            assert_eq!(s.kept(id, Side::End, 1_000).map(|k| k.at), Some(1_000), "settled");
        }
    }

    /// CP10's layout: a kept answer is 32 bytes, and a stream two cache
    /// lines with all the judge reads, its slot, its stream number and its
    /// log-end layer with the answer kept at home, in the first.
    #[test]
    fn a_kept_answer_is_32_bytes_and_a_stream_two_lines() {
        assert_eq!(size_of::<Kept>(), 32);
        assert_eq!((size_of::<Stream>(), align_of::<Stream>()), (128, 64));
        assert!(core::mem::offset_of!(Stream, end) + size_of::<Layer>() <= 64, "the log-end layer ends in line 1");
        assert!(core::mem::offset_of!(Stream, slot) < 64 && core::mem::offset_of!(Stream, stream) < 64);
        assert_eq!(core::mem::offset_of!(Stream, applied), 64);
        let k = Kept::new(4, 50, false, None, Some(Version::new(3, 9).unwrap()), 1);
        assert_eq!((k.version(), k.current()), (None, Some(Version::new(3, 9).unwrap())));
        let k = Kept::new(4, 0, false, Some(Version::new(3, 9).unwrap()), None, 1);
        assert_eq!((k.version(), k.current()), (Some(Version::new(3, 9).unwrap()), None));
    }
}
