//! An op (SHAPES 7.5 field 16; spec/SURFACE.md 5.6): its bytes in an ask's
//! write, and the numbers the leader makes from it.
//!
//! **The bytes.** A write with an op sets bit 7 of its kind byte, and the
//! more-flags byte that follows has bit 5 set ([`MORE_OP`]). The change is
//! an update with no `at`, and its value is the operand. After the guard
//! comes field 16: a `u8` kind, 1 add, 2 max, 3 min, 4 add with bounds,
//! 5 merge (since the merges' step, spec/SURFACE.md 5.9); for 4, a `u8`
//! that says which bounds follow, bit 0 `min` and bit 1 `max`, then each
//! bound as a value, `min` first. A merge has no bytes past its kind: its
//! operand, an object, is the change's value. The bytes say nothing of the
//! operand's kind: the judge reads it. Kind 6 is `touch`, with no operand:
//! its change is an update of a whole row with no `at` and the value
//! `undefined`, in an ask of one write (spec/SURFACE.md 5.13 pick 8; the
//! read of the write checks it). Kind 7 is `now`: its operand is a whole
//! number of milliseconds the leader adds to its writer time. Kind 8 is
//! `push`: its operand is an array of the items it puts at an array's end
//! (spec/SURFACE.md 5.6 picks 14 and 15).
//!
//! **The numbers.** The leader computes with JavaScript's numbers: add is
//! the sum of two doubles, rounded to nearest with ties to even, as `a + b`
//! gives it; max and min are `Math.max` and `Math.min`, `NaN` if either is
//! `NaN`, and +0 above -0. The kernel and this crate do no float
//! arithmetic (their `rules` tests scan for it), so each works on a
//! double's bits with whole numbers only, and `tests/op.rs` checks each
//! against the machine's own doubles, bit for bit. A number is held as its
//! bits, as [`crate::value::Value::Float`] holds one; a value's int is
//! turned into the double it names, which it always names exactly.

use alloc::vec::Vec;

use crate::num::{put_int, Reader};
use crate::value::{part, Keys, Part, FLOAT, INT, NAN};
use crate::Refused;

/// More-flags bit 5 (SHAPES 7.5 field 14): an op follows the guard.
pub const MORE_OP: u8 = 1 << 5;

/// Op kind 1: add.
const ADD: u8 = 1;
/// Op kind 2: the larger.
const MAX: u8 = 2;
/// Op kind 3: the smaller.
const MIN: u8 = 3;
/// Op kind 4: add, with bounds.
const BOUNDED: u8 = 4;
/// Op kind 5: merge (`field-records.1`).
const MERGE: u8 = 5;
/// Op kind 6: `touch` (spec/SURFACE.md 5.13 pick 7), no operand.
const TOUCH: u8 = 6;
/// Op kind 7: the leader's writer time (`judged-writes.2`).
const NOW: u8 = 7;
/// Op kind 8: items put at an array's end.
const PUSH: u8 = 8;
/// The bounds byte's bit 0: a `min` follows.
const HAS_MIN: u8 = 1;
/// The bounds byte's bit 1: a `max` follows.
const HAS_MAX: u8 = 2;

/// An op (SHAPES 7.5 field 16). The operand is the write's change's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op<'a> {
    /// 1: the value there plus the operand.
    Add,
    /// 2: the larger of the two.
    Max,
    /// 3: the smaller of the two.
    Min,
    /// 4: the sum, refused when it is below `min` or above `max`, each a
    /// value's bytes; at least one is there.
    Bounded {
        /// The lowest sum taken.
        min: Option<&'a [u8]>,
        /// The highest sum taken.
        max: Option<&'a [u8]>,
    },
    /// 5: on a row there that is an object, each key of the operand, an
    /// object, set as a field of its own; on a row not there, the operand
    /// as the whole row (`field-records.1`; spec/SURFACE.md 5.8 pick 13).
    Merge,
    /// 6: `touch` (`judged-writes.5`; spec/SURFACE.md 5.13 picks 7 and 8):
    /// no operand. Its change is an update of a whole row with no `at`,
    /// its value `undefined`, in an ask of one write; the leader logs the
    /// row's value at the log end with a new end.
    Touch,
    /// 7: the leader's writer time plus the operand, a whole number of
    /// milliseconds, whatever is there (spec/SURFACE.md 5.6 pick 14).
    Now,
    /// 8: on an array, each item of the operand, an array, set past its
    /// last; on what is missing, the operand (5.6 pick 15).
    Push,
}

/// Appends an op's field 16: its kind, and for the bounded add which
/// bounds follow, then each. It writes what it is given; the read checks.
pub fn put_op(out: &mut Vec<u8>, op: Op<'_>) {
    match op {
        Op::Add => out.push(ADD),
        Op::Max => out.push(MAX),
        Op::Min => out.push(MIN),
        Op::Merge => out.push(MERGE),
        Op::Touch => out.push(TOUCH),
        Op::Now => out.push(NOW),
        Op::Push => out.push(PUSH),
        Op::Bounded { min, max } => {
            out.push(BOUNDED);
            out.push(if min.is_some() { HAS_MIN } else { 0 } | if max.is_some() { HAS_MAX } else { 0 });
            for b in [min, max].into_iter().flatten() {
                out.extend_from_slice(b);
            }
        }
    }
}

