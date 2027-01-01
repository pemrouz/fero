//! The plain model of the log end that the tests of drawn writes hold the
//! kernel to (`tests/mix.rs`, `tests/mix_calls.rs`), written apart from the
//! judge.

// A test file uses the part it needs.
#![allow(dead_code)]

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::judge::{
    ABSENT_PATH, ABSENT_ROW, BAD_ARG, BAD_KEY, BAD_SHAPE, CONFLICT, CROSS_PARTITION, FENCED, FIELD_TTL, LEFT_OUT,
    SPARSE_HOLE, UNENCODABLE,
};
use wire::change::put_steps;
use wire::code::RETRY;
use wire::edit::{
    leaf_at, names_inherited_but_proto, names_proto, remove_at, set_at, shape_at, Edit, Leaf, Shape, Step,
};
use wire::num::put_varint;
use wire::record::Body;
use wire::slot::slot_of;
use wire::value::{equals, part, Part, Value, ARRAY, BYTES, UNDEFINED};
use wire::version::put_position;
use wire::{Keys, Reader};

use crate::common::ask::{enc, num, steps, v, Ask, What, G, O, S};
use crate::common::bench::Bench;

/// A row at the log end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub version: u64,
    pub here: bool,
    pub value: Vec<u8>,
    pub end: u64,
    pub length: u64,
    pub tie: u64,
}

/// An answer: its code, version, current and value. One kept has no value.
pub type Kept = (u8, Option<u64>, Option<u64>, Option<Vec<u8>>);

/// The answers kept of a stream, each its code, version and current.
pub type Codes = BTreeMap<u64, (u8, Option<u64>, Option<u64>)>;

#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub mark: u64,
    pub kept: BTreeMap<u64, Kept>,
    /// The entry that holds each kept answer's record, and the numbers that
    /// are a call's take: only a test that asks calls fills them.
    pub at: BTreeMap<u64, u64>,
    pub calls: BTreeSet<u64>,
}

/// The log end, kept the plain way.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub rows: BTreeMap<(String, String), Row>,
    pub seq: BTreeMap<u16, u64>,
    pub fences: BTreeMap<(u16, String), u64>,
    pub streams: BTreeMap<(u16, u64), Stream>,
    /// How many records it ever made.
    pub made: u64,
    /// The sessions whose end the log holds, and the last writer time: only
    /// a test that draws lapses or cuts the log reads them.
    pub ended: BTreeSet<u64>,
    pub time: u64,
}

/// Why a write is not taken: its code and what its answer names.
pub type No = (u8, Option<u64>);

pub fn slot(part: &str) -> u16 {
    slot_of(Reader::new(&rows(part, "")).steps().unwrap().payload().unwrap(), 1)
}

/// A step's name: a text's own, a number's after a `#`.
fn step(name: &str) -> S {
    name.strip_prefix('#').map_or_else(|| name.into(), |n| n.parse::<u64>().unwrap().into())
}

/// The bytes of the row key `[part, row]`, each step by its name.
pub fn rows(part: &str, row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[step(part).step(), step(row).step()]);
    out
}

pub fn name(s: &S) -> String {
    match s {
        S::Text(t) => t.clone(),
        S::Number(n) => format!("#{n}"),
    }
}

/// 2^53: a whole number of milliseconds is below it.
const SAFE: f64 = 9_007_199_254_740_992.0;

/// Times to add that are left out, the last once the writer time is added.
pub const ODD: [Value; 4] =
    [Value::Int(-1), Value::Null, Value::Float(0x3fe0_0000_0000_0000), Value::Float(0x433f_ffff_ffff_ffff)];

/// Whether `x` is -0 or below it.
fn minus(x: f64) -> bool {
    x.is_sign_negative()
}

fn number(b: &[u8]) -> Option<f64> {
    match part(b) {
        Ok(Part::Int(n)) => Some(f64::from(n)),
        Ok(Part::Float(f)) => Some(f64::from_bits(f)),
        _ => None,
    }
}

impl Model {
    pub fn next(&mut self, slot: u16) -> u64 {
        self.made += 1;
        let s = self.seq.entry(slot).or_default();
        *s += 1;
        *s
    }

