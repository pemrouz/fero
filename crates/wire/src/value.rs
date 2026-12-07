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
//! Tags 9 and 10 came here in step A3, though the kernel's design had them
//! wait for step B11 with the float: the edits' laws (`edit.rs`) spread
//! bytes into keys and stop below an array, and their tests need values
//! that hold both. The float came at step B11.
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
//! - a tag SHAPES 4 does not give, 0 or 11 and up ([`Refused::BadTag`]).
//!   Tags 11 to 13 are kept by name with no layout yet, and every value tag
//!   must be understood (SHAPES 11.2), so all of them are refused here;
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
//! the `equals` guard does (`field-guards.1`). [`by_value`] says whether
//! JavaScript compares a value by what it holds, as `Object.is` does, which
//! the edits need. [`find_tag`] finds a tag at any depth of a value.
//! [`Reader::value_tags`] reads a value and says which tags it holds, at
//! any depth, from the same walk: a change keeps them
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
/// [`equals`] looks up one by one. Past this the strict read sorts the
/// keys in the room its caller gives ([`Keys`]), and [`equals`] sorts the
/// other object's fields in a list of its own, which allocates.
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
/// int (SHAPES 4; the kernel's design 7.2, closed at step B11).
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
#[derive(Debug, Default)]
pub struct Keys {
    /// For each key kept: its first 16 bytes as a number, then where it
    /// starts and ends in its object's fields.
    kept: Vec<(u128, u64, u64)>,
}

impl Keys {
    /// An empty room. Making it makes no heap call.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Keys { kept: Vec::new() }
    }

    /// How many keys the room holds without a heap call. A read never makes
    /// it smaller.
    #[inline]
    #[must_use]
    pub fn capacity(&self) -> u64 {
        u64::try_from(self.kept.capacity()).unwrap_or(u64::MAX)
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
        _ => Err(Refused::BadTag),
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
    /// [`Refused::TooDeep`] for a value SHAPES 4 makes illegal, and as [`Reader::varint`] and [`Reader::text`] for
    /// its parts. A refused read leaves the reader where it was.
    #[inline]
    pub fn value(&mut self, keys: &mut Keys) -> Result<&'a [u8], Refused> {
        self.walked(Check::Strict(keys)).map(|(v, _)| v)
    }

    /// One value, read as [`Reader::value`] reads it: its bytes, and which
    /// tags it holds at any depth, its own among them, tag `t` as bit `t`
    /// of the `u16`. The tags come from the read's own walk, so knowing
    /// them costs no second walk (the kernel's design, 5.6, cut 3).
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
        self.walked(Check::Structure).map(|(v, _)| v)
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

/// The first tag of `tags` anywhere in the one value in `v`, read by
/// structure: the value's own tag first, then each member in its order,
/// and what a member holds before the member after it.
///
/// The top tag is not enough to say what a value holds: an array or bytes
/// can sit inside an object. The judge asked this for tags 9 and 10 until
/// step B11, when it began to take them; a change read strictly now knows
/// its value's tags from the read ([`Reader::value_tags`]).
///
/// It stops at the first tag found, and reads no further.
///
/// # Errors
/// As [`Reader::skip_value`] for what it walks before a tag is found, and
/// [`Refused::Trailing`] when no tag is found and bytes follow the value.
pub fn find_tag(v: &[u8], tags: &[u8]) -> Result<Option<u8>, Refused> {
    let mut r = Reader::new(v);
    let found = find(&mut r, 0, tags)?;
    if found.is_none() && !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(found)
}

