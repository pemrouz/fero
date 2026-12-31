//! Methods that act alone (spec/STEPS.md 6): two copies of a group by the
//! plain model, plain writes and calls among them, a main thread's stand-in
//! on each ([`Lines`]), and each step kept held to its program run alone.
//!
//! The kernel runs beside it ([`Copy`]), and is asked each thing the model
//! is: every judgement, every answer, what is said to every question, each
//! batch byte for byte, and the log end after each. Only a run with a
//! mistake planted in the model goes without it.
//!
//! In a run with a check of the app's own ([`checked`], spec/RULES.md 5) each
//! write waits for it, but those of writer 1, which stand for what fero
//! removes by itself.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::num::ix;
use crate::trace::Trace;
use crate::words::{slot_of, AnswerOut, AskBody, CallId, StepAsk, StepSaid, Verdict, RULE, UNKNOWN};

use super::checked::{Audit, Check, Checks, Outs};
use super::copy::{both_hold, follow, Copy};
use super::draws::{Draw, How, Writers};
use super::record::{read, Item};
use super::state::Wrong;
use super::steps::{Kept, Lines};
use super::{Seen, STEPS as DRAWS};

/// How many steps a seed has.
const STEPS: u32 = 400;

struct Alone<'a> {
    d: Draw,
    w: Writers,
    seen: &'a mut Seen,
    c: [Copy; 2],
    /// The kernel is asked too.
    beside: bool,
    t: Trace,
    lines: [Lines; 2],
    /// The checked writes each copy keeps, and what holds them to their check.
    checks: Option<([Checks; 2], Audit)>,
    lead: Option<u32>,
    term: u64,
    commit: u64,
    /// What has joined each slot's log end or left it, as changes and drops.
    moved: [u64; 2],
    /// The steps kept whose answers have not left, and the calls answered.
    kept: BTreeMap<CallId, Kept>,
    told: BTreeSet<CallId>,
    /// The calls in the order taken, and the last kept in each partition.
    order: Vec<CallId>,
    last: BTreeMap<Vec<u8>, u32>,
    partition: BTreeMap<CallId, Vec<u8>>,
    at: String,
}

/// Runs seed `seed`, with the mistake `wrong` planted if one is named.
///
/// # Panics
/// When a step did not act alone, or a call is answered twice or too soon.
pub fn alone(seed: u64, wrong: Option<Wrong>, seen: &mut Seen) {
    run(seed, wrong, seen, false);
}

/// The same, with a check on each write.
///
/// # Panics
/// Also when a write landed on a row its check refuses it on, twice, or out
/// of its writer's order, and when a refusal is not its check's.
pub fn checked(seed: u64, wrong: Option<Wrong>, seen: &mut Seen) {
    run(seed, wrong, seen, true);
}

