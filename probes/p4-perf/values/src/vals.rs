//! The four forms of SHAPES question 2, in Rust: the strict check of a
//! value's bytes, the apply of a write into a row's bytes, and the `equals`
//! check, each for K1 or K2 (an object's keys as JavaScript gave them, or
//! sorted by their bytes) and U1 or U2 (a field may hold `undefined`, or it
//! never does). New in probes/p4-perf/values; `value.rs` is the stacked
//! form's, unchanged.
//!
//! The apply follows `data` 5's laws, so a server's bytes and a client's
//! object row stay the same row (spec/NOTES item 50):
//! - a field write that changes nothing writes nothing: the field holds the
//!   same value already (null, `undefined`, a boolean, a number or text), or
//!   it is absent and the value is `undefined`;
//! - a field write below a parent that is absent or not an object makes the
//!   parent a clean object (clause 10);
//! - a field remove removes nothing when a parent is absent or not an object,
//!   when the field is absent, or when it holds `undefined`.
//!
//! Rows sit in places of 128 bytes, as in the stacked form's slot store: one
//! byte of length, then the value. A write goes straight to its row's place.

use crate::value::{put_text, put_varint, skip, text_end, varint, DEPTH, OBJECT};
use std::time::Instant;
use std::vec::Vec;

/// Form bit: keys sorted in the bytes (K2). Without it, K1.
pub const F_K2: u32 = 1;
/// Form bit: no field holds `undefined` (U2). Without it, U1.
pub const F_U2: u32 = 2;
/// A planted mistake for the check: the apply ignores `data`'s law for a
/// field write of `undefined` to an absent field, and adds the field.
pub const F_PLANT_NOLAW: u32 = 16;

const UNDEF: u8 = 2;
const ARRAY: u8 = 9;
/// The keys of one object the K1 check keeps on the stack; past this it
/// walks the object again.
const NEAR: usize = 16;

/// One of the four forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    /// K2: keys sorted.
    pub sorted: bool,
    /// U2: no field holds `undefined`.
    pub no_undef: bool,
    /// The planted mistake [`F_PLANT_NOLAW`].
    pub plant_nolaw: bool,
}

impl Form {
    /// The form named by the bits above.
    pub fn of(bits: u32) -> Form {
        Form { sorted: bits & F_K2 != 0, no_undef: bits & F_U2 != 0, plant_nolaw: bits & F_PLANT_NOLAW != 0 }
    }
}

// ── fast steps over bytes that passed the check ──────────────────────────

/// Where a `text` at `q` starts and ends; a short one in one step.
#[inline]
fn text_at(b: &[u8], q: usize) -> Option<(usize, usize)> {
    let n = *b.get(q)?;
    if n < 0x80 {
        let e = q + 1 + usize::from(n);
        return (e <= b.len()).then_some((q + 1, e));
    }
    text_end(b, q)
}

/// The end of the value at `p`; scalars in one step.
#[inline]
fn end_of(b: &[u8], p: usize) -> Option<usize> {
    match *b.get(p)? {
        1..=4 => Some(p + 1),
        5 => {
            let mut i = p + 1;
            while *b.get(i)? >= 0x80 {
                i += 1;
            }
            Some(i + 1)
        }
        6 => (p + 9 <= b.len()).then_some(p + 9),
        7 | 10 => Some(text_at(b, p + 1)?.1),
        _ => skip(b, p, 1),
    }
}

// ── the strict check ──────────────────────────────────────────────────────

/// Whether `v` is exactly one value in the form's one legal form.
pub fn check(v: &[u8], f: Form) -> bool {
    check_at(v, 0, 0, f) == Some(v.len())
}

