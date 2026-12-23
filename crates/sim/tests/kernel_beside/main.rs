//! The kernel held to the plain model, step by step, on seeded runs.
//!
//! Each seed runs two copies of one group. Each copy is kept twice: by the
//! kernel's path, and by a plain model of its own (`plain.rs`), given the
//! same inputs. One copy leads at a time, or none. Each step draws one thing
//! to do:
//! - the leader judges a few asks in one kernel step, the model one at a
//!   time: new writes, copies, gaps, stale guards, bad shapes, removes of
//!   nothing, floors raised, and in some runs calls;
//! - the leader seals its batch, with a clock that now and then goes back,
//!   and the batch is appended, or dropped, named for a transfer to the other
//!   copy or for no leader; now and then the leader judges more asks between
//!   the seal and the append or the drop, which the world never does;
//! - the follower takes the leader's log, cut first where its own differs;
//! - what both logs hold commits, up to an entry of the leader's term, and
//!   each copy applies part or all of it;
//! - the leader loses, and then a copy, either one, gains in the next term.
//!
//! In the runs with hand-ins the test stands in for each server's main
//! thread: it keeps the calls a copy handed up and hands in turns of them,
//! now and then for a call that ended before or that no copy took.
//!
//! After each step the two must agree on the judgements, the answers and
//! their order, the batch byte for byte, the log end, the applied rows and
//! tables, and what they counted. The one order that is free: at a commit, a
//! drop or a loss the running calls' own answers, which come after those
//! that waited, are compared as a set, since the kernel gives them in the
//! order taken (crates/kernel/DESIGN.md 2.7). The test keeps its own list of
//! the calls that run, and holds both to it: which asks are refused `retry`
//! (`stream-numbers.16`), which hand-ins are late, what a take hands up.
//!
//! Each test names the kinds it must see, and fails if one never came.
//!
//! The runs with calls are made again as the control `ka-c0`: the kernel
//! with `stream-numbers.16` off, the model without that refusal. The switch
//! is one for a process, so the control runs in a copy of this test binary.
//!
//! It names no `wire` or `kernel` item: it reaches the kernel through its
//! path in the simulator.

extern crate alloc;

mod draws;
mod plain;

use alloc::collections::BTreeMap;

use draws::{small, Draw, How, Writers};
use plain::{PlainCopy, Row};
use sim::lead::{
    AnswerOut, Ask, AskBody, CallId, Change, EndItem, HandIn, HandOutcome, Judged, LogEntry, Path, StreamOption,
    TableItem, Verdict,
};
use sim::lead_kernel::KernelPath;

/// Refusal codes of SHAPES 11.7.
const ABSENT_ROW: u8 = 15;
const THREW: u8 = 56;
const UNKNOWN: u8 = 91;
const RETRY: u8 = 142;
const GAP: u8 = 144;

/// Set in the copy of this test binary that runs as the control.
const CONTROL: &str = "KERNEL_BESIDE_CONTROL";

fn control() -> bool {
    std::env::var_os(CONTROL).is_some()
}

