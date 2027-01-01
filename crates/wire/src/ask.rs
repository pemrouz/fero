//! An `ASK` (SHAPES 7.5), and the parts of it the judge reads, as a link
//! thread hands them to the kernel: the kernel never parses a frame
//! (`links.8`).
//!
//! This file holds one write's bytes, fields 14 and 15, written and read
//! strictly; the parts the judge reads ([`AskParts`]); and the whole
//! message, written ([`begin_ask`], [`put_item`], [`put_call`]) and read
//! strictly ([`ask`]), whose [`Ask::parts`] fills the parts from its fields.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 14 | the change | a kind byte as SHAPES 5.2 field 2, then the change as 5.1; for a bare mark, the kind byte, then the output slot as a `u16` |
//! | 15 | the guard | a `u8` kind, then its operand; a bare mark has none |
//! | 16 | the op | with more-flags bit 5 only ([`MORE_OP`]): a `u8` kind, then for the bounded add its bounds ([`crate::op`]) |
//! | 17 | not used | dropped: a write's mark is bit 6 with the ask's stream and number |
//! | 20 | the ttl | with more-flags bit 0 only ([`MORE_TTL`]): a `varint`, milliseconds, 1 to 2^53 − 1, after the guard and before the op |
//!
//! The guard's kinds: 0 none; 1 `version`, a position; 2 `equals`, a value;
//! 3 `absent`; 4 `present`; 5 `lock`, the lock's name as `text`, then its
//! token as a position; 6 `expired`, no operand. All six are read, so the
//! judge can refuse by name the one it does not take, `lock`. A kind of 7
//! or more is refused here ([`Refused::BadGuard`]): a guard the leader
//! does not know is a frame that does not decode (`links.3`), never a write
//! taken unguarded.
//!
//! The write's kind byte holds the change's type and its `at` and mark
//! bits. Its record kind is 0, a data change. Its bit 7 says a more-flags
//! byte follows it, as in a record (SHAPES 5.2 field 3); its bit 5 is an
//! op after the guard ([`MORE_OP`], [`crate::op`]), on an update with no
//! `at` (else [`Refused::BadOp`]); bits 0 and 6 are below. A kind byte
//! with another record kind, or a more-flags byte of 0 or with another
//! bit, is refused ([`Refused::BadKind`]).
//!
//! **A ttl and a touch** (spec/SURFACE.md 5.13 picks 7 and 8). More-flags
//! bit 0 ([`MORE_TTL`]) says field 20, the write's ttl in milliseconds,
//! follows the guard, before an op: on an update, never with `at` (else
//! [`Refused::BadTtl`]), from 1 to 2^53 − 1 (else [`Refused::BadTtl`]).
//! The legal more-flags bytes are 0x01, 0x20, 0x21 and 0x40, and with the
//! tie below 0x02, 0x03, 0x22 and 0x23. A field write
//! may carry a ttl: the leader refuses it `field-ttl`. Op kind 6 is
//! `touch` ([`Op::Touch`]): its change an update of a whole row, no `at`,
//! its value `undefined`, never in a batch (each else
//! [`Refused::BadOp`]).
//!
//! **A tie** (spec/SURFACE.md 5.17; `presence-rows.4`). More-flags bit 1
//! ([`MORE_TIE`]) says the write ties its row to the ask's stream, its
//! session, with no field, alone or with a ttl, an op or both: on an
//! update with no `at` (else [`Refused::BadKind`], or the ttl's or the
//! op's refusal when one is there too), never marked ([`Refused::BadKind`]),
//! and in an ask whose stream is not 0 and has no bit 63 (each else
//! [`Refused::BadKind`]: no lease binds those streams). A field write may
//! carry one, and the leader refuses it `field-ttl`, as it does a ttl.
//!
//! **A room write** (spec/SURFACE.md 5.9): a more-flags byte of exactly
//! bit 6 ([`MORE_ROOM`]), the ask's alone, as bit 5 is. `room.set(rows)`
//! is an update of the room's one step, no field path, its value an
//! object, each own key a row's key and its value the row; `room.remove()`
//! is a remove of the room's one step, no field path. Its guard is none.
//! Anything else is refused [`Refused::BadRoom`]: a row key of more steps
//! than one (one of none is [`Refused::EmptyKey`], as any write's is), a
//! field path, `at` or an insert, an update whose value is not an object,
//! a guard, and a room write in a batch (a count above 1). Bits 5 and 6
//! together are [`Refused::BadKind`]; a room write takes no mark
//! ([`Refused::BadMark`], `srchi-marks.15`). Change type 3 must be understood ([`Refused::MustUnderstand`]), as
//! must a value tag past the base set, 11 and up (SHAPES 11.2).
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

use crate::answer::Shape;
use crate::change::{put_change, Change, Step, Type};
use crate::num::Reader;
use crate::num::{put_u16, put_varint};
pub use crate::op::MORE_OP;
pub use crate::record::MORE_TIE;

/// More-flags bit 6 (SHAPES 7.5 field 14; spec/SURFACE.md 5.9): the write
/// is a room's, `room.set(rows)` or `room.remove()`, its row key the
/// room's one step. The ask's alone: a room write's records are plain row
/// records, so a record's bit 6 stays free.
pub const MORE_ROOM: u8 = 1 << 6;

