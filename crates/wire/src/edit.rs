//! The edits on value bytes: set a field inside a row, or remove one
//! (SHAPES 4, NOTES 50).
//!
//! A server holds each row as the bytes of one value, and applies a field
//! write or a field remove to those bytes. A client applies the same record
//! through `data`'s lane, to objects. The two must give the same row
//! (`fold-all.1`), so these edits copy what `data` 5 does: its `write` and
//! `remove` on a source, which call `leafAt`, `pathCopy` and `pathDelete`
//! in its `kernel/node.ts` (data 5 at `92b96c9`).
//!
//! **The laws** (NOTES 50, the kernel's design 3.6):
//! - A write that leaves the leaf as it was changes nothing: [`Edit::Same`].
//!   `data` 5 compares with `Object.is`, so a null, undefined, a boolean,
//!   an int or a text equal to the one there is the same; an object, an
//!   array or bytes are never the same, even when equal.
//! - So a field write of undefined to a field the row lacks writes nothing:
//!   the leaf was undefined already.
//! - A remove of a field that holds undefined removes nothing.
//! - A step through something that is not an object makes a clean `{}`
//!   there, holding the rest of the path.
//! - A new key goes after the others; a key already there keeps its place.
//!
//! **Three edges** where `data` 5 does more than the laws say:
//! - A field write on a row whose whole value is a text spreads the text
//!   into keys `0`, `1`, ..., one UTF-16 unit each, then sets the field:
//!   `'ab'` with `x = 1` gives `{"0":"a","1":"b","x":1}`. Only at the row's
//!   root: below it, a text becomes a clean `{}` as the laws say. Half of a
//!   character past U+FFFF has no UTF-8 form of its own; it is written as
//!   U+FFFD, as JavaScript's `TextEncoder` writes it.
//! - Bytes, at the root or below, spread into keys `0`, `1`, ... holding
//!   their numbers, then the field is set, for a step that is an index or
//!   `length` (any other name is refused, below). A remove of one byte
//!   spreads the others.
//! - Below an array, `data` 5 keeps the array and sets the field on it.
//!   An index inside the array sets that item and keeps the array, and an
//!   index equal to its length appends an item, as `data` 5 does. SHAPES 4
//!   has no bytes for an array with a named field or a hole, so any other
//!   step (a name, `length`, an index past the end) makes a clean `{}` in
//!   the array's place: a split from `data` 5 that the judge never lets a
//!   write reach, since `shape-rule.2` refuses such a write `bad-shape`
//!   (V5-59; the kernel's design 2.5 and 3.6). A remove through an array
//!   keeps it, as `data` 5 does, since the result has bytes.
//!
//! **Refusals.** A remove of an array's item, or of its `length`, would
//! leave a hole: `data` 5 throws, and here it is [`Refused::SparseHole`],
//! even when the item holds undefined. A remove names at least one step
//! ([`Refused::EmptyPath`]): a whole row's remove is not an edit. A write
//! that would nest past 60 is [`Refused::TooDeep`]. The row and the new
//! value are read by their structure, as bytes read strictly already:
//! what does not parse is refused by name, and nothing panics.
//!
//! **Inherited names are refused** ([`Refused::Inherited`]). `data` 5
//! reads a step as a JavaScript property, so a name the value inherits
//! from its prototype reads a function, or a number a getter gives, where
//! a value's bytes hold nothing. That splits both ways: a write of
//! undefined to `toString` is a change in `data` 5 (it writes an own field
//! holding undefined), and a write of 0 to `toString.length`, or of 3 to
//! the `byteLength` of three bytes, is no change there. What an engine
//! puts on a prototype also differs between engines and grows with them.
//! So two kinds of step are refused by name, and nothing here guesses:
//! - at any step of a write or a remove, one of the twelve names every
//!   value but null and undefined inherits from `Object.prototype`
//!   ([`names_inherited`]: `toString`, `constructor`, `__proto__` and the
//!   rest). The path alone shows it, so the judge can refuse such an ask
//!   before it is logged, with no value at hand;
//! - in a write, a step below bytes that is not an index or `length`: a
//!   `Uint8Array`'s own names are its items, and every other name reads
//!   its prototype (`byteLength`, `buffer`, `map`, ...). A remove below
//!   bytes takes only an item, as `data` 5's own-field check does, so it
//!   needs no refusal.
//!
//! **A path is a slice or a list read from bytes** ([`FieldPath`]). The
//! edits take a field path as a slice of steps, or as the [`Steps`] of a
//! change read strictly, which they walk in place: an apply needs no copy
//! of a change's path, so it makes no heap call for one.
//!
//! **A leaf written in place, or spliced.** Where a path leads through
//! objects and arrays to a value that is there, `set_at`'s row is the old
//! one with that value replaced, at any length. [`set_or_span`] is `set_at`,
//! but there it says where the value's bytes sit and makes no row. So a
//! server writes a new leaf of the same length over them, with no copy, and
//! splices one of another length in, with one walk of the row in all (the
//! kernel's design, 2.3).
//!
//! **A run written in one pass.** [`set_each`] writes a run of field sets,
//! each one step deep, on an object, in one pass: the row `set_at` of each
//! in turn gives, byte for byte. The kernel's walk of the log end folds a
//! merge's sets with it (spec/SURFACE.md 5.12), where one `set_at` a set
//! copies the row once a key. Its names are sorted, with no hash, in a
//! room the caller keeps.
//!
//! **What is not copied.** Below a number or a text, the names their own
//! prototypes add (`toFixed`, `charAt`, ...) read a function in `data` 5
//! and undefined here, so a write of undefined to one is [`Edit::Same`]
//! here and a change there. The shape rule refuses a number or a text as a
//! parent (`shape-rule.2`, in slice 1 since V5-59), which closes it: the
//! judge reads a write's parents at the log end with [`shape_at`]. A
//! boolean's prototype adds no name past `Object.prototype`'s. Below an
//! array is the split above, which the same rule closes.

use alloc::vec::Vec;

use crate::change::Steps;
use crate::num::{ix, ix64, len32, len64, put_int, put_varint, Reader};
use crate::text::{put_bytes, put_text};
use crate::value::{by_value, depth, part, Part, ARRAY, BYTES, DEPTH_MAX, INT, OBJECT, TEXT, UNDEFINED};
use crate::Refused;

