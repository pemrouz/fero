//! A value (SHAPES 4): one tag byte, then what the tag says.
//!
//! | Tag | Name | Bytes after the tag |
//! |---|---|---|
//! | 1 | null | none |
//! | 2 | undefined | none |
//! | 3 | false | none |
//! | 4 | true | none |
//! | 5 | int | a `varint` through zigzag: a whole number of `i32`, never -0 |
//! | 6 | float | 8 bytes, IEEE 754, least significant byte first; one form for a NaN |
//! | 7 | text | `text` |
//! | 8 | object | a `varint` count, then each key as `text` and its value, in the order written |
//! | 9 | array | a `varint` count, then each value |
//! | 10 | bytes | `bytes` |
//!
//! An object's keys stay in the order JavaScript gave them, and a new key
//! goes after the others (SHAPES 4, question 2).
//!
//! **The float holds no float.** The crate has no float type: a float is
//! its 8 bytes, read as a `u64` of bits, and its checks read the bits as
//! bits. Its one legal form (SHAPES 4) makes two values held by value the
//! same by `Object.is` exactly when their bytes are the same: a NaN is
//! legal only as [`NAN`], so any two NaNs have the same bytes, and -0 is a
//! float where 0 is an int, so the two never have the same bytes.
//!
//! **One legal form.** A value has one form in bytes, so a strict read shows
//! bytes canonical (SHAPES 1). The strict read, [`Reader::value`], refuses
//! by name, and leaves the reader where it was:
//! - tag 0, which is never a value ([`Refused::BadTag`]);
//! - a tag past the base set, 11 and up ([`PAST_BASE`]), whose body's
//!   length fits ([`Refused::MustUnderstand`]). Such a tag is followed by a
//!   `varint` length of its body, so a reader can step over it, but every
//!   value tag must be understood (SHAPES 11.2, 11.11), and this reader
//!   knows none past the base set: tags 11 to 13 are kept by name with no
//!   layout yet. A length or body that does not read is refused as a
//!   `bytes` read refuses it (a length longer than its shortest form, or
//!   bytes that end too soon);
//! - a float that holds a whole number of `i32` other than -0
//!   ([`Refused::IntAsFloat`]): tag 5 is its one legal form;
//! - a NaN in other bits than [`NAN`] ([`Refused::OtherNan`]): `Object.is`
//!   reads any two NaNs as the same, so a NaN has one form;
//! - an int past `i32` ([`Refused::IntTooBig`]): JavaScript's encoder writes
//!   such a number as a float;
//! - an object that names one key twice ([`Refused::DuplicateKey`]): a
//!   JavaScript object keeps one of them, so the bytes would have two forms.
//!   The first 16 keys of an object are compared pair by pair; past 16, where
//!   each key sits is kept in a room the caller gives, [`Keys`], and sorted
//!   once the object ends. A room kept between reads keeps its block, so a
//!   strict read once warm makes no heap call, however wide the object;
//! - more than [`DEPTH_MAX`] objects and arrays one inside another
//!   ([`Refused::TooDeep`]; SHAPES 1: "a value nests at most 60 deep");
//! - as every read does, a `varint` longer than its shortest form, a text
//!   that is not UTF-8, and bytes that end too soon.
//!
//! **The other reads** are for bytes already read strictly, such as a row's
//! in the row store. They check the structure only, not that a text is
//! UTF-8 or that keys differ: [`Reader::skip_value`] steps over one value,
//! [`depth`] says how deep one value nests, [`part`] reads a value's head,
//! and [`Fields`] and [`Items`] walk an object's or an array's members. They
//! never panic and never read past the end either: what does not parse is
//! refused by name.
//!
//! [`equals`] compares two values deeply, an object's keys in any order, as
//! the `equals` guard does (`field-guards.1`), and [`equals_in`] the same
//! in the caller's room. [`by_value`] says whether
//! JavaScript compares a value by what it holds, as `Object.is` does, which
//! the edits need. [`Reader::value_tags`] reads a value and says which
//! tags it holds, at any depth, from the same walk: a change keeps them
//! ([`crate::change::Change::holds`]), so the kernel knows whether a value
//! holds bytes with no second walk.

use alloc::string::String;
use alloc::vec::Vec;

use crate::num::{ix, ix64, len64, put_int, put_varint, Reader};
use crate::text::{put_bytes, put_text};
use crate::Refused;

/// Tag 1: null.
pub const NULL: u8 = 1;
/// Tag 2: undefined.
pub const UNDEFINED: u8 = 2;
/// Tag 3: false.
pub const FALSE: u8 = 3;
/// Tag 4: true.
pub const TRUE: u8 = 4;
/// Tag 5: a whole number of `i32`, as a `varint` through zigzag.
pub const INT: u8 = 5;
/// Tag 6: a float, its 8 bytes of IEEE 754 as a `u64`.
pub const FLOAT: u8 = 6;
/// Tag 7: a `text`.
pub const TEXT: u8 = 7;
/// Tag 8: an object.
pub const OBJECT: u8 = 8;
/// Tag 9: an array.
pub const ARRAY: u8 = 9;
/// Tag 10: `bytes`.
pub const BYTES: u8 = 10;
/// The first tag past the base set (SHAPES 11.2). A tag from it up is
/// followed by a `varint` length of its body; this reader knows none of
/// them, and every value tag must be understood, so each whose body's
/// length fits is refused, [`Refused::MustUnderstand`].
pub const PAST_BASE: u8 = 11;

/// The one legal form of a NaN (SHAPES 4): the quiet NaN, its sign clear,
/// with no payload.
pub const NAN: u64 = 0x7ff8_0000_0000_0000;

/// A float's exponent bits, and the exponent of 1 in them.
const EXP_BITS: u64 = 0x7ff;
const EXP_ONE: u64 = 1023;

/// A float's fraction: its low 52 bits.
const FRACTION: u64 = (1 << 52) - 1;

/// The most objects and arrays a value holds one inside another (SHAPES 1).
/// A scalar nests 0 deep, `{}` and `[1]` 1 deep, `{"a": []}` 2 deep.
pub const DEPTH_MAX: u32 = 60;

/// How many keys of one object the strict read compares pair by pair, and
/// [`equals_in`] looks up one by one. Past this the strict read sorts the
/// keys in the room its caller gives ([`Keys`]), and [`equals_in`] sorts
/// the other object's members there and looks keys up by halves.
const FEW_KEYS: u32 = 16;