/// More-flags bit 0 (SHAPES 7.5 field 14; spec/SURFACE.md 5.13 pick 8):
/// the write's ttl, field 20, follows the guard. A record's bit 0 says its
/// expiry time follows (SHAPES 5.2 field 12): the ask gives a duration,
/// the record the end the leader stamps.
pub const MORE_TTL: u8 = 1;

/// The most a ttl may be: 2^53 − 1 milliseconds, so a JavaScript client's
/// number is exact (SHAPES 7.5 field 20).
pub const TTL_MOST: u64 = (1 << 53) - 1;

/// [`Write::ttl`] of a touch that gives no ttl: it keeps the row's length
/// (spec/SURFACE.md 5.13 pick 7). Past [`TTL_MOST`], so no field 20 reads
/// as it, and [`put_item`] writes none for it. So a judge that sends every
/// write with a ttl off the plain write's path sends this touch with it,
/// by the same test.
pub const TTL_KEPT: u64 = u64::MAX;
use crate::op::{put_op, Op};
use crate::record::{record_kind, HAS_AT, HAS_MARK, HAS_MORE, KIND_CHANGE, KIND_MARK, MARK_STREAM};
use crate::text::put_text;
use crate::value::Keys;
use crate::value::UNDEFINED;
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
    /// 1: the row's version is this one; (0, 0) for a row never written.
    /// A removed row is not there, but its version is its remove's, not
    /// (0, 0) (`judged-writes.4`): `Absent` is the guard for "not there".
    Version(Version),
    /// 2: the value at the path is these bytes.
    Equals(&'a [u8]),
    /// 3: the path, a row's or a field's, holds nothing.
    Absent,
    /// 4: the path holds something.
    Present,
    /// 5: the write is under this lock, at this token: refused `fenced`
    /// below the group's fence for the lock, and logged with the lock
    /// (spec/SURFACE.md 5.16; SHAPES 5.2 field 13).
    Lock(&'a str, Version),
    /// 6: the row's time has passed.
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
    put_more_write(out, false, ty, rows, path, at, value, guard, (0, 0), None);
}

/// Appends one write with an op (SHAPES 7.5 fields 14 to 16): the kind
/// byte of an update with bit 7, and with bit 6 when `marked`, the
/// more-flags byte with bit 5, the change with `operand` as its value, the
/// guard, then the op.
///
/// It writes what it is given, legal or not; the strict read is the check.
#[allow(clippy::too_many_arguments)]
pub fn put_ask_op_write(
    out: &mut Vec<u8>,
    marked: bool,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    operand: &[u8],
    guard: Guard<'_>,
    op: Op<'_>,
) {
    put_ask_more_write(out, marked, Type::Update, rows, path, None, Some(operand), guard, 0, Some(op));
}

/// Appends one write with any of the more flags an ask draws (SHAPES 7.5
/// fields 14 to 16 and 20): the kind byte of `ty`, with `at`'s bit and
/// bit 6 when `marked`, and with bit 7 when `ttl` is not 0 or `op` is
/// given; then the more-flags byte, bit 0 for the ttl and bit 5 for the
/// op; the change, the guard, the ttl, then the op. With neither, the
/// bytes are [`put_ask_write`]'s (or [`put_ask_marked_write`]'s).
///
/// It writes what it is given, legal or not; the strict read is the check.
#[allow(clippy::too_many_arguments)]
pub fn put_ask_more_write(
    out: &mut Vec<u8>,
    marked: bool,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
    ttl: u64,
    op: Option<Op<'_>>,
) {
    put_more_write(out, marked, ty, rows, path, at, value, guard, (0, ttl), op);
}

/// Appends one write that ties its row to its session (spec/SURFACE.md
/// 5.17; SHAPES 7.5 field 14): as [`put_ask_more_write`], with more-flags
/// bit 1 ([`MORE_TIE`]) too.
///
/// It writes what it is given, legal or not; the strict read is the check.
#[allow(clippy::too_many_arguments)]
pub fn put_ask_tied_write(
    out: &mut Vec<u8>,
    marked: bool,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
    ttl: u64,
    op: Option<Op<'_>>,
) {
    put_more_write(out, marked, ty, rows, path, at, value, guard, (MORE_TIE, ttl), op);
}

/// [`put_ask_more_write`]'s bytes, with the more-flags bits `more` besides
/// the ttl's and the op's.
#[allow(clippy::too_many_arguments)]
fn put_more_write(
    out: &mut Vec<u8>,
    marked: bool,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
    (more, ttl): (u8, u64),
    op: Option<Op<'_>>,
) {
    let more = more | if ttl != 0 { MORE_TTL } else { 0 } | if op.is_some() { MORE_OP } else { 0 };
    put_kind(out, ty, at.is_some(), marked, more);
    put_change(out, rows, path, at, value);
    put_guard(out, guard);
    if ttl != 0 {
        put_varint(out, ttl);
    }
    if let Some(op) = op {
        put_op(out, op);
    }
}

/// Appends one touch (`judged-writes.5`; spec/SURFACE.md 5.13 pick 7): an
/// update of the whole row `rows` whose value is `undefined`, with op kind
/// 6 and, when `ttl` is not 0, the ttl.
pub fn put_ask_touch(out: &mut Vec<u8>, rows: &[Step<'_>], guard: Guard<'_>, ttl: u64) {
    put_ask_more_write(out, false, Type::Update, rows, &[], None, Some(&[UNDEFINED]), guard, ttl, Some(Op::Touch));
}

/// Appends one room write (spec/SURFACE.md 5.9): the kind byte of `ty`
/// with bit 7, the more-flags byte [`MORE_ROOM`], the change, then the
/// guard. `room.set(rows)` is an update of `rows`, the room's one step,
/// its value an object of the rows; `room.remove()` a remove of it.
///
/// It writes what it is given, legal or not; the strict read is the check.
pub fn put_ask_room_write(
    out: &mut Vec<u8>,
    ty: Type,
    rows: &[Step<'_>],
    path: &[Step<'_>],
    at: Option<Step<'_>>,
    value: Option<&[u8]>,
    guard: Guard<'_>,
) {
    put_more_write(out, false, ty, rows, path, at, value, guard, (MORE_ROOM, 0), None);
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
    put_more_write(out, true, ty, rows, path, at, value, guard, (0, 0), None);
}

/// Appends a write's kind byte: `ty`, whether it has an `at` and whether it
/// is `marked`; then the more-flags byte, when one of `more` is set.
fn put_kind(out: &mut Vec<u8>, ty: Type, at: bool, marked: bool, more: u8) {
    let at = if at { HAS_AT } else { 0 };
    let mark = if marked { HAS_MARK } else { 0 };
    if more == 0 {
        out.push(ty.code() | (KIND_CHANGE << 2) | at | mark);
    } else {
        out.extend_from_slice(&[ty.code() | (KIND_CHANGE << 2) | at | mark | HAS_MORE, more]);
    }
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
    /// Field 16, with more-flags bit 5: the op whose operand is the
    /// change's value.
    pub op: Option<Op<'a>>,
    /// More-flags bit 6 ([`MORE_ROOM`]): a room write, its row key the
    /// room's one step (spec/SURFACE.md 5.9). Never with an op or a mark.
    pub room: bool,
    /// Field 20, with more-flags bit 0 ([`MORE_TTL`]): the row's ttl in
    /// milliseconds, 1 to [`TTL_MOST`]; 0 for none, and [`TTL_KEPT`] for
    /// a touch with none.
    pub ttl: u64,
    /// More-flags bit 1 ([`MORE_TIE`]): the write ties its row to the ask's
    /// stream, its session (spec/SURFACE.md 5.17). Only on an update with
    /// no `at`, never marked, never a room write.
    pub tie: bool,
    /// The bytes of the writes after this one in a batch, an ask of count
    /// 2 or more (field 13; spec/SURFACE.md 5.8 pick 1), each read
    /// strictly with the ask; empty for any other write. [`Write::more`]
    /// walks them.
    pub next: &'a [u8],
}

impl<'a> Write<'a> {
    /// The writes after this one in its batch, in order ([`Write::next`]).
    #[inline]
    #[must_use]
    pub const fn more(&self) -> More<'a> {
        More { rest: self.next }
    }
}

/// A walk over a batch's writes after its first ([`Write::more`]), each
/// read by its structure, since the ask's read checked them strictly. A
/// write that does not read ends the walk with its refusal: bytes made by
/// hand, not by the ask's read.
#[derive(Clone, Copy, Debug)]
pub struct More<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for More<'a> {
    type Item = Result<Write<'a>, Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let mut r = Reader::new(self.rest);
        match r.ask_write_by_structure() {
            Ok(w) => {
                self.rest = r.rest();
                Some(Ok(w))
            }
            Err(why) => {
                self.rest = &[];
                Some(Err(why))
            }
        }
    }
}

/// One item of an ask (SHAPES 7.5 fields 14 to 16), read strictly: a write
/// or a bare mark.
///
/// A write is far larger than a mark, for its op. The item stays `Copy`
/// and unboxed all the same: the reader is `no_std` with no heap, and a
/// judge holds one item at a time.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item<'a> {
    /// A write: record kind 0.
    Write(Write<'a>),
    /// A bare mark: record kind 2, with bit 6, and its output slot, below
    /// 4,096. Its stream and number, the ask's, are always a mark.
    Mark(u16),
}

impl Item<'_> {
    /// The slot the item goes by: a write's, its partition's under `mask`
    /// (SHAPES 1), and a bare mark's, its output slot.
    #[inline]
    #[must_use]
    pub fn slot(&self, mask: u16) -> u16 {
        match self {
            Item::Write(w) => w.change.slot(mask),
            Item::Mark(slot) => *slot,
        }
    }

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
/// link thread's frame reader: a write's, a batch's, a deriver's bare
/// mark's or a call's.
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
    /// Fields 14 and 15 of the first item: a write, or a deriver's bare
    /// mark.
    pub item: Item<'a>,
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
        self.guard_as(|r| r.value(keys))
    }

    /// A guard, its `equals` value's bytes read by `value`.
    #[inline]
    fn guard_as(
        &mut self,
        value: impl FnOnce(&mut Reader<'a>) -> Result<&'a [u8], Refused>,
    ) -> Result<Guard<'a>, Refused> {
        let mut r = *self;
        let guard = match r.u8()? {
            GUARD_NONE => Guard::None,
            GUARD_VERSION => Guard::Version(r.position()?),
            GUARD_EQUALS => Guard::Equals(value(&mut r)?),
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

    /// One write of an ask: SHAPES 7.5 fields 14 and 15, field 20 when its
    /// more-flags byte says a ttl follows, and field 16 when it says an op
    /// follows. `keys` is the room the values keep a wide object's keys in
    /// ([`Keys`]).
    ///
    /// # Errors
    /// [`Refused::BadKind`] for a kind byte whose record kind is not 0, for
    /// a more-flags byte other than 0x01, 0x02, 0x03, 0x20 to 0x23 or 0x40,
    /// and for a tie not on an update with no `at`, or on a marked write;
    /// [`Refused::BadTtl`] for a ttl of 0 or past [`TTL_MOST`], or on a
    /// change that is not an update with no `at`;
    /// [`Refused::BadOp`] for an op on a change that is not an update with
    /// no `at`, and a touch on a field path or with a value other than
    /// `undefined`; [`Refused::BadMark`] for a marked room write and
    /// [`Refused::BadRoom`] for one not in its form (the module's page);
    /// [`Refused::MustUnderstand`] for change type 3; and as
    /// [`Reader::change`], [`Reader::guard`] and [`Reader::op`].
    pub fn ask_write(&mut self, keys: &mut Keys) -> Result<Write<'a>, Refused> {
        let mut r = *self;
        let kind = r.u8()?;
        // Change type 3 wins over any other fault in the byte, as in a
        // record (SHAPES 11.11 rule 3): a must-understand code first.
        let ty = Type::from_code(kind)?;
        let more = r.write_head(kind, ty)?;
        let change = r.change(ty, kind & HAS_AT != 0, keys)?;
        let guard = r.guard(keys)?;
        // A plain write has no more flags: one test, and the rest is off its
        // read. The room form's check and the touch's read a few numbers of
        // the change, never its address, so the write is still made in
        // place.
        let (room, ttl, op) = if more == 0 {
            (false, 0, None)
        } else if more == MORE_ROOM {
            let first = change.value().and_then(|v| v.first().copied());
            if !room_form(change.rows().left(), change.path().left(), change.ty(), first, guard == Guard::None) {
                return Err(Refused::BadRoom);
            }
            (true, 0, None)
        } else {
            let (ttl, op) = r.ttl_and_op(more, keys, change.path().left(), change.value())?;
            (false, ttl, op)
        };
        *self = r;
        let tie = more & MORE_TIE != 0;
        Ok(Write { change, guard, marked: kind & HAS_MARK != 0, op, room, ttl, tie, next: &[] })
    }

    /// A write's field 20 and field 16, as its more-flags byte `more`
    /// says, past the room's: the ttl, 0 for none and [`TTL_KEPT`] for a
    /// touch's none, and the op, a touch only on a change of `path` steps
    /// none whose value `value` is `undefined`. Off the plain write's read.
    ///
    /// # Errors
    /// As [`Reader::ttl`] and [`Reader::op`], and [`Refused::BadOp`] for a
    /// touch not in its form.
    #[cold]
    #[inline(never)]
    fn ttl_and_op(
        &mut self,
        more: u8,
        keys: &mut Keys,
        path: u64,
        value: Option<&[u8]>,
    ) -> Result<(u64, Option<Op<'a>>), Refused> {
        let ttl = if more & MORE_TTL != 0 { self.ttl()? } else { 0 };
        let op = if more & MORE_OP != 0 { Some(self.op(keys)?) } else { None };
        // A touch has one form, and a tie is not in it (5.17 pick 1).
        if matches!(op, Some(Op::Touch)) {
            if more & MORE_TIE != 0 || !touch_form(path, value) {
                return Err(Refused::BadOp);
            }
            if ttl == 0 {
                return Ok((TTL_KEPT, op));
            }
        }
        Ok((ttl, op))
    }

    /// A write's field 20, its ttl.
    ///
    /// # Errors
    /// [`Refused::BadTtl`] for 0 or past [`TTL_MOST`], and as
    /// [`Reader::varint`].
    fn ttl(&mut self) -> Result<u64, Refused> {
        let mut r = *self;
        let ttl = r.varint()?;
        if ttl == 0 || ttl > TTL_MOST {
            return Err(Refused::BadTtl);
        }
        *self = r;
        Ok(ttl)
    }

    /// The rest of a write's head after its kind byte `kind` of type `ty`:
    /// the more-flags byte when bit 7 is set. Gives that byte, or 0 when
    /// there is none: [`MORE_OP`], an op follows; [`MORE_ROOM`], a room
    /// write; [`MORE_TTL`], a ttl follows, with [`MORE_OP`] or alone; and
    /// any of those but the room's with [`MORE_TIE`].
    fn write_head(&mut self, kind: u8, ty: Type) -> Result<u8, Refused> {
        if record_kind(kind) != KIND_CHANGE {
            return Err(Refused::BadKind);
        }
        if kind & HAS_MORE == 0 {
            return Ok(0);
        }
        match self.u8()? {
            MORE_OP => {
                if ty != Type::Update || kind & HAS_AT != 0 {
                    return Err(Refused::BadOp);
                }
                Ok(MORE_OP)
            }
            MORE_ROOM => room_head(kind, ty),
            more => more_head(kind, ty, more),
        }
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

    /// One write of an ask, its values read by their structure: for bytes
    /// [`Reader::ask_write`] read strictly before, a step's
    /// writes once its question is read ([`crate::step`]). It gives what
    /// that read gave. The strict read stands apart from this one, so the
    /// read of an ask on the plain write path is as it was.
    pub(crate) fn ask_write_by_structure(&mut self) -> Result<Write<'a>, Refused> {
        let mut r = *self;
        let kind = r.u8()?;
        let ty = Type::from_code(kind)?;
        let more = r.write_head(kind, ty)?;
        let change = r.change_as(ty, kind & HAS_AT != 0, crate::value::Check::Structure)?;
        // An `equals` guard's value is stepped over, with no UTF-8 check and
        // no check for a key named twice; the rest is read as the strict read
        // has it.
        let guard = r.guard_as(Reader::skip_value)?;
        let ttl = if more & MORE_TTL != 0 { r.ttl()? } else { 0 };
        let op = if more & MORE_OP != 0 { Some(r.op_by_structure()?) } else { None };
        // As the strict read has it: a touch with no ttl keeps its row's.
        let ttl = if ttl == 0 && op == Some(Op::Touch) { TTL_KEPT } else { ttl };
        *self = r;
        let (room, tie) = (more == MORE_ROOM, more & MORE_TIE != 0);
        Ok(Write { change, guard, marked: kind & HAS_MARK != 0, op, room, ttl, tie, next: &[] })
    }
}

