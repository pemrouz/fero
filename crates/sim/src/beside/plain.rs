//! The plain model of one copy of the group: a second, simple program that
//! decides the same things as the kernel another way, and shares no code with
//! it.
//!
//! It has a codec, a value tree and rows of its own (`record.rs`,
//! `tree.rs`, `state.rs`), and no places, no overlay and no judge's parts. It
//! folds the log in order: once up to what the copy applied, and once to the
//! log's end, with the batch sealed and the records taken since. On that log
//! end it judges the next ask, by the rules in their plain form.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use super::shapes::Numbers;
use crate::num::{ix, len64};
use crate::words::{
    slot_of, Answer, AnswerOut, Ask, AskBody, CallId, Change, ChangeKind, EndItem, Ends, Guard, Judged, Key, LogEntry,
    PathTally, RowRead, StepAsk, StepReads, StepRow, StepSaid, TableItem, Val, Verdict, Version, ABSENT_ROW, BAD_KEY,
    BAD_SHAPE, CONFLICT, DONE, GAP, LEFT_OUT, MOVED, NO_LEADER, RETRY, RULE, THREW, UNKNOWN,
};

use super::record::{write, Item, What};
use super::state::{Moved, Row, Said, State, Steps, Wrong, CALL_SAID};
use super::tree::{key_out, steps_of, tree_of, value_out, Tree};

/// The names a JavaScript value inherits from `Object.prototype`, but
/// `__proto__`: a path that holds one is left out (the kernel's DESIGN 3.6).
pub const INHERITED: &str = "constructor hasOwnProperty isPrototypeOf propertyIsEnumerable toLocaleString toString \
     valueOf __defineGetter__ __defineSetter__ __lookupGetter__ __lookupSetter__";

/// The offset of a group's first record (SHAPES 5.3 field 5).
const FIRST_OFFSET: u64 = 1;

/// A row as shown: its key's bytes, its version, its value's bytes.
pub type Shown = (Vec<u8>, Version, Vec<u8>);

/// A notice (SHAPES 10.6), its row named by its key.
#[derive(Debug, PartialEq)]
pub struct Told {
    pub key: Vec<u8>,
    pub version: Version,
    /// Whether its last record was a remove, of the row or of a field.
    pub remove: bool,
    pub gone: bool,
    pub same: bool,
    pub bytes: Option<Vec<u8>>,
    pub before: Option<Vec<u8>>,
}

/// What a take gives of the rows: its notices in order, or by key the rows
/// to read again, each as the take before left it.
#[derive(Debug, Default, PartialEq)]
pub struct Take {
    pub notices: Vec<Told>,
    pub again: Vec<(Vec<u8>, Option<RowRead>)>,
    /// How many records moved a row's version since the take before.
    pub records: u64,
    /// Whether the notices carry bytes.
    pub listened: bool,
}

/// The row of `key`'s bytes among `rows`, which are in order.
fn find(rows: &[Shown], key: &[u8]) -> Option<RowRead> {
    let i = rows.binary_search_by(|r| r.0[..].cmp(key)).ok()?;
    Some((rows[i].1, rows[i].2.clone()))
}

/// What a waiting answer rests on: the records taken since the last seal, the
/// batch sealed and not yet appended, or a log entry. Entry 0 is nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    Batch,
    Sealed,
    Entry(u64),
}

/// What an owed answer answers: a plain write's ask, or a call (a copy of
/// it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    Write,
    Call,
}

/// One call the copy took in this term: the answer it owes, what its run's
/// records rest on, and how its handler ended.
#[derive(Debug)]
struct Run {
    reply: AnswerOut,
    rests: Vec<Rest>,
    ended: Option<(u8, Option<Val>)>,
    /// The call's stream, and the partition it is on.
    stream: u64,
    on: Vec<u8>,
    /// Whether its slot has changed since its step's first look; none before
    /// a look (spec/STEPS.md 1, "The watch").
    moved: Option<bool>,
}

/// The row of a checked write as a look finds it (spec/RULES.md 3), and as
/// the write leaves it.
pub type Pair = (Option<Tree>, Option<Tree>);

/// A question's log end, its records and the rows it reads.
type Trial = (State, Vec<Item>, Vec<StepRow>);

/// A step's question tried on the log end `end`: the log end with its writes
/// on it, their records, and the rows it reads there; or which write was
/// refused, and its code.
pub fn tried(end: &State, q: &StepAsk) -> Result<Trial, (u32, u8)> {
    let (mut on, mut made) = (end.clone(), Vec::new());
    for (i, c) in (0..).zip(&q.changes) {
        let (key, slot) = (steps_of(&c.key), slot_of(&c.key.partition));
        let seq = on.seqs[ix(slot)] + 1;
        let (said, what) = outcome(c, plan(on.rows.get(&key), c, Version { epoch: 0, seq }));
        if said.code != DONE {
            return Err((i, said.code));
        }
        let it = Item { seq, numbers: Numbers { stream: 0, number: seq, floor: seq }, key, what };
        on.fold(&it, 0);
        made.push(it);
    }
    let rows = on.rows.iter().filter(|(k, _)| match &q.reads {
        StepReads::None => false,
        StepReads::Row(key) => **k == steps_of(key),
        StepReads::Partition(p) => k[0] == *p && k.len() > 1,
    });
    let own = |k: &Steps| made.iter().any(|it: &Item| it.key == *k && matches!(it.what, What::Change { .. }));
    let rows = rows
        .filter_map(|(k, r)| Some((key_out(k), (!own(k)).then_some(r.version), value_out(r.value.as_ref()?))))
        .collect();
    Ok((on, made, rows))
}

