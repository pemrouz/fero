//! Every kind of write on a few rows, drawn together: plain writes, ops,
//! merges, removes, batches and room writes, with guards, ttls, ties and
//! locks, sent again at times, while batches are sealed, dropped, placed,
//! committed and applied and the lead goes to and fro between two copies.
//! A plain model of the log end, written apart from the judge, says each
//! answer, each row and each table at every step; a copy that replays the
//! log ends the same.
//!
//! `MIX_SEEDS=5000 MIX_FROM=61` runs those seeds.

// The model's ops add as JavaScript does.
#![allow(clippy::float_arithmetic)]

extern crate alloc;

mod common;

use alloc::collections::BTreeMap;

use common::ask::{
    add, batch, enc, key, num, obj, op, other_part, remove, room, set, text, touch, v, Ask, What, G, O, P,
};
use common::bench::{Bench, Said};
use common::draw::Seeded;
use kernel::judge::{
    ABSENT_ROW, BAD_ARG, BAD_KEY, BAD_SHAPE, CONFLICT, CROSS_PARTITION, FENCED, FIELD_TTL, LEFT_OUT, SPARSE_HOLE,
    UNENCODABLE,
};
use kernel::EndItem;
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

/// A row at the log end.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    version: u64,
    here: bool,
    value: Vec<u8>,
    end: u64,
    length: u64,
    tie: u64,
}

/// An answer: its code, version, current and value. One kept has no value.
type Kept = (u8, Option<u64>, Option<u64>, Option<Vec<u8>>);

/// The answers kept of a stream, each its code, version and current.
type Codes = BTreeMap<u64, (u8, Option<u64>, Option<u64>)>;

#[derive(Clone, Debug, Default)]
struct Stream {
    mark: u64,
    kept: BTreeMap<u64, Kept>,
}

/// The log end, kept the plain way.
#[derive(Clone, Debug, Default)]
struct Model {
    rows: BTreeMap<(String, String), Row>,
    seq: BTreeMap<u16, u64>,
    fences: BTreeMap<(u16, String), u64>,
    streams: BTreeMap<(u16, u64), Stream>,
}

/// Why a write is not taken: its code and what its answer names.
type No = (u8, Option<u64>);

fn slot(part: &str) -> u16 {
    slot_of(part.as_bytes(), 1)
}

fn name(s: &common::ask::S) -> String {
    match s {
        common::ask::S::Text(t) => t.clone(),
        common::ask::S::Number(n) => n.to_string(),
    }
}

fn number(b: &[u8]) -> Option<f64> {
    match part(b) {
        Ok(Part::Int(n)) => Some(f64::from(n)),
        Ok(Part::Float(f)) => Some(f64::from_bits(f)),
        _ => None,
    }
}

impl Model {
    fn next(&mut self, slot: u16) -> u64 {
        let s = self.seq.entry(slot).or_default();
        *s += 1;
        *s
    }

