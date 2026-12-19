//! The kernel's judge against the model's, ask by ask, on seeded asks.
//!
//! Each seed makes a run of plain writes on a few streams and gives each
//! write to the model's path and to the kernel's path of one copy that
//! leads with nothing applied. After each write the two must agree on the
//! judgement, on the answers that go at once, on the whole log end (each
//! key's facts, each slot's sequence, each stream's mark and kept answers,
//! writer time) and on what they counted. At the end the model's batch,
//! read into SHAPES's records, must be the kernel's open batch byte for
//! byte; both seal, and the kernel's sealed batch must be the plain
//! codec's batch of those records, byte for byte, and read back by the
//! plain codec's strict read. The batch commits on both, and the answers
//! each lets go must be the same, in the same order, and those that waited
//! in the kernel.
//!
//! The asks are drawn so that every refusal the model knows comes: `gap`,
//! a stale guard first sent and resent, a field write to a row not there
//! first sent and resent, a remove of nothing, a repeat answered from its
//! kept answer and one answered `skipped` below the writer's floor. The
//! test counts each and fails if a kind never came. The asks the model
//! cannot make (a count above 1, a mark, a guard other than a version)
//! are the kernel's own tests' (`crates/kernel/tests/judge.rs`).
//!
//! A second run gives the asks in steps: the kernel takes each step's asks
//! at once, warmed together, while the model judges them one at a time.
//! Now and then the model seals what it judged since its last batch, which
//! must be the next part of the kernel's open batch, byte for byte; and now
//! and then the oldest batch sealed is applied on both, while the asks
//! after it are judged on past it, so a key's log end runs ahead of its
//! applied facts. The model leads there, as the copy that judges does, and
//! applies its own batches from its parts, and so does the kernel, from
//! its judge's tail rows. Each seal on both gives the same batch, the
//! kernel's in SHAPES's bytes, stamped with the larger of the clock both
//! were given and the last writer time (`writer-time.3`): each seal's
//! clock is drawn from the seed and now and then goes back below the last
//! writer time, and the test counts each such seal and fails if none came.
//! Each apply comes after the commit of its entry on both, which lets go
//! the same answers in the same order. After each step, each commit and
//! each apply the two must agree on the
//! judgements, the answers given at once or let go, the whole log end, the
//! applied rows and tables, and what they counted, the applies from the
//! judge's parts among them.
//!
//! Each of the judge's rules but one bites in the first run when switched
//! off in the kernel's path: `judged-writes.1`, `.4` and `.6`,
//! `fold-all.2`, `slot-sequence.1`, `stream-numbers.4` and `.6` to `.9`,
//! `client-sessions.7` and `record-key.1` (checked once by hand when this
//! test was written). `writer-judging.1` does not: nothing is applied
//! there, so the applied version its off form reads is the log end's too.
//! The second run applies, and bites it (checked once by hand), as E4's
//! table in `kernel_events.rs` does. The second run also bites the seal's
//! `writer-time.3`, with a clock gone back (checked once by hand).
//!
//! Since step D1 both runs are made again with calls among the writes
//! (the kernel's design, 2.5): a call on a row, a copy of a call sent
//! before, a call past a gap. The model's path then runs with the table
//! dial off, as every kernel run has it, so a copy of a taken call is a
//! repeat in both. Every judgement, answer, record and
//! count is compared as for a write: the take record is in the batch byte
//! for byte, a copy's `skipped` waits for the take record's commit and
//! goes with it, and after it goes at once. A take follows each ask or
//! step, and both must hand up the same calls, each once. The test counts
//! each kind and fails if one never came. `stream-numbers.5` switched off
//! in the kernel's path bites there at the first call taken, whose
//! judgement is stamped with nothing (checked once by hand when the calls
//! were added).
//!
//! Since step D2 both runs are made a third time with hand-ins of the
//! calls handed up (the kernel's design, 2.5). The test stands in for the
//! server's main thread: it keeps the calls the takes handed up and, now
//! and then, hands in a turn of one: up to three writes, numbered by its
//! own count, and an outcome: the handler goes on, ends with a value, or
//! throws. Now and then a hand-in names a call that was never taken, or
//! one that was answered. Every judgement, answer, record and count is
//! compared as for a write: a handed-in write's record is in the batch
//! byte for byte, in the slot leader's stream, numbered by the slot's
//! sequence; its refusal leaves no record; a late hand-in's writes are
//! each `unknown` at once; and a call's own answer leaves once every
//! record of its run has committed, with its return value. At a commit
//! the answers that waited must be the same in the same order, and the
//! calls' own the same as a set, since the kernel gives them in the order
//! taken and the model in the order of its table. The test counts each
//! kind and fails if one never came.
//!
//! Since step D3 both paths run under `kag-c0` in every run, with calls
//! or without (the kernel's design, 2.5, "`retry` behind a live call"). A
//! later ask of a writer to a partition where its call still runs, a
//! write or a call, is refused `retry` at once on both paths and changes
//! nothing. A copy of it is judged afresh: refused again while the call's
//! handler has not ended, and judged by the steps below once it has. The
//! test counts a write refused so, a call refused so, a copy refused
//! again, and in the runs with hand-ins a refused ask that is taken when
//! sent again, and fails if one never came. In the runs with calls and no
//! hand-in no handler ends, so no refused ask is taken there. The test
//! also reckons the rule itself, from the calls it saw taken, answered
//! and ended: an ask past the stream check must be refused `retry` when
//! it is behind a live call, and never else.
//!
//! Each run with calls or hand-ins is made again as the control `ka-c0`,
//! whose judge is `kag-c0`'s without that refusal: both paths run under
//! it, the kernel's with `stream-numbers.16` switched off for the whole
//! run. The switch is one for a process, so the control's runs are made
//! in a copy of this test binary, alone on one thread
//! (`the_runs_with_calls_agree_as_the_control_ka_c0_too`). There no ask
//! is refused `retry`, every other kind must still come, and an ask
//! behind a live call must have been judged by the steps below.
//!
//! It names no `wire` or `kernel` item: the kernel is reached through its
//! path, and SHAPES's records through the plain codec.

use sim::lead::{
    AnswerOut, Ask, AskBody, Call, Change, ChangeKind, EndItem, Guard, HandIn, HandOutcome, Judged, Key, LogEntry,
    Method, Path, Plantable, StreamOption, TableItem, Val, Verdict, Version, Writer, RESOURCE,
};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;
use sim::lead_plain_shapes::{
    put_batch, put_record, put_steps, read_batch, Body, Head, Numbers, Outcome, Reader, Record, Step, Type,
};

/// The refusal codes the model gives (SHAPES 11.7).
const GAP: u8 = 144;
const RETRY: u8 = 142;
const ABSENT_ROW: u8 = 15;
const BAD_SHAPE: u8 = 5;
const UNKNOWN: u8 = 91;
const THREW: u8 = 56;

/// The session the test's stand-in hands its writes in under, which no
/// writer's ask has.
const HAND_SESSION: u64 = 900;