fn run(seed: u64, wrong: Option<Wrong>, seen: &mut Seen, checks: bool) {
    let how = How { writers: 6, most: 2, stays: 3, ..DRAWS };
    let mut c = [Copy::new(0, Vec::new()), Copy::new(1, Vec::new())];
    c.iter_mut().for_each(|c| c.p.wrong = wrong);
    let mut d = Draw::new(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let check = checks.then(|| Check::draw(&mut d));
    let mut r = Alone {
        d,
        w: Writers::new(how),
        seen,
        c,
        beside: wrong.is_none(),
        t: Trace::new(),
        lines: [Lines::default(), Lines::default()],
        checks: check.map(|c| ([Checks::new(c), Checks::new(c)], Audit::new(c))),
        lead: None,
        term: 0,
        commit: 0,
        moved: [0; 2],
        kept: BTreeMap::new(),
        told: BTreeSet::new(),
        order: Vec::new(),
        last: BTreeMap::new(),
        partition: BTreeMap::new(),
        at: String::new(),
    };
    for step in 0..STEPS {
        r.at = format!("seed {seed}, step {step}");
        r.step();
    }
}

/// The records of the committed log, as `c` knows it.
fn committed(c: &Copy) -> Vec<Item> {
    let entries = c.p.log.iter().filter(|e| e.index <= c.p.commit && !e.data.is_empty());
    entries.flat_map(|e| read(&e.data).1).collect()
}

impl Alone<'_> {
    fn step(&mut self) {
        for n in 0..2 {
            if !self.lines[ix(n)].is_empty() && self.d.one_in(2) {
                self.turn(n);
            }
            self.checks(n);
        }
        match (self.lead, self.d.below(100)) {
            (Some(l), 0..=34) => self.judge(l),
            (Some(l), 35..=54) => self.seal(l),
            (Some(l), 55..=71) => {
                follow(&mut self.c, l, self.beside);
            }
            (Some(_), 72..=93) => self.commits(),
            (Some(_), _) if !self.d.one_in(3) => self.commits(),
            _ => self.leads(),
        }
        for n in 0..if self.beside { 2 } else { 0 } {
            let (c, leads) = (&mut self.c[ix(n)], self.lead == Some(n));
            if self.d.one_in(8) {
                let up = c.take(&self.at, self.seen, &mut self.t);
                self.seen.add("a call handed up", up.len());
            }
            c.agrees(leads, &self.at, self.seen, &mut self.t);
        }
    }

    /// The kernel answered as the model did. The answers of one step may
    /// leave in another order: the running calls' own are a set.
    fn same(&self, mut kernel: Vec<AnswerOut>, model: &[AnswerOut]) {
        let mut model = model.to_vec();
        kernel.sort();
        model.sort();
        assert!(!self.beside || kernel == model, "the answers, {}: {kernel:?}, the model's {model:?}", self.at);
    }

    /// A write, or a call, which goes up to the stand-in at once.
    fn judge(&mut self, l: u32) {
        self.w.marks(&self.c[ix(l)].p.log_end());
        if let Some((up, _)) = &self.checks {
            self.w.sent(up[ix(l)].asks());
        }
        // An ask sent again has an ask number of its own on its link: a step
        // names its call by its link and ask number alone (SHAPES 10.2).
        let mut a = self.w.ask(&mut self.d);
        a.link_ask += u64::from(core::mem::take(&mut a.copy)) << 32;
        let (mut out, mut ko) = (Vec::new(), Vec::new());
        if let (Some((up, _)), AskBody::Write(_), 2..) = (&mut self.checks, &a.body, a.stream) {
            self.seen.add("a write that waits for its check", 1);
            return up[ix(l)].takes(a);
        }
        let j = self.c[ix(l)].p.judge(&a, &mut out);
        if self.beside {
            let kj = self.c[ix(l)].k.judge(core::slice::from_ref(&a), &mut ko);
            assert_eq!(kj, [j], "the judgement, {}: {a:?}", self.at);
        }
        self.same(ko, &out);
        let slot = slot_of(&a.body.key().partition);
        match (&a.body, j.verdict) {
            (AskBody::Write(c), Verdict::Taken(v)) => {
                self.w.versions.insert(c.key.clone(), v);
                self.moved[ix(slot)] += 1;
            }
            (AskBody::Call(key), Verdict::Call) => {
                let call = (a.session, a.link_ask);
                self.order.push(call);
                self.partition.insert(call, key.partition.clone());
                self.lines[ix(l)].taken(&mut self.d, call, key);
                self.seen.add("a call taken", 1);
            }
            _ => {}
        }
        self.told(l, &out);
    }

    /// A turn of one slot's line of checked writes on copy `n`.
    fn checks(&mut self, n: u32) {
        let Some((up, audit)) = self.checks.as_mut().filter(|(up, _)| up[ix(n)].asks().next().is_some()) else {
            return;
        };
        if self.lead != Some(n) || self.d.one_in(2) {
            return;
        }
        let (mut out, c) = (Outs { beside: self.beside, ..Outs::default() }, &mut self.c[ix(n)]);
        let (before, slot) = (c.p.log_end(), self.d.either());
        for what in up[ix(n)].turn(slot, &mut self.d, c, audit, &mut out) {
            self.seen.add(what, 1);
        }
        if c.p.log_end() != before {
            self.moved.iter_mut().for_each(|m| *m += 1);
        }
        self.same(out.kernel, &out.model);
        self.told(n, &out.model);
    }

    /// A turn of one partition's line on copy `n`.
    fn turn(&mut self, n: u32) {
        let (c, moved) = (&mut self.c[ix(n)], core::cell::Cell::new(self.moved));
        let (mut out, mut ko, mut kept, mut versions) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let ask = |q: &StepAsk| {
            let (said, before) = c.p.step(q, &mut out);
            if self.beside {
                assert_eq!(c.k.ask(q, &mut ko), said, "what is said to a question, {}: {q:?}", self.at);
            }
            if let (StepSaid::Stands(_), true) = (&said, q.ends.is_some()) {
                for c in &q.changes {
                    let mut m = moved.get();
                    m[ix(slot_of(&c.key.partition))] += 1;
                    moved.set(m);
                    versions.push(c.clone());
                }
            }
            (said, before)
        };
        let count = |slot: u32| moved.get()[ix(slot)];
        let did = self.lines[ix(n)].turn(&mut self.d, &count, ask, |c, k| kept.push((c, k)), &self.at);
        self.moved = moved.get();
        self.same(ko, &out);
        for what in did {
            self.seen.add(what, 1);
        }
        for (call, k) in kept {
            let (order, part) =
                ((0..).zip(&self.order).find(|(_, c)| **c == call).expect("taken").0, &self.partition[&call]);
            let last = self.last.insert(part.clone(), order);
            assert!(last.is_none_or(|l| l < order), "steps kept out of the order taken, {}: {call:?}", self.at);
            self.kept.insert(call, k);
        }
        self.w.knows(&self.c[ix(n)].p.log_end(), &versions);
        self.told(n, &out);
    }

    /// The answers that leave copy `n`. A call has one, and a step's is
    /// checked against the log committed there.
    fn told(&mut self, n: u32, out: &[AnswerOut]) {
        if let Some((_, audit)) = &mut self.checks {
            let records = committed(&self.c[ix(n)]);
            audit.log(&records, 2, &self.at);
            for o in out.iter().map(|o| &o.answer).filter(|o| o.code == RULE) {
                self.seen.saw("a refusal checked", audit.told((o.session, o.link_ask), &records, &self.at));
            }
        }
        for o in out.iter().map(|o| &o.answer) {
            let call = (o.session, o.link_ask);
            if !self.partition.contains_key(&call) {
                continue;
            }
            assert!(self.told.insert(call), "a call answered twice, {}: {call:?}", self.at);
            let kept = self.kept.remove(&call);
            if o.code == UNKNOWN {
                self.seen.add("a call answered unknown", 1);
                continue;
            }
            kept.expect("a step answered was kept").check(&committed(&self.c[ix(n)]), &self.at);
            self.seen.add("a step's answer checked", 1);
        }
    }

    fn seal(&mut self, l: u32) {
        let batch = self.c[ix(l)].p.seal(0);
        if self.beside {
            assert_eq!(self.c[ix(l)].k.batch(0), batch, "the batch, byte for byte, {}", self.at);
        }
        if batch.is_none() {
            return;
        }
        // Now and then steps look at the batch before its fate is known.
        if !self.lines[ix(l)].is_empty() && self.d.one_in(2) {
            self.turn(l);
        }
        if !self.d.one_in(4) {
            let index = self.c[ix(l)].p.append();
            if self.beside {
                self.c[ix(l)].k.appended(index, self.term);
            }
            return;
        }
        let mut ko = Vec::new();
        if self.beside {
            let tail = self.c[ix(l)].p.tail();
            self.c[ix(l)].k.dropped(None, &tail, &mut ko);
        }
        let out = self.c[ix(l)].p.dropped(None);
        self.same(ko, &out);
        self.moved.iter_mut().for_each(|m| *m += 1);
        self.seen.add("a drop", 1);
        self.told(l, &out);
    }

    /// What both logs hold commits, up to an entry of the leader's term, and
    /// each copy applies some of it.
    fn commits(&mut self) {
        self.commit = self.commit.max(both_hold(&self.c, self.term));
        for n in 0..2 {
            let c = &mut self.c[ix(n)];
            let (mut out, mut ko) = (Vec::new(), Vec::new());
            if self.commit > c.p.commit {
                out = c.p.committed(self.commit);
                if self.beside {
                    c.k.committed(self.commit, &mut ko);
                }
            }
            let upto = c.p.applied() + self.d.below(self.commit - c.p.applied() + 1);
            for e in c.p.tail().iter().filter(|e| e.index <= upto) {
                c.p.apply(e);
                if self.beside {
                    c.k.apply(e);
                }
            }
            self.same(ko, &out);
            self.told(n, &out);
        }
    }

    /// The leader loses, and a copy gains, or none does yet. The stand-in
    /// hears of a loss only by a late question.
    fn leads(&mut self) {
        if let Some(l) = self.lead.take() {
            let mut ko = Vec::new();
            if self.beside {
                self.c[ix(l)].k.lost(&mut ko);
            }
            let mut out = self.c[ix(l)].p.lost();
            self.same(ko, &out);
            if let Some((up, _)) = &mut self.checks {
                self.seen.saw("a line a loss ends", up[ix(l)].asks().next().is_some());
                up[ix(l)].lost(self.c[ix(l)].p.wrong == Some(Wrong::Stale), &mut out);
            }
            self.told(l, &out);
            self.seen.add("a loss", 1);
            if self.d.one_in(4) {
                return;
            }
        }
        self.term += 1;
        let n = self.d.either();
        if self.beside {
            let tail = self.c[ix(n)].p.tail();
            self.c[ix(n)].k.gained(self.term, &tail);
        }
        self.c[ix(n)].p.gained(self.term);
        self.moved.iter_mut().for_each(|m| *m += 1);
        self.lead = Some(n);
    }
}