    /// One write, past its stream's check: its version, and its op's result.
    fn one(&mut self, a: &Ask, w: Option<u64>, item: bool, removes: &[String]) -> Result<Kept, No> {
        let (p, r) = (name(&a.key[0]), name(&a.key[1]));
        let slot = slot(&p);
        let k = (p.clone(), r);
        let path: Vec<Step<'_>> = common::ask::steps(&a.path);
        let path = &path[..];
        let left = |c: bool| if c { Err((LEFT_OUT, None)) } else { Ok(()) };
        let mut merge = false;
        match &a.what {
            What::Op(O::Merge, m) => {
                merge = true;
                left(!matches!(m, Value::Object(f) if !f.is_empty()) || (!path.is_empty() && a.ttl == 0) || item)?;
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
        if (timed || a.tie) && (!path.is_empty() || merge) {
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

    fn raise(&mut self, slot: u16, g: &G) {
        if let G::Lock(n, t) = g {
            let f = self.fences.entry((slot, n.clone())).or_default();
            *f = (*f).max(t.seq());
        }
    }

    /// A room write, its removes in the order the kernel made them.
    fn room(&mut self, a: &Ask, removes: &[String]) -> Result<Kept, No> {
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
    fn judge(&mut self, a: &Ask, w: Option<u64>, removes: &[String]) -> (Kept, bool) {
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
        let got = if matches!(a.what, What::Room(_)) {
            self.room(a, removes)
        } else if a.more.is_empty() {
            self.one(a, w, false, removes)
        } else if a.more.iter().any(|m| m.key[0].step() != a.key[0].step()) {
            Err((CROSS_PARTITION, None))
        } else {
            let mut list = vec![ARRAY];
            put_varint(&mut list, a.count);
            let mut last = None;
            let mut no = None;
            for i in core::iter::once(a).chain(&a.more) {
                let i = Ask { stream: a.stream, ..i.clone() };
                match self.one(&i, w, true, removes) {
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
                let k = (code, None, current, None);
                if a.copy == 0 || code == RETRY || code == LEFT_OUT {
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
fn removes(b: &Bench, a: &Ask) -> Vec<String> {
    let (bytes, count) = b.g.open();
    let by = (a.stream, a.number.unwrap());
    read(bytes, count).into_iter().filter(|r| r.1 && r.3 == by).map(|r| r.0 .1).collect()
}

/// Each record of `bytes`: its key, whether it is a whole remove, whether
/// it is an expiry, and its stream and number.
type Rec = ((String, String), bool, bool, (u64, u64));

fn read(bytes: &[u8], count: u32) -> Vec<Rec> {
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
                Step::Number(n) => n.to_string(),
            });
            ((t.next().unwrap(), t.next().unwrap_or_default()), whole, rec.reason().is_some(), (n.stream, n.number))
        })
        .collect()
}

struct Run {
    s: Seeded,
    on: [Bench; 2],
    lead: usize,
    term: u64,
    clock: u64,
    w: Option<u64>,
    m: Model,
    /// The model after each entry, the first before any.
    at: Vec<Model>,
    time: Vec<u64>,
    committed: u64,
    sent: Vec<Ask>,
    numbers: [u64; 2],
    due: BTreeMap<(u32, u64), Said>,
    ctx: String,
    seen: BTreeMap<u8, u32>,
}

const ROWS: [&str; 4] =
    ["a", "b", "c", "a long name of a row, so that the row and its key never sit in a place's words, x"];

impl Run {
    fn small(&mut self) -> Value {
        match self.s.below(14) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => text("txt"),
            3 => Value::Bytes(vec![1, 2, 3]),
            4 => Value::Array(vec![Value::Int(1), Value::Int(2)]),
            5 => obj(&[]),
            6 => obj(&[("a", Value::Int(1)), ("b", Value::Int(2))]),
            7 => obj(&[("b", obj(&[("a", Value::Int(3))]))]),
            8 => Value::Bool(true),
            9 => obj(&[("a", Value::Bytes(vec![9])), ("b", Value::Array(vec![]))]),
            10 => text(&"long ".repeat(30)),
            _ => Value::Int(i32::try_from(self.s.below(5)).unwrap()),
        }
    }

    fn row_value(&mut self) -> Value {
        if self.s.one_in(3) {
            self.small()
        } else {
            let names = ["a", "b", "0", "d"];
            let mut f: Vec<(String, Value)> = Vec::new();
            for n in names {
                if self.s.one_in(2) {
                    f.push((n.into(), self.small()));
                }
            }
            Value::Object(f)
        }
    }

    fn write(&mut self, part: &str) -> Ask {
        let row = *self.s.pick(&ROWS);
        let mut path: Vec<&str> = Vec::new();
        if self.s.one_in(2) {
            for _ in 0..=self.s.below(2) {
                path.push(self.s.pick(&["a", "b", "0", "2", "length", "d", "a", "b"]));
            }
            if self.s.one_in(40) {
                path.push(self.s.pick(&["__proto__", "toString"]));
            }
        }
        let small = |r: &mut Run| Value::Int(i32::try_from(r.s.below(5)).unwrap() - 2);
        let mut a = match self.s.below(12) {
            0..=3 => {
                let x = if path.is_empty() { self.row_value() } else { self.small() };
                set(row, &path, x)
            }
            4 | 5 => remove(row, &path),
            6 => {
                let x = self.small();
                let n = small(self);
                add(row, &path, if self.s.one_in(9) { x } else { n })
            }
            7 => {
                let n = small(self);
                let o = if self.s.one_in(2) { O::Max } else { O::Min };
                op(row, &path, o, n)
            }
            8 => {
                let n = small(self);
                op(row, &path, O::Bounded(Some(Value::Int(-1)), Some(Value::Int(3))), n)
            }
            9 => touch(row, if self.s.one_in(2) { 0 } else { 5 + self.s.below(40) }),
            _ => {
                let mut f: Vec<(String, Value)> = Vec::new();
                for n in ["b", "a", "z", "0"] {
                    if self.s.one_in(2) {
                        f.push((n.into(), self.small()));
                    }
                }
                if self.s.one_in(20) {
                    f.push((self.s.pick(&["__proto__", "toString"]).to_string(), Value::Int(1)));
                }
                op(row, if self.s.one_in(20) { &["a"] } else { &[] }, O::Merge, Value::Object(f))
            }
        };
        let touches = matches!(a.what, What::Op(O::Touch, _));
        if !touches && !matches!(a.what, What::Remove) {
            if self.s.one_in(5) {
                a = a.ttl(5 + self.s.below(40));
            }
            if self.s.one_in(6) {
                a = a.tied();
            }
        }
        a = a.part(part);
        let k = (part.to_string(), row.to_string());
        let now = self.m.rows.get(&k).cloned().unwrap_or_default();
        let g = match self.s.below(20) {
            0 | 1 => G::Version(if self.s.one_in(4) { self.s.below(9) } else { now.version }),
            2 | 3 => G::Absent,
            4 | 5 => G::Present,
            6 => G::Expired,
            7 | 8 => {
                let steps = common::ask::steps(&a.path);
                let x = if now.here {
                    match leaf_at(&now.value, &steps[..]) {
                        Ok(Leaf::Value(b)) => Reader::new(b).value_tree().unwrap(),
                        _ => Value::Undefined,
                    }
                } else {
                    Value::Undefined
                };
                G::Equals(if self.s.one_in(4) { self.small() } else { x })
            }
            9..=11 => {
                let l = *self.s.pick(&["l", "m"]);
                let f = self.m.fences.get(&(slot(part), l.to_string())).copied().unwrap_or(0);
                G::Lock(l.into(), v((f + self.s.below(3)).saturating_sub(1)))
            }
            _ => G::None,
        };
        a.guard(g)
    }

    fn fresh(&mut self) -> Ask {
        let part = *self.s.pick(&[P, P, P, other_part(), "z"]);
        let a = match self.s.below(10) {
            0 => {
                let rows = if self.s.one_in(3) {
                    None
                } else {
                    let mut f: Vec<(String, Value)> = Vec::new();
                    for n in ROWS {
                        if self.s.one_in(2) {
                            f.push((n.into(), self.row_value()));
                        }
                    }
                    Some(Value::Object(f))
                };
                room(rows).part(part)
            }
            1..=5 => {
                let mut all: Vec<Ask> = Vec::new();
                while all.len() < 2 || (all.len() < 7 && !self.s.one_in(3)) {
                    let q = if self.s.one_in(60) { other_part() } else { part };
                    let w = self.write(q);
                    if matches!(w.what, What::Op(O::Touch, _))
                        || (matches!(w.what, What::Op(O::Merge, _)) && !self.s.one_in(9))
                    {
                        continue;
                    }
                    // Mostly rows that lie near what a batch can take, so
                    // that some are taken whole.
                    let w = if self.s.one_in(2) { w.guard(G::None) } else { w };
                    all.push(w);
                }
                batch(&all)
            }
            _ => self.write(part),
        };
        let i = usize::try_from(self.s.below(2)).unwrap();
        self.numbers[i] += 1;
        let n = self.numbers[i];
        let floor = n.saturating_sub(self.s.below(8));
        let mut a = a.stream(10 + i as u64).floor(floor).again(n, 0);
        for m in &mut a.more {
            m.stream = a.stream;
        }
        a
    }

    fn token(a: Ask) -> Ask {
        let t = (u32::try_from(a.stream * 1000 + a.copy).unwrap(), a.number.unwrap());
        Ask { token: Some(t), ..a }
    }

    fn drawn(&mut self) -> Ask {
        let a = if !self.sent.is_empty() && self.s.one_in(5) {
            let i = self.sent.len() - 1 - usize::try_from(self.s.below(12)).unwrap() % self.sent.len();
            self.sent[i].copy += 1;
            self.sent[i].clone()
        } else {
            let a = self.fresh();
            self.sent.push(a.clone());
            a
        };
        Run::token(a)
    }

    /// A step of one ask or more.
    fn ask(&mut self) {
        let asks: Vec<Ask> =
            (0..if self.s.one_in(2) { 1 } else { 1 + self.s.below(5) }).map(|_| self.drawn()).collect();
        let b = &mut self.on[self.lead];
        b.asks(&asks);
        assert_eq!(b.fx.full, None);
        let (now, waiting) = (b.now(), b.waiting());
        let mut now = now.into_iter();
        for a in &asks {
            let ctx = format!("{}: {a:?} of {asks:?}", self.ctx);
            let gone = if matches!(a.what, What::Room(_)) { removes(&self.on[self.lead], a) } else { Vec::new() };
            let ((code, version, current, value), skipped) = self.m.judge(a, self.w, &gone);
            *self.seen.entry(if code == 0 && a.count > 1 && !skipped { 254 } else { code }).or_default() += 1;
            let (link, ask) = a.token.unwrap();
            let want = Said { link, ask, copy: a.copy, code, version, current, skipped, server: None, value };
            if let Some(got) = waiting.iter().rfind(|s| (s.link, s.ask) == (link, ask)) {
                assert_eq!(*got, Said { value: None, ..want.clone() }, "{ctx}");
                self.due.insert((link, ask), want);
            } else {
                assert_eq!(now.next(), Some(want), "{ctx}");
            }
        }
        assert_eq!(now.next(), None, "{}", self.ctx);
        self.check(&format!("{}: {asks:?}", self.ctx));
    }

    /// The leader's log end is the model's.
    fn check(&self, ctx: &str) {
        let b = &self.on[self.lead];
        let mut seen = 0;
        b.g.log_end(&b.c, &mut |e| match e {
            EndItem::Row { key: k, version, here, .. } => {
                let mut r = Reader::new(k).steps().unwrap();
                let mut t = || match r.next().unwrap() {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => n.to_string(),
                };
                let k2 = (t(), t());
                let row = self.m.rows.get(&k2).unwrap_or_else(|| panic!("{ctx}: a row the model has not: {k2:?}"));
                assert_eq!((version.seq(), here), (row.version, row.here), "{ctx}: {k2:?}");
                let (_, end) = b.g.endings(&b.c, k).unwrap();
                assert_eq!((end.end, end.length), (row.end, row.length), "{ctx}: {k2:?}'s end");
                assert_eq!(b.g.ties(&b.c, k).unwrap().1, row.tie, "{ctx}: {k2:?}'s tie");
                seen += 1;
            }
            EndItem::Seq { slot, seq } => {
                assert_eq!(
                    seq,
                    self.m.seq.get(&u16::try_from(slot).unwrap()).copied().unwrap_or(0),
                    "{ctx}: slot {slot}"
                );
            }
            EndItem::Mark { slot, stream, mark } if stream != 0 => {
                assert_eq!(
                    mark,
                    self.m.streams[&(u16::try_from(slot).unwrap(), stream)].mark,
                    "{ctx}: {stream}'s mark"
                );
            }
            EndItem::Kept { slot, stream, number, code, version, current, .. } if stream != 0 => {
                let k = &self.m.streams[&(u16::try_from(slot).unwrap(), stream)].kept[&number];
                assert_eq!(
                    (code, version.map(|v| v.seq()), current.map(|v| v.seq())),
                    (k.0, k.1, k.2),
                    "{ctx}: {stream} {number}"
                );
            }
            _ => {}
        });
        assert_eq!(seen, self.m.rows.len(), "{ctx}: how many rows");
        let mut fences = BTreeMap::new();
        b.g.fences(&mut |s, n, _, e| {
            fences.insert((s, n.to_string()), e.seq());
        });
        assert_eq!(fences, self.m.fences, "{ctx}: the fences");
    }

    /// A seal, its batch given its place, or dropped.
    fn seal(&mut self) {
        self.clock += self.s.below(12);
        let ctx = format!("{}: a seal", self.ctx);
        let b = &mut self.on[self.lead];
        let from = b.count();
        let last = self.time.last().copied().unwrap_or(0);
        let w = self.clock.max(last).max(self.w.unwrap_or(0));
        let time = self.clock.max(last);
        let data = b.at(self.clock).seal();
        self.w = Some(w);
        let mut due: Vec<((String, String), u64)> =
            self.m.rows.iter().filter(|(_, r)| r.end != 0 && r.end < time).map(|(k, r)| (k.clone(), r.end)).collect();
        if !data.is_empty() {
            let batch = wire::batch::read(&data, &mut Keys::new()).expect("a sealed batch reads strictly");
            let count = batch.count();
            let body = &data[wire::batch::HEAD as usize..data.len() - 4];
            let mut last = 0;
            for (k, whole, expiry, _) in read(body, count).into_iter().skip(from as usize) {
                assert!(whole && expiry, "{ctx}");
                let i = due.iter().position(|d| d.0 == k).unwrap_or_else(|| panic!("{ctx}: {k:?} is not due"));
                let end = due.remove(i).1;
                assert!(end >= last, "{ctx}: the earliest end first");
                last = end;
                let at = self.m.next(slot(&k.0));
                self.m.rows.insert(k, Row { version: at, ..Row::default() });
            }
        }
        assert!(due.is_empty(), "{ctx}: {due:?} stay");
        self.check(&ctx);
        if data.is_empty() {
            return;
        }
        if self.s.one_in(6) {
            // Judged behind the batch that waits.
            if self.s.one_in(2) {
                self.ask();
            }
            let b = &mut self.on[self.lead];
            b.drop_batch(None);
            self.m = self.at.last().unwrap().clone();
            self.keep_due();
            self.check(&format!("{}: a drop", self.ctx));
            return;
        }
        let sealed = self.m.clone();
        if self.s.one_in(3) {
            self.ask();
        }
        let b = &mut self.on[self.lead];
        b.place();
        let e = b.log.last().unwrap().clone();
        self.on[1 - self.lead].log.push(e);
        self.at.push(sealed);
        self.time.push(time);
        let ctx = format!("{}: a place", self.ctx);
        self.check(&ctx);
    }

    /// After a drop or a loss: only the answers still waiting are due.
    fn keep_due(&mut self) {
        let left: Vec<(u32, u64)> = self.on[self.lead].waiting().iter().map(|s| (s.link, s.ask)).collect();
        self.due.retain(|k, _| left.contains(k));
    }

    fn commit(&mut self) {
        let last = self.at.len() as u64 - 1;
        if self.committed == last {
            return;
        }
        self.committed += 1 + self.s.below(last - self.committed);
        let got = self.on[self.lead].commit(self.committed);
        for g in got {
            let want = self.due.remove(&(g.link, g.ask)).unwrap_or_else(|| panic!("{}: {g:?} was not due", self.ctx));
            assert_eq!(g, want, "{}: at the commit", self.ctx);
        }
        let f = 1 - self.lead;
        self.on[f].commit(self.committed);
    }

    fn apply(&mut self, i: usize) {
        let at = self.on[i].g.applied();
        if at >= self.committed {
            return;
        }
        self.on[i].apply(at + 1);
        if self.s.one_in(3) {
            self.on[i].take();
        }
        applied(
            &self.on[i],
            &self.at[usize::try_from(at).unwrap() + 1],
            &format!("{}: copy {i}, entry {}", self.ctx, at + 1),
        );
        if i == self.lead {
            self.check(&format!("{}: an apply", self.ctx));
        }
    }

    /// The other copy leads, with every entry of the log.
    fn switch(&mut self) {
        self.on[self.lead].lose();
        self.lead = 1 - self.lead;
        self.term += 1;
        self.on[self.lead].gain(self.term);
        self.m = self.at.last().unwrap().clone();
        self.due.clear();
        self.w = None;
        self.check(&format!("{}: a gain", self.ctx));
    }

    fn end(&mut self) {
        while self.on[self.lead].count() > 0 {
            self.seal();
        }
        while self.committed < self.at.len() as u64 - 1 {
            self.commit();
        }
        assert!(self.due.is_empty(), "{}: {:?} never went", self.ctx, self.due);
        for i in 0..2 {
            while self.on[i].g.applied() < self.committed {
                self.apply(i);
            }
        }
        // A copy that restarts and replays the log.
        let mut f = Bench::follower();
        f.log.clone_from(&self.on[0].log);
        for e in 1..=self.committed {
            f.apply(e);
        }
        let same = |b: &Bench| (b.rows(), b.table(), b.g.tied()[0], b.g.moved());
        for i in 0..2 {
            assert_eq!(same(&self.on[i]), same(&f), "{}: copy {i} and a replay", self.ctx);
        }
    }
}

/// What a copy applied is the model after that entry.
fn applied(b: &Bench, m: &Model, ctx: &str) {
    let want: BTreeMap<Vec<u8>, (u64, Vec<u8>)> = m
        .rows
        .iter()
        .filter(|(_, r)| r.here)
        .map(|((p, r), row)| (key(p, r), (row.version, row.value.clone())))
        .collect();
    let got: BTreeMap<_, _> = b.rows().into_iter().map(|(k, v, x)| (k, (v, x))).collect();
    assert_eq!(got, want, "{ctx}: the rows");
    for ((p, r), row) in &m.rows {
        let k = key(p, r);
        let (a, _) = b.g.endings(&b.c, &k).unwrap();
        assert_eq!((a.end, a.length), (row.end, row.length), "{ctx}: {p} {r}'s end");
        assert_eq!(b.g.ties(&b.c, &k).unwrap().0, row.tie, "{ctx}: {p} {r}'s tie");
    }
    let mut fences = BTreeMap::new();
    b.g.fences(&mut |s, n, a, _| {
        if a.seq() != 0 {
            fences.insert((s, n.to_string()), a.seq());
        }
    });
    let want: BTreeMap<_, _> = m.fences.iter().filter(|f| *f.1 != 0).map(|(k, f)| (k.clone(), *f)).collect();
    assert_eq!(fences, want, "{ctx}: the fences");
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

fn run(seed: u64, steps: u32) -> BTreeMap<u8, u32> {
    let mut r = Run {
        s: Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
        on: [Bench::lead(1), Bench::follower()],
        lead: 0,
        term: 1,
        clock: 100,
        w: None,
        m: Model::default(),
        at: vec![Model::default()],
        time: Vec::new(),
        committed: 0,
        sent: Vec::new(),
        numbers: [0; 2],
        due: BTreeMap::new(),
        ctx: String::new(),
        seen: BTreeMap::new(),
    };
    for step in 0..steps {
        r.ctx = format!("seed {seed}, step {step}");
        match r.s.below(20) {
            0..=9 => r.ask(),
            10..=12 => r.seal(),
            13 | 14 => r.commit(),
            15..=17 => r.apply(r.lead),
            18 => r.apply(1 - r.lead),
            _ => {
                if r.s.one_in(3) {
                    r.switch()
                }
            }
        }
    }
    r.ctx = format!("seed {seed}, end");
    r.end();
    r.seen
}

/// Every answer, row, end, tie, fence, sequence and kept answer is the plain
/// model's, over seeds that meet each code the judge gives here.
#[test]
fn every_kind_of_write_together_reads_as_a_plain_model() {
    let read = |name| std::env::var(name).ok().map(|s| s.parse::<u64>().unwrap());
    let (seeds, from) = (read("MIX_SEEDS").unwrap_or(60), read("MIX_FROM").unwrap_or(1));
    let mut seen: BTreeMap<u8, u32> = BTreeMap::new();
    for seed in from..from + seeds {
        for (k, n) in run(seed, 200) {
            *seen.entry(k).or_default() += n;
        }
    }
    let codes = [
        ABSENT_ROW,
        BAD_ARG,
        BAD_KEY,
        BAD_SHAPE,
        CONFLICT,
        CROSS_PARTITION,
        FENCED,
        FIELD_TTL,
        LEFT_OUT,
        SPARSE_HOLE,
        UNENCODABLE,
        RETRY,
    ];
    for code in codes {
        assert!(seeds < 60 || seen.contains_key(&code), "no seed met code {code}: {seen:?}");
    }
}