/// The end of the value at `pos`, when it is in the form's legal form.
fn check_at(b: &[u8], pos: usize, depth: u32, f: Form) -> Option<usize> {
    if depth > DEPTH {
        return None;
    }
    let p = pos + 1;
    match *b.get(pos)? {
        1..=4 => Some(p),
        5 => {
            let (z, e) = varint(b, p)?;
            (z < 1 << 32).then_some(e)
        }
        6 => {
            let e = p.checked_add(8)?;
            (e <= b.len()).then_some(e)
        }
        7 | 10 => Some(text_end(b, p)?.1),
        ARRAY => {
            let (n, mut q) = varint(b, p)?;
            for _ in 0..n {
                q = check_at(b, q, depth + 1, f)?;
            }
            Some(q)
        }
        OBJECT => check_object(b, p, depth, f),
        _ => None,
    }
}

/// An object's fields from `p` (its count). K1: no key equals an earlier one.
/// K2: each key sorts after the one before. U2: no field holds `undefined`.
fn check_object(b: &[u8], p: usize, depth: u32, f: Form) -> Option<usize> {
    let (n, body) = varint(b, p)?;
    let mut near = [(0usize, 0usize); NEAR];
    let mut prev = (0usize, 0usize);
    let mut q = body;
    for (i, _) in (0..n).enumerate() {
        let (s, e) = text_at(b, q)?;
        let key = b.get(s..e)?;
        if f.sorted {
            if i > 0 && b.get(prev.0..prev.1)? >= key {
                return None;
            }
            prev = (s, e);
        } else if i < NEAR {
            for &(ks, ke) in near.get(..i)? {
                if b.get(ks..ke)? == key {
                    return None;
                }
            }
            *near.get_mut(i)? = (s, e);
        } else if has_key_before(b, body, q, key)? {
            return None;
        }
        if f.no_undef && b.get(e) == Some(&UNDEF) {
            return None;
        }
        q = check_at(b, e, depth + 1, f)?;
    }
    Some(q)
}

/// Whether a key equal to `key` sits among an object's fields from `body` up
/// to `end` (the K1 check past [`NEAR`] keys).
fn has_key_before(b: &[u8], body: usize, end: usize, key: &[u8]) -> Option<bool> {
    let mut q = body;
    while q < end {
        let (s, e) = text_at(b, q)?;
        if b.get(s..e)? == key {
            return Some(true);
        }
        q = end_of(b, e)?;
    }
    Some(false)
}

// ── the apply ─────────────────────────────────────────────────────────────

/// What a write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// The row changed.
    Wrote,
    /// The write changed nothing (`data`'s law).
    Nothing,
}

/// Where a field sits, or would sit, in an object whose tag is at `obj`.
#[derive(Debug, Clone, Copy)]
struct Spot {
    /// Where the count starts and ends.
    count_at: (usize, usize),
    count: u64,
    /// When the field is there: where its key starts, its value starts and
    /// its value ends.
    hit: Option<(usize, usize, usize)>,
    /// When it is not: where a new field goes (K1: after the last field; K2:
    /// before the first key that sorts after it).
    ins: usize,
}

/// Finds `name` in the object at `obj`. The bytes passed the check when they
/// were written, so the walk stops as soon as it knows.
fn spot(b: &[u8], obj: usize, name: &[u8], sorted: bool) -> Option<Spot> {
    let (count, body) = varint(b, obj + 1)?;
    let mut q = body;
    for _ in 0..count {
        let (s, e) = text_at(b, q)?;
        let key = b.get(s..e)?;
        if sorted && key > name {
            return Some(Spot { count_at: (obj + 1, body), count, hit: None, ins: q });
        }
        let ve = end_of(b, e)?;
        if key == name {
            return Some(Spot { count_at: (obj + 1, body), count, hit: Some((q, e, ve)), ins: q });
        }
        q = ve;
    }
    Some(Spot { count_at: (obj + 1, body), count, hit: None, ins: q })
}

/// Whether a value compares by value in JavaScript (`Object.is`): null,
/// `undefined`, booleans, numbers and text.
fn by_value(v: &[u8]) -> bool {
    matches!(v.first(), Some(1..=7))
}

