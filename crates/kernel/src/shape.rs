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
//! **When it reads.** Only when judging a write or remove needs the value
//! of a row there at the log end: a field's shape rules, what an op works
//! on, an `equals` guard's compare, or a whole row's value (the judge's
//! `read_end`, SURFACE 5.6 and 5.11). A key at its applied version has no change past it, so
//! the judge reads its applied value in place and never comes here; only
//! a key past it does ([`Ends::fold`]).
//!
//! **How a key's records are found.** An index of the tail rows chains
//! each key's rows with a change, newest first: each row read once, the
//! chain's head found in an open table of this module's own, keyed by the
//! key's row number, or its overlay id while it has no place (an id the
//! apply moved to a place reads as that place). Beside each row it keeps
//! the link to the key's row before it, the key's code and the batch the
//! row sits in, found by a cursor that passes each batch once.
//!
//! **Rows that leave.** Rows applied leave the index one at a time, at
//! the first read after the apply (DESIGN 2.5, "The walk's work under
//! apply lag", since SR2b's review): a key whose newest row left goes from
//! the table, with its kept fold; a key the apply moved from the overlay
//! to a place is keyed by the place from then on, its rows' codes with it,
//! at the first of its rows that leaves while others stay; a read stops
//! at the first row that left, since the applied value holds it. The index
//! is made again only after rows left from the back or all at once
//! ([`Tail::cuts`]: a loss, a gain, a drop, a cut).
//!
//! **How they are folded.** From the key's last whole-row record, else
//! from the applied value, each later field change by `wire`'s edits in
//! order, a refusal changing nothing, as the apply's fold does (DESIGN
//! 3.6). The value folded is kept with the last record folded, so a later
//! read of the key folds only the records judged since; an apply leaves
//! it, since it moves the applied value and never the log end. So between
//! two cuts each tail row is indexed once, let go once, moved at most
//! once and folded at most once, and each batch is passed once, whatever
//! the lag: the bound the bytes log kept before it went. The buffers and
//! the table keep their room, so there is no heap call once they have
//! grown: the table makes a spare fold buffer for each two of its slots as
//! it grows, and every buffer is given one shared room, the longest value
//! folded rounded up to a power of two, at most [`ROOM_MOST`] (CP1).

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use wire::change::STEP_TEXT;
use wire::edit::{remove_at, set_at, set_each, EachRoom, Edit};
use wire::num::{ix, ix64, len64};
use wire::value::OBJECT;
use wire::Reader;

use crate::input::Held;
use crate::overlay::Overlay;
use crate::tail::{Bytes, Kind, Row, Spot, Tail};

/// No row: the end of a chain; and no key, for a row with no change.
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

/// What the index keeps beside each tail row it holds.
#[derive(Clone, Copy, Debug)]
struct Link {
    /// The place of the row before it with a change of the same key, or
    /// [`NONE`].
    prev: u64,
    /// Its key's code, or [`NONE`] for a row with no change.
    code: u64,
    /// The local number of the batch it sits in: a sealed batch's, or the
    /// open batch's.
    batch: u64,
}

/// A key's value as folded at its last read.
#[derive(Debug)]
struct Fold {
    /// The key's code: its slot's, which a fold let go finds to move
    /// another fold into its place.
    key: u64,
    /// The place in the order judged of the last record folded.
    through: u64,
    /// Whether the row is there in the value folded.
    there: bool,
    value: Vec<u8>,
}

