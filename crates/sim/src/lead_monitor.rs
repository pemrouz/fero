//! The monitors of the leader-path world (the model's page, "The
//! monitors"). Each panics with a `monitor: <name>:` message, and each has a
//! test that shows it can fail.
//!
//! - `judge`, `append`, `gain` and `answers` compare the path with the
//!   plain model at once: each judgement, each append, each gain (and each
//!   rebuild after a dropped proposal), each answer;
//! - `rows` compares each copy's applied rows and tables with the plain fold
//!   at each applied index: a digest every apply, the whole store every
//!   32nd index;
//! - `guard` (I1), `positions` (I2), `streams` (I3) and `time` (I4) check
//!   each committed entry as the plain model folds it; `current` (I6) checks
//!   each conflict answer against the committed log;
//! - `reads` checks each read by the stand-in against the plain fold at
//!   its last take; `mirror` a listener's mirror against the plain rows at
//!   each take;
//! - `order` is models/call-stream's `O1Def`: per writer and partition, an
//!   ask with a definite answer has every change committed before every
//!   change of a later ask; `calls` checks the runs of calls and their
//!   answers;
//! - `raft` (I5) and `finish`.
//!
//! Every monitor also counts what it compared, so a run can show that none
//! compared nothing.

use crate::lead::{AnswerOut, CallId, EndItem, EntryFacts, Judged, Key, TableItem, Verdict, Version};
use crate::lead::{GAP, MOVED, NO_LEADER, RETRY, UNKNOWN};
use crate::num::{ix, ix64, len64};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// `raft` (I5), per group: every copy applies the same entry at each index,
/// and a term has one leader at most. P2's two monitors.
#[derive(Debug, Default)]
pub struct RaftMonitor {
    /// The digest of the entry first applied at each index; position 0 is
    /// index 1.
    applied: Vec<u64>,
    /// The leader of each term.
    leaders: BTreeMap<u64, u64>,
}

impl RaftMonitor {
    /// A copy applies an entry. True the first time any copy applies this
    /// index.
    pub fn applies(&mut self, group: u32, server: u32, index: u64, digest: u64) -> bool {
        let seen = len64(&self.applied);
        if index == seen + 1 {
            self.applied.push(digest);
            return true;
        }
        assert!(
            index >= 1 && index <= seen,
            "monitor: raft: group {group}, server {server} applied index {index} but only {seen} are known"
        );
        let first = self.applied[ix64(index - 1)];
        assert!(
            first == digest,
            "monitor: raft: group {group}, server {server} applied a different entry at index {index}"
        );
        false
    }

    /// A copy leads in a term.
    pub fn leads(&mut self, group: u32, term: u64, id: u64) {
        let first = *self.leaders.entry(term).or_insert(id);
        assert!(first == id, "monitor: raft: group {group} has two leaders in term {term}: {first} and {id}");
    }
}

/// `finish`: at the end of a seed, after the heal, every copy applied the
/// same last index, and the plain rows equal every copy's. (That every ask
/// has its last answer is the heal's own condition; see
/// `lead::run_lead_seed`.)
#[derive(Debug, Default)]
pub struct Finish {
    /// The last index the first copy of each group applied.
    last: BTreeMap<u32, u64>,
}

/// A row as the monitors compare it: key bytes, version, value bytes.
pub type RowBytes = (Vec<u8>, Version, Vec<u8>);

fn first_diff(want: &[RowBytes], got: &[RowBytes]) -> String {
    let n = want.len().min(got.len());
    let i = (0..n).find(|i| want[*i] != got[*i]).unwrap_or(n);
    let show = |r: Option<&RowBytes>| r.map(|(k, v, b)| (k.clone(), v.seq, b.clone()));
    format!("at row {i}: plain {:?}, copy {:?}", show(want.get(i)), show(got.get(i)))
}

impl Finish {
    /// Checks one copy of a group against the plain rows.
    pub fn copy(&mut self, group: u32, server: u32, applied: u64, plain: u64, want: &[RowBytes], got: &[RowBytes]) {
        let last = *self.last.entry(group).or_insert(applied);
        assert!(
            applied == last && applied == plain,
            "monitor: finish: group {group}, server {server} applied {applied}; another copy {last}; the plain model {plain}"
        );
        if want != got {
            panic!(
                "monitor: finish: group {group}, server {server}: rows differ from the plain model {}",
                first_diff(want, got)
            );
        }
    }
}

/// FNV-1a over some bytes, from a start.
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

const FNV0: u64 = 0xcbf2_9ce4_8422_2325;

/// The digest of a set of rows, in any order: the sum of each row's hash,
/// and the count. A key with two rows counts twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Digest {
    sum: u64,
    count: u64,
}

impl Digest {
    /// Adds one row.
    pub fn row(&mut self, key: &[u8], v: Version, bytes: &[u8]) {
        let mut h = fnv(FNV0, key);
        h = fnv(h, &[0xff]);
        h = fnv(h, &v.epoch.to_le_bytes());
        h = fnv(h, &v.seq.to_le_bytes());
        h = fnv(h, bytes);
        self.sum = self.sum.wrapping_add(h);
        self.count += 1;
    }