/// Set in a copy of this test binary that a test below makes: the copy
/// runs one test as the control `ka-c0`.
const CONTROL: &str = "SIM_KERNEL_JUDGE_CONTROL";

/// Whether this process is such a copy.
fn control() -> bool {
    std::env::var_os(CONTROL).is_some()
}

/// The option both paths run under: `kag-c0`, and in a copy made for the
/// control, `ka-c0`.
fn option() -> StreamOption {
    StreamOption::parse(if control() { "ka-c0" } else { "kag-c0" }).expect("an option of the page's")
}

/// The seed of the draw each seal's clock comes from, mixed with the
/// run's seed: a draw of its own, so the asks a seed makes do not change
/// with it.
const CLOCKS: u64 = 0x6a09_e667_f3bc_c909;

/// A seeded source of draws: splitmix64.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[usize::try_from(self.below(u64::try_from(of.len()).unwrap())).unwrap()]
    }
}

/// One writer's stream as the test's client keeps it.
#[derive(Default)]
struct Writer1 {
    /// Its stream's mark, as the last judgement of one of its asks said.
    mark: u64,
    floor: u64,
    /// Each ask it sent, to send again.
    sent: Vec<Ask>,
}

/// What a seed's run saw, summed over seeds.
#[derive(Default, Debug)]
struct Seen {
    taken: u64,
    nothing: u64,
    gap: u64,
    conflict_first: u64,
    conflict_logged: u64,
    absent_first: u64,
    absent_logged: u64,
    /// Since SR2b: a field write below a text, a number or null, refused
    /// `bad-shape` (`shape-rule.2`, V5-59), first sent and logged.
    shape_first: u64,
    shape_logged: u64,
    repeat: u64,
    /// Answers `skipped`, given at once or waiting.
    skipped: u64,
    records: u64,
    waiting: u64,
    /// Calls taken, and calls handed up at a take.
    calls: u64,
    up: u64,
    /// Calls refused `gap`.
    call_gap: u64,
    /// Copies of a call judged a repeat: those that waited for a commit,
    /// and those answered at once.
    call_waits: u64,
    call_at_once: u64,
    /// Since step D2. Hand-ins judged, and their writes: taken, a remove
    /// of nothing, refused at once and refused with the answer waiting.
    hands: u64,
    hand_taken: u64,
    hand_nothing: u64,
    hand_refused_now: u64,
    hand_refused_waits: u64,
    /// Hand-ins dropped as late: for a call that was answered, and for a
    /// call never taken.
    late_left: u64,
    late_stray: u64,
    /// Calls answered at their handler's end: in the hand-in's step, and
    /// at a later commit; those of them that threw.
    ends_now: u64,
    ends_committed: u64,
    threw: u64,
    /// Commits that answered more than one call.
    ends_together: u64,
    /// Hand-ins judged for a call whose handler had ended and whose answer
    /// still waited.
    after_end: u64,
    /// Since step D3. Asks refused `retry` behind a live call: writes and
    /// calls.
    retry_write: u64,
    retry_call: u64,
    /// Copies of an ask refused `retry` that were refused `retry` again,
    /// and those taken, as a write or as a call.
    retry_again: u64,
    retry_then_taken: u64,
    /// The asks of the run under way that were refused `retry` when last
    /// judged, each by its session and its link ask number.
    refused: Vec<(u64, u64)>,
    /// Under the control only: asks behind a live call, as the test
    /// reckons it, that the steps below judged.
    behind_judged: u64,
}

/// One ask as it was sent: its session, its link ask number and its copy.
type Sent = (u64, u64, u32);

fn sent(o: &AnswerOut) -> Sent {
    (o.answer.session, o.answer.link_ask, o.answer.copy)
}

/// The test's stand-in for the server's main thread, since step D2: the
/// calls the takes handed up whose handler it still runs, each with
/// whether its handler has ended, and its count of the writes it handed
/// in, from 0, as the model numbers them. And the calls as the test
/// reckons them: each call taken and not yet answered, and those of them
/// whose handler has ended.
#[derive(Default)]
struct StandIn {
    runs: Vec<(Ask, bool)>,
    next: u64,
    running: Vec<Sent>,
    ended: Vec<Sent>,
    /// Each call taken: its stream and the partition it is on.
    on: Vec<(Sent, u64, Vec<u8>)>,
}

impl StandIn {
    /// A judgement of an ask: a call taken runs from now.
    fn judged(&mut self, a: &Ask, j: &Judged) {
        if j.verdict == Verdict::Call {
            let id = (a.session, a.link_ask, a.copy);
            self.running.push(id);
            let key = a.body.key().expect("a call taken has a row");
            self.on.push((id, a.stream, key.partition.clone()));
        }
    }

    /// Whether `a` is behind a live call, as the test reckons it: a call
    /// of its stream to its partition was taken, has not been answered,
    /// and no hand-in has ended it.
    fn behind(&self, a: &Ask) -> bool {
        let Some(key) = a.body.key() else { return false };
        let live = |id: &Sent| self.running.contains(id) && !self.ended.contains(id);
        self.on.iter().any(|(id, stream, part)| live(id) && *stream == a.stream && *part == key.partition)
    }

    /// Holds a judgement to the test's own reckoning of the rule
    /// (`stream-numbers.16`). An ask past the stream check, so neither a
    /// repeat nor a `gap`, is refused `retry` when it is behind a live
    /// call and never else. Under the control it is never refused so: the
    /// steps below judge it, and the test counts it.
    fn hold(&self, a: &Ask, j: &Judged, seen: &mut Seen) {
        if matches!(j.verdict, Verdict::Repeat | Verdict::Gap) {
            return;
        }
        let behind = self.behind(a);
        let retry = j.verdict == Verdict::Retry;
        assert_eq!(retry, behind && !control(), "retry when behind a live call, and only then: {a:?}, judged {j:?}");
        seen.behind_judged += u64::from(behind && !retry);
    }

    /// The calls `out` answers have left.
    fn left(&mut self, out: &[AnswerOut]) {
        self.running.retain(|id| !out.iter().any(|o| sent(o) == *id));
        self.ended.retain(|id| !out.iter().any(|o| sent(o) == *id));
    }
}

/// The answers a commit lets go on the two paths, `ko` the kernel's and
/// `mo` the model's: those that waited, in the same order; then each
/// call whose handler ended and whose records have all committed, which
/// the kernel gives in the order taken and the model in the order of its
/// table, so as a set. Gives those that waited. With no hand-in no call
/// is answered, and the two lists are the same.
fn same_let_go(ko: &[AnswerOut], mo: &[AnswerOut], si: &mut StandIn, seen: &mut Seen, at: &str) -> Vec<AnswerOut> {
    let own = |o: &AnswerOut| si.running.contains(&sent(o));
    let split = |out: &[AnswerOut]| {
        let cut = out.iter().position(own).unwrap_or(out.len());
        assert!(out[cut..].iter().all(own), "the calls answer after the answers that waited, {at}");
        let mut calls = out[cut..].to_vec();
        calls.sort();
        (out[..cut].to_vec(), calls)
    };
    let (kernel, model) = (split(ko), split(mo));
    assert_eq!(kernel.0, model.0, "the answers that waited, {at}");
    assert_eq!(kernel.1, model.1, "the calls' own answers, {at}");
    for o in &kernel.1 {
        assert!(si.ended.contains(&sent(o)), "a call answered at a commit had ended, {at}: {o:?}");
        assert_eq!(o.answer.result.is_some(), o.answer.code == 0, "a return value comes with done, {at}");
        seen.threw += u64::from(o.answer.code == THREW);
    }
    seen.ends_committed += u64::try_from(kernel.1.len()).unwrap();
    seen.ends_together += u64::from(kernel.1.len() > 1);
    si.left(&kernel.1);
    kernel.0
}

