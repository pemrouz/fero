//! The read that encodes again (`links.5`; SHAPES 1 and 4): an `ASK`'s
//! body in a form with one meaning that is not the legal one, written in
//! its legal form.
//!
//! The strict read ([`crate::ask::ask`]) takes only the legal form, and
//! stays as it is. Some bytes that are not legal still have one meaning
//! (SHAPES 1, "Bytes that are not the legal form"): a `varint` longer than
//! its shortest form, a float holding a whole number of `i32` other than
//! -0, and a NaN in other bits than its one form. A leader reads them with
//! [`ask`], which writes the legal bytes, and then reads those strictly,
//! so a batch holds only the legal form (the server's design, 2.11).
//!
//! [`ask`] walks the body in SHAPES 7.5's field order, as the strict read
//! reads it (fields 1 to 8, then 19, the call id, then 9 to 13 and the
//! write's item or the call's method and argument), and writes:
//! - each `varint`, in any form of 1 to 10 bytes that says a number below
//!   2^64, in its shortest form, and each `text` and `bytes` with its
//!   length so;
//! - a float (tag 6) that holds a whole number of `i32` other than -0 as
//!   tag 5 with that number, and a NaN in any bits as [`NAN`];
//! - every other byte as it stands.
//!
//! It refuses by name what has no single meaning, as the strict read names
//! it: a `varint` of 2^64 or more, or of more than 10 bytes
//! ([`Refused::BigVarint`]); a tag 5 past `i32` ([`Refused::IntTooBig`]);
//! value tag 0 ([`Refused::BadTag`]), and a value tag of 11 and up whose
//! body is there ([`Refused::MustUnderstand`], its length read in any
//! form); an unknown ask kind ([`Refused::BadCode`]), item kind
//! ([`Refused::BadKind`], or [`Refused::MustUnderstand`] for change type
//! 3), guard ([`Refused::BadGuard`]), op ([`Refused::BadOp`]) or step tag
//! ([`Refused::BadStep`]);
//! a value nested deeper than [`DEPTH_MAX`]
//! ([`Refused::TooDeep`]), so its walk's depth is bounded; and bytes that
//! end too soon ([`Refused::PastEnd`]).
//!
//! Every other fault stays in the bytes it writes, for the strict read to
//! refuse: a key named twice (the strict read compares keys in their legal
//! form, so a key written twice with a long length is found too), a count
//! or a field that must be 0, a call id its kind forbids (0 on a write or
//! a call, not 0 on a hint), a text that is not UTF-8, bytes after the
//! last field. A body in its legal form comes out the same, byte for byte,
//! and what comes out is never longer than what went in.

use alloc::vec::Vec;

use crate::ask::{HAS_CHECK, MORE_OP, MORE_ROOM, MORE_TIE, MORE_TTL};
use crate::change::{Type, STEP_NUMBER, STEP_TEXT};
use crate::num::{put_int, put_varint, Reader};
use crate::record::{record_kind, HAS_AT, HAS_MORE, KIND_CHANGE, KIND_MARK};
use crate::value::{
    float_form, ARRAY, BYTES, DEPTH_MAX, FALSE, FLOAT, INT, NAN, NULL, OBJECT, PAST_BASE, TEXT, TRUE, UNDEFINED,
};
use crate::Refused;

/// Writes the legal form of an `ASK`'s body `body`, its flags `flags` as
/// the frame's walk gave them, into `out`, which it clears first. Read
/// what it writes with [`crate::ask::ask`]: this read checks only what has
/// one meaning, and leaves every other fault for that one.
///
/// # Errors
/// As the module's page lists. On a refusal `out` holds a part of the
/// body; it means nothing.
pub fn ask(flags: u8, body: &[u8], out: &mut Vec<u8>) -> Result<(), Refused> {
    out.clear();
    let mut a = Again { r: Reader::new(body), out };
    a.varint()?; // field 1: the ask's number
    let kind = a.byte()?; // field 2: its kind
    if !matches!(kind, 1 | 2 | 5) {
        return Err(Refused::BadCode);
    }
    a.copy(16)?; // field 3: the resource id
    if flags & HAS_CHECK != 0 {
        a.text()?; // field 4: the resource's name,
        a.byte()?; // the protocol version
        a.varint()?; // and the incarnation
    }
    a.copy(8)?; // field 5: the stream
                // Fields 6 to 8, then 19, the call id, which comes after field 8 in the
                // strict read's order, then 9 and 10: each a `varint`. A call id its
                // kind forbids (0 on a write or a call, not 0 on a hint) stays in what
                // this writes, for the strict read to name.
    a.varint()?; // field 6: the number
    a.varint()?; // field 7: the floor
    a.varint()?; // field 8: the copy number
    a.varint()?; // field 19: the call id
    a.varint()?; // field 9: the time left
    a.varint()?; // field 10: the number before
    a.byte()?; // field 11: the stage
    a.steps()?; // field 12: the row key's list
    a.steps()?; // and the field path's
    let count = a.varint()?; // field 13: the count
    match kind {
        // A batch's writes, each in its legal form (spec/SURFACE.md 5.8
        // pick 1). Each takes a byte at least, so a count past the bytes
        // left stops at their end, for the strict read to name.
        1 if count > 1 => {
            for _ in 0..count {
                if a.r.is_done() {
                    break;
                }
                a.item()?;
            }
        }
        1 => a.item()?,
        2 => {
            a.text()?; // field 18: the method
            a.value(0)?; // and the argument
        }
        _ => {}
    }
    // Bytes after the last field, as they stand: the strict read refuses
    // them.
    let rest = a.r.rest();
    a.out.extend_from_slice(rest);
    Ok(())
}

