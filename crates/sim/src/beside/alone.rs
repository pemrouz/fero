//! The model of methods that act alone (spec/STEPS.md 6), run with no
//! kernel: two copies of a group by the plain model, plain writes and calls
//! among them, a main thread's stand-in on each ([`Lines`]), and each step
//! kept held to its program run alone.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::num::{ix, ix64};
use crate::words::{slot_of, AnswerOut, AskBody, CallId, Verdict, Version, UNKNOWN};

use super::draws::{Draw, How, Writers};
use super::plain::{Plain, StepAsk, StepSaid};
use super::record::{read, Item};
use super::steps::{Kept, Lines, Wrong};
use super::{Seen, HANDS};

/// How many steps a seed has.
const STEPS: u32 = 400;

struct Alone<'a> {
    d: Draw,
    w: Writers,
    seen: &'a mut Seen,
    c: [Plain; 2],
    lines: [Lines; 2],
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
    last: BTreeMap<Vec<u8>, usize>,
    partition: BTreeMap<CallId, Vec<u8>>,
    at: String,
}

/// Runs seed `seed`, with the mistake `wrong` planted if one is named.
///
/// # Panics
/// When a step did not act alone, or a call is answered twice or too soon.
pub fn alone(seed: u64, wrong: Option<Wrong>, seen: &mut Seen) {
    let how = How { writers: 6, most: 2, stays: 3, ..HANDS };
    let mut c = [Plain::new(0, Vec::new()), Plain::new(1, Vec::new())];
    c.iter_mut().for_each(|c| c.wrong = wrong);
    let mut r = Alone {
        d: Draw::new(seed.wrapping_mul(0x2545_f491_4f6c_dd1d)),
        w: Writers::new(how),
        seen,
        c,
        lines: [Lines::default(), Lines::default()],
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

impl Alone<'_> {
    fn step(&mut self) {
        for n in 0..2 {
            if !self.lines[ix(n)].is_empty() && self.d.one_in(2) {
                self.turn(n);
            }
        }
        match (self.lead, self.d.below(100)) {
            (Some(l), 0..=34) => self.judge(l),
            (Some(l), 35..=54) => self.seal(l),
            (Some(l), 55..=71) => self.follow(l),
            (Some(l), 72..=93) => self.commits(l),
            (Some(l), _) if !self.d.one_in(3) => self.commits(l),
            _ => self.leads(),
        }
    }

    /// A write, or a call, which goes up to the stand-in at once.
    fn judge(&mut self, l: u32) {
        self.w.marks(&self.c[ix(l)].log_end());
        // An ask sent again has an ask number of its own on its link (SHAPES
        // 10.2, "A hand-in names its call by link and ask number alone").
        let mut a = self.w.ask(&mut self.d);
        a.link_ask += u64::from(core::mem::take(&mut a.copy)) << 32;
        let mut out = Vec::new();
        let j = self.c[ix(l)].judge(&a, &mut out);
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

    /// A turn of one partition's line on copy `n`.
    fn turn(&mut self, n: u32) {
        let (c, moved) = (&mut self.c[ix(n)], core::cell::Cell::new(self.moved));
        let (mut out, mut kept, mut versions) = (Vec::new(), Vec::new(), Vec::new());
        let ask = |q: &StepAsk| {
            let (said, before) = c.step(q, &mut out);
            if let (StepSaid::Stands(_), true) = (&said, q.ends.is_some()) {
                for c in &q.changes {
                    let mut m = moved.get();
                    m[ix(slot_of(&c.key.partition))] += 1;
                    moved.set(m);
                    versions.push(c.key.clone());
                }
            }
            (said, before)
        };
        let count = |slot: u32| moved.get()[ix(slot)];
        let did = self.lines[ix(n)].turn(&mut self.d, &count, ask, |c, k| kept.push((c, k)), &self.at);
        self.moved = moved.get();
        for what in did {
            self.seen.add(what, 1);
        }
        for (call, k) in kept {
            let (order, part) = (self.order.iter().position(|c| *c == call).expect("taken"), &self.partition[&call]);
            let last = self.last.insert(part.clone(), order);
            assert!(last.is_none_or(|l| l < order), "steps kept out of the order taken, {}: {call:?}", self.at);
            self.kept.insert(call, k);
        }
        // The versions the writers know are of the log end.
        let end = self.c[ix(n)].log_end();
        for key in versions {
            let bytes = super::tree::key_out(&super::tree::steps_of(&key));
            for i in &end {
                if let crate::words::EndItem::Row { key: k, version, .. } = i {
                    if *k == bytes {
                        self.w.versions.insert(key.clone(), Version { ..*version });
                    }
                }
            }
        }
        self.told(n, &out);
    }

    /// The answers that leave copy `n`. A call has one, and a step's is
    /// checked against the log committed there.
    fn told(&mut self, n: u32, out: &[AnswerOut]) {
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
            let commit = self.c[ix(n)].commit;
            let entries = self.c[ix(n)].log.iter().filter(|e| e.index <= commit && !e.data.is_empty());
            let records: Vec<Item> = entries.flat_map(|e| read(&e.data).1).collect();
            kept.expect("a step answered was kept").check(&records, &self.at);
            self.seen.add("a step's answer checked", 1);
        }
    }

    fn seal(&mut self, l: u32) {
        if self.c[ix(l)].seal(0).is_none() {
            return;
        }
        // Now and then steps look at the batch before its fate is known.
        if !self.lines[ix(l)].is_empty() && self.d.one_in(2) {
            self.turn(l);
        }
        if !self.d.one_in(4) {
            self.c[ix(l)].append();
            return;
        }
        let out = self.c[ix(l)].dropped(None);
        self.moved.iter_mut().for_each(|m| *m += 1);
        self.seen.add("a drop", 1);
        self.told(l, &out);
    }

    /// The follower takes the leader's log, cut first where its own differs.
    fn follow(&mut self, l: u32) {
        let from = self.shared();
        let more = self.c[ix(l)].log[ix64(from)..].to_vec();
        let f = &mut self.c[ix(1 - l)];
        f.log.truncate(ix64(from));
        f.log.extend(more);
    }

    fn shared(&self) -> u64 {
        let both = self.c[0].log.iter().zip(&self.c[1].log);
        both.map_while(|(a, b)| (a == b).then_some(a.index)).last().unwrap_or(0)
    }

    /// What both logs hold commits, up to an entry of the leader's term, and
    /// each copy applies some of it.
    fn commits(&mut self, l: u32) {
        let same = &self.c[ix(l)].log[..ix64(self.shared())];
        let top = same.iter().rev().find(|e| e.term == self.term).map_or(0, |e| e.index);
        self.commit = self.commit.max(top);
        for n in 0..2 {
            let c = &mut self.c[ix(n)];
            let out = if self.commit > c.commit { c.committed(self.commit) } else { Vec::new() };
            let upto = c.applied() + self.d.below(self.commit - c.applied() + 1);
            for e in c.tail().iter().filter(|e| e.index <= upto) {
                c.apply(e);
            }
            self.told(n, &out);
        }
    }

    /// The leader loses, and a copy gains, or none does yet. The stand-in
    /// hears of a loss only by a late question.
    fn leads(&mut self) {
        if let Some(l) = self.lead.take() {
            let out = self.c[ix(l)].lost();
            self.told(l, &out);
            self.seen.add("a loss", 1);
            if self.d.one_in(4) {
                return;
            }
        }
        self.term += 1;
        let n = self.d.either();
        self.c[ix(n)].gained(self.term);
        self.moved.iter_mut().for_each(|m| *m += 1);
        self.lead = Some(n);
    }
}