    /// Adds one table fact.
    pub fn item(&mut self, t: TableItem) {
        let mut h = FNV0;
        let mut put = |x: u64| h = fnv(h, &x.to_le_bytes());
        let ver = |v: Option<Version>| v.map_or(0, |v| (u64::from(v.epoch) << 48) ^ (v.seq + 1));
        match t {
            TableItem::Seq { slot, seq } => {
                put(1);
                put(u64::from(slot));
                put(seq);
            }
            TableItem::Mark { slot, stream, mark } => {
                put(2);
                put(u64::from(slot));
                put(stream);
                put(mark);
            }
            TableItem::Kept { slot, stream, number, code, version, current, index } => {
                put(3);
                put(u64::from(slot));
                put(stream);
                put(number);
                put(u64::from(code));
                put(ver(version));
                put(ver(current));
                put(index);
            }
            TableItem::Time(t) => {
                put(4);
                put(t);
            }
        }
        self.sum = self.sum.wrapping_add(h);
        self.count += 1;
    }
}

/// What each monitor compared in a run, so that a pass is not vacuous.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub judge: u64,
    pub append: u64,
    pub rows: u64,
    pub rows_full: u64,
    pub gain: u64,
    pub answers: u64,
    pub guard: u64,
    pub positions: u64,
    pub streams: u64,
    pub time: u64,
    pub current: u64,
    pub reads: u64,
    pub mirror: u64,
    pub order: u64,
    pub calls: u64,
}

impl Seen {
    /// Adds another count to this one.
    pub fn add(&mut self, o: &Seen) {
        self.judge += o.judge;
        self.append += o.append;
        self.rows += o.rows;
        self.rows_full += o.rows_full;
        self.gain += o.gain;
        self.answers += o.answers;
        self.guard += o.guard;
        self.positions += o.positions;
        self.streams += o.streams;
        self.time += o.time;
        self.current += o.current;
        self.reads += o.reads;
        self.mirror += o.mirror;
        self.order += o.order;
        self.calls += o.calls;
    }
}

/// A position in a group's committed log: the entry's index and the
/// record's place in it.
pub type Pos = (u64, u32);

/// `order` (models/call-stream's `O1Def` and `O1All`): per writer and
/// partition `x`, for two asks of the writer to `x` where it made `a1`
/// first, every committed change of `a1` in `x` comes before every
/// committed change of `a2` in `x`. Required after a definite answer to
/// `a1`, where it panics for an option under test and only counts for the
/// control; counted after any other last answer.
#[derive(Debug, Default)]
pub struct Order {
    pub under_test: bool,
    /// Each ask's committed changes in its own partition, by (session,
    /// link ask), each with the tick the plain fold applied it.
    changes: BTreeMap<(u64, u64), Vec<(Pos, u32)>>,
    /// The pairs found broken after a definite answer, so that a pair
    /// checked twice counts once.
    broken: BTreeSet<((u64, u64), (u64, u64))>,
    /// Pairs whose order broke: after a definite answer to the first, and
    /// after any other.
    pub after_definite: u64,
    pub after_unknown: u64,
    /// Pairs checked after a definite answer, at the end of the seed.
    pub seen: u64,
    /// The earliest tick at which a counted break could be seen: the tick
    /// the first ask's last change was applied, for a break after a
    /// definite answer and after any other. A seed's shortest break.
    pub first_definite: Option<u32>,
    pub first_unknown: Option<u32>,
}

impl Order {
    /// An empty monitor; `under_test` makes a definite break panic.
    #[must_use]
    pub fn new(under_test: bool) -> Order {
        Order { under_test, ..Order::default() }
    }

    /// A change of ask `id` in its own partition committed at `pos`.
    pub fn change(&mut self, id: (u64, u64), pos: Pos) {
        self.change_at(id, pos, 0);
    }

    /// The same, applied by the plain fold at tick `tick`.
    pub fn change_at(&mut self, id: (u64, u64), pos: Pos, tick: u32) {
        self.changes.entry(id).or_default().push((pos, tick));
    }

    /// Whether ask `a2` has a committed change before one of `a1`'s: if so,
    /// the tick at which `a1`'s last change was applied, when the break
    /// could first be seen.
    fn broke(&self, a1: (u64, u64), a2: (u64, u64)) -> Option<u32> {
        let (Some(c1), Some(c2)) = (self.changes.get(&a1), self.changes.get(&a2)) else { return None };
        let (last1, tick) = c1.iter().max_by_key(|(p, _)| *p).copied().expect("a change");
        c2.iter().any(|(p, _)| *p < last1).then_some(tick)
    }

    /// `a1` took a definite answer: each later ask of its writer to its
    /// partition (`later`, in the order made) is checked against it, as far
    /// as the plain fold has applied. An answer may leave before any copy
    /// has applied what it rests on (a copy's applies may lag its commit),
    /// so every definite answer is checked again at the end of the seed
    /// (`definite_end`).
    pub fn definite(&mut self, a1: (u64, u64), later: &[(u64, u64)], what: &str) {
        for a2 in later {
            self.check(a1, *a2, what);
        }
    }

    /// At the end of a seed, once every copy has applied every entry: `a1`
    /// took a definite answer, and each later ask is checked against it.
    pub fn definite_end(&mut self, a1: (u64, u64), later: &[(u64, u64)], what: &str) {
        for a2 in later {
            self.seen += 1;
            self.check(a1, *a2, what);
        }
    }

