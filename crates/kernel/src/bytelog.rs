//! The bytes log (DESIGN 2.5, since the owner's answer V5-48): the
//! changes the judge took on keys whose row, or a record of them, may hold
//! bytes, kept until the apply meets them, so the judge refuses a field
//! write below bytes exactly as the log end does.
//!
//! The judge holds no log-end value, and a sealed batch's bytes leave the
//! group with the caller, so a change it may need to read again is copied
//! here when it is taken: its field path's bytes and its value's, in the
//! order judged, with the place in that order of its tail row (the tail's
//! count of rows pushed) and where its key sat. The judge logs a change
//! when the key's applied value may hold bytes (`ba`), when its records
//! judged past the applied version are logged already (`bp` while the log
//! end is past it), or when the change's value holds bytes. A key with no
//! bytes is never logged, so the steady path copies nothing here.
//!
//! **What a check reads** ([`Log::below`]): the key's records, found by a
//! walk of the log; a value folded from the last whole-row record among
//! them, else from the applied value (or `{}`), with each later field
//! change by `wire`'s edits; and `leaf_at` on that value at the write's
//! path. The log keeps the value it folded for each key it checked, and
//! the last record it walked, so a later check of the key walks and folds
//! only what was logged since: each record is folded once, one copy of
//! the row, as the apply's own fold (DESIGN 2.5, "the bound", since B11b's
//! fixes). The kept values go whenever a record leaves the log, so each
//! key is folded in full at most once between two applies. Records of the key judged before its first logged one
//! held no bytes on a value with none, and where bytes sit then depends
//! only on the logged records, so the applied value is a sound start
//! (DESIGN 2.5).
//!
//! **When a record goes** ([`Log::follow`]): when the tail lets its row go,
//! by the tail's two counts: a record whose row was popped goes from the
//! front, one whose row was dropped from the back. A loss empties the log,
//! so a gain finds it empty.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use wire::edit::{leaf_at, remove_at, set_at, Edit, FieldPath};
use wire::num::{ix64, len32, len64};
use wire::value::OBJECT;
use wire::{Reader, Refused};

use crate::tail::Spot;

/// An object with no field: the start of a fold on a key with no applied
/// row.
const EMPTY: [u8; 2] = [OBJECT, 0];

/// One logged change.
#[derive(Clone, Copy, Debug)]
struct Item {
    /// Its tail row's place in the order judged.
    at: u64,
    /// Where its key sat when it was taken.
    spot: Spot,
    /// A whole-row set or remove, with no field path.
    whole: bool,
    /// A remove, with no value.
    remove: bool,
    /// Where its field path's bytes start in `bytes`, past `base`, and
    /// how many; then its value's, none for a remove.
    path: (u64, u32),
    value: (u64, u32),
}

/// A key's value as the log folded it at its last check.
#[derive(Debug)]
struct Kept {
    /// Where the key sat: its place, or its overlay id.
    key: Spot,
    /// The place in the order judged of the last record in the log at
    /// the check, if any: the fold holds every record of the key to it.
    through: Option<u64>,
    /// Whether the key is there in the folded value.
    there: bool,
    value: Vec<u8>,
}

/// The bytes log of one group.
#[derive(Debug, Default)]
pub(crate) struct Log {
    items: VecDeque<Item>,
    /// The records' bytes, the front `base` bytes of which have gone.
    bytes: Vec<u8>,
    /// How many bytes were let go from the front of `bytes`, all told:
    /// an item's offsets count from the log's first byte ever.
    base: u64,
    /// Each checked key's folded value, until a record leaves the log.
    kept: Vec<Kept>,
    /// The buffers of kept values let go, for the next ones.
    spare: Vec<Vec<u8>>,
    /// The fold's second buffer, kept from check to check.
    next: Vec<u8>,
    /// The tail's count of rows let go at the last follow.
    popped: u64,
    /// Records the checks walked, and field changes they folded (the
    /// bound's counted test).
    #[cfg(feature = "tally")]
    pub(crate) walked: u64,
    #[cfg(feature = "tally")]
    pub(crate) folded: u64,
}