/// Tries the checked write `a` on `on`, as it is judged there: its number
/// first, then its own condition. `on` keeps what lands. None of one that
/// changes nothing.
pub fn try_one(on: &mut State, a: &Ask) -> Option<Pair> {
    let AskBody::Write(c) = &a.body else { unreachable!("a write alone is checked") };
    let (key, slot) = (steps_of(&c.key), slot_of(&c.key.partition));
    let row = |on: &State| on.rows.get(&key).and_then(|r| r.value.clone());
    let (now, seq) = (row(on), on.seqs[ix(slot)] + 1);
    let mark = on.lines.get(&(slot, a.stream)).map_or(0, |l| l.mark);
    let what = outcome(c, plan(on.rows.get(&key), c, Version { epoch: 0, seq })).1;
    if a.number <= mark || a.before > mark || !matches!(what, What::Change { .. }) {
        return None;
    }
    let numbers = Numbers { stream: a.stream, number: a.number, floor: a.floor };
    on.fold(&Item { seq, numbers, key: key.clone(), what }, 0);
    Some((now, row(on)))
}

#[derive(Debug)]
pub struct Plain {
    /// The term it leads in.
    term: Option<u64>,
    /// The log the copy holds, from entry 1.
    pub log: Vec<LogEntry>,
    /// The commit index it was told.
    pub commit: u64,
    /// The index it applied, and what the log says up to there.
    applied: u64,
    state: State,
    /// What the whole log says, the batch sealed and `items` with it: kept
    /// on a leader until one of the three changes other than at its end.
    end: Option<State>,
    /// The records taken since the last seal.
    items: Vec<Item>,
    /// The batch it sealed and has not appended or lost.
    sealed: Option<Vec<u8>>,
    /// The time this term's asks are judged at, 0 before its first seal.
    judged_at: u64,
    /// The answers it owes, what each rests on, and what each answers.
    waits: Vec<(Rest, For, AnswerOut)>,
    /// The calls it took in this term.
    runs: BTreeMap<CallId, Run>,
    /// How many batches it had dropped.
    drops: u64,
    /// What the copy counted, as the kernel's tally does.
    pub counts: PathTally,
    /// The applied index and the rows at the last take.
    pub taken: (u64, Vec<Shown>),
    /// Each row whose version moved since, in the order of its first record,
    /// as its last one left it, and how many records there were.
    moved: Vec<Moved>,
    records: u64,
    /// Whether something listened when the last take ended, whether it does
    /// now, and whether at some moment since that take nothing did.
    listened: bool,
    listens: bool,
    unheard: bool,
    /// Whether the last question of a step stood.
    stood: bool,
    /// The mistake planted, if one is.
    pub wrong: Option<Wrong>,
}

/// What the rules make of a write whose key stands as `row` at the log end,
/// if its record would take the version `at`.
fn plan(row: Option<&Row>, c: &Change, at: Version) -> Verdict {
    let version = row.map_or(Version::default(), |r| r.version);
    let value = row.and_then(|r| r.value.as_ref());
    let remove = matches!(c.kind, ChangeKind::Remove);
    // From the path alone, before the row is read (`shape-rule.2`).
    if c.path.iter().any(|s| s == b"__proto__") {
        return Verdict::Refused(BAD_KEY);
    }
    if c.path.iter().any(|s| INHERITED.split(' ').any(|name| name.as_bytes() == s)) {
        return Verdict::Refused(LEFT_OUT);
    }
    // `shape-rule.3`, then `shape-rule.2`'s kinds.
    if let Some(t) = value.filter(|_| !c.path.is_empty()) {
        if !remove && t.below_bytes(&c.path) {
            return Verdict::Refused(BAD_SHAPE);
        }
        if let Some(code) = t.shape(&c.path, remove) {
            return Verdict::Refused(code);
        }
    }
    if value.is_none() && !c.path.is_empty() && !remove {
        return Verdict::Refused(ABSENT_ROW);
    }
    match c.guard {
        Guard::Version(g) if g != version => Verdict::Conflict(version),
        _ if value.is_none() && remove => Verdict::Nothing(version),
        _ => Verdict::Taken(at),
    }
}

/// What a judged write is told, and what its record says if it has one.
fn outcome(c: &Change, v: Verdict) -> (Said, What) {
    let refused = |code| (Said { code, ..Said::default() }, What::Refused(code));
    match v {
        Verdict::Taken(at) => {
            let value = if let ChangeKind::Set(v) = &c.kind { Some(tree_of(v)) } else { None };
            (Said { version: Some(at), ..Said::default() }, What::Change { path: c.path.clone(), value })
        }
        Verdict::Nothing(at) => (Said { version: Some(at), ..Said::default() }, What::Nothing),
        Verdict::Conflict(now) => {
            let (said, what) = refused(CONFLICT);
            (Said { current: Some(now), ..said }, what)
        }
        Verdict::Refused(code) => refused(code),
        v => unreachable!("no write past its stream is {v:?}"),
    }
}

