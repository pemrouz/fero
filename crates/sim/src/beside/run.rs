//! One seed's run: the steps drawn, given to both copies of the group, and
//! what the run holds of them itself.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Debug;

use crate::lead::{
    AnswerOut, Ask, AskBody, CallId, Change, ChangeKind, EndItem, HandIn, HandOutcome, Judged, Key, LogEntry, Path,
    Verdict, ABSENT_ROW, BAD_KEY, BAD_SHAPE, GAP, LEFT_OUT, RETRY, SPARSE_HOLE, THREW, UNKNOWN,
};

use crate::num::{ix, ix64, len64};
use crate::trace::Trace;

use super::copy::Copy;
use super::draws::{small, Draw, How, Writers};
use super::{Seen, With};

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
    with: With,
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
    pub fn new(seed: u64, how: How, with: With, seen: &mut Seen) -> Run<'_> {
        // Times an odd number that is not the draw's own step, so each
        // seed's stream is its own.
        let mut d = Draw::new(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mut c = [Copy::new(0, with, Vec::new()), Copy::new(1, with, Vec::new())];
        for c in &mut c {
            c.listen(d.one_in(2));
        }
        Run {
            takes: 2 + d.below(10),
            crashes: 40 * (1 + d.below(4)),
            d,
            how,
            with,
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
            (Some(l), 58..=71) => self.follow(l),
            (Some(l), 72..=91) => self.commits(l),
            (Some(l), _) if !self.d.one_in(self.how.stays) => self.commits(l),
            _ => self.leads(),
        }
        if self.how.hands && self.d.one_in(2) {
            // Most often at the leader.
            let n = match self.lead {
                Some(l) if !self.d.one_in(4) => l,
                _ => self.d.either(),
            };
            self.hand(n);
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
        let kj = self.c[ix(l)].k.judge_all(&asks, &mut ko);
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
            assert_eq!(
                retry,
                behind && !self.with.control,
                "retry behind a live call and only there, {}: {a:?}",
                self.at
            );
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
        let session = self.c[ix(l)].hand_session();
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

    /// The follower takes the leader's log, cut first where its own differs.
    fn follow(&mut self, l: u32) {
        let from = self.shared();
        let more = self.c[ix(l)].p.log[ix64(from)..].to_vec();
        let f = &mut self.c[ix(1 - l)];
        if let Some(e) = f.p.log.get(ix64(from)) {
            f.k.cut(e.index);
            let own = f.p.log[ix64(from)..].iter().any(|e| f.led.contains(&e.term) && !e.data.is_empty());
            self.seen.saw("a cut of the copy's own entries", own);
            f.p.log.truncate(ix64(from));
        }
        f.p.log.extend(more);
    }

    /// How many entries both logs hold.
    fn shared(&self) -> u64 {
        let both = self.c[0].p.log.iter().zip(&self.c[1].p.log);
        both.map_while(|(a, b)| (a == b).then_some(a.index)).last().unwrap_or(0)
    }

    /// What both logs hold commits, up to an entry of the leader's term.
    /// Each copy is told, then applies part or all of it.
    fn commits(&mut self, l: u32) {
        let same = &self.c[ix(l)].p.log[..ix64(self.shared())];
        let top = same.iter().rev().find(|e| e.term == self.term).map_or(0, |e| e.index);
        self.commit = self.commit.max(top);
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
        self.c[ix(n)] = Copy::new(n, self.with, core::mem::take(&mut self.c[ix(n)].p.log));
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
            let session = self.c[ix(l)].hand_session();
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
        c.up.extend(up.iter().map(|(a, _)| (id(a), false)));
    }

    /// A turn of one of the calls copy `n`'s stand-in runs, or of a call no
    /// copy took: up to three writes and an outcome.
    fn hand(&mut self, n: u32) {
        let d = &mut self.d;
        let c = &mut self.c[ix(n)];
        let stray = c.up.is_empty() || d.one_in(8);
        let pick = (!stray).then(|| ix64(d.below(len64(&c.up))));
        // No writer has session 77.
        let call = pick.map_or((77, 0), |i| c.up[i].0);
        let changes: Vec<(u64, Change)> = (c.handed..c.handed + d.below(4)).map(|i| (i, self.w.change(d))).collect();
        c.handed += len64(&changes);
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
        self.gave(&(&kj, &ko));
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
                    let left_out = j.verdict == Verdict::Refused(LEFT_OUT);
                    assert!(now || !left_out, "left out goes at once, {at}");
                    if left_out {
                        "a handed-in write by an inherited name, left out"
                    } else if now {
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