/// How many of each kind the runs saw, summed over seeds.
#[derive(Default, Debug)]
struct Seen(BTreeMap<&'static str, u64>);

impl Seen {
    fn add(&mut self, kind: &'static str, n: usize) {
        *self.0.entry(kind).or_default() += u64::try_from(n).unwrap();
    }

    fn saw(&mut self, kind: &'static str, yes: bool) {
        self.add(kind, usize::from(yes));
    }

    fn count(&self, kind: &str) -> u64 {
        self.0.get(kind).copied().unwrap_or(0)
    }

    fn wants(&self, kinds: &[&str]) {
        for kind in kinds {
            assert!(self.count(kind) > 0, "no {kind} came: {self:#?}");
        }
    }
}

/// One copy, kept by both, and its server's stand-in main thread.
struct Copy {
    n: usize,
    k: KernelPath,
    p: PlainCopy,
    /// The calls handed up whose handler still runs, and whether each ended.
    up: Vec<(CallId, bool)>,
    /// The writes handed in so far, which number the next.
    handed: u64,
    /// The terms it led in.
    led: Vec<u64>,
}

impl Copy {
    fn new(n: usize) -> Copy {
        let server = u32::try_from(n).unwrap();
        let option = if control() { StreamOption::Control } else { StreamOption::Pick };
        Copy {
            n,
            k: KernelPath::new_copy(server, 1, option),
            p: PlainCopy::new(server, !control()),
            up: Vec::new(),
            handed: 0,
            led: Vec::new(),
        }
    }

    /// The session its stand-in hands writes in under, which no writer has.
    fn hand_session(&self) -> u64 {
        900 + u64::try_from(self.n).unwrap()
    }

    /// Both agree on what the copy applied and counted; and on the log end,
    /// which the kernel keeps only on a copy that `leads`. Gives how many
    /// keys that log end holds.
    fn agrees(&mut self, leads: bool, at: &str) -> usize {
        let at = format!("{at}, copy {}", self.n);
        let (mut rows, mut table): (Vec<Row>, Vec<TableItem>) = Default::default();
        self.k.rows(&mut |k, v, b| rows.push((k.to_vec(), v, b.to_vec())));
        self.k.table(&mut |i| table.push(i));
        rows.sort();
        table.sort();
        assert_eq!(self.k.applied(), self.p.applied(), "the applied index, {at}");
        assert_eq!(rows, self.p.rows(), "the applied rows, {at}");
        assert_eq!(table, self.p.table(), "the applied tables, {at}");
        assert_eq!(self.k.tally(), self.p.counts, "the counts, {at}");
        if !leads {
            return 0;
        }
        let mut end = Vec::new();
        self.k.log_end(&mut |i| end.push(i));
        end.sort();
        assert_eq!(end, self.p.log_end(), "the log end, {at}");
        end.iter().filter(|i| matches!(i, EndItem::Row { .. })).count()
    }
}

/// A call that runs on the leader, as the test reckons it.
struct Running {
    ask: Ask,
    up: bool,
    ended: bool,
}

fn id(a: &Ask) -> CallId {
    (a.session, a.link_ask)
}

/// One seed's run.
struct Run<'a> {
    d: Draw,
    how: How,
    seen: &'a mut Seen,
    w: Writers,
    c: [Copy; 2],
    lead: Option<usize>,
    term: u64,
    commit: u64,
    clock: u64,
    /// The calls that run on the leader, in the order taken.
    calls: Vec<Running>,
    /// The asks refused `retry` when last judged.
    refused: Vec<CallId>,
    /// The seed and the step, for a failure's text.
    at: String,
}

