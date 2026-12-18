//! A change (SHAPES 5.1): what one write does to one row. It is `data`'s
//! change record without its `move` type, and the same bytes ride in an ask
//! (SHAPES 7.5 field 14) and in a record (5.2 field 11), so the leader
//! copies them once (the kernel's design, 5.5, CP2).
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | type | not here: bits 0 to 1 of the kind byte before the change (0 update, 1 insert, 2 remove) |
//! | 2 | key | two lists: a `varint` count of the row key's steps, those steps; a `varint` count of the field path's steps, those steps |
//! | 3 | at | one step, when the kind byte's bit 5 says so |
//! | 4 | value | as SHAPES 4; absent on a remove |
//!
//! A step is a `u8` tag, then its payload: tag 1 a `text`, tag 2 a number as
//! a `varint`. The first list says where the row's key ends (SHAPES question
//! 34; the kernel's design, 3.3): the partition, then the row at depth 2,
//! or the row alone at depth 1. The second list is the path inside the row,
//! empty for the whole row.
//!
//! **What a strict read refuses** (SHAPES 5.1, "What a key's steps may
//! hold"), by name, leaving the reader where it was:
//! - a step tag other than 1 or 2 ([`Refused::BadStep`]);
//! - a number step at or past 2^53 ([`Refused::StepTooBig`]), in either
//!   list and in `at`. A JavaScript client reads a number step as a
//!   JavaScript number, exact only below 2^53, so a larger one could name
//!   another field, another row or another slot there than here;
//! - a row key with no step ([`Refused::EmptyKey`]): every change names a
//!   row, its partition first (`record-key.1`);
//! - change type 3 ([`Refused::MustUnderstand`]), the one free code, which
//!   a reader must understand (SHAPES 11.3); it is read from the kind byte
//!   by whoever holds it, with [`Type::from_code`];
//! - as every read does, a `varint` longer than its shortest form, a text
//!   that is not UTF-8, bytes that end too soon, and a value SHAPES 4 makes
//!   illegal.
//!
//! A [`Change`] is made only by the strict read, so its bytes are canonical
//! and a record can take them whole. Its parts are slices of the bytes read:
//! the read copies nothing.

use alloc::vec::Vec;

use crate::num::{len64, put_varint, Reader};
use crate::slot::slot_of;
use crate::text::put_text;
use crate::value::{Check, Keys};
use crate::Refused;

pub use crate::edit::Step;

/// Step tag 1: a `text`.
pub const STEP_TEXT: u8 = 1;
/// Step tag 2: a number, as a `varint`.
pub const STEP_NUMBER: u8 = 2;

/// The largest number a step holds: 2^53 - 1, the largest whole number a
/// JavaScript number holds exactly (`Number.MAX_SAFE_INTEGER`).
pub const STEP_MAX: u64 = (1 << 53) - 1;

/// A change's type (SHAPES 5.1 field 1): bits 0 to 1 of a kind byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Code 0: set the value at the key.
    Update,
    /// Code 1: an insert, with `at` for an ordered one.
    Insert,
    /// Code 2: remove what the key names. It carries no value.
    Remove,
}

impl Type {
    /// The type's code, 0 to 2.
    #[inline]
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Type::Update => 0,
            Type::Insert => 1,
            Type::Remove => 2,
        }
    }

    /// The type of a code: the low two bits of a kind byte.
    ///
    /// # Errors
    /// [`Refused::MustUnderstand`] for 3, the one free code, which a reader
    /// must understand and no reader knows yet.
    #[inline]
    pub const fn from_code(code: u8) -> Result<Type, Refused> {
        match code & 0b11 {
            0 => Ok(Type::Update),
            1 => Ok(Type::Insert),
            2 => Ok(Type::Remove),
            _ => Err(Refused::MustUnderstand),
        }
    }
}

/// Appends one step: its tag, then a `text` or a `varint`.
#[inline]
pub fn put_step(out: &mut Vec<u8>, step: Step<'_>) {
    match step {
        Step::Text(s) => {
            out.push(STEP_TEXT);
            put_text(out, s);
        }
        Step::Number(n) => {
            out.push(STEP_NUMBER);
            put_varint(out, n);
        }
    }
}