impl<'a> Reader<'a> {
    /// An op's field 16, read strictly. `keys` is the room a bound's value
    /// keeps a wide object's keys in ([`Keys`]).
    ///
    /// # Errors
    /// [`Refused::BadOp`] for a kind other than 1 to 8, and for a bounds
    /// byte of 0 or with a bit other than 0 and 1; and as
    /// [`Reader::value`] for a bound.
    pub fn op(&mut self, keys: &mut Keys) -> Result<Op<'a>, Refused> {
        self.op_as(|r| r.value(keys))
    }

    /// An op's field 16, its bounds read by their structure: for bytes
    /// [`Reader::op`] read strictly before.
    pub(crate) fn op_by_structure(&mut self) -> Result<Op<'a>, Refused> {
        self.op_as(Reader::skip_value)
    }

    /// An op, each bound read by `value`.
    fn op_as(
        &mut self,
        mut value: impl FnMut(&mut Reader<'a>) -> Result<&'a [u8], Refused>,
    ) -> Result<Op<'a>, Refused> {
        let mut r = *self;
        let op = match r.u8()? {
            ADD => Op::Add,
            MAX => Op::Max,
            MIN => Op::Min,
            MERGE => Op::Merge,
            TOUCH => Op::Touch,
            NOW => Op::Now,
            PUSH => Op::Push,
            BOUNDED => {
                let which = r.u8()?;
                if which == 0 || which & !(HAS_MIN | HAS_MAX) != 0 {
                    return Err(Refused::BadOp);
                }
                let min = if which & HAS_MIN != 0 { Some(value(&mut r)?) } else { None };
                let max = if which & HAS_MAX != 0 { Some(value(&mut r)?) } else { None };
                Op::Bounded { min, max }
            }
            _ => return Err(Refused::BadOp),
        };
        *self = r;
        Ok(op)
    }
}

/// A double's sign bit.
const SIGN: u64 = 1 << 63;
/// A double's exponent field, all ones: an infinity or a NaN.
const EXP_ALL: u64 = 0x7ff;
/// A double's fraction: its low 52 bits.
const FRACTION: u64 = (1 << 52) - 1;
/// The bit a normal double's significand has above its fraction.
const HIDDEN: u64 = 1 << 52;
/// +infinity.
const INFINITY: u64 = EXP_ALL << 52;
/// How many bits below a significand the sum keeps to round by: a guard,
/// a round and a sticky bit, enough for a correctly rounded sum.
const EXTRA: u32 = 3;

/// The double a number value names, as its bits: an int's exactly, a
/// float's as it is. `None` for any other value.
#[must_use]
pub fn number_of(value: &[u8]) -> Option<u64> {
    match part(value) {
        Ok(Part::Int(n)) => Some(of_i32(n)),
        Ok(Part::Float(bits)) => Some(bits),
        _ => None,
    }
}

/// The double that `n` names, as its bits. Every `i32` is one exactly.
#[must_use]
pub fn of_i32(n: i32) -> u64 {
    of_whole(u64::from(n.unsigned_abs())) | if n < 0 { SIGN } else { 0 }
}

/// The double that the whole number `n` names, as its bits; `n` is below
/// 2^53, so it names one exactly.
#[must_use]
pub fn of_whole(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    // The top bit of `n` becomes the hidden bit.
    let top = 63 - n.leading_zeros();
    let fraction = (n << (52 - top)) & FRACTION;
    ((1023 + u64::from(top)) << 52) | fraction
}

/// The whole number a double's bits name, when it is one from +0 to
/// 2^53 - 1, JavaScript's largest safe one.
#[must_use]
pub fn whole_of(bits: u64) -> Option<u64> {
    if bits == 0 {
        return Some(0);
    }
    // Below 0 or 1, an infinity or a NaN, or at 2^53 or past it.
    let exp = bits >> 52;
    if !(1023..1023 + 53).contains(&exp) {
        return None;
    }
    let shift = 52 - (exp - 1023);
    let significand = (bits & FRACTION) | HIDDEN;
    (significand & ((1 << shift) - 1) == 0).then_some(significand >> shift)
}

/// The `i32` a double's bits name, when it is a whole number an `i32`
/// holds and not -0: the one legal form of a number is then an int
/// (SHAPES 4).
#[must_use]
pub fn int_of(bits: u64) -> Option<i32> {
    let m = i64::try_from(whole_of(bits & !SIGN)?).ok()?;
    match (bits & SIGN != 0, m) {
        (true, 0) => None,
        (minus, m) => i32::try_from(if minus { -m } else { m }).ok(),
    }
}

/// Appends a number, of bits `bits`, as a value in its one legal form
/// (SHAPES 4): an int when [`int_of`] gives one, else a float, any NaN as
/// [`NAN`].
pub fn put_number(out: &mut Vec<u8>, bits: u64) {
    if let Some(n) = int_of(bits) {
        out.push(INT);
        put_int(out, i64::from(n));
    } else {
        out.push(FLOAT);
        let bits = if is_nan(bits) { NAN } else { bits };
        out.extend_from_slice(&bits.to_le_bytes());
    }
}