/// The answer `s` for endpoint `to`, to `link_ask` of `session` at `origin`.
fn answer(to: u32, origin: u32, (session, link_ask, copy): (u64, u64, u32), s: Said) -> AnswerOut {
    let Said { code, version, current, skipped } = s;
    let answer =
        Answer { origin, session, link_ask, copy, code, version, current, skipped, leader: None, result: None };
    AnswerOut { to, answer }
}

fn reply(a: &Ask, s: Said) -> AnswerOut {
    answer(a.reply, a.origin, (a.session, a.link_ask, a.copy), s)
}

fn code(code: u8) -> Said {
    Said { code, ..Said::default() }
}

/// The answer to a write that waits for its check on a copy that leads no
/// more.
pub fn no_leader(a: &Ask) -> AnswerOut {
    reply(a, code(NO_LEADER))
}

/// The same answer, with `code` and nothing else but a `leader`.
fn instead(o: &AnswerOut, code: u8, leader: Option<u32>) -> AnswerOut {
    let (version, current, skipped, result) = (None, None, false, None);
    AnswerOut { to: o.to, answer: Answer { code, version, current, skipped, leader, result, ..o.answer } }
}

impl Plain {
    /// A copy that applied nothing of the log it holds.
    pub fn new(log: Vec<LogEntry>) -> Plain {
        Plain {
            term: None,
            log,
            commit: 0,
            applied: 0,
            state: State::default(),
            end: None,
            items: Vec::new(),
            sealed: None,
            judged_at: 0,
            waits: Vec::new(),
            runs: BTreeMap::new(),
            drops: 0,
            counts: PathTally::default(),
            taken: (0, Vec::new()),
            moved: Vec::new(),
            records: 0,
            listened: false,
            listens: false,
            unheard: true,
            stood: false,
            wrong: None,
        }
    }

    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// The last index of its log.
    pub fn last(&self) -> u64 {
        len64(&self.log)
    }

    /// The log past the applied index.
    pub fn tail(&self) -> Vec<LogEntry> {
        self.log.iter().filter(|e| e.index > self.applied).cloned().collect()
    }

    /// The log end the next ask is judged on.
    fn end(&mut self) -> &State {
        let end = self.end.take().unwrap_or_else(|| {
            let mut s = self.state.clone();
            for e in self.log.iter().filter(|e| e.index > self.applied) {
                s.entry(e.index, &e.data);
            }
            if let Some(data) = &self.sealed {
                s.entry(self.last() + 1, data);
            }
            for it in &self.items {
                s.fold(it, 0);
            }
            s
        });
        self.end.insert(end)
    }

    /// What an answer read off the whole log end rests on: its last record.
    fn rest(&self) -> Rest {
        if !self.items.is_empty() {
            return Rest::Batch;
        }
        if self.sealed.is_some() {
            return Rest::Sealed;
        }
        Rest::Entry(self.log.iter().rfind(|e| !e.data.is_empty()).map_or(0, |e| e.index))
    }

    /// What an answer kept for entry `index` rests on, 0 for the open batch.
    fn rest_of(&self, index: u64) -> Rest {
        match index {
            0 => Rest::Batch,
            i if i > self.last() => Rest::Sealed,
            i => Rest::Entry(i),
        }
    }

    /// Whatever rested on `from` rests on `to`.
    fn moves(&mut self, from: Rest, to: Rest) {
        let runs = self.runs.values_mut().flat_map(|r| &mut r.rests);
        for r in self.waits.iter_mut().map(|(r, _, _)| r).chain(runs).filter(|r| **r == from) {
            *r = to;
        }
    }

    /// An answer goes now if what it rests on has committed. Whether it
    /// waits.
    fn owe(&mut self, rest: Rest, what: For, o: AnswerOut, out: &mut Vec<AnswerOut>) -> bool {
        let waits = !matches!(rest, Rest::Entry(i) if i <= self.commit);
        if waits {
            self.waits.push((rest, what, o));
        } else {
            out.push(o);
        }
        waits
    }

    /// Takes a record into the open batch.
    fn log_item(&mut self, seq: u64, numbers: Numbers, key: Steps, what: What) {
        let it = Item { seq, numbers, key, what };
        let (end, slot) = (self.end.as_mut().expect("a record is judged on a log end"), slot_of(&it.key[0]));
        let new = !end.rows.contains_key(&it.key);
        if end.fold(&it, 0).is_some() && !(new && self.wrong == Some(Wrong::NewRow)) {
            self.runs.values_mut().filter(|r| slot_of(&r.on) == slot).for_each(|r| r.moved = r.moved.and(Some(true)));
        }
        self.items.push(it);
    }

    /// Judges a write past its stream, and counts it.
    fn decide(&mut self, key: &Steps, c: &Change, at: Version) -> Verdict {
        let applied = self.state.version(key);
        let row = self.end().rows.get(key);
        let (v, end) = (plan(row, c, at), row.map(|r| r.version));
        // Refused for a name of its path, before its row is looked at.
        if matches!(v, Verdict::Refused(BAD_KEY | LEFT_OUT)) {
            return v;
        }
        let n = &mut self.counts;
        n.end_differs += u64::from(applied.is_some() && end != applied);
        n.overlay_only += u64::from(applied.is_none() && end.is_some());
        n.absent += u64::from(v == Verdict::Refused(ABSENT_ROW));
        n.conflicts += u64::from(matches!(v, Verdict::Conflict(_)));
        n.nothing += u64::from(matches!(v, Verdict::Nothing(_)));
        let none = Version::default();
        let passed = matches!(v, Verdict::Taken(_) | Verdict::Nothing(_));
        n.never_written += u64::from(passed && c.guard == Guard::Version(none) && end.unwrap_or(none) == none);
        v
    }

