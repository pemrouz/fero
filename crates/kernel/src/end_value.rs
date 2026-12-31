//! A key's value at the log end, read for the judge (DESIGN 2.5): the one
//! read that gives a field write its shape check, a field guard its field,
//! an `equals` guard its answer and an op what it works on ([`EndRead`]);
//! and what the judge makes of that value: an op's result and the size of
//! the row after it, and a touch's record. The records past a place's
//! applied version are folded by the walk (`shape.rs`).

use rule::rule;
use wire::change::Change;
use wire::code::{ABSENT_PATH, ABSENT_ROW, BAD_SHAPE, CONFLICT, SPARSE_HOLE, TOO_LARGE};
use wire::edit::{leaf_from, remove_at, set_at, set_each, shape_at, Edit, FieldPath, Leaf, Shape};
use wire::flow::ROW_CAP;
use wire::num::{ix, len64, varint_len, Reader};
use wire::op::{add, less, max, min, number_of, of_i32, of_whole, whole_of, Op};
use wire::record::key_bytes;
use wire::value::{equals_in, part, Part, BYTES, DEPTH_MAX, UNDEFINED};
use wire::{Keys, Refused};

use crate::batch::{Fit, CAP, RECORD_MOST, ROOM_MOST};
use crate::big::Big;
use crate::chunks::Chunks;
use crate::effect::Effects;
use crate::end::At;
use crate::group::Group;
use crate::input::Held;
use crate::judge::LEFT_OUT;
use crate::overlay::Overlay;
use crate::place::INLINE;
use crate::reckon::{items_of, keys_of, TTL_MORE};
use crate::run_stream::RETRY;
use crate::shape::Walk;
use crate::tail::{Spot, Tail};

/// What a write's path holds at the log end, as an op reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// Nothing: the row is not there, or the field is missing, its parent
    /// is, or it holds `undefined` (spec/SURFACE.md 5.6, pick 5).
    Missing,
    /// A number, as its bits.
    Number(u64),
    /// An object, which a merge works on (spec/SURFACE.md 5.9).
    Object,
    /// An array of so many items, which a push works on (5.6 pick 15).
    Array(u64),
    /// Anything else: a text, bytes, null or a boolean, or a part of a
    /// text or of bytes.
    Other,
}

/// What the judge needs of the value at the log end (`Group::read_end`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Want<'o> {
    /// `shape-rule.2` is on.
    pub(crate) shape: bool,
    /// A field's `absent`, `present` or `equals` reads the field.
    pub(crate) field: bool,
    /// An op reads what its path holds.
    pub(crate) op: bool,
    /// An `equals` guard's operand, compared with what the path holds.
    pub(crate) equals: Option<&'o [u8]>,
}

/// What a write sets, as [`Group::too_big`] reckons its row after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sets {
    /// An op's result, in the judge's room, at the change's path.
    Result,
    /// A plain field write's own value at its path (spec/SURFACE.md 5.16
    /// pick 5).
    Value,
    /// A merge's operand: a field set on its row for each key (5.9).
    Merge,
    /// A push's operand: its items past the last of an array of so many
    /// (5.6 pick 15).
    Push(u64),
}

/// One read of a key's value at the log end, for every rule that needs
/// it (spec/SURFACE.md 5.6, pick 1).
#[derive(Clone, Copy, Debug)]
pub(crate) struct EndRead {
    /// What `shape-rule.3` or `shape-rule.2` refuses a field write or
    /// remove by.
    pub(crate) refusal: Option<u8>,
    /// Whether the field at the path is there: JavaScript reads anything
    /// but `undefined` there.
    pub(crate) there: bool,
    /// What the path holds, for an op.
    pub(crate) found: Found,
    /// The row's value's length at the log end, 0 when it was not read; or
    /// where a change may spread bytes into an object's keys, the most that
    /// makes of it ([`SPREAD_MORE`]).
    pub(crate) row: u64,
    /// Whether an `equals` guard's operand is what the path holds.
    pub(crate) equal: bool,
    /// Whether the compare gave its blocks back after it ([`give_back`]),
    /// for the tally.
    pub(crate) gave_back: bool,
}