/// A value as a tree, to write and to read back whole.
///
/// An int is an `i32`, and a float its bits. It can hold a key twice, nest
/// deeper than [`DEPTH_MAX`], or hold a float in a form that is not legal:
/// [`put_value`] writes those bytes, and the strict read refuses them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Tag 1.
    Null,
    /// Tag 2.
    Undefined,
    /// Tag 3 or 4.
    Bool(bool),
    /// Tag 5.
    Int(i32),
    /// Tag 6: the float's bits, as `f64::to_bits` gives them.
    Float(u64),
    /// Tag 7.
    Text(String),
    /// Tag 8: the fields, in their order.
    Object(Vec<(String, Value)>),
    /// Tag 9.
    Array(Vec<Value>),
    /// Tag 10.
    Bytes(Vec<u8>),
}

/// Appends `v`.
pub fn put_value(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Null => out.push(NULL),
        Value::Undefined => out.push(UNDEFINED),
        Value::Bool(false) => out.push(FALSE),
        Value::Bool(true) => out.push(TRUE),
        Value::Int(n) => {
            out.push(INT);
            put_int(out, i64::from(*n));
        }
        Value::Float(bits) => {
            out.push(FLOAT);
            out.extend_from_slice(&bits.to_le_bytes());
        }
        Value::Text(s) => {
            out.push(TEXT);
            put_text(out, s);
        }
        Value::Object(fields) => {
            out.push(OBJECT);
            put_varint(out, len64(fields));
            for (key, v) in fields {
                put_text(out, key);
                put_value(out, v);
            }
        }
        Value::Array(items) => {
            out.push(ARRAY);
            put_varint(out, len64(items));
            for v in items {
                put_value(out, v);
            }
        }
        Value::Bytes(b) => {
            out.push(BYTES);
            put_bytes(out, b);
        }
    }
}

/// Whether JavaScript compares the value `v` by what it holds, as
/// `Object.is` does: null, undefined, the booleans, a number (an int or a
/// float) and a text. An object, an array and bytes compare by which one
/// they are, so one written is never one already held.
///
/// Two values read strictly that this holds for are the same by
/// `Object.is` exactly when their bytes are the same: a NaN has one legal
/// form, so two NaNs have the same bytes, and -0 is a float where 0 is an
/// int (SHAPES 4).
#[inline]
#[must_use]
pub fn by_value(v: &[u8]) -> bool {
    matches!(v.first(), Some(&(NULL | UNDEFINED | FALSE | TRUE | INT | FLOAT | TEXT)))
}

/// Whether the float of bits `bits` is in its one legal form (SHAPES 4),
/// read from its bits alone: a NaN only as [`NAN`], and no whole number of
/// `i32` but -0.
///
/// # Errors
/// [`Refused::OtherNan`] for a NaN in other bits, and
/// [`Refused::IntAsFloat`] for a whole number of `i32` other than -0.
pub fn float_form(bits: u64) -> Result<(), Refused> {
    let exp = (bits >> 52) & EXP_BITS;
    let fraction = bits & FRACTION;
    if exp == EXP_BITS {
        // An infinity has no fraction; a NaN has one.
        return if fraction == 0 || bits == NAN { Ok(()) } else { Err(Refused::OtherNan) };
    }
    if whole_i32(bits >> 63 == 1, exp, fraction) {
        Err(Refused::IntAsFloat)
    } else {
        Ok(())
    }
}

/// Whether the finite float of sign `minus`, exponent bits `exp` and
/// fraction `fraction` is a whole number of `i32` other than -0. Its value
/// is `1.fraction` times `2^(exp - 1023)`, or `0.fraction` times
/// `2^-1022` when `exp` is 0.
fn whole_i32(minus: bool, exp: u64, fraction: u64) -> bool {
    if exp == 0 {
        // A zero, or a number below the smallest normal one: only +0 is
        // whole, and it is the int 0.
        return fraction == 0 && !minus;
    }
    if exp < EXP_ONE {
        // Between 0 and 1, not 0.
        return false;
    }
    match exp - EXP_ONE {
        // From 1 to below 2^31: whole when no bit of the fraction is worth
        // less than 1.
        e @ 0..=30 => fraction & ((1 << (52 - e)) - 1) == 0,
        // From 2^31 to below 2^32: only -2^31 is an `i32`.
        31 => minus && fraction == 0,
        _ => false,
    }
}

/// Room for the strict read's check that an object names no key twice.
///
/// The read compares an object's first 16 keys pair by pair, on the stack.
/// Past 16 it keeps here where each of the object's keys sits in its bytes,
/// and sorts them once the object ends, so the check costs `n log n` in the
/// keys, never `n * n`. An object inside another keeps its keys after the
/// outer one's and gives the room back when it ends.
///
/// The room is the caller's, and lasts between reads: once it has held as
/// many keys as a read needs, the read makes no heap call (the kernel's
/// design, 5.5, CP1). A new room makes none until an object past 16 keys
/// needs it.
///
/// [`equals_in`] keeps its members here too, in blocks of their own, once
/// two objects' keys are out of step: a member for each key, none for an
/// array's items. A room kept between compares keeps those blocks as
/// well, so a compare once warm makes no heap call; its caller may give
/// them back past a size ([`Keys::give_back_past`]).
#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// For each key kept: its first 16 bytes as a number, then where it
    /// starts and ends in its object's fields.
    kept: Vec<(u128, u64, u64)>,
    /// The members of `b` that [`equals_in`] keeps, and their blocks'
    /// heads. Each compare writes over what the last one left, so the block
    /// only grows, until its caller gives it back
    /// ([`Keys::give_back_past`]).
    members: Vec<Member>,
    /// The order by key of the members of each block past 16 keys: each
    /// key's first 8 bytes as a number, and its member's place.
    order: Vec<(u64, u32)>,
    /// Whether the members or the order grew since the last
    /// [`Keys::give_back_past`]: only then can they hold more than before.
    grown: bool,
}

