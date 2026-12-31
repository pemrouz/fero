//! The most bytes an ask can add to the open batch, reckoned before
//! anything of it is judged (`links.4`; spec/SHELL.md 2.6), so a batch
//! never grows past its cap: each write's record at its largest, whatever
//! the judge makes of it.

use rule::rule;
use wire::ask::{Guard, Item, Write};
use wire::num::len64;
use wire::op::Op;
use wire::record::Lock;
use wire::value::{part, Part, UNDEFINED};

use crate::batch::RECORD_MOST;
use crate::input::Ask;

/// The most bytes `a` can add to the open batch (`links.4`): a record's
/// most past its body, and the bytes it copies, a write's change or a
/// bare mark's slot.
pub(crate) fn most(a: &Ask<'_>) -> u64 {
    match &a.parts.item {
        Item::Write(w) if !w.next.is_empty() || w.room => cold_most(w),
        Item::Write(w) => write_most(w),
        Item::Mark(_) => RECORD_MOST + 2,
    }
}

/// [`most`] of a batch or of a room write, off the plain write's path.
#[cold]
fn cold_most(w: &Write<'_>) -> u64 {
    if w.room {
        room_most(w)
    } else {
        batch_most(w)
    }
}

/// [`most`] of a room write (spec/SURFACE.md 5.9, sizes): for each row
/// given a record's most, the room's step, the row's step and the list's
/// count and the path's, and the row's value, which the change's bytes
/// hold with its key; and a record's most for the outcome record one that
/// makes no record logs. The removes are reckoned as they are made.
fn room_most(w: &Write<'_>) -> u64 {
    let n = keys_of(w.change.value()).unwrap_or(0);
    let room = len64(w.change.rows().bytes());
    RECORD_MOST * (n + 1) + len64(w.change.bytes()) + n * (room + 3)
}

/// [`most`] of a batch, `w` its first write: reckoned whole, each write as
/// alone (spec/SURFACE.md 5.8 pick 6). A write that does not read is left
/// out, so counts nothing. Cold, so a plain write's `most` stays small
/// enough to sit inline in the judge's walk of a step's asks.
#[cold]
fn batch_most(w: &Write<'_>) -> u64 {
    item_most(w) + w.more().map(|m| m.map_or(0, |m| item_most(&m))).sum::<u64>()
}

/// The bytes a write's record holds past [`write_most`] when it has a ttl,
/// or is a touch (spec/SURFACE.md 5.13 pick 8): its more-flags byte, its
/// end's `varint`, at most 10, and its length's, at most 8, a ttl being
/// below 2^53.
pub(crate) const TTL_MORE: u64 = 19;

/// [`write_most`] and, for a write with a ttl, [`TTL_MORE`], with a lock,
/// [`lock_more`], and with a tie its more-flags byte (spec/SURFACE.md
/// 5.17): a batch's item's and a step's write's most. A
/// single write's ttl and lock are reckoned off the plain write's path
/// (`Group::one`). A step's room write counts its sets, and its touch
/// no more than its bytes: the removes, and the row's value the touch's
/// record holds, are reckoned as the rows are read (`Group::room_write`,
/// `Group::touch_value`).
pub(crate) fn item_most(w: &Write<'_>) -> u64 {
    if w.room {
        return room_most(w);
    }
    write_most(w) + if w.ttl != 0 { TTL_MORE } else { 0 } + lock_more(w) + u64::from(w.tie)
}

/// The bytes a write's first record holds past [`write_most`] under a lock
/// (spec/SURFACE.md 5.16; SHAPES 5.2 field 13): its more-flags byte, and
/// the lock's name as text and its token as a position. With a ttl too
/// the byte is counted twice, which costs one byte of room.
pub(crate) fn lock_more(w: &Write<'_>) -> u64 {
    match w.guard {
        Guard::Lock(name, token) => 1 + Lock { name, token }.size(),
        _ => 0,
    }
}

/// The most bytes a write's result can add over its operand: a number is
/// at most a tag and 8 bytes, and an operand at least a tag and 1 byte, so
/// 7 at most, reckoned as 8 (spec/SURFACE.md 5.6, pick 9).
pub(crate) const OP_MORE: u64 = 8;

/// The most bytes the write `w` can add to the open batch: a record's most
/// past its body and its change's bytes, and for an op [`OP_MORE`], since
/// its record holds the result, not the operand. So the record an op makes
/// fits the batch it is judged into (`writer-judging.8`'s first half; off,
/// an op is reckoned as a plain write, and its record may pass the cap).
pub(crate) fn write_most(w: &Write<'_>) -> u64 {
    let more = match w.op {
        None => 0,
        Some(Op::Merge) => rule!("field-records.1", parts_most(w), off = 0),
        Some(Op::Push) => rule!("writer-judging.8", parts_most(w), off = 0),
        Some(_) => rule!("writer-judging.8", OP_MORE, off = 0),
    };
    RECORD_MOST + len64(w.change.bytes()) + more
}

/// The bytes a merge's key takes as a path's step past the operand's own
/// (spec/SURFACE.md 5.9, merges, item 3): its tag.
const KEY_MORE: u64 = 1;

/// The most bytes an array's index takes as a path's step: its tag, its
/// length and its digits, 8 of them in a row of at most 64 MiB.
const INDEX_MOST: u64 = 10;

/// What a merge or a push adds to [`write_most`], past the one record it
/// makes where nothing is: for each key or item of its operand a record's
/// most, the row key's and the path's bytes and one step more, for the set
/// it makes on what is there (`field-records.1`; spec/SURFACE.md 5.9, 5.6
/// pick 15). So its records fit the batch it is judged into. Off, it is
/// reckoned as a plain write.
#[cold]
fn parts_most(w: &Write<'_>) -> u64 {
    let (n, more) = match w.change.value().map(part) {
        Some(Ok(Part::Object(keys))) => (keys.left(), KEY_MORE),
        Some(Ok(Part::Array(items))) => (items.left(), INDEX_MOST),
        _ => return 0,
    };
    n * (RECORD_MOST + len64(w.change.rows().bytes()) + len64(w.change.path().bytes()) + more)
}

/// How many items the array at the front of `value` has; `None` for no
/// value, or one that is not an array.
pub(crate) fn items_of(value: Option<&[u8]>) -> Option<u64> {
    match part(value?) {
        Ok(Part::Array(items)) => Some(items.left()),
        _ => None,
    }
}

/// Whether `value` is what a push puts: an array of an item at least, none
/// of them `undefined`. Set past the last item, an `undefined` leaves an
/// array as it is, so an item after it would be set past its end, which
/// makes a clean `{}` of it (DESIGN 3.6; spec/SURFACE.md 5.6 pick 15).
pub(crate) fn pushes(value: Option<&[u8]>) -> bool {
    let Some(Ok(Part::Array(mut items))) = value.map(part) else { return false };
    items.left() > 0 && !items.any(|item| item == Ok(&[UNDEFINED]))
}

/// How many keys the object at the front of `value` has; `None` for no
/// value, or one that is not an object.
pub(crate) fn keys_of(value: Option<&[u8]>) -> Option<u64> {
    match part(value?) {
        Ok(Part::Object(f)) => Some(f.left()),
        _ => None,
    }
}