/// One hand-in: a turn of one of the calls the stand-in runs, or of a
/// call never taken. Both paths take it and must agree.
#[allow(clippy::too_many_arguments)]
fn hand_both(
    d: &mut Draw,
    how: Asks,
    m: &mut ModelPath,
    k: &mut KernelPath,
    si: &mut StandIn,
    versions: &mut Vec<(Key, Version)>,
    seen: &mut Seen,
    at: &str,
) {
    let stray = si.runs.is_empty() || d.below(8) == 0;
    let pick =
        if stray { None } else { Some(usize::try_from(d.below(u64::try_from(si.runs.len()).unwrap())).unwrap()) };
    // A call never taken: a session no writer has.
    let call = pick.map_or((77, d.below(4)), |i| (si.runs[i].0.session, si.runs[i].0.link_ask));
    let changes: Vec<(u64, Change)> = (0..d.below(4))
        .map(|_| {
            si.next += 1;
            (si.next - 1, change(d, how.keys, versions, how.world))
        })
        .collect();
    let outcome = match d.below(10) {
        0..=5 => HandOutcome::Goes,
        6..=8 => HandOutcome::Ends(value(d)),
        _ => HandOutcome::Threw,
    };
    let ends = outcome != HandOutcome::Goes;
    let h = HandIn { group: 1, call, session: HAND_SESSION, changes, outcome };
    let at = format!("{at}: a hand-in: {h:?}");
    let (mut mo, mut ko) = (Vec::new(), Vec::new());
    let mj = m.hand_in(&h, &mut mo);
    let kj = k.hand_in(&h, &mut ko);
    assert_eq!(kj, mj, "the judgements, {at}");
    assert_eq!(ko, mo, "the answers given at once, {at}");
    assert_eq!(kj.len(), h.changes.len(), "one judgement a write, {at}");
    assert_eq!(end_of(k, false), end_of(m, true), "the log end, {at}");
    assert_eq!(k.tally(), m.tally(), "the counts, {at}");
    // The call runs if a call taken under its name has not been answered.
    // Else the hand-in is late, and every write is dropped.
    let known = si.running.iter().any(|id| (id.0, id.1) == call);
    assert!(kj.iter().all(|j| (j.verdict == Verdict::Dropped) != known), "late or judged, as the test reckons, {at}");
    let hands: Vec<&AnswerOut> = ko.iter().filter(|o| o.answer.session == h.session).collect();
    if known {
        seen.hands += 1;
        let was_ended = si.ended.iter().any(|id| (id.0, id.1) == call);
        seen.after_end += u64::from(was_ended);
        for ((count, ch), j) in h.changes.iter().zip(&kj) {
            let now = hands.iter().any(|o| o.answer.link_ask == *count);
            match j.verdict {
                Verdict::Taken(v) => {
                    seen.hand_taken += 1;
                    match versions.iter_mut().find(|(key, _)| *key == ch.key) {
                        Some((_, kept)) => *kept = v,
                        None => versions.push((ch.key.clone(), v)),
                    }
                }
                Verdict::Nothing(_) => seen.hand_nothing += 1,
                Verdict::Conflict(_) | Verdict::Refused(_) => {
                    assert!(!j.logged(), "a handed-in write's refusal is a first send's: no record, {at}");
                    seen.hand_refused_now += u64::from(now);
                    seen.hand_refused_waits += u64::from(!now);
                }
                v => panic!("a handed-in write judged {v:?}, {at}"),
            }
            assert!(!(j.logged() && now), "a write that left a record waits for it, {at}");
        }
        // The call's own answer, if every record of its run has committed.
        let own: Vec<AnswerOut> = ko.iter().filter(|o| o.answer.session != h.session).cloned().collect();
        assert!(own.len() <= 1 && (ends || own.is_empty()), "at most the call's own answer, at its end, {at}");
        if let Some(o) = own.first() {
            assert!(si.running.contains(&sent(o)) && (sent(o).0, sent(o).1) == call, "the answer is the call's, {at}");
            assert_eq!(o.answer.result.is_some(), o.answer.code == 0, "a return value comes with done, {at}");
            seen.ends_now += 1;
            seen.threw += u64::from(o.answer.code == THREW);
            si.left(&own);
        } else if ends && !was_ended {
            let id = *si.running.iter().rev().find(|id| (id.0, id.1) == call).expect("known");
            si.ended.push(id);
        }
    } else {
        assert_eq!(hands.len(), ko.len(), "a late hand-in answers no call, {at}");
        assert!(hands.iter().all(|o| o.answer.code == UNKNOWN), "each write of a late hand-in is `unknown`, {at}");
        seen.late_left += u64::from(pick.is_some());
        seen.late_stray += u64::from(pick.is_none());
    }
    // The stand-in ends its run. One time in six it keeps it, so that a
    // later hand-in names a call whose handler ended.
    if let Some(i) = pick {
        si.runs[i].1 |= ends;
        if si.runs[i].1 && d.below(6) != 0 {
            si.runs.remove(i);
        }
    }
}

/// A value to write: an object with a field `f` most often, so that field
/// writes find one.
fn value(d: &mut Draw) -> Val {
    match d.below(6) {
        0 => Val::Int(i32::try_from(d.below(5)).unwrap()),
        1 => Val::Text(b"t".to_vec()),
        2 => Val::Null,
        3 => Val::Bool(d.below(2) == 1),
        _ => Val::Obj(vec![(b"f".to_vec(), Val::Int(i32::try_from(d.below(3)).unwrap()))]),
    }
}

/// How many keys a seed's asks are drawn from.
#[derive(Clone, Copy, Debug)]
enum Keys {
    /// Nine: three partitions, each with its partition's own row and two
    /// more, so that writes meet often.
    Few,
    /// Three partitions of this many rows each, so that a step's new keys
    /// fill the key index's tables past what they start with, and the
    /// judge takes room for them before it finds them (`Index::reserve`).
    Many(u64),
}