/// The walk: a reader of the body as sent, and the legal bytes so far.
struct Again<'a, 'o> {
    r: Reader<'a>,
    out: &'o mut Vec<u8>,
}

impl Again<'_, '_> {
    /// One byte, copied.
    fn byte(&mut self) -> Result<u8, Refused> {
        let b = self.r.u8()?;
        self.out.push(b);
        Ok(b)
    }

    /// `n` bytes, copied.
    fn copy(&mut self, n: u64) -> Result<(), Refused> {
        let b = self.r.take(n)?;
        self.out.extend_from_slice(b);
        Ok(())
    }

    /// A `varint` in any form of 1 to 10 bytes that says a number below
    /// 2^64, read; not written.
    fn read_varint(&mut self) -> Result<u64, Refused> {
        let mut v = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.r.u8()?;
            // The tenth byte holds bit 63 only, and ends the number.
            if shift == 63 && b > 1 {
                return Err(Refused::BigVarint);
            }
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Ok(v);
            }
            shift += 7;
        }
    }

    /// A `varint`, written in its shortest form.
    fn varint(&mut self) -> Result<u64, Refused> {
        let v = self.read_varint()?;
        put_varint(self.out, v);
        Ok(v)
    }

    /// A `text` or `bytes`: its length in its shortest form, then its bytes
    /// as they stand.
    fn text(&mut self) -> Result<(), Refused> {
        let n = self.varint()?;
        self.copy(n)
    }

    /// One step of a key: its tag, then a `text` or a `varint`.
    fn step(&mut self) -> Result<(), Refused> {
        match self.byte()? {
            STEP_TEXT => self.text(),
            STEP_NUMBER => self.varint().map(|_| ()),
            _ => Err(Refused::BadStep),
        }
    }

    /// A list of steps: its count, then that many. Each step takes two
    /// bytes at least, so a count past the bytes left ends in a refusal.
    fn steps(&mut self) -> Result<(), Refused> {
        for _ in 0..self.varint()? {
            self.step()?;
        }
        Ok(())
    }

    /// A write's one item: a bare mark's kind byte and slot as they stand,
    /// or a write's kind byte, its more-flags byte when bit 7 is set, its
    /// change, its guard, its ttl and its op.
    fn item(&mut self) -> Result<(), Refused> {
        let kind = self.byte()?;
        if record_kind(kind) == KIND_MARK {
            return self.copy(2);
        }
        // Change type 3 wins over any other fault in the byte, as in the
        // strict read.
        let ty = Type::from_code(kind)?;
        if record_kind(kind) != KIND_CHANGE {
            return Err(Refused::BadKind);
        }
        // The more flags an ask has: an op, on an update with no `at`, as
        // the strict read takes it; or a room write, written as it was
        // read, its form left for the strict read (spec/SURFACE.md 5.9);
        // or a ttl, alone or with an op, on an update with no `at` (5.13
        // pick 8), its value's bounds left for the strict read; and any of
        // those but the room's with a tie, which has no field, its form
        // left for the strict read (5.17).
        let more = if kind & HAS_MORE != 0 { self.byte()? } else { 0 };
        let rest = if more & MORE_ROOM == 0 { more & !MORE_TIE } else { more };
        let op = rest & MORE_OP != 0 && rest != MORE_ROOM;
        let ttl = rest & MORE_TTL != 0;
        match rest {
            0 if kind & HAS_MORE == 0 || more == MORE_TIE => {}
            MORE_OP => {
                if ty != Type::Update || kind & HAS_AT != 0 {
                    return Err(Refused::BadOp);
                }
            }
            MORE_ROOM => {}
            m if m == MORE_TTL || m == MORE_TTL | MORE_OP => {
                if ty != Type::Update || kind & HAS_AT != 0 {
                    return Err(Refused::BadTtl);
                }
            }
            _ => return Err(Refused::BadKind),
        }
        self.steps()?; // the row key
        self.steps()?; // the field path
        if kind & HAS_AT != 0 {
            self.step()?;
        }
        if ty != Type::Remove {
            self.value(0)?;
        }
        self.guard()?;
        if ttl {
            self.varint()?;
        }
        if op {
            self.op()?;
        }
        Ok(())
    }

    /// An op (SHAPES 7.5 field 16): its kind, 1 to 6, and for 4 which
    /// bounds follow, then each. A merge, 5, and a touch, 6, have no bytes
    /// past their kind; a touch's form is left for the strict read.
    fn op(&mut self) -> Result<(), Refused> {
        match self.byte()? {
            1..=3 | 5 | 6 => Ok(()),
            4 => {
                let which = self.byte()?;
                if which == 0 || which & !3 != 0 {
                    return Err(Refused::BadOp);
                }
                for bit in [1, 2] {
                    if which & bit != 0 {
                        self.value(0)?;
                    }
                }
                Ok(())
            }
            _ => Err(Refused::BadOp),
        }
    }

    /// A guard: its kind, 0 to 6, then its operand.
    fn guard(&mut self) -> Result<(), Refused> {
        match self.byte()? {
            0 | 3 | 4 | 6 => Ok(()),
            1 => {
                self.varint()?;
                self.varint().map(|_| ())
            }
            2 => self.value(0),
            5 => {
                self.text()?;
                self.varint()?;
                self.varint().map(|_| ())
            }
            _ => Err(Refused::BadGuard),
        }
    }

    /// A value with `around` objects and arrays around it.
    fn value(&mut self, around: u32) -> Result<(), Refused> {
        let tag = self.r.u8()?;
        match tag {
            NULL | UNDEFINED | FALSE | TRUE => self.out.push(tag),
            INT => {
                let z = self.read_varint()?;
                // A whole number of `i32` through zigzag is at most
                // `u32::MAX`, as the strict read has it.
                if z > u64::from(u32::MAX) {
                    return Err(Refused::IntTooBig);
                }
                self.out.push(INT);
                put_varint(self.out, z);
            }
            FLOAT => {
                let bits = self.r.u64()?;
                match float_form(bits) {
                    Ok(()) => {
                        self.out.push(FLOAT);
                        self.out.extend_from_slice(&bits.to_le_bytes());
                    }
                    Err(Refused::OtherNan) => {
                        self.out.push(FLOAT);
                        self.out.extend_from_slice(&NAN.to_le_bytes());
                    }
                    Err(Refused::IntAsFloat) => {
                        self.out.push(INT);
                        put_int(self.out, whole(bits));
                    }
                    Err(e) => return Err(e),
                }
            }
            TEXT | BYTES => {
                self.out.push(tag);
                self.text()?;
            }
            OBJECT | ARRAY => {
                if around >= DEPTH_MAX {
                    return Err(Refused::TooDeep);
                }
                self.out.push(tag);
                for _ in 0..self.varint()? {
                    if tag == OBJECT {
                        self.text()?;
                    }
                    self.value(around + 1)?;
                }
            }
            // A tag past the base set (SHAPES 11.2) has one meaning: a
            // value this reader does not know. Its length is read in any
            // form, as every `bytes` is, and its body must be there, so it
            // is refused as the strict read refuses its legal form.
            PAST_BASE.. => {
                let n = self.read_varint()?;
                self.r.take(n)?;
                return Err(Refused::MustUnderstand);
            }
            _ => return Err(Refused::BadTag),
        }
        Ok(())
    }
}

/// The whole number a float holds, for bits [`float_form`] refused as
/// [`Refused::IntAsFloat`]: +0, or a number from 1 to below 2^31 with no
/// fraction left, either sign, or -2^31.
fn whole(bits: u64) -> i64 {
    let exp = (bits >> 52) & 0x7ff;
    if exp == 0 {
        return 0;
    }
    // From 1 up, `1.fraction` times `2^(exp - 1023)`, with `exp - 1023`
    // from 0 to 31: the fraction's bits worth less than 1 are zero.
    let mantissa = (1u64 << 52) | (bits & ((1 << 52) - 1));
    let n = mantissa >> (52 - (exp - 1023));
    let n = i64::try_from(n).unwrap_or(0);
    if bits >> 63 == 1 {
        -n
    } else {
        n
    }
}
