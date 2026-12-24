//! The apply of a run (spec/SURFACE.md 5.14). A merge writes a run: two or more
//! records in a row in one entry, each a field set one text step deep, on
//! one row that is there. The apply folds the run's sets into the row in
//! one pass (`wire::edit::set_each`, `fold_run`), which reads the row once
//! and writes it once, then gives each record in turn what its own fold
//! gives beside the row: its slot's sequence, its number in its stream, its
//! version, its bytes flag, its log-end facts and its part of the row's
//! notice, from what its set did. Runs are looked for only in a batch that
//! may hold one: from tail rows, one a merge was judged into
//! (`Tail::may_run`); from bytes, one with two records in a row on one key,
//! seen by a pass over the keys' hashes once the first pass has hashed
//! them. Every other batch walks a loop with no look for a run (its `RUNS`
//! is false). In a loop that looks, a record pays one test, its path's step
//! count, on a row on a place, and from bytes the next record's key hash
//! too; the rest is away from the loop, in cold code. From bytes, a run's
//! later records are read once, as the pass takes their sets, and are not
//! looked up in the key index; from tail rows each later row's path is read
//! once.
//!
//! Each later record of a run is noted beside its row as the apply's
//! loop notes it (`apply.rs`), and [`Rows::ran`] mirrors for it what
//! [`Rows::change`] does beside the fold of a field set alone.

use alloc::vec::Vec;

use rule::rule;
use wire::batch::Records;
use wire::change::{Change, Steps, Type, STEP_TEXT};
use wire::edit::Step;
use wire::num::ix;
#[cfg(feature = "tally")]
use wire::num::{len32, len64};
use wire::record::{Body, Numbers, Record};
use wire::{Reader, Version};

use super::{kept, kept_of, note, span, version, Rows, To};
use crate::chunks::Chunks;
use crate::effect::Notice;
use crate::fold::{fold_run, run_set, Folded};
use crate::input::Entry;
use crate::seq::Seq;
#[cfg(feature = "tally")]
use crate::streams::Kept;
use crate::streams::Streams;
use crate::tail::{Kind, Row};
#[cfg(feature = "tally")]
use crate::tally::size;

/// A field path's first two bytes when it is one text step: a count of 1,
/// then a text step's tag. The leader looks at no more of the next tail
/// row's path to know it may be a run's.
const TEXT_STEP: [u8; 2] = [1, STEP_TEXT];

/// Where a run of field sets is folded (spec/SURFACE.md 5.14): the chunks,
/// the entry, the place of the run's row and its slot, and what each
/// record of the run notes beside its row, as the apply's loop notes it.
pub(super) struct Here<'h, 'e> {
    pub(super) c: &'h mut Chunks,
    pub(super) e: Entry<'e>,
    pub(super) row: u32,
    pub(super) slot: u16,
    pub(super) seq: &'h mut Seq,
    pub(super) streams: &'h mut Streams,
}

/// What the fold of a run's record from bytes, after its first, needs
/// once the run's pass has written the row: its sequence, whether its
/// value holds bytes, and, when the tally is built, its value's length.
#[derive(Clone, Copy, Debug)]
pub(super) struct RunRec {
    seq: u64,
    #[cfg(feature = "tally")]
    len: u32,
    bytes: bool,
}