impl Log {
    /// Its buffers' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let kept: u64 = self.kept.iter().map(|k| cap(&k.value)).sum();
        let spare: u64 = self.spare.iter().map(cap).sum();
        cap(&self.items) + cap(&self.bytes) + cap(&self.next) + cap(&self.kept) + cap(&self.spare) + kept + spare
    }

    /// Logs a change just taken, whose tail row is the `at`th pushed, its
    /// key at `spot`: a whole-row one when `whole`, its field path's bytes
    /// `path` as a change holds them, and its value, none for a remove.
    /// Gives the bytes it wrote.
    pub(crate) fn log(&mut self, at: u64, spot: Spot, whole: bool, path: &[u8], value: Option<&[u8]>) -> u64 {
        let end = self.base + len64(&self.bytes);
        self.bytes.extend_from_slice(path);
        let p = (end, len_of(path));
        let v = match value {
            Some(v) => {
                self.bytes.extend_from_slice(v);
                (end + u64::from(p.1), len_of(v))
            }
            None => (end + u64::from(p.1), 0),
        };
        self.items.push_back(Item { at, spot, whole, remove: value.is_none(), path: p, value: v });
        u64::from(p.1) + u64::from(v.1)
    }

    /// Lets go each record whose tail row has gone: below `popped`, the
    /// tail's count of rows let go in the order judged, and at or past
    /// `pushed`, its count of rows pushed.
    pub(crate) fn follow(&mut self, popped: u64, pushed: u64) {
        // Rows went: the applied value a kept fold started from may have
        // moved, and an overlay id may name another key next.
        if popped != self.popped || self.items.back().is_some_and(|i| i.at >= pushed) {
            self.let_go_kept();
        }
        self.popped = popped;
        if self.items.is_empty() {
            return;
        }
        while self.items.front().is_some_and(|i| i.at < popped) {
            self.items.pop_front();
        }
        while self.items.back().is_some_and(|i| i.at >= pushed) {
            self.items.pop_back();
        }
        match (self.items.front(), self.items.back()) {
            (Some(first), Some(last)) => {
                let end = last.value.0 + u64::from(last.value.1);
                self.bytes.truncate(ix64(end - self.base));
                // The bytes let go from the front pass half the buffer:
                // the live part moves down to the front.
                let dead = first.path.0 - self.base;
                if dead > 0 && dead * 2 >= len64(&self.bytes) {
                    self.bytes.copy_within(ix64(dead).., 0);
                    self.bytes.truncate(self.bytes.len() - ix64(dead));
                    self.base += dead;
                }
            }
            _ => self.clear(),
        }
    }

    /// Whether it holds no record.
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Lets every record go: a loss, or a drop before its fold.
    pub(crate) fn clear(&mut self) {
        self.base += len64(&self.bytes);
        self.items.clear();
        self.bytes.clear();
        self.let_go_kept();
    }

    /// Lets every kept value go, keeping its buffer.
    fn let_go_kept(&mut self) {
        for k in self.kept.drain(..) {
            self.spare.push(k.value);
        }
    }

    /// Whether a field write at `path` steps below bytes by a name that
    /// is not an index or `length` at the log end of the key at `key`,
    /// whose records `mine` picks: its logged records folded, in order, on
    /// `applied`, its applied value (`None` for no row), or on their last
    /// whole-row record; or, once the key was checked, on the value kept
    /// from that check, with the records logged since.
    pub(crate) fn below<'s>(
        &mut self,
        key: Spot,
        mine: impl Fn(Spot) -> bool,
        applied: Option<&[u8]>,
        path: impl FieldPath<'s>,
    ) -> bool {
        let Log { items, bytes, base, kept, spare, next, .. } = self;
        let span = |(at, len): (u64, u32)| &bytes[ix64(at - *base)..ix64(at - *base + u64::from(len))];
        let (k, from) = match kept.iter().position(|e| e.key == key) {
            // Kept: only the records past the last one walked.
            Some(k) => (k, items.partition_point(|i| Some(i.at) <= kept[k].through)),
            None => {
                let start = items.iter().rposition(|i| mine(i.spot) && i.whole);
                let mut value = spare.pop().unwrap_or_default();
                value.clear();
                let mut there = true;
                match start {
                    Some(s) if items[s].remove => there = false,
                    Some(s) => value.extend_from_slice(span(items[s].value)),
                    None => value.extend_from_slice(applied.unwrap_or(&EMPTY)),
                }
                kept.push(Kept { key, through: None, there, value });
                (kept.len() - 1, start.map_or(0, |s| s + 1))
            }
        };
        let e = &mut kept[k];
        for i in items.range(from..) {
            #[cfg(feature = "tally")]
            {
                self.walked += 1;
            }
            if !mine(i.spot) {
                continue;
            }
            if i.whole {
                e.there = !i.remove;
                e.value.clear();
                if e.there {
                    e.value.extend_from_slice(span(i.value));
                }
                continue;
            }
            // A field change on a row not there changes nothing.
            if !e.there {
                continue;
            }
            let steps = match Reader::new(span(i.path)).steps() {
                Ok(s) => s,
                Err(why) => panic!("kernel: a field path the bytes log holds does not read: {why:?}"),
            };
            next.clear();
            let done =
                if i.remove { remove_at(&e.value, steps, next) } else { set_at(&e.value, steps, span(i.value), next) };
            #[cfg(feature = "tally")]
            {
                self.folded += 1;
            }
            // A change the fold refuses changes nothing, as at the apply.
            if let Ok(Edit::Changed) = done {
                core::mem::swap(&mut e.value, next);
            }
        }
        e.through = items.back().map(|i| i.at);
        e.there && matches!(leaf_at(&e.value, path), Err(Refused::Inherited))
    }
}

/// A length in the log, which holds parts of records below 4 GiB.
fn len_of(b: &[u8]) -> u32 {
    len32(b).expect("kernel: a record's part is below 4 GiB")
}
