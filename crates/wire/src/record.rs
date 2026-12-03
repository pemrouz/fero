//! A record in the log (SHAPES 5.2): one write, or one fact about a
//! writer's stream, inside a batch.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | length | `varint`: the bytes of the rest of the record |
//! | 2 | kind | `u8`: bits 0 to 1 the change's type, bits 2 to 4 the record kind, bit 5 `at` follows, bit 6 a mark follows, bit 7 more flags follow |
//! | 3 | more flags | `u8`s, when bit 7 is set: each byte's bit 7 says one more follows |
//! | 4 | slot sequence | `varint` |
//! | 5 | stream | `u64` |
//! | 6 | number | `varint` |
//! | 7 | floor | `varint` |
//! | 8 to 10 | mark | when bit 6 is set: the reader's name as `text`, the source slot as `u16`, the place as `varint` |
//! | 11 | the change | as SHAPES 5.1; for an outcome, its key with no field-path step, then the outcome |
//! | 12 to 15 | the tail | the rest, up to the length: the more flags' fields, and what a newer writer adds |
//!
//! Fields 1, 2 and 4 are in every record (and 3 when bit 7 says so), so a
//! reader steps over a kind it may skip and still has its slot sequence
//! (SHAPES 11.11 rule 2). Fields 5 to 7 are in every record of kinds 0 to 2.
//!
//! **The kinds** (SHAPES 11.3). 0 a data change; 1 an outcome with no
//! change, which is its key, then 1 a resent attempt's refusal and its code,
//! 2 a remove of nothing, or 3 a call taken; 2 a bare mark, which has a mark
//! and no change. 5 and 6 may be skipped: the read gives
//! [`Body::Skipped`]. 3 (an expiry, slice 4), 4 (a system record, whose
//! bodies are not drawn yet: SHAPES question 13) and 7 must be understood,
//! and this reader does not read them yet: [`Refused::MustUnderstand`].
//! So is change type 3, the one free code, in a record of any kind.
//!
//! **The writers** put a record into an open batch's buffer, in place: the
//! length first, worked out from the parts' sizes, then each field once.
//! They take the change as a strict read gave it, so its bytes are copied
//! once, whole, from the ask (the kernel's design, 5.5, CP2). They allocate
//! nothing beyond the buffer they are given. They write no mark and no more
//! flags: marks are written from stage M of the kernel's design, when the
//! deriver's marks are built, and slice 1 sets no more flags.
//!
//! **The read** is strict and in place: each part is a slice of the bytes
//! read. Beyond what every read refuses, it refuses by name the bits of a
//! kind byte that do not fit together ([`Refused::BadKind`]), a last more
//! flags byte of 0 ([`Refused::EmptyFlags`]), a mark's slot past 4,095
//! ([`Refused::BadSlot`]), a bad outcome ([`Refused::BadOutcome`]), and a
//! field that runs past the record's length ([`Refused::PastEnd`]). The
//! bytes after the fields it knows, up to the length, are given as the
//! tail, and stepped over (SHAPES 11.11 rule 1): in slice 1 no writer sets
//! a more flag, so no field 12 to 14 is read.

use alloc::vec::Vec;

use crate::change::{Change, Steps, Type};
use crate::num::{len64, put_u64, put_varint, varint_len, Reader};
use crate::slot::SLOTS;
use crate::value::{Check, Keys};
use crate::Refused;

/// Record kind 0: a data change.
pub const KIND_CHANGE: u8 = 0;
/// Record kind 1: an outcome with no change.
pub const KIND_OUTCOME: u8 = 1;
/// Record kind 2: a bare mark.
pub const KIND_MARK: u8 = 2;

/// Kind byte bit 5: `at` follows in the change.
pub const HAS_AT: u8 = 1 << 5;
/// Kind byte bit 6: a mark follows the numbers.
pub const HAS_MARK: u8 = 1 << 6;
/// Kind byte bit 7: more flags follow the kind byte.
pub const HAS_MORE: u8 = 1 << 7;

/// The change's type: bits 0 to 1 of a kind byte.
const TYPE_BITS: u8 = 0b11;

/// Outcome 1: a resent attempt's refusal, then its refusal code.
const OUTCOME_REFUSAL: u8 = 1;
/// Outcome 2: a remove of nothing.
const OUTCOME_NOTHING: u8 = 2;
/// Outcome 3: a call taken.
const OUTCOME_CALL_TAKEN: u8 = 3;

/// The record kind of a kind byte: bits 2 to 4.
#[inline]
#[must_use]
pub const fn record_kind(kind: u8) -> u8 {
    (kind >> 2) & 0b111
}

/// A record's stream fields (SHAPES 5.2 fields 5 to 7): the writer's
/// stream, the record's number in it, and the writer's floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// Field 5, a `u64`.
    pub stream: u64,
    /// Field 6.
    pub number: u64,
    /// Field 7.
    pub floor: u64,
}