impl Keys {
    /// An empty room. Making it makes no heap call.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Keys { kept: Vec::new(), members: Vec::new(), order: Vec::new(), grown: false }
    }

    /// How many keys the room holds without a heap call. A read never makes
    /// it smaller.
    #[inline]
    #[must_use]
    pub fn capacity(&self) -> u64 {
        u64::try_from(self.kept.capacity()).unwrap_or(u64::MAX)
    }

    /// The room's blocks in bytes: the keys a read keeps, and the members
    /// and the order a compare keeps. Neither a read nor a compare makes it
    /// smaller; only [`Keys::give_back_past`] does.
    #[must_use]
    pub fn room(&self) -> u64 {
        let kept = self.kept.capacity() * size_of::<(u128, u64, u64)>();
        u64::try_from(kept).unwrap_or(u64::MAX).saturating_add(self.compared())
    }

    /// The bytes of the blocks a compare keeps: the members and the order.
    /// A block holds at most `isize::MAX` bytes, so neither product nor
    /// their sum passes `usize::MAX`.
    #[inline]
    fn compared(&self) -> u64 {
        let members = self.members.capacity() * size_of::<Member>();
        let order = self.order.capacity() * size_of::<(u64, u32)>();
        u64::try_from(members + order).unwrap_or(u64::MAX)
    }

    /// Gives back the blocks a compare keeps, the members and the order,
    /// when together they hold more than `most` bytes, and says whether it
    /// did. No read and no compare calls it: a caller that keeps the room
    /// calls it after a compare, so one compare of a large value does not
    /// hold its block for good, while a compare under `most` keeps its
    /// block warm. The keys a strict read keeps stay as they are. It looks
    /// only when the blocks grew since its last call, so a caller passes
    /// the same `most` each time; and it is inlined, so a compare that
    /// grew nothing pays a load and a branch for it.
    #[inline]
    pub fn give_back_past(&mut self, most: u64) -> bool {
        if !self.grown {
            return false;
        }
        self.grown = false;
        if self.compared() <= most {
            return false;
        }
        self.give_back();
        true
    }

    /// Gives the compare's blocks back.
    #[cold]
    #[inline(never)]
    fn give_back(&mut self) {
        self.members.clear();
        self.members.shrink_to(0);
        self.order.clear();
        self.order.shrink_to(0);
    }

    /// Where the next object's keys will start.
    fn mark(&self) -> u64 {
        len64(&self.kept)
    }

    /// Keeps `key`, which sits at `at` in its object's fields.
    fn keep(&mut self, key: &[u8], at: u64) {
        self.kept.push((first16(key), at, at.saturating_add(len64(key))));
    }

    /// Whether the keys kept since `mark` name one twice, read in the
    /// object's `fields`; then gives their room back. The sort compares
    /// two keys' first 16 bytes as numbers, and reads their bytes only
    /// when those are the same.
    fn twice_since(&mut self, mark: u64, fields: &[u8]) -> bool {
        let key = |&(_, at, end): &(u128, u64, u64)| fields.get(ix64(at)..ix64(end)).unwrap_or_default();
        let kept = self.kept.get_mut(ix64(mark)..).unwrap_or_default();
        kept.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| key(a).cmp(key(b))));
        let twice = kept.windows(2).any(|w| matches!(w, [a, b] if a.0 == b.0 && key(a) == key(b)));
        self.kept.truncate(ix64(mark));
        twice
    }
}

/// A key's first 16 bytes as one number, with zeros past its end. Two keys
/// in the order of these numbers are in the order of their bytes, and only
/// keys whose numbers are equal need their bytes read.
#[inline]
fn first16(key: &[u8]) -> u128 {
    let mut head = [0u8; 16];
    let n = key.len().min(head.len());
    if let (Some(to), Some(from)) = (head.get_mut(..n), key.get(..n)) {
        to.copy_from_slice(from);
    }
    u128::from_be_bytes(head)
}

/// A key's first 8 bytes as a number, zeros past its end: the compare's
/// order of a block's keys, before the whole key ([`Compare::put_in_order`]).
fn first8(key: &[u8]) -> u64 {
    let mut head = [0u8; 8];
    let n = key.len().min(head.len());
    if let (Some(to), Some(from)) = (head.get_mut(..n), key.get(..n)) {
        to.copy_from_slice(from);
    }
    u64::from_be_bytes(head)
}

/// How a walk reads: strictly, for bytes from outside, with a room for the
/// keys it has seen; or by structure, for bytes already read strictly.
pub(crate) enum Check<'k> {
    Strict(&'k mut Keys),
    Structure,
}

impl Check<'_> {
    /// The same check, for a value inside this one.
    fn inner(&mut self) -> Check<'_> {
        match self {
            Check::Strict(keys) => Check::Strict(keys),
            Check::Structure => Check::Structure,
        }
    }
}

/// What a walk of one value found: how deep the value nests, and which
/// tags it holds at any depth, tag `t` as bit `t`.
#[derive(Clone, Copy, Debug, Default)]
struct Walked {
    deep: u32,
    tags: u16,
}

impl Walked {
    /// A value of tag `tag` that holds `inner`: one deeper, with its tags.
    fn around(tag: u8, inner: Walked) -> Walked {
        Walked { deep: inner.deep + 1, tags: inner.tags | bit(tag) }
    }

    /// Two members of one value, taken together.
    fn with(self, other: Walked) -> Walked {
        Walked { deep: self.deep.max(other.deep), tags: self.tags | other.tags }
    }
}

/// Tag `tag`'s bit in [`Walked::tags`]: a value tag is 1 to 10.
#[inline]
const fn bit(tag: u8) -> u16 {
    1 << (tag & 15)
}

/// Reads one value from the front of `r`, which sits inside `around`
/// objects and arrays, and gives how deep the value itself nests and which
/// tags it holds. A refusal may leave `r` moved: callers walk a copy.
fn walk(r: &mut Reader<'_>, around: u32, mut check: Check<'_>) -> Result<Walked, Refused> {
    let tag = r.u8()?;
    let flat = Walked { deep: 0, tags: bit(tag) };
    match tag {
        NULL | UNDEFINED | FALSE | TRUE => Ok(flat),
        INT => {
            if r.varint()? > u64::from(u32::MAX) {
                Err(Refused::IntTooBig)
            } else {
                Ok(flat)
            }
        }
        FLOAT => float_form(r.u64()?).map(|()| flat),
        TEXT => {
            match check {
                Check::Strict(_) => r.text().map(|_| ())?,
                Check::Structure => r.bytes().map(|_| ())?,
            }
            Ok(flat)
        }
        BYTES => r.bytes().map(|_| flat),
        OBJECT | ARRAY => {
            if around >= DEPTH_MAX {
                return Err(Refused::TooDeep);
            }
            let count = r.varint()?;
            if let (OBJECT, Check::Strict(keys)) = (tag, &mut check) {
                return fields(r, around, count, keys).map(|inner| Walked::around(tag, inner));
            }
            let mut inner = Walked::default();
            for _ in 0..count {
                if tag == OBJECT {
                    r.bytes()?;
                }
                inner = inner.with(walk(r, around + 1, check.inner())?);
            }
            Ok(Walked::around(tag, inner))
        }
        PAST_BASE.. => Err(past_base(r)),
        _ => Err(Refused::BadTag),
    }
}

/// The bytes past the front value of `rest`, stepped over as [`walk`] with
/// [`Check::Structure`] reads it, for a caller that wants its end alone. A
/// read or a write of a field steps over each value before it, so what a big
/// row costs is spent here: a member that holds nothing takes no call, and
/// the bytes left go from one to the next with no write to memory.
#[inline]
fn past(rest: &[u8], around: u32) -> Result<&[u8], Refused> {
    let mut r = Reader::new(rest);
    match r.u8()? {
        NULL | UNDEFINED | FALSE | TRUE => {}
        // Most ints take a byte or two.
        INT => match r.rest() {
            [0..0x80, ..] => _ = r.u8()?,
            [_, 1..0x80, ..] => _ = r.u16()?,
            _ if r.varint()? > u64::from(u32::MAX) => return Err(Refused::IntTooBig),
            _ => {}
        },
        TEXT | BYTES => _ = r.bytes()?,
        FLOAT => float_form(r.u64()?)?,
        tag @ (OBJECT | ARRAY) => return past_members(r, tag == OBJECT, around),
        PAST_BASE.. => return Err(past_base(&mut r)),
        _ => return Err(Refused::BadTag),
    }
    Ok(r.rest())
}