    fn check(&mut self, a1: (u64, u64), a2: (u64, u64), what: &str) {
        let Some(tick) = self.broke(a1, a2) else { return };
        if self.broken.insert((a1, a2)) {
            self.after_definite += 1;
            self.first_definite = Some(self.first_definite.map_or(tick, |t| t.min(tick)));
            assert!(
                !self.under_test,
                "monitor: order: {what}: ask {a2:?} (session, link ask), made after {a1:?}, has a change committed before one of {a1:?}'s, which took a definite answer"
            );
        }
    }

    /// Whether ask `id` has a committed change in its own partition.
    #[must_use]
    pub fn changed(&self, id: (u64, u64)) -> bool {
        self.changes.contains_key(&id)
    }

    /// At the end of a seed: `a1` took a last answer that is not definite;
    /// the pairs it breaks are counted.
    pub fn other(&mut self, a1: (u64, u64), later: &[(u64, u64)]) {
        for a2 in later {
            if let Some(tick) = self.broke(a1, *a2) {
                self.after_unknown += 1;
                self.first_unknown = Some(self.first_unknown.map_or(tick, |t| t.min(tick)));
            }
        }
    }
}

/// A conflict answer whose `current` waits to be checked against the
/// committed log: the key's version after every entry below `index` and the
/// first `records` records of entry `index`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentCheck {
    pub group: u32,
    pub key: Key,
    pub index: u64,
    pub records: u32,
    pub got: Version,
}

impl CurrentCheck {
    /// The plain fold's index this check needs.
    #[must_use]
    pub fn needs(&self) -> u64 {
        if self.records == 0 {
            self.index - 1
        } else {
            self.index
        }
    }
}

/// The plain fold's digests and the committed log's running facts, per
/// group.
#[derive(Debug, Default)]
struct GroupWatch {
    /// Per index (position 0 is index 1): the plain rows' digest and the
    /// plain tables' digest.
    rows: Vec<Digest>,
    tables: Vec<Digest>,
    /// I2: the last position per slot.
    seqs: BTreeMap<u32, u64>,
    /// I3: the last number per (slot, stream), and each one seen.
    marks: BTreeMap<(u32, u64), u64>,
    seen: BTreeSet<(u32, u64, u64)>,
    /// I4: the last writer time.
    time: u64,
}

/// The monitors that keep state across a seed.
#[derive(Debug, Default)]
pub struct Watch {
    groups: Vec<GroupWatch>,
    /// I1: the guard of each taken guarded write, by (group, index, term,
    /// record).
    guards: BTreeMap<(u32, u64, u64, u32), Version>,
    /// I6: the checks waiting for the plain fold to reach their index.
    currents: Vec<CurrentCheck>,
    /// `calls`: the run of each call with a committed record in its own
    /// group (the server and term that took it).
    runs: BTreeMap<CallId, (u32, u64)>,
    pub seen: Seen,
}

fn sorted<T: Ord + Clone>(v: &[T]) -> Vec<T> {
    let mut v = v.to_vec();
    v.sort();
    v
}

impl Watch {
    #[must_use]
    pub fn new(groups: u32) -> Watch {
        let mut w = Watch::default();
        for _ in 0..groups {
            w.groups.push(GroupWatch::default());
        }
        w
    }

    /// `judge`: one judgement against the plain judge's. `ask` names the
    /// copy judged: its origin, link ask, copy and number.
    pub fn judge(&mut self, server: u32, group: u32, ask: (u32, u64, u32, u64), got: Judged, want: Judged) {
        self.seen.judge += 1;
        assert!(
            got == want,
            "monitor: judge: server {server} group {group}, ask {ask:?} (origin, link ask, copy, number): the path judged {got:?}; the plain model {want:?}"
        );
    }

    /// `judge`, for K-b: the end record a run's end put in the open batch,
    /// or none, against the plain judge's.
    pub fn judge_end(&mut self, server: u32, group: u32, call: CallId, got: Option<Judged>, want: Option<Judged>) {
        if got.is_none() && want.is_none() {
            return;
        }
        self.seen.judge += 1;
        assert!(
            got == want,
            "monitor: judge: server {server} group {group}, the end of call {call:?}: the path judged {got:?}; the plain model {want:?}"
        );
    }

    /// `append`: a batch's bytes against the plain encoder's.
    pub fn append(&mut self, server: u32, group: u32, got: Option<&[u8]>, want: Option<&[u8]>) {
        if got.is_none() && want.is_none() {
            return;
        }
        self.seen.append += 1;
        assert!(
            got == want,
            "monitor: append: server {server} group {group}: the batch {got:?}; the plain encoder {want:?}"
        );
    }

    /// `answers`: the answers a copy gave at one event against the plain
    /// model's, as sets.
    pub fn answers(&mut self, server: u32, group: u32, event: &str, got: &[AnswerOut], want: &[AnswerOut]) {
        if got.is_empty() && want.is_empty() {
            return;
        }
        self.seen.answers += 1;
        let (g, w) = (sorted(got), sorted(want));
        if g != w {
            let extra: Vec<&AnswerOut> = g.iter().filter(|a| !w.contains(a)).collect();
            let missing: Vec<&AnswerOut> = w.iter().filter(|a| !g.contains(a)).collect();
            panic!(
                "monitor: answers: server {server} group {group} at {event}: answers the plain model does not give {extra:?}; answers it gives that the path did not {missing:?}"
            );
        }
    }