impl Rows<'_> {
    /// Whether a run may be folded in one pass on the place of row number
    /// `row` (spec/SURFACE.md 5.14): it is there as applied, with no end
    /// and no tie (`expiry.rs`, `ties.rs`). This is the
    /// one test of a run's start on its place, beside its records' shape
    /// (`one_set`, `run_rec`, [`TEXT_STEP`]), and both walks ask it: a
    /// step [`Rows::change`] takes for a field set on such a place that
    /// [`Rows::ran`] does not mirror makes it false here, in one place. A
    /// walk looks for runs whether or not something listens: a take's
    /// notices are one a row, so no notice carries a row inside the run
    /// (spec/SURFACE.md 5.15). Off,
    /// each of `fold-all.1` and `row-version.1` folds the run a record at a
    /// time, where that id's own site in the fold breaks the rule as before
    /// the run's pass.
    fn can_run(&self, c: &Chunks, row: u32) -> bool {
        let p = c.place(row);
        // A row with an end or a tie folds a record at a time: `change` moves its log-end end
        // and tie on each field record (`expiry.applied`, `ties.applied`), which `ran` does not.
        rule!("fold-all.1", rule!("row-version.1", true, off = false), off = false)
            && p.here_applied()
            && !p.side_tables()
    }

    /// The run of field sets from tail rows that starts at row `first`,
    /// whose path and value are `path` and `value`, on the place `at`
    /// names (spec/SURFACE.md 5.14): `first`, then each row `rows_left`
    /// gives next while it is a field set one text step deep on the same
    /// row as the judge took it. A run starts only when the next row is of
    /// it, looked at by its spot, its kind and its path's first two bytes. Each later row's path is read once,
    /// strictly, as the pass takes its set. The window saves the place
    /// before the pass, as before the fold of `first` alone; then each row
    /// in turn is noted and folded as the apply's loop does, but that its
    /// row is written already. Leaves `rows_left` past the run.
    /// Gives the notices made, or `None` when no run starts here, and the
    /// caller folds `first` alone. When the row is not an object, each
    /// record of the run is folded alone here.
    #[cold]
    #[inline(never)]
    pub(super) fn run_rows<'t>(
        &mut self,
        at: Here<'_, '_>,
        first: &Row,
        path: Steps<'_>,
        value: Option<&[u8]>,
        rows_left: &mut (impl Iterator<Item = &'t Row> + Clone),
    ) -> Option<u32> {
        let Here { c, e, row, seq, streams, .. } = at;
        let next = rows_left.clone().next().is_some_and(|n| {
            n.spot == first.spot
                && matches!(n.kind, Kind::Update(_))
                && span(e, n.path).get(..2) == Some(&TEXT_STEP[..])
        });
        if !next || !self.can_run(c, row) {
            return None;
        }
        let set = one_set(path, value?)?;
        // The later rows of the run, taken from a copy of the walk.
        let more = rows_left.clone().map_while(|n| match n.kind {
            Kind::Update(_) if n.spot == first.spot => one_set(path_of(e, n), span(e, n.value)),
            _ => None,
        });
        let p = c.place_mut(row);
        let fresh = self.window.save(p, self.big);
        let taken = fold_run(p, self.big, self.fold, core::iter::once(set).chain(more));
        let (mut made, mut at) = (0u32, if fresh { RunNotice::Fresh } else { RunNotice::Find });
        let (Ok(count) | Err(count)) = taken;
        for i in 0..count {
            let r = if i == 0 {
                first
            } else {
                // A later row of the run, noted as the apply's loop notes a
                // tail row: a change's kept answer is its own version.
                let Some(r) = rows_left.next() else { break };
                let v = version(e.index, r.seq);
                seq.apply(r.slot, r.seq);
                touch!(self, seqs, 8);
                touch!(self, streams, 8 + size::<Kept>());
                note(streams, r.sid, r.floor, kept_of(r.kind, r.number, v, Version::ZERO, e.index));
                r
            };
            let v = version(e.index, r.seq);
            let bytes = r.kind == Kind::Update(true);
            made += u32::from(match taken {
                Ok(_) => {
                    touch!(self, places, 16 + u64::from(r.value.len));
                    self.ran(c, row, i, bytes, v, &mut at)
                }
                // The row is not an object: each record alone. A run's
                // records are field sets, which carry no end.
                Err(_) => {
                    let path = if i == 0 { path } else { path_of(e, r) };
                    self.change(c, To::Row(row), &[], Type::Update, path, Some(span(e, r.value)), bytes, v, None)
                }
            });
        }
        Some(made)
    }

    /// The run of field sets from bytes that starts at the record the
    /// apply is at, `change` on key `key`, of version `v`, on the place
    /// `at` names (spec/SURFACE.md 5.14): that record, then each record
    /// `recs` gives next while it is a field set one text step deep on the
    /// same key. Each later record is read once, as the pass takes its
    /// set, and is noted there as the apply's loop notes a record, its
    /// sequence and what its fold needs kept in `runs`; it needs no look
    /// at the key index, since its key is the first's. The window saves
    /// the place before the pass, as before the fold of the first record
    /// alone; then each record in turn is folded as the apply's loop
    /// does, but that its row is written already. Leaves `recs` past the
    /// run. Gives the notices made and the run's records, or `None` when
    /// no run starts here, and the caller folds the record alone. When the
    /// row is not an object, each record of the run is folded alone here,
    /// read once more.
    #[cold]
    #[inline(never)]
    pub(super) fn run_bytes<'b>(
        &mut self,
        at: Here<'_, '_>,
        key: &[u8],
        change: Change<'b>,
        v: Version,
        recs: &mut Records<'b>,
        runs: &mut Vec<RunRec>,
    ) -> Option<(u32, u32)> {
        let Here { c, e, row, slot, seq, streams } = at;
        if !self.can_run(c, row) {
            return None;
        }
        let set = one_set(change.path(), change.value()?)?;
        let mut peek = *recs;
        peek.next().and_then(|n| run_rec(&n, key))?;
        runs.clear();
        let mut after = *recs;
        let more = core::iter::from_fn(|| {
            let mut probe = after;
            let n = probe.next()?;
            let (set, numbers, change) = run_rec(&n, key)?;
            after = probe;
            // Noted as the apply's loop notes a record: a change's kept
            // answer is its own version.
            let v = version(e.index, n.seq);
            seq.apply(slot, n.seq);
            let sid = streams.find(slot, numbers.stream);
            note(streams, sid, numbers.floor, kept(&n.body, numbers.number, v, Version::ZERO, e.index));
            runs.push(RunRec {
                seq: n.seq,
                #[cfg(feature = "tally")]
                len: change.value().and_then(len32).unwrap_or(u32::MAX),
                bytes: change.holds(wire::value::BYTES),
            });
            Some(set)
        });
        let p = c.place_mut(row);
        let fresh = self.window.save(p, self.big);
        let taken = fold_run(p, self.big, self.fold, core::iter::once(set).chain(more));
        let (mut made, mut at) = (0u32, if fresh { RunNotice::Fresh } else { RunNotice::Find });
        let (Ok(count) | Err(count)) = taken;
        let mut again = *recs;
        for i in 0..count {
            let (v, r) = match i.checked_sub(1) {
                None => (
                    v,
                    RunRec {
                        seq: 0,
                        #[cfg(feature = "tally")]
                        len: 0,
                        bytes: change.holds(wire::value::BYTES),
                    },
                ),
                Some(j) => {
                    let r = runs[ix(j)];
                    touch!(self, seqs, 8);
                    touch!(self, streams, 8 + size::<Kept>());
                    (version(e.index, r.seq), r)
                }
            };
            made += u32::from(match taken {
                Ok(_) => {
                    #[cfg(feature = "tally")]
                    let len = if i == 0 { change.value().map_or(0, len64) } else { u64::from(r.len) };
                    touch!(self, places, 16 + len);
                    self.ran(c, row, i, r.bytes, v, &mut at)
                }
                // The row is not an object: each record alone, read again.
                Err(_) => {
                    let change = match i {
                        0 => Some(change),
                        _ => again.next().and_then(|n| run_rec(&n, key)).map(|(.., change)| change),
                    };
                    let Some(change) = change else { break };
                    self.change(c, To::Row(row), key, Type::Update, change.path(), change.value(), r.bytes, v, None)
                }
            });
        }
        *recs = after;
        Some((made, count))
    }

    /// Applies set `i` of the run the fold folded last, on the place of row
    /// number `row`, a field set whose value holds bytes if `bytes`, at
    /// version `v`, as [`Rows::change`] applies it alone: the run's pass
    /// wrote the row, so only what that record does beside the row is done
    /// here, from what its set did. Gives whether it moved the version,
    /// folded into the run's notice, which `at` finds. Its caller counts
    /// the place's touch, with the value's length.
    ///
    /// This and `change` are one law: each step here mirrors one of
    /// `change`'s for a field set on a row there, and a step added to
    /// `change` for such a record is mirrored here or stops a run in
    /// [`Rows::can_run`].
    fn ran(&mut self, c: &mut Chunks, row: u32, i: u32, bytes: bool, v: Version, at: &mut RunNotice) -> bool {
        let p = c.place_mut(row);
        let folded = run_set(p, self.fold, i, v);
        p.set_bytes_applied(bytes || p.bytes_applied());
        if p.end() <= v {
            p.set_end(p.applied(), p.here_applied());
        }
        #[cfg(feature = "tally")]
        if !p.is_inline() {
            self.touched.big += 1;
        }
        let Folded::Moved { same } = folded else { return false };
        let flags = Type::Update.code() | if same { Notice::SAME } else { 0 };
        let p = c.place_mut(row);
        *at = RunNotice::At(match *at {
            RunNotice::At(k) => self.window.notice_at(p, k, row, flags),
            RunNotice::Fresh => self.window.notice(p, row, flags, i == 0),
            RunNotice::Find => self.window.notice(p, row, flags, false),
        });
        true
    }
}