/// As [`past`], for an object or an array, from its count on.
fn past_members(mut r: Reader<'_>, keyed: bool, around: u32) -> Result<&[u8], Refused> {
    if around >= DEPTH_MAX {
        return Err(Refused::TooDeep);
    }
    let count = r.varint()?;
    let mut rest = r.rest();
    for _ in 0..count {
        if keyed {
            let mut key = Reader::new(rest);
            key.bytes()?;
            rest = key.rest();
        }
        rest = past(rest, around + 1)?;
    }
    Ok(rest)
}

/// A value of a tag past the base set, its tag read: why it is refused. Its
/// body's length and the body are read as `bytes` are, so a body that does
/// not fit is refused as bytes that end too soon are; one that fits, as a
/// tag this reader must understand and does not (SHAPES 11.2, 11.11).
fn past_base(r: &mut Reader<'_>) -> Refused {
    match r.bytes() {
        Ok(_) => Refused::MustUnderstand,
        Err(e) => e,
    }
}

/// Reads an object's `count` fields strictly, from the front of `r`, after
/// its count: each key a text, no key twice, each value strictly. Gives how
/// deep the deepest value nests, and the tags they hold.
fn fields(r: &mut Reader<'_>, around: u32, count: u64, keys: &mut Keys) -> Result<Walked, Refused> {
    // The object's fields, and every byte after: a key kept in the room is
    // kept by where it sits in these.
    let all = r.rest();
    let place = |r: &Reader<'_>, key: &[u8]| len64(all) - r.left() - len64(key);
    let mut few: [(&[u8], u64); ix(FEW_KEYS)] = [(&[], 0); ix(FEW_KEYS)];
    let mut seen = 0u64;
    let mark = keys.mark();
    let mut inner = Walked::default();
    for _ in 0..count {
        let key = r.text()?.as_bytes();
        let at = place(r, key);
        if seen < u64::from(FEW_KEYS) {
            let (before, from) = few.split_at_mut(ix64(seen));
            if before.iter().any(|&(k, _)| k == key) {
                return Err(Refused::DuplicateKey);
            }
            if let Some(slot) = from.first_mut() {
                *slot = (key, at);
            }
        } else {
            if seen == u64::from(FEW_KEYS) {
                for (k, at) in few {
                    keys.keep(k, at);
                }
            }
            keys.keep(key, at);
        }
        seen += 1;
        inner = inner.with(walk(r, around + 1, Check::Strict(keys))?);
    }
    if seen > u64::from(FEW_KEYS) && keys.twice_since(mark, all) {
        return Err(Refused::DuplicateKey);
    }
    Ok(inner)
}

impl<'a> Reader<'a> {
    /// One value, read strictly: its bytes. `keys` is the room for an
    /// object's keys past its first 16 ([`Keys`]); a room kept between
    /// reads keeps its block.
    ///
    /// # Errors
    /// [`Refused::BadTag`], [`Refused::IntAsFloat`], [`Refused::OtherNan`],
    /// [`Refused::IntTooBig`], [`Refused::DuplicateKey`] and
    /// [`Refused::TooDeep`] for a value SHAPES 4 makes illegal,
    /// [`Refused::MustUnderstand`] for a tag past the base set, and as
    /// [`Reader::varint`] and [`Reader::text`] for its parts. A refused read
    /// leaves the reader where it was.
    #[inline]
    pub fn value(&mut self, keys: &mut Keys) -> Result<&'a [u8], Refused> {
        self.walked(Check::Strict(keys)).map(|(v, _)| v)
    }

    /// One value, read as [`Reader::value`] reads it: its bytes, and which
    /// tags it holds at any depth, its own among them, tag `t` as bit `t`
    /// of the `u16`. The tags come from the read's own walk, so knowing
    /// them costs no second walk (the kernel's design, 5.6).
    ///
    /// # Errors
    /// As [`Reader::value`].
    #[inline]
    pub fn value_tags(&mut self, keys: &mut Keys) -> Result<(&'a [u8], u16), Refused> {
        self.walked(Check::Strict(keys)).map(|(v, w)| (v, w.tags))
    }

    /// Steps over one value by its structure, for bytes already read
    /// strictly: its bytes. It does not check that a text is UTF-8 or that
    /// an object's keys differ.
    ///
    /// # Errors
    /// As [`Reader::value`], but for [`Refused::NotUtf8`] and
    /// [`Refused::DuplicateKey`].
    #[inline]
    pub fn skip_value(&mut self) -> Result<&'a [u8], Refused> {
        let r = Reader::new(past(self.rest(), 0)?);
        let v = r.since(*self);
        *self = r;
        Ok(v)
    }

    /// One value, read as `check` says, [`Reader::value`] or
    /// [`Reader::skip_value`], with the tags it holds, as
    /// [`Reader::value_tags`] gives them.
    #[inline]
    pub(crate) fn value_tags_as(&mut self, check: Check<'_>) -> Result<(&'a [u8], u16), Refused> {
        self.walked(check).map(|(v, w)| (v, w.tags))
    }

    /// One value, read strictly, as a tree. It makes the tree, so it
    /// allocates, and it brings its own room for the keys.
    ///
    /// # Errors
    /// As [`Reader::value`].
    pub fn value_tree(&mut self) -> Result<Value, Refused> {
        let mut r = *self;
        let bytes = r.value(&mut Keys::new())?;
        let tree = tree(&mut Reader::new(bytes))?;
        *self = r;
        Ok(tree)
    }

    /// One value's bytes, how deep it nests and which tags it holds. A
    /// strict read starts with its room empty: a refused read may leave
    /// keys kept in it.
    fn walked(&mut self, mut check: Check<'_>) -> Result<(&'a [u8], Walked), Refused> {
        if let Check::Strict(keys) = &mut check {
            keys.kept.clear();
        }
        let mut r = *self;
        let w = walk(&mut r, 0, check)?;
        let v = r.since(*self);
        *self = r;
        Ok((v, w))
    }
}