/// The judge's index of the tail and its kept folds.
#[derive(Debug, Default)]
pub(crate) struct Ends {
    /// The tail's rows let go, and its cuts, as the index last read them.
    popped: u64,
    cuts: u64,
    /// The place in the order judged past the last row indexed.
    upto: u64,
    /// For each row indexed, from `popped` on, its link, its key's code and
    /// its batch.
    links: VecDeque<Link>,
    /// The cursor that finds a row's batch: a batch's local number and the
    /// place of its first row.
    at: (u64, u64),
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
    /// The room a run of field sets is folded in, in one pass (CP1): it
    /// grows to the longest run and keeps its room.
    each: EachRoom,
    /// The bound's counted test (DESIGN 2.5, "The walk's work under apply
    /// lag"): rows indexed and batches the cursor passed; rows let go and
    /// rows whose key moved from the overlay to a place; field changes
    /// folded.
    #[cfg(feature = "tally")]
    pub(crate) indexed: u64,
    #[cfg(feature = "tally")]
    pub(crate) dropped: u64,
    #[cfg(feature = "tally")]
    pub(crate) folded: u64,
    /// Runs of field sets folded in one pass (spec/SURFACE.md 5.12).
    #[cfg(feature = "tally")]
    pub(crate) runs: u64,
}

/// Counts one step in the walk's tally, when it is built.
macro_rules! step {
    ($e:expr, $field:ident) => {
        #[cfg(feature = "tally")]
        {
            $e.$field += 1;
        }
    };
}