/// Writes into `out` the row `b` with the field at `path` set to `val`.
/// `val` passed the check.
pub fn set_field(b: &[u8], path: &[&[u8]], val: &[u8], f: Form, out: &mut Vec<u8>) -> Option<Done> {
    out.clear();
    let mut obj = 0usize;
    for (i, name) in path.iter().enumerate() {
        if *b.get(obj)? != OBJECT {
            return None; // a row is an object; a parent that is not is handled below
        }
        let last = i + 1 == path.len();
        let s = spot(b, obj, name, f.sorted)?;
        match s.hit {
            Some((_, vs, ve)) => {
                if last {
                    let old = b.get(vs..ve)?;
                    if by_value(val) && old == val {
                        return Some(Done::Nothing);
                    }
                    out.extend_from_slice(b.get(..vs)?);
                    out.extend_from_slice(val);
                    out.extend_from_slice(b.get(ve..)?);
                    return Some(Done::Wrote);
                }
                if *b.get(vs)? == OBJECT {
                    obj = vs;
                    continue;
                }
                // A parent that is not an object becomes a clean object (clause 10).
                if val.first() == Some(&UNDEF) && !f.plant_nolaw {
                    return Some(Done::Nothing);
                }
                out.extend_from_slice(b.get(..vs)?);
                chain(out, path.get(i + 1..)?, val);
                out.extend_from_slice(b.get(ve..)?);
                return Some(Done::Wrote);
            }
            None => {
                if val.first() == Some(&UNDEF) && !f.plant_nolaw {
                    return Some(Done::Nothing); // absent, and set to `undefined`
                }
                out.extend_from_slice(b.get(..s.count_at.0)?);
                put_varint(out, s.count + 1);
                out.extend_from_slice(b.get(s.count_at.1..s.ins)?);
                put_text(out, name);
                chain(out, path.get(i + 1..)?, val);
                out.extend_from_slice(b.get(s.ins..)?);
                return Some(Done::Wrote);
            }
        }
    }
    None
}

/// `{ a: { b: ... val } }` for the names left: each new object has one key,
/// so it is sorted in either form.
fn chain(out: &mut Vec<u8>, names: &[&[u8]], val: &[u8]) {
    for n in names {
        out.push(OBJECT);
        out.push(1);
        put_text(out, n);
    }
    out.extend_from_slice(val);
}

/// Writes into `out` the row `b` without the field at `path`.
pub fn remove_field(b: &[u8], path: &[&[u8]], f: Form, out: &mut Vec<u8>) -> Option<Done> {
    out.clear();
    let mut obj = 0usize;
    for (i, name) in path.iter().enumerate() {
        if *b.get(obj)? != OBJECT {
            return Some(Done::Nothing); // a parent that is not an object
        }
        let s = spot(b, obj, name, f.sorted)?;
        let Some((ks, vs, ve)) = s.hit else { return Some(Done::Nothing) };
        if i + 1 < path.len() {
            obj = vs;
            continue;
        }
        if *b.get(vs)? == UNDEF {
            return Some(Done::Nothing); // `data` removes nothing from a field that holds `undefined`
        }
        out.extend_from_slice(b.get(..s.count_at.0)?);
        put_varint(out, s.count - 1);
        out.extend_from_slice(b.get(s.count_at.1..ks)?);
        out.extend_from_slice(b.get(ve..)?);
        return Some(Done::Wrote);
    }
    None
}

// ── equals ────────────────────────────────────────────────────────────────

/// Whether two values, each in the form's legal form, are equal: deep, and
/// by value. K2: equal values have equal bytes. K1: the same keys may sit in
/// another order, so bytes that differ are compared field by field.
pub fn equals(a: &[u8], b: &[u8], f: Form) -> bool {
    if a == b {
        return true;
    }
    if f.sorted || a.len() != b.len() {
        // K1: a permutation of the same fields has the same length.
        return false;
    }
    deep(a, 0, b, 0).is_some()
}