    /// `answers`, its own clauses, without the plain model: what may leave
    /// at once at a judgement. A judgement that put a record in the open
    /// batch answers nothing yet; a refusal outside the log goes at once
    /// only if the log end it was judged on has committed (`settled`); `gap`
    /// and `retry` (`stream-numbers.16`) go at once (`writer-judging.2`). A
    /// repeat's answer rests on its kept record's entry (a call's take or end
    /// record keeps `skipped`), or on the judged log end when nothing is
    /// kept: the plain model's answers check both.
    pub fn at_once(&mut self, server: u32, group: u32, j: Judged, got: &[AnswerOut], settled: bool) {
        for a in got {
            let x = &a.answer;
            if x.code == GAP || x.code == RETRY {
                continue;
            }
            let early = if j.logged() {
                true
            } else if j.verdict == Verdict::Repeat {
                false
            } else {
                !settled
            };
            assert!(
                !early,
                "monitor: answers: server {server} group {group}: {:?} answered at once with code {} (skipped {}) before what it rests on committed; session {:#x} link ask {} copy {}",
                j.verdict,
                x.code,
                x.skipped,
                x.session,
                x.link_ask,
                x.copy
            );
        }
    }

    /// `answers`, its own clause, without the plain model: at a loss, every
    /// answer is `unknown` (`writer-judging.3`).
    pub fn all_unknown(&mut self, server: u32, group: u32, event: &str, got: &[AnswerOut]) {
        for a in got {
            assert!(
                a.answer.code == UNKNOWN,
                "monitor: answers: server {server} group {group} at {event}: answered code {} where only unknown may go",
                a.answer.code
            );
        }
    }

    /// `answers`, its own clause, without the plain model: at a dropped
    /// proposal (`writer-judging.11`), a plain write's answer is refused
    /// with the transfer's target: `moved` naming that server
    /// (`raft-leader-transfer.2`), or `no-leader` naming none when Raft
    /// names no target, with no version, no current, no `skipped` and no
    /// result. A call's answer, and a handed-in write's, is `unknown`.
    /// `call` says which answers are a call's.
    pub fn dropped_answers(
        &mut self,
        server: u32,
        group: u32,
        target: Option<u32>,
        got: &[AnswerOut],
        call: &dyn Fn(&AnswerOut) -> bool,
    ) {
        for a in got {
            let x = &a.answer;
            let want =
                if call(a) { (UNKNOWN, None) } else { (if target.is_some() { MOVED } else { NO_LEADER }, target) };
            let bare = x.version.is_none() && x.current.is_none() && !x.skipped && x.result.is_none();
            assert!(
                (x.code, x.leader) == want && bare,
                "monitor: answers: server {server} group {group} at a dropped proposal: answered code {} naming {:?} (version {:?}, current {:?}, skipped {}), where code {} naming {:?} goes; session {:#x} link ask {} copy {}",
                x.code,
                x.leader,
                x.version,
                x.current,
                x.skipped,
                want.0,
                want.1,
                x.session,
                x.link_ask,
                x.copy
            );
        }
    }

    /// `gain`: a copy's log-end view against the plain fold of its log.
    pub fn gain(&mut self, server: u32, group: u32, event: &str, got: &[EndItem], want: &[EndItem]) {
        self.seen.gain += 1;
        let (g, w) = (sorted(got), sorted(want));
        if g != w {
            let extra: Vec<&EndItem> = g.iter().filter(|a| !w.contains(a)).take(4).collect();
            let missing: Vec<&EndItem> = w.iter().filter(|a| !g.contains(a)).take(4).collect();
            panic!(
                "monitor: gain: server {server} group {group} at {event}: the log end holds {extra:?}; the plain fold of its log holds {missing:?}"
            );
        }
    }

    /// The plain fold reached `index` of a group: its digests there.
    pub fn plain_at(&mut self, group: u32, index: u64, rows: Digest, tables: Digest) {
        let g = &mut self.groups[ix(group)];
        assert_eq!(len64(&g.rows) + 1, index, "the plain fold goes one index at a time");
        g.rows.push(rows);
        g.tables.push(tables);
    }

    /// `rows`: a copy applied `index`; its digests against the plain ones.
    pub fn rows(&mut self, server: u32, group: u32, index: u64, rows: Digest, tables: Digest) {
        self.seen.rows += 1;
        let g = &self.groups[ix(group)];
        let want = g.rows[ix64(index - 1)];
        assert!(
            rows == want,
            "monitor: rows: server {server} group {group} at index {index}: its rows differ from the plain fold ({} rows, the plain {})",
            rows.count,
            want.count
        );
        assert!(
            tables == g.tables[ix64(index - 1)],
            "monitor: rows: server {server} group {group} at index {index}: its stream table, sequences or time differ from the plain fold"
        );
    }

    /// `rows`: the whole store against the plain rows, every 32nd index.
    pub fn rows_full(&mut self, server: u32, group: u32, index: u64, want: &[RowBytes], got: &[RowBytes]) {
        self.seen.rows_full += 1;
        let (g, w) = (sorted(got), sorted(want));
        if g != w {
            panic!("monitor: rows: server {server} group {group} at index {index}: {}", first_diff(&w, &g));
        }
    }

    /// Notes the guard of a taken guarded write, for I1.
    pub fn note_guard(&mut self, group: u32, index: u64, term: u64, record: u32, guard: Version) {
        self.guards.insert((group, index, term, record), guard);
    }

