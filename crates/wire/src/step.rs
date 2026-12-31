//! What a method's handler hands down (SHAPES 10.2).
//!
//! **A root call's end**, an entry of line call 1 ([`RootEnd`]): the link
//! and the ask number of the call, a `u32` and a `varint`; how its handler
//! ended, as field 3 below; then a `u8`, 0, or 1 and the slots its run
//! wrote in, a slot list as SHAPES 7.5 field 15, never beside a refusal.
//!
//! **A question of a method that acts alone** (spec/STEPS.md 1): what line
//! call 10 takes, one question after another, and what it gives back for
//! each.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | flags | `u8`: bit 0 the step's end, else a look; bit 1 the first question of its try; bit 2 it goes behind the question before it in the call |
//! | 2 | link and ask number | a `u32`, then a `varint`: the call it is of |
//! | 3 | end | only with bit 0: a code `u8`, 0 for a return value, else one SHAPES 11.7 names; then a value, the return value or the reason |
//! | 4 | writes | a `varint` count, then each write as SHAPES 7.5 fields 14 to 16 (an op): all the step made so far, in order; none beside a code |
//! | 5 | reads | only without bit 0: a `varint` count, then each a `u8`, 0 for a row, 1 for a partition and 2 for a place in a row, its row key, and with 2 its path, of a step or more |
//!
//! The read is strict and in place, and refuses by name what SHAPES 10.2
//! makes illegal ([`Refused::BadHand`]), and all that the readers of a
//! value and of an ask's write refuse. A write has no mark and no tie: a
//! handler's writes go in the slot leader's own stream, which no reader
//! and no lease binds (`stream-numbers.12`). Once read, the writes and the
//! reads are walked by their structure alone.
//!
//! **What comes back** for a question is a `u8` ([`said`]) and what it
//! holds. The kernel writes it; the main thread reads it.

use alloc::vec::Vec;

use crate::ask::Write;
use crate::change::Steps;
use crate::code::{is_named, DONE, RULE, RULE_THREW};
use crate::cursor::Slots;
use crate::flow::row_key;
use crate::num::{put_u16, put_u32, put_varint, Reader};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::value::Keys;
use crate::Refused;

/// Field 1's bits.
pub mod flag {
    /// The step's end.
    pub const END: u8 = 1;
    /// The first question of its try.
    pub const FIRST: u8 = 2;
    /// It is judged only if the question before it stood.
    pub const BEHIND: u8 = 4;
}

/// What the kernel says to a question.
pub mod said {
    /// It stands. For each write its op's result, a value, `undefined` for
    /// a write with none; then each read's rows. A row read is [`GONE`],
    /// [`ROW`], its version and its value, or [`WROTE`] and its value; a
    /// partition is a `varint` count and that many rows there, each its
    /// row key and then as a row read. A place in a row is as a row read,
    /// with a `varint` before its value: how many steps of its path are
    /// left ([`crate::edit::reach`]).
    pub const STANDS: u8 = 0;
    /// One of its writes is refused: which, a `varint` from 0; the code, a
    /// `u8`; then 0, or 1 and the version a `conflict` or a `fenced` names.
    pub const REFUSED: u8 = 1;
    /// Another write changed what it may have read: the handler runs again.
    pub const CLASH: u8 = 2;
    /// The question it went behind did not stand.
    pub const SKIPPED: u8 = 3;
    /// This copy leads no more, or the call has gone.
    pub const LATE: u8 = 4;
    /// Its rows did not fit: how many bytes the answer takes, a `varint`.
    pub const SHORT: u8 = 5;

    /// No row is there.
    pub const GONE: u8 = 0;
    /// A row, its version before its value.
    pub const ROW: u8 = 1;
    /// A row whose newest record is the step's own, so it has no version
    /// yet. In a look at writes the app checks, any row.
    pub const WROTE: u8 = 2;
    /// In a look at writes the app checks (spec/RULES.md 3): the row before
    /// a write is the row after the one before it.
    pub const LAST: u8 = 3;
}

/// How a handler ended (field 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End<'a> {
    /// 0 for a return value, else a code SHAPES 11.7 names.
    pub code: u8,
    /// The return value, or the refusal's reason.
    pub value: &'a [u8],
}

/// A root call's end, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootEnd<'a> {
    /// The link and the ask number of its call.
    pub link: u32,
    /// See `link`.
    pub ask: u64,
    /// How its handler ended.
    pub end: End<'a>,
    /// Where its run wrote (spec/METHODS.md pick 20), if it says.
    pub places: Option<Slots<'a>>,
}