/// Whether a double's bits are a NaN.
#[must_use]
pub const fn is_nan(bits: u64) -> bool {
    (bits >> 52) & EXP_ALL == EXP_ALL && bits & FRACTION != 0
}

/// Whether a double's bits are an infinity.
const fn is_infinite(bits: u64) -> bool {
    bits & !SIGN == INFINITY
}

/// A finite nonzero double's significand and exponent field, a number
/// below the smallest normal one taking exponent 1 and no hidden bit, so
/// both scale alike.
const fn unpack(bits: u64) -> (u64, u64) {
    let exp = (bits >> 52) & EXP_ALL;
    if exp == 0 {
        (bits & FRACTION, 1)
    } else {
        ((bits & FRACTION) | HIDDEN, exp)
    }
}

/// `a + b`, as JavaScript adds two numbers: IEEE 754's sum of two doubles,
/// rounded to nearest with ties to even, given and taken as bits. A NaN
/// comes back as [`NAN`].
#[must_use]
pub fn add(a: u64, b: u64) -> u64 {
    if is_nan(a) || is_nan(b) {
        return NAN;
    }
    if is_infinite(a) {
        // Two infinities of other signs make a NaN.
        return if is_infinite(b) && (a ^ b) & SIGN != 0 { NAN } else { a };
    }
    if is_infinite(b) {
        return b;
    }
    let (za, zb) = (a & !SIGN == 0, b & !SIGN == 0);
    if za && zb {
        // -0 + -0 is -0; any other sum of zeros is +0.
        return a & b;
    }
    if za {
        return b;
    }
    if zb {
        return a;
    }
    // The larger in size first: below the sign, a double's bits order as
    // its size does.
    let (x, y) = if a & !SIGN >= b & !SIGN { (a, b) } else { (b, a) };
    let sign = x & SIGN;
    let (mx, ex) = unpack(x);
    let (my, ey) = unpack(y);
    let mut m = mx << EXTRA;
    let my = my << EXTRA;
    // The smaller lined up with the larger: any bit shifted out is kept
    // as a sticky bit in its lowest place.
    let d = ex - ey;
    let my = if d == 0 {
        my
    } else if d > u64::from(52 + EXTRA) {
        1
    } else {
        (my >> d) | u64::from(my & ((1 << d) - 1) != 0)
    };
    let mut e = ex;
    if (x ^ y) & SIGN == 0 {
        m += my;
        // A carry past the significand's top: one place right, sticky kept.
        if m >> (53 + EXTRA) != 0 {
            m = (m >> 1) | (m & 1);
            e += 1;
        }
    } else {
        // `x` is the larger in size, so this never goes below 0.
        m -= my;
        if m == 0 {
            // x - x is +0 when rounding to nearest.
            return 0;
        }
        // Back to a hidden bit at its place, but not below exponent 1: a
        // result that small stays below the smallest normal number.
        let lead = u64::from(m.leading_zeros()) - u64::from(64 - 53 - EXTRA);
        let shift = lead.min(e - 1);
        m <<= shift;
        e -= shift;
    }
    // Round to nearest, ties to even, on the bits below the significand.
    let low = m & ((1 << EXTRA) - 1);
    let half = 1 << (EXTRA - 1);
    m >>= EXTRA;
    if low > half || (low == half && m & 1 == 1) {
        m += 1;
        if m >> 53 != 0 {
            m >>= 1;
            e += 1;
        }
    }
    if e >= EXP_ALL {
        return sign | INFINITY;
    }
    // A significand with no hidden bit is below the smallest normal number,
    // exponent field 0.
    let field = if m & HIDDEN != 0 { e } else { 0 };
    sign | (field << 52) | (m & FRACTION)
}

/// A key that orders doubles that are not NaN as their values do, -0 just
/// below +0.
const fn order(bits: u64) -> u64 {
    if bits & SIGN != 0 {
        !bits
    } else {
        bits | SIGN
    }
}

/// `a < b`, as JavaScript compares two numbers: false when either is a
/// NaN, and -0 not below +0.
#[must_use]
pub fn less(a: u64, b: u64) -> bool {
    if is_nan(a) || is_nan(b) || (a & !SIGN == 0 && b & !SIGN == 0) {
        return false;
    }
    order(a) < order(b)
}

/// `Math.max(a, b)`: a NaN if either is one, and +0 above -0.
#[must_use]
pub fn max(a: u64, b: u64) -> u64 {
    if is_nan(a) || is_nan(b) {
        return NAN;
    }
    if order(a) >= order(b) {
        a
    } else {
        b
    }
}

/// `Math.min(a, b)`: a NaN if either is one, and -0 below +0.
#[must_use]
pub fn min(a: u64, b: u64) -> u64 {
    if is_nan(a) || is_nan(b) {
        return NAN;
    }
    if order(a) <= order(b) {
        a
    } else {
        b
    }
}
