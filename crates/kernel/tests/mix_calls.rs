//! The kinds of write of `tests/mix.rs`, with what that test leaves out: calls
//! and what their handlers hand in, whole and in pieces, refused, late and
//! ended twice; sessions that lapse, with their rows; a deriver's marked
//! writes; numbers as key steps; a lead that moves to a copy whose log is
//! shorter, so entries are cut and written again; values large enough to
//! fill a batch; and snapshots, cut while entries apply, whose loaded copy
//! takes the place of the copy that follows. The plain model of
//! `tests/mixes/` says each answer, when it goes and in which order, and each
//! row and table at every step.
//!
//! `MIX_SEEDS=5000 MIX_FROM=61` runs those seeds.

// The model's ops add as JavaScript does.
#![allow(clippy::float_arithmetic)]

extern crate alloc;

mod common;
mod mixes;

use alloc::collections::{BTreeMap, BTreeSet};

use common::ask::{
    add, ask, batch, obj, op, other_part, remove, room, set, text, touch, v, Ask, What, DERIVER, G, O, P, S,
};
use common::bench::{hand_in, head, Bench, Said, OPTS};
use common::draw::Seeded;
use kernel::judge::{CONFLICT, CROSS_PARTITION, FENCED, GAP, LEFT_OUT, ROOM_TOO_LARGE, TOO_LARGE};
use kernel::snap::{Cut, Load, Piece, Size};
use kernel::{EndItem, Entry, Input, TableItem};
use mixes::{applied, read, removes, rows, slot, Kept, Model, Row};
use wire::answer::LAPSED;
use wire::code::{MOVED, NO_LEADER, RETRY, UNKNOWN};
use wire::edit::{leaf_at, Leaf, Step};
use wire::file::Header;
use wire::hand::Outcome;
use wire::snapshot::{put_snapshot, Row as Cutted, Snapshot};
use wire::value::Value;
use wire::{Keys, Reader};

/// The most bytes of a sealed batch.
const CAP: usize = 1 << 20;

/// An answer that waits: the entry it rests on, what it says, its number
/// in the run of a handed-in write or 0, and whether a drop tells it
/// `unknown`: a handed-in write's, or one to a copy of a call.
#[derive(Clone, Debug)]
struct Due {
    on: u64,
    said: Said,
    hand: u64,
    call: bool,
}

/// A call that runs.
#[derive(Clone, Debug)]
struct Call {
    token: (u32, u64),
    copy: u64,
    stream: u64,
    part: String,
    /// The entry that holds the newest record of its run.
    on: u64,
    last: u64,
    up: bool,
    end: Option<(u8, Vec<u8>)>,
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
    /// The model as the batch that waits for its place left it.
    sealed: Option<Model>,
    committed: u64,
    sent: Vec<Ask>,
    /// The streams drawn from, each with its last number, the last one a
    /// deriver's.
    writers: Vec<(u64, u64)>,
    fed: BTreeSet<u64>,
    due: Vec<Due>,
    calls: Vec<Call>,
    /// Tokens of calls that ran once.
    late: Vec<(u32, u64)>,
    asks: u64,
    /// The entry each copy last took at.
    taken: [u64; 2],
    /// A cut open on a copy: the copy, the cut, its rows, and the file of a
    /// cut made whole at its open.
    cut: Option<(usize, Cut, Vec<Owned>, Vec<u8>)>,
    /// No ends, ties or locks: a snapshot does not carry them yet
    /// (spec/SURFACE.md 7.2 item 37).
    bare: bool,
    big: bool,
    /// The names of the rows drawn, the last one long.
    names: Vec<String>,
    ctx: String,
    seen: BTreeMap<String, u32>,
}

type Owned = (Vec<u8>, wire::Version, Vec<u8>);

const ROWS: [&str; 6] =
    ["a", "b", "#5", "5", "#300", "a long name of a row, so that the row and its key never sit in a place's words, x"];

/// A key's step by its name, as the model names it.
fn step(name: &str) -> S {
    name.strip_prefix('#').map_or_else(|| name.into(), |n| n.parse::<u64>().unwrap().into())
}

fn said((link, ask): (u32, u64), copy: u64, code: u8) -> Said {
    Said { link, ask, copy, code, version: None, current: None, skipped: false, server: None, value: None }
}

/// The snapshot file of a cut's rows and tables.
fn file(cut: &Cut, term: u64, rows: &[Owned]) -> Vec<u8> {
    let t = cut.tables();
    let streams = t.streams();
    let s = Snapshot {
        header: Header { epoch: 1, member: [9; 16] },
        group: wire::tape::Group { resource: OPTS.resource, group: OPTS.group },
        index: cut.index(),
        term,
        voters: &[1, 2, 3],
        learners: &[],
        cursor: t.cursor(),
        streams: &streams,
        writer_time: t.writer_time(),
        sessions: t.sessions(),
        lapsed: t.lapsed(),
        leases: t.leases(),
    };
    let mut out = Vec::new();
    put_snapshot(&mut out, &s, rows.iter().map(|(key, version, bytes)| Cutted { key, version: *version, bytes }));
    out
}