impl Run<'_> {
    fn new(seed: u64, how: How, seen: &mut Seen) -> Run<'_> {
        Run {
            // Times an odd number that is not the draw's own step, so each
            // seed's stream is its own.
            d: Draw(seed.wrapping_mul(0x2545_f491_4f6c_dd1d)),
            how,
            seen,
            w: Writers::new(how),
            c: [Copy::new(0), Copy::new(1)],
            lead: None,
            term: 0,
            commit: 0,
            clock: 0,
            calls: Vec::new(),
            refused: Vec::new(),
            at: String::new(),
        }
    }

    fn step(&mut self) {
        match (self.lead, self.d.below(100)) {
            (Some(l), 0..=39) => {
                self.judge(l);
            }
            (Some(l), 40..=57) => self.seal(l),
            (Some(l), 58..=71) => self.follow(l),
            (Some(l), 72..=91) => self.commits(l),
            (Some(l), _) if !self.d.one_in(self.how.stays) => self.commits(l),
            _ => self.leads(),
        }
        if self.how.calls && self.d.one_in(3) {
            self.takes();
        }
        if self.how.hands && self.d.one_in(2) {
            // Most often at the leader.
            let n = match self.lead {
                Some(l) if !self.d.one_in(4) => l,
                _ => self.d.index(2),
            };
            self.hand(n);
        }
        for c in &mut self.c {
            let keys = c.agrees(self.lead == Some(c.n), &self.at);
            self.seen.saw("a log end of more than 256 keys", keys > 4 * 64);
        }
    }

    /// The leader judges some asks in one step. Gives how many.
    fn judge(&mut self, l: usize) -> usize {
        self.w.marks(&self.c[l].p.log_end());
        let n = 1 + self.d.below(self.how.most);
        let asks: Vec<Ask> = (0..n).map(|_| self.w.ask(&mut self.d)).collect();
        let at = format!("{}: {asks:?}", self.at);
        let (mut ko, mut po, mut each) = (Vec::new(), Vec::new(), Vec::new());
        let kj = self.c[l].k.judge_all(&asks, &mut ko);
        let mut pj = Vec::new();
        for a in &asks {
            let from = po.len();
            pj.push(self.c[l].p.judge(a, &mut po));
            each.push(po[from..].to_vec());
        }
        assert_eq!(kj, pj, "the judgements, {at}");
        assert_eq!(ko, po, "the answers given at once, {at}");
        self.seen.saw("a step of several asks", n > 1);
        self.seen.add("a repeat answered skipped", ko.iter().filter(|o| o.answer.skipped).count());
        for ((a, j), out) in asks.iter().zip(&kj).zip(&each) {
            self.judged(a, j, out);
        }
        asks.len()
    }

    /// Notes one judgement, and holds it to the test's own list of the
    /// calls that run.
    fn judged(&mut self, a: &Ask, j: &Judged, out: &[AnswerOut]) {
        let codes: Vec<u8> = out.iter().map(|o| o.answer.code).collect();
        let first = !j.logged();
        let kind = match j.verdict {
            Verdict::Taken(_) => "a write taken",
            Verdict::Nothing(_) => "a remove of nothing",
            Verdict::Gap => {
                assert_eq!(codes, [GAP], "gap goes at once, {}: {a:?}", self.at);
                if a.body.is_call() {
                    "a call refused gap"
                } else {
                    "a write refused gap"
                }
            }
            Verdict::Conflict(_) if first => "a conflict, first sent",
            Verdict::Conflict(_) => "a conflict, sent again and logged",
            Verdict::Refused(ABSENT_ROW) if first => "absent-row, first sent",
            Verdict::Refused(ABSENT_ROW) => "absent-row, sent again and logged",
            Verdict::Refused(_) if first => "a bad shape, first sent",
            Verdict::Refused(_) => "a bad shape, sent again and logged",
            Verdict::Repeat if a.body.is_call() && out.is_empty() => "a copy of a call that waits",
            Verdict::Repeat if a.body.is_call() => "a copy of a call told at once",
            Verdict::Repeat => "a copy of a write",
            Verdict::Call => "a call taken",
            Verdict::Retry => {
                assert_eq!(codes, [RETRY], "retry goes at once, {}: {a:?}", self.at);
                if a.body.is_call() {
                    "a call refused retry"
                } else {
                    "a write refused retry"
                }
            }
            v => panic!("an ask judged {v:?}, {}: {a:?}", self.at),
        };
        self.seen.add(kind, 1);
        if let (AskBody::Write(c), Verdict::Taken(v)) = (&a.body, j.verdict) {
            self.w.versions.insert(c.key.clone(), v);
        }
        // An ask past the stream check is refused `retry` when a call of its
        // stream to its partition runs and has not ended, and never else.
        // The control judges it by the checks below.
        let retry = j.verdict == Verdict::Retry;
        if !matches!(j.verdict, Verdict::Repeat | Verdict::Gap) {
            let part = |a: &Ask| a.body.key().expect("an ask judged has a key").partition.clone();
            let mut live = self.calls.iter().filter(|r| !r.ended && r.ask.stream == a.stream);
            let behind = live.any(|r| part(&r.ask) == part(a));
            assert_eq!(retry, behind && !control(), "retry behind a live call and only there, {}: {a:?}", self.at);
            self.seen.saw("an ask behind a live call that the control judged", behind && !retry);
        }
        match self.refused.iter().position(|r| *r == id(a)) {
            Some(_) if retry => self.seen.add("a copy of an ask refused retry, refused again", 1),
            Some(i) => {
                self.refused.remove(i);
                let taken = matches!(j.verdict, Verdict::Taken(_) | Verdict::Call);
                self.seen.saw("an ask refused retry, then taken", taken);
            }
            None if retry => self.refused.push(id(a)),
            None => {}
        }
        if j.verdict == Verdict::Call {
            assert!(out.is_empty(), "a call's take answers nothing, {}: {a:?}", self.at);
            self.calls.push(Running { ask: a.clone(), up: false, ended: false });
        }
    }

    /// The leader seals, and its batch is appended or dropped; now and then
    /// it judges more asks first.
    fn seal(&mut self, l: usize) {
        self.clock = (self.clock + self.d.below(12)).saturating_sub(4);
        let last =
            self.c[l].p.log_end().into_iter().find_map(|i| if let EndItem::Time(t) = i { Some(t) } else { None });
        let (kb, pb) = (self.c[l].k.batch(self.clock), self.c[l].p.seal(self.clock));
        assert!(kb == pb, "the batch, byte for byte, {}: {kb:?}, the plain model's {pb:?}", self.at);
        if kb.is_none() {
            return;
        }
        self.seen.saw("a seal given a clock below the last writer time", last > Some(self.clock));
        let more = if self.d.one_in(3) { self.judge(l) } else { 0 };
        if !self.d.one_in(5) {
            let index = self.c[l].p.append();
            self.c[l].k.appended(index, self.term);
            self.seen.add("an ask judged between a seal and its append", more);
            return;
        }
        self.seen.add("an ask judged between a seal and its drop", more);
        let target = self.d.one_in(2).then(|| u32::try_from(1 - l).unwrap());
        self.seen.add(if target.is_some() { "a drop naming a target" } else { "a drop naming no leader" }, 1);
        let mut ko = Vec::new();
        let tail = self.c[l].p.tail();
        self.c[l].k.dropped(target, &tail, &mut ko);
        let po = self.c[l].p.dropped(target);
        let session = self.c[l].hand_session();
        let unknown = |o: &AnswerOut| o.answer.code == UNKNOWN;
        let handed = ko.iter().filter(|o| o.answer.session == session);
        assert!(handed.clone().all(unknown), "a handed-in write's answer never names the target, {}", self.at);
        let handed = handed.count();
        let own = self.answers(&ko, &po, true, "a drop");
        self.seen.add("a handed-in write answered unknown at a drop", handed);
        self.seen.add("a running call answered unknown at a drop", own.len());
        self.seen.add("an ended call answered unknown at a drop", own.iter().filter(|r| r.ended).count());
        let copies = ko.iter().filter(|o| unknown(o)).count() - own.len() - handed;
        self.seen.add("a copy of a call answered unknown at a drop", copies);
        self.seen.add("a call that stayed through a drop", self.calls.len());
        self.seen.add("an ended call that stayed through a drop", self.calls.iter().filter(|r| r.ended).count());
    }

    /// The answers of a commit, a drop or a loss: those that waited, in the
    /// same order, then the running calls' own, as a set. With `unknown`, a
    /// drop or a loss, each call's own is `unknown`; at a commit it is how
    /// its handler ended. Gives the calls answered, which leave.
    fn answers(&mut self, ko: &[AnswerOut], po: &[AnswerOut], unknown: bool, what: &str) -> Vec<Running> {
        let at = format!("{what}, {}", self.at);
        let of = |r: &Running, o: &AnswerOut| {
            (id(&r.ask), r.ask.copy) == ((o.answer.session, o.answer.link_ask), o.answer.copy)
        };
        let split = |out: &[AnswerOut]| {
            let own = |o: &AnswerOut| self.calls.iter().any(|r| of(r, o));
            let cut = out.iter().position(own).unwrap_or(out.len());
            let mut calls = out[cut..].to_vec();
            assert!(calls.iter().all(own), "the running calls answer after those that waited, {at}");
            calls.sort();
            (out[..cut].to_vec(), calls)
        };
        let ((waited, own), (p_waited, p_own)) = (split(ko), split(po));
        assert_eq!(waited, p_waited, "the answers that waited, {at}");
        assert_eq!(own, p_own, "the running calls' answers, {at}");
        for o in &own {
            self.call_answer(o, unknown);
        }
        self.seen.add("an answer that waited", waited.len());
        self.seen.add("a repeat answered skipped", waited.iter().filter(|o| o.answer.skipped).count());
        let (gone, stay) = self.calls.drain(..).partition(|r| own.iter().any(|o| of(r, o)));
        self.calls = stay;
        gone
    }

    /// One running call's own answer: `unknown`, or how its handler ended.
    fn call_answer(&mut self, o: &AnswerOut, unknown: bool) {
        let a = &o.answer;
        assert_eq!(a.code == UNKNOWN, unknown, "{}: {o:?}", self.at);
        assert_eq!(a.result.is_some(), a.code == 0, "a return value comes with done, {}: {o:?}", self.at);
        self.seen.saw("a call that threw", a.code == THREW);
    }

    /// The follower takes the leader's log, cut first where its own differs.
    fn follow(&mut self, l: usize) {
        let from = self.shared();
        let more = self.c[l].p.log[from..].to_vec();
        let f = &mut self.c[1 - l];
        if let Some(e) = f.p.log.get(from) {
            f.k.cut(e.index);
            self.seen.add("a cut", 1);
            let own = f.p.log[from..].iter().any(|e| f.led.contains(&e.term) && !e.data.is_empty());
            self.seen.saw("a cut of the copy's own entries", own);
            f.p.log.truncate(from);
        }
        f.p.log.extend(more);
    }

    /// How many entries both logs hold.
    fn shared(&self) -> usize {
        self.c[0].p.log.iter().zip(&self.c[1].p.log).take_while(|(a, b)| a == b).count()
    }

    /// What both logs hold commits, up to an entry of the leader's term.
    /// Each copy is told, then applies part or all of it.
    fn commits(&mut self, l: usize) {
        let same = &self.c[l].p.log[..self.shared()];
        let top = same.iter().rev().find(|e| e.term == self.term).map_or(0, |e| e.index);
        self.commit = self.commit.max(top);
        for n in 0..2 {
            let mut ko = Vec::new();
            self.c[n].k.committed(self.commit, &mut ko);
            let po = self.c[n].p.committed(self.commit);
            let own = self.answers(&ko, &po, false, "a commit");
            assert!(own.iter().all(|r| r.ended), "a call answered at a commit had ended, {}", self.at);
            self.seen.add("a call answered at a commit", own.len());
            self.seen.saw("a commit that answered two calls", own.len() > 1);
            let c = &mut self.c[n];
            let upto = c.p.applied() + self.d.below(self.commit - c.p.applied() + 1);
            let due: Vec<LogEntry> = c.p.tail().into_iter().filter(|e| e.index <= upto).collect();
            let records = due.iter().any(|e| !e.data.is_empty());
            for e in &due {
                c.k.apply(e);
                c.p.apply(e);
            }
            let behind = c.p.last() > upto || c.k.open().1 > 0;
            self.seen.saw("an apply behind the asks judged", self.lead == Some(n) && records && behind);
        }
    }

    /// The leader loses; then either copy gains, or none does yet.
    fn leads(&mut self) {
        if let Some(l) = self.lead.take() {
            let mut ko = Vec::new();
            self.c[l].k.lost(&mut ko);
            let po = self.c[l].p.lost();
            let own = self.answers(&ko, &po, true, "a loss");
            assert!(self.calls.is_empty(), "each running call answers at a loss, {}", self.at);
            assert!(ko.iter().all(|o| o.answer.code == UNKNOWN), "a loss answers unknown, {}", self.at);
            let session = self.c[l].hand_session();
            let handed = ko.iter().filter(|o| o.answer.session == session).count();
            self.seen.saw("a loss with answers waiting", !ko.is_empty());
            self.seen.add("a handed-in write answered unknown at a loss", handed);
            self.seen.add("a running call answered unknown at a loss", own.len());
            self.seen.add("an ended call answered unknown at a loss", own.iter().filter(|r| r.ended).count());
            if self.d.one_in(4) {
                return;
            }
        }
        self.term += 1;
        let n = self.d.index(2);
        let c = &mut self.c[n];
        let tail = c.p.tail();
        c.k.gained(self.term, &tail);
        c.p.gained(self.term);
        self.seen.saw("a gain with records to fold", tail.iter().any(|e| !e.data.is_empty()));
        self.seen.saw("a gain of a copy that led before", !c.led.is_empty());
        c.led.push(self.term);
        self.lead = Some(n);
    }

    /// Each copy takes: the leader hands up each call taken since its last
    /// take that still runs, in the order taken; the other none.
    fn takes(&mut self) {
        for c in &mut self.c {
            let up: Vec<Ask> = c.k.take().calls.into_iter().map(|u| u.ask).collect();
            let mut want = Vec::new();
            if self.lead == Some(c.n) {
                for r in self.calls.iter_mut().filter(|r| !r.up) {
                    r.up = true;
                    want.push(r.ask.clone());
                }
            }
            assert_eq!(up, want, "the calls a take hands up, {}, copy {}", self.at, c.n);
            self.seen.add("a call handed up", up.len());
            c.up.extend(up.iter().map(|a| (id(a), false)));
        }
    }

    /// A turn of one of the calls copy `n`'s stand-in runs, or of a call no
    /// copy took: up to three writes and an outcome.
    fn hand(&mut self, n: usize) {
        let d = &mut self.d;
        let c = &mut self.c[n];
        let stray = c.up.is_empty() || d.one_in(8);
        let pick = (!stray).then(|| d.index(c.up.len()));
        // No writer has session 77.
        let call = pick.map_or((77, 0), |i| c.up[i].0);
        let changes: Vec<(u64, Change)> = (c.handed..c.handed + d.below(4)).map(|i| (i, self.w.change(d))).collect();
        c.handed += u64::try_from(changes.len()).unwrap();
        let outcome = match d.below(10) {
            0..=5 => HandOutcome::Goes,
            6..=8 => HandOutcome::Ends(small(d)),
            _ => HandOutcome::Threw,
        };
        let ends = outcome != HandOutcome::Goes;
        let h = HandIn { group: 1, call, session: c.hand_session(), changes, outcome };
        // The stand-in ends its run. One time in six it keeps it, so that a
        // later hand-in names a call that ended.
        if let Some(i) = pick {
            c.up[i].1 |= ends;
            if c.up[i].1 && !d.one_in(6) {
                c.up.remove(i);
            }
        }
        let at = format!("{}, copy {n}: {h:?}", self.at);
        let (mut ko, mut po) = (Vec::new(), Vec::new());
        let (kj, pj) = (c.k.hand_in(&h, &mut ko), c.p.hand_in(&h, &mut po));
        assert_eq!(kj, pj, "the judgements, {at}");
        assert_eq!(ko, po, "the answers given at once, {at}");
        // Late, unless this copy leads and the call runs on it.
        let leads = self.lead == Some(n);
        let Some(i) = self.calls.iter().position(|r| leads && id(&r.ask) == call) else {
            assert!(kj.iter().all(|j| j.verdict == Verdict::Dropped), "a late hand-in's writes are dropped, {at}");
            let told: Vec<(u64, u8)> = ko.iter().map(|o| (o.answer.link_ask, o.answer.code)).collect();
            let want: Vec<(u64, u8)> = h.changes.iter().map(|(n, _)| (*n, UNKNOWN)).collect();
            assert_eq!(told, want, "each write of a late hand-in is unknown, {at}");
            self.seen.add(
                match (leads, stray) {
                    (false, _) => "a late hand-in on a copy that does not lead",
                    (true, false) => "a late hand-in for a call that ended",
                    (true, true) => "a late hand-in for a call no copy took",
                },
                1,
            );
            return;
        };
        self.seen.add("a hand-in judged", 1);
        self.seen.saw("a hand-in after the handler's end", self.calls[i].ended);
        self.seen.saw("a second end", self.calls[i].ended && ends);
        let (hands, own): (Vec<_>, Vec<_>) = ko.iter().partition(|o| o.answer.session == h.session);
        for ((number, c), j) in h.changes.iter().zip(&kj) {
            let now = hands.iter().any(|o| o.answer.link_ask == *number);
            assert!(!(j.logged() && now), "a write that left a record waits for it, {at}");
            let kind = match j.verdict {
                Verdict::Taken(v) => {
                    self.w.versions.insert(c.key.clone(), v);
                    "a handed-in write taken"
                }
                Verdict::Nothing(_) => "a handed-in remove of nothing",
                Verdict::Conflict(_) | Verdict::Refused(_) => {
                    assert!(!j.logged(), "a handed-in write is never sent again, so no record, {at}");
                    if now {
                        "a handed-in write refused at once"
                    } else {
                        "a handed-in write refused, its answer waiting"
                    }
                }
                v => panic!("a handed-in write judged {v:?}, {at}"),
            };
            self.seen.add(kind, 1);
        }
        // The call's own answer goes once every record of its run committed.
        self.calls[i].ended |= ends;
        if let [o] = own[..] {
            assert!(ends && (o.answer.session, o.answer.link_ask) == call, "the call's own, at its end, {at}");
            self.call_answer(o, false);
            self.calls.remove(i);
            self.seen.add("a call answered in its hand-in's step", 1);
        } else {
            assert!(own.is_empty(), "one answer for the call, {at}");
        }
    }

    /// What the copies counted, at the seed's end.
    fn ends(mut self) {
        for c in &mut self.c {
            let t = c.k.tally();
            for (kind, n) in [
                ("an apply from tail rows", t.from_parts),
                ("an apply from bytes on a leader", t.earlier_from_bytes),
                ("a log end ahead of the applied facts", t.end_differs),
                ("a key only the overlay held", t.overlay_only),
            ] {
                self.seen.saw(kind, n > 0);
            }
        }
    }
}