/// A write: a key of `keys` across both slots, a field path, a set or
/// a remove, and a guard: none, the version the key had when this copy
/// last took it, or another. With `world`, no whole row is a text, as the
/// world makes none (crates/kernel/DESIGN.md 3.6): a field write on one
/// spreads its characters as `data` 5 does in the kernel, and the model's
/// path does not copy that.
fn change(d: &mut Draw, keys: Keys, versions: &[(Key, Version)], world: bool) -> Change {
    let partition = d.pick(&[b"p".as_slice(), b"q", b"r"]).to_vec();
    let row = match keys {
        Keys::Few => d.pick(&[None, Some(b"a".as_slice()), Some(b"b")]).map(<[u8]>::to_vec),
        Keys::Many(rows) => Some(format!("r{}", d.below(rows)).into_bytes()),
    };
    let key = Key { group: 1, partition, row };
    let taken = versions.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    // A first send refused moves no mark, so each later ask of its stream
    // in the step is a gap. On many keys most keys are new, so there a
    // field write goes only to a key taken before, and a guard is none or
    // the key's own version, or few asks would be taken.
    let many = matches!(keys, Keys::Many(_));
    let path = match d.below(10) {
        0..=4 => Vec::new(),
        _ if many && taken.is_none() => Vec::new(),
        5..=8 => vec![b"f".to_vec()],
        _ => vec![b"f".to_vec(), b"g".to_vec()],
    };
    let kind = match if d.below(10) < 7 { ChangeKind::Set(value(d)) } else { ChangeKind::Remove } {
        ChangeKind::Set(Val::Text(_)) if world && path.is_empty() => ChangeKind::Set(Val::Null),
        kind => kind,
    };
    let known = taken.unwrap_or_default();
    let guard = match d.below(8) {
        0..=4 => Guard::None,
        5 | 6 => Guard::Version(known),
        _ if many => Guard::None,
        _ => Guard::Version(Version { epoch: 0, seq: d.below(known.seq + 2) }),
    };
    Change { key, path, kind, guard }
}

/// How a run draws its asks: the keys, whether no whole row is a text, as
/// in the world, whether calls come among the writes, and whether the
/// calls handed up get hand-ins.
#[derive(Clone, Copy, Debug)]
struct Asks {
    keys: Keys,
    world: bool,
    calls: bool,
    hands: bool,
}

/// The next ask of a seed: on one of three streams, a new write right after
/// the stream's mark most often; else a write past a gap, or a copy of one
/// sent before. Now and then the writer raises its floor, so that kept
/// answers are dropped and a copy of one is answered `skipped`. With
/// calls, one new ask in five is a call on the key drawn, so a copy of one
/// sent before is now and then a copy of a call.
fn ask(d: &mut Draw, how: Asks, writers: &mut [Writer1], versions: &[(Key, Version)], link: &mut u64) -> Ask {
    let Asks { keys, world, calls, .. } = how;
    let s = d.below(u64::try_from(writers.len()).unwrap());
    let stream = s + 1;
    let w = &mut writers[usize::try_from(s).unwrap()];
    let r = d.below(100);
    if r < 20 && !w.sent.is_empty() {
        let at = usize::try_from(d.below(u64::try_from(w.sent.len()).unwrap())).unwrap();
        w.sent[at].copy += 1;
        return w.sent[at].clone();
    }
    let (number, before) = if r < 27 { (w.mark + 2, w.mark + 1) } else { (w.mark + 1, w.mark) };
    if d.below(6) == 0 {
        w.floor = w.floor.max(d.below(w.mark + 1));
    }
    *link += 1;
    let origin = u32::try_from(stream).unwrap();
    // Without calls no draw is made here, so a seed's writes are the same
    // as before calls came.
    let body = if calls && d.below(5) == 0 {
        let path = Some(change(d, keys, versions, world).key);
        AskBody::Call(Call { method: Method::Empty, path, other: None, pick: 0 })
    } else {
        AskBody::Write(change(d, keys, versions, world))
    };
    let a = Ask {
        group: 1,
        origin,
        reply: origin,
        relayed: false,
        session: stream,
        link_ask: *link,
        copy: 0,
        writer: Writer::Session(stream),
        inside: None,
        stream,
        number,
        before,
        floor: w.floor.min(before),
        body,
    };
    w.sent.push(a.clone());
    a
}

/// A cursor over the model's bytes (the header of `lead_path.rs`).
struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cur<'_> {
    fn byte(&mut self) -> u8 {
        self.at += 1;
        self.b[self.at - 1]
    }

    fn fixed(&mut self, n: usize) -> u64 {
        let v = self.b[self.at..self.at + n].iter().rev().fold(0u64, |v, x| (v << 8) | u64::from(*x));
        self.at += n;
        v
    }

    /// Reads one item with the plain codec's reader.
    fn read<T>(&mut self, f: impl FnOnce(&mut Reader<'_>) -> T) -> T {
        let mut r = Reader::new(&self.b[self.at..]);
        let v = f(&mut r);
        self.at = self.b.len() - usize::try_from(r.left()).unwrap();
        v
    }

    fn varint(&mut self) -> u64 {
        self.read(|r| r.varint().expect("a varint"))
    }

    fn steps(&mut self) -> Vec<Step> {
        let n = self.varint();
        (0..n).map(|_| Step::Text(self.read(|r| r.bytes().expect("a step")))).collect()
    }
}

/// The model's batch as SHAPES's records, each as SHAPES 5.2 writes it,
/// one after another, and how many.
fn records_of(model: &[u8]) -> (Vec<u8>, u32) {
    let mut c = Cur { b: model, at: 0 };
    let _time = c.fixed(8);
    let count = c.fixed(4);
    let mut out = Vec::new();
    for _ in 0..count {
        let len = usize::try_from(c.varint()).unwrap();
        let end = c.at + len;
        let kind = c.byte();
        let seq = c.varint();
        let numbers = Some(Numbers { stream: c.fixed(8), number: c.varint(), floor: c.varint() });
        let rows = c.steps();
        let body = match (kind >> 2) & 7 {
            0 => {
                let remove = kind & 3 == 2;
                let path = c.steps();
                let value = (!remove).then(|| c.read(|r| r.value().expect("a value")));
                let ty = if remove { Type::Remove } else { Type::Update };
                Body::Change(sim::lead_plain_shapes::Change { ty, rows, path, at: None, value })
            }
            1 => {
                let o = match c.byte() {
                    1 => Outcome::Refusal(c.byte()),
                    2 => Outcome::Nothing,
                    3 => Outcome::CallTaken,
                    n => panic!("outcome {n} is not a write's or a call's take"),
                };
                Body::Outcome(rows, o)
            }
            k => panic!("record kind {k}"),
        };
        assert_eq!(c.at, end, "a record's length");
        put_record(&mut out, &Record { seq, more: Vec::new(), numbers, mark: false, body, tail: Vec::new() });
    }
    assert_eq!(c.at, model.len(), "bytes after the records");
    (out, u32::try_from(count).unwrap())
}

/// A key's bytes in the model's form as SHAPES's row-key list.
fn key_out(model: &[u8]) -> Vec<u8> {
    let mut c = Cur { b: model, at: 0 };
    let steps = c.steps();
    assert_eq!(c.at, model.len(), "bytes after a key");
    let mut out = Vec::new();
    put_steps(&mut out, &steps);
    out
}