/// A check's word on a look at writes (SHAPES 10.2), read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word<'a> {
    /// The look: its resource's number, its slot and its own number.
    pub resource: u64,
    /// See `resource`.
    pub slot: u16,
    /// See `resource`.
    pub look: u64,
    /// How many of its writes the check takes, from the first.
    pub taken: u64,
    /// The write behind those, when refused: the code, the key of the row
    /// the check refused, and the reason.
    pub refused: Option<(u8, Steps<'a>, &'a str)>,
}

/// One read of a look (field 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look<'a> {
    /// Every row in the room of the partition whose key the steps are, those
    /// with one step more; else the row.
    pub partition: bool,
    /// The row key.
    pub key: Steps<'a>,
    /// Where in the row; no step for a whole one, and for a partition.
    pub path: Steps<'a>,
}

/// The forms of a read, its first byte.
const ROW: u8 = 0;
const PARTITION: u8 = 1;
const PLACE: u8 = 2;

/// A walk of a question's writes, or of its reads, made by the strict read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Walk<'a> {
    left: u64,
    rest: &'a [u8],
}

impl<'a> Walk<'a> {
    const NONE: Walk<'static> = Walk { left: 0, rest: &[] };

    /// How many are left.
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The bytes of those left.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.rest
    }

    /// The next by `read`. The strict read read them all, so it gives one.
    fn step<T>(&mut self, read: impl FnOnce(&mut Reader<'a>) -> Result<T, Refused>) -> Option<T> {
        self.left = self.left.checked_sub(1)?;
        let mut r = Reader::new(self.rest);
        let one = read(&mut r).ok()?;
        self.rest = r.rest();
        Some(one)
    }

    /// The next write.
    pub fn write(&mut self) -> Option<Write<'a>> {
        self.step(Reader::ask_write_by_structure)
    }

    /// The next read.
    pub fn look(&mut self) -> Option<Look<'a>> {
        self.step(Reader::look)
    }
}

/// One question, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question<'a> {
    /// The link and the ask number of its call.
    pub link: u32,
    /// See `link`.
    pub ask: u64,
    /// It is the first of its try.
    pub first: bool,
    /// It is judged only if the question before it stood.
    pub behind: bool,
    /// How the handler ended; none for a look.
    pub end: Option<End<'a>>,
    /// The step's writes so far.
    pub writes: Walk<'a>,
    /// What a look reads.
    pub reads: Walk<'a>,
}

/// Appends a root call's end, `places` a slot list. It writes what it is
/// given; the strict read is the check.
pub fn put_root_end(out: &mut Vec<u8>, (link, ask): (u32, u64), end: &End<'_>, places: Option<&[u8]>) {
    put_u32(out, link);
    put_varint(out, ask);
    out.push(end.code);
    out.extend_from_slice(end.value);
    out.push(u8::from(places.is_some()));
    if let Some(places) = places {
        out.extend_from_slice(places);
    }
}

/// Appends a check's word.
pub fn put_word(out: &mut Vec<u8>, w: &Word<'_>) {
    put_varint(out, w.resource);
    put_u16(out, w.slot);
    put_varint(out, w.look);
    put_varint(out, w.taken);
    out.push(w.refused.map_or(0, |r| r.0));
    if let Some((_, row, reason)) = w.refused {
        out.extend_from_slice(row.bytes());
        put_text(out, reason);
    }
}

/// Appends a question up to its writes: `writes` of them follow, each by
/// [`crate::ask::put_ask_write`], then, unless it ends the step, its reads:
/// a count, and each by [`put_look`]. It writes what it is given; the
/// strict read is the check.
pub fn put_question(out: &mut Vec<u8>, (link, ask): (u32, u64), flags: u8, end: Option<&End<'_>>, writes: u64) {
    out.push(flags | if end.is_some() { flag::END } else { 0 });
    put_u32(out, link);
    put_varint(out, ask);
    if let Some(e) = end {
        out.push(e.code);
        out.extend_from_slice(e.value);
    }
    put_varint(out, writes);
}

/// Appends one read of a look, `key` a row key's bytes.
pub fn put_look(out: &mut Vec<u8>, partition: bool, key: &[u8]) {
    out.push(if partition { PARTITION } else { ROW });
    out.extend_from_slice(key);
}

/// Appends a read of the place `path` in the row of `key`, each a list's
/// bytes.
pub fn put_look_at(out: &mut Vec<u8>, key: &[u8], path: &[u8]) {
    out.push(PLACE);
    out.extend_from_slice(key);
    out.extend_from_slice(path);
}