/// What an edit did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Edit {
    /// The row changed: its new bytes are in the buffer.
    Changed,
    /// The row is as it was, and the buffer holds nothing new.
    Same,
}

/// One step of a field path (SHAPES 5.1 field 2): a text, or a number.
/// JavaScript names a property by text, so a number names the field its
/// decimal digits name: `Number(0)` and `Text("0")` are one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// Step tag 1.
    Text(&'a str),
    /// Step tag 2.
    Number(u64),
}

/// The most digits a `u64` takes in decimal.
pub(crate) const DIGITS: u32 = 20;

/// The one name with a meaning of its own on a text, an array and bytes.
const LENGTH: &[u8] = b"length";

/// The names every JavaScript value but null and undefined inherits from
/// `Object.prototype`, as `Object.getOwnPropertyNames(Object.prototype)`
/// lists them in Node 22.
const INHERITED: [&[u8]; 12] = [
    b"constructor",
    b"__defineGetter__",
    b"__defineSetter__",
    b"hasOwnProperty",
    b"__lookupGetter__",
    b"__lookupSetter__",
    b"isPrototypeOf",
    b"propertyIsEnumerable",
    b"toString",
    b"valueOf",
    b"__proto__",
    b"toLocaleString",
];

/// A field path the edits walk: a slice of steps, or the [`Steps`] of a
/// change read strictly. Both are cheap to copy, and splitting one never
/// copies its steps.
pub trait FieldPath<'s>: Copy {
    /// The first step and the steps after it, or `None` for a path of no
    /// step.
    fn split_step(self) -> Option<(Step<'s>, Self)>;

    /// How many steps the path holds.
    fn step_count(self) -> u64;
}

impl<'s> FieldPath<'s> for &[Step<'s>] {
    #[inline]
    fn split_step(self) -> Option<(Step<'s>, Self)> {
        self.split_first().map(|(&step, rest)| (step, rest))
    }

    #[inline]
    fn step_count(self) -> u64 {
        len64(self)
    }
}

impl<'s> FieldPath<'s> for Steps<'s> {
    #[inline]
    fn split_step(mut self) -> Option<(Step<'s>, Self)> {
        self.next().map(|step| (step, self))
    }

    #[inline]
    fn step_count(self) -> u64 {
        self.left()
    }
}

/// Whether a step of `path` names a property every JavaScript value but
/// null and undefined inherits from `Object.prototype`, such as `toString`
/// or `__proto__`. The edits refuse such a path ([`Refused::Inherited`]),
/// whatever the row holds, so the judge can refuse it from the path alone.
#[must_use]
pub fn names_inherited<'s>(path: impl FieldPath<'s>) -> bool {
    let mut path = path;
    while let Some((step, rest)) = path.split_step() {
        if matches!(step, Step::Text(s) if INHERITED.contains(&s.as_bytes())) {
            return true;
        }
        path = rest;
    }
    false
}

/// The one inherited name `shape-rule.2` refuses by name, `bad-key`
/// (V5-59): the other eleven keep the judge's internal code.
const PROTO: &[u8] = b"__proto__";

/// Whether a step of `path` is `__proto__`, which `shape-rule.2` refuses
/// `bad-key` from the path alone (V5-59; the kernel's design 2.5).
#[must_use]
#[inline]
pub fn names_proto<'s>(path: impl FieldPath<'s>) -> bool {
    let mut path = path;
    while let Some((step, rest)) = path.split_step() {
        if matches!(step, Step::Text(s) if s.as_bytes() == PROTO) {
            return true;
        }
        path = rest;
    }
    false
}

/// Whether a step of `path` names one of `Object.prototype`'s names other
/// than `__proto__`: [`names_inherited`] less [`names_proto`]. The judge
/// leaves such a path out with its internal code (the kernel's design
/// 2.5), since V5-59 names `__proto__` alone.
#[must_use]
pub fn names_inherited_but_proto<'s>(path: impl FieldPath<'s>) -> bool {
    let mut path = path;
    while let Some((step, rest)) = path.split_step() {
        if matches!(step, Step::Text(s) if s.as_bytes() != PROTO && INHERITED.contains(&s.as_bytes())) {
            return true;
        }
        path = rest;
    }
    false
}

/// What `shape-rule.1` and `.2` read of a write at a path ([`shape_at`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Shape {
    /// The rule refuses nothing: every parent the path walks takes the
    /// step, or, for a remove, a step reaches a place where the rest of
    /// the path changes nothing.
    Fits,
    /// A field write with a parent that is missing or holds `undefined`,
    /// where the edit would make a clean `{}` (`shape-rule.1`,
    /// `absent-path`).
    AbsentPath,
    /// A field write whose parent is a text, a number or null, or an array
    /// stepped by a name, `length` or an index past its end (`bad-shape`).
    BadShape,
    /// A remove whose last step names an array's own item or its `length`
    /// (`sparse-hole`).
    SparseHole,
}