/// A path's log end as a sorted list, its keys in SHAPES's form.
fn end_of<P: Path>(p: &P, model: bool) -> Vec<EndItem> {
    let mut items = Vec::new();
    p.log_end(&mut |i| {
        items.push(match i {
            EndItem::Row { key, version, here, overlay } if model => {
                EndItem::Row { key: key_out(&key), version, here, overlay }
            }
            other => other,
        });
    });
    items.sort();
    items
}

/// The two paths of one copy that leads in term 1 with nothing applied:
/// the model's and the kernel's, both under `kag-c0`, or under the control
/// `ka-c0` in a copy of this binary made for it ([`option`]). With calls
/// the model runs with the table dial off, as on every kernel run.
fn leaders(calls: bool) -> (ModelPath, KernelPath) {
    let mut m = ModelPath::new_copy(0, 1, option());
    if calls {
        m.set_call_table(false);
    }
    m.gained(1, &[]);
    let mut k = KernelPath::new_copy(0, 1, option());
    k.gained(1, &[]);
    (m, k)
}

/// A take on both paths: both hand up the same calls, in the order taken.
/// The stand-in runs each from now. Gives how many.
fn take_both(m: &mut ModelPath, k: &mut KernelPath, si: &mut StandIn, at: &str) -> u64 {
    let (mt, kt) = (m.take(), k.take());
    assert_eq!(kt.calls, mt.calls, "the calls a take hands up, {at}");
    let n = u64::try_from(kt.calls.len()).unwrap();
    si.runs.extend(kt.calls.into_iter().map(|up| (up.ask, false)));
    n
}

/// A key's version after a take of a write, as the test's writers know it.
fn note_version(versions: &mut Vec<(Key, Version)>, a: &Ask, j: &Judged) {
    if let (AskBody::Write(c), Verdict::Taken(v)) = (&a.body, j.verdict) {
        match versions.iter_mut().find(|(key, _)| *key == c.key) {
            Some((_, kept)) => *kept = v,
            None => versions.push((c.key.clone(), v)),
        }
    }
}

/// One seed's run: `n` asks, each judged by both paths and compared. With
/// `hands`, a hand-in follows an ask now and then.
fn run(seed: u64, n: u32, calls: bool, hands: bool, seen: &mut Seen) {
    let (mut m, mut k) = leaders(calls);
    seen.refused.clear();
    let mut d = Draw(seed);
    let mut writers: Vec<Writer1> = (0..3).map(|_| Writer1::default()).collect();
    let mut versions: Vec<(Key, Version)> = Vec::new();
    let mut link = 0;
    let (taken, up) = (seen.calls, seen.up);
    let how = Asks { keys: Keys::Few, world: false, calls, hands };
    let mut si = StandIn::default();
    for i in 0..n {
        let a = ask(&mut d, how, &mut writers, &versions, &mut link);
        let (mut mo, mut ko) = (Vec::new(), Vec::new());
        let mj = m.judge(&a, &mut mo);
        let kj = k.judge(&a, &mut ko);
        let at = format!("seed {seed}, ask {i}: {a:?}");
        assert_eq!(kj, mj, "the judgement, {at}");
        assert_eq!(ko, mo, "the answers given at once, {at}");
        assert_eq!(end_of(&k, false), end_of(&m, true), "the log end, {at}");
        assert_eq!(k.tally(), m.tally(), "the counts, {at}");
        note(seen, &mj, &a, &mo);
        seen.skipped += count_skipped(&mo);
        writers[usize::try_from(a.stream - 1).unwrap()].mark = mj.mark;
        note_version(&mut versions, &a, &mj);
        si.hold(&a, &mj, seen);
        si.judged(&a, &mj);
        if calls {
            seen.up += take_both(&mut m, &mut k, &mut si, &at);
        }
        // Without hand-ins no draw is made here.
        if hands && d.below(2) == 0 {
            hand_both(&mut d, how, &mut m, &mut k, &mut si, &mut versions, seen, &at);
        }
    }
    assert_eq!(seen.up - up, seen.calls - taken, "seed {seed}: each call taken went up once");
    // Both seal: the kernel's batch is the model's in SHAPES's bytes. Then
    // it commits on both, and each lets go the answers that waited in the
    // kernel, in order.
    let (open, count) = k.open();
    let mut waiting = Vec::new();
    k.waiting(&mut waiting);
    let (mut let_go, mut sent) = (Vec::new(), Vec::new());
    // The first seal: writer time is the clock it is given.
    let clock = Draw(seed ^ CLOCKS).below(20);
    match m.batch(clock) {
        Some(model) => {
            let (bytes, n) = records_of(&model);
            assert_eq!(count, n, "seed {seed}: the open batch's records");
            assert!(open == bytes, "seed {seed}: the open batch's bytes");
            let sealed = k.batch(clock).expect("the kernel seals a batch");
            same_batch(&sealed, &bytes, n, 1, clock, &format!("seed {seed}"));
            m.appended(1, 1);
            k.appended(1, 1);
            m.committed(1, &mut let_go);
            k.committed(1, &mut sent);
        }
        None => {
            assert_eq!(count, 0, "seed {seed}: the model has no batch");
            assert_eq!(k.batch(clock), None, "seed {seed}: nor has the kernel");
        }
    }
    let waited = same_let_go(&sent, &let_go, &mut si, seen, &format!("seed {seed}: the commit"));
    assert_eq!(waiting, waited, "seed {seed}: the answers waiting for the commit");
    assert_eq!(end_of(&k, false), end_of(&m, true), "seed {seed}: the log end after the commit");
    seen.records += u64::from(count);
    seen.waiting += u64::try_from(waiting.len()).unwrap();
    seen.skipped += count_skipped(&waiting);
}

fn count_skipped(out: &[AnswerOut]) -> u64 {
    u64::try_from(out.iter().filter(|o| o.answer.skipped).count()).unwrap()
}

/// Counts what one judgement was, by the model's word.
fn note(seen: &mut Seen, j: &Judged, a: &Ask, out: &[AnswerOut]) {
    // An ask refused `retry` when last judged: refused again, or judged by
    // the steps below now that the run is not live.
    let id = (a.session, a.link_ask);
    let again = seen.refused.iter().position(|r| *r == id);
    if let (Some(i), false) = (again, j.verdict == Verdict::Retry) {
        seen.refused.remove(i);
        seen.retry_then_taken += u64::from(matches!(j.verdict, Verdict::Taken(_) | Verdict::Call));
    }
    match j.verdict {
        Verdict::Taken(_) => seen.taken += 1,
        Verdict::Nothing(_) => seen.nothing += 1,
        Verdict::Gap => {
            assert_eq!(out.first().map(|o| o.answer.code), Some(GAP), "gap goes at once");
            seen.gap += 1;
            seen.call_gap += u64::from(a.body.is_call());
        }
        Verdict::Conflict(_) if j.logged() => seen.conflict_logged += 1,
        Verdict::Conflict(_) => seen.conflict_first += 1,
        Verdict::Refused(ABSENT_ROW) if j.logged() => seen.absent_logged += 1,
        Verdict::Refused(ABSENT_ROW) => seen.absent_first += 1,
        Verdict::Refused(BAD_SHAPE) if j.logged() => seen.shape_logged += 1,
        Verdict::Refused(BAD_SHAPE) => seen.shape_first += 1,
        Verdict::Repeat => {
            seen.repeat += 1;
            if a.body.is_call() {
                seen.call_waits += u64::from(out.is_empty());
                seen.call_at_once += u64::from(!out.is_empty());
            }
        }
        Verdict::Call => {
            assert!(a.body.is_call() && out.is_empty(), "a call's take answers nothing, {a:?}");
            seen.calls += 1;
        }
        Verdict::Retry => {
            assert_eq!(out.iter().map(|o| o.answer.code).collect::<Vec<u8>>(), [RETRY], "retry goes at once");
            seen.retry_call += u64::from(a.body.is_call());
            seen.retry_write += u64::from(!a.body.is_call());
            match again {
                Some(_) => seen.retry_again += 1,
                None => seen.refused.push(id),
            }
        }
        v => panic!("the model judged {v:?} for {a:?}"),
    }
}

