//! Every kind of write on a few rows, drawn together: plain writes, ops,
//! merges, removes, batches and room writes, with guards, ttls, ties and
//! locks, sent again at times, while batches are sealed, dropped, placed,
//! committed and applied and the lead goes to and fro between two copies.
//! A plain model of the log end, written apart from the judge, says each
//! answer, each row and each table at every step; a copy that replays the
//! log ends the same.
//!
//! Before many a step its writes are tried, as the check of the app's own
//! has them tried (spec/RULES.md 3): what is tried leaves no trace, says the
//! model's rows before and after each, and stops at the first that changes
//! none. Now and then the one tried is refused by that check.
//!
//! `MIX_SEEDS=5000 MIX_FROM=61` runs those seeds.

// The model's ops add as JavaScript does.
#![allow(clippy::float_arithmetic)]

extern crate alloc;

mod common;
mod mixes;

use alloc::collections::BTreeMap;

use common::ask::{add, batch, obj, op, other_part, remove, room, set, text, touch, v, Ask, What, G, O, P};
use common::bench::{Bench, Pair, Said};
use common::draw::Seeded;
use kernel::judge::{
    ABSENT_ROW, BAD_ARG, BAD_KEY, BAD_SHAPE, CONFLICT, CROSS_PARTITION, FENCED, FIELD_TTL, LEFT_OUT, SPARSE_HOLE,
    UNENCODABLE,
};
use kernel::EndItem;
use mixes::{applied, name, read, removes, rows, slot, Model, Row};
use wire::code::{RETRY, RULE};
use wire::edit::{leaf_at, Leaf, Step};
use wire::value::Value;
use wire::{Keys, Reader};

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
        let mut a = match self.s.below(14) {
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
            10 => {
                let n = Value::Int(i32::try_from(self.s.below(50)).unwrap());
                op(row, &path, O::Now, if self.s.one_in(9) { self.s.pick(&mixes::ODD).clone() } else { n })
            }
            11 | 12 => {
                let n = self.s.below(4);
                let items = Value::Array((0..n).map(|_| self.small()).collect());
                op(row, &path, O::Push, if self.s.one_in(20) { self.small() } else { items })
            }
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
                    if matches!(w.what, What::Op(O::Touch, _)) {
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
        let tried = if self.s.one_in(2) { self.tried(&asks) } else { Vec::new() };
        if tried.first().is_some_and(|t| !t.is_empty()) && self.s.one_in(4) {
            return self.refuse(&asks, &tried[0]);
        }
        let b = &mut self.on[self.lead];
        b.asks(&asks);
        assert_eq!(b.fx.full, None);
        let (now, waiting) = (b.now(), b.waiting());
        let mut now = now.into_iter();
        for (i, a) in asks.iter().enumerate() {
            let ctx = format!("{}: {a:?} of {asks:?}", self.ctx);
            let gone = if matches!(a.what, What::Room(_)) { removes(&self.on[self.lead], a) } else { Vec::new() };
            let was = tried.get(i).map(|_| self.m.clone());
            let ((code, version, current, value), skipped) = self.m.judge(a, self.w, &gone);
            if let (Some(was), Some(t)) = (was, tried.get(i)) {
                let new =
                    code == 0 && was.streams.get(&(slot_of(a), a.stream)).is_none_or(|s| s.mark < a.number.unwrap());
                assert_eq!(*t, if new { pairs(&was, a, self.w, &gone) } else { Vec::new() }, "{ctx}: what was tried");
            }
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

    /// A look at the first of `asks`, those of one slot: the pairs of each,
    /// and none for the one it stopped at.
    fn tried(&mut self, asks: &[Ask]) -> Vec<Vec<Pair>> {
        let of = slot_of(&asks[0]);
        let near = asks.iter().take_while(|a| slot_of(a) == of).count();
        let b = &mut self.on[self.lead];
        let is = |b: &Bench| (b.g.stamp(of), b.open(), b.end(), b.waiting());
        let was = is(b);
        let mut tried = b.tried(&asks[..near]).expect("there is room");
        assert_eq!(is(b), was, "{}: a look at {asks:?} left a trace", self.ctx);
        self.check(&format!("{}: a look at {asks:?}", self.ctx));
        assert!(tried.iter().all(|t| !t.is_empty()), "{}: looked at one that changes no row", self.ctx);
        if tried.len() < near {
            tried.push(Vec::new());
        }
        *self.seen.entry(253).or_default() += u32::try_from(tried.iter().filter(|t| !t.is_empty()).count()).unwrap();
        tried
    }

    /// The first of `asks`, new and tried, refused by the app's check on a
    /// row of its pairs; the rest are never sent.
    fn refuse(&mut self, asks: &[Ask], pairs: &[Pair]) {
        let (a, ctx) = (&asks[0], format!("{}: {:?} refused", self.ctx, asks[0]));
        let row = &pairs[usize::try_from(self.s.below(pairs.len() as u64)).unwrap()].key;
        // A batch names its first item on that row.
        let is = |m: &Ask| m.rows() == *row;
        let item =
            (0u8..).zip(core::iter::once(a).chain(&a.more)).find(|(_, m)| a.count > 1 && is(m)).map(|(n, _)| vec![n]);
        let b = &mut self.on[self.lead];
        b.refuse(a, RULE, row);
        let (now, waiting) = (b.now(), b.waiting());
        let (link, ask) = a.token.unwrap();
        let want = Said {
            link,
            ask,
            copy: a.copy,
            code: RULE,
            version: None,
            current: None,
            skipped: false,
            server: None,
            value: item,
        };
        if a.copy != 0 {
            let slot = slot_of(a);
            self.m.next(slot);
            let s = self.m.streams.entry((slot, a.stream)).or_default();
            s.mark = a.number.unwrap();
            s.kept.retain(|&m, _| m >= a.floor);
            s.kept.insert(s.mark, (RULE, None, None, None));
        }
        // It waits for what it was judged on, as any refusal does.
        if waiting.iter().rfind(|s| (s.link, s.ask) == (link, ask)) == Some(&Said { value: None, ..want.clone() }) {
            self.due.insert((link, ask), want);
        } else {
            assert_eq!((now, a.copy), (vec![want], 0), "{ctx}");
        }
        *self.seen.entry(RULE).or_default() += 1;
        self.check(&ctx);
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

/// The slot of `a`'s row.
fn slot_of(a: &Ask) -> u16 {
    slot(&name(&a.key[0]))
}

/// The rows `a` changes, taken on `m`, by the plain model, a batch's or a
/// room's in the order of their keys.
fn pairs(m: &Model, a: &Ask, w: Option<u64>, gone: &[String]) -> Vec<Pair> {
    let mut m = m.clone();
    let value = |m: &Model, k: &(String, String)| m.rows.get(k).filter(|r| r.here).map(|r| r.value.clone());
    if let What::Room(_) = a.what {
        let was = m.clone();
        m.room(a, gone).unwrap();
        let p = name(&a.key[0]);
        let mut keys: Vec<_> = m.rows.keys().filter(|k| k.0 == p).cloned().collect();
        keys.sort_by_key(|k| rows(&k.0, &k.1));
        let pair = |k: &(String, String)| Pair { key: rows(&k.0, &k.1), before: value(&was, k), after: value(&m, k) };
        return keys.iter().map(pair).filter(|p| p.before.is_some() || p.after.is_some()).collect();
    }
    let was = m.clone();
    let mut keys = BTreeMap::new();
    for i in core::iter::once(a).chain(&a.more) {
        let i = Ask { stream: a.stream, ..i.clone() };
        let k = (name(&i.key[0]), name(&i.key[1]));
        let before = value(&m, &k);
        m.one(&i, w, gone).unwrap();
        let same = matches!((&i.what, &before), (What::Op(O::Touch, _), _) | (What::Remove, None));
        if !same {
            keys.insert(rows(&k.0, &k.1), k);
        }
    }
    let pair = |(key, k)| Pair { key, before: value(&was, &k), after: value(&m, &k) };
    keys.into_iter().map(pair).filter(|p| p.before.is_some() || p.after.is_some()).collect()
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
        RULE,
    ];
    assert!(seeds < 60 || seen[&253] > 500, "few writes were tried: {seen:?}");
    for code in codes {
        assert!(seeds < 60 || seen.contains_key(&code), "no seed met code {code}: {seen:?}");
    }
}