    /// The plain fold folded a committed entry: `guard` (I1), `positions`
    /// (I2), `streams` (I3) and `time` (I4). `hole(stream, slot, n)` says
    /// whether number `n` is a hole of that writer in that slot of this
    /// group.
    pub fn entry(&mut self, group: u32, index: u64, term: u64, f: &EntryFacts, hole: &dyn Fn(u64, u32, u64) -> bool) {
        let g = &mut self.groups[ix(group)];
        self.seen.time += 1;
        assert!(
            f.time >= g.time,
            "monitor: time: group {group} index {index}: writer time {} after {}",
            f.time,
            g.time
        );
        g.time = f.time;
        for (j, r) in f.recs.iter().enumerate() {
            let rec = u32::try_from(j).expect("a record number");
            if let Some(guard) = self.guards.remove(&(group, index, term, rec)) {
                self.seen.guard += 1;
                assert!(
                    guard == r.before,
                    "monitor: guard: group {group} index {index} record {rec}: taken with guard {guard:?}, but the committed version just before is {:?}",
                    r.before
                );
            }
            self.seen.positions += 1;
            let last = g.seqs.entry(r.slot).or_insert(0);
            assert!(
                r.seq > *last,
                "monitor: positions: group {group} slot {} index {index}: position {} after {}",
                r.slot,
                r.seq,
                last
            );
            *last = r.seq;
            self.seen.streams += 1;
            assert!(
                g.seen.insert((r.slot, r.stream, r.number)),
                "monitor: streams: group {group} slot {} index {index}: stream {:#x} number {} is in the log twice",
                r.slot,
                r.stream,
                r.number
            );
            let mark = g.marks.entry((r.slot, r.stream)).or_insert(0);
            assert!(
                r.number > *mark,
                "monitor: streams: group {group} slot {} index {index}: stream {:#x} number {} after {}",
                r.slot,
                r.stream,
                r.number,
                mark
            );
            // The slot leader's own stream, 0, is numbered by the slot
            // sequence: what it skips are other records' positions.
            if r.stream == 0 {
                assert!(
                    r.number == r.seq,
                    "monitor: streams: group {group} slot {} index {index}: the slot leader's stream holds number {} at position {}",
                    r.slot,
                    r.number,
                    r.seq
                );
                *mark = r.number;
                continue;
            }
            for n in *mark + 1..r.number {
                assert!(
                    hole(r.stream, r.slot, n),
                    "monitor: streams: group {group} slot {} index {index}: stream {:#x} skips number {n}, which is no hole",
                    r.slot,
                    r.stream
                );
            }
            *mark = r.number;
        }
    }

    /// `reads`: a read by the stand-in, as of its last take at index
    /// `taken`, against the plain fold there.
    #[allow(clippy::too_many_arguments)]
    pub fn read(
        &mut self,
        server: u32,
        group: u32,
        key: &Key,
        taken: u64,
        got: Option<&(Version, Vec<u8>)>,
        want: Option<&(Version, Vec<u8>)>,
    ) {
        self.seen.reads += 1;
        assert!(
            got == want,
            "monitor: reads: server {server} group {group} key {key:?} as of the take at {taken}: read {got:?}; the plain fold there {want:?}"
        );
    }

    /// `mirror`: a listener's mirror, built from notices, against the plain
    /// rows at the take's index.
    pub fn mirror(&mut self, server: u32, group: u32, index: u64, got: &[RowBytes], want: &[RowBytes]) {
        self.seen.mirror += 1;
        let (g, w) = (sorted(got), sorted(want));
        if g != w {
            panic!(
                "monitor: mirror: server {server} group {group} at the take of index {index}: {}",
                first_diff(&w, &g)
            );
        }
    }

    /// `mirror`: a notice's bytes before (SHAPES 10.6 field 5) against the
    /// listener's mirror of its row as the last take left it. It counts
    /// nothing, so the lines a run prints are as they were.
    pub fn mirror_before(&self, server: u32, group: u32, index: u64, row: u32, same: bool) {
        assert!(
            same,
            "monitor: mirror: server {server} group {group} at the take of index {index}: row {row}'s bytes before \
             are not the mirror's row"
        );
    }

    /// `calls`: a record of a call's run committed in its own group. At most
    /// one run of a call may have one (there is no retry in slice 1).
    pub fn call_record(&mut self, group: u32, index: u64, call: CallId, run: (u32, u64)) {
        self.seen.calls += 1;
        let first = *self.runs.entry(call).or_insert(run);
        assert!(
            first == run,
            "monitor: calls: group {group} index {index}: call {call:?} has committed records of two runs, {first:?} and {run:?} (server, term)"
        );
    }

    /// `calls`: a check made outside this struct failed or held.
    pub fn calls(&mut self, ok: bool, what: &dyn Fn() -> String) {
        self.seen.calls += 1;
        assert!(ok, "monitor: calls: {}", what());
    }

    /// Notes a conflict answer sent, for I6.
    pub fn note_current(&mut self, c: CurrentCheck) {
        self.currents.push(c);
    }

    /// The I6 checks the plain fold of `group` can now make.
    pub fn currents_due(&mut self, group: u32, applied: u64) -> Vec<CurrentCheck> {
        let (due, kept): (Vec<CurrentCheck>, Vec<CurrentCheck>) =
            self.currents.drain(..).partition(|c| c.group == group && c.needs() <= applied);
        self.currents = kept;
        due
    }