/// What `shape-rule.1` and `.2` read of a field write of `path` on `row`,
/// or with `remove` of a field remove, `row` being the row's value at the
/// log end (V5-59; the kernel's design 2.5, "Shape rules"). One walk, a
/// step at a time, each step read by the kind of its parent, the first
/// that refuses deciding:
/// - an object: the step reads its field, absent or its value;
/// - an array: an index below its length reads the item; an index equal
///   to it is an append, with nothing below it; any other step refuses a
///   write ([`Shape::BadShape`]). A remove's last step that is an index
///   below the length or `length` is [`Shape::SparseHole`]; any other
///   remove through an array changes nothing;
/// - a text, a number or null: a write is [`Shape::BadShape`]; a remove
///   changes nothing;
/// - bytes: an index below their length or `length` reads a number, so a
///   step below it refuses a write; an index past the end reads nothing;
///   any other name is `shape-rule.3`'s, judged before, so the walk stops
///   there with no refusal of its own. A remove through bytes is not this
///   rule's;
/// - a boolean: a write makes a clean `{}` in its place;
/// - absent or undefined: a write is [`Shape::AbsentPath`].
///
/// A remove past a boolean, or past what is absent or undefined, changes
/// nothing.
///
/// A path that names an inherited name is never walked by the judge: it
/// is refused or left out before. `row` is one value read strictly already.
///
/// # Errors
/// As [`part`] and [`crate::value::Fields::find`], for the values a step
/// reads.
pub fn shape_at<'s>(row: &[u8], path: impl FieldPath<'s>, remove: bool) -> Result<Shape, Refused> {
    let mut cur = row;
    let mut path = path;
    while let Some((step, rest)) = path.split_step() {
        path = rest;
        let last = rest.step_count() == 0;
        let mut buf = [0; ix(DIGITS)];
        let name = step.name(&mut buf);
        let below = match part(cur)? {
            Part::Object(fields) => fields.seek(name)?,
            Part::Undefined if !remove => return Ok(Shape::AbsentPath),
            Part::Undefined | Part::Bool(_) => None,
            Part::Null | Part::Int(_) | Part::Float(_) | Part::Text(_) => {
                return Ok(if remove { Shape::Fits } else { Shape::BadShape });
            }
            Part::Array(items) => {
                let count = items.left();
                match index_of(name) {
                    Some(i) if i < count => {
                        if remove && last {
                            return Ok(Shape::SparseHole);
                        }
                        items.seek(i)?
                    }
                    Some(i) if i == count && !remove => None,
                    _ if remove => {
                        return Ok(if last && name == LENGTH { Shape::SparseHole } else { Shape::Fits });
                    }
                    _ => return Ok(Shape::BadShape),
                }
            }
            Part::Bytes(b) => {
                if remove {
                    return Ok(Shape::Fits);
                }
                let number = match index_of(name) {
                    Some(i) => i < len64(b),
                    None if name == LENGTH => true,
                    None => return Ok(Shape::Fits),
                };
                if number && !last {
                    return Ok(Shape::BadShape);
                }
                None
            }
        };
        match below {
            Some(v) => cur = v,
            // The last step may be missing: the write makes it.
            None => return Ok(if remove || last { Shape::Fits } else { Shape::AbsentPath }),
        }
    }
    Ok(Shape::Fits)
}

impl Step<'_> {
    /// The step as the field name JavaScript reads.
    fn name<'b>(&'b self, buf: &'b mut [u8; ix(DIGITS)]) -> &'b [u8] {
        match self {
            Step::Text(s) => s.as_bytes(),
            Step::Number(n) => decimal(*n, buf),
        }
    }
}

/// `n` in decimal, as JavaScript writes a whole number.
pub(crate) fn decimal(n: u64, buf: &mut [u8; ix(DIGITS)]) -> &[u8] {
    let mut at = buf.len();
    let mut n = n;
    loop {
        at -= 1;
        if let Some(d) = buf.get_mut(at) {
            *d = b'0' + (n % 10).to_le_bytes()[0];
        }
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf.get(at..).unwrap_or_default()
}

/// The index a name gives an array, a text or bytes: its digits, written as
/// JavaScript writes a number, so `"0"` and `"12"` but never `"012"`, `""`
/// or `"-1"`.
fn index_of(name: &[u8]) -> Option<u64> {
    let (&first, rest) = name.split_first()?;
    if first == b'0' && !rest.is_empty() {
        return None;
    }
    name.iter().try_fold(0u64, |n, &d| {
        if d.is_ascii_digit() {
            n.checked_mul(10)?.checked_add(u64::from(d - b'0'))
        } else {
            None
        }
    })
}

/// How many UTF-16 units JavaScript counts in `s`: its `length`.
fn units(s: &str) -> u64 {
    s.chars().map(|c| if u32::from(c) > 0xffff { 2 } else { 1 }).sum()
}

/// The UTF-16 unit at `i` in `s`, if there is one.
fn unit_at(s: &str, i: u64) -> Option<u16> {
    (0u64..).zip(s.encode_utf16()).find(|&(j, _)| j == i).map(|(_, u)| u)
}

/// `s`'s one UTF-16 unit, if it has exactly one.
fn one_unit(s: &str) -> Option<u16> {
    let mut all = s.encode_utf16();
    match (all.next(), all.next()) {
        (Some(u), None) => Some(u),
        _ => None,
    }
}

/// Appends a text of one UTF-16 unit; half of a character past U+FFFF is
/// written as U+FFFD, as `TextEncoder` writes it.
fn put_unit(out: &mut Vec<u8>, u: u16) {
    let c = char::from_u32(u32::from(u)).unwrap_or(char::REPLACEMENT_CHARACTER);
    let mut buf = [0; 4];
    out.push(TEXT);
    put_text(out, c.encode_utf8(&mut buf));
}

/// The `i`th of `s`, if `i` is within it.
fn get<T>(s: &[T], i: u64) -> Option<&T> {
    s.get(ix(u32::try_from(i).ok()?))
}

/// What JavaScript reads at the end of a path: `data` 5's `leafAt`, which
/// steps with a property read at each step and gives undefined once a step
/// reaches null or undefined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf<'a> {
    /// A value the row holds: its bytes.
    Value(&'a [u8]),
    /// Undefined: a field the row lacks, or a step past a value that holds
    /// nothing by that name.
    Undefined,
    /// A number the row holds only as a part of a value: the `length` of a
    /// text, an array or bytes, or one of the bytes.
    Number(u64),
    /// One UTF-16 unit of a text, which JavaScript reads as a text.
    Unit(u16),
}

impl Leaf<'_> {
    /// The leaf with a value's bytes cut at its end, for one [`leaf_from`]
    /// gave.
    ///
    /// # Errors
    /// As [`Reader::skip_value`].
    pub fn whole(self) -> Result<Self, Refused> {
        match self {
            Leaf::Value(v) => Reader::new(v).skip_value().map(Leaf::Value),
            leaf => Ok(leaf),
        }
    }

    /// Whether `new`, a value's bytes, is this leaf, as `Object.is` says.
    #[must_use]
    pub fn is(&self, new: &[u8]) -> bool {
        match *self {
            Leaf::Value(v) => by_value(v) && v == new,
            Leaf::Undefined => new == [UNDEFINED],
            Leaf::Number(n) => matches!(part(new), Ok(Part::Int(i)) if u64::try_from(i) == Ok(n)),
            Leaf::Unit(u) => matches!(part(new), Ok(Part::Text(s)) if one_unit(s) == Some(u)),
        }
    }
}