/// Compares the values at `pa` in `a` and `pb` in `b`: their ends when they
/// are equal, `None` when they are not.
fn deep(a: &[u8], pa: usize, b: &[u8], pb: usize) -> Option<(usize, usize)> {
    let t = *a.get(pa)?;
    if t != *b.get(pb)? {
        return None;
    }
    match t {
        ARRAY => {
            let (n, mut qa) = varint(a, pa + 1)?;
            let (m, mut qb) = varint(b, pb + 1)?;
            if n != m {
                return None;
            }
            for _ in 0..n {
                (qa, qb) = deep(a, qa, b, qb)?;
            }
            Some((qa, qb))
        }
        OBJECT => deep_object(a, pa, b, pb),
        _ => {
            let ea = end_of(a, pa)?;
            let eb = end_of(b, pb)?;
            (a.get(pa..ea)? == b.get(pb..eb)?).then_some((ea, eb))
        }
    }
}

/// Two objects: each of a's keys is looked for first where b's walk has got
/// to; when it is not there, b's fields are listed once and searched.
fn deep_object(a: &[u8], pa: usize, b: &[u8], pb: usize) -> Option<(usize, usize)> {
    let (n, mut qa) = varint(a, pa + 1)?;
    let (m, body) = varint(b, pb + 1)?;
    if n != m {
        return None;
    }
    let count = usize::try_from(n).ok()?;
    let mut qb = body; // where b's next field in step starts
    let mut in_step = true; // every field so far was found in step
                            // b's fields, once listed: (key start, key end).
    let mut near = [(0usize, 0usize); NEAR];
    let mut far: Vec<(usize, usize)> = Vec::new();
    let mut listed = false;
    for _ in 0..count {
        let (s, e) = text_at(a, qa)?;
        let key = a.get(s..e)?;
        if in_step {
            let (bs, be) = text_at(b, qb)?;
            if b.get(bs..be)? == key {
                (qa, qb) = deep(a, e, b, be)?;
                continue;
            }
            in_step = false;
        }
        if !listed {
            let mut q = body;
            for j in 0..count {
                let (ks, ke) = text_at(b, q)?;
                if j < NEAR {
                    *near.get_mut(j)? = (ks, ke);
                } else {
                    far.push((ks, ke));
                }
                q = end_of(b, ke)?;
            }
            qb = q; // b's end
            listed = true;
        }
        let mut vb = None;
        for j in 0..count {
            let (ks, ke) = if j < NEAR { *near.get(j)? } else { *far.get(j - NEAR)? };
            if b.get(ks..ke)? == key {
                vb = Some(ke);
                break;
            }
        }
        qa = deep(a, e, b, vb?)?.0;
    }
    Some((qa, qb))
}

// ── the bench: rows in places, and the timed loops of P1 and P2 ─────────

/// A place's size, as the stacked form's slot store.
pub const PLACE: usize = 128;

/// The ops the bench times.
pub const OP_WHOLE: u32 = 1;
/// A field write.
pub const OP_SET: u32 = 2;
/// A field remove.
pub const OP_REMOVE: u32 = 3;
/// The `equals` check of the row against the op's value.
pub const OP_EQUALS: u32 = 4;
/// The strict check of the op's value alone (recorded, not judged).
pub const OP_CHECK: u32 = 5;

/// Rows held in places.
#[derive(Debug, Default)]
pub struct Bench {
    places: Vec<u8>,
    saved: Vec<u8>,
    rows: usize,
    out: Vec<u8>,
}

/// What a run of the bench did.
#[derive(Debug, Default, Clone, Copy)]
pub struct Report {
    /// Nanoseconds in the timed passes.
    pub ns: u64,
    /// Ops in the timed passes.
    pub ops: u64,
    /// Writes that changed a row, checks that said equal or legal.
    pub yes: u64,
    /// Writes that changed nothing, checks that said not equal or not legal.
    pub no: u64,
    /// Writes refused: a value not legal, or a row that would not fit.
    pub refused: u64,
}