/// What an outcome record says (SHAPES 5.2 field 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 1: a resent attempt's refusal, with its refusal code (SHAPES 11.7),
    /// never 0, which means done.
    Refusal(u8),
    /// 2: a remove of nothing.
    Nothing,
    /// 3: a call taken.
    CallTaken,
}

impl Outcome {
    /// How many bytes the outcome takes: 2 for a refusal, else 1.
    #[inline]
    const fn len(self) -> u64 {
        match self {
            Outcome::Refusal(_) => 2,
            Outcome::Nothing | Outcome::CallTaken => 1,
        }
    }
}

/// A mark (SHAPES 5.2 fields 8 to 10): a deriver's "this came from source
/// record e".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark<'a> {
    /// Field 8: the deriver's or consumer's name.
    pub reader: &'a str,
    /// Field 9: the slot of the source record, below 4,096.
    pub slot: u16,
    /// Field 10: the source record's sequence × 256 + the write's number
    /// within it.
    pub place: u64,
}

/// What a record holds, by its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    /// Kind 0: a data change.
    Change {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Fields 8 to 10, when bit 6 is set.
        mark: Option<Mark<'a>>,
        /// Field 11.
        change: Change<'a>,
    },
    /// Kind 1: an outcome with no change.
    Outcome {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Fields 8 to 10, when bit 6 is set.
        mark: Option<Mark<'a>>,
        /// Field 11's key: the row's steps. Its field path has none.
        row: Steps<'a>,
        /// What happened.
        outcome: Outcome,
    },
    /// Kind 2: a bare mark, with no change.
    Mark {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Fields 8 to 10.
        mark: Mark<'a>,
    },
    /// Kind 5 or 6, which a reader may skip: only fields 1 to 4 are read,
    /// and the rest is the tail.
    Skipped {
        /// The record kind.
        kind: u8,
    },
}

/// A record, read strictly, in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Field 4: the slot's sequence.
    pub seq: u64,
    /// Field 3: the more-flags bytes; empty when bit 7 is clear.
    pub more: &'a [u8],
    /// What the record holds.
    pub body: Body<'a>,
    /// The bytes after the fields this reader knows, up to the length:
    /// fields 12 to 15, stepped over.
    pub tail: &'a [u8],
    /// The whole record's bytes, its length first.
    pub bytes: &'a [u8],
}

/// Appends fields 1, 2 and 4 to 7: the length of a record whose fields after
/// them take `rest` bytes, then the kind byte and the numbers.
fn put_head(out: &mut Vec<u8>, kind: u8, seq: u64, n: &Numbers, rest: u64) {
    let len =
        1 + u64::from(varint_len(seq)) + 8 + u64::from(varint_len(n.number)) + u64::from(varint_len(n.floor)) + rest;
    put_varint(out, len);
    out.push(kind);
    put_varint(out, seq);
    put_u64(out, n.stream);
    put_varint(out, n.number);
    put_varint(out, n.floor);
}

/// Appends a record of a data change (kind 0) to an open batch's buffer:
/// slot sequence `seq`, the numbers `n`, and `change`, whose bytes it copies
/// whole. It allocates nothing beyond `out`.
pub fn put_change_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>) {
    let at = if change.at().is_some() { HAS_AT } else { 0 };
    let kind = change.ty().code() | (KIND_CHANGE << 2) | at;
    let bytes = change.bytes();
    put_head(out, kind, seq, n, len64(bytes));
    out.extend_from_slice(bytes);
}

/// Appends an outcome's field 11 (SHAPES 5.2): the row's steps, as a list
/// read strictly gave them, a field path of no steps, then the outcome.
pub fn put_outcome(out: &mut Vec<u8>, row: &Steps<'_>, outcome: Outcome) {
    out.extend_from_slice(row.bytes());
    put_varint(out, 0);
    match outcome {
        Outcome::Refusal(code) => {
            out.push(OUTCOME_REFUSAL);
            out.push(code);
        }
        Outcome::Nothing => out.push(OUTCOME_NOTHING),
        Outcome::CallTaken => out.push(OUTCOME_CALL_TAKEN),
    }
}

/// Appends a record of an outcome with no change (kind 1) to an open
/// batch's buffer: slot sequence `seq`, the numbers `n`, the row `row` (a
/// change's [`Change::rows`]: the key keeps no field path) and `outcome`.
/// It allocates nothing beyond `out`.
pub fn put_outcome_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, row: &Steps<'_>, outcome: Outcome) {
    let rest = len64(row.bytes()) + 1 + outcome.len();
    put_head(out, KIND_OUTCOME << 2, seq, n, rest);
    put_outcome(out, row, outcome);
}