    /// One write, past its stream's check: its version, and its op's result.
    pub fn one(&mut self, a: &Ask, w: Option<u64>, removes: &[String]) -> Result<Kept, No> {
        let (p, r) = (name(&a.key[0]), name(&a.key[1]));
        let slot = slot(&p);
        let k = (p.clone(), r);
        let path: Vec<Step<'_>> = steps(&a.path);
        let path = &path[..];
        let left = |c: bool| if c { Err((LEFT_OUT, None)) } else { Ok(()) };
        let fields = matches!(a.what, What::Op(O::Merge | O::Push, _));
        match &a.what {
            What::Op(O::Merge, m) => {
                left(!matches!(m, Value::Object(f) if !f.is_empty()) || (!path.is_empty() && a.ttl == 0))?;
            }
            What::Op(O::Push, m) => {
                left(!matches!(m, Value::Array(i) if !i.is_empty() && !i.contains(&Value::Undefined)))?;
            }
            What::Op(O::Now, x) => {
                left(!number(&enc(x)).is_some_and(|x| (0.0..SAFE).contains(&x) && x.fract() == 0.0 && !minus(x)))?;
            }
            What::Op(O::Touch, _) => {}
            What::Op(_, x) => left(number(&enc(x)).is_none())?,
            _ => {}
        }
        let is_touch = matches!(a.what, What::Op(O::Touch, _));
        if names_proto(path) {
            return Err((BAD_KEY, None));
        }
        let timed = a.ttl != 0 || is_touch;
        if (timed || a.tie) && (!path.is_empty() || fields) {
            return Err((FIELD_TTL, None));
        }
        if timed && w.is_none() {
            return Err((RETRY, None));
        }
        left(names_inherited_but_proto(path))?;
        let row = self.rows.get(&k).cloned().unwrap_or_default();
        if let G::Lock(n, t) = &a.guard {
            let f = self.fences.get(&(slot, n.clone())).copied().unwrap_or(0);
            if t.seq() < f {
                return Err((FENCED, Some(f)));
            }
        }
        let gone = matches!(a.what, What::Remove);
        if row.here && !path.is_empty() {
            if !gone && leaf_at(&row.value, path).is_err() {
                return Err((BAD_SHAPE, None));
            }
            match shape_at(&row.value, path, gone).unwrap() {
                Shape::Fits => {}
                Shape::AbsentPath => return Err((ABSENT_PATH, None)),
                Shape::BadShape => return Err((BAD_SHAPE, None)),
                Shape::SparseHole => return Err((SPARSE_HOLE, None)),
            }
        }
        if !gone && !path.is_empty() && !row.here {
            return Err((ABSENT_ROW, None));
        }
        let leaf = if row.here { leaf_at(&row.value, path).ok() } else { Some(Leaf::Undefined) };
        let there = !matches!(leaf, Some(Leaf::Undefined)) && leaf != Some(Leaf::Value(&[UNDEFINED]));
        let pass = match &a.guard {
            G::None | G::Lock(..) => true,
            G::Version(n) => *n == row.version,
            G::Absent => {
                if path.is_empty() {
                    !row.here
                } else {
                    !there
                }
            }
            G::Present => {
                if path.is_empty() {
                    row.here
                } else {
                    there
                }
            }
            G::Equals(x) => match leaf {
                Some(Leaf::Value(b)) => equals(b, &enc(x)),
                Some(l) => l.is(&enc(x)),
                None => false,
            },
            G::Expired => {
                if row.here && row.end != 0 && w.is_none() {
                    return Err((RETRY, None));
                }
                !row.here || (row.end != 0 && row.end < w.unwrap_or(0))
            }
        };
        let conflict = Err((CONFLICT, Some(row.version)));
        if !pass {
            return conflict;
        }
        if gone && !row.here {
            self.next(slot);
            self.raise(slot, &a.guard);
            return Ok((0, Some(row.version), None, None));
        }
        let mut length = a.ttl;
        let mut tie = if a.tie { a.stream } else { 0 };
        let mut made = None;
        let set: Option<Vec<u8>> = match &a.what {
            What::Remove => None,
            What::Set(x) => Some(enc(x)),
            What::Op(O::Touch, _) => {
                if !row.here {
                    return Err((ABSENT_ROW, None));
                }
                if a.ttl == 0 {
                    length = row.length;
                    if length == 0 {
                        return Err((BAD_ARG, None));
                    }
                }
                if row.tie == a.stream {
                    tie = row.tie;
                }
                Some(row.value.clone())
            }
            What::Op(O::Merge, Value::Object(fields)) => {
                if !row.here {
                    for (n, _) in fields {
                        let s = [Step::Text(n)];
                        if names_proto(&s[..]) {
                            return Err((BAD_KEY, None));
                        }
                        left(names_inherited_but_proto(&s[..]))?;
                    }
                    Some(enc(&Value::Object(fields.clone())))
                } else {
                    if !matches!(part(&row.value), Ok(Part::Object(_))) {
                        return conflict;
                    }
                    for (n, _) in fields {
                        let s = [Step::Text(n)];
                        if names_proto(&s[..]) {
                            return Err((BAD_KEY, None));
                        }
                        left(names_inherited_but_proto(&s[..]))?;
                    }
                    let mut row = row;
                    for (n, x) in fields {
                        row.version = self.next(slot);
                        let mut out = Vec::new();
                        if set_at(&row.value, &[Step::Text(n)][..], &enc(x), &mut out).unwrap() == Edit::Changed {
                            row.value = out;
                        }
                    }
                    self.raise(slot, &a.guard);
                    let at = row.version;
                    self.rows.insert(k, row);
                    return Ok((0, Some(at), None, None));
                }
            }
            What::Op(O::Push, Value::Array(items)) => {
                let length = |n: usize| Some(num(f64::from(u32::try_from(n).unwrap())));
                match leaf {
                    Some(Leaf::Value(b)) if matches!(part(b), Ok(Part::Array(_))) => {
                        let Ok(Part::Array(held)) = part(b) else { unreachable!() };
                        let from = held.count();
                        let mut row = row;
                        for (i, x) in items.iter().enumerate() {
                            row.version = self.next(slot);
                            let at = (from + i).to_string();
                            let mut to = path.to_vec();
                            to.push(Step::Text(&at));
                            let mut out = Vec::new();
                            let done = set_at(&row.value, &to[..], &enc(x), &mut out).unwrap();
                            assert_eq!(done, Edit::Changed, "an item past the last");
                            row.value = out;
                        }
                        self.raise(slot, &a.guard);
                        let at = row.version;
                        self.rows.insert(k, row);
                        return Ok((0, Some(at), None, length(from + items.len())));
                    }
                    Some(Leaf::Undefined) => {}
                    Some(Leaf::Value(b)) if b == [UNDEFINED] => {}
                    _ => return conflict,
                }
                made = length(items.len());
                Some(enc(&Value::Array(items.clone())))
            }
            What::Op(O::Now, x) => {
                let Some(w) = w else { return Err((RETRY, None)) };
                let at = f64::from(u32::try_from(w).unwrap()) + number(&enc(x)).unwrap();
                left(at >= SAFE)?;
                made = Some(num(at));
                made.clone()
            }
            What::Op(o, x) => {
                let x = number(&enc(x)).unwrap();
                let now = match leaf {
                    Some(Leaf::Undefined) => None,
                    Some(Leaf::Value(b)) if b == [UNDEFINED] => None,
                    Some(Leaf::Value(b)) => match number(b) {
                        Some(n) => Some(n),
                        None => return conflict,
                    },
                    _ => return conflict,
                };
                let sum = now.unwrap_or(0.0) + x;
                let got = match o {
                    O::Add => sum,
                    O::Max => now.map_or(x, |n| n.max(x)),
                    O::Min => now.map_or(x, |n| n.min(x)),
                    O::Bounded(lo, hi) => {
                        let (lo, hi) = (
                            lo.as_ref().map(|b| number(&enc(b)).unwrap()),
                            hi.as_ref().map(|b| number(&enc(b)).unwrap()),
                        );
                        if lo.is_some_and(|l| sum < l) || hi.is_some_and(|h| sum > h) {
                            return conflict;
                        }
                        sum
                    }
                    _ => unreachable!(),
                };
                made = Some(num(got));
                made.clone()
            }
            What::Room(_) => {
                unreachable!("{removes:?}")
            }
            _ => unreachable!(),
        };
        let at = self.next(slot);
        self.raise(slot, &a.guard);
        let mut row = row;
        row.version = at;
        if path.is_empty() {
            row.here = set.is_some();
            row.value = set.unwrap_or_default();
            let ends = timed && row.here;
            row.end = if ends { w.unwrap() + length } else { 0 };
            row.length = if ends { length } else { 0 };
            row.tie = tie;
        } else {
            let mut out = Vec::new();
            let e = match &set {
                Some(b) => set_at(&row.value, path, b, &mut out),
                None => remove_at(&row.value, path, &mut out),
            };
            if e.unwrap() == Edit::Changed {
                row.value = out;
            }
        }
        self.rows.insert(k, row);
        Ok((0, Some(at), None, made))
    }