/// What JavaScript reads in `row` at `path`, as `data` 5's `leafAt` does,
/// for a row's own fields.
///
/// # Errors
/// [`Refused::Inherited`] for a path that [`names_inherited`], and for a
/// step below bytes that is not an index or `length`: JavaScript reads
/// those from a prototype. As [`part`] and
/// [`crate::value::Fields::find`], for the values a step reads.
pub fn leaf_at<'a, 's>(row: &'a [u8], path: impl FieldPath<'s>) -> Result<Leaf<'a>, Refused> {
    let leaf = leaf_from(row, path)?;
    if path.step_count() == 0 {
        return Ok(leaf);
    }
    leaf.whole()
}

/// As [`leaf_at`], but a value it gives runs on to the end of `row`:
/// [`part`] reads it as it is, and [`Leaf::whole`] cuts it at its own end,
/// which walks it.
///
/// # Errors
/// As [`leaf_at`].
pub fn leaf_from<'a, 's>(row: &'a [u8], path: impl FieldPath<'s>) -> Result<Leaf<'a>, Refused> {
    if names_inherited(path) {
        return Err(Refused::Inherited);
    }
    let mut cur = Leaf::Value(row);
    let mut path = path;
    while let Some((step, rest)) = path.split_step() {
        path = rest;
        let mut buf = [0; ix(DIGITS)];
        let name = step.name(&mut buf);
        cur = match cur {
            Leaf::Undefined | Leaf::Number(_) => return Ok(Leaf::Undefined),
            Leaf::Unit(u) => {
                if index_of(name) == Some(0) {
                    Leaf::Unit(u)
                } else if name == LENGTH {
                    Leaf::Number(1)
                } else {
                    Leaf::Undefined
                }
            }
            Leaf::Value(v) => step_into(v, name)?,
        };
    }
    Ok(cur)
}

/// How far `path` leads in `row` through objects and arrays alone (SHAPES
/// 10.2): how many of its last steps are left, and the value the ones before
/// them reach. A field or an item that is not there is `undefined`, with
/// none left. It stops before a step into any other value, and into an array
/// by what JavaScript does not count as an index.
///
/// # Errors
/// As [`part`] and [`crate::value::Fields::find`], for the values a step
/// reads.
pub fn reach<'a, 's>(row: &'a [u8], mut path: impl FieldPath<'s>) -> Result<(u64, &'a [u8]), Refused> {
    let mut value = row;
    while let Some((step, rest)) = path.split_step() {
        let mut buf = [0; ix(DIGITS)];
        let name = step.name(&mut buf);
        let below = match part(value)? {
            Part::Object(fields) => fields.seek(name)?,
            Part::Array(items) => match index_of(name).filter(|&i| i < INDEXES) {
                Some(i) => items.seek(i)?,
                None => break,
            },
            _ => break,
        };
        let Some(below) = below else { return Ok((0, &[UNDEFINED])) };
        (value, path) = (below, rest);
    }
    Ok((path.step_count(), Reader::new(value).skip_value()?))
}

/// JavaScript's array indexes: 0 to this, not counted.
const INDEXES: u64 = (1 << 32) - 1;

/// What one step by `name` reads from the value at the front of `v`: a value
/// is the bytes from it on.
fn step_into<'a>(v: &'a [u8], name: &[u8]) -> Result<Leaf<'a>, Refused> {
    Ok(match part(v)? {
        Part::Null | Part::Undefined | Part::Bool(_) | Part::Int(_) | Part::Float(_) => Leaf::Undefined,
        Part::Text(s) if name == LENGTH => Leaf::Number(units(s)),
        Part::Text(s) => index_of(name).and_then(|i| unit_at(s, i)).map_or(Leaf::Undefined, Leaf::Unit),
        Part::Object(fields) => fields.seek(name)?.map_or(Leaf::Undefined, Leaf::Value),
        Part::Array(items) if name == LENGTH => Leaf::Number(items.left()),
        Part::Array(items) => match index_of(name) {
            Some(i) => items.seek(i)?.map_or(Leaf::Undefined, Leaf::Value),
            None => Leaf::Undefined,
        },
        Part::Bytes(b) if name == LENGTH => Leaf::Number(len64(b)),
        Part::Bytes(b) => match index_of(name) {
            Some(i) => get(b, i).map_or(Leaf::Undefined, |&n| Leaf::Number(u64::from(n))),
            // Every other name reads a `Uint8Array`'s prototype, whose
            // names differ between engines.
            None => return Err(Refused::Inherited),
        },
    })
}

/// Writes `new` at `path` in `row`, by `data` 5's laws, and appends the new
/// row's bytes to `out`. An empty path writes the whole row.
///
/// `row` and `new` are each one value read strictly already. On
/// [`Edit::Same`] or a refusal, `out` is left as it was.
///
/// # Errors
/// [`Refused::Inherited`] as [`leaf_at`] gives it; [`Refused::TooDeep`]
/// when the new row would nest past 60; and as [`depth`] for bytes that do
/// not parse, `new`'s, or those of `row` it steps over.
pub fn set_at<'s>(row: &[u8], path: impl FieldPath<'s>, new: &[u8], out: &mut Vec<u8>) -> Result<Edit, Refused> {
    match set_or_span(row, path, new, out)? {
        Span::Same => return Ok(Edit::Same),
        Span::Leaf { start, len } => splice(row, start, len, new, out),
        Span::Made => {}
    }
    Ok(Edit::Changed)
}

/// Appends to `out` the row [`set_or_span`] gave a [`Span::Leaf`] for: `row`
/// with the `len` bytes at `start` replaced by `new`.
///
/// # Panics
/// For a span past `row`'s end.
pub fn splice(row: &[u8], start: u64, len: u64, new: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&row[..ix64(start)]);
    out.extend_from_slice(new);
    out.extend_from_slice(&row[ix64(start + len)..]);
}