impl<'a> Reader<'a> {
    /// More-flags bytes: one, and one more for each byte whose bit 7 is set.
    ///
    /// # Errors
    /// [`Refused::EmptyFlags`] when the last byte is 0, and
    /// [`Refused::PastEnd`] when the bytes end first.
    fn more_flags(&mut self) -> Result<&'a [u8], Refused> {
        let mut r = *self;
        loop {
            let b = r.u8()?;
            if b & HAS_MORE == 0 {
                if b == 0 {
                    return Err(Refused::EmptyFlags);
                }
                break;
            }
        }
        let flags = r.since(*self);
        *self = r;
        Ok(flags)
    }

    /// A mark: SHAPES 5.2 fields 8 to 10.
    ///
    /// # Errors
    /// [`Refused::BadSlot`] for a slot of 4,096 or more, and as
    /// [`Reader::text`], [`Reader::u16`] and [`Reader::varint`] for its
    /// fields.
    pub fn mark(&mut self) -> Result<Mark<'a>, Refused> {
        let mut r = *self;
        let reader = r.text()?;
        let slot = r.u16()?;
        if slot >= SLOTS {
            return Err(Refused::BadSlot);
        }
        let place = r.varint()?;
        *self = r;
        Ok(Mark { reader, slot, place })
    }

    /// An outcome's field 11: its key, whose field path has no step, then
    /// the outcome.
    ///
    /// # Errors
    /// [`Refused::BadOutcome`] for a field-path step, an outcome other than
    /// 1 to 3 or a refusal code of 0, and as [`Reader::key`].
    pub fn outcome(&mut self) -> Result<(Steps<'a>, Outcome), Refused> {
        let mut r = *self;
        let (row, path) = r.key()?;
        if path.left() != 0 {
            return Err(Refused::BadOutcome);
        }
        let outcome = match r.u8()? {
            OUTCOME_REFUSAL => match r.u8()? {
                0 => return Err(Refused::BadOutcome),
                code => Outcome::Refusal(code),
            },
            OUTCOME_NOTHING => Outcome::Nothing,
            OUTCOME_CALL_TAKEN => Outcome::CallTaken,
            _ => return Err(Refused::BadOutcome),
        };
        *self = r;
        Ok((row, outcome))
    }

    /// Fields 5 to 7.
    fn numbers(&mut self) -> Result<Numbers, Refused> {
        let mut r = *self;
        let n = Numbers { stream: r.u64()?, number: r.varint()?, floor: r.varint()? };
        *self = r;
        Ok(n)
    }

    /// One record, read strictly, in place.
    ///
    /// # Errors
    /// [`Refused::MustUnderstand`] for change type 3, in a record of any
    /// kind (SHAPES 11.11 rule 3 names no kind), and for record kinds 3, 4
    /// and 7; [`Refused::BadKind`] for an outcome or a bare mark with a
    /// change type or `at`, and a bare mark with no mark;
    /// [`Refused::EmptyFlags`], [`Refused::BadSlot`] and
    /// [`Refused::BadOutcome`] as above; [`Refused::PastEnd`] for a field
    /// that runs past the record's length or bytes that end before it; and
    /// as [`Reader::change`] for the change. A refused read leaves the
    /// reader where it was. `keys` is the room the change's value keeps a
    /// wide object's keys in ([`Keys`]).
    #[inline]
    pub fn record(&mut self, keys: &mut Keys) -> Result<Record<'a>, Refused> {
        self.record_as(Check::Strict(keys))
    }

    /// One record, its change's value read as `check` says: strictly, or by
    /// its structure for bytes read strictly before (a batch's walk). Every
    /// other field is read as [`Reader::record`] reads it.
    pub(crate) fn record_as(&mut self, check: Check<'_>) -> Result<Record<'a>, Refused> {
        let mut outer = *self;
        let len = outer.varint()?;
        let mut r = Reader::new(outer.take(len)?);
        let kind = r.u8()?;
        let ty = Type::from_code(kind)?;
        let code = record_kind(kind);
        match code {
            KIND_CHANGE | 5 | 6 => {}
            KIND_OUTCOME | KIND_MARK => {
                if kind & (TYPE_BITS | HAS_AT) != 0 || (code == KIND_MARK && kind & HAS_MARK == 0) {
                    return Err(Refused::BadKind);
                }
            }
            _ => return Err(Refused::MustUnderstand),
        }
        let more = if kind & HAS_MORE != 0 { r.more_flags()? } else { &[] };
        let seq = r.varint()?;
        let body = if code == KIND_CHANGE || code == KIND_OUTCOME || code == KIND_MARK {
            let numbers = r.numbers()?;
            let mark = if kind & HAS_MARK != 0 { Some(r.mark()?) } else { None };
            match (code, mark) {
                (KIND_CHANGE, _) => Body::Change { numbers, mark, change: r.change_as(ty, kind & HAS_AT != 0, check)? },
                (KIND_OUTCOME, _) => {
                    let (row, outcome) = r.outcome()?;
                    Body::Outcome { numbers, mark, row, outcome }
                }
                (_, Some(mark)) => Body::Mark { numbers, mark },
                // Refused above already: a bare mark with no mark.
                (_, None) => return Err(Refused::BadKind),
            }
        } else {
            Body::Skipped { kind: code }
        };
        let bytes = outer.since(*self);
        *self = outer;
        Ok(Record { seq, more, body, tail: r.rest(), bytes })
    }
}