/// How deep the one value in `v` nests: how many objects and arrays it
/// holds one inside another. Read by structure.
///
/// # Errors
/// As [`Reader::skip_value`], and [`Refused::Trailing`] when bytes follow
/// the value.
pub fn depth(v: &[u8]) -> Result<u32, Refused> {
    let mut r = Reader::new(v);
    let (_, w) = r.walked(Check::Structure)?;
    if r.is_done() {
        Ok(w.deep)
    } else {
        Err(Refused::Trailing)
    }
}

/// The tree of a value read strictly already.
fn tree(r: &mut Reader<'_>) -> Result<Value, Refused> {
    Ok(match r.u8()? {
        NULL => Value::Null,
        UNDEFINED => Value::Undefined,
        FALSE => Value::Bool(false),
        TRUE => Value::Bool(true),
        INT => Value::Int(i32::try_from(r.int()?).map_err(|_| Refused::IntTooBig)?),
        FLOAT => Value::Float(r.u64()?),
        TEXT => Value::Text(String::from(r.text()?)),
        BYTES => Value::Bytes(r.bytes()?.to_vec()),
        OBJECT => {
            let count = r.varint()?;
            let mut fields = Vec::new();
            for _ in 0..count {
                let key = String::from(r.text()?);
                fields.push((key, tree(r)?));
            }
            Value::Object(fields)
        }
        ARRAY => {
            let count = r.varint()?;
            let mut items = Vec::new();
            for _ in 0..count {
                items.push(tree(r)?);
            }
            Value::Array(items)
        }
        PAST_BASE.. => return Err(past_base(r)),
        _ => return Err(Refused::BadTag),
    })
}

/// A value's head, for a walk one level at a time: its kind, what a scalar
/// holds, and an object's or an array's members still to read.
#[derive(Clone, Copy, Debug)]
pub enum Part<'a> {
    /// Tag 1.
    Null,
    /// Tag 2.
    Undefined,
    /// Tag 3 or 4.
    Bool(bool),
    /// Tag 5.
    Int(i32),
    /// Tag 6: the float's bits.
    Float(u64),
    /// Tag 7.
    Text(&'a str),
    /// Tag 8.
    Object(Fields<'a>),
    /// Tag 9.
    Array(Items<'a>),
    /// Tag 10.
    Bytes(&'a [u8]),
}

/// The head of the value at the front of `v`. A text is checked as UTF-8,
/// and a float's form; an object's or an array's members are read as they
/// are walked.
///
/// # Errors
/// As [`Reader::skip_value`] for the head, and [`Refused::NotUtf8`] for a
/// text.
pub fn part(v: &[u8]) -> Result<Part<'_>, Refused> {
    let mut r = Reader::new(v);
    Ok(match r.u8()? {
        NULL => Part::Null,
        UNDEFINED => Part::Undefined,
        FALSE => Part::Bool(false),
        TRUE => Part::Bool(true),
        INT => Part::Int(i32::try_from(r.int()?).map_err(|_| Refused::IntTooBig)?),
        FLOAT => {
            let bits = r.u64()?;
            float_form(bits)?;
            Part::Float(bits)
        }
        TEXT => Part::Text(r.text()?),
        BYTES => Part::Bytes(r.bytes()?),
        OBJECT => Part::Object(Fields { left: r.varint()?, r }),
        ARRAY => Part::Array(Items { left: r.varint()?, r }),
        PAST_BASE.. => return Err(past_base(&mut r)),
        _ => return Err(Refused::BadTag),
    })
}

/// An object's fields, in their order: each its key and its value's bytes,
/// read by structure. After a refusal the walk ends.
#[derive(Clone, Copy, Debug)]
pub struct Fields<'a> {
    left: u64,
    r: Reader<'a>,
}

impl<'a> Fields<'a> {
    /// How many fields are left to walk.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The value of the first field left whose key is `name`, or `None`.
    ///
    /// # Errors
    /// As [`Reader::skip_value`], for a field before it.
    pub fn find(self, name: &[u8]) -> Result<Option<&'a [u8]>, Refused> {
        self.seek(name)?.map(|v| Reader::new(v).skip_value()).transpose()
    }

    /// As [`Fields::find`], with no walk to the value's end: the bytes from
    /// it on.
    ///
    /// # Errors
    /// As [`Fields::find`].
    pub(crate) fn seek(self, name: &[u8]) -> Result<Option<&'a [u8]>, Refused> {
        self.stop_at(name).map(|(there, rest)| there.then_some(rest))
    }

    /// Whether `name` is a key, and the bytes from its value on, or else
    /// those past the last field.
    ///
    /// # Errors
    /// As [`Fields::find`].
    pub(crate) fn stop_at(self, name: &[u8]) -> Result<(bool, &'a [u8]), Refused> {
        let mut rest = self.r.rest();
        for _ in 0..self.left {
            let mut r = Reader::new(rest);
            let key = r.bytes()?;
            if key == name {
                return Ok((true, r.rest()));
            }
            rest = past(r.rest(), 0)?;
        }
        Ok((false, rest))
    }

    /// The bytes from the first field left on.
    pub(crate) const fn rest(&self) -> &'a [u8] {
        self.r.rest()
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(&'a str, &'a [u8]), Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        let mut r = self.r;
        let field = r.text().and_then(|key| Ok((key, r.skip_value()?)));
        match field {
            Ok(_) => {
                self.r = r;
                self.left -= 1;
            }
            Err(_) => self.left = 0,
        }
        Some(field)
    }
}

/// An array's items, in their order, each its bytes, read by structure.
/// After a refusal the walk ends.
#[derive(Clone, Copy, Debug)]
pub struct Items<'a> {
    left: u64,
    r: Reader<'a>,
}

impl<'a> Items<'a> {
    /// How many items are left to walk.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The bytes from item `i` on, with no walk to its end; `None` past the
    /// last.
    ///
    /// # Errors
    /// As [`Reader::skip_value`], for an item before it.
    pub(crate) fn seek(self, i: u64) -> Result<Option<&'a [u8]>, Refused> {
        if i >= self.left {
            return Ok(None);
        }
        self.stop_at(i).map(|(_, rest)| Some(rest))
    }

    /// Whether the item `i` is there, and the bytes from it on, or else those
    /// past the last item.
    ///
    /// # Errors
    /// As [`Fields::find`].
    pub(crate) fn stop_at(self, i: u64) -> Result<(bool, &'a [u8]), Refused> {
        let mut rest = self.r.rest();
        for _ in 0..i.min(self.left) {
            rest = past(rest, 0)?;
        }
        Ok((i < self.left, rest))
    }

    /// The bytes from the first item left on.
    pub(crate) const fn rest(&self) -> &'a [u8] {
        self.r.rest()
    }
}

impl<'a> Iterator for Items<'a> {
    type Item = Result<&'a [u8], Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        let item = self.r.skip_value();
        if item.is_ok() {
            self.left -= 1;
        } else {
            self.left = 0;
        }
        Some(item)
    }
}