/// A room write's kind byte `kind` of type `ty`, past its more-flags
/// byte: a room write takes no mark (`srchi-marks.15`), and no `at` and no
/// insert (spec/SURFACE.md 5.9). Off the plain write's read, as
/// [`room_form`] is.
#[cold]
#[inline(never)]
fn room_head(kind: u8, ty: Type) -> Result<u8, Refused> {
    if kind & HAS_MARK != 0 {
        return Err(Refused::BadMark);
    }
    if ty == Type::Insert || kind & HAS_AT != 0 {
        return Err(Refused::BadRoom);
    }
    Ok(MORE_ROOM)
}

/// A more-flags byte `more` past the op's and the room's alone, of a
/// write's kind byte `kind` of type `ty`: a ttl, alone or with an op
/// (spec/SURFACE.md 5.13 pick 8), or a tie, alone or with either or both
/// (5.17). Each on an update with no `at`: a ttl else [`Refused::BadTtl`],
/// an op with a tie [`Refused::BadOp`], as an op alone; a tie alone else,
/// or on a marked write, [`Refused::BadKind`]. Any other byte
/// [`Refused::BadKind`]. Off the plain write's read, as [`room_head`] is.
#[cold]
#[inline(never)]
fn more_head(kind: u8, ty: Type, more: u8) -> Result<u8, Refused> {
    let tie = more & MORE_TIE != 0;
    let rest = more & !MORE_TIE;
    let legal = rest == MORE_TTL || rest == MORE_TTL | MORE_OP || (tie && (rest == 0 || rest == MORE_OP));
    if !legal {
        return Err(Refused::BadKind);
    }
    let update = ty == Type::Update && kind & HAS_AT == 0;
    if rest & MORE_TTL != 0 && !update {
        return Err(Refused::BadTtl);
    }
    if rest == MORE_OP && !update {
        return Err(Refused::BadOp);
    }
    if tie && (!update || kind & HAS_MARK != 0) {
        return Err(Refused::BadKind);
    }
    Ok(more)
}

