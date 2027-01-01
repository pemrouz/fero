//! One seed's run: the steps drawn, given to both copies of the group, and
//! what the run holds of them itself.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Debug;

use crate::words::{
    AnswerOut, Ask, AskBody, CallId, Change, ChangeKind, EndItem, Ends, Judged, Key, LogEntry, StepAsk, StepReads,
    StepSaid, Verdict, ABSENT_PATH, ABSENT_ROW, BAD_KEY, BAD_SHAPE, GAP, LEFT_OUT, RETRY, SPARSE_HOLE, THREW, UNKNOWN,
};

use crate::num::{ix, ix64, len64};
use crate::trace::Trace;

use super::copy::{both_hold, follow, Copy};
use super::draws::{field, Draw, How, Writers};
use super::Seen;

/// A call that runs on the leader, as the run reckons it.
#[derive(Debug)]
struct Running {
    ask: Ask,
    up: bool,
    ended: bool,
}

fn id(a: &Ask) -> CallId {
    (a.session, a.link_ask)
}

/// How a refusal by `code` is counted: `first`, of a first send, or of an
/// ask sent again.
fn refusal(code: u8, first: bool) -> &'static str {
    match (code, first) {
        (ABSENT_ROW, true) => "absent-row, first sent",
        (ABSENT_ROW, false) => "absent-row, sent again and logged",
        (ABSENT_PATH, true) => "a missing parent, first sent",
        (ABSENT_PATH, false) => "a missing parent, sent again and logged",
        (BAD_SHAPE, true) => "a bad shape, first sent",
        (BAD_SHAPE, false) => "a bad shape, sent again and logged",
        (BAD_KEY, true) => "a step __proto__, first sent",
        (BAD_KEY, false) => "a step __proto__, sent again and logged",
        (SPARSE_HOLE, true) => "a remove that would leave a hole, first sent",
        (SPARSE_HOLE, false) => "a remove that would leave a hole, sent again and logged",
        (LEFT_OUT, true) => "a step by an inherited name, left out",
        _ => panic!("no refusal {code} is drawn, first sent or logged"),
    }
}

/// One seed's run.
#[derive(Debug)]
pub struct Run<'a> {
    d: Draw,
    how: How,
    seen: &'a mut Seen,
    /// The hash of what the kernel gave.
    t: Trace,
    w: Writers,
    c: [Copy; 2],
    lead: Option<u32>,
    term: u64,
    commit: u64,
    clock: u64,
    /// The calls that run on the leader, in the order taken.
    calls: Vec<Running>,
    /// The asks refused `retry` when last judged.
    refused: Vec<CallId>,
    /// A copy takes in one of this many steps, and in one of this many a
    /// copy crashes: each run draws its own.
    takes: u64,
    crashes: u64,
    /// The seed and the step, for a failure's text.
    pub at: String,
}