/// As [`set_at`], but where the leaf is there its row is not made: the
/// answer says where the leaf sits, so a server's fold writes one of the
/// same length in place, and splices in another, with one walk of the row
/// (the kernel's design, 2.3).
///
/// # Errors
/// As [`set_at`].
#[inline]
pub fn set_or_span<'s>(row: &[u8], path: impl FieldPath<'s>, new: &[u8], out: &mut Vec<u8>) -> Result<Span, Refused> {
    let deep = depth(new)?;
    if names_inherited(path) {
        return Err(Refused::Inherited);
    }
    let place = place(row, path);
    let same = match place {
        Place::There { old, .. } => Leaf::Value(old).is(new),
        Place::Lacks { .. } => Leaf::Undefined.is(new),
        Place::Else => leaf_at(row, path)?.is(new),
    };
    if same {
        return Ok(Span::Same);
    }
    // Each step is an object or an array around the new value, and the rest
    // of a row read strictly nests 60 deep at most.
    let steps = u32::try_from(path.step_count()).map_err(|_| Refused::TooDeep)?;
    if steps.saturating_add(deep) > DEPTH_MAX {
        return Err(Refused::TooDeep);
    }
    match place {
        Place::There { before, old } => return Ok(Span::Leaf { start: len64(before), len: len64(old) }),
        Place::Lacks { name, before, count, inside, after } => {
            out.extend_from_slice(before);
            out.push(if name.is_some() { OBJECT } else { ARRAY });
            put_varint(out, count + 1);
            out.extend_from_slice(inside);
            if let Some(name) = name {
                put_bytes(out, name.name(&mut [0; ix(DIGITS)]));
            }
            out.extend_from_slice(new);
            out.extend_from_slice(after);
        }
        Place::Else => {
            let mark = out.len();
            let done = copy_set(Some(row), path, new, true, out);
            if done.is_err() {
                out.truncate(mark);
            }
            done?;
        }
    }
    Ok(Span::Made)
}

/// No set: a field the row holds that no set of a run changes, or one no
/// set adds.
const NO_SET: u32 = u32::MAX;

/// The room [`set_each`] works in, kept by its caller between calls: it
/// grows to the longest run and keeps its room, so a caller that keeps it
/// makes no heap call once it has grown (the kernel's CP1).
#[derive(Debug, Default)]
pub struct EachRoom {
    /// The run's names and values, one after another, each copied once.
    bytes: Vec<u8>,
    /// Each set of the run, sorted by its name and then by its place in
    /// the run; the first of each name holds what the run does to it.
    sets: Vec<OneSet>,
    /// Each field the run adds: the set that adds it, by its place in the
    /// run, and the place of the first set of its name in `sets`.
    fresh: Vec<(u32, u32)>,
    /// Each field of the row the run changes: where its value sits in the
    /// row, its length, and the place in `sets` of the last set of its
    /// name that changes it.
    swaps: Vec<(u32, u32, u32)>,
    /// What each set of the run did, by its place in the run, as
    /// [`EachRoom::did`] gives it.
    did: Vec<Option<Edit>>,
}

impl EachRoom {
    /// The bytes its buffers hold room for.
    #[must_use]
    pub fn room(&self) -> u64 {
        let size = |n: u64, each: u64| n.saturating_mul(each);
        let cap = |c| u64::try_from(c).unwrap_or(u64::MAX);
        size(cap(self.bytes.capacity()), 1)
            .saturating_add(size(cap(self.sets.capacity()), cap(size_of::<OneSet>())))
            .saturating_add(size(cap(self.fresh.capacity()), 8))
            .saturating_add(size(cap(self.swaps.capacity()), 12))
            .saturating_add(size(cap(self.did.capacity()), cap(size_of::<Option<Edit>>())))
    }

    /// What set `i` of the last run, by its place in the run, did, as
    /// [`set_at`] of each set in turn gives it: `Some(Edit::Changed)` when
    /// it changed its field, `Some(Edit::Same)` when it left the field as
    /// it was by `Object.is`, and `None` when `set_at` refuses it (an
    /// inherited name, or a value that would nest past 60), which changes
    /// nothing. A caller that folds the sets of a run as records reads it
    /// for each record's own outcome. It holds only after [`set_each`]
    /// gave an edit; past the run, and after a pass that gave none, it is
    /// `None`.
    #[must_use]
    pub fn did(&self, i: u32) -> Option<Edit> {
        self.did.get(ix(i)).copied().flatten()
    }
}

/// One set of a run, in [`EachRoom`].
#[derive(Clone, Copy, Debug)]
struct OneSet {
    /// Its name's first 8 bytes, big-endian, zeros past its end: names
    /// compare by it first, in the order their bytes do, and by their
    /// bytes only when it is equal.
    front: u64,
    /// Where its name and its value sit in the room's bytes, each a start
    /// and a length.
    name: (u32, u32),
    value: (u32, u32),
    /// Its place in the run.
    i: u32,
    /// Whether `set_at` would write it: its name is not inherited, and its
    /// value nests at most 59 deep. Any other set changes nothing.
    writes: bool,
    /// For the first set of a name: where the row's field of that name
    /// holds its value, as a start and a length, if the row holds one.
    held: Option<(u32, u32)>,
}

/// A name's first 8 bytes, big-endian, zeros past its end.
fn front(name: &[u8]) -> u64 {
    let mut b = [0; 8];
    for (to, from) in b.iter_mut().zip(name) {
        *to = *from;
    }
    u64::from_be_bytes(b)
}