/// A piece of `cut`, its rows put after `rows`: whether it was the last.
fn piece(b: &Bench, cut: &mut Cut, size: Size, rows: &mut Vec<Owned>) -> bool {
    let mut p = Piece::new();
    let done = cut.piece(&b.g, &b.c, size, &mut p);
    rows.extend(p.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
    done
}

impl Run {
    fn saw(&mut self, what: &str) {
        *self.seen.entry(what.into()).or_default() += 1;
    }

    fn index(&mut self, n: usize) -> usize {
        usize::try_from(self.s.below(n as u64)).unwrap()
    }

    fn small(&mut self) -> Value {
        if self.big && self.s.one_in(3) {
            let most = if self.s.one_in(5) { 1060 } else { 450 };
            let n = 1000 * self.index(most);
            return if self.s.one_in(2) { text(&"L".repeat(n)) } else { Value::Bytes(vec![7; n]) };
        }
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
        if self.s.one_in(4) {
            return self.small();
        }
        let mut f: Vec<(String, Value)> = Vec::new();
        for n in ["a", "b", "0", "d"] {
            if self.s.one_in(2) {
                f.push((n.into(), self.small()));
            }
        }
        if self.s.one_in(30) {
            for i in 0..200 {
                f.push((format!("many{i}"), Value::Int(i)));
            }
        }
        Value::Object(f)
    }

    /// One write on a row of `part`; with `hand`, one a hand-in may hold.
    fn write(&mut self, part: &str, hand: bool) -> Ask {
        let i = self.index(self.names.len());
        let row = &*self.names[i].clone();
        let mut path: Vec<&str> = Vec::new();
        if self.s.one_in(2) {
            for _ in 0..=self.s.below(2) {
                path.push(self.s.pick(&["a", "b", "0", "2", "#0", "#2", "length", "d", "a", "b"]));
            }
            if self.s.one_in(60) {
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
            9 if !hand && !self.bare => touch(row, if self.s.one_in(2) { 0 } else { 5 + self.s.below(40) }),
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
        a.key[1] = step(row);
        for s in &mut a.path {
            if let S::Text(t) = s {
                *s = step(&t.clone());
            }
        }
        let touches = matches!(a.what, What::Op(O::Touch, _));
        if !self.bare && !touches && !matches!(a.what, What::Remove) {
            if self.s.one_in(5) {
                a = a.ttl(5 + self.s.below(40));
            }
            if !hand && self.s.one_in(4) {
                a = a.tied();
            }
        }
        a.key[0] = step(part);
        let k = (part.to_string(), row.to_string());
        let now = self.m.rows.get(&k).cloned().unwrap_or_default();
        let g = match self.s.below(20) {
            0 | 1 => G::Version(if self.s.one_in(4) { self.s.below(9) } else { now.version }),
            2 => G::Absent,
            3 | 4 => G::Present,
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
            9..=11 if !self.bare => {
                let l = self.s.pick(&["l", "m"]).repeat(if self.big { 150_000 } else { 1 });
                let f = self.m.fences.get(&(slot(part), l.clone())).copied().unwrap_or(0);
                G::Lock(l, v((f + self.s.below(3)).saturating_sub(1)))
            }
            _ => G::None,
        };
        a.guard(g)
    }

    fn part(&mut self) -> &'static str {
        self.s.pick(&[P, P, P, other_part(), "z", "#7"])
    }

    fn fresh(&mut self) -> Ask {
        let part = self.part();
        let i = self.index(self.writers.len());
        let derives = self.writers[i].0 == DERIVER;
        let a = match self.s.below(10) {
            _ if derives => Ask { marked: true, tie: false, ..self.write(part, false) },
            0 => {
                let rows = if self.s.one_in(3) {
                    None
                } else {
                    let mut f: Vec<(String, Value)> = Vec::new();
                    // A room names its rows by texts alone.
                    for n in self.names.clone() {
                        if !n.starts_with('#') && self.s.one_in(2) {
                            f.push((n, self.row_value()));
                        }
                    }
                    Some(Value::Object(f))
                };
                let mut a = room(rows);
                a.key[0] = step(part);
                a
            }
            1 | 2 => {
                let mut a = ask("", &[], What::Call);
                let i = self.index(self.names.len());
                a.key = vec![step(part), step(&self.names[i])];
                a
            }
            3..=5 => {
                let mut all: Vec<Ask> = Vec::new();
                while all.len() < 2 || (all.len() < 7 && !self.s.one_in(3)) {
                    let q = if self.s.one_in(60) { other_part() } else { part };
                    let w = self.write(q, false);
                    if matches!(w.what, What::Op(O::Touch, _))
                        || (matches!(w.what, What::Op(O::Merge, _)) && !self.s.one_in(9))
                    {
                        continue;
                    }
                    let w = if self.s.one_in(2) { w.guard(G::None) } else { w };
                    all.push(w);
                }
                batch(&all)
            }
            _ => self.write(part, false),
        };
        self.writers[i].1 += 1;
        let (stream, mut n) = self.writers[i];
        let mut before = 0;
        if self.s.one_in(12) {
            // A number before this one never came.
            n += 1;
            self.writers[i].1 = n;
            before = n - 1;
        }
        let floor = n.saturating_sub(self.s.below(8));
        let mut a = a.stream(stream).floor(floor).again(n, 0).before(before);
        for m in &mut a.more {
            m.stream = a.stream;
        }
        a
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
        // Each copy comes with an ask number of its own.
        self.asks += 1;
        Ask { token: Some((3, self.asks)), ..a }
    }

    /// The entry the open batch will be, and the entry the log end is.
    fn open(&self) -> u64 {
        self.at.len() as u64 + u64::from(self.sealed.is_some())
    }

    fn rests(&self) -> u64 {
        let below = self.sealed.as_ref().or(self.at.last()).unwrap().made;
        // Raft's own entry holds no batch.
        let last = if self.sealed.is_some() {
            self.open() - 1
        } else {
            self.on[self.lead].log.iter().rfind(|e| !e.2.is_empty()).map_or(0, |e| e.0)
        };
        if self.m.made > below {
            self.open()
        } else if last > self.committed {
            last
        } else {
            0
        }
    }

    /// The code the kernel gave `token` in the last step.
    fn told(&self, token: (u32, u64)) -> Option<u8> {
        let b = &self.on[self.lead];
        b.now().iter().chain(&b.waiting()).rfind(|s| (s.link, s.ask) == token).map(|s| s.code)
    }

    /// Bytes enough that the cap may refuse them.
    fn large(&self, a: &Ask) -> bool {
        let one = |a: &Ask| {
            let k = (mixes::name(&a.key[0]), a.key.get(1).map_or(String::new(), mixes::name));
            let names: usize = self.names.iter().map(|n| n.len() + 200).sum();
            let bytes = if matches!(a.what, What::Call) { a.rows() } else { a.bytes() };
            // A merge is a record a field, each with the key.
            let merge = if matches!(a.what, What::Op(O::Merge, _)) { 4 * a.rows().len() } else { 0 };
            bytes.len() + merge + names + self.m.rows.get(&k).map_or(0, |r| r.value.len())
        };
        let open = self.on[self.lead].g.open().0.len();
        self.big && open + one(a) + a.more.iter().map(one).sum::<usize>() > CAP - 20_000
    }

    /// Whether `part` has a live run of a call of `stream`.
    fn live(&self, stream: u64, part: &str) -> bool {
        self.calls.iter().any(|c| c.stream == stream && c.part == part && c.end.is_none())
    }

    /// The model judges `a`: its answer at once, or put among those due.
    fn model(&mut self, a: &Ask, now: &mut Vec<(Said, u64)>) {
        let token = a.token.unwrap();
        let part = mixes::name(&a.key[0]);
        let (at, n) = (slot(&part), a.number.unwrap());
        let call = matches!(a.what, What::Call);
        let plain = said(token, a.copy, 0);
        // The door reckons room before the judge reads the number (kernel
        // DESIGN 2.4). A touch is reckoned once its row is read (2.5).
        let late = matches!(a.what, What::Op(O::Touch, _));
        if (self.sealed.is_some() || late) && self.told(token) == Some(RETRY) && self.large(a) {
            self.saw("no room");
            return now.push((Said { code: RETRY, ..plain }, 0));
        }
        let s = self.m.streams.entry((at, a.stream)).or_default();
        if n <= s.mark {
            self.saw("repeat");
            let s = &self.m.streams[&(at, a.stream)];
            let (on, said) = match s.kept.get(&n) {
                Some(k) => {
                    (s.at[&n], Said { code: k.0, version: k.1, current: k.2, skipped: s.calls.contains(&n), ..plain })
                }
                None => (self.rests(), Said { skipped: true, ..plain }),
            };
            return self.answer(Due { on, said, hand: 0, call }, now);
        }
        if a.stream != DERIVER && (self.m.ended.contains(&a.stream) || self.fed.contains(&a.stream)) {
            self.saw("lapsed");
            if !self.m.ended.contains(&a.stream) {
                self.m.next(at);
                self.m.ended.insert(a.stream);
            }
            let said = Said { code: LAPSED, ..plain };
            return self.answer(Due { on: self.rests(), said, hand: 0, call }, now);
        }
        if a.before > self.m.streams[&(at, a.stream)].mark {
            self.saw("gap");
            return now.push((Said { code: GAP, ..plain }, 0));
        }
        if self.live(a.stream, &part) {
            self.saw("behind");
            return now.push((Said { code: RETRY, ..plain }, 0));
        }
        let before = self.m.made;
        let got: Kept = if call {
            self.saw("call");
            self.m.next(at);
            let s = self.m.streams.get_mut(&(at, a.stream)).unwrap();
            (s.mark, _) = (n, s.calls.insert(n));
            s.kept.retain(|&m, _| m >= a.floor);
            s.kept.insert(n, (0, None, None, None));
            let on = self.open();
            let up = false;
            self.calls.push(Call { token, copy: a.copy, stream: a.stream, part, on, last: 0, up, end: None });
            (0, None, None, None)
        } else {
            let code = self.told(token).unwrap_or_else(|| panic!("{}: no answer to {a:?}", self.ctx));
            if [TOO_LARGE, ROOM_TOO_LARGE].contains(&code) && self.large(a) {
                self.saw("too large");
                if a.copy != 0 || a.marked {
                    self.m.next(at);
                    let s = self.m.streams.get_mut(&(at, a.stream)).unwrap();
                    s.mark = n;
                    s.kept.retain(|&m, _| m >= a.floor);
                    s.kept.insert(n, (code, None, None, None));
                }
                (code, None, None, None)
            } else {
                let gone = if matches!(a.what, What::Room(_)) { removes(&self.on[self.lead], a) } else { Vec::new() };
                let (got, skipped) = self.m.judge(a, self.w, &gone);
                assert!(!skipped);
                got
            }
        };
        if self.m.made != before {
            let on = self.open();
            let s = self.m.streams.get_mut(&(at, a.stream)).unwrap();
            s.at.insert(n, on);
        }
        if call {
            return;
        }
        *self.seen.entry(format!("code {}", got.0)).or_default() += 1;
        let said = Said { code: got.0, version: got.1, current: got.2, value: got.3, ..plain };
        let on = if [RETRY, LEFT_OUT].contains(&got.0) { 0 } else { self.rests() };
        self.answer(Due { on, said, hand: 0, call }, now);
    }

    /// An answer goes at once, or waits for the entry it rests on.
    fn answer(&mut self, d: Due, now: &mut Vec<(Said, u64)>) {
        if d.on <= self.committed {
            now.push((d.said, d.hand));
        } else {
            self.due.push(d);
        }
    }

    /// The answers of the last step are `now`, and those due wait.
    fn answers(&self, now: Vec<(Said, u64)>, what: &str) {
        assert_eq!(gave(&self.on[self.lead]), now, "{}: {what}: at once", self.ctx);
        self.waits(what);
    }

    /// What waits on the kernel's tail is what is due, in order.
    fn waits(&self, what: &str) {
        let mut waiting = Vec::new();
        self.on[self.lead].g.waiting_hands(&mut |a, hand| waiting.push((Said::read(&a, None), hand)));
        let due: Vec<_> = self.due.iter().map(|d| (Said { value: None, ..d.said.clone() }, d.hand)).collect();
        assert_eq!(waiting, due, "{}: {what}: waiting", self.ctx);
    }

    /// A step of one ask or more, a call alone.
    fn ask(&mut self) {
        let mut asks: Vec<Ask> =
            (0..if self.s.one_in(2) { 1 } else { 1 + self.s.below(5) }).map(|_| self.drawn()).collect();
        if let Some(i) = asks.iter().position(|a| matches!(a.what, What::Call)) {
            asks = vec![asks.swap_remove(i)];
        }
        let b = &mut self.on[self.lead];
        b.asks(&asks);
        let full = b.fx.full;
        if let Some(k) = full {
            self.saw("full");
            assert!(self.sealed.is_none(), "{}", self.ctx);
            asks.truncate(usize::try_from(k + 1).unwrap());
            let last = asks.pop().unwrap();
            assert!(self.large(&last) || self.big && !asks.is_empty(), "{}: {last:?} fits", self.ctx);
        }
        let mut now = Vec::new();
        for a in &asks {
            self.model(a, &mut now);
        }
        let what = if self.big { "asks".into() } else { format!("{asks:?}") };
        self.answers(now, &what);
        self.check(&what);
    }

    /// A turn of a call's handler, or of one that runs no more.
    fn hand(&mut self) {
        if self.big && self.sealed.is_some() {
            return;
        }
        let run = if self.calls.is_empty() || self.s.one_in(8) { None } else { Some(self.index(self.calls.len())) };
        let (token, last, part) = match run {
            Some(i) => (self.calls[i].token, self.calls[i].last, self.calls[i].part.clone()),
            None if self.late.is_empty() => return,
            None => {
                let i = self.index(self.late.len());
                (self.late[i], 0, P.to_string())
            }
        };
        let whole = self.s.one_in(2);
        let mut number = last;
        let mut ws: Vec<Ask> = Vec::new();
        for _ in 0..self.s.below(5) {
            let part = if self.s.one_in(if whole { 20 } else { 4 }) { other_part().into() } else { part.clone() };
            let w = self.write(&part, true);
            let merge = matches!(w.what, What::Op(O::Merge, _));
            if whole && merge && !self.s.one_in(9) {
                continue;
            }
            number += 1 + self.s.below(2);
            ws.push(Ask { number: Some(number), stream: 0, ..w });
        }
        let value = common::ask::enc(&self.small());
        let mut code = 0;
        let ends = self.s.below(5);
        let outcome = match ends {
            0 => Outcome::Ended(&value),
            1 => {
                code = if ws.is_empty() { *self.s.pick(&[CONFLICT, wire::code::THREW]) } else { wire::code::THREW };
                Outcome::Refused { code, reason: &value }
            }
            _ => Outcome::Goes,
        };
        let mut left = &ws[..];
        loop {
            self.on[self.lead].step(Input::HandIn(&hand_in(&head(token), outcome, whole, left)));
            let full = self.on[self.lead].fx.full;
            let k = full.map_or(left.len(), |k| usize::try_from(k).unwrap());
            let ctx = if self.big {
                format!("a hand-in, whole {whole}")
            } else {
                format!("a hand-in of {token:?}, whole {whole}, {left:?}")
            };
            let mut now = Vec::new();
            let Some(i) = run else {
                self.saw("late");
                now.extend(left.iter().map(|w| (said(token, 0, UNKNOWN), w.number.unwrap())));
                self.answers(now, &ctx);
                return;
            };
            self.saw(if whole { "whole" } else { "pieces" });
            let judged = left[..k].to_vec();
            if whole && !judged.is_empty() {
                self.whole(i, token, &judged, &mut now);
            } else {
                for w in &judged {
                    let at = w.number.unwrap();
                    let before = self.m.made;
                    let got = if self.big && self.refused_large(at) {
                        self.saw("too large hand");
                        Err((TOO_LARGE, None))
                    } else {
                        let was = self.m.clone();
                        let got = self.m.one(w, self.w, false, &[]);
                        if got.is_err() {
                            self.m = was;
                        }
                        got
                    };
                    self.hand_answer(token, at, got, &mut now);
                    if self.m.made != before {
                        self.calls[i].on = self.open();
                    }
                }
            }
            if let Some(w) = judged.last() {
                self.calls[i].last = w.number.unwrap();
            }
            if full.is_some() {
                self.saw("full hand");
                assert!(self.big);
                self.answers(now, &ctx);
                left = &left[k..];
                self.seal();
                if self.sealed.is_some() {
                    self.place();
                }
                continue;
            }
            if ends < 2 {
                self.saw("end");
                if self.calls[i].on <= self.committed {
                    let c = self.calls.remove(i);
                    self.late.push(c.token);
                    now.push((Said { value: Some(value), ..said(c.token, c.copy, code) }, 0));
                } else {
                    self.calls[i].end = Some((code, value));
                }
            }
            self.answers(now, &ctx);
            self.check(&ctx);
            return;
        }
    }

    /// Whether the kernel refused change `number` of the last hand-in
    /// `too-large`.
    fn refused_large(&self, number: u64) -> bool {
        let b = &self.on[self.lead];
        let mut all = gave(b);
        b.g.waiting_hands(&mut |a, hand| all.push((Said::read(&a, None), hand)));
        all.iter().rfind(|a| a.1 == number).is_some_and(|a| a.0.code == TOO_LARGE)
    }

    fn hand_answer(
        &mut self,
        token: (u32, u64),
        hand: u64,
        got: Result<Kept, (u8, Option<u64>)>,
        now: &mut Vec<(Said, u64)>,
    ) {
        let (said, at_once) = match got {
            Ok(k) => (Said { version: k.1, value: k.3, ..said(token, 0, 0) }, false),
            Err((code, current)) => (Said { current, ..said(token, 0, code) }, [RETRY, LEFT_OUT].contains(&code)),
        };
        *self.seen.entry(format!("hand {}", said.code)).or_default() += 1;
        let on = if at_once { 0 } else { self.rests() };
        self.answer(Due { on, said, hand, call: true }, now);
    }

    /// A hand-in taken whole: each change is answered, or the refused one.
    fn whole(&mut self, i: usize, token: (u32, u64), ws: &[Ask], now: &mut Vec<(Said, u64)>) {
        let first = ws[0].number.unwrap();
        if ws.iter().any(|w| mixes::name(&w.key[0]) != mixes::name(&ws[0].key[0])) {
            return self.hand_answer(token, first, Err((CROSS_PARTITION, None)), now);
        }
        if self.big && self.refused_large(first) {
            self.saw("too large whole");
            return self.hand_answer(token, first, Err((TOO_LARGE, None)), now);
        }
        let was = self.m.clone();
        let mut got = Vec::new();
        for w in ws {
            match self.m.one(w, self.w, true, &[]) {
                Ok(k) => got.push((w.number.unwrap(), k)),
                Err((code, _)) => {
                    self.m = was;
                    let part = mixes::name(&w.key[0]);
                    let current = match (code, &w.guard) {
                        (CONFLICT, _) => {
                            Some(self.m.rows.get(&(part, mixes::name(&w.key[1]))).map_or(0, |r| r.version))
                        }
                        (FENCED, G::Lock(l, _)) => {
                            Some(self.m.fences.get(&(slot(&part), l.clone())).copied().unwrap_or(0))
                        }
                        _ => None,
                    };
                    return self.hand_answer(token, w.number.unwrap(), Err((code, current)), now);
                }
            }
        }
        for (n, k) in got {
            self.hand_answer(token, n, Ok(k), now);
        }
        self.calls[i].on = self.open();
    }

    /// The leader's log end is the model's.
    fn check(&self, ctx: &str) {
        let b = &self.on[self.lead];
        let ctx = &format!("{}: {ctx}", self.ctx);
        let below = self.sealed.as_ref().or(self.at.last()).unwrap().made;
        assert_eq!(u64::from(b.count()), self.m.made - below, "{ctx}: the open batch");
        let mut seen = 0;
        b.g.log_end(&b.c, &mut |e| match e {
            EndItem::Row { key: k, version, here, .. } => {
                let mut r = Reader::new(k).steps().unwrap();
                let mut t = || match r.next().unwrap() {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => format!("#{n}"),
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
                let want = self.m.seq.get(&u16::try_from(slot).unwrap()).copied().unwrap_or(0);
                assert_eq!(seq, want, "{ctx}: slot {slot}");
            }
            EndItem::Mark { slot, stream, mark } if stream != 0 => {
                let s = &self.m.streams.get(&(u16::try_from(slot).unwrap(), stream));
                assert_eq!(mark, s.map_or(0, |s| s.mark), "{ctx}: {stream}'s mark");
            }
            EndItem::Kept { slot, stream, number, code, version, current, index } if stream != 0 => {
                let s = &self.m.streams[&(u16::try_from(slot).unwrap(), stream)];
                let k = &s.kept[&number];
                let at = s.at[&number];
                let at = if at < self.at.len() as u64 { at } else { 0 };
                assert_eq!(
                    (code, version.map(|v| v.seq()), current.map(|v| v.seq()), index),
                    (k.0, k.1, k.2, at),
                    "{ctx}: {stream} {number}"
                );
            }
            EndItem::Time(t) => assert_eq!(t, self.sealed.as_ref().or(self.at.last()).unwrap().time, "{ctx}: the time"),
            _ => {}
        });
        assert_eq!(seen, self.m.rows.len(), "{ctx}: how many rows");
        let mut fences = BTreeMap::new();
        b.g.fences(&mut |s, n, _, e| {
            fences.insert((s, n.to_string()), e.seq());
        });
        assert_eq!(fences, self.m.fences, "{ctx}: the fences");
    }

    /// A seal, its batch left to wait for its place.
    fn seal(&mut self) {
        if self.sealed.is_some() {
            return;
        }
        self.clock = (self.clock + self.s.below(12)).saturating_sub(self.s.below(3));
        let last = self.at.last().unwrap().time;
        let time = self.clock.max(last);
        let b = &mut self.on[self.lead];
        let from = b.count();
        let data = b.at(self.clock).seal();
        self.w = Some(time.max(self.w.unwrap_or(0)));
        let due = |m: &Model, k: &(String, String)| m.rows.get(k).map_or(0, |r| r.end);
        let mut last = 0;
        if !data.is_empty() {
            assert!(data.len() <= CAP, "{}: a batch of {} bytes", self.ctx, data.len());
            let batch = wire::batch::read(&data, &mut Keys::new()).expect("a sealed batch reads strictly");
            let body = &data[wire::batch::HEAD as usize..data.len() - 4];
            let mut session = false;
            for (rec, (k, whole, expiry, _)) in batch.records().zip(read(body, batch.count())).skip(from as usize) {
                assert!(whole && expiry, "{}", self.ctx);
                if rec.reason() == Some(wire::record::Reason::Session) {
                    session = true;
                    let tie = self.m.rows[&k].tie;
                    assert!(self.fed.contains(&tie), "{}: {k:?} is tied to {tie}", self.ctx);
                    self.saw("untied");
                } else {
                    assert!(!session, "{}: the ends first", self.ctx);
                    let end = due(&self.m, &k);
                    assert!(end != 0 && end < time && end >= last, "{}: {k:?} is not due", self.ctx);
                    last = end;
                    self.saw("expired");
                }
                let at = self.m.next(slot(&k.0));
                self.m.rows.insert(k, Row { version: at, ..Row::default() });
            }
        }
        if data.len() < CAP - 1000 - self.names[5].len() {
            for (k, r) in &self.m.rows {
                assert!(r.end == 0 || r.end >= time, "{}: {k:?} stays", self.ctx);
                assert!(!self.fed.contains(&r.tie), "{}: {k:?} stays, tied to {}", self.ctx, r.tie);
            }
        }
        if data.is_empty() {
            return self.check("a seal of nothing");
        }
        self.m.time = time;
        self.sealed = Some(self.m.clone());
        self.check("a seal");
        self.waits("a seal");
    }

    fn place(&mut self) {
        self.on[self.lead].place();
        let e = self.on[self.lead].log.last().unwrap().clone();
        self.on[1 - self.lead].log.push(e);
        self.at.push(self.sealed.take().unwrap());
        self.check("a place");
    }

    /// Raft drops the batch that waits.
    fn drop(&mut self) {
        self.saw("drop");
        let target = self.s.one_in(2).then_some(2);
        self.on[self.lead].drop_batch(target);
        let from = self.at.len() as u64;
        self.m = self.at.last().unwrap().clone();
        self.sealed = None;
        let code = if target.is_some() { MOVED } else { NO_LEADER };
        let (gone, stay): (Vec<Due>, Vec<Due>) = core::mem::take(&mut self.due).into_iter().partition(|d| d.on >= from);
        self.due = stay;
        let mut now: Vec<(Said, u64)> = gone
            .into_iter()
            .map(|d| {
                let t = (d.said.link, d.said.ask);
                let (code, server) = if d.call { (UNKNOWN, None) } else { (code, target) };
                (Said { server, ..said(t, d.said.copy, code) }, d.hand)
            })
            .collect();
        let (gone, stay): (Vec<Call>, Vec<Call>) =
            core::mem::take(&mut self.calls).into_iter().partition(|c| c.on >= from);
        self.calls = stay;
        for c in gone {
            now.push((said(c.token, c.copy, UNKNOWN), 0));
            self.late.push(c.token);
        }
        self.answers(now, "a drop");
        self.check("a drop");
    }

    fn commit(&mut self) {
        let last = self.at.len() as u64 - 1;
        if self.committed == last {
            return;
        }
        self.committed += 1 + self.s.below(last - self.committed);
        let c = self.committed;
        self.on[self.lead].commit(c);
        let (gone, stay): (Vec<Due>, Vec<Due>) = core::mem::take(&mut self.due).into_iter().partition(|d| d.on <= c);
        self.due = stay;
        let mut now: Vec<(Said, u64)> = gone.into_iter().map(|d| (d.said, d.hand)).collect();
        let (gone, stay): (Vec<Call>, Vec<Call>) =
            core::mem::take(&mut self.calls).into_iter().partition(|r| r.on <= c && r.end.is_some());
        self.calls = stay;
        for r in gone {
            let (code, value) = r.end.unwrap();
            now.push((Said { value: Some(value), ..said(r.token, r.copy, code) }, 0));
            self.late.push(r.token);
        }
        self.answers(now, "a commit");
        let f = 1 - self.lead;
        self.on[f].commit(c);
        self.check("a commit");
    }

    fn take(&mut self, i: usize) {
        let up = self.on[i].take();
        self.taken[i] = self.on[i].g.applied();
        if i == self.lead {
            let want: Vec<(u32, u64)> = self.calls.iter().filter(|c| !c.up).map(|c| c.token).collect();
            assert_eq!(up, want, "{}: the calls a take hands up", self.ctx);
            self.calls.iter_mut().for_each(|c| c.up = true);
        } else {
            assert!(up.is_empty());
        }
        self.reads(i);
    }

    /// The reads of copy `i` show the rows as its last take left them.
    fn reads(&self, i: usize) {
        let (b, m) = (&self.on[i], &self.at[usize::try_from(self.taken[i]).unwrap()]);
        let mut out = Vec::new();
        for k in self.m.rows.keys() {
            let want = m.rows.get(k).filter(|r| r.here).map(|r| (r.version, r.value.clone()));
            let got = b.g.read(&b.c, &rows(&k.0, &k.1), &mut out).map(|(v, x)| (v.seq(), x.to_vec()));
            assert!(got == want, "{}: copy {i} reads {k:?} as of entry {}", self.ctx, self.taken[i]);
        }
        assert_eq!(b.g.count(), m.rows.values().filter(|r| r.here).count() as u64, "{}: the count", self.ctx);
    }

    fn apply(&mut self, i: usize) {
        let at = self.on[i].g.applied();
        if at >= self.committed {
            return;
        }
        let b = &mut self.on[i];
        if let Some((_, cut, ..)) = self.cut.as_mut().filter(|c| c.0 == i) {
            let (index, term, data) = b.log.iter().find(|e| e.0 == at + 1).unwrap().clone();
            cut.keep(&b.g, &b.c, Entry { index, term, data: &data }, None, &mut Keys::new());
        }
        b.apply(at + 1);
        self.applied(i);
        self.reads(i);
        if self.s.one_in(3) {
            self.take(i);
        }
        if i == self.lead {
            self.check("an apply");
            self.waits("an apply");
        }
    }

    fn applied(&self, i: usize) {
        let (b, at) = (&self.on[i], self.on[i].g.applied());
        let m = &self.at[usize::try_from(at).unwrap()];
        let ctx = format!("{}: copy {i}, entry {at}", self.ctx);
        applied(b, m, &ctx);
        b.g.table(&mut |t| match t {
            TableItem::Kept { slot, stream, number, index, .. } if stream != 0 => {
                let s = &m.streams[&(u16::try_from(slot).unwrap(), stream)];
                assert_eq!(index, s.at[&number], "{ctx}: {stream} {number}'s entry");
            }
            TableItem::Seq { slot, seq } => {
                assert_eq!(seq, m.seq.get(&u16::try_from(slot).unwrap()).copied().unwrap_or(0), "{ctx}");
            }
            TableItem::Time(t) => assert_eq!(t, m.time, "{ctx}: the time"),
            _ => {}
        });
        assert_eq!(b.g.records(), m.made, "{ctx}: the records");
    }

    /// The lead is lost, and gained by either copy, whose log may lack the
    /// last entries not committed: they go from the other's too.
    fn switch(&mut self) {
        self.saw("switch");
        self.on[self.lead].lose();
        let mut now: Vec<(Said, u64)> = core::mem::take(&mut self.due)
            .iter()
            .map(|d| (said((d.said.link, d.said.ask), d.said.copy, UNKNOWN), d.hand))
            .collect();
        for c in core::mem::take(&mut self.calls) {
            now.push((said(c.token, c.copy, UNKNOWN), 0));
            self.late.push(c.token);
        }
        self.sealed = None;
        self.answers(now, "a loss");
        if self.s.one_in(2) {
            let last = self.at.len() as u64 - 1;
            let keep = last - self.s.below(last - self.committed + 1);
            self.at.truncate(usize::try_from(keep).unwrap() + 1);
            for b in &mut self.on {
                b.log.retain(|e| e.0 <= keep);
                b.step(Input::Cut { from: keep + 1 });
            }
        }
        if self.s.one_in(2) {
            self.lead = 1 - self.lead;
        }
        self.term += 1 + self.s.below(2);
        if self.s.one_in(2) {
            // Raft's own entry of the new term.
            let index = self.at.len() as u64;
            for b in &mut self.on {
                b.log.push((index, self.term, Vec::new()));
            }
            self.at.push(self.at.last().unwrap().clone());
        }
        self.on[self.lead].gain(self.term);
        self.m = self.at.last().unwrap().clone();
        self.w = None;
        self.check("a gain");
    }

    /// A session's lapse, fed to both copies; a new one takes its place.
    fn lapse(&mut self) {
        let i = self.index(self.writers.len() - 1);
        let session = self.writers[i].0;
        self.fed.insert(session);
        for b in &mut self.on {
            b.step(Input::Lapsed { session });
        }
        // Some asks still come from it.
        if self.s.one_in(2) {
            let new = 10 + self.fed.len() as u64 * 10 + i as u64;
            self.writers[i] = (new, 0);
        }
    }

    /// A piece of a snapshot's cut, on either copy; once whole, its file is
    /// that of a cut made whole at its open, and a copy loaded from it takes
    /// the place of the one that follows.
    fn snapshot(&mut self) {
        let Some((i, cut, rows, whole)) = &mut self.cut else {
            let i = self.index(2);
            let b = &self.on[i];
            let (mut cut, mut rows) = (Cut::open(&b.g), Vec::new());
            while !piece(b, &mut cut, Size { rows: 100, bytes: 1 << 20, places: 100, keys: 1 << 20 }, &mut rows) {}
            let whole = file(&cut, 1, &rows);
            self.cut = Some((i, Cut::open(&b.g), Vec::new(), whole));
            return;
        };
        let size = Size {
            rows: 1 + u32::try_from(self.s.below(4)).unwrap(),
            bytes: 1 << self.s.below(12),
            places: 1 + u32::try_from(self.s.below(4)).unwrap(),
            keys: 1 << self.s.below(9),
        };
        if !cut.done() && !piece(&self.on[*i], cut, size, rows) {
            return;
        }
        let bytes = file(cut, 1, rows);
        assert!(bytes == *whole, "{}: the cut of entry {} saw a later edit", self.ctx, cut.index());
        self.cut = None;
        self.saw("snapshot");
        let s = wire::snapshot::read(&bytes).expect("a snapshot reads");
        let mut b = Bench::follower();
        let mut load = Load::begin(&mut b.g, &s);
        let mut rows = s.rows();
        while !load.piece(&mut b.g, &mut b.c, &mut rows, size) {}
        let f = 1 - self.lead;
        b.log.clone_from(&self.on[f].log);
        for &session in &self.fed {
            b.step(Input::Lapsed { session });
        }
        b.commit(self.committed);
        self.on[f] = b;
        self.applied(f);
        self.take(f);
    }

    fn step(&mut self) {
        match self.s.below(40) {
            0..=13 => self.ask(),
            14..=18 => self.hand(),
            19..=21 => self.seal(),
            22..=24 => {
                if self.sealed.is_some() {
                    if self.s.one_in(5) {
                        self.drop();
                    } else {
                        self.place();
                    }
                } else {
                    self.seal();
                }
            }
            25..=27 => self.commit(),
            28..=31 => self.apply(self.lead),
            32 | 33 => self.apply(1 - self.lead),
            34 => {
                let i = self.index(2);
                self.take(i);
            }
            35 if self.s.one_in(9) => self.lapse(),
            36..=38 if self.bare => self.snapshot(),
            39 if self.s.one_in(2) => self.switch(),
            _ => {}
        }
    }

    fn end(&mut self) {
        self.cut = None;
        while self.sealed.is_some() || self.on[self.lead].count() > 0 {
            if self.sealed.is_some() {
                self.place();
            }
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
        let same = |b: &Bench| {
            let mut rows = b.rows();
            rows.sort();
            (rows, b.table(), b.g.tied()[0], b.g.moved())
        };
        for i in 0..2 {
            assert!(same(&self.on[i]) == same(&f), "{}: copy {i} and a replay", self.ctx);
        }
    }
}

/// The answers of the last step of `b`, each with its number in the run of a
/// handed-in write, or 0.
fn gave(b: &Bench) -> Vec<(Said, u64)> {
    let hand = |i: u32| b.fx.hands.iter().find(|h| h.answer == i).map_or(0, |h| h.number);
    (0..).zip(b.now()).map(|(i, s)| (s, hand(i))).collect()
}

fn run(seed: u64) -> BTreeMap<String, u32> {
    let mut s = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let (bare, big) = (s.one_in(3), seed.is_multiple_of(12));
    let mut r = Run {
        s,
        on: [Bench::lead(1), Bench::follower()],
        lead: 0,
        term: 1,
        clock: 100,
        w: None,
        m: Model::default(),
        at: vec![Model::default()],
        sealed: None,
        committed: 0,
        sent: Vec::new(),
        writers: vec![(10, 0), (11, 0), (12, 0), (DERIVER, 0)],
        fed: BTreeSet::new(),
        due: Vec::new(),
        calls: Vec::new(),
        late: Vec::new(),
        asks: 0,
        taken: [0; 2],
        cut: None,
        bare,
        big,
        names: ROWS.iter().map(|&n| if big { n.replace('x', &"x".repeat(80_000)) } else { n.into() }).collect(),
        ctx: String::new(),
        seen: BTreeMap::new(),
    };
    // The large ones take long.
    for step in 0..if big { 130 } else { 250 } {
        r.ctx = format!("seed {seed}, step {step}");
        r.step();
    }
    r.ctx = format!("seed {seed}, end");
    r.end();
    r.seen
}

#[test]
fn calls_and_lapses_and_snapshots_among_every_write_read_as_a_plain_model() {
    let read = |name| std::env::var(name).ok().map(|s| s.parse::<u64>().unwrap());
    let (seeds, from) = (read("MIX_SEEDS").unwrap_or(24), read("MIX_FROM").unwrap_or(1));
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    for seed in from..from + seeds {
        for (k, n) in run(seed) {
            *seen.entry(k).or_default() += n;
        }
    }
    // Other seeds are free to miss a case.
    if read("MIX_SEEDS").or(read("MIX_FROM")).is_some() {
        return;
    }
    let least = [
        ("whole", 100),
        ("pieces", 100),
        ("late", 50),
        ("end", 50),
        ("switch", 30),
        ("drop", 20),
        ("snapshot", 15),
        ("expired", 10),
        ("untied", 1),
        ("no room", 1),
        ("full", 1),
        ("full hand", 1),
        ("too large", 1),
    ];
    for (what, n) in least {
        assert!(seen.get(what).is_some_and(|&s| s >= n), "{what} came less than {n} times: {seen:?}");
    }
}