/// Whether `a` and `b`, two values read strictly, are equal as the `equals`
/// guard compares them (`field-guards.1`): deeply; an object's keys in any
/// order; a field that holds undefined is a field. It brings a room of its
/// own; [`equals_in`] is the same compare in the caller's room. Bytes that
/// do not parse equal no other bytes.
#[must_use]
pub fn equals(a: &[u8], b: &[u8]) -> bool {
    equals_in(a, b, &mut Keys::new())
}

/// Whether `a` and `b`, two values read strictly, are equal, as [`equals`]
/// says, in the room `keys` (the strict read's room for keys; a room kept
/// between calls keeps its block, so a compare once warm makes no heap
/// call).
///
/// **How** (spec/SURFACE.md 5.11). It walks two objects in step, the faster
/// form SHAPES 4 names, so values whose keys keep their order pay nothing
/// more. At the first key out of step in an object, `b`'s fields left,
/// with every value below them, are read once into the room: a block for
/// each object, its head and a member for each field, which says where
/// the key and the value sit and, for a value that holds objects, where
/// their blocks are; an array keeps no member, since its items are in
/// order, so it costs the room nothing however long it is. An object past
/// 16 keys has its members put in order by key. Then `a`'s fields left
/// are walked once, each key looked up there (one by one in up to 16
/// members, from the place it would hold in step; by halves past that),
/// and each value compared against the member found: a scalar by its
/// bytes, which one legal form makes enough (SHAPES 4); an object by its
/// block; an array item by item in step with `b`'s, an object among them
/// by the next block below the array. So `a` is read once, `b` once to
/// keep it and its arrays' items once more to compare them, a value found
/// is never walked again, and a deep row costs what a strict read of it
/// does, a few times over, never a walk a level. E3, the unit test at
/// this file's end, pins that by the bytes every reader steps over, which
/// the compare does not count itself: at most twice what the two values
/// hold. `tests/equals_time.rs` reads the bar of 5 (V5-70). A member or a
/// head is 16 bytes, each place a `u32`: so `b` past `u32::MAX` bytes,
/// past any value fero holds (a row is at most 64 MiB), equals only the
/// same bytes. Past 16 keys a key's place in the order is 16 bytes more:
/// its first 8 bytes as a number, which most keys differ by, and its
/// member.
///
/// A member found is taken, and a key that finds a member taken equals
/// nothing: so bytes that name a key twice equal nothing a strict read
/// takes, though `equals` reads by structure.
#[must_use]
pub fn equals_in(a: &[u8], b: &[u8], keys: &mut Keys) -> bool {
    if a == b {
        return true;
    }
    // One legal form: equal values have the same length, whatever the
    // order of their keys.
    if a.len() != b.len() {
        return false;
    }
    // Places in `b` are kept as `u32`s: past that, bytes not the same are
    // not equal (a row fero holds is at most 64 MiB).
    if u32::try_from(b.len()).is_err() {
        return false;
    }
    let mut cx = Compare { b, keys, top: 0, order: 0 };
    let (mut ra, mut rb) = (Reader::new(a), Reader::new(b));
    cx.same(&mut ra, &mut rb, 0) && ra.is_done() && rb.is_done()
}

/// One slot of the room [`equals_in`] keeps once two objects are out of
/// step: a member of an object in `b`, or a block's head. Each place in
/// `b` is a `u32`, so a slot is 16 bytes ([`equals_in`] takes `b` of at
/// most `u32::MAX` bytes into the room).
///
/// An object's block is its head, then a member a field, in `b`'s order.
/// A member says where its key starts (it ends where the value starts),
/// where its value starts, at its tag, and: a scalar's end in `b`; an
/// object's head in the room; for an array, where the blocks of the
/// objects inside it start in the room, one after another in `b`'s order,
/// since an array's items are walked in step and keep no member. A head
/// says where its object ends in `b` (`key`), where the blocks below it end
/// in the room (`at`), and, past 16 keys, where its keys' order starts in
/// [`Keys`]' order (`to`).
#[derive(Clone, Copy, Debug)]
struct Member {
    key: u32,
    at: u32,
    to: u32,
    /// Whether a key of `a` found it already.
    taken: bool,
}

/// A slot not filled in yet.
const BLANK: Member = Member { key: 0, at: 0, to: 0, taken: false };

/// One compare: `b`'s bytes, which the slots' places are in, the room, and
/// how many slots and how much of the order this compare holds. A slot past
/// that is one an earlier compare left, written over before it is read.
struct Compare<'b, 'k> {
    b: &'b [u8],
    keys: &'k mut Keys,
    top: u32,
    order: u32,
}