    /// A look at checked writes (spec/RULES.md 3), each tried on what the one
    /// before it leaves, up to the first that changes nothing.
    pub fn look<'a>(&mut self, asks: impl Iterator<Item = &'a Ask>) -> Vec<Pair> {
        let mut on = if self.wrong == Some(Wrong::Applied) { self.state.clone() } else { self.end().clone() };
        asks.map_while(|a| if self.behind(a) { None } else { try_one(&mut on, a) }).collect()
    }

    /// What tells a slot's log end from every other it has had in the term.
    pub fn stamp(&mut self, slot: u32) -> (u64, u64) {
        (self.end().seqs[ix(slot)], self.drops)
    }

    /// Refuses the write `a` by the app's check.
    pub fn refuse(&mut self, a: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        if let Some(said) = self.early(a, out) {
            return said;
        }
        let (rest, said, verdict) = (self.rest(), reply(a, code(RULE)), Verdict::Refused(RULE));
        let (key, number) = (steps_of(a.body.key()), a.number);
        let slot = slot_of(&key[0]);
        if a.copy == 0 {
            let rest = if self.wrong == Some(Wrong::Soon) { Rest::Entry(0) } else { rest };
            self.owe(rest, For::Write, said, out);
            let mark = self.end().lines.get(&(slot, a.stream)).map_or(0, |l| l.mark);
            return Judged { verdict, stamped: None, mark };
        }
        let seq = self.end().seqs[ix(slot)] + 1;
        self.owe(Rest::Batch, For::Write, said, out);
        self.log_item(seq, Numbers { stream: a.stream, number, floor: a.floor }, key, What::Refused(RULE));
        Judged { verdict, stamped: Some(Version { epoch: 0, seq }), mark: number }
    }

    /// How many records the log end holds.
    pub fn records(&mut self) -> u64 {
        self.end().records
    }

    /// What is said of an ask before it is judged: a repeat, a
    /// gap, a write behind its writer's live call.
    fn early(&mut self, a: &Ask, out: &mut Vec<AnswerOut>) -> Option<Judged> {
        let (k, number) = (a.body.key(), a.number);
        let line = self.end().lines.get(&(slot_of(&k.partition), a.stream));
        let mark = line.map_or(0, |l| l.mark);
        let kept = line.and_then(|l| l.said.get(&number)).copied();
        let bare = |verdict| Some(Judged { verdict, stamped: None, mark });
        // Asked again: answered from what the log says, never judged again.
        if number <= mark && self.wrong != Some(Wrong::Twice) {
            let what = if a.body.is_call() { For::Call } else { For::Write };
            let (said, rest) = kept.map_or((CALL_SAID, self.rest()), |(said, index)| (said, self.rest_of(index)));
            let waits = self.owe(rest, what, reply(a, said), out);
            self.counts.repeats += 1;
            self.counts.repeats_tail += u64::from(waits && kept.is_some());
            return bare(Verdict::Repeat);
        }
        // A number before it that the log does not hold yet.
        if a.before > mark {
            self.counts.gaps += 1;
            out.push(reply(a, code(GAP)));
            return bare(Verdict::Gap);
        }
        if self.behind(a) {
            out.push(reply(a, code(RETRY)));
            return bare(Verdict::Retry);
        }
        None
    }

    /// Whether `a` is a write, and the writer's own call to its partition
    /// still runs here (`stream-numbers.16`). A call is taken (V5-112).
    fn behind(&self, a: &Ask) -> bool {
        let live = |r: &Run| r.ended.is_none() && r.stream == a.stream && r.on == a.body.key().partition;
        !a.body.is_call() && self.runs.values().any(live)
    }

    /// Judges one ask. The answers that go at once go in `out`.
    pub fn judge(&mut self, a: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        if let Some(said) = self.early(a, out) {
            return said;
        }
        let (k, number) = (a.body.key(), a.number);
        let (key, slot) = (steps_of(k), slot_of(&k.partition));
        let end = self.end();
        let mark = end.lines.get(&(slot, a.stream)).map_or(0, |l| l.mark);
        let seq = end.seqs[ix(slot)] + 1;
        let (at, rest) = (Version { epoch: 0, seq }, self.rest());
        let bare = |verdict| Judged { verdict, stamped: None, mark };
        let what = if a.body.is_call() { For::Call } else { For::Write };
        let numbers = Numbers { stream: a.stream, number, floor: a.floor };
        let verdict = match &a.body {
            // Its number goes in a record with no change, and its answer
            // waits for its run.
            AskBody::Call(_) => {
                self.counts.calls_taken += 1;
                self.log_item(seq, numbers, key, What::Call);
                let (stream, on) = (a.stream, k.partition.clone());
                let run =
                    Run { reply: reply(a, CALL_SAID), rests: vec![Rest::Batch], ended: None, stream, on, moved: None };
                self.runs.insert((a.session, a.link_ask), run);
                Verdict::Call
            }
            AskBody::Write(c) => {
                let v = self.decide(&key, c, at);
                let (said, record) = outcome(c, v);
                // Told so at once, and never logged.
                if said.code == LEFT_OUT {
                    out.push(reply(a, said));
                    return bare(v);
                }
                // A first send's refusal stays out of the log.
                if said.code != DONE && a.copy == 0 {
                    self.owe(rest, what, reply(a, said), out);
                    return bare(v);
                }
                self.owe(Rest::Batch, what, reply(a, said), out);
                self.log_item(seq, numbers, key, record);
                v
            }
        };
        Judged { verdict, stamped: Some(at), mark: number }
    }

    /// One question of a step (spec/STEPS.md 1), and how many records the
    /// log end it was judged on holds. A look's writes are put back; an
    /// end's stay, and its call's answer rests on that log end.
    pub fn step(&mut self, q: &StepAsk, out: &mut Vec<AnswerOut>) -> (StepSaid, u64) {
        let before = self.end().records;
        let said = if q.behind && !self.stood && self.wrong != Some(Wrong::GoesOn) {
            StepSaid::Skipped
        } else {
            self.stepped(q, out)
        };
        self.stood = matches!(said, StepSaid::Stands(_));
        (said, before)
    }

    fn stepped(&mut self, q: &StepAsk, out: &mut Vec<AnswerOut>) -> StepSaid {
        let (wrong, end) = (self.wrong, self.end().clone());
        let Some(r) = self.runs.get_mut(&q.call).filter(|r| r.ended.is_none()) else { return StepSaid::Late };
        if q.first && wrong != Some(Wrong::Marked) {
            r.moved = None;
        }
        let checked = match wrong {
            Some(Wrong::Unchecked) => false,
            Some(Wrong::Refusal) => q.ends != Some(Ends::Threw),
            _ => true,
        };
        if checked && r.moved == Some(true) {
            return StepSaid::Clash;
        }
        r.moved = r.moved.or(Some(false));
        let (_, made, mut rows) = match tried(&end, q) {
            Ok(t) => t,
            Err((at, code)) => return StepSaid::Refused { at, code },
        };
        if wrong == Some(Wrong::Behind) {
            let bare = StepAsk { changes: Vec::new(), ..q.clone() };
            rows = tried(&end, &bare).map_or(Vec::new(), |t| t.2);
        }
        if q.ends.is_some() || wrong == Some(Wrong::Stay) {
            for it in made {
                self.log_item(it.seq, it.numbers, it.key, it.what);
            }
        }
        if let Some(outcome) = &q.ends {
            let rest = self.rest();
            let r = self.runs.get_mut(&q.call).expect("it runs");
            r.rests.push(rest);
            if wrong == Some(Wrong::Early) {
                r.rests.clear();
            }
            r.ended = match outcome {
                Ends::With(v) => Some((DONE, Some(v.clone()))),
                Ends::Threw => Some((THREW, None)),
            };
            out.extend(self.runs_due());
        }
        StepSaid::Stands(rows)
    }

    /// The answers of the calls whose handler ended and whose records all
    /// committed. They leave the table.
    fn runs_due(&mut self) -> Vec<AnswerOut> {
        let (mut out, commit) = (Vec::new(), self.commit);
        self.runs.retain(|_, r| {
            let done = r.rests.iter().all(|x| matches!(x, Rest::Entry(i) if *i <= commit));
            let Some((code, result)) = r.ended.clone().filter(|_| done) else { return true };
            let mut o = instead(&r.reply, code, None);
            o.answer.result = result;
            out.push(o);
            false
        });
        out
    }

    /// Seals the records taken since the last seal, stamped at the largest
    /// of `clock`, the log end's last time and the time asks were judged at.
    pub fn seal(&mut self, clock: u64) -> Option<Vec<u8>> {
        let term = self.term.expect("a copy that seals leads");
        assert!(self.sealed.is_none(), "plain: a batch sealed before the last was appended or dropped");
        let (records, time) = (self.end().records, self.end().time.max(clock).max(self.judged_at));
        self.judged_at = time;
        if self.items.is_empty() {
            return None;
        }
        let base = FIRST_OFFSET + records - len64(&self.items);
        self.sealed = Some(write(term, base, time, &self.items));
        self.items.clear();
        self.end = None;
        self.moves(Rest::Batch, Rest::Sealed);
        self.sealed.clone()
    }

    /// The batch sealed is the log's next entry. Gives its index.
    pub fn append(&mut self) -> u64 {
        let index = self.last() + 1;
        let data = self.sealed.take().expect("a sealed batch");
        self.log.push(LogEntry { index, term: self.term.expect("it leads"), data });
        self.moves(Rest::Sealed, Rest::Entry(index));
        index
    }

    /// Raft dropped the batch sealed, while a transfer to `target` ran if it
    /// names one (`writer-judging.11`): what rests on it, or on a record taken
    /// after it, is answered now. A plain write is refused `moved` or
    /// `no-leader`; a call is `unknown`.
    pub fn dropped(&mut self, target: Option<u32>) -> Vec<AnswerOut> {
        self.items.clear();
        self.sealed = None;
        self.end = None;
        self.drops += 1;
        let stays = |r: &Rest| matches!(r, Rest::Entry(_));
        let mut out = Vec::new();
        self.waits.retain(|(rest, what, o)| {
            if !stays(rest) {
                out.push(match what {
                    For::Write => instead(o, if target.is_some() { MOVED } else { NO_LEADER }, target),
                    For::Call => instead(o, UNKNOWN, None),
                });
            }
            stays(rest)
        });
        self.runs.retain(|_, r| {
            let keep = r.rests.iter().all(stays);
            if !keep {
                out.push(instead(&r.reply, UNKNOWN, None));
            }
            keep
        });
        // What it took back was at the log end each look read.
        if self.wrong != Some(Wrong::Dropped) {
            self.runs.values_mut().for_each(|r| r.moved = r.moved.and(Some(true)));
        }
        out
    }

    /// The commit index is `c`: what rests at or below it goes.
    pub fn committed(&mut self, c: u64) -> Vec<AnswerOut> {
        self.commit = c;
        let mut out = Vec::new();
        self.waits.retain(|(rest, _, o)| {
            let due = matches!(rest, Rest::Entry(i) if *i <= c);
            if due {
                out.push(o.clone());
            }
            !due
        });
        out.extend(self.runs_due());
        out
    }

    /// The copy leads in `term`: its log takes the term's empty entry.
    pub fn gained(&mut self, term: u64) {
        (self.term, self.judged_at) = (Some(term), 0);
        self.end = None;
        self.log.push(LogEntry { index: self.last() + 1, term, data: Vec::new() });
    }

    /// The copy no longer leads: every answer it owes is `unknown`, those of
    /// the calls it took included.
    pub fn lost(&mut self) -> Vec<AnswerOut> {
        self.term = None;
        self.sealed = None;
        self.end = None;
        self.items.clear();
        let waits = core::mem::take(&mut self.waits);
        let runs = core::mem::take(&mut self.runs);
        if self.wrong == Some(Wrong::Late) {
            let kept = |r: &Run| Run { reply: r.reply.clone(), rests: vec![], ended: None, on: r.on.clone(), ..*r };
            self.runs = runs.iter().map(|(id, r)| (*id, kept(r))).collect();
        }
        let owed = waits.iter().map(|(_, _, o)| o).chain(runs.values().map(|r| &r.reply));
        owed.map(|o| instead(o, UNKNOWN, None)).collect()
    }

    pub fn apply(&mut self, e: &LogEntry) {
        assert_eq!(e.index, self.applied + 1, "plain: entries are applied in order");
        self.applied = e.index;
        if e.data.is_empty() {
            return;
        }
        // A leader applies what it sealed itself from its judge's parts.
        self.counts.from_parts += u64::from(self.term == Some(e.term));
        self.counts.earlier_from_bytes += u64::from(self.term.is_some_and(|t| t != e.term));
        for m in self.state.entry(e.index, &e.data) {
            self.records += 1;
            match self.moved.iter_mut().find(|w| w.key == m.key) {
                Some(w) => *w = Moved { same: w.same && m.same, ..m },
                None => self.moved.push(m),
            }
        }
    }

    /// Something listens to the rows from now on, or nothing does. The
    /// notices switch at the next take.
    pub fn listen(&mut self, on: bool) {
        self.listens = on;
        self.unheard |= !on;
    }

    /// The take (SHAPES 10.3 kinds 7 and 8, 10.6; spec/SURFACE.md 5.15).
    pub fn take(&mut self) -> Take {
        let (now, moved) = (self.rows(), core::mem::take(&mut self.moved));
        let mut t = Take { records: core::mem::take(&mut self.records), listened: self.listened, ..Take::default() };
        for m in moved {
            let before = find(&self.taken.1, &m.key);
            if self.listens && self.unheard {
                t.again.push((m.key, before));
            } else if m.here || before.is_some() {
                // A row made and removed since the take before is told to
                // nobody.
                let changed = m.here && !m.same;
                t.notices.push(Told {
                    remove: m.remove,
                    gone: !m.here,
                    same: m.same,
                    version: m.version,
                    bytes: (self.listened && changed).then(|| find(&now, &m.key).expect("a row there").1),
                    before: self.listened.then(|| before.map_or(Vec::new(), |b| b.1)),
                    key: m.key,
                });
            }
        }
        t.again.sort();
        self.listened = self.listens;
        self.unheard = !self.listens;
        self.taken = (self.applied, now);
        t
    }

    /// A row as of the last take.
    pub fn read(&self, key: &Key) -> Option<RowRead> {
        find(&self.taken.1, &key_out(&steps_of(key)))
    }

    /// Whether a record moved this row's version since the last take.
    pub fn moved(&self, key: &Key) -> bool {
        let key = key_out(&steps_of(key));
        self.moved.iter().any(|m| m.key == key)
    }

    pub fn rows(&self) -> Vec<Shown> {
        self.state.shown()
    }

    pub fn table(&self) -> Vec<TableItem> {
        self.state.table()
    }

    /// The log end the leader judges its next ask on.
    pub fn log_end(&mut self) -> Vec<EndItem> {
        self.end();
        self.end.as_ref().expect("just built").end(&self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beside::shapes::read_batch;

    /// Writer 9's write `number`, on the row `k`. The rows "a", "c", "e", "g"
    /// and "i" share slot 0, so its numbers are one stream.
    fn write(number: u64, before: u64, copy: u32, k: &str, kind: ChangeKind) -> Ask {
        let key = Key { group: 1, partition: k.as_bytes().to_vec(), row: None };
        let body = AskBody::Write(Change { key, path: Vec::new(), kind, guard: Guard::None });
        let (group, origin, session) = (1, 3, 9);
        let link_ask = number;
        let (reply, stream) = (origin, session);
        Ask { group, origin, reply, session, link_ask, copy, stream, number, before, floor: 1, body }
    }

    /// The same write with a guard that names version `seq`.
    fn guarded(mut a: Ask, seq: u64) -> Ask {
        let AskBody::Write(c) = &mut a.body else { unreachable!("a write") };
        c.guard = Guard::Version(at(seq));
        a
    }

    /// Session `session`'s call `number` on the row `k`.
    fn call(session: u64, number: u64, k: &str) -> Ask {
        let a = write(number, number - 1, 0, k, ChangeKind::Remove);
        Ask { session, stream: session, body: AskBody::Call(a.body.key().clone()), ..a }
    }

    fn set(n: i32) -> ChangeKind {
        ChangeKind::Set(Val::Int(n))
    }

    fn at(seq: u64) -> Version {
        Version { epoch: 0, seq }
    }

    /// A copy that leads in term 1. Its log holds the term's empty entry.
    fn leader() -> Plain {
        let mut m = Plain::new(Vec::new());
        m.gained(1);
        m
    }

    fn judge(m: &mut Plain, a: &Ask) -> (Judged, Vec<AnswerOut>) {
        let mut out = Vec::new();
        (m.judge(a, &mut out), out)
    }

    /// A batch's term, first offset, time and sequences.
    fn head(batch: &[u8]) -> (u64, u64, u64, Vec<u64>) {
        let (h, records) = read_batch(batch).expect("SHAPES reads the batch");
        (h.term, h.base, h.time, records.iter().map(|r| r.seq).collect())
    }

    #[test]
    fn it_judges_by_the_copys_whole_log() {
        let mut m = leader();
        let (j, now) = judge(&mut m, &write(1, 0, 0, "a", set(1)));
        assert_eq!(j, Judged { verdict: Verdict::Taken(at(1)), stamped: Some(at(1)), mark: 1 });
        assert!(now.is_empty(), "a taken write answers once it commits");
        // Before a seal: the second write reads the first one's version.
        let (j, _) = judge(&mut m, &guarded(write(2, 1, 0, "a", set(1)), 0));
        assert_eq!(j.verdict, Verdict::Conflict(at(1)));
        assert!(!j.logged(), "a first send's refusal stays out of the log");
        // Sealed, then appended and not committed: judged on all the same.
        m.seal(5).expect("one record");
        let (j, now) = judge(&mut m, &write(1, 0, 1, "a", set(1)));
        assert_eq!((j.verdict, now.len()), (Verdict::Repeat, 0), "a repeat waits for its batch");
        assert_eq!(m.append(), 2);
        let (j, _) = judge(&mut m, &write(3, 1, 0, "a", ChangeKind::Remove));
        assert_eq!(j.verdict, Verdict::Taken(at(2)));
        let (j, _) = judge(&mut m, &write(4, 3, 0, "a", ChangeKind::Remove));
        assert_eq!(j, Judged { verdict: Verdict::Nothing(at(2)), stamped: Some(at(3)), mark: 4 });
        let (j, now) = judge(&mut m, &write(6, 5, 0, "a", set(1)));
        assert_eq!((j.verdict, now[0].answer.code), (Verdict::Gap, GAP));
        assert_eq!(m.committed(2).len(), 3, "the first write, its repeat, and the conflict that rests on entry 2");
    }

    #[test]
    fn a_batch_carries_the_term_and_the_offset_of_its_first_record() {
        let mut m = leader();
        judge(&mut m, &write(1, 0, 0, "a", set(1)));
        judge(&mut m, &write(2, 1, 0, "a", set(2)));
        let b = m.seal(5).expect("two records");
        assert_eq!(head(&b), (1, FIRST_OFFSET, 5, vec![1, 2]));
        m.append();
        // The next one starts after its two records, committed or not.
        judge(&mut m, &write(3, 2, 0, "a", ChangeKind::Remove));
        let b = m.seal(4).expect("one record");
        assert_eq!(head(&b), (1, FIRST_OFFSET + 2, 5, vec![3]), "and its time never goes back");
        m.append();
        // A new leader, past an empty entry: offsets count records, not
        // entries.
        m.lost();
        m.committed(2);
        for e in m.tail().into_iter().take(2) {
            m.apply(&e);
        }
        m.gained(4);
        judge(&mut m, &write(4, 3, 0, "a", set(5)));
        let b = m.seal(9).expect("one record");
        assert_eq!(head(&b), (4, FIRST_OFFSET + 3, 9, vec![4]));
        // A row's key is SHAPES's row-key list: a count, then each step's
        // tag and text. Its value is SHAPES's: int 2.
        assert_eq!(m.rows(), [(vec![1, 1, 1, b'a'], at(2), vec![5, 4])]);
    }

    #[test]
    fn a_batch_after_a_drop_starts_where_the_log_ends() {
        let mut m = leader();
        judge(&mut m, &write(1, 0, 0, "a", set(1)));
        m.seal(5);
        m.append();
        judge(&mut m, &write(2, 1, 0, "a", set(2)));
        judge(&mut m, &write(3, 2, 0, "a", set(3)));
        assert_eq!(head(&m.seal(6).expect("two records")).3, [2, 3]);
        assert_eq!(m.dropped(Some(2)).len(), 2, "both writes are answered");
        // As if the dropped batch had never been made.
        let (j, _) = judge(&mut m, &write(2, 1, 1, "a", set(2)));
        assert_eq!(j.verdict, Verdict::Taken(at(2)), "taken again at the same place");
        assert_eq!(head(&m.seal(7).expect("one record")), (1, FIRST_OFFSET + 1, 7, vec![2]));
    }

    #[test]
    fn a_dropped_batch_refuses_its_plain_writes_with_the_target_and_its_calls_unknown() {
        // `writer-judging.11`. A write in an entry already appended waits on.
        for target in [Some(2), None] {
            let mut m = leader();
            judge(&mut m, &write(1, 0, 0, "a", set(1)));
            assert_eq!(judge(&mut m, &call(8, 1, "k")).0.verdict, Verdict::Call);
            m.seal(1).expect("a write, and call X's take record");
            m.append();
            // The batch Raft drops.
            let mut rests = |a: Ask, want: fn(&Verdict) -> bool| {
                let floor = a.number;
                let (j, now) = judge(&mut m, &Ask { floor, ..a });
                assert!(want(&j.verdict) && now.is_empty(), "{j:?}, {now:?}");
            };
            rests(write(2, 1, 0, "c", set(2)), |v| matches!(v, Verdict::Taken(_)));
            rests(guarded(write(3, 2, 0, "a", set(3)), 99), |v| matches!(v, Verdict::Conflict(_)));
            rests(guarded(write(4, 2, 1, "a", set(3)), 99), |v| matches!(v, Verdict::Conflict(_)));
            rests(write(5, 4, 0, "e", ChangeKind::Remove), |v| matches!(v, Verdict::Nothing(_)));
            rests(write(2, 1, 1, "c", set(2)), |v| *v == Verdict::Repeat);
            // A copy whose answer is no longer kept.
            rests(write(1, 0, 1, "a", set(1)), |v| *v == Verdict::Repeat);
            rests(call(9, 6, "g"), |v| *v == Verdict::Call);
            let AskBody::Write(c) = write(1, 0, 0, "i", set(4)).body else { unreachable!("a write") };
            let ends = Some(Ends::With(Val::Null));
            let q =
                StepAsk { call: (8, 1), first: true, behind: false, changes: vec![c], reads: StepReads::None, ends };
            let mut now = Vec::new();
            assert!(m.step(&q, &mut now).0 == StepSaid::Stands(vec![]) && now.is_empty(), "call X's end");
            m.seal(2).expect("the batch");
            let out = m.dropped(target);
            let mut got: Vec<_> = out
                .iter()
                .map(|o| (o.answer.session, o.answer.link_ask, o.answer.copy, o.answer.code, o.answer.leader))
                .collect();
            got.sort_unstable();
            let code = if target.is_some() { MOVED } else { NO_LEADER };
            let r = |link: u64, copy: u32| (9, link, copy, code, target);
            let u = |session: u64, link: u64| (session, link, 0, UNKNOWN, None);
            assert_eq!(got, [u(8, 1), r(1, 1), r(2, 0), r(2, 1), r(3, 0), r(4, 1), r(5, 0), u(9, 6)]);
            let bare = |o: &AnswerOut| {
                let a = &o.answer;
                a.version.is_none() && a.current.is_none() && !a.skipped && a.result.is_none()
            };
            assert!(out.iter().all(bare), "a refusal carries nothing else");
            let done: Vec<_> = m.committed(2).iter().map(|o| (o.answer.link_ask, o.answer.code)).collect();
            assert_eq!(done, [(1, DONE)], "target {target:?}");
        }
    }

    #[test]
    fn a_later_write_of_the_writer_behind_its_live_call_is_refused_retry() {
        // `stream-numbers.16`. Another writer's is judged, and the writer's
        // own call is taken.
        let mut m = leader();
        let mine = Ask { body: call(9, 1, "a").body, ..write(1, 0, 0, "a", set(1)) };
        assert_eq!(judge(&mut m, &mine).0.verdict, Verdict::Call);
        for copy in [0, 1] {
            let (j, now) = judge(&mut m, &write(2, 1, copy, "a", set(1)));
            assert_eq!(j, Judged { verdict: Verdict::Retry, stamped: None, mark: 1 }, "nothing logged, the mark stays");
            assert_eq!(now.iter().map(|o| o.answer.code).collect::<Vec<_>>(), [RETRY], "answered at once");
        }
        let other = Ask { session: 7, stream: 7, ..write(1, 0, 0, "a", set(1)) };
        assert_eq!(judge(&mut m, &other).0.verdict, Verdict::Taken(at(2)));
        let next = Ask { body: call(9, 2, "a").body, ..write(2, 1, 2, "a", set(1)) };
        assert_eq!(judge(&mut m, &next).0.verdict, Verdict::Call);
    }
}