    pub fn raise(&mut self, slot: u16, g: &G) {
        if let G::Lock(n, t) = g {
            let f = self.fences.entry((slot, n.clone())).or_default();
            *f = (*f).max(t.seq());
        }
    }

    /// A room write, its removes in the order the kernel made them.
    pub fn room(&mut self, a: &Ask, removes: &[String]) -> Result<Kept, No> {
        let p = name(&a.key[0]);
        let slot = slot(&p);
        let What::Room(rows) = &a.what else { unreachable!() };
        let given: Vec<(String, Value)> = match rows {
            Some(Value::Object(f)) => f.clone(),
            _ => Vec::new(),
        };
        if given.iter().any(|(_, x)| *x == Value::Undefined) {
            return Err((UNENCODABLE, None));
        }
        let mut last = None;
        for (r, x) in &given {
            let at = self.next(slot);
            last = Some(at);
            self.rows.insert((p.clone(), r.clone()), Row { version: at, here: true, value: enc(x), ..Row::default() });
        }
        let mut want: Vec<String> = self
            .rows
            .iter()
            .filter(|((q, r), row)| *q == p && row.here && !given.iter().any(|(g, _)| g == r))
            .map(|((_, r), _)| r.clone())
            .collect();
        let mut got = removes.to_vec();
        got.sort();
        want.sort();
        assert_eq!(got, want, "the rows a room write removes");
        for r in removes {
            let at = self.next(slot);
            last = Some(at);
            self.rows.insert((p.clone(), r.clone()), Row { version: at, ..Row::default() });
        }
        let at = last.unwrap_or_else(|| self.next(slot));
        Ok((0, Some(at), None, None))
    }