impl Bench {
    /// Places for `offs.len() - 1` rows, row i being `bytes[offs[i]..offs[i + 1]]`.
    pub fn load(bytes: &[u8], offs: &[u32]) -> Option<Bench> {
        let rows = offs.len().checked_sub(1)?;
        let mut places = vec![0u8; rows.checked_mul(PLACE)?];
        for i in 0..rows {
            let a = usize::try_from(*offs.get(i)?).ok()?;
            let e = usize::try_from(*offs.get(i + 1)?).ok()?;
            let v = bytes.get(a..e)?;
            let p = places.get_mut(i * PLACE..(i + 1) * PLACE)?;
            *p.first_mut()? = u8::try_from(v.len()).ok().filter(|&n| usize::from(n) < PLACE)?;
            p.get_mut(1..=v.len())?.copy_from_slice(v);
        }
        Some(Bench { places, saved: Vec::new(), rows, out: Vec::with_capacity(PLACE) })
    }

    /// How many rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Row `i`'s bytes.
    pub fn row(&self, i: usize) -> Option<&[u8]> {
        let p = self.places.get(i.checked_mul(PLACE)?..(i + 1) * PLACE)?;
        p.get(1..=usize::from(*p.first()?))
    }

    /// One op on row `i`; `Some(true)` when it wrote or said yes.
    pub fn one(&mut self, op: u32, i: usize, val: &[u8], path: &[&[u8]], f: Form) -> Option<bool> {
        let at = i.checked_mul(PLACE)?;
        let place = self.places.get_mut(at..at + PLACE)?;
        let (len, rest) = place.split_first_mut()?;
        let row = rest.get(..usize::from(*len))?;
        match op {
            OP_EQUALS => Some(equals(row, val, f)),
            OP_CHECK => Some(check(val, f)),
            OP_WHOLE => {
                if !check(val, f) {
                    return None;
                }
                *len = u8::try_from(val.len()).ok().filter(|&n| usize::from(n) < PLACE)?;
                rest.get_mut(..val.len())?.copy_from_slice(val);
                Some(true)
            }
            OP_SET | OP_REMOVE => {
                let done = if op == OP_SET {
                    if !check(val, f) || (f.no_undef && val.first() == Some(&UNDEF)) {
                        return None; // under U2 a write of `undefined` is a remove
                    }
                    set_field(row, path, val, f, &mut self.out)?
                } else {
                    remove_field(row, path, f, &mut self.out)?
                };
                if done == Done::Nothing {
                    return Some(false);
                }
                let n = self.out.len();
                *len = u8::try_from(n).ok().filter(|&n| usize::from(n) < PLACE)?;
                rest.get_mut(..n)?.copy_from_slice(&self.out);
                Some(true)
            }
            _ => None,
        }
    }