impl EndRead {
    /// Nothing read: a row not there, or no rule that needs its value.
    pub(crate) const NOTHING: EndRead =
        EndRead { refusal: None, there: false, found: Found::Missing, row: 0, equal: false, gave_back: false };
}

/// The value at the log end of the key found at `at`, when `need` asks for
/// one, and whether bytes may sit in it (DESIGN 2.5 and its correction). A
/// place at its applied version is read in place, its applied value being
/// its log end; a key past it, a place or a key in the overlay, by the
/// walk's fold of its records in the tail (`shape.rs`), whose bytes sit in
/// the open batch or in a batch the caller holds sealed and not yet
/// applied, given by `held`. Past the applied version, `need` false reads
/// only a key whose records may hold bytes, which `shape-rule.3` reads.
/// `None` for no row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn end_value<'a>(
    c: &'a Chunks,
    at: At,
    need: bool,
    walk: &'a mut Walk,
    big: &'a Big,
    overlay: &'a Overlay,
    tail: &'a Tail,
    open: &'a [u8],
    room: &'a mut [u8; ix(INLINE)],
    held: &dyn Held,
) -> (Option<&'a [u8]>, bool) {
    match at {
        At::Row(r) => {
            let p = c.place(r);
            let applied = p.here_applied().then(|| p.value_in(big, room));
            if p.end() == p.applied() {
                (applied, p.bytes_applied())
            } else if need || p.bytes_pending() {
                (walk.fold(Spot::Row(r), applied, tail, overlay, open, held), p.bytes_pending())
            } else {
                (None, false)
            }
        }
        At::Overlay(o) => {
            let bytes = overlay.bytes(o);
            if need || bytes {
                (walk.fold(Spot::Overlay(o), None, tail, overlay, open, held), bytes)
            } else {
                (None, false)
            }
        }
        At::Hole(_) => (None, false),
    }
}