    /// One ask: its answer's code, version, current, value, and whether it
    /// is skipped.
    pub fn judge(&mut self, a: &Ask, w: Option<u64>, removes: &[String]) -> (Kept, bool) {
        let slot = slot(&name(&a.key[0]));
        let n = a.number.unwrap();
        let s = self.streams.entry((slot, a.stream)).or_default();
        if n <= s.mark {
            return match s.kept.get(&n) {
                Some(k) => ((k.0, k.1, k.2, None), false),
                None => ((0, None, None, None), true),
            };
        }
        let was = self.clone();
        // A batch's item refused, by its place.
        let mut item = None;
        let got = if matches!(a.what, What::Room(_)) {
            self.room(a, removes)
        } else if a.more.is_empty() {
            self.one(a, w, removes)
        } else if a.more.iter().any(|m| m.key[0].step() != a.key[0].step()) {
            Err((CROSS_PARTITION, None))
        } else {
            let mut list = vec![ARRAY];
            put_varint(&mut list, a.count);
            let mut last = None;
            let mut no = None;
            for (nth, i) in (0u8..).zip(core::iter::once(a).chain(&a.more)) {
                let i = Ask { stream: a.stream, ..i.clone() };
                match self.one(&i, w, removes) {
                    Ok(k) => {
                        list.push(ARRAY);
                        put_varint(&mut list, if k.3.is_some() { 2 } else { 1 });
                        let mut at = Vec::new();
                        put_position(&mut at, v(k.1.unwrap()));
                        list.push(BYTES);
                        put_varint(&mut list, at.len() as u64);
                        list.extend(at);
                        list.extend(k.3.unwrap_or_default());
                        last = k.1;
                    }
                    Err((code, _)) => {
                        // The version or the fence as it stands once all is
                        // put back.
                        let current = match (code, &i.guard) {
                            (CONFLICT, _) => {
                                Some(was.rows.get(&(name(&i.key[0]), name(&i.key[1]))).map_or(0, |r| r.version))
                            }
                            (FENCED, G::Lock(l, _)) => Some(was.fences.get(&(slot, l.clone())).copied().unwrap_or(0)),
                            _ => None,
                        };
                        no = Some((code, current));
                        item = (![RETRY, LEFT_OUT].contains(&code)).then(|| vec![nth]);
                        break;
                    }
                }
            }
            match no {
                Some(no) => Err(no),
                None => Ok((0, last, None, Some(list))),
            }
        };
        let answer = match got {
            Ok(k) => k,
            Err((code, current)) => {
                *self = was;
                let k = (code, None, current, item);
                if (a.copy == 0 && !a.marked) || code == RETRY || code == LEFT_OUT || (a.marked && code == FENCED) {
                    return (k, false);
                }
                self.next(slot);
                k
            }
        };
        let s = self.streams.entry((slot, a.stream)).or_default();
        s.mark = n;
        s.kept.retain(|&m, _| m >= a.floor);
        let kept = (answer.0, answer.1, answer.2.filter(|_| answer.0 == CONFLICT), None);
        s.kept.insert(n, kept);
        (answer, false)
    }
}