/// Appends one list of steps: its count, then each step.
#[inline]
pub fn put_steps(out: &mut Vec<u8>, steps: &[Step<'_>]) {
    put_varint(out, len64(steps));
    for &step in steps {
        put_step(out, step);
    }
}

/// Appends a key: the row key's steps, then the field path's.
#[inline]
pub fn put_key(out: &mut Vec<u8>, rows: &[Step<'_>], path: &[Step<'_>]) {
    put_steps(out, rows);
    put_steps(out, path);
}

/// Appends a change's bytes (SHAPES 5.1 fields 2 to 4): the key, `at` when
/// there is one, and the value's bytes when there are some. The type and
/// whether `at` is there go in the kind byte, which the caller writes.
///
/// It writes what it is given, legal or not; the strict read is the check.
pub fn put_change(out: &mut Vec<u8>, rows: &[Step<'_>], path: &[Step<'_>], at: Option<Step<'_>>, value: Option<&[u8]>) {
    put_key(out, rows, path);
    if let Some(at) = at {
        put_step(out, at);
    }
    if let Some(v) = value {
        out.extend_from_slice(v);
    }
}

/// One list of a key's steps, read strictly, as a walk over its steps.
/// It is made only by [`Reader::steps`], so every step in it reads.
#[derive(Clone, Copy, Debug)]
pub struct Steps<'a> {
    left: u64,
    r: Reader<'a>,
    bytes: &'a [u8],
}

/// Two lists are equal when they hold the same bytes and the same steps are
/// left to walk. The walk's reader holds the list's own bytes only, so what
/// follows a list in the bytes it was read from does not count.
impl PartialEq for Steps<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.left == other.left && self.bytes == other.bytes && self.r.rest() == other.r.rest()
    }
}

impl Eq for Steps<'_> {}

impl<'a> Steps<'a> {
    /// How many steps are left to walk: all of them, for a list not walked.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The whole list's bytes, its count first, as it was read.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The payload of the next step, with no tag and no length: a text's
    /// UTF-8 or a number's `varint`. For the first step of a row key, the
    /// partition, it is what the slot's hash reads (SHAPES 2).
    #[must_use]
    pub fn payload(&self) -> Option<&'a [u8]> {
        if self.left == 0 {
            return None;
        }
        let mut r = self.r;
        match r.u8().ok()? {
            STEP_TEXT => r.bytes().ok(),
            _ => {
                let start = r;
                r.varint().ok()?;
                Some(r.since(start))
            }
        }
    }

    /// The slot of the next step's payload, `mask` as in
    /// [`crate::slot::slot_of`]. For a row key's list, not walked, it is the
    /// partition's slot.
    #[inline]
    #[must_use]
    pub fn slot(&self, mask: u16) -> Option<u16> {
        self.payload().map(|p| slot_of(p, mask))
    }
}

impl<'a> Iterator for Steps<'a> {
    type Item = Step<'a>;

    fn next(&mut self) -> Option<Step<'a>> {
        if self.left == 0 {
            return None;
        }
        // The list was read strictly, so this read gives a step. Were it
        // ever to fail, the walk ends; it never panics.
        let mut r = self.r;
        match r.step() {
            Ok(step) => {
                self.r = r;
                self.left -= 1;
                Some(step)
            }
            Err(_) => {
                self.left = 0;
                None
            }
        }
    }
}

/// A change, read strictly: its type and its parts, each a slice of the
/// bytes read. It is made only by [`Reader::change`], so its bytes are
/// canonical and a record can take them whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change<'a> {
    ty: Type,
    rows: Steps<'a>,
    path: Steps<'a>,
    at: Option<Step<'a>>,
    value: Option<&'a [u8]>,
    /// The value tags the value holds at any depth, tag `t` as bit `t`,
    /// from the read's own walk; none on a remove.
    tags: u16,
    bytes: &'a [u8],
}

impl<'a> Change<'a> {
    /// The type, from the kind byte the change was read with.
    #[inline]
    #[must_use]
    pub const fn ty(&self) -> Type {
        self.ty
    }

    /// The row key's steps: the partition first. Never empty.
    #[inline]
    #[must_use]
    pub const fn rows(&self) -> Steps<'a> {
        self.rows
    }

    /// The field path's steps: empty for the whole row.
    #[inline]
    #[must_use]
    pub const fn path(&self) -> Steps<'a> {
        self.path
    }

    /// The place of an ordered insert, when the kind byte said one follows.
    #[inline]
    #[must_use]
    pub const fn at(&self) -> Option<Step<'a>> {
        self.at
    }

    /// The new value's bytes; `None` on a remove.
    #[inline]
    #[must_use]
    pub const fn value(&self) -> Option<&'a [u8]> {
        self.value
    }

    /// Whether the new value holds value tag `tag` (SHAPES 4) at any depth,
    /// its own tag among them: an array or bytes inside an object, say.
    /// The read that made the change found it as it walked the value, so
    /// asking costs no second walk. False on a remove, and for a tag past
    /// 15.
    #[inline]
    #[must_use]
    pub const fn holds(&self, tag: u8) -> bool {
        tag < 16 && self.tags & (1 << tag) != 0
    }

    /// The change's bytes, SHAPES 5.1 fields 2 to 4, as read: what a record
    /// takes whole.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The partition's slot, `mask` as in [`crate::slot::slot_of`]. The row
    /// key is never empty, so it always has one.
    #[inline]
    #[must_use]
    pub fn slot(&self, mask: u16) -> u16 {
        self.rows.slot(mask).unwrap_or_default()
    }
}

