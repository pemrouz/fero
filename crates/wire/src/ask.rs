//! The parts of an ask the judge reads (SHAPES 7.5), as a link thread hands
//! them to the kernel: the kernel never parses a frame (`links.8`).
//!
//! An `ASK` frame's reader is not here: it comes with the links, in slice
//! 1b, and fills [`AskParts`] from the frame's fields. This file holds what
//! the two sides share: the parts, and one write's bytes, fields 14 and 15,
//! written and read strictly.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 14 | the change | a kind byte as SHAPES 5.2 field 2, then the change as 5.1; for a bare mark, the kind byte, then the output slot as a `u16` |
//! | 15 | the guard | a `u8` kind, then its operand; a bare mark has none |
//! | 16 | the op | not drafted: slice 4 |
//! | 17 | not used | dropped: a write's mark is bit 6 with the ask's stream and number |
//!
//! The guard's kinds: 0 none; 1 `version`, a position; 2 `equals`, a value;
//! 3 `absent`; 4 `present`; 5 `lock`, the lock's name as `text`, then its
//! token as a position; 6 `expired`, no operand. All six are read, so the
//! judge can refuse the five past `version` by name until slice 4. A kind
//! of 7 or more is refused here ([`Refused::BadGuard`]): a guard the leader
//! does not know is a frame that does not decode (`links.3`), never a write
//! taken unguarded.
//!
//! The write's kind byte holds the change's type and its `at` and mark
//! bits. Its record kind is 0, a data change, and its bit 7 is clear: an
//! ask's more flags have no fields drawn yet (slice 4). So a kind byte with
//! another record kind or with bit 7 set is refused ([`Refused::BadKind`]),
//! and change type 3 must be understood ([`Refused::MustUnderstand`]).
//!
//! **Marks** (SHAPES 7.5 field 14; the deriver's design, 3). A deriver's
//! write sets bit 6 of its kind byte: the ask's stream (field 5) is the
//! reader's, bit 63 set, and its number (field 6) is the mark. The stream is
//! not in the write's bytes, so [`check_mark`] holds the rule that the two
//! agree, for the reader of the whole ask. A **bare mark** is an item of its
//! own: a kind byte of record kind 2 with bit 6 set, change type 0 and no
//! `at`, then its output slot as a `u16`, with no key, change or guard
//! ([`Reader::ask_item`] reads either form; [`Reader::ask_write`] reads a
//! write alone and refuses a bare mark).
//!
//! The change's bytes are a record's field 11 as they stand, so the leader
//! copies them into the record once (the kernel's design, 5.5, CP2):
//! [`crate::record::put_change_record`] takes the [`Change`] this read gives.

use alloc::vec::Vec;

use crate::change::{put_change, Change, Step, Type};
use crate::num::put_u16;
use crate::num::Reader;
use crate::record::{record_kind, HAS_AT, HAS_MARK, HAS_MORE, KIND_CHANGE, KIND_MARK, MARK_STREAM};
use crate::text::put_text;
use crate::value::Keys;
use crate::version::{put_position, Version};
use crate::Refused;

/// Guard kind 0: none.
const GUARD_NONE: u8 = 0;
/// Guard kind 1: `version`.
const GUARD_VERSION: u8 = 1;
/// Guard kind 2: `equals`.
const GUARD_EQUALS: u8 = 2;
/// Guard kind 3: `absent`.
const GUARD_ABSENT: u8 = 3;
/// Guard kind 4: `present`.
const GUARD_PRESENT: u8 = 4;
/// Guard kind 5: `lock`.
const GUARD_LOCK: u8 = 5;
/// Guard kind 6: `expired`.
const GUARD_EXPIRED: u8 = 6;