/// A tied write's stream (spec/SURFACE.md 5.17): one a lease may bind,
/// not 0, the slot leader's own, and with no bit 63, a deriver reader's.
///
/// # Errors
/// [`Refused::BadKind`] for either.
#[cold]
#[inline(never)]
const fn tie_stream(stream: u64) -> Result<(), Refused> {
    if stream == 0 || stream & MARK_STREAM != 0 {
        return Err(Refused::BadKind);
    }
    Ok(())
}

/// Whether a touch's change has its one form (spec/SURFACE.md 5.13 pick
/// 8): a whole row, its value `undefined`. Its head said an update with no
/// `at`, as any op's does. It takes the change's numbers and value, not
/// the change, as [`room_form`] does, so the plain write's read still
/// makes its write in place.
#[cold]
#[inline(never)]
fn touch_form(path: u64, value: Option<&[u8]>) -> bool {
    path == 0 && value == Some(&[UNDEFINED][..])
}

/// Whether a room write's change has a room write's form past its head
/// (spec/SURFACE.md 5.9): its row key of `rows` steps the room's one, a
/// field path of `path` steps none, an update's value (its first byte
/// `first`) an object, and no guard; else the read refuses it
/// [`Refused::BadRoom`]. It takes the change's numbers, not the change,
/// so the plain write's read still makes its write in place.
#[cold]
#[inline(never)]
fn room_form(rows: u64, path: u64, ty: Type, first: Option<u8>, no_guard: bool) -> bool {
    let object = ty != Type::Update || first == Some(crate::value::OBJECT);
    rows == 1 && path == 0 && object && no_guard
}