/// The whole removes ask `a` made in the open batch, by row.
pub fn removes(b: &Bench, a: &Ask) -> Vec<String> {
    let (bytes, count) = b.g.open();
    let by = (a.stream, a.number.unwrap());
    read(bytes, count).into_iter().filter(|r| r.1 && r.3 == by).map(|r| r.0 .1).collect()
}

/// Each record of `bytes`: its key, whether it is a whole remove, whether
/// it is an expiry, and its stream and number.
pub type Rec = ((String, String), bool, bool, (u64, u64));

pub fn read(bytes: &[u8], count: u32) -> Vec<Rec> {
    let mut r = Reader::new(bytes);
    let mut keys = Keys::new();
    (0..count)
        .map(|_| {
            let rec = r.record(&mut keys).expect("a record reads strictly");
            let (row, whole, n) = match rec.body {
                Body::Change { change, numbers, .. } => {
                    (change.rows(), change.path().left() == 0 && change.value().is_none(), numbers)
                }
                Body::Outcome { row, numbers, .. } => (row, false, numbers),
                _ => panic!("no such record here"),
            };
            let mut t = row.map(|s| match s {
                Step::Text(t) => t.to_string(),
                Step::Number(n) => format!("#{n}"),
            });
            ((t.next().unwrap(), t.next().unwrap_or_default()), whole, rec.reason().is_some(), (n.stream, n.number))
        })
        .collect()
}

/// The fences of a copy, at its log end or applied, are the model's: but
/// those at 0, which a lock the copy never saw reads too, so a copy loaded
/// from a snapshot holds none of them.
pub fn fences(b: &Bench, m: &Model, end: bool, ctx: &str) {
    let mut got = BTreeMap::new();
    b.g.fences(&mut |s, n, a, e| {
        got.insert((s, n.to_string()), if end { e } else { a }.seq());
    });
    got.retain(|_, f| *f != 0);
    let mut want = m.fences.clone();
    want.retain(|_, f| *f != 0);
    assert_eq!(got, want, "{ctx}: the fences");
}

/// What a copy applied is the model after that entry.
pub fn applied(b: &Bench, m: &Model, ctx: &str) {
    let want: BTreeMap<Vec<u8>, (u64, Vec<u8>)> = m
        .rows
        .iter()
        .filter(|(_, r)| r.here)
        .map(|((p, r), row)| (rows(p, r), (row.version, row.value.clone())))
        .collect();
    let got: BTreeMap<_, _> = b.rows().into_iter().map(|(k, v, x)| (k, (v, x))).collect();
    assert_eq!(got, want, "{ctx}: the rows");
    for ((p, r), row) in &m.rows {
        let k = rows(p, r);
        let (a, _) = b.g.endings(&b.c, &k).unwrap();
        assert_eq!((a.end, a.length), (row.end, row.length), "{ctx}: {p} {r}'s end");
        assert_eq!(b.g.ties(&b.c, &k).unwrap().0, row.tie, "{ctx}: {p} {r}'s tie");
    }
    fences(b, m, false, ctx);
    let mut marks = BTreeMap::new();
    let mut kept: BTreeMap<(u16, u64), Codes> = BTreeMap::new();
    b.g.table(&mut |t| match t {
        kernel::TableItem::Mark { slot, stream, mark } if stream != 0 => {
            marks.insert((u16::try_from(slot).unwrap(), stream), mark);
        }
        kernel::TableItem::Kept { slot, stream, number, code, version, current, .. } if stream != 0 => {
            kept.entry((u16::try_from(slot).unwrap(), stream))
                .or_default()
                .insert(number, (code, version.map(|v| v.seq()), current.map(|v| v.seq())));
        }
        _ => {}
    });
    let streams = || m.streams.iter().filter(|(_, s)| s.mark != 0);
    assert_eq!(marks, streams().map(|(k, s)| (*k, s.mark)).collect(), "{ctx}: the marks");
    let want: BTreeMap<_, _> =
        streams().map(|(k, s)| (*k, s.kept.iter().map(|(n, k)| (*n, (k.0, k.1, k.2))).collect())).collect();
    assert_eq!(kept, want, "{ctx}: the answers kept");
}