    /// `current` (I6): a conflict answer's `current` against the key's
    /// committed version at the log end it was judged on.
    pub fn current(&mut self, c: &CurrentCheck, committed: Version) {
        self.seen.current += 1;
        assert!(
            c.got == committed,
            "monitor: current: group {} key {:?}: answered conflict with current {:?}, but the committed version at the log end it was judged on is {committed:?}",
            c.group,
            c.key,
            c.got
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead::{Answer, RecFact};
    use alloc::vec;

    #[test]
    #[should_panic(expected = "monitor: raft: group 0, server 1 applied a different entry at index 2")]
    fn the_raft_monitor_sees_a_different_entry() {
        let mut m = RaftMonitor::default();
        assert!(m.applies(0, 0, 1, 11));
        assert!(m.applies(0, 0, 2, 22));
        assert!(!m.applies(0, 1, 1, 11));
        m.applies(0, 1, 2, 23);
    }

    #[test]
    #[should_panic(expected = "monitor: raft: group 1 has two leaders in term 3")]
    fn the_raft_monitor_sees_two_leaders() {
        let mut m = RaftMonitor::default();
        m.leads(1, 3, 1);
        m.leads(1, 3, 1);
        m.leads(1, 3, 2);
    }

    fn v(seq: u64) -> Version {
        Version { epoch: 0, seq }
    }

    fn row(seq: u64, b: u8) -> RowBytes {
        (vec![1, 1, b'a'], v(seq), vec![5, b])
    }

    #[test]
    #[should_panic(expected = "monitor: finish: group 0, server 2: rows differ")]
    fn the_finish_monitor_sees_a_row_that_differs() {
        let mut f = Finish::default();
        f.copy(0, 0, 4, 4, &[row(3, 2)], &[row(3, 2)]);
        f.copy(0, 2, 4, 4, &[row(3, 2)], &[row(3, 4)]);
    }

    #[test]
    #[should_panic(expected = "monitor: finish: group 1, server 1 applied 3")]
    fn the_finish_monitor_sees_a_copy_behind() {
        let mut f = Finish::default();
        f.copy(1, 0, 4, 4, &[], &[]);
        f.copy(1, 1, 3, 4, &[], &[]);
    }

    fn judged(verdict: Verdict, logged: bool, mark: u64) -> Judged {
        Judged { verdict, stamped: logged.then_some(v(mark)), mark }
    }

    #[test]
    #[should_panic(expected = "monitor: judge: server 1 group 0")]
    fn the_judge_monitor_sees_another_verdict() {
        let mut w = Watch::new(2);
        w.judge(1, 0, (3, 1, 0, 1), judged(Verdict::Taken(v(3)), true, 2), judged(Verdict::Taken(v(3)), true, 2));
        w.judge(1, 0, (3, 1, 0, 1), judged(Verdict::Taken(v(3)), true, 2), judged(Verdict::Conflict(v(3)), false, 1));
    }

    #[test]
    #[should_panic(expected = "monitor: append: server 0 group 1")]
    fn the_append_monitor_sees_other_bytes() {
        let mut w = Watch::new(2);
        w.append(0, 1, None, None);
        w.append(0, 1, Some(&[1, 2]), Some(&[1, 2]));
        w.append(0, 1, Some(&[1, 2]), None);
    }

    fn answer(code: u8) -> AnswerOut {
        AnswerOut {
            to: 3,
            answer: Answer {
                origin: 3,
                session: 9,
                link_ask: 1,
                copy: 0,
                code,
                version: None,
                current: None,
                skipped: false,
                leader: None,
                result: None,
            },
        }
    }

    #[test]
    #[should_panic(expected = "monitor: answers: server 2 group 0 at a loss")]
    fn the_answers_monitor_sees_another_answer() {
        let mut w = Watch::new(2);
        w.answers(2, 0, "a commit", &[answer(0), answer(91)], &[answer(91), answer(0)]);
        w.answers(2, 0, "a loss", &[answer(0)], &[answer(91)]);
    }

    #[test]
    #[should_panic(expected = "monitor: answers: server 1 group 0: Taken")]
    fn the_answers_monitor_sees_a_write_answered_before_it_commits() {
        let mut w = Watch::new(2);
        w.at_once(1, 0, judged(Verdict::Gap, false, 2), &[answer(GAP)], false);
        w.at_once(1, 0, judged(Verdict::Retry, false, 2), &[answer(RETRY)], false);
        w.at_once(1, 0, judged(Verdict::Conflict(v(3)), false, 2), &[answer(50)], true);
        w.at_once(1, 0, judged(Verdict::Repeat, false, 2), &[answer(0)], false);
        w.at_once(1, 0, judged(Verdict::Taken(v(4)), true, 3), &[answer(0)], true);
    }

    #[test]
    #[should_panic(expected = "monitor: answers: server 2 group 1: Conflict")]
    fn the_answers_monitor_sees_a_refusal_answered_before_its_log_end_commits() {
        let mut w = Watch::new(2);
        w.at_once(2, 1, judged(Verdict::Conflict(v(3)), false, 2), &[answer(50)], false);
    }

    #[test]
    #[should_panic(expected = "monitor: answers: server 0 group 1 at a loss: answered code 0")]
    fn the_answers_monitor_sees_a_deposed_leader_answer_done() {
        let mut w = Watch::new(2);
        w.all_unknown(0, 1, "a loss", &[answer(UNKNOWN)]);
        w.all_unknown(0, 1, "a loss", &[answer(UNKNOWN), answer(0)]);
    }

    /// An answer to link ask `link`, naming `leader`.
    fn naming(code: u8, link: u64, leader: Option<u32>) -> AnswerOut {
        let mut a = answer(code);
        a.answer.link_ask = link;
        a.answer.leader = leader;
        a
    }

    /// At a dropped proposal: link ask 2 is a call's, the others plain
    /// writes'. The table's own answers pass.
    fn dropped_then(last: AnswerOut) {
        let mut w = Watch::new(2);
        let call = |a: &AnswerOut| a.answer.link_ask == 2;
        let ok = [naming(MOVED, 1, Some(2)), naming(UNKNOWN, 2, None)];
        w.dropped_answers(1, 0, Some(2), &ok, &call);
        w.dropped_answers(1, 0, None, &[naming(NO_LEADER, 1, None), naming(UNKNOWN, 2, None)], &call);
        w.dropped_answers(1, 0, Some(2), &[last], &call);
    }

    #[test]
    #[should_panic(expected = "monitor: answers: server 1 group 0 at a dropped proposal: answered code 91 naming None")]
    fn the_answers_monitor_sees_a_dropped_plain_write_answered_unknown() {
        dropped_then(naming(UNKNOWN, 1, None));
    }

    #[test]
    #[should_panic(
        expected = "monitor: answers: server 1 group 0 at a dropped proposal: answered code 141 naming Some(0)"
    )]
    fn the_answers_monitor_sees_a_dropped_plain_write_moved_to_another_server() {
        dropped_then(naming(MOVED, 1, Some(0)));
    }