/// The writes of a batch after its first, `item`, read strictly from `r`:
/// `count` less one, each a write with bit 6 clear, their bytes kept in
/// the first's [`Write::next`] (SHAPES 7.5 field 13 above 1). A tied one
/// needs a `stream` a lease may bind ([`tie_stream`]). Whether any is
/// tied, and the shapes every one fits.
fn batch<'a>(
    r: &mut Reader<'a>,
    item: &mut Item<'a>,
    (count, stream): (u64, u64),
    keys: &mut Keys,
) -> Result<(bool, u8), Refused> {
    let Item::Write(first) = item else { return Err(Refused::BadCount) };
    if first.marked {
        return Err(Refused::BadMark);
    }
    // A batch takes no room write (spec/SURFACE.md 5.9).
    if first.room {
        return Err(Refused::BadRoom);
    }
    // Nor a touch (spec/SURFACE.md 5.13 pick 8).
    if first.op == Some(Op::Touch) {
        return Err(Refused::BadOp);
    }
    let from = *r;
    let (mut tied, mut fits) = (false, Shape::ALL);
    // Each write takes a byte at least, so a count past the bytes left
    // ends in a refusal, never in a long loop.
    for _ in 1..count {
        if r.is_done() {
            return Err(Refused::BadCount);
        }
        let mut probe = *r;
        if record_kind(probe.u8()?) == KIND_MARK {
            return Err(Refused::BadCount);
        }
        let w = r.ask_write(keys)?;
        if w.marked {
            return Err(Refused::BadMark);
        }
        if w.room {
            return Err(Refused::BadRoom);
        }
        if w.op == Some(Op::Touch) {
            return Err(Refused::BadOp);
        }
        if w.tie {
            tie_stream(stream)?;
            tied = true;
        }
        fits &= Shape::of_write(w.change.rows().left(), false);
    }
    first.next = r.since(from);
    Ok((tied, fits))
}

