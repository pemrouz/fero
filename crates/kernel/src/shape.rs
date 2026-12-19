//! The judge's read of the log end for `shape-rule.2` and `shape-rule.3`
//! (DESIGN 2.5, "How the judge reads the log end for `shape-rule.2`",
//! decided at SR2b, 7.3 item 18, option B, and its correction).
//!
//! `shape-rule.2` reads the kind of each parent on a write's path at the
//! log end (V5-59), and `shape-rule.3` whether a step is a name below
//! bytes there; one fold serves both. The kernel keeps no log-end value:
//! it keeps the applied row, the open batch, and the tail rows of the
//! records judged past the applied state, each naming its key and where
//! its field path and value sit in its batch's bytes (2.6). A sealed batch leaves the group with the
//! caller, so the judge reads it back through the door ([`Held`]), where
//! the caller holds it: Raft's storage inside Node, the sim adapter's and
//! the bench's own lists. Nothing of a change is copied at the take.
//!
//! **When it reads.** Only for a field write or remove on a row there at
//! the log end. A key at its applied version has no change past it, so
//! the judge reads its applied value in place and never comes here; only
//! a key past it does ([`Ends::fold`]).
//!
//! **How a key's records are found.** An index of the tail rows chains
//! each key's rows with a change, newest first: each row read once, the
//! chain's head found in an open table of this module's own, keyed by the
//! key's row number, or its overlay id while it has no place (an id the
//! apply moved to a place reads as that place). The index is made again
//! at the first read after any row left the tail, from the front or the
//! back ([`Tail::cuts`]), since a place may then hold a key an overlay id
//! named, and an overlay id may name another key.
//!
//! **How they are folded.** From the key's last whole-row record, else
//! from the applied value, each later field change by `wire`'s edits in
//! order, a refusal changing nothing, as the apply's fold does (DESIGN
//! 3.6). The value folded is kept with the last record folded, so a later
//! read of the key folds only the records judged since; kept values go
//! when the index is made again. So between two applies each tail row is
//! indexed once and each record of a key read is folded once, the bound
//! the bytes log kept before it went. The buffers and the table keep their
//! room, so there is no heap call once they have grown: the table makes a
//! spare fold buffer for each two of its slots as it grows, and every
//! buffer is given one shared room, the longest value folded rounded up
//! to a power of two, at most [`ROOM_MOST`] (CP1).

use alloc::vec::Vec;

use wire::edit::{remove_at, set_at, Edit};
use wire::num::{ix, ix64, len64};
use wire::value::OBJECT;
use wire::Reader;

use crate::input::Held;
use crate::overlay::Overlay;
use crate::tail::{Kind, Row, Spot, Tail};

/// No row: the end of a chain.
const NONE: u64 = u64::MAX;

/// No kept fold.
const NO_FOLD: u32 = u32::MAX;

/// An object with no field: the start of a fold on a key with no applied
/// row.
const EMPTY: [u8; 2] = [OBJECT, 0];

/// The most room the fold buffers are given together (`Ends::room`): a
/// value longer than this grows its own buffer, as a long row's does, so
/// one long row does not give its room to every buffer.
const ROOM_MOST: u64 = 4096;

/// The overlay's half of the keys' codes: a place's row number is its own
/// code, an overlay id's is the id with this bit.
const OVERLAY: u64 = 1 << 32;

/// One key's entry in the open table.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The key's code plus 1; 0 for an empty slot.
    key: u64,
    /// The place in the order judged of its newest tail row with a change.
    last: u64,
    /// Its kept fold, or [`NO_FOLD`].
    fold: u32,
}

const FREE: Slot = Slot { key: 0, last: NONE, fold: NO_FOLD };

/// A key's value as folded at its last read.
#[derive(Debug)]
struct Fold {
    /// The place in the order judged of the last record folded.
    through: u64,
    /// Whether the row is there in the value folded.
    there: bool,
    value: Vec<u8>,
}

/// The judge's index of the tail and its kept folds.
#[derive(Debug, Default)]
pub(crate) struct Ends {
    /// The tail's rows let go and its cuts when the index was made.
    popped: u64,
    cuts: u64,
    /// The place in the order judged past the last row indexed.
    upto: u64,
    /// For each row indexed, from `popped` on, the place of the row before
    /// it with a change of the same key, or [`NONE`].
    prev: Vec<u64>,
    /// The open table: a power of two of slots, at most half of them used.
    table: Vec<Slot>,
    used: u64,
    folds: Vec<Fold>,
    /// The buffers of folds let go, for the next ones.
    spare: Vec<Vec<u8>>,
    /// The fold's second buffer.
    next: Vec<u8>,
    /// The room every fold buffer is given together (CP1): the longest
    /// value a fold has held, rounded up to a power of two, at most
    /// [`ROOM_MOST`]. When it grows, every buffer is given it at once, so
    /// the buffers that go round hold one room and do not grow one by one
    /// as they meet longer values; a value past [`ROOM_MOST`] grows its own
    /// buffer, as a long row's does.
    room: u64,
    /// A read's rows, newest first.
    chain: Vec<u64>,
    /// Rows indexed, and field changes folded (the bound's counted test).
    #[cfg(feature = "tally")]
    pub(crate) indexed: u64,
    #[cfg(feature = "tally")]
    pub(crate) folded: u64,
}