impl Run<'_> {
    /// Some copies' rows have a listener from the start.
    pub fn new<'a>(seed: u64, how: How, seen: &'a mut Seen) -> Run<'a> {
        // Times an odd number that is not the draw's own step, so each
        // seed's stream is its own.
        let mut d = Draw::new(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mut c = [Copy::new(0, Vec::new()), Copy::new(1, Vec::new())];
        for c in &mut c {
            c.listen(d.one_in(2));
        }
        Run {
            takes: 2 + d.below(10),
            crashes: 40 * (1 + d.below(4)),
            d,
            how,
            seen,
            t: Trace::new(),
            w: Writers::new(how),
            c,
            lead: None,
            term: 0,
            commit: 0,
            clock: 0,
            calls: Vec::new(),
            refused: Vec::new(),
            at: String::new(),
        }
    }

    pub fn step(&mut self) {
        match (self.lead, self.d.below(100)) {
            _ if self.d.one_in(self.crashes) => {
                let n = self.d.either();
                self.restarts(n);
            }
            (Some(l), 0..=39) => {
                self.judge(l);
            }
            (Some(l), 40..=57) => self.seal(l),
            (Some(l), 58..=71) => {
                let own = follow(&mut self.c, l, true);
                self.seen.saw("a cut of the copy's own entries", own);
            }
            (Some(_), 72..=91) => self.commits(),
            (Some(_), _) if !self.d.one_in(self.how.stays) => self.commits(),
            _ => self.leads(),
        }
        if self.how.steps && self.d.one_in(2) {
            // Most often at the leader.
            let n = match self.lead {
                Some(l) if !self.d.one_in(4) => l,
                _ => self.d.either(),
            };
            self.asks(n);
        }
        for n in 0..2 {
            if self.d.one_in(24) {
                let on = self.d.one_in(2);
                self.c[ix(n)].listen(on);
            }
            if self.d.one_in(self.takes) {
                self.take(n);
            }
            let keys = [self.w.key(&mut self.d), self.w.key(&mut self.d)];
            self.c[ix(n)].agrees(self.lead == Some(n), &self.at, self.seen, &mut self.t);
            self.c[ix(n)].counts(self.how.steps, &self.at);
            self.c[ix(n)].reads(&keys, &self.at, self.seen);
        }
    }

    /// The leader judges some asks in one step. Gives how many.
    fn judge(&mut self, l: u32) -> u64 {
        self.w.marks(&self.c[ix(l)].p.log_end());
        let n = 1 + self.d.below(self.how.most);
        let asks: Vec<Ask> = (0..n).map(|_| self.w.ask(&mut self.d)).collect();
        let at = format!("{}: {asks:?}", self.at);
        let (mut ko, mut po, mut each) = (Vec::new(), Vec::new(), Vec::new());
        let kj = self.c[ix(l)].k.judge(&asks, &mut ko);
        let mut pj = Vec::new();
        for a in &asks {
            let from = po.len();
            pj.push(self.c[ix(l)].p.judge(a, &mut po));
            each.push(po[from..].to_vec());
        }
        assert_eq!(kj, pj, "the judgements, {at}");
        assert_eq!(ko, po, "the answers given at once, {at}");
        self.gave(&(&kj, &ko));
        self.seen.saw("a step of several asks", n > 1);
        self.seen.add("a repeat answered skipped", ko.iter().filter(|o| o.answer.skipped).count());
        for ((a, j), out) in asks.iter().zip(&kj).zip(&each) {
            self.judged(a, j, out);
        }
        // The key of each record that sets a field one step deep.
        let logged = asks.iter().zip(&kj).filter(|(_, j)| j.logged());
        let sets: Vec<Option<&Key>> = logged
            .map(|(a, j)| match (&a.body, j.verdict) {
                (AskBody::Write(Change { key, path, kind: ChangeKind::Set(_), .. }), Verdict::Taken(_)) => {
                    (path.len() == 1).then_some(key)
                }
                _ => None,
            })
            .collect();
        let after = sets.windows(2).filter(|w| w[0].is_some() && w[0] == w[1]).count();
        self.seen.add("a field set right after one on its row", after);
        len64(&asks)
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
            Verdict::Refused(code) => {
                assert!(code != LEFT_OUT || codes == [LEFT_OUT], "left out goes at once, {}: {a:?}", self.at);
                refusal(code, first)
            }
            Verdict::Repeat if a.body.is_call() && out.is_empty() => "a copy of a call that waits",
            Verdict::Repeat if a.body.is_call() => "a copy of a call told at once",
            Verdict::Repeat => "a copy of a write",
            Verdict::Call => "a call taken",
            Verdict::Retry => {
                assert_eq!(codes, [RETRY], "retry goes at once, {}: {a:?}", self.at);
                "a write refused retry"
            }
            v => panic!("an ask judged {v:?}, {}: {a:?}", self.at),
        };
        self.seen.add(kind, 1);
        if let (AskBody::Write(c), Verdict::Taken(v)) = (&a.body, j.verdict) {
            self.w.versions.insert(c.key.clone(), v);
        }
        // A write past the stream check is refused `retry` when a call of
        // its stream to its partition runs and has not ended, and never else.
        let retry = j.verdict == Verdict::Retry;
        if !matches!(j.verdict, Verdict::Repeat | Verdict::Gap) {
            let part = |a: &Ask| a.body.key().partition.clone();
            let mut live = self.calls.iter().filter(|r| !r.ended && r.ask.stream == a.stream);
            let behind = live.any(|r| part(&r.ask) == part(a));
            let call = a.body.is_call();
            self.seen.saw("a call taken behind its writer's live call", call && behind);
            assert_eq!(
                retry,
                behind && !call,
                "retry for a write behind a live call and only there, {}: {a:?}",
                self.at
            );
        }
        match self.refused.iter().position(|r| *r == id(a)) {
            Some(_) if retry => self.seen.add("a copy of a write refused retry, refused again", 1),
            Some(i) => {
                self.refused.remove(i);
                let taken = matches!(j.verdict, Verdict::Taken(_) | Verdict::Call);
                self.seen.saw("a write refused retry, then taken", taken);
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
    fn seal(&mut self, l: u32) {
        self.clock = (self.clock + self.d.below(12)).saturating_sub(4);
        let last =
            self.c[ix(l)].p.log_end().into_iter().find_map(|i| if let EndItem::Time(t) = i { Some(t) } else { None });
        let (kb, pb) = (self.c[ix(l)].k.batch(self.clock), self.c[ix(l)].p.seal(self.clock));
        assert!(kb == pb, "the batch, byte for byte, {}: {kb:?}, the plain model's {pb:?}", self.at);
        self.t.bytes(kb.as_deref().unwrap_or_default());
        if kb.is_none() {
            return;
        }
        self.seen.saw("a seal given a clock below the last writer time", last > Some(self.clock));
        let more = if self.d.one_in(3) { self.judge(l) } else { 0 };
        if !self.d.one_in(5) {
            let index = self.c[ix(l)].p.append();
            self.c[ix(l)].k.appended(index, self.term);
            self.seen.add("an ask judged between a seal and its append", more);
            return;
        }
        self.seen.add("an ask judged between a seal and its drop", more);
        let target = self.d.one_in(2).then(|| 1 - l);
        self.seen.add(if target.is_some() { "a drop naming a target" } else { "a drop naming no leader" }, 1);
        let mut ko = Vec::new();
        let tail = self.c[ix(l)].p.tail();
        self.c[ix(l)].k.dropped(target, &tail, &mut ko);
        let po = self.c[ix(l)].p.dropped(target);
        let own = self.answers(&ko, &po, true, "a drop");
        self.seen.add("a running call answered unknown at a drop", own.len());
        self.seen.add("an ended call answered unknown at a drop", own.iter().filter(|r| r.ended).count());
        let copies = ko.iter().filter(|o| o.answer.code == UNKNOWN).count() - own.len();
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
        self.gave(&ko);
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

    /// What both logs hold commits, up to an entry of the leader's term.
    /// Each copy is told, then applies part or all of it.
    fn commits(&mut self) {
        self.commit = self.commit.max(both_hold(&self.c, self.term));
        for n in 0..2 {
            self.told(n, self.commit);
        }
    }

    /// Copy `n` is told the commit index `commit`, unless it knew it, and
    /// applies part or all of what it has not.
    fn told(&mut self, n: u32, commit: u64) {
        let c = &mut self.c[ix(n)];
        let (mut ko, mut po) = (Vec::new(), Vec::new());
        if commit > c.p.commit {
            c.k.committed(commit, &mut ko);
            po = c.p.committed(commit);
        }
        let own = self.answers(&ko, &po, false, "a commit");
        assert!(own.iter().all(|r| r.ended), "a call answered at a commit had ended, {}", self.at);
        self.seen.add("a call answered at a commit", own.len());
        self.seen.saw("a commit that answered two calls", own.len() > 1);
        let c = &mut self.c[ix(n)];
        let upto = c.p.applied() + self.d.below(commit - c.p.applied() + 1);
        let due: Vec<LogEntry> = c.p.tail().into_iter().filter(|e| e.index <= upto).collect();
        let records = due.iter().any(|e| !e.data.is_empty());
        for e in &due {
            c.k.apply(e);
            c.p.apply(e);
        }
        let behind = c.p.last() > upto || c.k.open().1 > 0;
        self.seen.saw("an apply behind the asks judged", self.lead == Some(n) && records && behind);
        self.seen.saw("an apply behind the commit after a restart", c.restarted && records && upto < commit);
    }

    /// Copy `n`'s server crashes and comes back. Its memory goes, and with
    /// it every answer it owed and the calls it ran, told to nobody. A new
    /// copy is made from what the disk held: the log, and a commit index,
    /// which may be older than the last one the copy was told.
    fn restarts(&mut self, n: u32) {
        self.c[ix(n)].counted(self.seen);
        if self.lead == Some(n) {
            self.lead = None;
            self.calls.clear();
            self.seen.add("a restart of the leader", 1);
        } else {
            self.seen.add("a restart of a copy that follows", 1);
        }
        self.c[ix(n)] = Copy::new(n, core::mem::take(&mut self.c[ix(n)].p.log));
        self.c[ix(n)].listen(self.d.one_in(2));
        let known = if self.d.one_in(2) { self.commit } else { self.d.below(self.commit + 1) };
        self.told(n, known);
        let applied = self.c[ix(n)].p.applied();
        self.seen.saw("a restart that applied records again", !self.c[ix(n)].p.rows().is_empty());
        self.seen.saw("a restart that applied less than was committed", applied < self.commit);
    }

    /// The leader loses; then either copy gains, or none does yet.
    fn leads(&mut self) {
        if let Some(l) = self.lead.take() {
            let mut ko = Vec::new();
            self.c[ix(l)].k.lost(&mut ko);
            let po = self.c[ix(l)].p.lost();
            let own = self.answers(&ko, &po, true, "a loss");
            assert!(self.calls.is_empty(), "each running call answers at a loss, {}", self.at);
            assert!(ko.iter().all(|o| o.answer.code == UNKNOWN), "a loss answers unknown, {}", self.at);
            self.seen.saw("a loss with answers waiting", !ko.is_empty());
            self.seen.add("a running call answered unknown at a loss", own.len());
            self.seen.add("an ended call answered unknown at a loss", own.iter().filter(|r| r.ended).count());
            if self.d.one_in(4) {
                return;
            }
        }
        self.term += 1;
        let n = self.d.either();
        let c = &mut self.c[ix(n)];
        let tail = c.p.tail();
        c.k.gained(self.term, &tail);
        c.p.gained(self.term);
        let records = tail.iter().any(|e| !e.data.is_empty());
        self.seen.saw("a gain with records to fold", records);
        self.seen.saw("a gain of a copy that led before", !c.led.is_empty());
        self.seen.saw("a gain of a copy that restarted, with records to fold", c.restarted && records);
        c.led.push(self.term);
        self.lead = Some(n);
    }

    /// Copy `n` takes: a leader hands up each call taken since its last
    /// take that still runs, in the order taken; another copy none.
    fn take(&mut self, n: u32) {
        let c = &mut self.c[ix(n)];
        let up = c.take(&self.at, self.seen, &mut self.t);
        let mut want = Vec::new();
        if self.lead == Some(n) {
            for r in self.calls.iter_mut().filter(|r| !r.up) {
                r.up = true;
                want.push((r.ask.clone(), self.term));
            }
        }
        assert_eq!(up, want, "the calls a take hands up, {}, copy {n}", self.at);
        self.seen.add("a call handed up", up.len());
        c.up.extend(up.iter().map(|(a, _)| id(a)));
    }

    /// Copy `n`'s stand-in asks one question of a step, of a call it runs or
    /// of one no copy took: up to three drawn writes, then a look or the end,
    /// now and then behind the question before it, whichever step's that was.
    fn asks(&mut self, n: u32) {
        let leads = self.lead == Some(n);
        let (d, c) = (&mut self.d, &mut self.c[ix(n)]);
        let stray = c.up.is_empty() || d.one_in(8);
        let pick = (!stray).then(|| ix64(d.below(len64(&c.up))));
        // No writer has session 77.
        let call = pick.map_or((77, 0), |i| c.up[i]);
        let run = self.calls.iter().position(|r| leads && !r.ended && id(&r.ask) == call);
        let partition = run.map_or(b"a".to_vec(), |i| self.calls[i].ask.body.key().partition.clone());
        let ends = match d.below(10) {
            0..=5 => None,
            6..=8 => Some(Ends::With(field(d, 1))),
            _ => Some(Ends::Threw),
        };
        let most = if ends == Some(Ends::Threw) { 1 } else { 4 };
        let mut changes: Vec<Change> = (0..d.below(most)).map(|_| self.w.change(d)).collect();
        changes.iter_mut().for_each(|c| c.key.partition.clone_from(&partition));
        let reads = match d.below(3) {
            _ if ends.is_some() => StepReads::None,
            0 => StepReads::None,
            1 => StepReads::Row(Key { partition, ..self.w.key(d) }),
            _ => StepReads::Partition(partition),
        };
        let q = StepAsk { call, first: d.one_in(2), behind: d.one_in(6), changes, reads, ends };
        let at = format!("{}, copy {n}: {q:?}", self.at);
        let (mut ko, mut po) = (Vec::new(), Vec::new());
        let (said, (plain, _)) = (c.k.ask(&q, &mut ko), c.p.step(&q, &mut po));
        assert_eq!(said, plain, "what is said, {at}");
        assert_eq!(ko, po, "the answers given at once, {at}");
        // The stand-in lets an ended call go. One time in six it keeps it, so
        // that a later question names a call that ended.
        let ended = q.ends.is_some() && matches!(said, StepSaid::Stands(_));
        if let Some(i) = pick.filter(|_| (ended || said == StepSaid::Late) && !d.one_in(6)) {
            c.up.remove(i);
        }
        self.gave(&(&said, &ko));
        self.seen.add(
            match (&said, run) {
                (StepSaid::Skipped, _) => "a question let go behind one that did not stand",
                (StepSaid::Late, None) if !leads => "a late question on a copy that does not lead",
                (StepSaid::Late, None) if stray => "a late question of a call no copy took",
                (StepSaid::Late, None) => "a late question of a call that ended",
                (StepSaid::Refused { .. }, Some(_)) => "a step's write refused",
                (StepSaid::Clash, Some(_)) => "a clash",
                (StepSaid::Stands(_), Some(_)) if !ended => "a look that stood",
                (StepSaid::Stands(_), Some(_)) if q.changes.is_empty() => "a step's end with no write",
                (StepSaid::Stands(_), Some(_)) => "a step's end with writes",
                (said, run) => panic!("{said:?} to a step of {run:?}, {at}"),
            },
            1,
        );
        let Some(i) = run.filter(|_| ended) else { return assert!(ko.is_empty(), "no answer but at an end, {at}") };
        self.w.knows(&self.c[ix(n)].p.log_end(), &q.changes);
        // The call's own answer goes once the log end it was judged on has
        // committed.
        self.calls[i].ended = true;
        if let [o] = &ko[..] {
            assert_eq!((o.answer.session, o.answer.link_ask), call, "the call's own, {at}");
            self.call_answer(o, false);
            self.calls.remove(i);
            self.seen.add("a call answered at its end", 1);
        }
    }

    /// The seed's end: what the copies counted. Gives the run's hash.
    pub fn ends(self) -> u64 {
        for c in &self.c {
            c.counted(self.seen);
        }
        self.t.value()
    }

    /// Hashes what the kernel gave, in its order, by its debug text.
    fn gave(&mut self, what: &dyn Debug) {
        self.t.bytes(format!("{what:?}").as_bytes());
    }
}