    #[test]
    #[should_panic(
        expected = "monitor: answers: server 1 group 0 at a dropped proposal: answered code 141 naming Some(2)"
    )]
    fn the_answers_monitor_sees_a_dropped_call_answered_moved() {
        dropped_then(naming(MOVED, 2, Some(2)));
    }

    #[test]
    #[should_panic(expected = "monitor: gain: server 0 group 0 at a gain")]
    fn the_gain_monitor_sees_another_log_end() {
        let mut w = Watch::new(2);
        let a = EndItem::Seq { slot: 0, seq: 4 };
        w.gain(0, 0, "a gain", &[a.clone(), EndItem::Time(3)], &[EndItem::Time(3), a]);
        w.gain(0, 0, "a gain", &[EndItem::Seq { slot: 0, seq: 3 }], &[EndItem::Seq { slot: 0, seq: 4 }]);
    }

    fn digest(rows: &[RowBytes]) -> Digest {
        let mut d = Digest::default();
        for (k, ver, b) in rows {
            d.row(k, *ver, b);
        }
        d
    }

    #[test]
    #[should_panic(expected = "monitor: rows: server 1 group 0 at index 2: its rows differ")]
    fn the_rows_monitor_sees_a_copy_that_differs() {
        let mut w = Watch::new(2);
        w.plain_at(0, 1, digest(&[row(1, 2)]), Digest::default());
        w.plain_at(0, 2, digest(&[row(2, 2)]), Digest::default());
        w.rows(0, 0, 1, digest(&[row(1, 2)]), Digest::default());
        w.rows(1, 0, 2, digest(&[row(2, 2), row(2, 2)]), Digest::default());
    }

    #[test]
    #[should_panic(expected = "monitor: rows: server 1 group 0 at index 1: its stream table")]
    fn the_rows_monitor_sees_a_table_that_differs() {
        let mut w = Watch::new(2);
        let mut t = Digest::default();
        t.item(TableItem::Mark { slot: 0, stream: 9, mark: 2 });
        w.plain_at(0, 1, Digest::default(), t);
        w.rows(1, 0, 1, Digest::default(), Digest::default());
    }

    #[test]
    #[should_panic(expected = "monitor: rows: server 0 group 1 at index 32")]
    fn the_rows_monitor_sees_a_whole_store_that_differs() {
        let mut w = Watch::new(2);
        w.rows_full(0, 1, 32, &[row(1, 2)], &[row(1, 3)]);
    }

    fn fact(slot: u32, seq: u64, number: u64, before: u64) -> RecFact {
        RecFact { slot, seq, stream: 9, number, before: v(before), change: true }
    }

    fn facts(time: u64, recs: &[RecFact]) -> EntryFacts {
        EntryFacts { time, recs: recs.to_vec() }
    }

    #[test]
    #[should_panic(expected = "monitor: guard: group 0 index 2 record 1")]
    fn the_guard_monitor_sees_a_guard_that_did_not_hold() {
        let mut w = Watch::new(2);
        w.note_guard(0, 1, 1, 0, v(0));
        w.note_guard(0, 2, 1, 1, v(1));
        w.entry(0, 1, 1, &facts(1, &[fact(0, 1, 1, 0)]), &|_, _, _| false);
        w.entry(0, 2, 1, &facts(1, &[fact(0, 2, 2, 1), fact(0, 3, 3, 2)]), &|_, _, _| false);
    }

    #[test]
    #[should_panic(expected = "monitor: positions: group 1 slot 0 index 2: position 1 after 1")]
    fn the_positions_monitor_sees_a_position_twice() {
        let mut w = Watch::new(2);
        w.entry(1, 1, 1, &facts(1, &[fact(0, 1, 1, 0)]), &|_, _, _| false);
        w.entry(1, 2, 1, &facts(1, &[fact(0, 1, 2, 0)]), &|_, _, _| false);
    }

    #[test]
    #[should_panic(expected = "monitor: streams: group 0 slot 1 index 2: stream 0x9 number 1 is in the log twice")]
    fn the_streams_monitor_sees_a_number_twice() {
        let mut w = Watch::new(2);
        w.entry(0, 1, 1, &facts(1, &[fact(1, 1, 1, 0)]), &|_, _, _| false);
        w.entry(0, 2, 1, &facts(1, &[fact(1, 2, 1, 0)]), &|_, _, _| false);
    }

    #[test]
    #[should_panic(expected = "monitor: streams: group 0 slot 1 index 2: stream 0x9 skips number 3, which is no hole")]
    fn the_streams_monitor_sees_a_skip_that_is_no_hole() {
        let mut w = Watch::new(2);
        w.entry(0, 1, 1, &facts(1, &[fact(1, 1, 1, 0)]), &|_, _, _| false);
        // Number 2 is a hole; 3 is not.
        w.entry(0, 2, 1, &facts(1, &[fact(1, 2, 4, 0)]), &|_, _, n| n == 2);
    }

    #[test]
    #[should_panic(expected = "monitor: time: group 0 index 2: writer time 4 after 5")]
    fn the_time_monitor_sees_time_go_back() {
        let mut w = Watch::new(2);
        w.entry(0, 1, 1, &facts(5, &[fact(0, 1, 1, 0)]), &|_, _, _| false);
        w.entry(0, 2, 1, &facts(4, &[fact(0, 2, 2, 0)]), &|_, _, _| false);
    }

    #[test]
    #[should_panic(expected = "monitor: reads: server 1 group 0")]
    fn the_reads_monitor_sees_a_read_not_as_of_the_take() {
        let mut w = Watch::new(2);
        let key = Key { group: 0, partition: b"a".to_vec(), row: None };
        let old = (v(3), vec![5, 2]);
        w.read(1, 0, &key, 7, Some(&old), Some(&old));
        w.read(1, 0, &key, 7, None, None);
        w.read(1, 0, &key, 7, Some(&(v(4), vec![5, 4])), Some(&old));
    }

    #[test]
    #[should_panic(expected = "monitor: mirror: server 2 group 1 at the take of index 9")]
    fn the_mirror_monitor_sees_a_notice_missed() {
        let mut w = Watch::new(2);
        w.mirror(2, 1, 8, &[row(3, 2)], &[row(3, 2)]);
        w.mirror(2, 1, 9, &[row(3, 2)], &[row(4, 3)]);
    }

    #[test]
    #[should_panic(expected = "monitor: order: client to p")]
    fn the_order_monitor_sees_a_later_ask_land_first() {
        let mut o = Order::new(true);
        // Ask 1 then ask 2 of one writer to one partition; ask 2's change
        // commits at (5, 0), ask 1's at (6, 0).
        o.change((9, 2), (5, 0));
        o.change((9, 1), (6, 0));
        o.definite((9, 3), &[(9, 4)], "client to p");
        o.definite((9, 1), &[(9, 2)], "client to p");
    }

    #[test]
    fn the_order_monitor_only_counts_for_the_control() {
        let mut o = Order::new(false);
        o.change((9, 2), (5, 0));
        o.change((9, 1), (6, 0));
        o.definite((9, 1), &[(9, 2)], "client to p");
        o.definite_end((9, 1), &[(9, 2)], "client to p");
        o.other((9, 1), &[(9, 2)]);
        assert_eq!((o.after_definite, o.after_unknown, o.seen), (1, 1, 1), "a pair checked twice counts once");
    }

    #[test]
    #[should_panic(expected = "monitor: order: client to p")]
    fn the_order_monitor_sees_at_the_end_a_break_applied_after_the_answer() {
        let mut o = Order::new(true);
        // Ask 1's definite answer came before any copy applied anything.
        o.definite((9, 1), &[(9, 2)], "client to p");
        o.change((9, 2), (5, 0));
        o.change((9, 1), (6, 0));
        o.definite_end((9, 1), &[(9, 2)], "client to p");
    }

    #[test]
    #[should_panic(expected = "monitor: calls: group 0 index 9: call (9, 1) has committed records of two runs")]
    fn the_calls_monitor_sees_a_second_run() {
        let mut w = Watch::new(2);
        w.call_record(0, 4, (9, 1), (1, 2));
        w.call_record(0, 5, (9, 1), (1, 2));
        w.call_record(0, 9, (9, 1), (2, 3));
    }

    #[test]
    #[should_panic(expected = "monitor: calls: answered before its writes committed")]
    fn the_calls_monitor_sees_an_answer_too_soon() {
        let mut w = Watch::new(2);
        w.calls(true, &|| String::new());
        w.calls(false, &|| String::from("answered before its writes committed"));
    }

    #[test]
    #[should_panic(expected = "monitor: current: group 0")]
    fn the_current_monitor_sees_a_current_that_is_not_committed() {
        let mut w = Watch::new(2);
        let key = Key { group: 0, partition: b"a".to_vec(), row: None };
        w.note_current(CurrentCheck { group: 0, key: key.clone(), index: 5, records: 0, got: v(3) });
        w.note_current(CurrentCheck { group: 0, key, index: 6, records: 1, got: v(4) });
        assert!(w.currents_due(0, 3).is_empty());
        let due = w.currents_due(0, 6);
        assert_eq!(due.len(), 2);
        w.current(&due[0], v(3));
        w.current(&due[1], v(3));
    }
}