impl Ends {
    /// Its buffers' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let folds: u64 = self.folds.iter().map(|f| cap(&f.value)).sum();
        let spare: u64 = self.spare.iter().map(cap).sum();
        cap(&self.prev)
            + len64(&self.table) * 24
            + cap(&self.folds)
            + cap(&self.spare)
            + cap(&self.next)
            + cap(&self.chain)
            + folds
            + spare
    }

    /// The value at the log end of the key at `key`, a place or an
    /// overlay id, whose log end is past its applied version: its records
    /// in the tail folded on `applied`, its applied value (`None` for no
    /// row). `None` when the row is not there in the value folded. A row's
    /// bytes are read from `open`, the open batch's, or from the batch
    /// `held` gives.
    ///
    /// # Panics
    /// When a record of the key sits in a batch `held` does not give: the
    /// caller's fault (DESIGN 2.5).
    pub(crate) fn fold<'a>(
        &'a mut self,
        key: Spot,
        applied: Option<&'a [u8]>,
        tail: &Tail,
        overlay: &Overlay,
        open: &[u8],
        held: &dyn Held,
    ) -> Option<&'a [u8]> {
        let Some(code) = code(key, overlay) else { return applied };
        self.index(tail, overlay);
        let Some(at) = self.find(code) else {
            // No change past the applied value: it is the log end.
            return applied;
        };
        let s = self.table[ix64(at)];
        // The rows to fold, newest first: those since the kept fold, else
        // back to the key's last whole-row record.
        self.chain.clear();
        let through = (s.fold != NO_FOLD).then(|| self.folds[ix(s.fold)].through);
        let mut g = s.last;
        while g != NONE && through.is_none_or(|t| g > t) {
            self.chain.push(g);
            if through.is_none() && row(tail, g).path.len <= 1 {
                break;
            }
            g = self.prev[ix64(g - self.popped)];
        }
        let f = if s.fold == NO_FOLD {
            // The table holds every key with a change, and there are as
            // many buffers as it holds keys before it grows, so one is
            // spare.
            let mut value = self.spare.pop().unwrap_or_default();
            value.clear();
            value.extend_from_slice(applied.unwrap_or(&EMPTY));
            self.folds.push(Fold { through: NONE, there: applied.is_some(), value });
            let f = u32::try_from(self.folds.len() - 1).expect("kernel: fewer folds than tail rows");
            self.table[ix64(at)].fold = f;
            f
        } else {
            s.fold
        };
        #[cfg(feature = "tally")]
        let mut folded = 0;
        let Ends { chain, folds, next, .. } = &mut *self;
        let fold = &mut folds[ix(f)];
        for &g in chain.iter().rev() {
            let r = row(tail, g);
            let bytes = batch_of(tail, open, held, g);
            let span = |b: crate::tail::Bytes| &bytes[ix(b.at)..ix(b.at) + ix(b.len)];
            if r.path.len <= 1 {
                fold.there = r.kind != Kind::Remove;
                fold.value.clear();
                if fold.there {
                    fold.value.extend_from_slice(span(r.value));
                }
                continue;
            }
            // A field change on a row not there changes nothing.
            if !fold.there {
                continue;
            }
            let steps = match Reader::new(span(r.path)).steps() {
                Ok(s) => s,
                Err(why) => panic!("shape-rule.2: a field path in a batch the tail names does not read: {why:?}"),
            };
            next.clear();
            let done = if r.kind == Kind::Remove {
                remove_at(&fold.value, steps, next)
            } else {
                set_at(&fold.value, steps, span(r.value), next)
            };
            #[cfg(feature = "tally")]
            {
                folded += 1;
            }
            // A change the fold refuses changes nothing, as at the apply.
            if let Ok(Edit::Changed) = done {
                core::mem::swap(&mut fold.value, next);
            }
        }
        fold.through = s.last;
        let most = cap64(&fold.value).max(cap64(next));
        #[cfg(feature = "tally")]
        {
            self.folded += folded;
        }
        if most > self.room && self.room < ROOM_MOST {
            self.room = most.next_power_of_two().min(ROOM_MOST);
            let room = ix64(self.room);
            for v in self.folds.iter_mut().map(|f| &mut f.value).chain(self.spare.iter_mut()).chain([&mut self.next]) {
                v.reserve_exact(room.saturating_sub(v.len()));
            }
        }
        let fold = &self.folds[ix(f)];
        fold.there.then_some(&fold.value[..])
    }

    /// Indexes the tail's rows past those indexed, made again from the
    /// tail's first row when any row has left it since.
    fn index(&mut self, tail: &Tail, overlay: &Overlay) {
        if tail.popped() != self.popped || tail.cuts() != self.cuts || self.upto > tail.pushed() {
            self.popped = tail.popped();
            self.cuts = tail.cuts();
            self.upto = self.popped;
            self.prev.clear();
            self.table.fill(FREE);
            self.used = 0;
            for f in self.folds.drain(..) {
                self.spare.push(f.value);
            }
        }
        while self.upto < tail.pushed() {
            let g = self.upto;
            self.upto += 1;
            #[cfg(feature = "tally")]
            {
                self.indexed += 1;
            }
            let r = row(tail, g);
            let key = match r.kind {
                Kind::Update(_) | Kind::Remove => code(r.spot, overlay),
                _ => None,
            };
            let Some(key) = key else {
                self.prev.push(NONE);
                continue;
            };
            if (self.used + 1) * 2 > len64(&self.table) {
                self.grow();
            }
            let at = self.slot(key);
            let s = &mut self.table[ix64(at)];
            if s.key == 0 {
                *s = Slot { key: key + 1, last: NONE, fold: NO_FOLD };
                self.used += 1;
            }
            self.prev.push(s.last);
            s.last = g;
        }
    }

    /// The slot of `key` in the table, if it is there.
    fn find(&self, key: u64) -> Option<u64> {
        if self.table.is_empty() {
            return None;
        }
        let at = self.slot(key);
        (self.table[ix64(at)].key == key + 1).then_some(at)
    }

    /// The slot holding `key`, or the empty one where it would go. The
    /// table has an empty slot, since it is at most half used.
    fn slot(&self, key: u64) -> u64 {
        let mask = len64(&self.table) - 1;
        // A key's code is a row number or an overlay id, which the kernel
        // gives out and no caller picks: Fibonacci hashing spreads them.
        let mut at = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) & mask;
        loop {
            let k = self.table[ix64(at)].key;
            if k == 0 || k == key + 1 {
                return at;
            }
            at = (at + 1) & mask;
        }
    }

    /// Doubles the table, its keys put again, and makes fold buffers up
    /// to as many as it holds keys before it grows again, each given the
    /// room every fold buffer has: so the buffers grow as the table does,
    /// only when more keys have a change past their applied version than
    /// ever before, never one at a time as more keys are read (CP1).
    fn grow(&mut self) {
        let old = core::mem::take(&mut self.table);
        let len = (old.len() * 2).max(64);
        self.table = Vec::with_capacity(len);
        self.table.resize(len, FREE);
        for s in old.into_iter().filter(|s| s.key != 0) {
            let at = self.slot(s.key - 1);
            self.table[ix64(at)] = s;
        }
        while self.folds.len() + self.spare.len() < len / 2 {
            let mut v = Vec::new();
            v.reserve_exact(ix64(self.room));
            self.spare.push(v);
        }
    }
}