/// Writes a run of field sets, each at a path of one step, on the object
/// `row`, in one pass, and appends the new row's bytes to `out`: the row
/// [`set_at`] of each set in turn gives, byte for byte, a refusal changing
/// nothing. `sets` gives the run in its order, each set as its step's
/// name (a text's bytes, or a number's decimal digits) and its new value,
/// one value read strictly already. Gives how many sets it took, at most
/// 2^32 less 1, and what it did.
///
/// A field the row holds takes the last value the run sets it to, where it
/// sits; a field the row lacks goes after the others, in the order of the
/// set that first adds it, and holds the last value the run sets it to.
/// As `set_at` does, a set changes nothing when its name is one every
/// value inherits ([`names_inherited`]), when its value would nest past
/// 60, or when it leaves the field as it was by `Object.is` (so a set of
/// undefined to a field the row lacks adds nothing).
///
/// Each name and value is copied once into `room`, and the names sorted
/// there, with no hash, so the pass is `n log n` for a run of `n` whatever
/// the names; the row is read once and copied once, each field the run
/// changes spliced in where it sits. A value shorter than 120 bytes is not
/// walked again for its depth, so it must read strictly, as the kernel's
/// do: one that does not read could be written where `set_at` refuses it.
///
/// `None` for the edit when `row` is not an object, or does not read, or
/// the run's bytes pass 4 GiB: `out` is as it was, and the caller writes
/// the sets it took one by one with `set_at`, which gives what it gives.
/// On [`Edit::Same`], `out` is as it was too.
pub fn set_each<'v>(
    row: &[u8],
    sets: impl IntoIterator<Item = (&'v [u8], &'v [u8])>,
    room: &mut EachRoom,
    out: &mut Vec<u8>,
) -> (u32, Option<Edit>) {
    let EachRoom { bytes, sets: all, fresh, swaps, did } = room;
    bytes.clear();
    all.clear();
    fresh.clear();
    swaps.clear();
    did.clear();
    let mut taken = 0;
    let mut fits = true;
    for (i, (name, new)) in (0..u32::MAX).zip(sets) {
        taken = i + 1;
        let (Ok(at), Some(len), Some(value_len)) = (u32::try_from(bytes.len()), len32(name), len32(new)) else {
            fits = false;
            continue;
        };
        let Some(value_at) = at.checked_add(len) else {
            fits = false;
            continue;
        };
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(new);
        // One step around the value, which nests at most 60 deep with it.
        // Each object or array takes two bytes at least, so a value read
        // strictly that is shorter than 120 bytes nests less than 60 deep,
        // and only a longer one is walked.
        let short = len64(new) < 2 * u64::from(DEPTH_MAX);
        let writes = !INHERITED.contains(&name) && (short || depth(new).is_ok_and(|d| d < DEPTH_MAX));
        let one = OneSet { front: front(name), name: (at, len), value: (value_at, value_len), i, writes, held: None };
        all.push(one);
    }
    if !fits || row.first() != Some(&OBJECT) || u32::try_from(bytes.len()).is_err() {
        return (taken, None);
    }
    let edit = each_in(row, room, out);
    (taken, edit)
}

/// [`set_each`]'s pass, its sets in the room.
fn each_in(row: &[u8], room: &mut EachRoom, out: &mut Vec<u8>) -> Option<Edit> {
    let EachRoom { bytes, sets, fresh, swaps, did } = room;
    let span = |(at, len): (u32, u32)| &bytes[ix(at)..ix(at) + ix(len)];
    let order = |a: &OneSet, b: &OneSet| a.front.cmp(&b.front).then_with(|| span(a.name).cmp(span(b.name)));
    sets.sort_unstable_by(|a, b| order(a, b).then(a.i.cmp(&b.i)));
    // The place of the first set of `name` in the sorted sets, if the run
    // names it.
    let first = |sets: &[OneSet], name: &[u8]| {
        let f = front(name);
        let k = sets.partition_point(|s| s.front.cmp(&f).then_with(|| span(s.name).cmp(name)).is_lt());
        sets.get(k).filter(|s| s.front == f && span(s.name) == name).and_then(|_| u32::try_from(k).ok())
    };
    // The row's fields: the first of each name the run names holds its
    // value, as `set_at` finds a field.
    let mut r = Reader::new(row);
    r.u8().ok()?;
    let fields = r.varint().ok()?;
    let start = len64(row) - len64(r.rest());
    for _ in 0..fields {
        let key = r.bytes().ok()?;
        let at = u32::try_from(len64(row) - len64(r.rest())).ok()?;
        let value = r.skip_value().ok()?;
        if let Some(k) = first(sets, key) {
            let head = &mut sets[ix(k)];
            if head.held.is_none() {
                head.held = Some((at, len32(value)?));
            }
        }
    }
    if !r.is_done() {
        return None;
    }
    // Each name's sets in the run's order: what the field holds after each,
    // and what each set did, by its place in the run.
    let count = len32(sets)?;
    did.resize(ix(count), None);
    let mut changed = false;
    let mut k = 0;
    while k < count {
        let head = sets[ix(k)];
        let mut now: Option<&[u8]> = head.held.map(|(at, len)| &row[ix(at)..ix(at) + ix(len)]);
        let (mut last, mut made) = (NO_SET, NO_SET);
        let mut j = k;
        while j < count && order(&sets[ix(j)], &head).is_eq() {
            let s = sets[ix(j)];
            j += 1;
            if !s.writes {
                continue;
            }
            let new = span(s.value);
            let same = match now {
                Some(v) => Leaf::Value(v).is(new),
                None => Leaf::Undefined.is(new),
            };
            did[ix(s.i)] = Some(if same { Edit::Same } else { Edit::Changed });
            if same {
                continue;
            }
            if now.is_none() {
                made = s.i;
            }
            now = Some(new);
            last = j - 1;
        }
        changed |= last != NO_SET;
        match head.held {
            None if made != NO_SET => fresh.push((made, last)),
            Some((at, len)) if last != NO_SET => swaps.push((at, len, last)),
            _ => {}
        }
        k = j;
    }
    if !changed {
        return Some(Edit::Same);
    }
    // The row once, each field it changes spliced in where it sits, then
    // the fields the run adds, in the order of the sets that add them.
    fresh.sort_unstable();
    swaps.sort_unstable();
    out.push(OBJECT);
    put_varint(out, fields + len64(fresh));
    let mut from = start;
    for &(at, len, last) in swaps.iter() {
        out.extend_from_slice(&row[ix64(from)..ix(at)]);
        out.extend_from_slice(span(sets[ix(last)].value));
        from = u64::from(at) + u64::from(len);
    }
    out.extend_from_slice(&row[ix64(from)..]);
    for &(_, last) in fresh.iter() {
        let s = sets[ix(last)];
        put_bytes(out, span(s.name));
        out.extend_from_slice(span(s.value));
    }
    Some(Edit::Changed)
}