#[test]
fn the_kernels_judge_gives_the_models_answers_and_records() {
    let mut seen = Seen::default();
    for seed in 1..=60 {
        run(seed, 160, false, false, &mut seen);
    }
    let kinds = [
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("gap", seen.gap),
        ("conflict, first sent", seen.conflict_first),
        ("conflict, resent and logged", seen.conflict_logged),
        ("absent-row, first sent", seen.absent_first),
        ("absent-row, resent and logged", seen.absent_logged),
        ("bad-shape, first sent", seen.shape_first),
        ("bad-shape, resent and logged", seen.shape_logged),
        ("a repeat", seen.repeat),
        ("a repeat answered skipped", seen.skipped),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?}");
    }
}

/// A path's applied rows, sorted, their keys in SHAPES's form.
fn rows_of<P: Path>(p: &P, model: bool) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
    let mut rows = Vec::new();
    p.rows(&mut |k, v, b| rows.push((if model { key_out(k) } else { k.to_vec() }, v, b.to_vec())));
    rows.sort();
    rows
}

/// A path's applied tables, sorted.
fn table_of<P: Path>(p: &P) -> Vec<TableItem> {
    let mut items = Vec::new();
    p.table(&mut |t| items.push(t));
    items.sort();
    items
}

/// The kernel's sealed batch `sealed` against the model's records
/// `records`, `count` of them from offset `base`, stamped with writer time
/// `time`: byte for byte the plain codec's batch of them, and read back by
/// its strict read.
fn same_batch(sealed: &[u8], records: &[u8], count: u32, base: u64, time: u64, at: &str) {
    let mut r = Reader::new(records);
    let list: Vec<Record> = (0..count).map(|_| r.record().expect("a record")).collect();
    let head = Head { resource: RESOURCE, group: 1, term: 1, base, time };
    assert!(sealed == put_batch(&head, &list).as_slice(), "{at}: the kernel's batch is the plain codec's");
    let (read, back) = read_batch(sealed).expect("the kernel's batch reads strictly in the plain codec");
    assert_eq!((read, back), (head, list), "{at}: the kernel's batch read back");
}

/// The two paths agree on all a check compares after a step or an apply.
fn agree(m: &ModelPath, k: &KernelPath, at: &str) {
    assert_eq!(end_of(k, false), end_of(m, true), "the log end, {at}");
    assert_eq!(k.applied(), m.applied(), "the applied index, {at}");
    assert_eq!(rows_of(k, false), rows_of(m, true), "the applied rows, {at}");
    assert_eq!(table_of(k), table_of(m), "the applied tables, {at}");
    assert_eq!(k.tally(), m.tally(), "the counts, {at}");
}

/// A batch both paths sealed, as each applies it: the model's entry, and
/// the kernel's, the same records in SHAPES's bytes.
struct Sealed {
    model: LogEntry,
    kernel: LogEntry,
}

/// What the run in steps saw, summed over seeds.
#[derive(Default, Debug)]
struct Stepped {
    /// Steps of more than one ask.
    many: u64,
    /// Applies made while later asks were already judged.
    behind: u64,
    /// Judgements of a key whose log end differed from its applied facts.
    end_differs: u64,
    /// Judgements of a key only the overlay held.
    overlay_only: u64,
    /// The most keys the kernel's log end held at once, as rows: past 4
    /// for each of the key index's 64 tables, at least one table grew.
    most_keys: u64,
    /// Seals given a clock below the last writer time.
    back: u64,
}

/// The batches both paths sealed so far, as the test reckons them.
struct Seals {
    /// The records sealed: the next batch starts after them.
    records: u32,
    /// The last entry appended.
    index: u64,
    /// The last batch's writer time: never back, so the largest clock a
    /// seal was given so far (`writer-time.3`).
    time: u64,
    /// The clock each seal is given, from the seed. It goes back now and
    /// then, below the last writer time, as the median of the members'
    /// clocks can, across a change of leader too.
    clocks: Draw,
    /// Seals given a clock below the last writer time.
    back: u64,
}

impl Seals {
    fn new(seed: u64) -> Self {
        Seals { records: 0, index: 0, time: 0, clocks: Draw(seed ^ CLOCKS), back: 0 }
    }

    /// The next seal's clock: from 4 below the last writer time to 7
    /// above it.
    fn clock(&mut self) -> u64 {
        (self.time + self.clocks.below(12)).saturating_sub(4)
    }
}

/// Both paths seal what they judged since their last batch, given the
/// same clock: the kernel's batch is the model's records in SHAPES's
/// bytes, stamped with the larger of the clock and the last writer time.
/// Both append it as the next entry. None when neither had a record.
fn seal_both(m: &mut ModelPath, k: &mut KernelPath, seals: &mut Seals, at: &str) -> Option<Sealed> {
    let (open, count) = k.open();
    let clock = seals.clock();
    let Some(model) = m.batch(clock) else {
        assert_eq!((count, k.batch(clock)), (0, None), "{at}: the kernel has no batch either");
        return None;
    };
    let (bytes, n) = records_of(&model);
    assert!(open == bytes && count == n, "{at}: the open batch holds the model's next records");
    let data = k.batch(clock).expect("the kernel seals a batch");
    seals.back += u64::from(clock < seals.time);
    seals.time = seals.time.max(clock);
    same_batch(&data, &bytes, n, u64::from(seals.records) + 1, seals.time, &format!("{at}, clock {clock}"));
    seals.records += n;
    seals.index += 1;
    let index = seals.index;
    m.appended(index, 1);
    k.appended(index, 1);
    agree(m, k, &format!("{at}, sealed"));
    Some(Sealed { model: LogEntry { index, term: 1, data: model }, kernel: LogEntry { index, term: 1, data } })
}