/// A write's guard (SHAPES 7.5 field 15): what must hold for the leader to
/// take the write. Judged at the leader and never logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard<'a> {
    /// 0: no guard.
    None,
    /// 1: the row's version is this one; (0, 0) for a row not there.
    Version(Version),
    /// 2: the value at the key is these bytes. Slice 4.
    Equals(&'a [u8]),
    /// 3: the key holds nothing. Slice 4.
    Absent,
    /// 4: the key holds something. Slice 4.
    Present,
    /// 5: the write is under this lock, at this token. Slice 4.
    Lock(&'a str, Version),
    /// 6: the row's time has passed. Slice 4.
    Expired,
}

/// Appends a guard: its kind, then its operand.
pub fn put_guard(out: &mut Vec<u8>, guard: Guard<'_>) {
    match guard {
        Guard::None => out.push(GUARD_NONE),
        Guard::Version(v) => {
            out.push(GUARD_VERSION);
            put_position(out, v);
        }
        Guard::Equals(value) => {
            out.push(GUARD_EQUALS);
            out.extend_from_slice(value);
        }
        Guard::Absent => out.push(GUARD_ABSENT),
        Guard::Present => out.push(GUARD_PRESENT),
        Guard::Lock(name, token) => {
            out.push(GUARD_LOCK);
            put_text(out, name);
            put_position(out, token);
        }
        Guard::Expired => out.push(GUARD_EXPIRED),
    }
}

/// Appends one write of an ask (SHAPES 7.5 fields 14 and 15): the kind
/// byte, the change, then the guard. Bit 6 is clear: a deriver's write
/// takes [`put_ask_marked_write`].
///
/// It writes what it is given, legal or not; the strict read is the check.
pub fn put_ask_write(
    out: &mut Vec<u8>,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
) {
    put_write(out, 0, ty, rows, path, at, value, guard);
}

/// Appends one write of a deriver's ask, as [`put_ask_write`] with bit 6
/// set in its kind byte: the ask's stream must be a deriver reader's, bit
/// 63 set, and its number the mark ([`check_mark`]).
pub fn put_ask_marked_write(
    out: &mut Vec<u8>,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
) {
    put_write(out, HAS_MARK, ty, rows, path, at, value, guard);
}

/// The two writers' one body: the kind byte with `mark` (0 or bit 6), the
/// change, then the guard.
#[allow(clippy::too_many_arguments)]
fn put_write(
    out: &mut Vec<u8>,
    mark: u8,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
) {
    let kind = ty.code() | (KIND_CHANGE << 2) | if at.is_some() { HAS_AT } else { 0 } | mark;
    out.push(kind);
    put_change(out, rows, path, at, value);
    put_guard(out, guard);
}

/// Appends a bare mark as an ask's item (SHAPES 7.5 field 14): the kind
/// byte, record kind 2 with bit 6, then the output slot `slot`. It has no
/// guard. It writes what it is given; the strict read refuses a slot of
/// 4,096 or more.
pub fn put_ask_mark(out: &mut Vec<u8>, slot: u16) {
    out.push((KIND_MARK << 2) | HAS_MARK);
    put_u16(out, slot);
}

/// Whether an ask's stream (SHAPES 7.5 field 5) and its item's bit 6 agree:
/// a deriver reader's stream, bit 63 set, exactly when the item is marked
/// (a marked write, or a bare mark, which always is).
///
/// # Errors
/// [`Refused::BadMark`] when they do not.
pub const fn check_mark(stream: u64, marked: bool) -> Result<(), Refused> {
    if (stream & MARK_STREAM != 0) == marked {
        Ok(())
    } else {
        Err(Refused::BadMark)
    }
}

/// One write of an ask, read strictly, in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write<'a> {
    /// Field 14: the change, whose bytes the record takes whole.
    pub change: Change<'a>,
    /// Field 15.
    pub guard: Guard<'a>,
    /// Bit 6 of field 14's kind byte: a deriver's write, whose stream and
    /// number are its reader's and its mark.
    pub marked: bool,
}

/// One item of an ask (SHAPES 7.5 fields 14 and 15), read strictly: a write
/// or a bare mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item<'a> {
    /// A write: record kind 0.
    Write(Write<'a>),
    /// A bare mark: record kind 2, with bit 6, and its output slot, below
    /// 4,096. Its stream and number, the ask's, are always a mark.
    Mark(u16),
}

impl Item<'_> {
    /// Whether the item is marked: bit 6 of its kind byte.
    #[inline]
    #[must_use]
    pub const fn marked(&self) -> bool {
        match self {
            Item::Write(w) => w.marked,
            Item::Mark(_) => true,
        }
    }
}