/// Runs each of `seeds` for `steps` steps.
fn run(seeds: u64, steps: u32, how: How) -> Seen {
    let mut seen = Seen::default();
    for seed in 1..=seeds {
        let mut r = Run::new(seed, how, &mut seen);
        for step in 0..steps {
            r.at = format!("seed {seed}, step {step}");
            r.step();
        }
        r.ends();
    }
    seen
}

/// What every run must see.
const WRITES: [&str; 17] = [
    "a write taken",
    "a remove of nothing",
    "a copy of a write",
    "a repeat answered skipped",
    "a step of several asks",
    "an answer that waited",
    "an ask judged between a seal and its append",
    "an ask judged between a seal and its drop",
    "a seal given a clock below the last writer time",
    "a drop naming a target",
    "a drop naming no leader",
    "a cut of the copy's own entries",
    "a gain with records to fold",
    "a gain of a copy that led before",
    "a loss with answers waiting",
    "an apply behind the asks judged",
    "an apply from bytes on a leader",
];

/// What a run on few keys must see too.
const REFUSALS: [&str; 9] = [
    "a write refused gap",
    "a conflict, first sent",
    "a conflict, sent again and logged",
    "absent-row, first sent",
    "absent-row, sent again and logged",
    "a bad shape, first sent",
    "a bad shape, sent again and logged",
    "a log end ahead of the applied facts",
    "a key only the overlay held",
];