impl Group {
    /// The value at the log end of a key there, found at `at`, read once
    /// for what `want` asks of a write or (with `remove`) a remove at
    /// `path` (spec/SURFACE.md 5.6, pick 1). For a field: what
    /// `shape-rule.3` and `shape-rule.2` refuse (DESIGN 2.5): `bad-shape`
    /// for a write that steps below bytes by a name that is not an index
    /// or `length`, which `wire`'s edits refuse (`Inherited`) and `data` 5
    /// does not (`shape-rule.3`, V5-50, judged first); then, with `shape`
    /// on, `bad-shape` or `sparse-hole` by the kinds of the path's parents
    /// (`shape-rule.2`, V5-59) and `absent-path` for a write with one that
    /// is missing (`shape-rule.1`; SURFACE 5.6 pick 13). `shape-rule.3`
    /// reads only where bytes may sit: `ba` for a place at its applied
    /// version, `bp` or the overlay's flag past it. So the judge refuses
    /// exactly what the log end refuses (V5-48). Then whether the field is there, and what it holds for an
    /// op, or for a whole row what the row holds; and whether an `equals`
    /// guard's operand is what the path holds (5.11), compared in the
    /// group's room for keys, which after the compare gives back what it
    /// kept past [`COMPARED_KEPT`] ([`give_back`]).
    pub(crate) fn read_end<'s>(
        &mut self,
        c: &Chunks,
        at: At,
        path: impl FieldPath<'s>,
        remove: bool,
        want: Want<'_>,
        held: &dyn Held,
    ) -> EndRead {
        let Group { walk, big, overlay, tail, open, room: apply, .. } = self;
        let mut room = [0; ix(INLINE)];
        let need = want.shape || want.field || want.op || want.equals.is_some();
        let (value, bytes) = end_value(c, at, need, walk, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value else { return EndRead::NOTHING };
        let mut read = EndRead { row: len64(value), ..EndRead::NOTHING };
        if path.step_count() == 0 {
            read.found = found(Ok(Leaf::Value(value)));
            if let Some(operand) = want.equals {
                read.equal = equals_in(value, operand, &mut apply.keys);
                read.gave_back = give_back(&mut apply.keys);
            }
            return read;
        }
        // What JavaScript reads at the path, read only when a rule needs
        // it. Off, the field write is taken, and the apply's fold refuses
        // it and changes nothing.
        let field = want.field || want.op;
        let leaf = ((!remove && bytes) || field).then(|| leaf_from(value, path));
        if rule!("shape-rule.3", !remove && bytes && matches!(leaf, Some(Err(Refused::Inherited))), off = false) {
            read.refusal = Some(BAD_SHAPE);
            return read;
        }
        if want.shape {
            read.refusal = match shape_at(value, path, remove) {
                Ok(Shape::Fits) => None,
                // Off, the write is taken, and a clean `{}` is made there.
                Ok(Shape::AbsentPath) => rule!("shape-rule.1", Some(ABSENT_PATH), off = None),
                Ok(Shape::BadShape) => Some(BAD_SHAPE),
                Ok(Shape::SparseHole) => Some(SPARSE_HOLE),
                Err(why) => panic!("shape-rule.2: a row at the log end does not read: {why:?}"),
            };
        }
        // A field write below bytes, and a remove of one of them, spreads
        // them into an object's keys (DESIGN 3.6), so the row can grow far
        // past the change, and a remove's nest one deeper. Where a value
        // sits at the path no parent is bytes.
        if bytes && !matches!(leaf, Some(Ok(Leaf::Value(_)))) {
            let deep = path.step_count() > u64::from(DEPTH_MAX);
            read.row = if deep { ROW_CAP + 1 } else { read.row + read.row.min(CAP) * SPREAD_MORE };
        }
        // The field is there when JavaScript reads a value but
        // `undefined`, or a part of a text or of bytes. A name below bytes
        // that is not an index or `length` reads a prototype's, which is
        // there.
        if let (true, Some(leaf)) = (field, leaf) {
            read.there = match leaf {
                Ok(Leaf::Undefined) => false,
                Ok(Leaf::Value(v)) => v.first() != Some(&UNDEFINED),
                Ok(Leaf::Number(_) | Leaf::Unit(_)) | Err(_) => true,
            };
            read.found = found(leaf);
            // A field's `equals` (`field-guards.1`; 5.11, the guard's pick
            // 3): what JavaScript reads at the path. Off, the row's value,
            // as a row's `equals` reads it.
            if let Some(operand) = want.equals {
                let keys = &mut apply.keys;
                read.equal = rule!(
                    "field-guards.1",
                    equal_at(leaf.and_then(Leaf::whole), operand, keys),
                    off = equals_in(value, operand, keys)
                );
                read.gave_back = give_back(keys);
            }
        }
        read
    }

    /// Whether what `ch` sets, as `sets` says, would make a row past 64
    /// MiB, the unit V5-59 read (`writer-judging.8`; spec/SURFACE.md 5.6,
    /// A2's pick 9): an op's result, in `self.warm.made`; a plain field
    /// write's own value; or a merge's keys, each a field
    /// set on its row (5.9). The row's value at the log end was `row` bytes
    /// long. A field's value grows the row by at most its path's names, a
    /// few bytes a step and the value, and a merge's keys by at most the
    /// operand's bytes and a step each; only when that could pass 64 MiB is
    /// the row after it made, to measure. Its record fits: the cap reckoned
    /// the change, with an op 8 bytes more ([`OP_MORE`]), which holds what
    /// the op makes (`tests/cap.rs`; 5.16 pick 5). Off, nothing is checked.
    pub(crate) fn too_big(
        &mut self,
        c: &Chunks,
        ch: &Change<'_>,
        sets: Sets,
        at: At,
        row: u64,
        held: &dyn Held,
    ) -> bool {
        rule!("writer-judging.8", self.past_caps(c, ch, sets, at, row, held), off = false)
    }

    /// [`Group::too_big`]'s reckoning.
    fn past_caps(&mut self, c: &Chunks, ch: &Change<'_>, sets: Sets, at: At, row: u64, held: &dyn Held) -> bool {
        let path = ch.path();
        match sets {
            Sets::Value => {
                // A whole-row set's row is its record's value.
                if path.left() == 0 {
                    return false;
                }
                let value = ch.value();
                if row + len64(path.bytes()) + path.left() * STEP_MORE + value.map_or(0, len64) <= ROW_CAP {
                    return false;
                }
                return self.row_after(c, path, value, at, held).0 > ROW_CAP;
            }
            Sets::Merge => {
                // Each key sets a field one step deep, so it adds at most its
                // name and value as the operand holds them and a step's more,
                // against the bound a field write's row is held to.
                let (Some(operand), Some(keys)) = (ch.value(), keys_of(ch.value())) else { return false };
                if row + len64(operand) + keys * STEP_MORE <= ROW_NEAR {
                    return false;
                }
                return self.merged_after(c, operand, at, held) > ROW_CAP;
            }
            Sets::Push(len) => {
                // Read in full, so its length is exact: the items as the
                // operand holds them, and the array's count grown.
                let (Some(operand), Some(n)) = (ch.value(), items_of(ch.value())) else { return false };
                let count = |n: u64| u64::from(varint_len(n));
                return row + len64(operand) - 1 - count(n) + count(len + n) - count(len) > ROW_CAP;
            }
            Sets::Result => {}
        }
        let made = len64(&self.warm.made);
        if path.left() == 0 {
            return made > ROW_CAP;
        }
        // A step adds at most its name's length's varint, the object's
        // tag and its count's varint growing, past the name itself.
        if row + len64(path.bytes()) + path.left() * STEP_MORE + made <= ROW_CAP {
            return false;
        }
        let made = core::mem::take(&mut self.warm.made);
        let after = self.row_after(c, path, Some(&made), at, held).0;
        self.warm.made = made;
        after > ROW_CAP
    }

    /// The length of the row at `at` after `value` is set at `path`, or with
    /// none what is there removed, as the apply's fold makes it, and whether
    /// that changes the row.
    #[cold]
    pub(crate) fn row_after<'s>(
        &mut self,
        c: &Chunks,
        path: impl FieldPath<'s>,
        value: Option<&[u8]>,
        at: At,
        held: &dyn Held,
    ) -> (u64, bool) {
        let Group { walk, big, overlay, tail, open, warm, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (row, _) = end_value(c, at, true, walk, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(row) = row else { return (value.map_or(0, len64), true) };
        warm.edit.clear();
        let done = match value {
            Some(set) => set_at(row, path, set, &mut warm.edit),
            None => remove_at(row, path, &mut warm.edit),
        };
        match done {
            Ok(Edit::Changed) => (len64(&warm.edit), true),
            // The same value, or one the fold refuses: the row as it is.
            Ok(Edit::Same) | Err(_) => (len64(row), false),
        }
    }

    /// The length of the object row at `at` after a merge of `operand`'s
    /// keys, each a field set one step deep, as the apply's fold of their
    /// run makes it (`wire::edit::set_each`, one pass over the row; the
    /// rows `set_at` of each in turn makes, byte for byte).
    #[cold]
    fn merged_after(&mut self, c: &Chunks, operand: &[u8], at: At, held: &dyn Held) -> u64 {
        let Group { walk, big, overlay, tail, open, warm, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (row, _) = end_value(c, at, true, walk, big, overlay, tail, &open.bytes, &mut room, held);
        let (Some(row), Ok(Part::Object(fields))) = (row, part(operand)) else { return 0 };
        warm.edit.clear();
        let sets = fields.map_while(Result::ok).map(|(key, value)| (key.as_bytes(), value));
        match set_each(row, sets, &mut warm.each, &mut warm.edit) {
            (_, Some(Edit::Changed)) => len64(&warm.edit),
            _ => len64(row),
        }
    }

    /// A touch's value: the row's value at the log end at `at`, copied
    /// into the judge's room (`warm.made`), for a whole-row set of it with
    /// a new end (spec/SURFACE.md 5.13 pick 7). Gives whether it may hold
    /// bytes, or the refusal of its record, reckoned once the value is
    /// read, with `more`, the bytes a lock adds to it
    /// ([`lock_more`](crate::reckon::lock_more)): `too-large` past an
    /// empty batch's room (`writer-judging.8`), `retry` when it does not
    /// fit what is left, with `fx.full` when the open batch may be sealed
    /// now, so the step stops at it (`links.4`).
    #[cold]
    pub(crate) fn touch_value(
        &mut self,
        c: &Chunks,
        ch: &Change<'_>,
        at: At,
        more: u64,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> Result<bool, u8> {
        let Group { walk, big, overlay, tail, open, warm, room: apply, .. } = self;
        let mut room = [0; ix(INLINE)];
        let (value, may) = end_value(c, at, true, walk, big, overlay, tail, &open.bytes, &mut room, held);
        let Some(value) = value else { return Err(ABSENT_ROW) };
        // Reckoned on the length alone, so a row past any batch, up to 64
        // MiB, is refused with no copy of it (CP1).
        let most = RECORD_MOST + len64(key_bytes(ch)) + len64(value) + TTL_MORE + more;
        if rule!("writer-judging.8", most > ROOM_MOST, off = false) {
            return Err(TOO_LARGE);
        }
        // The one copy of the value, from the log end: the record writer
        // copies it into the batch from here.
        warm.made.clear();
        warm.made.extend_from_slice(value);
        let holds = may
            && Reader::new(&warm.made).value_tags(&mut apply.keys).map_or(true, |(_, tags)| tags & (1 << BYTES) != 0);
        let fit = self.fit(most);
        // A step waits for the seal whole, whatever it waits for.
        fx.full = (fit == Fit::Full || (self.whole.within && fit != Fit::Fits)).then_some(0);
        (fit == Fit::Fits).then_some(holds).ok_or(RETRY)
    }

    /// The other way timed (feature `overlay`): the write just kept at
    /// `spot` entered at once in its row's pending value, the walk's kept
    /// value of the row, made from the row as applied if it is not yet.
    #[cfg(feature = "overlay")]
    pub(crate) fn enter(&mut self, c: &Chunks, spot: Spot, held: &dyn Held) {
        let at = match spot {
            Spot::Row(r) => At::Row(r),
            Spot::Overlay(o) => At::Overlay(o),
            Spot::None => return,
        };
        let Group { walk, big, overlay, tail, open, .. } = self;
        let mut room = [0; ix(INLINE)];
        end_value(c, at, true, walk, big, overlay, tail, &open.bytes, &mut room, held);
    }
}

/// What a group's room for keys keeps warm of the blocks an `equals`
/// compare keeps there, its members and their order: 64 KiB, about 2,000
/// keys out of step at 32 bytes a key past 16 keys an object, or 4,000 in
/// objects of 16 keys or fewer at 16 bytes a key (spec/SURFACE.md 5.11).
/// The builder's: a compare of any size runs, and past this one gives its
/// blocks back after it, so one large compare does not hold them for good.
/// Not a cap a user reads.
const COMPARED_KEPT: u64 = 64 << 10;

/// The most bytes one step of a field path adds to a row past its name:
/// its name's length (a varint, at most 5), the object's tag, and its
/// count's varint growing (at most 5).
const STEP_MORE: u64 = 16;

/// The most bytes one byte of a bytes value adds to its row once they are
/// spread into an object's keys: its key's length, the 7 digits of a place
/// below 2^20, a number's tag, and a number to 255 as a `varint` of 2, less
/// the byte it was. A write spreads one value, which came in one record, so
/// at most [`CAP`] bytes: a row far from its cap is never made to measure
/// it.
const SPREAD_MORE: u64 = 1 + 7 + 1 + 2 - 1;

/// The most a plain field write's row at the log end and its change may
/// hold together and keep the row after it within 64 MiB, whatever the
/// change: its path steps at most `DEPTH_MAX`, 60, deep, each step
/// [`STEP_MORE`] past its name, and the change holds the path's names and
/// the value. So the judge's one compare of the two sizes, already read,
/// passes every such write but one near the bound (spec/SURFACE.md 5.16
/// pick 5).
pub(crate) const ROW_NEAR: u64 = ROW_CAP - 60 * STEP_MORE;
const _: () = assert!(DEPTH_MAX == 60, "ROW_NEAR counts 60 steps");

/// After an `equals` compare in `keys`, the group's room for keys: what the
/// compare kept there past [`COMPARED_KEPT`] goes back, and whether it did,
/// for the tally (CP1), so one large compare does not hold its blocks for
/// the group's life (spec/SURFACE.md 5.11). A smaller one keeps them warm.
/// Called inside the read, where its answer is made: called by the caller
/// after it, the step moved the read's answer across the call, 13
/// instructions a guarded write more.
#[inline]
fn give_back(keys: &mut Keys) -> bool {
    keys.give_back_past(COMPARED_KEPT)
}

/// Whether `operand`, an `equals` guard's value, is what JavaScript reads
/// at a field's path (spec/SURFACE.md 5.11, the guard's pick 3): a value
/// compared deeply, an object's keys in any order; `undefined` where the
/// field is missing or below a parent that holds no such name; a part of a
/// text or of bytes (a `length`, a unit, a byte) as `Object.is` compares
/// it. A name a prototype holds never equals.
fn equal_at(leaf: Result<Leaf<'_>, Refused>, operand: &[u8], keys: &mut Keys) -> bool {
    match leaf {
        Ok(Leaf::Value(v)) => equals_in(v, operand, keys),
        Ok(leaf) => leaf.is(operand),
        Err(_) => false,
    }
}

/// What an op reads in what JavaScript reads at its path.
fn found(leaf: Result<Leaf<'_>, Refused>) -> Found {
    match leaf {
        Ok(Leaf::Undefined) => Found::Missing,
        Ok(Leaf::Value(v)) => match part(v) {
            Ok(Part::Undefined) => Found::Missing,
            Ok(Part::Int(n)) => Found::Number(of_i32(n)),
            Ok(Part::Float(bits)) => Found::Number(bits),
            Ok(Part::Object(_)) => Found::Object,
            Ok(Part::Array(items)) => Found::Array(items.left()),
            _ => Found::Other,
        },
        // A text's `length` or unit, bytes' `length` or byte: a part of a
        // value, which a write there does not keep as the number it is.
        Ok(Leaf::Number(_) | Leaf::Unit(_)) | Err(_) => Found::Other,
    }
}

/// The number the op `op` makes with `operand`, the change's value, on
/// `found`, what its path holds at the log end, as JavaScript's numbers
/// do (`wire::op`), `time` the batch's writer time; or the code it is
/// refused or left out by (spec/SURFACE.md 5.6, picks 3 to 6 and 14).
pub(crate) fn work(op: Op<'_>, operand: u64, found: Found, time: Option<u64>) -> Result<u64, u8> {
    if op == Op::Now {
        // Before the term's first seal there is no time (5.13 pick 1).
        let at = time.ok_or(RETRY)?.checked_add(whole_of(operand).ok_or(LEFT_OUT)?);
        return at.filter(|&at| at < 1 << 53).map(of_whole).ok_or(LEFT_OUT);
    }
    let now = match found {
        Found::Number(n) => Some(n),
        // `judged-writes.3`: what is missing starts from its identity: add
        // from 0, max and min from the operand. Off, it is refused
        // `conflict`.
        Found::Missing => {
            if rule!("judged-writes.3", false, off = true) {
                return Err(CONFLICT);
            }
            None
        }
        // What is not a number: `conflict`, the lean of the kernel page's
        // SURFACE 7.3 item 11 until the owner answers.
        Found::Other | Found::Object | Found::Array(_) => return Err(CONFLICT),
    };
    let made = match (op, now) {
        (Op::Add | Op::Bounded { .. }, n) => add(n.unwrap_or(0), operand),
        (Op::Max, Some(n)) => max(n, operand),
        (Op::Min, Some(n)) => min(n, operand),
        (Op::Max | Op::Min, None) => operand,
        // A merge and a push are expanded by the judge, a touch logs the
        // row as it stands, and a time is made above.
        (Op::Merge | Op::Push | Op::Touch | Op::Now, _) => return Err(CONFLICT),
    };
    // A bound crossed by JavaScript's `<` and `>`: a result equal to one is
    // taken, and `NaN` crosses none; a `min` above the `max` refuses every
    // result.
    if let Op::Bounded { min: lo, max: hi } = op {
        let (lo, hi) = (lo.and_then(number_of), hi.and_then(number_of));
        let empty = matches!((lo, hi), (Some(l), Some(h)) if less(h, l));
        if empty || lo.is_some_and(|l| less(made, l)) || hi.is_some_and(|h| less(h, made)) {
            return Err(CONFLICT);
        }
    }
    Ok(made)
}