/// [`find_tag`] on the value at the front of `r`, which sits inside
/// `around` objects and arrays. When nothing is found, `r` ends after the
/// value.
fn find(r: &mut Reader<'_>, around: u32, tags: &[u8]) -> Result<Option<u8>, Refused> {
    let mut head = *r;
    let tag = head.u8()?;
    if tags.contains(&tag) {
        return Ok(Some(tag));
    }
    if tag != OBJECT && tag != ARRAY {
        walk(r, around, Check::Structure)?;
        return Ok(None);
    }
    if around >= DEPTH_MAX {
        return Err(Refused::TooDeep);
    }
    *r = head;
    for _ in 0..r.varint()? {
        if tag == OBJECT {
            r.bytes()?;
        }
        if let Some(found) = find(r, around + 1, tags)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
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
        let mut r = self.r;
        for _ in 0..self.left {
            let key = r.bytes()?;
            let v = r.skip_value()?;
            if key == name {
                return Ok(Some(v));
            }
        }
        Ok(None)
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

impl Items<'_> {
    /// How many items are left to walk.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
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
/// order; a field that holds undefined is a field. Bytes that do not parse
/// equal no other bytes.
///
/// It walks two objects in step, the faster form SHAPES 4 names. From the
/// first key out of step it looks each key left up in the other object: one
/// by one in an object of up to 16 keys, allocating nothing, and in a
/// sorted list of the other's fields past that, which allocates. So inside
/// one object its cost grows as `n log n` in the object's keys, never as
/// `n * n`.
///
/// A deep row costs more, and nothing bounds that yet. To find keys out of
/// step, the lookup walks past the other object's values, and the value it
/// finds is walked again when its own level is compared. In an object of up
/// to 16 keys that is up to 17 walks of a level's values (one per key left,
/// and one to end the object); past 16, one walk. So a row nested `d` deep,
/// with its keys out of step at every level, can cost on the order of
/// `17 * d` walks of its bytes where a strict read makes one, and `d` is at
/// most 60 (reasoned). What bounds it, and the bar that holds it, are open
/// until slice 4 runs this guard in the judge (`field-guards.1`;
/// crates/kernel/DESIGN.md 7.2).
#[must_use]
pub fn equals(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    // One legal form: equal values have the same length, whatever the
    // order of their keys.
    if a.len() != b.len() {
        return false;
    }
    let (mut ra, mut rb) = (Reader::new(a), Reader::new(b));
    same(&mut ra, &mut rb, 0) && ra.is_done() && rb.is_done()
}

/// Whether the values at the front of `a` and `b` are equal, each inside
/// `around` objects and arrays. When they are, both readers end after them.
fn same(a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {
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
            n == m && around < DEPTH_MAX && (0..n).all(|_| same(a, b, around + 1))
        }
        OBJECT => same_object(a, b, around),
        _ => false,
    }
}

/// Two objects' fields, after their tags.
fn same_object(a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {
    let (Ok(n), Ok(m)) = (a.varint(), b.varint()) else { return false };
    if n != m || around >= DEPTH_MAX {
        return false;
    }
    let body = *b;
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
        if !same(a, b, around + 1) {
            return false;
        }
        left -= 1;
    }
    if left == 0 {
        return true;
    }
    // Out of step: look each key left up among all of b's fields.
    if m <= u64::from(FEW_KEYS) {
        for _ in 0..left {
            let Ok(key) = a.bytes() else { return false };
            let mut look = body;
            let mut found = false;
            for _ in 0..m {
                let Ok(other) = look.bytes() else { return false };
                if other == key {
                    found = true;
                    break;
                }
                if walk(&mut look, around + 1, Check::Structure).is_err() {
                    return false;
                }
            }
            if !found || !same(a, &mut look, around + 1) {
                return false;
            }
        }
        // b's reader must end after its object.
        *b = body;
        for _ in 0..m {
            if b.bytes().is_err() || walk(b, around + 1, Check::Structure).is_err() {
                return false;
            }
        }
        return true;
    }
    // Past a few keys, sort b's fields once. Each is its key, its place,
    // and its value's bytes; the place breaks a tie, so a key found is the
    // first of its name, as the walk one by one finds it.
    let mut fields = Vec::new();
    let mut r = body;
    for at in 0..m {
        let Ok(key) = r.bytes() else { return false };
        let start = r;
        if walk(&mut r, around + 1, Check::Structure).is_err() {
            return false;
        }
        fields.push((key, at, r.since(start)));
    }
    fields.sort_unstable();
    for _ in 0..left {
        let Ok(key) = a.bytes() else { return false };
        let first = fields.partition_point(|&(other, _, _)| other < key);
        let Some(&(other, _, value)) = fields.get(first) else { return false };
        if other != key || !same(a, &mut Reader::new(value), around + 1) {
            return false;
        }
    }
    *b = r;
    true
}