/// Entries up to `index` commit on both paths, which let go the same
/// answers: those that waited in the same order, then the calls whose
/// handler ended (`same_let_go`). Gives those that waited.
fn commit_both(
    m: &mut ModelPath,
    k: &mut KernelPath,
    index: u64,
    si: &mut StandIn,
    seen: &mut Seen,
    at: &str,
) -> Vec<AnswerOut> {
    let (mut let_go, mut sent) = (Vec::new(), Vec::new());
    m.committed(index, &mut let_go);
    k.committed(index, &mut sent);
    let waited = same_let_go(&sent, &let_go, si, seen, &format!("{at}: the commit"));
    agree(m, k, &format!("{at}, committed"));
    waited
}

/// One seed's run in steps: `steps` steps of one to `most` asks drawn as
/// `how` says, with seals and applies of part of what was judged between
/// them.
fn run_steps(seed: u64, steps: u32, how: Asks, most: u64, seen: &mut Seen, stepped: &mut Stepped) {
    let Asks { keys, calls, hands, .. } = how;
    let (mut m, mut k) = leaders(calls);
    seen.refused.clear();
    let (taken, up) = (seen.calls, seen.up);
    let mut si = StandIn::default();
    let mut d = Draw(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut writers: Vec<Writer1> = (0..3).map(|_| Writer1::default()).collect();
    let mut versions: Vec<(Key, Version)> = Vec::new();
    let mut link = 0;
    let mut seals = Seals::new(seed);
    let mut pending: Vec<Sealed> = Vec::new();
    for step in 0..steps {
        let n = 1 + d.below(most);
        let mut asks = Vec::new();
        for _ in 0..n {
            let a = ask(&mut d, how, &mut writers, &versions, &mut link);
            // In a step the writer sends on as if each ask before were
            // taken: a new number after its last.
            let w = &mut writers[usize::try_from(a.stream - 1).unwrap()];
            if a.copy == 0 && a.before == w.mark {
                w.mark = a.number;
            }
            asks.push(a);
        }
        stepped.many += u64::from(n > 1);
        // The model's answers given at once, each ask's apart.
        let mut each: Vec<Vec<AnswerOut>> = Vec::new();
        let mj: Vec<Judged> = asks
            .iter()
            .map(|a| {
                let mut out = Vec::new();
                let j = m.judge(a, &mut out);
                each.push(out);
                j
            })
            .collect();
        let mo: Vec<AnswerOut> = each.concat();
        let mut ko = Vec::new();
        let kj = k.judge_all(&asks, &mut ko);
        let at = format!("{keys:?}, seed {seed}, step {step}: {asks:?}");
        assert_eq!(kj, mj, "the judgements, {at}");
        assert_eq!(ko, mo, "the answers given at once, {at}");
        agree(&m, &k, &at);
        let rows = end_of(&k, false).iter().filter(|i| matches!(i, EndItem::Row { .. })).count();
        stepped.most_keys = stepped.most_keys.max(u64::try_from(rows).unwrap());
        // Each writer's mark as the last of its asks' judgements left it;
        // each key's version as the last take left it.
        for ((a, j), out) in asks.iter().zip(&mj).zip(&each) {
            note(seen, j, a, out);
            writers[usize::try_from(a.stream - 1).unwrap()].mark = j.mark;
            note_version(&mut versions, a, j);
            si.hold(a, j, seen);
            si.judged(a, j);
        }
        seen.skipped += count_skipped(&mo);
        if calls {
            seen.up += take_both(&mut m, &mut k, &mut si, &at);
        }
        // Now and then the stand-in hands a turn in, or two. Without
        // hand-ins no draw is made here.
        for _ in 0..if hands { d.below(3) } else { 0 } {
            let at = format!("{keys:?}, seed {seed}, step {step}");
            hand_both(&mut d, how, &mut m, &mut k, &mut si, &mut versions, seen, &at);
            agree(&m, &k, &format!("{at}, after a hand-in"));
        }
        // Now and then both seal what they judged since their last batch.
        if d.below(3) == 0 {
            let at = format!("seed {seed}, step {step}");
            if let Some(sealed_now) = seal_both(&mut m, &mut k, &mut seals, &at) {
                pending.push(sealed_now);
            }
        }
        // Now and then the oldest batch sealed commits and is applied on
        // both.
        if d.below(3) == 0 && !pending.is_empty() {
            let b = pending.remove(0);
            stepped.behind += u64::from(!pending.is_empty() || k.open().1 > 0);
            let at = format!("seed {seed}, step {step}: entry {}", b.model.index);
            commit_both(&mut m, &mut k, b.model.index, &mut si, seen, &at);
            m.apply(&b.model);
            k.apply(&b.kernel);
            agree(&m, &k, &format!("{at}, applied"));
        }
    }
    // The rest is sealed and appended; nothing more is applied. Then
    // everything commits on both, and the answers each lets go are those
    // waiting in the kernel, in order.
    let _ = seal_both(&mut m, &mut k, &mut seals, &format!("seed {seed}, the last seal"));
    let mut waiting = Vec::new();
    k.waiting(&mut waiting);
    let let_go = commit_both(&mut m, &mut k, seals.index, &mut si, seen, &format!("seed {seed}, the last commit"));
    assert_eq!(waiting, let_go, "seed {seed}: the answers waiting for the commit");
    assert_eq!(seen.up - up, seen.calls - taken, "seed {seed}: each call taken went up once");
    let t = k.tally();
    stepped.end_differs += t.end_differs;
    stepped.overlay_only += t.overlay_only;
    stepped.back += seals.back;
    seen.records += u64::from(seals.records);
    seen.waiting += u64::try_from(waiting.len()).unwrap();
    seen.skipped += count_skipped(&waiting);
}

#[test]
fn steps_of_asks_and_applies_of_part_give_the_models_answers_and_rows() {
    let mut seen = Seen::default();
    let mut stepped = Stepped::default();
    for seed in 1..=60 {
        run_steps(
            seed,
            40,
            Asks { keys: Keys::Few, world: true, calls: false, hands: false },
            8,
            &mut seen,
            &mut stepped,
        );
    }
    let kinds = [
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("gap", seen.gap),
        ("conflict, first sent", seen.conflict_first),
        ("conflict, resent and logged", seen.conflict_logged),
        ("absent-row, first sent", seen.absent_first),
        ("absent-row, resent and logged", seen.absent_logged),
        ("bad-shape, first sent", seen.shape_first),
        ("bad-shape, resent and logged", seen.shape_logged),
        ("a repeat", seen.repeat),
        ("a repeat answered skipped", seen.skipped),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
        ("a step of several asks", stepped.many),
        ("an apply behind the asks judged", stepped.behind),
        ("a log end ahead of the applied facts", stepped.end_differs),
        ("a key only the overlay held", stepped.overlay_only),
        ("a seal given a clock below the last writer time", stepped.back),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?} {stepped:?}");
    }
}