/// What a write does to its row, as [`set_or_span`] gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Span {
    /// The write leaves the leaf as it was: [`Edit::Same`].
    Same,
    /// The path leads through objects and arrays to a value that is there,
    /// the `len` bytes at `start` in the row. The new row is the old one
    /// with those bytes replaced by the new value's, at any length. So a new
    /// value of `len` bytes can be written over them in place, and one of
    /// another length spliced in ([`splice`]).
    Leaf {
        /// Where the old leaf's bytes start in the row.
        start: u64,
        /// How many bytes the old leaf takes.
        len: u64,
    },
    /// The new row is made.
    Made,
}

/// Where a path of objects' own fields and arrays' items leads in a row.
enum Place<'a, 's> {
    /// To the value `old`, with the row's bytes before it.
    There { before: &'a [u8], old: &'a [u8] },
    /// To an object that lacks the last step, its `name`, or to the end of an
    /// array, with none: the bytes of the `count` in it, with the row's
    /// before its tag and after it.
    Lacks { name: Option<Step<'s>>, before: &'a [u8], count: u64, inside: &'a [u8], after: &'a [u8] },
    /// Through anything else, or to a parent that is not there.
    Else,
}

/// Where `path` leads in `row`, stepping over each value before it once.
fn place<'a, 's>(row: &'a [u8], mut path: impl FieldPath<'s>) -> Place<'a, 's> {
    if path.step_count() == 0 {
        return Place::There { before: &[], old: row };
    }
    let up_to = |at: &'a [u8], from: &'a [u8]| Reader::new(at).since(Reader::new(from));
    let mut cur = row;
    while let Some((step, rest)) = path.split_step() {
        let mut buf = [0; ix(DIGITS)];
        let key = step.name(&mut buf);
        let (name, count, all, stop) = match part(cur) {
            Ok(Part::Object(fields)) => (Some(step), fields.left(), fields.rest(), fields.stop_at(key)),
            Ok(Part::Array(items)) => match index_of(key).filter(|&i| i <= items.left()) {
                Some(i) => (None, items.left(), items.rest(), items.stop_at(i)),
                None => return Place::Else,
            },
            _ => return Place::Else,
        };
        cur = match stop {
            Ok((true, value)) => value,
            // The row's own object or array ends with the row.
            Ok((false, after)) if rest.step_count() == 0 && (after.is_empty() || len64(cur) < len64(row)) => {
                return Place::Lacks { name, before: up_to(cur, row), count, inside: up_to(after, all), after };
            }
            _ => return Place::Else,
        };
        path = rest;
    }
    Reader::new(cur).skip_value().map_or(Place::Else, |old| Place::There { before: up_to(cur, row), old })
}

/// Appends `cur`, or nothing when `cur` is `None`, with `new` at `path`:
/// `data` 5's `pathCopy`.
fn copy_set<'s, P: FieldPath<'s>>(
    cur: Option<&[u8]>,
    path: P,
    new: &[u8],
    root: bool,
    out: &mut Vec<u8>,
) -> Result<(), Refused> {
    let Some((step, rest)) = path.split_step() else {
        out.extend_from_slice(new);
        return Ok(());
    };
    let mut buf = [0; ix(DIGITS)];
    let name = step.name(&mut buf);
    let Some(cur) = cur else { return clean(name, rest, new, out) };
    if root && cur.first() != Some(&OBJECT) {
        depth(cur)?;
    }
    match cur.first() {
        Some(&OBJECT) => {
            let spot = locate(cur, name)?;
            out.push(OBJECT);
            match spot.hit {
                Some(hit) => {
                    put_varint(out, spot.count);
                    out.extend_from_slice(hit.before);
                    out.extend_from_slice(hit.key);
                    copy_set(Some(hit.value), rest, new, false, out)?;
                    out.extend_from_slice(hit.after);
                }
                None => {
                    put_varint(out, spot.count + 1);
                    out.extend_from_slice(spot.fields);
                    put_bytes(out, name);
                    copy_set(None, rest, new, false, out)?;
                }
            }
            Ok(())
        }
        Some(&TEXT) if root => {
            let mut r = Reader::new(cur);
            r.u8()?;
            let s = r.text()?;
            let hit = index_of(name).filter(|&i| i < units(s));
            out.push(OBJECT);
            put_varint(out, units(s) + u64::from(hit.is_none()));
            for (j, u) in (0u64..).zip(s.encode_utf16()) {
                put_bytes(out, decimal(j, &mut buf));
                if Some(j) == hit {
                    copy_set(None, rest, new, false, out)?;
                } else {
                    put_unit(out, u);
                }
            }
            if hit.is_none() {
                put_bytes(out, step.name(&mut buf));
                copy_set(None, rest, new, false, out)?;
            }
            Ok(())
        }
        Some(&ARRAY) => {
            let mut r = Reader::new(cur);
            r.u8()?;
            let count = r.varint()?;
            // An index inside the array sets its item, and one equal to its
            // length appends, as `data` 5 does; any other step makes a
            // clean `{}`, which `shape-rule.2` keeps a judged write from.
            let Some(i) = index_of(name).filter(|&i| i <= count) else { return clean(name, rest, new, out) };
            let start = r;
            let mut found = None;
            for j in 0..count {
                let at = r;
                let item = r.skip_value()?;
                if j == i {
                    found = Some((at, item, r));
                }
            }
            if !r.is_done() {
                return Err(Refused::Trailing);
            }
            out.push(ARRAY);
            put_varint(out, count + u64::from(i == count));
            match found {
                Some((at, item, after)) => {
                    out.extend_from_slice(at.since(start));
                    copy_set(Some(item), rest, new, false, out)?;
                    out.extend_from_slice(r.since(after));
                }
                None => {
                    out.extend_from_slice(r.since(start));
                    copy_set(None, rest, new, false, out)?;
                }
            }
            Ok(())
        }
        Some(&BYTES) => {
            let mut r = Reader::new(cur);
            r.u8()?;
            let b = r.bytes()?;
            let hit = index_of(name).filter(|&i| i < len64(b));
            out.push(OBJECT);
            put_varint(out, len64(b) + u64::from(hit.is_none()));
            for (j, &n) in (0u64..).zip(b) {
                put_bytes(out, decimal(j, &mut buf));
                if Some(j) == hit {
                    copy_set(None, rest, new, false, out)?;
                } else {
                    out.push(INT);
                    put_int(out, i64::from(n));
                }
            }
            if hit.is_none() {
                put_bytes(out, step.name(&mut buf));
                copy_set(None, rest, new, false, out)?;
            }
            Ok(())
        }
        _ => clean(name, rest, new, out),
    }
}