/// Where a run's notice is (spec/SURFACE.md 5.15): its first set's goes
/// where the pass's save noted, when the pass saved the row (`Fresh`), or
/// is found (`Find`); once a set made it, at its place (`At`), where each
/// later set folds.
#[derive(Clone, Copy)]
enum RunNotice {
    Fresh,
    Find,
    At(u32),
}

/// A field set one text step deep: its name and its value.
type Set<'a> = (&'a [u8], &'a [u8]);

/// The name and value of a field set at `path`, of value `value`, if the
/// path is one text step: a set a run folds (spec/SURFACE.md 5.14).
fn one_set<'a>(mut path: Steps<'a>, value: &'a [u8]) -> Option<Set<'a>> {
    if path.left() != 1 {
        return None;
    }
    match path.next()? {
        Step::Text(name) => Some((name.as_bytes(), value)),
        Step::Number(_) => None,
    }
}

/// The name and value of record `rec`, with its numbers and its change, if
/// it is a field set one text step deep on the row of key `key`: a later
/// record of a run.
fn run_rec<'a>(rec: &Record<'a>, key: &[u8]) -> Option<(Set<'a>, Numbers, Change<'a>)> {
    // A record with a lock ends the run, to raise its fence alone.
    let (Body::Change { numbers, change, .. }, true) = (rec.body, rec.more.is_empty()) else { return None };
    if change.ty() != Type::Update || change.rows().bytes() != key {
        return None;
    }
    Some((one_set(change.path(), change.value()?)?, numbers, change))
}

/// A tail row's field path, read strictly over its span in entry `e`.
///
/// # Panics
/// When it does not read: the entry is not the batch this copy sealed
/// (`row-store.2`).
fn path_of<'e>(e: Entry<'e>, r: &Row) -> Steps<'e> {
    match Reader::new(span(e, r.path)).steps() {
        Ok(p) => p,
        Err(why) => panic!("row-store.2: entry {}'s field path at {:?} does not read: {why:?}", e.index, r.path),
    }
}