#[test]
fn steps_of_many_asks_on_many_keys_give_the_models_answers_and_rows() {
    // Steps of up to 64 asks on 1,200 keys: a step's new keys fill tables
    // past the 4 keys each holds at its start, so the judge takes room for
    // them before it finds them, and finds each again in the same step.
    // The model's path has no tables, so a table grown wrong or an entry
    // put twice shows as an answer, a record or a row that differs.
    let mut seen = Seen::default();
    let mut stepped = Stepped::default();
    for seed in 1..=8 {
        run_steps(
            seed,
            200,
            Asks { keys: Keys::Many(400), world: true, calls: false, hands: false },
            64,
            &mut seen,
            &mut stepped,
        );
    }
    let kinds = [
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("a repeat", seen.repeat),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
        ("a step of several asks", stepped.many),
        ("an apply behind the asks judged", stepped.behind),
        ("a log end ahead of the applied facts", stepped.end_differs),
        ("a key only the overlay held", stepped.overlay_only),
        ("a seal given a clock below the last writer time", stepped.back),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?} {stepped:?}");
    }
    assert!(
        stepped.most_keys > 4 * 64,
        "no table had to grow: at most {} keys at once {seen:?} {stepped:?}",
        stepped.most_keys
    );
}

#[test]
fn calls_and_copies_of_taken_calls_give_the_models_answers_and_records() {
    // Step D1: both runs again, with calls among the writes, against the
    // model's path with the table dial off (`leaders`). Since step D3 an
    // ask behind a live call is refused `retry` in both.
    let mut seen = Seen::default();
    let mut stepped = Stepped::default();
    for seed in 1..=60 {
        run(seed, 160, true, false, &mut seen);
    }
    assert_eq!(seen.call_at_once, 0, "nothing commits in the first run, so every copy of a call waits");
    for seed in 1..=60 {
        run_steps(
            seed,
            40,
            Asks { keys: Keys::Few, world: true, calls: true, hands: false },
            8,
            &mut seen,
            &mut stepped,
        );
    }
    let mut kinds = vec![
        ("a call taken", seen.calls),
        ("a call handed up", seen.up),
        ("a call refused gap", seen.call_gap),
        ("a copy of a call that waits for the take record's commit", seen.call_waits),
        ("a copy of a call told at once, after that commit", seen.call_at_once),
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("gap", seen.gap),
        ("conflict, first sent", seen.conflict_first),
        ("conflict, resent and logged", seen.conflict_logged),
        ("absent-row, first sent", seen.absent_first),
        ("absent-row, resent and logged", seen.absent_logged),
        ("bad-shape, first sent", seen.shape_first),
        ("bad-shape, resent and logged", seen.shape_logged),
        ("a repeat", seen.repeat),
        ("a repeat answered skipped", seen.skipped),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
        ("a step of several asks", stepped.many),
        ("an apply behind the asks judged", stepped.behind),
        ("a log end ahead of the applied facts", stepped.end_differs),
        ("a key only the overlay held", stepped.overlay_only),
    ];
    kinds.extend(retry_kinds(&seen, false));
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?} {stepped:?}");
    }
}

#[test]
fn hand_ins_ends_and_throws_give_the_models_answers_and_records() {
    // Step D2: both runs again, with hand-ins of the calls handed up,
    // against the model's path with the table dial off (`leaders`). A
    // handler ends here, so an ask refused `retry` is taken when sent
    // again after it.
    let mut seen = Seen::default();
    let mut stepped = Stepped::default();
    for seed in 1..=60 {
        run(seed, 160, true, true, &mut seen);
    }
    assert_eq!(seen.hand_refused_now, 0, "nothing commits in the first run, so a refusal waits once a record is there");
    for seed in 1..=120 {
        let how = Asks { keys: Keys::Few, world: true, calls: true, hands: true };
        run_steps(seed, 60, how, 6, &mut seen, &mut stepped);
    }
    let mut kinds = vec![
        ("a hand-in judged", seen.hands),
        ("a handed-in write taken", seen.hand_taken),
        ("a handed-in remove of nothing", seen.hand_nothing),
        ("a handed-in write refused at once", seen.hand_refused_now),
        ("a handed-in write refused, its answer waiting", seen.hand_refused_waits),
        ("a late hand-in for a call that was answered", seen.late_left),
        ("a late hand-in for a call never taken", seen.late_stray),
        ("a call answered in its last hand-in's step", seen.ends_now),
        ("a call answered at a later commit", seen.ends_committed),
        ("a call that threw", seen.threw),
        ("a commit that answered two calls", seen.ends_together),
        ("a hand-in after the handler's end", seen.after_end),
        ("a call taken", seen.calls),
        ("a call handed up", seen.up),
        ("a copy of a call that waits for the take record's commit", seen.call_waits),
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("gap", seen.gap),
        ("a repeat", seen.repeat),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
        ("an apply behind the asks judged", stepped.behind),
        ("a log end ahead of the applied facts", stepped.end_differs),
        ("a key only the overlay held", stepped.overlay_only),
    ];
    kinds.extend(retry_kinds(&seen, true));
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?} {stepped:?}");
    }
}

/// Step D3's kinds, which a run with calls must see. Under `kag-c0`: a
/// write and a call refused `retry` behind a live call, a copy of one
/// refused again and, with `ends`, where handlers end, a refused ask
/// taken when sent again. Under the control `ka-c0` no ask is refused so
/// (`StandIn::hold`), and an ask behind a live call must have been judged
/// by the steps below.
fn retry_kinds(seen: &Seen, ends: bool) -> Vec<(&'static str, u64)> {
    if control() {
        assert_eq!(seen.retry_write + seen.retry_call, 0, "the control refuses no ask retry: {seen:?}");
        return vec![("an ask behind a live call judged by the steps below, as the control does", seen.behind_judged)];
    }
    assert_eq!(seen.behind_judged, 0, "under kag-c0 no ask behind a live call is judged further: {seen:?}");
    let mut kinds = vec![
        ("a write refused retry behind a live call", seen.retry_write),
        ("a call refused retry behind a live call", seen.retry_call),
        ("a copy of an ask refused retry, refused again", seen.retry_again),
    ];
    if ends {
        kinds.push(("an ask refused retry that is taken when sent again", seen.retry_then_taken));
    }
    kinds
}

/// The tests with calls, by name: each runs again as the control.
const WITH_CALLS: [&str; 2] = [
    "calls_and_copies_of_taken_calls_give_the_models_answers_and_records",
    "hand_ins_ends_and_throws_give_the_models_answers_and_records",
];

#[test]
fn the_runs_with_calls_agree_as_the_control_ka_c0_too() {
    // Step D3: each run with calls or hand-ins is made again with both
    // paths under the control `ka-c0`, whose judge is `kag-c0`'s without
    // the `retry` behind a live call. The kernel's path runs the control
    // with `stream-numbers.16` switched off, and the switch is one for a
    // process: so each run is made in a copy of this test binary, alone on
    // one thread. There no ask is refused `retry`, every other kind must
    // still come, and asks behind a live call must be judged by the steps
    // below.
    if control() {
        return;
    }
    for name in WITH_CALLS {
        let out = std::process::Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", name, "--test-threads", "1"])
            .env(CONTROL, "1")
            .env_remove("RULE_OFF")
            .env_remove("RULE_HIT_FILE")
            .output()
            .expect("a copy of this test binary runs");
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && text.contains("test result: ok. 1 passed;"), "{name} as the control:\n{text}");
    }
}