impl<'a> Reader<'a> {
    /// One step of a key.
    ///
    /// # Errors
    /// [`Refused::BadStep`] for a tag other than 1 or 2,
    /// [`Refused::StepTooBig`] for a number at or past 2^53, and as
    /// [`Reader::text`] and [`Reader::varint`] for the payload.
    pub fn step(&mut self) -> Result<Step<'a>, Refused> {
        let mut r = *self;
        let step = match r.u8()? {
            STEP_TEXT => Step::Text(r.text()?),
            STEP_NUMBER => {
                let n = r.varint()?;
                if n > STEP_MAX {
                    return Err(Refused::StepTooBig);
                }
                Step::Number(n)
            }
            _ => return Err(Refused::BadStep),
        };
        *self = r;
        Ok(step)
    }

    /// One step of a key, read and refused as [`Reader::step`] reads and
    /// refuses, with nothing made of it: no `str` for a text.
    fn step_checked(&mut self) -> Result<(), Refused> {
        let mut r = *self;
        match r.u8()? {
            STEP_TEXT => {
                r.text_bytes()?;
            }
            STEP_NUMBER => {
                if r.varint()? > STEP_MAX {
                    return Err(Refused::StepTooBig);
                }
            }
            _ => return Err(Refused::BadStep),
        }
        *self = r;
        Ok(())
    }

    /// One list of steps: its count, then that many steps.
    ///
    /// # Errors
    /// As [`Reader::varint`] for the count and [`Reader::step`] for each
    /// step.
    pub fn steps(&mut self) -> Result<Steps<'a>, Refused> {
        let mut r = *self;
        let count = r.varint()?;
        let first = r;
        // Each step takes two bytes at least, so a count past the bytes
        // left ends in a refusal, never in a long loop.
        // The list keeps the steps' bytes, not the steps, so each is
        // checked and none is made.
        for _ in 0..count {
            r.step_checked()?;
        }
        // The walk reads the list's own steps only, so two lists compare
        // by their own bytes, whatever follows them.
        let steps = Reader::new(r.since(first));
        let bytes = r.since(*self);
        *self = r;
        Ok(Steps { left: count, r: steps, bytes })
    }

    /// A key: the row key's steps, which name a row, then the field path's.
    ///
    /// # Errors
    /// [`Refused::EmptyKey`] for a row key with no step, and as
    /// [`Reader::steps`] for each list.
    pub fn key(&mut self) -> Result<(Steps<'a>, Steps<'a>), Refused> {
        let mut r = *self;
        let rows = r.steps()?;
        if rows.left == 0 {
            return Err(Refused::EmptyKey);
        }
        let path = r.steps()?;
        *self = r;
        Ok((rows, path))
    }

    /// A change of type `ty`, with `at` when the kind byte says one follows:
    /// SHAPES 5.1 fields 2 to 4. `keys` is the room the value's strict read
    /// keeps a wide object's keys in ([`Keys`]).
    ///
    /// # Errors
    /// As [`Reader::key`] and [`Reader::step`], and as [`Reader::value`]
    /// for the value of an update or an insert.
    #[inline]
    pub fn change(&mut self, ty: Type, at: bool, keys: &mut Keys) -> Result<Change<'a>, Refused> {
        self.change_as(ty, at, Check::Strict(keys))
    }

    /// A change, its value read as `check` says: strictly, or by its
    /// structure for bytes read strictly before, such as a batch's records
    /// once the batch is read. The key and `at` are read strictly either
    /// way: they are short, and the slot and the edits read them.
    pub(crate) fn change_as(&mut self, ty: Type, at: bool, check: Check<'_>) -> Result<Change<'a>, Refused> {
        let mut r = *self;
        let (rows, path) = r.key()?;
        let at = if at { Some(r.step()?) } else { None };
        let (value, tags) = if ty == Type::Remove {
            (None, 0)
        } else {
            let (v, tags) = r.value_tags_as(check)?;
            (Some(v), tags)
        };
        let bytes = r.since(*self);
        *self = r;
        Ok(Change { ty, rows, path, at, value, tags, bytes })
    }
}