/// An `ASK`'s kind (SHAPES 7.5 field 2), of those slice 1 reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    /// 1: a write.
    Write,
    /// 2: a call.
    Call,
    /// 5: a hint, which asks only for the resource check's answer.
    Hint,
}

impl AskKind {
    /// The kind's code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            AskKind::Write => 1,
            AskKind::Call => 2,
            AskKind::Hint => 5,
        }
    }
}

/// `ASK`'s flag bit 0: the resource check (field 4) follows field 3.
pub const HAS_CHECK: u8 = 1;

/// An ask's resource check (SHAPES 7.5 field 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Check<'a> {
    /// The resource's name.
    pub name: &'a str,
    /// The protocol version the asker speaks.
    pub version: u8,
    /// The home group's incarnation the asker knows: 0 on a first contact.
    pub incarnation: u64,
}

/// Appends a check (field 4).
pub(crate) fn put_check(out: &mut Vec<u8>, c: &Check<'_>) {
    put_text(out, c.name);
    out.push(c.version);
    put_varint(out, c.incarnation);
}

impl<'a> Reader<'a> {
    /// Field 4, where `flags` say that there is one.
    pub(crate) fn check(&mut self, flags: u8) -> Result<Option<Check<'a>>, Refused> {
        if flags & HAS_CHECK == 0 {
            return Ok(None);
        }
        let name = self.text()?;
        let version = self.u8()?;
        Ok(Some(Check { name, version, incarnation: self.varint()? }))
    }
}

/// A call's method and argument (SHAPES 7.5 field 18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call<'a> {
    /// The method's name.
    pub method: &'a str,
    /// The argument: a value's bytes, read strictly.
    pub arg: &'a [u8],
}

/// Fields 1 to 13 and 19 of an `ASK`, to write: [`begin_ask`] takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskHead<'a> {
    /// Field 1: this link's count of its asks.
    pub ask: u64,
    /// Field 2.
    pub kind: AskKind,
    /// Field 3.
    pub resource: [u8; 16],
    /// Field 4, with flag bit 0.
    pub check: Option<Check<'a>>,
    /// Field 5.
    pub stream: u64,
    /// Field 6.
    pub number: u64,
    /// Field 7.
    pub floor: u64,
    /// Field 8.
    pub copy: u64,
    /// Field 19, after field 8: the call id, the writer's count of its
    /// attempts under field 5's id, from 1; 0 on a hint.
    pub call_id: u64,
    /// Field 9: milliseconds.
    pub time_left: u64,
    /// Field 10.
    pub before: u64,
    /// Field 11.
    pub stage: u8,
    /// Field 12: a key's two lists, as [`crate::change::put_key`] writes
    /// them; a write's, a hint's and a root call's are two counts of 0.
    pub path: &'a [u8],
    /// Field 13.
    pub count: u64,
}

/// The two lists of a key with no step: a write's, a hint's and a root
/// call's path (SHAPES 7.5 field 12).
pub const NO_PATH: &[u8] = &[0, 0];