/// Appends a clean `{}` holding `name`, with `new` at `rest` below it.
fn clean<'s>(name: &[u8], rest: impl FieldPath<'s>, new: &[u8], out: &mut Vec<u8>) -> Result<(), Refused> {
    out.push(OBJECT);
    put_varint(out, 1);
    put_bytes(out, name);
    copy_set(None, rest, new, false, out)
}

/// An object's fields, and the first one named as asked for.
struct Spot<'a> {
    count: u64,
    /// All the fields' bytes.
    fields: &'a [u8],
    hit: Option<Hit<'a>>,
}

/// One field of an object, and the fields' bytes around it.
struct Hit<'a> {
    before: &'a [u8],
    /// The key, with its length.
    key: &'a [u8],
    value: &'a [u8],
    after: &'a [u8],
}

/// Reads the object `v` by its structure, and finds its field `name`.
fn locate<'a>(v: &'a [u8], name: &[u8]) -> Result<Spot<'a>, Refused> {
    let mut r = Reader::new(v);
    r.u8()?;
    let count = r.varint()?;
    let start = r;
    let mut found = None;
    for _ in 0..count {
        let at = r;
        let key = r.bytes()?;
        let key_end = r;
        let value = r.skip_value()?;
        if found.is_none() && key == name {
            found = Some((at, key_end, value, r));
        }
    }
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    let hit = found.map(|(at, key_end, value, after)| Hit {
        before: at.since(start),
        key: key_end.since(at),
        value,
        after: r.since(after),
    });
    Ok(Spot { count, fields: r.since(start), hit })
}

/// Removes the field at `path` from `row`, by `data` 5's laws, and appends
/// the new row's bytes to `out`.
///
/// `row` is one value read strictly already. On [`Edit::Same`] or a
/// refusal, `out` is left as it was.
///
/// # Errors
/// [`Refused::EmptyPath`] for a path of no steps; [`Refused::Inherited`]
/// for a path that [`names_inherited`]; [`Refused::SparseHole`] for an
/// array's item or its `length`; and as [`depth`] for bytes of `row` that
/// do not parse.
pub fn remove_at<'s>(row: &[u8], path: impl FieldPath<'s>, out: &mut Vec<u8>) -> Result<Edit, Refused> {
    if path.step_count() == 0 {
        return Err(Refused::EmptyPath);
    }
    if names_inherited(path) {
        return Err(Refused::Inherited);
    }
    let mark = out.len();
    let done = remove_in(row, path, true, out);
    if done != Ok(Edit::Changed) {
        out.truncate(mark);
    }
    done
}

/// Appends `cur` with the field at `path` removed: `data` 5's
/// `pathDelete`. On [`Edit::Same`], what it appended is not a value.
fn remove_in<'s, P: FieldPath<'s>>(cur: &[u8], path: P, root: bool, out: &mut Vec<u8>) -> Result<Edit, Refused> {
    let Some((step, rest)) = path.split_step() else { return Ok(Edit::Same) };
    let mut buf = [0; ix(DIGITS)];
    let name = step.name(&mut buf);
    if root && cur.first() != Some(&OBJECT) {
        depth(cur)?;
    }
    match cur.first() {
        Some(&OBJECT) => {
            let spot = locate(cur, name)?;
            let Some(hit) = spot.hit else { return Ok(Edit::Same) };
            out.push(OBJECT);
            if rest.step_count() == 0 {
                if hit.value == [UNDEFINED] {
                    return Ok(Edit::Same);
                }
                put_varint(out, spot.count - 1);
                out.extend_from_slice(hit.before);
                out.extend_from_slice(hit.after);
                return Ok(Edit::Changed);
            }
            put_varint(out, spot.count);
            out.extend_from_slice(hit.before);
            out.extend_from_slice(hit.key);
            let inner = remove_in(hit.value, rest, false, out)?;
            out.extend_from_slice(hit.after);
            Ok(inner)
        }
        Some(&ARRAY) => {
            let mut r = Reader::new(cur);
            r.u8()?;
            let count = r.varint()?;
            let i = index_of(name).filter(|&i| i < count);
            if rest.step_count() == 0 {
                // An item is always the array's own, and so is `length`.
                return if i.is_some() || name == LENGTH { Err(Refused::SparseHole) } else { Ok(Edit::Same) };
            }
            let Some(i) = i else { return Ok(Edit::Same) };
            let start = r;
            let mut found = None;
            for j in 0..count {
                let at = r;
                let item = r.skip_value()?;
                if j == i {
                    found = Some((at, item, r));
                }
            }
            if !r.is_done() {
                return Err(Refused::Trailing);
            }
            let Some((at, item, after)) = found else { return Ok(Edit::Same) };
            out.push(ARRAY);
            put_varint(out, count);
            out.extend_from_slice(at.since(start));
            let inner = remove_in(item, rest, false, out)?;
            out.extend_from_slice(r.since(after));
            Ok(inner)
        }
        Some(&BYTES) => {
            let mut r = Reader::new(cur);
            r.u8()?;
            let b = r.bytes()?;
            // Below a byte is a number, which holds no field; `length` is
            // not the bytes' own.
            let hit = index_of(name).filter(|&i| i < len64(b));
            let (Some(i), true) = (hit, rest.step_count() == 0) else { return Ok(Edit::Same) };
            out.push(OBJECT);
            put_varint(out, len64(b) - 1);
            for (j, &n) in (0u64..).zip(b) {
                if j != i {
                    put_bytes(out, decimal(j, &mut buf));
                    out.push(INT);
                    put_int(out, i64::from(n));
                }
            }
            Ok(Edit::Changed)
        }
        // A text, and every other value, holds no field of its own.
        _ => Ok(Edit::Same),
    }
}