    /// Runs `op` over `order` (op j on row `order[j]` with value
    /// `vals[voffs[j]..voffs[j + 1]]`): `warm` passes untimed, then `passes`
    /// timed. With `restore`, the places are put back before every pass,
    /// untimed.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        op: u32,
        f: Form,
        vals: &[u8],
        voffs: &[u32],
        path: &[&[u8]],
        order: &[u32],
        warm: u32,
        passes: u32,
        restore: bool,
    ) -> Option<Report> {
        if voffs.len() != order.len() + 1 {
            return None;
        }
        if restore {
            self.saved.clone_from(&self.places);
        }
        let mut r = Report::default();
        for pass in 0..warm + passes {
            if restore && pass > 0 {
                self.places.copy_from_slice(&self.saved);
            }
            let timed = pass >= warm;
            let t = Instant::now();
            let mut yes = 0u64;
            let mut no = 0u64;
            let mut refused = 0u64;
            for (j, &row) in order.iter().enumerate() {
                let a = usize::try_from(*voffs.get(j)?).ok()?;
                let e = usize::try_from(*voffs.get(j + 1)?).ok()?;
                match self.one(op, usize::try_from(row).ok()?, vals.get(a..e)?, path, f) {
                    Some(true) => yes += 1,
                    Some(false) => no += 1,
                    None => refused += 1,
                }
            }
            if timed {
                r.ns += u64::try_from(t.elapsed().as_nanos()).ok()?;
                r.ops += order.len() as u64;
                r.yes += yes;
                r.no += no;
                r.refused += refused;
            }
        }
        if restore {
            self.places.copy_from_slice(&self.saved);
        }
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: Form = Form { sorted: false, no_undef: false, plant_nolaw: false };
    const K2: Form = Form { sorted: true, no_undef: false, plant_nolaw: false };
    const U2: Form = Form { sorted: false, no_undef: true, plant_nolaw: false };

    fn obj(fields: &[(&str, &[u8])]) -> Vec<u8> {
        let mut v = vec![OBJECT];
        put_varint(&mut v, fields.len() as u64);
        for (k, x) in fields {
            put_text(&mut v, k.as_bytes());
            v.extend_from_slice(x);
        }
        v
    }
    const ONE: &[u8] = &[5, 2];
    const TWO: &[u8] = &[5, 4];

    #[test]
    fn the_check_keeps_each_form() {
        let ba = obj(&[("b", ONE), ("a", TWO)]);
        let ab = obj(&[("a", TWO), ("b", ONE)]);
        let aa = obj(&[("a", ONE), ("a", TWO)]);
        assert!(check(&ba, K1) && check(&ab, K1) && !check(&aa, K1));
        assert!(!check(&ba, K2) && check(&ab, K2) && !check(&aa, K2));
        let u = obj(&[("a", &[UNDEF])]);
        assert!(check(&u, K1) && !check(&u, U2));
        assert!(check(&[ARRAY, 1, UNDEF], U2)); // an element may be `undefined`
    }

    #[test]
    fn a_new_key_goes_last_or_in_its_place() {
        let row = obj(&[("a", ONE), ("c", ONE)]);
        let mut out = Vec::new();
        assert_eq!(set_field(&row, &[b"b"], TWO, K1, &mut out), Some(Done::Wrote));
        assert_eq!(out, obj(&[("a", ONE), ("c", ONE), ("b", TWO)]));
        assert_eq!(set_field(&row, &[b"b"], TWO, K2, &mut out), Some(Done::Wrote));
        assert_eq!(out, obj(&[("a", ONE), ("b", TWO), ("c", ONE)]));
        assert_eq!(set_field(&row, &[b"c"], ONE, K2, &mut out), Some(Done::Nothing));
        assert_eq!(set_field(&row, &[b"z"], &[UNDEF], K1, &mut out), Some(Done::Nothing));
    }

    #[test]
    fn a_nested_write_makes_its_parent() {
        let row = obj(&[("a", ONE)]);
        let mut out = Vec::new();
        assert_eq!(set_field(&row, &[b"a", b"x"], TWO, K1, &mut out), Some(Done::Wrote));
        assert_eq!(out, obj(&[("a", &obj(&[("x", TWO)]))]));
        let nested = obj(&[("p", &obj(&[("z", ONE)]))]);
        assert_eq!(set_field(&nested, &[b"p", b"m"], TWO, K2, &mut out), Some(Done::Wrote));
        assert_eq!(out, obj(&[("p", &obj(&[("m", TWO), ("z", ONE)]))]));
        assert_eq!(remove_field(&out.clone(), &[b"p", b"m"], K2, &mut out), Some(Done::Wrote));
        assert_eq!(out, nested);
    }

    #[test]
    fn equals_finds_keys_in_another_order() {
        let ab = obj(&[("a", TWO), ("b", ONE)]);
        let ba = obj(&[("b", ONE), ("a", TWO)]);
        let bb = obj(&[("b", TWO), ("a", ONE)]);
        assert!(equals(&ab, &ba, K1));
        assert!(!equals(&ab, &bb, K1));
        assert!(!equals(&ab, &ba, K2)); // K2 never holds `ba`
    }
}