/// Begins an `ASK` message (SHAPES 7.5) and appends fields 1 to 13 and 19,
/// in the order 1 to 8, 19, then 9 to 13; gives
/// where the message starts. The caller then appends each write
/// ([`put_ask_write`], [`put_ask_marked_write`], [`put_ask_mark`]) and a
/// call's method and argument ([`put_call`]), then ends the message with
/// [`crate::frame::end_message`]. It writes what it is given; the read is
/// the check.
pub fn begin_ask(out: &mut Vec<u8>, h: &AskHead<'_>) -> u64 {
    let flags = if h.check.is_some() { HAS_CHECK } else { 0 };
    let at = crate::frame::begin_message(out, crate::frame::ASK, flags);
    put_varint(out, h.ask);
    out.push(h.kind.code());
    out.extend_from_slice(&h.resource);
    if let Some(c) = &h.check {
        put_check(out, c);
    }
    crate::num::put_u64(out, h.stream);
    put_varint(out, h.number);
    put_varint(out, h.floor);
    put_varint(out, h.copy);
    put_varint(out, h.call_id);
    put_varint(out, h.time_left);
    put_varint(out, h.before);
    out.push(h.stage);
    out.extend_from_slice(h.path);
    put_varint(out, h.count);
    at
}

/// Whether a write read gave a ttl, field 20: a touch with none reads as
/// [`TTL_KEPT`], which it never sends.
const fn given_ttl(w: &Write<'_>) -> bool {
    w.ttl != 0 && w.ttl != TTL_KEPT
}

/// Appends an item as it was read: a write's kind byte, its change's bytes
/// as they stand, its guard and its op, then a batch's later writes
/// ([`Write::next`]); or a bare mark. So an ask read can be written again,
/// or passed on, without its change being built again.
pub fn put_item(out: &mut Vec<u8>, item: &Item<'_>) {
    match item {
        Item::Write(w) => {
            let more = if w.op.is_some() { MORE_OP } else { 0 }
                | if w.room { MORE_ROOM } else { 0 }
                | if w.tie { MORE_TIE } else { 0 }
                | if given_ttl(w) { MORE_TTL } else { 0 };
            put_kind(out, w.change.ty(), w.change.at().is_some(), w.marked, more);
            out.extend_from_slice(w.change.bytes());
            put_guard(out, w.guard);
            // The ttl, after the guard and before the op.
            if given_ttl(w) {
                put_varint(out, w.ttl);
            }
            if let Some(op) = w.op {
                put_op(out, op);
            }
            // A batch's later writes, as read: a forward of the ask keeps
            // them (spec/SURFACE.md 5.8 pick 1).
            out.extend_from_slice(w.next);
        }
        Item::Mark(slot) => put_ask_mark(out, *slot),
    }
}

/// Appends a call's method and argument (SHAPES 7.5 field 18): the
/// method's name, then the argument's value bytes as they stand.
pub fn put_call(out: &mut Vec<u8>, method: &str, arg: &[u8]) {
    put_text(out, method);
    out.extend_from_slice(arg);
}

/// An `ASK`, read strictly (SHAPES 7.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask<'a> {
    /// Field 1.
    pub ask: u64,
    /// Field 2.
    pub kind: AskKind,
    /// Field 3.
    pub resource: [u8; 16],
    /// Field 4, when flag bit 0 is set.
    pub check: Option<Check<'a>>,
    /// Field 5.
    pub stream: u64,
    /// Field 6.
    pub number: u64,
    /// Field 7.
    pub floor: u64,
    /// Field 8.
    pub copy: u64,
    /// Field 19, read after field 8: the call id; 0 on a hint alone.
    pub call_id: u64,
    /// Field 9, milliseconds.
    pub time_left: u64,
    /// Field 10.
    pub before: u64,
    /// Field 11.
    pub stage: u8,
    /// Field 12: the row key's list.
    pub rows: crate::change::Steps<'a>,
    /// Field 12: the field path's list.
    pub path: crate::change::Steps<'a>,
    /// Field 13.
    pub count: u64,
    /// Fields 14 and 15 of a write's one item: a write, or a deriver's
    /// bare mark.
    pub item: Option<Item<'a>>,
    /// Whether any write of the ask is tied to its session (more-flags bit
    /// 1, spec/SURFACE.md 5.17), its first or a later one of a batch: the
    /// door's one look before it asks whether the session is known.
    pub tied: bool,
    /// The shapes whose rows every key of the ask can name, shape `s` as
    /// bit `s` ([`Shape`]): the door's one look at how many steps they have
    /// (`resource-shape.1`).
    pub fits: u8,
    /// Field 18, for a call.
    pub call: Option<Call<'a>>,
}

impl<'a> Ask<'a> {
    /// The parts the judge reads, for a write: its item a write or a
    /// deriver's bare mark; `None` for a call and a hint.
    #[must_use]
    pub const fn parts(&self) -> Option<AskParts<'a>> {
        match self.item {
            Some(item) => Some(AskParts {
                stream: self.stream,
                number: self.number,
                floor: self.floor,
                copy: self.copy,
                before: self.before,
                count: self.count,
                item,
            }),
            None => None,
        }
    }
}

/// The highest answer stage SHAPES 11.6 names: 2, `replicated`.
pub const STAGE_MAX: u8 = 2;