impl<'b> Compare<'b, '_> {
    /// Where `r`, a reader of `b`, stands in `b`. `b` fits a `u32`.
    fn at(&self, r: &Reader<'_>) -> u32 {
        u32::try_from(len64(self.b) - r.left()).unwrap_or(u32::MAX)
    }

    /// The bytes of `b` from `from` to `to`; none if that is not in `b`.
    fn bytes(&self, from: u32, to: u32) -> &[u8] {
        self.b.get(ix(from)..ix(to)).unwrap_or(&[])
    }

    /// A reader of `b` from `from`.
    fn reader(&self, from: u32) -> Reader<'b> {
        Reader::new(self.b.get(ix(from)..).unwrap_or(&[]))
    }

    /// A block of `count` slots at the top of the room, which grows to hold
    /// it: where it starts and ends. Its slots are written as they are
    /// kept, each whole. `None` past one slot a byte of `b`: a field and an
    /// object are each two bytes at least, so bytes read strictly never ask
    /// that many, and bytes that claim more than they hold never grow the
    /// room past it.
    fn block(&mut self, count: u64) -> Option<(u32, u32)> {
        let first = self.top;
        let end = u64::from(first).checked_add(count).filter(|&end| end <= len64(self.b))?;
        let end = u32::try_from(end).ok()?;
        self.top = end;
        if len64(&self.keys.members) < u64::from(end) {
            self.keys.members.resize(ix(end), BLANK);
            self.keys.grown = true;
        }
        Some((first, end))
    }

    /// Slot `i` in the room, or a slot that matches nothing.
    fn member(&self, i: u32) -> Member {
        self.keys.members.get(ix(i)).copied().unwrap_or(BLANK)
    }

    /// Whether the values at the front of `a` and `b` are equal, each
    /// inside `around` objects and arrays, walked in step. When they are,
    /// both readers end after them.
    fn same(&mut self, a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {
        let (Ok(tag), Ok(other)) = (a.u8(), b.u8()) else { return false };
        if tag != other {
            return false;
        }
        match tag {
            NULL | UNDEFINED | FALSE | TRUE => true,
            INT => matches!((a.varint(), b.varint()), (Ok(x), Ok(y)) if x == y),
            FLOAT => matches!((a.u64(), b.u64()), (Ok(x), Ok(y)) if x == y),
            TEXT | BYTES => matches!((a.bytes(), b.bytes()), (Ok(x), Ok(y)) if x == y),
            ARRAY => {
                let (Ok(n), Ok(m)) = (a.varint(), b.varint()) else { return false };
                n == m && around < DEPTH_MAX && (0..n).all(|_| self.same(a, b, around + 1))
            }
            OBJECT => self.same_object(a, b, around),
            _ => false,
        }
    }

    /// Two objects' fields, after their tags, walked in step; from the
    /// first key out of step, `b`'s fields left are kept in the room and
    /// `a`'s looked up there.
    fn same_object(&mut self, a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {
        let (Ok(n), Ok(m)) = (a.varint(), b.varint()) else { return false };
        if n != m || around >= DEPTH_MAX {
            return false;
        }
        // In step: each key of a is the next key of b.
        let mut left = n;
        while left > 0 {
            let mut key_a = *a;
            let mut key_b = *b;
            let Ok(key) = key_a.bytes() else { return false };
            if key_b.bytes() != Ok(key) {
                break;
            }
            (*a, *b) = (key_a, key_b);
            if !self.same(a, b, around + 1) {
                return false;
            }
            left -= 1;
        }
        if left == 0 {
            return true;
        }
        // Out of step: b's fields left, and all below them, read once into
        // the room; then a's looked up there. The room is given back after.
        let (mark, order) = (self.top, self.order);
        let same = match self.keep_fields(b, left, around) {
            Some(head) => self.found_fields(a, head, left, around),
            None => false,
        };
        (self.top, self.order) = (mark, order);
        same
    }

    /// Keeps the `count` fields at the front of `b`, an object's inside
    /// `around` objects and arrays, as a block at the room's top, its head
    /// first, with every block below them after it; past 16 keys, their
    /// order by key. The head's place, or `None` if they do not parse.
    fn keep_fields(&mut self, b: &mut Reader<'_>, count: u64, around: u32) -> Option<u32> {
        // A field is at least two bytes, its key's length and its value's
        // tag: so a count past that is refused before the room grows.
        if count > b.left() / 2 {
            return None;
        }
        let (head, end) = self.block(count + 1)?;
        for i in head + 1..end {
            let key = b.bytes().ok()?;
            let at = self.at(b);
            let to = self.keep_value(b, around + 1)?;
            let key = at - u32::try_from(key.len()).ok()?;
            if let Some(m) = self.keys.members.get_mut(ix(i)) {
                *m = Member { key, at, to, taken: false };
            }
        }
        let order = if count > u64::from(FEW_KEYS) { self.put_in_order(head + 1, end)? } else { 0 };
        let (ends, below) = (self.at(b), self.top);
        if let Some(m) = self.keys.members.get_mut(ix(head)) {
            *m = Member { key: ends, at: below, to: order, taken: false };
        }
        Some(head)
    }

    /// The members from `first` to `end`, past 16, put in order by key in
    /// [`Keys`]' order, at its top: by the key's first 8 bytes as a number,
    /// then by the whole key. Where that order starts. Kept out of line,
    /// so a block of 16 keys or fewer pays nothing for it.
    #[inline(never)]
    fn put_in_order(&mut self, first: u32, end: u32) -> Option<u32> {
        let start = self.order;
        let stop = start.checked_add(end - first)?;
        self.order = stop;
        let bytes = self.b;
        let key = |m: &Member| bytes.get(ix(m.key)..ix(m.at)).unwrap_or(&[]);
        let (members, order) = (&self.keys.members, &mut self.keys.order);
        if len64(order) < u64::from(stop) {
            order.resize(ix(stop), (0, 0));
            self.keys.grown = true;
        }
        let block = order.get_mut(ix(start)..ix(stop)).unwrap_or(&mut []);
        for (slot, i) in block.iter_mut().zip(first..end) {
            let m = members.get(ix(i)).copied().unwrap_or(BLANK);
            *slot = (first8(key(&m)), i);
        }
        let key_of = |i: u32| members.get(ix(i)).map_or(&[][..], key);
        block.sort_unstable_by(|x, y| x.0.cmp(&y.0).then_with(|| key_of(x.1).cmp(key_of(y.1))));
        Some(start)
    }

    /// Keeps the value at the front of `b`, inside `around` objects and
    /// arrays, and every block below it: a scalar's end, an object's head,
    /// or for an array where the blocks of the objects inside it start.
    /// `None` if it does not parse.
    fn keep_value(&mut self, b: &mut Reader<'_>, around: u32) -> Option<u32> {
        let tag = b.u8().ok()?;
        match tag {
            NULL | UNDEFINED | FALSE | TRUE => {}
            INT => {
                b.varint().ok()?;
            }
            FLOAT => {
                b.u64().ok()?;
            }
            TEXT | BYTES => {
                b.bytes().ok()?;
            }
            OBJECT if around < DEPTH_MAX => {
                let count = b.varint().ok()?;
                return self.keep_fields(b, count, around);
            }
            ARRAY if around < DEPTH_MAX => {
                let count = b.varint().ok()?;
                // An item is at least its tag's byte.
                if count > b.left() {
                    return None;
                }
                let first = self.top;
                for _ in 0..count {
                    self.keep_value(b, around + 1)?;
                }
                return Some(first);
            }
            _ => return None,
        }
        Some(self.at(b))
    }

    /// Whether the `count` fields at the front of `a`, an object's inside
    /// `around` objects and arrays, are the block of members kept after
    /// the head `head`: each key found there, not found before, and its
    /// value the member's.
    fn found_fields(&mut self, a: &mut Reader<'_>, head: u32, count: u64, around: u32) -> bool {
        let Ok(count) = u32::try_from(count) else { return false };
        for i in 0..count {
            let Ok(key) = a.bytes() else { return false };
            let Some(found) = self.find(key, head, count, i) else { return false };
            let m = self.member(found);
            if m.taken {
                return false;
            }
            if let Some(m) = self.keys.members.get_mut(ix(found)) {
                m.taken = true;
            }
            if !self.same_as(a, m, around + 1) {
                return false;
            }
        }
        true
    }

    /// Where `key` is among the `count` members after the head `head`:
    /// looked at one by one up to 16, from `i`, where it sits when in step;
    /// by halves past that, in the block's order.
    fn find(&self, key: &[u8], head: u32, count: u32, i: u32) -> Option<u32> {
        let first = head + 1;
        if count <= FEW_KEYS {
            return (i..count).chain(0..i).map(|j| first + j).find(|&j| {
                let m = self.member(j);
                self.bytes(m.key, m.at) == key
            });
        }
        let start = self.member(head).to;
        let order = self.keys.order.get(ix(start)..ix(start + count)).unwrap_or(&[]);
        let wanted = first8(key);
        let key_of = |i: u32| {
            let m = self.member(i);
            self.bytes(m.key, m.at)
        };
        let below = |&(h, i): &(u64, u32)| h < wanted || (h == wanted && key_of(i) < key);
        let (h, found) = *order.get(order.partition_point(below))?;
        (h == wanted && key_of(found) == key).then_some(found)
    }

    /// Whether the value at the front of `a`, inside `around` objects and
    /// arrays, is the member `m`. When it is, `a` ends after it.
    fn same_as(&mut self, a: &mut Reader<'_>, m: Member, around: u32) -> bool {
        let Ok(tag) = a.u8() else { return false };
        if self.b.get(ix(m.at)) != Some(&tag) {
            return false;
        }
        match tag {
            OBJECT | ARRAY => {
                let mut b = self.reader(m.at + 1);
                let (Ok(n), Ok(count)) = (a.varint(), b.varint()) else { return false };
                if n != count || around >= DEPTH_MAX {
                    return false;
                }
                if tag == OBJECT {
                    return self.found_fields(a, m.to, n, around);
                }
                // An array's items in step, from the first block below it.
                let mut next = m.to;
                (0..n).all(|_| self.same_in(a, &mut b, &mut next, around + 1))
            }
            // A scalar: its bytes, the tag's among them, which one legal form
            // makes enough. So a's are taken as many as b's, and if they are
            // the same, a's value ends where they do.
            _ => {
                let Some(body) = m.to.checked_sub(m.at + 1) else { return false };
                let Ok(rest) = a.take(u64::from(body)) else { return false };
                self.bytes(m.at + 1, m.to) == rest
            }
        }
    }

    /// Whether the value at the front of `a` is the one at the front of
    /// `b`, an item of an array kept in the room, each inside `around`
    /// objects and arrays: walked in step, an object found by its block,
    /// the next of those below the array, `next`. When they are, both
    /// readers end after them, and `next` is the block after the item's.
    fn same_in(&mut self, a: &mut Reader<'_>, b: &mut Reader<'b>, next: &mut u32, around: u32) -> bool {
        let (Ok(tag), Ok(other)) = (a.u8(), b.u8()) else { return false };
        if tag != other {
            return false;
        }
        match tag {
            NULL | UNDEFINED | FALSE | TRUE => true,
            INT => matches!((a.varint(), b.varint()), (Ok(x), Ok(y)) if x == y),
            FLOAT => matches!((a.u64(), b.u64()), (Ok(x), Ok(y)) if x == y),
            TEXT | BYTES => matches!((a.bytes(), b.bytes()), (Ok(x), Ok(y)) if x == y),
            ARRAY => {
                let (Ok(n), Ok(m)) = (a.varint(), b.varint()) else { return false };
                n == m && around < DEPTH_MAX && (0..n).all(|_| self.same_in(a, b, next, around + 1))
            }
            OBJECT => {
                let (Ok(n), Ok(m)) = (a.varint(), b.varint()) else { return false };
                let head = *next;
                let h = self.member(head);
                if n != m || around >= DEPTH_MAX || !self.found_fields(a, head, n, around) {
                    return false;
                }
                // b's object is in the room: step to its end, and to the
                // block after the ones below it.
                (*b, *next) = (self.reader(h.key), h.at);
                true
            }
            _ => false,
        }
    }
}

// E3, the count of the bytes `equals` reads (spec/SURFACE.md 5.11). It is
// the crate's one unit test, since only this build keeps the count of bytes
// every reader steps over (`num.rs`, `STEPPED`): a count the compare does
// not make of itself, so a compare that steps past `b`'s values with a
// walk, a skip or a reader of its own counts them all the same. One test,
// so no other test's reads land in the count while it runs.
#[cfg(test)]
mod tests {
    use core::sync::atomic::Ordering;

    use super::{equals_in, Keys};
    use crate::num::{len64, STEPPED};

    /// The cases of the bar and the seeded deep pairs, from the integration
    /// tests' file, taken whole.
    mod equals_common {
        #![allow(dead_code)]

        use super::super::{put_value, Value, DEPTH_MAX};
        use alloc::format;
        use alloc::string::{String, ToString};
        use alloc::vec;
        use alloc::vec::Vec;

        include!("../tests/equals_common/shared.rs");
    }

    /// The answer of `equals_in(a, b, keys)`, and the bytes every reader
    /// stepped over while it ran.
    fn counted(a: &[u8], b: &[u8], keys: &mut Keys) -> (bool, u64) {
        let before = STEPPED.load(Ordering::Relaxed);
        let same = equals_in(a, b, keys);
        (same, STEPPED.load(Ordering::Relaxed) - before)
    }

    /// E3: on every case of the bar, both pairs, both ways round, and on
    /// E1's seeded deep values, `equals_in` steps over at most twice the
    /// bytes the two values hold: each byte of either is read a few times
    /// at most, never once a level, as a lookup that walks past `b`'s
    /// values would read a deep row's rest at each level. On an equal pair
    /// that is not the same bytes it reads all of `a` at least, so the
    /// count counts. Each of these turns it red: the code before the speed
    /// work (a deep row read about 60 times); the lookup of up to 16 keys
    /// that steps past `b`'s values with a walk by structure; the members
    /// made again at each object below the first out of step.
    #[test]
    fn e3_each_byte_is_read_a_few_times_at_most() {
        let mut room = Keys::new();
        let mut pairs = alloc::vec::Vec::new();
        for c in equals_common::cases() {
            pairs.push((c.a.clone(), c.b.clone(), Some(true)));
            pairs.push((c.b.clone(), c.a.clone(), Some(true)));
            pairs.push((c.a.clone(), c.changed.clone(), Some(false)));
            pairs.push((c.changed, c.a, Some(false)));
        }
        for p in equals_common::deep_pairs(300, false) {
            let (a, b) = (equals_common::enc(&p.v), equals_common::enc(&p.w));
            pairs.push((b.clone(), a.clone(), None));
            pairs.push((a, b, None));
        }
        let mut most = 0u64;
        for (a, b, want) in &pairs {
            let (same, read) = counted(a, b, &mut room);
            let held = len64(a) + len64(b);
            if let Some(want) = want {
                assert_eq!(same, *want);
            }
            // At most twice what the two hold, in thousandths of it.
            let share = read * 1_000 / held.max(1);
            most = most.max(share);
            assert_eq!((a.len(), b.len(), read, share <= 2_000), (a.len(), b.len(), read, true));
            if same && a != b {
                assert_eq!((a.len(), read >= len64(a)), (a.len(), true));
            }
        }
        // The count counts: an equal pair out of step reads its bytes.
        assert!(most >= 500);
    }
}