/// What a run with calls must see too.
const CALLS: [&str; 9] = [
    "a call taken",
    "a call handed up",
    "a call refused gap",
    "a copy of a call that waits",
    "a copy of a call told at once",
    "a running call answered unknown at a loss",
    "a running call answered unknown at a drop",
    "a copy of a call answered unknown at a drop",
    "a call that stayed through a drop",
];

/// What a run with hand-ins must see too.
const HANDS: [&str; 20] = [
    "a hand-in judged",
    "a handed-in write taken",
    "a handed-in remove of nothing",
    "a handed-in write refused at once",
    "a handed-in write refused, its answer waiting",
    "a late hand-in on a copy that does not lead",
    "a late hand-in for a call that ended",
    "a late hand-in for a call no copy took",
    "a call answered in its hand-in's step",
    "a call answered at a commit",
    "a commit that answered two calls",
    "a call that threw",
    "a hand-in after the handler's end",
    "a second end",
    "a handed-in write answered unknown at a loss",
    "a handed-in write answered unknown at a drop",
    "an ended call answered unknown at a loss",
    "an ended call answered unknown at a drop",
    "an ended call that stayed through a drop",
    "an apply from tail rows",
];

/// What a run with calls must see of `stream-numbers.16`; the control
/// refuses no ask so.
fn wants_retry(seen: &Seen) {
    if control() {
        seen.wants(&["an ask behind a live call that the control judged"]);
        return;
    }
    seen.wants(&[
        "a write refused retry",
        "a call refused retry",
        "a copy of an ask refused retry, refused again",
        "an ask refused retry, then taken",
    ]);
}