/// A buffer's room in bytes.
fn cap64(v: &Vec<u8>) -> u64 {
    u64::try_from(v.capacity()).unwrap_or(u64::MAX)
}

/// The key's code: a place's row number, or an overlay id with
/// [`OVERLAY`]; an id whose key left for a place reads as that place.
fn code(spot: Spot, overlay: &Overlay) -> Option<u64> {
    match spot {
        Spot::Row(r) => Some(u64::from(r)),
        Spot::Overlay(o) => Some(overlay.moved(o).map_or(OVERLAY | u64::from(o), u64::from)),
        Spot::None => None,
    }
}

/// The tail row at `g`, which the index holds.
fn row(tail: &Tail, g: u64) -> &Row {
    match tail.row_at(g) {
        Some(r) => r,
        None => panic!("shape-rule.2: the index names tail row {g}, which the tail no longer holds"),
    }
}

/// The bytes of the batch the tail row at `g` sits in: the open batch's,
/// or the one `held` gives.
fn batch_of<'b>(tail: &Tail, open: &'b [u8], held: &'b dyn Held, g: u64) -> &'b [u8] {
    match tail.batch_of(g) {
        None => open,
        Some(index) => match held.batch(index) {
            Some(b) => b,
            None => panic!(
                "shape-rule.2: the judge reads the batch at index {index} (0: sealed, not yet in the log), sealed \
                 and not yet applied, and the caller holds none through the door (DESIGN 2.5)"
            ),
        },
    }
}