/// Reads an `ASK`'s body (SHAPES 7.5), `flags` as the frame's walk gave
/// them, in its one legal form: fields 1 to 3, 4 with flag bit 0, 5 to 8,
/// 19, 9 to 13, then a write's one item, or a call's method and argument.
/// `keys` is the room the values keep a wide object's keys in ([`Keys`]).
///
/// The form, by kind: a write has a count of 1, no path, and its item, a
/// write or a bare mark, whose bit 6 must agree with the stream's bit 63
/// ([`check_mark`]); or, a batch (spec/SURFACE.md 5.8 pick 1), a count of
/// 2 or more and as many writes, none marked and none a bare mark, the
/// first given as the item and the others' bytes in its [`Write::next`]; a
/// call has a count of 0 and its method and argument, and a root call (no
/// row key) has 0 in fields 6, 7 and 10; a hint carries the resource
/// check, in field 3 the id its table had when the client knows one, and
/// fields 6, 7, 10, 13 and 19 and its path are 0. A write's
/// and a call's call id (field 19) is a count from 1, so 0 there names no
/// attempt (V5-49 item 2). Every kind has stage 0 in field 11: stages 1
/// and 2 are named but not built, and until they are they do not decode
/// (SHAPES 11.6).
///
/// # Errors
/// [`Refused::BadCode`] for a kind other than 1, 2 or 5, or a stage past
/// 2; [`Refused::NotZero`] for stage 1 or 2, not built yet;
/// [`Refused::BadFlags`] for a hint without its check;
/// [`Refused::BadCount`] for a count that does not fit the kind, or a call
/// id of 0 on a write or a call, and for a batch with a bare mark or with
/// fewer writes than its count;
/// [`Refused::NotZero`] for a field above that must be 0;
/// [`Refused::EmptyKey`] for a path with field steps and no row key;
/// [`Refused::BadKind`] for a tied write in stream 0 or of a stream with
/// bit 63 (spec/SURFACE.md 5.17), before its mark is checked;
/// [`Refused::BadMark`] as [`check_mark`], and for a marked write in a
/// batch (`srchi-marks.15`: a batch takes no mark); [`Refused::Trailing`] for bytes
/// after the last field; and as the readers of each field.
pub fn ask<'a>(flags: u8, body: &'a [u8], keys: &mut Keys) -> Result<Ask<'a>, Refused> {
    let mut r = Reader::new(body);
    let ask = r.varint()?;
    let kind = match r.u8()? {
        1 => AskKind::Write,
        2 => AskKind::Call,
        5 => AskKind::Hint,
        _ => return Err(Refused::BadCode),
    };
    let resource = r.take16()?;
    let check = r.check(flags)?;
    let stream = r.u64()?;
    let number = r.varint()?;
    let floor = r.varint()?;
    let copy = r.varint()?;
    let call_id = r.varint()?;
    let time_left = r.varint()?;
    let before = r.varint()?;
    let stage = r.u8()?;
    if stage > STAGE_MAX {
        return Err(Refused::BadCode);
    }
    // Stages 1 and 2 are named but not built: until they are, field 11 is
    // 0 and they do not decode (SHAPES 11.6).
    if stage != 0 {
        return Err(Refused::NotZero);
    }
    let rows = r.steps()?;
    let path = r.steps()?;
    let count = r.varint()?;
    let no_path = rows.left() == 0 && path.left() == 0;
    let (mut tied, mut fits) = (false, Shape::ALL);
    let (item, call) = match kind {
        AskKind::Write => {
            if count == 0 || call_id == 0 {
                return Err(Refused::BadCount);
            }
            if !no_path {
                return Err(Refused::NotZero);
            }
            let mut item = r.ask_item(keys)?;
            tied = matches!(item, Item::Write(Write { tie: true, .. }));
            if tied {
                tie_stream(stream)?;
            }
            check_mark(stream, item.marked())?;
            if let Item::Write(w) = &item {
                fits = Shape::of_write(w.change.rows().left(), w.room);
            }
            if count > 1 {
                let more = batch(&mut r, &mut item, (count, stream), keys)?;
                (tied, fits) = (tied | more.0, fits & more.1);
            }
            (Some(item), None)
        }
        AskKind::Call => {
            if count != 0 || call_id == 0 {
                return Err(Refused::BadCount);
            }
            if rows.left() == 0 && path.left() != 0 {
                return Err(Refused::EmptyKey);
            }
            if rows.left() == 0 && (number != 0 || floor != 0 || before != 0) {
                return Err(Refused::NotZero);
            }
            fits = Shape::of_call(rows.left());
            let method = r.text()?;
            let arg = r.value(keys)?;
            (None, Some(Call { method, arg }))
        }
        AskKind::Hint => {
            if check.is_none() {
                return Err(Refused::BadFlags);
            }
            if count != 0 {
                return Err(Refused::BadCount);
            }
            if number != 0 || floor != 0 || before != 0 || call_id != 0 || !no_path {
                return Err(Refused::NotZero);
            }
            (None, None)
        }
    };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Ask {
        ask,
        kind,
        resource,
        check,
        stream,
        number,
        floor,
        copy,
        call_id,
        time_left,
        before,
        stage,
        rows,
        path,
        count,
        item,
        tied,
        fits,
        call,
    })
}