/// The parts of one ask that the judge reads (SHAPES 7.5), filled by the
/// link thread's frame reader (slice 1b) or, in slice 1a, by the
/// simulator's world. Slice 1 judges writes; a call's parts (ask kind 2,
/// fields 12 and 18) come with stage D.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskParts<'a> {
    /// Field 5: the writer's stream.
    pub stream: u64,
    /// Field 6: the ask's number in its stream.
    pub number: u64,
    /// Field 7: the writer's lowest unanswered number.
    pub floor: u64,
    /// Field 8: the copy number, 0 for a first send. The kernel reads it so
    /// a first send's refusal stays out of the log (`client-sessions.7`).
    pub copy: u64,
    /// Field 10: the number before.
    pub before: u64,
    /// Field 13: how many writes the ask holds. Slice 1's judge refuses an
    /// ask of more than one by name, until the slice's page says how its
    /// writes are numbered and judged (the kernel's design, 2.5).
    pub count: u64,
    /// Fields 14 and 15 of the first write.
    pub write: Write<'a>,
}

impl<'a> Reader<'a> {
    /// A guard: its kind, then its operand. `keys` is the room an `equals`
    /// guard's value keeps a wide object's keys in ([`Keys`]).
    ///
    /// # Errors
    /// [`Refused::BadGuard`] for a kind of 7 or more, and as
    /// [`Reader::position`], [`Reader::value`] and [`Reader::text`] for the
    /// operand.
    pub fn guard(&mut self, keys: &mut Keys) -> Result<Guard<'a>, Refused> {
        let mut r = *self;
        let guard = match r.u8()? {
            GUARD_NONE => Guard::None,
            GUARD_VERSION => Guard::Version(r.position()?),
            GUARD_EQUALS => Guard::Equals(r.value(keys)?),
            GUARD_ABSENT => Guard::Absent,
            GUARD_PRESENT => Guard::Present,
            GUARD_LOCK => {
                let name = r.text()?;
                Guard::Lock(name, r.position()?)
            }
            GUARD_EXPIRED => Guard::Expired,
            _ => return Err(Refused::BadGuard),
        };
        *self = r;
        Ok(guard)
    }

    /// One write of an ask: SHAPES 7.5 fields 14 and 15, the op (16) not
    /// drafted, so none. `keys` is the room the values keep a wide object's
    /// keys in ([`Keys`]).
    ///
    /// # Errors
    /// [`Refused::BadKind`] for a kind byte whose record kind is not 0 or
    /// whose bit 7 is set, [`Refused::MustUnderstand`] for change type 3,
    /// and as [`Reader::change`] and [`Reader::guard`].
    pub fn ask_write(&mut self, keys: &mut Keys) -> Result<Write<'a>, Refused> {
        let mut r = *self;
        let kind = r.u8()?;
        // Change type 3 wins over any other fault in the byte, as in a
        // record (SHAPES 11.11 rule 3): a must-understand code first.
        let ty = Type::from_code(kind)?;
        if record_kind(kind) != KIND_CHANGE || kind & HAS_MORE != 0 {
            return Err(Refused::BadKind);
        }
        let change = r.change(ty, kind & HAS_AT != 0, keys)?;
        let guard = r.guard(keys)?;
        *self = r;
        Ok(Write { change, guard, marked: kind & HAS_MARK != 0 })
    }

    /// One item of an ask: a write, as [`Reader::ask_write`] reads it, or a
    /// bare mark: its kind byte, record kind 2 with bit 6, change type 0,
    /// no `at` and no more flags, then its output slot.
    ///
    /// # Errors
    /// [`Refused::BadKind`] for a record kind other than 0 or 2, for more
    /// flags, and for a bare mark with a change type, `at` or bit 6 clear;
    /// [`Refused::MustUnderstand`] for change type 3, as a record's reader
    /// refuses it; [`Refused::BadSlot`] for a bare mark's slot of 4,096 or
    /// more; and as [`Reader::ask_write`] for a write.
    pub fn ask_item(&mut self, keys: &mut Keys) -> Result<Item<'a>, Refused> {
        let mut r = *self;
        let kind = r.u8()?;
        if record_kind(kind) != KIND_MARK {
            let w = self.ask_write(keys)?;
            return Ok(Item::Write(w));
        }
        // Change type 3 must be understood in a kind byte of any record
        // kind, and wins over any other fault in it, as a record's reader
        // has it (SHAPES 11.11 rule 3).
        Type::from_code(kind)?;
        if kind != (KIND_MARK << 2) | HAS_MARK {
            return Err(Refused::BadKind);
        }
        let slot = r.output_slot()?;
        *self = r;
        Ok(Item::Mark(slot))
    }
}