impl Ends {
    /// Its buffers' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        let folds: u64 = self.folds.iter().map(|f| cap(&f.value)).sum();
        let spare: u64 = self.spare.iter().map(cap).sum();
        cap(&self.links)
            + len64(&self.table) * 24
            + cap(&self.folds)
            + cap(&self.spare)
            + cap(&self.next)
            + cap(&self.chain)
            + self.each.room()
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
        // back to the key's last whole-row record, or to its first row
        // still in the tail, past the applied value.
        self.chain.clear();
        let through = (s.fold != NO_FOLD).then(|| self.folds[ix(s.fold)].through);
        let mut g = s.last;
        while g != NONE && g >= self.popped && through.is_none_or(|t| g > t) {
            self.chain.push(g);
            if through.is_none() && row(tail, g).path.len <= 1 {
                break;
            }
            g = self.links[ix64(g - self.popped)].prev;
        }
        let f = if s.fold == NO_FOLD {
            // The table holds every key with a change, and there are as
            // many buffers as it holds keys before it grows, so one is
            // spare.
            let mut value = self.spare.pop().unwrap_or_default();
            value.clear();
            value.extend_from_slice(applied.unwrap_or(&EMPTY));
            self.folds.push(Fold { key: code, through: NONE, there: applied.is_some(), value });
            let f = u32::try_from(self.folds.len() - 1).expect("kernel: fewer folds than tail rows");
            self.table[ix64(at)].fold = f;
            f
        } else {
            s.fold
        };
        #[cfg(feature = "tally")]
        let (mut folded, mut runs) = (0, 0);
        let Ends { chain, folds, next, links, popped, each, .. } = &mut *self;
        let popped = *popped;
        let fold = &mut folds[ix(f)];
        // The name and value of the `k`th row of the chain, if it is a field
        // set one text step deep.
        let one = |k: u64| {
            let g = chain[ix64(k)];
            one_step(row(tail, g), batch_of(tail, open, held, links[ix64(g - popped)].batch))
        };
        // The rows left of a run `set_each` did not write, folded one by one.
        let mut alone = 0u64;
        let mut i = len64(chain);
        while i > 0 {
            i -= 1;
            let g = chain[ix64(i)];
            let in_run = alone > 0;
            alone = alone.saturating_sub(1);
            let r = row(tail, g);
            let bytes = batch_of(tail, open, held, links[ix64(g - popped)].batch);
            let span = |b: Bytes| &bytes[ix(b.at)..ix(b.at) + ix(b.len)];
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
            // A run of two or more field sets one step deep, on an object,
            // folded in one pass, one copy of the row (spec/SURFACE.md
            // 5.12): a merge's sets, which one fold a set would copy the
            // row for once a key. The row `set_at` of each in turn gives.
            if !in_run && i > 0 && fold.value.first() == Some(&OBJECT) && one(i).is_some() && one(i - 1).is_some() {
                // The run: this row and each after it that is such a set.
                let run = (0..=i).rev().map_while(&one);
                next.clear();
                let (m, done) = set_each(&fold.value, run, each, next);
                let m = u64::from(m);
                match done {
                    Some(done) => {
                        if done == Edit::Changed {
                            core::mem::swap(&mut fold.value, next);
                        }
                        #[cfg(feature = "tally")]
                        {
                            folded += m;
                            runs += 1;
                        }
                        // The loop's next step takes the row past the run.
                        i -= m - 1;
                        continue;
                    }
                    // Not an object read strictly: each by `set_at`.
                    None => alone = m.saturating_sub(1),
                }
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
            self.runs += runs;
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

    /// Brings the index up to the tail: made again from the tail's first
    /// row after rows left from the back or all at once; else the rows
    /// applied since let go, then the rows pushed since indexed.
    fn index(&mut self, tail: &Tail, overlay: &Overlay) {
        if tail.cuts() != self.cuts || tail.popped() < self.popped || self.upto > tail.pushed() {
            self.popped = tail.popped();
            self.cuts = tail.cuts();
            self.upto = self.popped;
            self.links.clear();
            self.table.fill(FREE);
            self.used = 0;
            for f in self.folds.drain(..) {
                self.spare.push(f.value);
            }
            self.at = (tail.first_number(), self.popped);
        }
        self.let_go(tail, overlay);
        while self.upto < tail.pushed() {
            let g = self.upto;
            self.upto += 1;
            step!(self, indexed);
            // The batch it sits in: past the cursor's while the row is past
            // that batch's rows. The open batch has no row yet, so the
            // cursor stops there.
            let (mut n, mut first) = self.at;
            while let Some(b) = tail.sealed(n) {
                let end = first + u64::from(b.rows);
                if g < end {
                    break;
                }
                (n, first) = (n + 1, end);
                step!(self, indexed);
            }
            self.at = (n, first);
            let r = row(tail, g);
            let key = match r.kind {
                Kind::Update(_) | Kind::Ending(_) | Kind::Remove => code(r.spot, overlay),
                _ => None,
            };
            let Some(key) = key else {
                self.links.push_back(Link { prev: NONE, code: NONE, batch: n });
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
            self.links.push_back(Link { prev: s.last, code: key, batch: n });
            s.last = g;
        }
    }

    /// Lets go each row the apply let go since the last read, oldest
    /// first. A key whose newest row left goes from the table with its
    /// kept fold. A key in the overlay that the apply moved to a place is
    /// keyed by the place, once, at the first of its rows that leaves while
    /// others stay: its first whole-row set, which made it in the overlay,
    /// is the first of its rows the index holds, so no row indexed before
    /// names the place.
    fn let_go(&mut self, tail: &Tail, overlay: &Overlay) {
        let to = tail.popped();
        while self.popped < to {
            let Some(link) = self.links.pop_front() else {
                // Never indexed, nor any row after it.
                self.popped = to;
                break;
            };
            self.popped += 1;
            step!(self, dropped);
            let Some(at) = (link.code != NONE).then(|| self.find(link.code)).flatten() else { continue };
            let s = self.table[ix64(at)];
            if s.last < to {
                self.unslot(at);
                if s.fold != NO_FOLD {
                    self.free(s.fold);
                }
            } else if link.code & OVERLAY != 0 {
                let id = u32::try_from(link.code & !OVERLAY).expect("kernel: an overlay id is below 2^31");
                // Its newest row is still in the tail and names the id, so
                // the overlay still holds it.
                if let Some(place) = overlay.moved(id) {
                    self.rekey(at, u64::from(place));
                }
            }
        }
        self.upto = self.upto.max(self.popped);
        if self.at.0 < tail.first_number() {
            self.at = (tail.first_number(), self.popped);
        }
    }

    /// Keys the slot at `at` by `place`, the row number of the place its
    /// overlay key left for, with its kept fold and the codes of its rows.
    fn rekey(&mut self, at: u64, place: u64) {
        let s = self.unslot(at);
        let to = self.slot(place);
        assert!(
            self.table[ix64(to)].key == 0,
            "shape-rule.2: the index holds row {place} before the overlay key that moved there"
        );
        self.table[ix64(to)] = Slot { key: place + 1, ..s };
        self.used += 1;
        if s.fold != NO_FOLD {
            self.folds[ix(s.fold)].key = place;
        }
        let mut g = s.last;
        while g != NONE && g >= self.popped {
            let l = &mut self.links[ix64(g - self.popped)];
            l.code = place;
            g = l.prev;
            step!(self, dropped);
        }
    }

    /// Lets go kept fold `f`: its buffer goes back to the spare ones, and
    /// the last fold takes its number.
    fn free(&mut self, f: u32) {
        let gone = self.folds.swap_remove(ix(f));
        self.spare.push(gone.value);
        if let Some(moved) = self.folds.get(ix(f)) {
            let at = self.find(moved.key).expect("kernel: a kept fold's key is in the table");
            self.table[ix64(at)].fold = f;
        }
    }

    /// Takes the slot at `at` out of the table and gives it: each slot of
    /// its run past it that may move back does (a backward-shift delete),
    /// so a find never meets a hole before its key.
    fn unslot(&mut self, at: u64) -> Slot {
        let gone = self.table[ix64(at)];
        let mask = len64(&self.table) - 1;
        let (mut hole, mut i) = (at, (at + 1) & mask);
        loop {
            let s = self.table[ix64(i)];
            if s.key == 0 {
                break;
            }
            // It may fill the hole when its home is not between the hole
            // and it.
            if (i.wrapping_sub(home(s.key - 1, mask)) & mask) >= (i.wrapping_sub(hole) & mask) {
                self.table[ix64(hole)] = s;
                hole = i;
            }
            i = (i + 1) & mask;
        }
        self.table[ix64(hole)] = FREE;
        self.used -= 1;
        gone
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
        let mut at = home(key, mask);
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

/// Where `key` starts its search in a table of `mask + 1` slots. A key's
/// code is a row number or an overlay id, which the kernel gives out and
/// no caller picks: Fibonacci hashing spreads them.
fn home(key: u64, mask: u64) -> u64 {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) & mask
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

/// The name and the value of the field set `r`, whose batch's bytes are
/// `bytes`, if its path is one text step: a row a run folds in one pass.
/// The path was read strictly when its record was judged, so its name is
/// read as bytes, its UTF-8 not checked again.
fn one_step<'b>(r: &Row, bytes: &'b [u8]) -> Option<(&'b [u8], &'b [u8])> {
    if !matches!(r.kind, Kind::Update(_)) || r.path.len <= 1 {
        return None;
    }
    let span = |b: Bytes| &bytes[ix(b.at)..ix(b.at) + ix(b.len)];
    let mut path = Reader::new(span(r.path));
    if (path.varint().ok()?, path.u8().ok()?) != (1, STEP_TEXT) {
        return None;
    }
    let name = path.bytes().ok()?;
    path.is_done().then_some((name, span(r.value)))
}

/// The bytes of batch `n`, a local number: the open batch's, or those of
/// the sealed batch's entry, which `held` gives (index 0 while it waits for
/// its place in the log).
fn batch_of<'b>(tail: &Tail, open: &'b [u8], held: &'b dyn Held, n: u64) -> &'b [u8] {
    match tail.sealed(n) {
        None => open,
        Some(b) => match held.batch(b.index) {
            Some(bytes) => bytes,
            None => panic!(
                "shape-rule.2: the judge reads the batch at index {} (0: sealed, not yet in the log), sealed \
                 and not yet applied, and the caller holds none through the door (DESIGN 2.5)",
                b.index
            ),
        },
    }
}