impl<'a> Reader<'a> {
    /// A root call's end, read strictly, from the front of the bytes left.
    ///
    /// # Errors
    /// [`Refused::BadHand`] for a code SHAPES 11.7 does not name, for
    /// places beside a refusal, and for a byte before them that is neither
    /// 0 nor 1; and as [`Reader::value`] and a slot list's read. A refused
    /// read leaves the reader where it was.
    pub fn root_end(&mut self, keys: &mut Keys) -> Result<RootEnd<'a>, Refused> {
        let mut r = *self;
        let (link, ask, end) = (r.u32()?, r.varint()?, r.end(keys)?);
        let places = match r.u8()? {
            0 => None,
            1 if end.code == DONE => Some(r.places()?),
            _ => return Err(Refused::BadHand),
        };
        *self = r;
        Ok(RootEnd { link, ask, end, places })
    }

    /// A check's word, read strictly, from the front of the bytes left.
    ///
    /// # Errors
    /// [`Refused::BadHand`] for a slot past the 4,096 and for a refusal by
    /// another code than a check's three; and as the numbers', the row
    /// key's and the text's reads. A refused read leaves the reader where it was.
    pub fn word(&mut self) -> Result<Word<'a>, Refused> {
        let mut r = *self;
        let (resource, slot, look, taken) = (r.varint()?, r.u16()?, r.varint()?, r.varint()?);
        let refused = match r.u8()? {
            0 => None,
            code @ (RULE | RULE_THREW) => Some((code, row_key(&mut r)?, r.text()?)),
            _ => return Err(Refused::BadHand),
        };
        if slot >= SLOTS {
            return Err(Refused::BadHand);
        }
        *self = r;
        Ok(Word { resource, slot, look, taken, refused })
    }

    /// How a handler ended: a code, then its value.
    fn end(&mut self, keys: &mut Keys) -> Result<End<'a>, Refused> {
        let mut r = *self;
        let code = r.u8()?;
        if code != DONE && !is_named(code) {
            return Err(Refused::BadHand);
        }
        let value = r.value(keys)?;
        *self = r;
        Ok(End { code, value })
    }

    fn look(&mut self) -> Result<Look<'a>, Refused> {
        let mut r = *self;
        let form = r.u8()?;
        if form > PLACE {
            return Err(Refused::BadHand);
        }
        let key = r.steps()?;
        let path = if form == PLACE { r.steps()? } else { Steps::NONE };
        if key.left() == 0 || (form == PLACE && path.left() == 0) {
            return Err(Refused::BadHand);
        }
        *self = r;
        Ok(Look { partition: form == PARTITION, key, path })
    }

    /// `count` of what `read` reads, each strictly, as a walk.
    fn walk(&mut self, mut read: impl FnMut(&mut Self) -> Result<(), Refused>) -> Result<Walk<'a>, Refused> {
        let left = self.varint()?;
        let first = *self;
        // Each takes a byte at least, so a count past the bytes left ends in
        // a refusal, never in a long loop.
        for _ in 0..left {
            read(self)?;
        }
        Ok(Walk { left, rest: self.since(first) })
    }

    /// One question, read strictly, from the front of the bytes left.
    ///
    /// # Errors
    /// [`Refused::BadHand`] for a flag not named, a code 11.7 does not
    /// name, a write beside a code, a read of a form not named or of no
    /// step; [`Refused::BadMark`] for a marked write and [`Refused::BadKind`]
    /// for a tied one; and as [`Reader::value`] and [`Reader::ask_write`]
    /// for its parts. A refused read leaves the reader where it was.
    pub fn question(&mut self, keys: &mut Keys) -> Result<Question<'a>, Refused> {
        let mut r = *self;
        let flags = r.u8()?;
        if flags & !(flag::END | flag::FIRST | flag::BEHIND) != 0 {
            return Err(Refused::BadHand);
        }
        let (link, ask) = (r.u32()?, r.varint()?);
        let end = if flags & flag::END != 0 { Some(r.end(keys)?) } else { None };
        let writes = r.walk(|r| {
            let w = r.ask_write(keys)?;
            if w.marked {
                return Err(Refused::BadMark);
            }
            if w.tie {
                return Err(Refused::BadKind);
            }
            Ok(())
        })?;
        if writes.left > 0 && end.is_some_and(|e| e.code != DONE) {
            return Err(Refused::BadHand);
        }
        let reads = if end.is_some() { Walk::NONE } else { r.walk(|r| r.look().map(|_| ()))? };
        *self = r;
        Ok(Question {
            link,
            ask,
            first: flags & flag::FIRST != 0,
            behind: flags & flag::BEHIND != 0,
            end,
            writes,
            reads,
        })
    }
}