#[test]
fn writes() {
    let seen = run(180, 160, How { rows: None, most: 6, stays: 1, calls: false, hands: false });
    seen.wants(&WRITES);
    seen.wants(&REFUSALS);
}

/// Steps of up to 64 asks on 1,200 keys: a step's new keys fill tables of
/// the key index past the 4 keys each of its 64 starts with, so the judge
/// takes room for them before it finds them, and finds each again in the
/// same step. Its leaders mostly stay, or no log end would grow so far.
#[test]
fn many_keys() {
    let seen = run(8, 200, How { rows: Some(400), most: 64, stays: 12, calls: false, hands: false });
    seen.wants(&["a write taken", "a step of several asks", "an apply behind the asks judged"]);
    seen.wants(&["a gain with records to fold", "a log end of more than 256 keys"]);
}

#[test]
fn calls() {
    let seen = run(180, 160, How { rows: None, most: 5, stays: 1, calls: true, hands: false });
    seen.wants(&WRITES);
    seen.wants(&REFUSALS);
    seen.wants(&CALLS);
    wants_retry(&seen);
    let left = seen.count("a call taken") - seen.count("a call handed up");
    assert!(left > 0, "no call left before a take handed it up: {seen:#?}");
}

#[test]
fn hand_ins() {
    let seen = run(200, 240, How { rows: None, most: 4, stays: 1, calls: true, hands: true });
    seen.wants(&WRITES);
    seen.wants(&REFUSALS);
    seen.wants(&CALLS);
    seen.wants(&HANDS);
    wants_retry(&seen);
}

#[test]
fn the_runs_with_calls_agree_as_the_control_too() {
    if control() {
        return;
    }
    for name in ["calls", "hand_ins"] {
        let out = std::process::Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", name, "--test-threads", "1"])
            .env(CONTROL, "1")
            .output()
            .expect("a copy of this test binary runs");
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && text.contains("test result: ok. 1 passed;"), "{name} as the control:\n{text}");
    }
}
