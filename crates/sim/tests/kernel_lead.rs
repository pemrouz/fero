//! The kernel's gain, loss, dropped proposal and cut against the model's,
//! on seeded runs of two copies.
//!
//! Each seed runs two copies of one group, and each copy runs on both
//! paths, the model's and the kernel's, given the same inputs. A copy's
//! log is kept here as Raft would keep it: the entries it holds, each with
//! the model's bytes and the kernel's. One copy leads at a time, or none.
//! Each step draws one thing to do:
//! - the leader judges a few writes on three streams, drawn as the seeded
//!   judge test draws them (new writes, resends, gaps, stale guards,
//!   removes, floors raised), so that answers wait on the tail;
//! - the leader seals and appends its batch, or seals and has it dropped,
//!   named for a transfer to the other copy or for no leader; now and then
//!   it judges a few more writes between the seal and the append or the
//!   drop, which the world never does;
//! - the follower takes the leader's log: where its own differs, it is cut
//!   there first;
//! - the entries both logs hold, up to one of the leader's term, commit;
//!   each copy is told the commit index, as the world tells every copy,
//!   and applies part or all of what has committed;
//! - the leader loses, and a copy, either one, gains in the next term with
//!   its log past what it applied as the tail, then appends its own empty
//!   entry.
//!
//! After each step both paths of each copy must agree on the answers given,
//! the applied index, the applied rows and tables and what they counted;
//! and the leader's two paths on the whole log end. A copy that does not
//! lead is not compared at its log end: the model clears its stream table
//! there at a loss, and the kernel puts back the applied one.
//!
//! Between a seal and its append or drop, both paths rest a write judged
//! there on the open batch, not the sealed one, and a drop answers it and
//! clears the open batch's records (crates/kernel/DESIGN.md 2.7). The test
//! counts the gains with records to fold, the gains of a copy that led
//! before, the losses with answers waiting, the drops of each kind, the
//! asks judged between a seal and its append, and between a seal and its
//! drop, the cuts, the cuts of entries the copy wrote itself and a
//! leader's applies from bytes and from tail rows, and fails if one never
//! came.
//!
//! Since step D1 the same run is made again with calls among the writes
//! (the kernel's design, 2.5 and 2.7). The model's path then runs with
//! the table dial off, as every kernel run has it. A loss answers each
//! running call `unknown` after the answers that waited; a dropped batch
//! answers `unknown` each call whose take record it or the open batch
//! held, and a copy of a call that waited on them, while a write's answer
//! names the target; a follower applies take records from bytes and a
//! gain folds them. Both paths must give the same answers: those that
//! waited in the same order, and the running calls' own as a set, since
//! the kernel gives them in the order taken and the model in the order of
//! its table. Now and then each copy takes, and both paths must hand up
//! the same calls, so a call whose take record was dropped before a take
//! goes up on neither. The test counts each kind and fails if one never
//! came.
//!
//! Since step D2 the run is made a third time with hand-ins of the calls
//! handed up (the kernel's design, 2.5 and 2.7). The test stands in for
//! each server's main thread: it keeps the calls a copy's takes handed up
//! and, now and then, hands in a turn of one: up to three writes, numbered
//! by the server's own count, and an outcome: the handler goes on, ends
//! with a value, or throws. A hand-in goes to the copy that handed the
//! call up, whether it still leads or not, and now and then names a call
//! no copy took, or a call that ended before. Both paths must judge each
//! handed-in write alike and drop the same hand-ins as late; give the same
//! answers at once, in the same order; let go the same answers at a
//! commit, those that waited in the same order and the calls' own at
//! their end as a set, each with its return value; and at a loss and a
//! drop answer `unknown` the same handed-in writes and calls. A call
//! whose handler ended and whose newest record is in an entry appended
//! waits through a drop, and is answered when that entry commits. The
//! test counts each kind and fails if one never came.
//!
//! The runs with calls and the runs with hand-ins are each made a second
//! time with the plain model beside both paths (the kernel's design, 2.5,
//! "The seeded lead test and the plain model"), its table dial off and,
//! since step D3, its `retry` on, as the model's path has them here. The
//! test drives it as the
//! world does: each ask and each hand-in with the judging copy's commit
//! index and its log past the plain model's base, each seal, append, drop,
//! commit and loss, and each entry once, the first time a copy applies it.
//! The kernel must give the plain model's judgement for each ask and each
//! handed-in write, its batch at each seal, byte for byte, and its answers
//! at once, at a commit, at a drop and at a loss, as sets, as the world's
//! `answers` monitor compares them. The plain model builds a copy's log
//! end from the log the copy holds, so it cannot judge between a seal and
//! its append or drop, where the sealed batch is in no log; the world
//! judges nothing there. So these runs judge nothing there, and the runs
//! without the plain model, which do, stay as they are. Each seed of a
//! run with the plain model draws from a stream of its own. Every kind a
//! run without the plain model must see, its run with it must see too,
//! but for the asks judged between a seal and its append or drop.
//!
//! Since step D3 both paths run under `kag-c0` in every run (the kernel's
//! design, 2.5, "`retry` behind a live call"). A later ask of a writer to
//! a partition where its call still runs on the leader, a write or a
//! call, is refused `retry` at once and changes nothing. A copy of it is
//! judged afresh: refused again while the run is live, and judged by the
//! steps below once the handler ended or the run left, at a loss or at a
//! drop. Each run with calls counts a write refused so, a call refused
//! so, a copy refused again and a refused ask that is taken when sent
//! again, and fails if one never came. The test also reckons the rule
//! itself, from the calls it reckons as running on the leader and not
//! ended: an ask past the stream check must be refused `retry` when it is
//! behind a live call, and never else.
//!
//! Each run with calls or hand-ins is made again as the control `ka-c0`,
//! whose judge is `kag-c0`'s without that refusal: both paths run under
//! it, the kernel's with `stream-numbers.16` switched off for the whole
//! run, and the plain model beside with its `retry` off. The switch is
//! one for a process, so the control's runs are made in a copy of this
//! test binary, alone on one thread
//! (`the_runs_with_calls_agree_as_the_control_ka_c0_too`). There no ask
//! is refused `retry`, every other kind must still come, and an ask
//! behind a live call must have been judged by the steps below.
//!
//! It names no `wire` or `kernel` item: the kernel is reached through its
//! path, and a key's bytes through the plain codec.

use sim::lead::{
    AnswerOut, Ask, AskBody, Call, Change, ChangeKind, EndItem, Guard, HandIn, HandOutcome, Judged, Key, LogEntry,
    Method, Path, Plantable, StreamOption, TableItem, Val, Verdict, Version, Writer, GROUPS,
};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;
use sim::lead_plain::Plain;
use sim::lead_plain_shapes::{put_steps, Reader, Step};

/// Set in a copy of this test binary that a test below makes: the copy
/// runs one test as the control `ka-c0`.
const CONTROL: &str = "SIM_KERNEL_LEAD_CONTROL";

/// Whether this process is such a copy.
fn control() -> bool {
    std::env::var_os(CONTROL).is_some()
}

/// The option both paths run under: `kag-c0`, and in a copy made for the
/// control, `ka-c0`.
fn option() -> StreamOption {
    StreamOption::parse(if control() { "ka-c0" } else { "kag-c0" }).expect("an option of the page's")
}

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

/// A value to write: an object with a field `f` most often, so that field
/// writes find one. No whole row is a text, as the world makes none.
fn value(d: &mut Draw) -> Val {
    match d.below(5) {
        0 => Val::Int(i32::try_from(d.below(5)).unwrap()),
        1 => Val::Null,
        2 => Val::Bool(d.below(2) == 1),
        _ => Val::Obj(vec![(b"f".to_vec(), Val::Int(i32::try_from(d.below(3)).unwrap()))]),
    }
}

/// A write on one of nine keys over both slots: a field path or none, a set
/// or a remove, and a guard: none, the version the key had when it was
/// last taken, or another.
fn change(d: &mut Draw, versions: &[(Key, Version)]) -> Change {
    let partition = d.pick(&[b"p".as_slice(), b"q", b"r"]).to_vec();
    let row = d.pick(&[None, Some(b"a".as_slice()), Some(b"b")]).map(<[u8]>::to_vec);
    let key = Key { group: 1, partition, row };
    let known = versions.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or_default();
    let path = match d.below(10) {
        0..=5 => Vec::new(),
        _ => vec![b"f".to_vec()],
    };
    let kind = if d.below(10) < 7 { ChangeKind::Set(value(d)) } else { ChangeKind::Remove };
    let guard = match d.below(8) {
        0..=4 => Guard::None,
        5 | 6 => Guard::Version(known),
        _ => Guard::Version(Version { epoch: 0, seq: d.below(known.seq + 2) }),
    };
    Change { key, path, kind, guard }
}

/// The next ask: on one of three streams, a new write right after the
/// stream's mark most often; else a write past a gap, or a copy of one sent
/// before. Now and then the writer raises its floor. With `calls`, one new
/// ask in five is a call on the key drawn, so a copy of one sent before is
/// now and then a copy of a call.
fn ask(d: &mut Draw, writers: &mut [Writer1], versions: &[(Key, Version)], link: &mut u64, calls: bool) -> Ask {
    let s = d.below(u64::try_from(writers.len()).unwrap());
    let stream = s + 1;
    let w = &mut writers[usize::try_from(s).unwrap()];
    let r = d.below(100);
    if r < 20 && !w.sent.is_empty() {
        let mut at = usize::try_from(d.below(u64::try_from(w.sent.len()).unwrap())).unwrap();
        // With calls, half the copies are of the writer's last ask, so
        // that a copy often meets a record not yet appended or committed.
        if calls && d.below(2) == 0 {
            at = w.sent.len() - 1;
        }
        w.sent[at].copy += 1;
        return w.sent[at].clone();
    }
    let (number, before) = if r < 25 { (w.mark + 2, w.mark + 1) } else { (w.mark + 1, w.mark) };
    if d.below(8) == 0 {
        w.floor = w.floor.max(d.below(w.mark + 1));
    }
    *link += 1;
    let origin = u32::try_from(stream).unwrap();
    // Without calls no draw is made here, so a seed's writes are the same
    // as before calls came.
    let body = if calls && d.below(5) == 0 {
        AskBody::Call(Call { method: Method::Empty, path: Some(change(d, versions).key), other: None, pick: 0 })
    } else {
        AskBody::Write(change(d, versions))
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

/// A key's bytes in the model's form as SHAPES's row-key list.
fn key_out(model: &[u8]) -> Vec<u8> {
    let mut r = Reader::new(model);
    let n = r.varint().expect("a count of steps");
    let steps: Vec<Step> = (0..n).map(|_| Step::Text(r.bytes().expect("a step"))).collect();
    assert_eq!(r.left(), 0, "bytes after a key");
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

/// One entry of a copy's log: its index and term, and its bytes as each
/// path writes them.
#[derive(Clone, PartialEq, Eq)]
struct Ent {
    index: u64,
    term: u64,
    model: Vec<u8>,
    kernel: Vec<u8>,
}

/// One copy, on both paths, with the log it holds.
struct Copy {
    m: ModelPath,
    k: KernelPath,
    log: Vec<Ent>,
}

impl Copy {
    /// Both paths run under `kag-c0`, or under the control `ka-c0` in a
    /// copy of this binary made for it ([`option`]). With calls the model
    /// runs with the table dial off, as on every kernel run.
    fn new(server: u32, calls: bool) -> Copy {
        let mut m = ModelPath::new_copy(server, 1, option());
        if calls {
            m.set_call_table(false);
        }
        Copy { m, k: KernelPath::new_copy(server, 1, option()), log: Vec::new() }
    }

    /// The log past `after`, as each path reads it: the model's, then the
    /// kernel's.
    fn tail(&self, after: u64) -> (Vec<LogEntry>, Vec<LogEntry>) {
        let past = self.log.iter().filter(|e| e.index > after);
        let m = past.clone().map(|e| LogEntry { index: e.index, term: e.term, data: e.model.clone() }).collect();
        let k = past.map(|e| LogEntry { index: e.index, term: e.term, data: e.kernel.clone() }).collect();
        (m, k)
    }

    fn last(&self) -> u64 {
        self.log.last().map_or(0, |e| e.index)
    }
}

/// The plain model beside both paths of both copies, in the runs that hold
/// the kernel to it too (the kernel's design, 2.5). The test drives it as
/// the world does: each ask and each hand-in with the judging copy's
/// commit index and its log past the plain model's base; each seal,
/// append, drop, commit and loss; and each entry once, the first time a
/// copy applies it. Its table dial is off and its `retry` behind a live
/// call on, as the model's path has them here; under the control its
/// `retry` is off.
struct Beside {
    p: Plain,
    /// The highest index folded into it.
    applied: u64,
}

impl Beside {
    fn new() -> Beside {
        let mut p = Plain::new(GROUPS, <KernelPath as Path>::BYTES);
        p.call_table(false);
        p.retry_behind_calls(!control());
        Beside { p, applied: 0 }
    }

    /// The log of copy `c` the plain model judges from, when that copy's
    /// commit index is `commit`: its entries past the plain model's base,
    /// in the kernel's bytes.
    fn tail(&self, c: &Copy, commit: u64) -> Vec<LogEntry> {
        let base = self.p.base(1, commit);
        let past = c.log.iter().filter(|e| e.index > base);
        past.map(|e| LogEntry { index: e.index, term: e.term, data: e.kernel.clone() }).collect()
    }

    /// Folds entry `index` the first time a copy applies it.
    fn apply(&mut self, index: u64, data: &[u8]) {
        if index > self.applied {
            self.p.apply(1, index, data);
            self.applied = index;
        }
    }
}

/// Answers as a set: the plain model's are compared so, as the world's
/// `answers` monitor compares them.
fn as_set(out: &[AnswerOut]) -> Vec<AnswerOut> {
    let mut set = out.to_vec();
    set.sort();
    set
}

/// A copy's number as the plain model names a server.
fn server(n: usize) -> u32 {
    u32::try_from(n).unwrap()
}

/// What the runs saw, summed over seeds.
#[derive(Default, Debug)]
struct Seen {
    taken: u64,
    gains: u64,
    /// Gains whose tail held records to fold.
    folded: u64,
    /// Gains of a copy that led before.
    again: u64,
    /// Losses with answers waiting, and those answers.
    losses: u64,
    unknown: u64,
    moved: u64,
    no_leader: u64,
    /// Asks judged between a seal and its append, and between a seal and
    /// its drop.
    window_appended: u64,
    window_dropped: u64,
    cuts: u64,
    /// Cuts of entries the copy appended itself as leader.
    cuts_own: u64,
    /// Entries a leader applied from their bytes: an earlier term's.
    earlier: u64,
    /// Entries a leader applied from its tail rows.
    from_parts: u64,
    /// Calls taken, and copies of a call judged a repeat.
    calls: u64,
    call_copies: u64,
    /// Calls handed up at a take.
    up: u64,
    /// Running calls answered `unknown` at a loss, and at a drop.
    calls_lost: u64,
    calls_dropped: u64,
    /// Copies of a call answered `unknown` at a drop.
    copies_dropped: u64,
    /// Calls that were running when a batch dropped, and stayed.
    stayed: u64,
    /// Since step D2. Hand-ins judged, and their writes: taken, a remove
    /// of nothing, refused at once and refused with the answer waiting.
    hands: u64,
    hand_taken: u64,
    hand_nothing: u64,
    hand_refused_now: u64,
    hand_refused_waits: u64,
    /// Hand-ins dropped as late: on a copy that does not lead, for a call
    /// that no longer runs on the leader, and for a call no copy took.
    late_follower: u64,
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
    /// still waited, and those of them that ended it again.
    after_end: u64,
    second_end: u64,
    /// Answers to handed-in writes that were `unknown` at a loss, and at a
    /// drop.
    hand_lost: u64,
    hand_dropped: u64,
    /// Calls whose handler had ended that answered `unknown` at a loss,
    /// and at a drop; and those that stayed through a drop.
    ended_lost: u64,
    ended_dropped: u64,
    ended_stayed: u64,
    /// Since step D3. Asks refused `retry` behind a live call: writes and
    /// calls.
    retry_write: u64,
    retry_call: u64,
    /// Copies of an ask refused `retry` that were refused `retry` again,
    /// and those taken, as a write or as a call.
    retry_again: u64,
    retry_then_taken: u64,
    /// Under the control only: asks behind a live call, as the test
    /// reckons it, that the steps below judged.
    behind_judged: u64,
}

/// One ask as it was sent: its session, its link ask number and its copy.
type Sent = (u64, u64, u32);

/// The refusal a copy that can no longer end a run gives (SHAPES 11.7).
const UNKNOWN: u8 = 91;

/// The refusal of an ask behind its writer's live call (SHAPES 11.7).
const RETRY: u8 = 142;

/// The answers of a loss, of a drop or of a commit on the two paths, `ko`
/// the kernel's and `mo` the model's: those that waited, in the same
/// order; then each running call's own, to the ask taken (`taken` holds
/// each), which the kernel gives in the order taken and the model in the
/// order of its table, so as a set. With `unknown`, a loss or a drop, each
/// call's own answer is `unknown`; at a commit it is the call's answer at
/// its handler's end. Gives the kernel's answers that were a running
/// call's.
fn same_answers(ko: &[AnswerOut], mo: &[AnswerOut], taken: &[Sent], unknown: bool, at: &str) -> Vec<AnswerOut> {
    let own = |o: &AnswerOut| taken.contains(&(o.answer.session, o.answer.link_ask, o.answer.copy));
    let split = |out: &[AnswerOut]| {
        let cut = out.iter().position(own).unwrap_or(out.len());
        assert!(out[cut..].iter().all(own), "the running calls answer after the answers that waited, {at}");
        let codes = out[cut..].iter().all(|o| (o.answer.code == UNKNOWN) == unknown);
        assert!(codes, "a running call answers `unknown` at a loss and a drop, and never at a commit, {at}");
        let mut calls = out[cut..].to_vec();
        calls.sort();
        (out[..cut].to_vec(), calls)
    };
    let (kernel, model) = (split(ko), split(mo));
    assert_eq!(kernel.0, model.0, "the answers that waited, {at}");
    assert_eq!(kernel.1, model.1, "the running calls' answers, {at}");
    kernel.1
}

/// The session the test's stand-in on `server` hands its writes in under,
/// which no writer's ask has.
fn hand_session(server: usize) -> u64 {
    900 + u64::try_from(server).unwrap()
}

/// `THREW` (SHAPES 11.7's draft number): the code of a call whose handler
/// threw.
const THREW: u8 = 56;

/// One call a take handed up, as the test's stand-in keeps it: the ask
/// taken, and whether its handler has ended.
struct Up {
    ask: Ask,
    ended: bool,
}

/// The test's stand-in for one server's main thread: the calls its copy
/// handed up whose handler it still runs, and its count of the writes it
/// handed in, from 0, as the model numbers them.
#[derive(Default)]
struct StandIn {
    runs: Vec<Up>,
    next: u64,
}

/// The calls as the test reckons them: each ask a leader judged taken as
/// a call, those of them that run on the leader now, and those of the
/// running whose handler has ended, so their answer waits for a commit.
#[derive(Default)]
struct Calls {
    taken: Vec<Sent>,
    running: Vec<Sent>,
    ended: Vec<Sent>,
    /// The asks refused `retry` when last judged, each by its session and
    /// its link ask number.
    refused: Vec<(u64, u64)>,
    /// Each call taken: its stream and the partition it is on.
    on: Vec<(Sent, u64, Vec<u8>)>,
}

impl Calls {
    /// Whether `a` is behind a live call, as the test reckons it: a call
    /// of its stream to its partition runs on the leader, and no hand-in
    /// has ended it.
    fn behind(&self, a: &Ask) -> bool {
        let Some(key) = a.body.key() else { return false };
        let live = |id: &Sent| self.running.contains(id) && !self.ended.contains(id);
        self.on.iter().any(|(id, stream, part)| live(id) && *stream == a.stream && *part == key.partition)
    }

    /// The calls `out` answers have left: gives how many of them had
    /// ended.
    fn left(&mut self, out: &[AnswerOut]) -> u64 {
        let gone = |id: &Sent| out.iter().any(|o| (o.answer.session, o.answer.link_ask, o.answer.copy) == *id);
        let ended = u64::try_from(self.ended.iter().filter(|id| gone(id)).count()).unwrap();
        self.running.retain(|id| !gone(id));
        self.ended.retain(|id| !gone(id));
        ended
    }
}

/// One hand-in at copy `n`, which leads or not (`leads`): a turn of one
/// of the calls its stand-in runs, or of a call no copy took. Both paths
/// take it and must agree.
#[allow(clippy::too_many_arguments)]
fn hand(
    d: &mut Draw,
    n: usize,
    leads: bool,
    c: &mut Copy,
    si: &mut StandIn,
    versions: &mut Vec<(Key, Version)>,
    calls: &mut Calls,
    beside: Option<(&mut Beside, u64)>,
    seen: &mut Seen,
    at: &str,
) {
    let stray = si.runs.is_empty() || d.below(8) == 0;
    let pick =
        if stray { None } else { Some(usize::try_from(d.below(u64::try_from(si.runs.len()).unwrap())).unwrap()) };
    // A call no copy took: a session no writer has.
    let call = pick.map_or((77, d.below(4)), |i| (si.runs[i].ask.session, si.runs[i].ask.link_ask));
    let changes: Vec<(u64, Change)> = (0..d.below(4))
        .map(|_| {
            si.next += 1;
            (si.next - 1, change(d, versions))
        })
        .collect();
    let outcome = match d.below(10) {
        0..=5 => HandOutcome::Goes,
        6..=8 => HandOutcome::Ends(value(d)),
        _ => HandOutcome::Threw,
    };
    let ends = outcome != HandOutcome::Goes;
    let h = HandIn { group: 1, call, session: hand_session(n), changes, outcome };
    let at = format!("{at}: a hand-in at copy {n}: {h:?}");
    let (mut mo, mut ko) = (Vec::new(), Vec::new());
    let mj = c.m.hand_in(&h, &mut mo);
    let kj = c.k.hand_in(&h, &mut ko);
    assert_eq!(kj, mj, "the judgements, {at}");
    assert_eq!(ko, mo, "the answers given at once, {at}");
    assert_eq!(kj.len(), h.changes.len(), "one judgement a write, {at}");
    if let Some((b, commit)) = beside {
        let tail = b.tail(c, commit);
        let (pj, po) = b.p.hand_in(1, server(n), leads, &h, &tail, commit);
        assert_eq!(kj, pj, "the judgements against the plain model, {at}");
        assert_eq!(as_set(&ko), as_set(&po), "the answers given at once against the plain model, {at}");
    }
    // The call runs if this copy leads and a call taken under its name
    // runs on it. Else the hand-in is late, and every write is dropped.
    let known = leads && calls.running.iter().any(|id| (id.0, id.1) == call);
    assert!(kj.iter().all(|j| (j.verdict == Verdict::Dropped) != known), "late or judged, as the test reckons, {at}");
    let hands: Vec<&AnswerOut> = ko.iter().filter(|o| o.answer.session == h.session).collect();
    if !known {
        assert_eq!(hands.len(), ko.len(), "a late hand-in answers no call, {at}");
        assert!(hands.iter().all(|o| o.answer.code == UNKNOWN), "each write of a late hand-in is `unknown`, {at}");
        seen.late_follower += u64::from(!leads);
        seen.late_left += u64::from(leads && pick.is_some());
        seen.late_stray += u64::from(leads && pick.is_none());
    } else {
        seen.hands += 1;
        let was_ended = calls.ended.iter().any(|id| (id.0, id.1) == call);
        seen.after_end += u64::from(was_ended);
        seen.second_end += u64::from(was_ended && ends);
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
        let own: Vec<&AnswerOut> = ko.iter().filter(|o| o.answer.session != h.session).collect();
        assert!(own.len() <= 1 && (ends || own.is_empty()), "at most the call's own answer, at its end, {at}");
        if let Some(o) = own.first() {
            let id = (o.answer.session, o.answer.link_ask, o.answer.copy);
            assert!(calls.running.contains(&id) && (id.0, id.1) == call, "the answer is the call's, {at}");
            assert_eq!(o.answer.result.is_some(), o.answer.code == 0, "a return value comes with done, {at}");
            seen.ends_now += 1;
            seen.threw += u64::from(o.answer.code == THREW);
            calls.left(&ko);
        } else if ends && !was_ended {
            let id = *calls.running.iter().rev().find(|id| (id.0, id.1) == call).expect("known");
            calls.ended.push(id);
        }
    }
    // The stand-in ends its run. One time in six it keeps it, so that a
    // later hand-in names a call whose handler ended.
    if let Some(i) = pick {
        si.runs[i].ended |= ends;
        if si.runs[i].ended && d.below(6) != 0 {
            si.runs.remove(i);
        }
    }
}

/// Both paths of `c` agree on what a step compares; the leader's on its
/// log end too.
fn agree(c: &Copy, leads: bool, at: &str) {
    assert_eq!(c.k.applied(), c.m.applied(), "the applied index, {at}");
    assert_eq!(rows_of(&c.k, false), rows_of(&c.m, true), "the applied rows, {at}");
    assert_eq!(table_of(&c.k), table_of(&c.m), "the applied tables, {at}");
    assert_eq!(c.k.tally(), c.m.tally(), "the counts, {at}");
    if leads {
        assert_eq!(end_of(&c.k, false), end_of(&c.m, true), "the leader's log end, {at}");
    }
}

/// The run of one seed: `steps` steps on two copies, with calls among the
/// writes or without, and with hand-ins of the calls handed up or without.
/// With `plain` the plain model runs beside both paths and the kernel is
/// held to it too; then no ask is judged between a seal and its append or
/// drop, where the plain model cannot judge and the world judges nothing.
fn run(seed: u64, steps: u32, calls: bool, hands: bool, plain: bool, seen: &mut Seen) {
    let mut c = [Copy::new(0, calls), Copy::new(1, calls)];
    let mut beside = plain.then(Beside::new);
    // The calls as the test reckons them, and each server's stand-in.
    let mut runs = Calls::default();
    let mut si = [StandIn::default(), StandIn::default()];
    let count = |n: usize| u64::try_from(n).unwrap();
    // The runs without hand-ins start their draws at the seed times the
    // step of the draw itself, so two seeds next to each other draw one
    // stream, one draw apart. The runs with hand-ins, and each run with
    // the plain model beside, start at the seed times another odd number,
    // so each seed's stream is its own.
    let start = if hands || plain { 0x2545_f491_4f6c_dd1d } else { 0x9e37_79b9_7f4a_7c15 };
    let mut d = Draw(seed.wrapping_mul(start));
    let mut writers: Vec<Writer1> = (0..3).map(|_| Writer1::default()).collect();
    let mut versions: Vec<(Key, Version)> = Vec::new();
    let (mut link, mut term, mut commit, mut time) = (0u64, 0u64, 0u64, 0u64);
    let mut lead: Option<usize> = None;
    // The terms each copy led in.
    let mut led: [Vec<u64>; 2] = [Vec::new(), Vec::new()];
    for step in 0..steps {
        let at = format!("seed {seed}, step {step}");
        let r = d.below(100);
        match lead {
            // The leader judges a few writes.
            Some(l) if r < 40 => {
                let mut w = Judge {
                    d: &mut d,
                    writers: &mut writers,
                    versions: &mut versions,
                    link: &mut link,
                    calls,
                    runs: &mut runs,
                    beside: beside.as_mut().map(|b| (b, server(l), commit)),
                };
                w.few(&mut c[l], seen, &at);
            }
            // The leader seals, and its batch is appended or dropped; now
            // and then it judges a few writes first, after the seal.
            Some(l) if r < 58 => {
                time = (time + d.below(12)).saturating_sub(4);
                let (mb, kb) = (c[l].m.batch(time), c[l].k.batch(time));
                assert_eq!(mb.is_some(), kb.is_some(), "a batch on both paths or neither, {at}");
                if let Some(b) = beside.as_mut() {
                    let pb = b.p.batch(1, server(l), term, time);
                    assert_eq!(kb, pb, "the kernel's batch is the plain model's, byte for byte, {at}");
                }
                if let (Some(model), Some(kernel)) = (mb, kb) {
                    let mut window = 0;
                    // With the plain model beside, no draw is made here
                    // and nothing is judged.
                    if !plain && d.below(3) == 0 {
                        let mut w = Judge {
                            d: &mut d,
                            writers: &mut writers,
                            versions: &mut versions,
                            link: &mut link,
                            calls,
                            runs: &mut runs,
                            beside: None,
                        };
                        window = w.few(&mut c[l], seen, &format!("{at}, after the seal"));
                    }
                    if d.below(5) == 0 {
                        seen.window_dropped += window;
                        let target = (d.below(2) == 0).then(|| u32::try_from(1 - l).unwrap());
                        let (tm, tk) = c[l].tail(c[l].m.applied());
                        let (mut mo, mut ko) = (Vec::new(), Vec::new());
                        c[l].m.dropped(target, &tm, &mut mo);
                        c[l].k.dropped(target, &tk, &mut ko);
                        if let Some(b) = beside.as_mut() {
                            let po = b.p.dropped(1, server(l), target);
                            assert_eq!(as_set(&ko), as_set(&po), "a dropped batch against the plain model, {at}");
                        }
                        let own = same_answers(&ko, &mo, &runs.taken, true, &format!("a dropped batch, {at}"));
                        let own = count(own.len());
                        seen.calls_dropped += own;
                        let unknown = |o: &&AnswerOut| o.answer.code == UNKNOWN;
                        let all = count(ko.iter().filter(unknown).count());
                        // A handed-in write's answer never names the
                        // target: it is `unknown`.
                        let handed = |o: &&AnswerOut| o.answer.session == hand_session(l);
                        assert!(ko.iter().filter(handed).all(|o| unknown(&o)), "a handed-in write's answer, {at}");
                        let handed = count(ko.iter().filter(handed).count());
                        seen.hand_dropped += handed;
                        seen.copies_dropped += all - own - handed;
                        // The calls it answered left; the others run on.
                        seen.ended_dropped += runs.left(&ko);
                        seen.stayed += count(runs.running.len());
                        seen.ended_stayed += count(runs.ended.len());
                        if target.is_some() {
                            seen.moved += 1;
                        } else {
                            seen.no_leader += 1;
                        }
                    } else {
                        seen.window_appended += window;
                        let index = c[l].last() + 1;
                        c[l].log.push(Ent { index, term, model, kernel });
                        c[l].m.appended(index, term);
                        c[l].k.appended(index, term);
                        if let Some(b) = beside.as_mut() {
                            b.p.appended(1, server(l), index);
                        }
                    }
                }
            }
            // The follower takes the leader's log, cut first where it differs.
            Some(l) if r < 72 => {
                let f = 1 - l;
                let same = c[f].log.iter().zip(&c[l].log).take_while(|(a, b)| a == b).count();
                if c[f].log.len() > same {
                    let from = c[f].log[same].index;
                    c[f].m.cut(from);
                    c[f].k.cut(from);
                    seen.cuts += 1;
                    if c[f].log[same..].iter().any(|e| led[f].contains(&e.term) && !e.model.is_empty()) {
                        seen.cuts_own += 1;
                    }
                    c[f].log.truncate(same);
                }
                let more: Vec<Ent> = c[l].log[same..].to_vec();
                c[f].log.extend(more);
            }
            // What both logs hold commits, up to an entry of the leader's
            // term, and each copy applies part or all of what has committed.
            Some(l) if r < 92 => {
                let same = c[0].log.iter().zip(&c[1].log).take_while(|(a, b)| a == b).count();
                let top = c[l].log[..same].iter().rev().find(|e| e.term == term).map_or(0, |e| e.index);
                commit = commit.max(top);
                for (n, copy) in c.iter_mut().enumerate() {
                    // As the world does, each copy is told the commit index
                    // before it applies, leader or not.
                    let (mut mo, mut ko) = (Vec::new(), Vec::new());
                    copy.m.committed(commit, &mut mo);
                    copy.k.committed(commit, &mut ko);
                    if let Some(b) = beside.as_mut() {
                        let po = b.p.committed(1, server(n), commit);
                        assert_eq!(as_set(&ko), as_set(&po), "a commit against the plain model, {at}, copy {n}");
                    }
                    // Those that waited, in order; then each call whose
                    // handler ended and whose records have all committed.
                    let own = same_answers(&ko, &mo, &runs.taken, false, &format!("a commit, {at}, copy {n}"));
                    for o in &own {
                        let id = (o.answer.session, o.answer.link_ask, o.answer.copy);
                        assert!(runs.ended.contains(&id), "a call answered at a commit had ended, {at}: {o:?}");
                        assert_eq!(
                            o.answer.result.is_some(),
                            o.answer.code == 0,
                            "a return value comes with done, {at}"
                        );
                        seen.threw += u64::from(o.answer.code == THREW);
                    }
                    seen.ends_committed += count(own.len());
                    seen.ends_together += u64::from(own.len() > 1);
                    runs.left(&own);
                    let upto = copy.m.applied() + d.below(commit - copy.m.applied() + 1);
                    let before = copy.k.tally();
                    let from = copy.m.applied();
                    let due: Vec<Ent> =
                        copy.log.iter().filter(|e| e.index > from && e.index <= upto).cloned().collect();
                    for e in due {
                        if let Some(b) = beside.as_mut() {
                            b.apply(e.index, &e.kernel);
                        }
                        copy.m.apply(&LogEntry { index: e.index, term: e.term, data: e.model });
                        copy.k.apply(&LogEntry { index: e.index, term: e.term, data: e.kernel });
                    }
                    if lead == Some(n) {
                        seen.earlier += copy.k.tally().earlier_from_bytes - before.earlier_from_bytes;
                        seen.from_parts += copy.k.tally().from_parts - before.from_parts;
                    }
                }
            }
            // The leader loses; then either copy gains, or none does yet.
            _ => {
                if let Some(l) = lead.take() {
                    let (mut mo, mut ko) = (Vec::new(), Vec::new());
                    c[l].m.lost(&mut mo);
                    c[l].k.lost(&mut ko);
                    if let Some(b) = beside.as_mut() {
                        let po = b.p.lost(1, server(l));
                        assert_eq!(as_set(&ko), as_set(&po), "a loss against the plain model, {at}");
                    }
                    let own = same_answers(&ko, &mo, &runs.taken, true, &format!("a loss, {at}"));
                    assert_eq!(own.len(), runs.running.len(), "each running call answers at a loss, {at}");
                    seen.calls_lost += count(own.len());
                    seen.hand_lost += count(ko.iter().filter(|o| o.answer.session == hand_session(l)).count());
                    seen.ended_lost += count(runs.ended.len());
                    runs.running.clear();
                    runs.ended.clear();
                    seen.losses += u64::from(!ko.is_empty());
                    seen.unknown += u64::try_from(ko.len()).unwrap();
                    agree(&c[l], false, &format!("{at}, lost"));
                    if d.below(4) == 0 {
                        continue;
                    }
                }
                term += 1;
                let n = usize::try_from(d.below(2)).unwrap();
                let (tm, tk) = c[n].tail(c[n].m.applied());
                c[n].m.gained(term, &tm);
                c[n].k.gained(term, &tk);
                seen.gains += 1;
                seen.folded += u64::from(tk.iter().any(|e| !e.data.is_empty()));
                seen.again += u64::from(!led[n].is_empty());
                led[n].push(term);
                let index = c[n].last() + 1;
                c[n].log.push(Ent { index, term, model: Vec::new(), kernel: Vec::new() });
                lead = Some(n);
            }
        }
        // Now and then each copy takes: both paths hand up the same calls,
        // in the order taken. Without calls no draw is made and no take.
        if calls && d.below(3) == 0 {
            for (n, copy) in c.iter_mut().enumerate() {
                let (mt, kt) = (copy.m.take(), copy.k.take());
                assert_eq!(kt.calls, mt.calls, "the calls a take hands up, {at}, copy {n}");
                assert!(kt.calls.is_empty() || lead == Some(n), "only the leader hands up a call, {at}, copy {n}");
                seen.up += u64::try_from(kt.calls.len()).unwrap();
                if hands {
                    si[n].runs.extend(kt.calls.into_iter().map(|up| Up { ask: up.ask, ended: false }));
                }
            }
        }
        // Now and then a stand-in hands a turn in, most often the
        // leader's. Without hand-ins no draw is made.
        if hands && d.below(2) == 0 {
            let n = match lead {
                Some(l) if d.below(4) != 0 => l,
                _ => usize::try_from(d.below(2)).unwrap(),
            };
            let b = beside.as_mut().map(|b| (b, commit));
            hand(&mut d, n, lead == Some(n), &mut c[n], &mut si[n], &mut versions, &mut runs, b, seen, &at);
        }
        for (n, copy) in c.iter().enumerate() {
            agree(copy, lead == Some(n), &format!("{at}, copy {n}"));
        }
    }
}

/// What the leader's judge draws from: the draws, the writers, the keys'
/// versions and the link's ask counter; whether calls come among the
/// writes, and the asks judged taken as a call.
struct Judge<'a> {
    d: &'a mut Draw,
    writers: &'a mut Vec<Writer1>,
    versions: &'a mut Vec<(Key, Version)>,
    link: &'a mut u64,
    calls: bool,
    /// The calls as the test reckons them.
    runs: &'a mut Calls,
    /// The plain model, when it runs beside, with the judging copy's
    /// number and its commit index.
    beside: Option<(&'a mut Beside, u32, u64)>,
}

impl Judge<'_> {
    /// The leader `c` judges one to four asks on both paths, which must
    /// agree; gives how many.
    fn few(&mut self, c: &mut Copy, seen: &mut Seen, at: &str) -> u64 {
        let n = self.d.below(4) + 1;
        for _ in 0..n {
            let a = ask(self.d, self.writers, self.versions, self.link, self.calls);
            let (mut mo, mut ko) = (Vec::new(), Vec::new());
            let mj = c.m.judge(&a, &mut mo);
            let kj = c.k.judge(&a, &mut ko);
            let at = format!("{at}: {a:?}");
            assert_eq!(kj, mj, "the judgement, {at}");
            assert_eq!(ko, mo, "the answers given at once, {at}");
            if let Some((b, server, commit)) = self.beside.as_mut() {
                let tail = b.tail(c, *commit);
                let (pj, po) = b.p.judge(1, *server, &a, &tail, *commit);
                assert_eq!(kj, pj, "the judgement against the plain model, {at}");
                assert_eq!(as_set(&ko), as_set(&po), "the answers given at once against the plain model, {at}");
            }
            note(&mj, &a, self.writers, self.versions, seen);
            // An ask refused `retry` when last judged: refused again, or
            // judged by the steps below now that the run is not live.
            let sent = (a.session, a.link_ask);
            let again = self.runs.refused.iter().position(|r| *r == sent);
            if let (Some(i), false) = (again, mj.verdict == Verdict::Retry) {
                self.runs.refused.remove(i);
                seen.retry_then_taken += u64::from(matches!(mj.verdict, Verdict::Taken(_) | Verdict::Call));
            }
            // The test's own reckoning of the rule (`stream-numbers.16`).
            // An ask past the stream check, so neither a repeat nor a
            // `gap`, is refused `retry` when it is behind a live call and
            // never else. Under the control it is never refused so: the
            // steps below judge it, and the test counts it.
            if !matches!(mj.verdict, Verdict::Repeat | Verdict::Gap) {
                let behind = self.runs.behind(&a);
                let retry = mj.verdict == Verdict::Retry;
                assert_eq!(retry, behind && !control(), "retry when behind a live call, and only then, {at}");
                seen.behind_judged += u64::from(behind && !retry);
            }
            let id = (a.session, a.link_ask, a.copy);
            match mj.verdict {
                Verdict::Retry => {
                    let codes: Vec<u8> = ko.iter().map(|o| o.answer.code).collect();
                    assert_eq!(codes, [RETRY], "retry goes at once, and alone, {at}");
                    seen.retry_call += u64::from(a.body.is_call());
                    seen.retry_write += u64::from(!a.body.is_call());
                    match again {
                        Some(_) => seen.retry_again += 1,
                        None => self.runs.refused.push(sent),
                    }
                }
                Verdict::Call => {
                    assert!(
                        !self.runs.taken.contains(&id) && ko.is_empty(),
                        "a call is taken once and answers nothing, {at}"
                    );
                    self.runs.taken.push(id);
                    self.runs.running.push(id);
                    let key = a.body.key().expect("a call taken has a row");
                    self.runs.on.push((id, a.stream, key.partition.clone()));
                    seen.calls += 1;
                }
                Verdict::Repeat if a.body.is_call() => seen.call_copies += 1,
                _ => {}
            }
        }
        n
    }
}

/// Notes one judgement: the writer's mark as it said, the key's version
/// after a take of a write, and the count of those takes.
fn note(j: &Judged, a: &Ask, writers: &mut [Writer1], versions: &mut Vec<(Key, Version)>, seen: &mut Seen) {
    writers[usize::try_from(a.stream - 1).unwrap()].mark = j.mark;
    if let (AskBody::Write(c), Verdict::Taken(v)) = (&a.body, j.verdict) {
        seen.taken += 1;
        match versions.iter_mut().find(|(key, _)| *key == c.key) {
            Some((_, kept)) => *kept = v,
            None => versions.push((c.key.clone(), v)),
        }
    }
}

#[test]
fn gains_losses_drops_and_cuts_give_the_models_answers_and_rows() {
    let mut seen = Seen::default();
    for seed in 1..=120 {
        run(seed, 160, false, false, false, &mut seen);
    }
    let kinds = [
        ("a take", seen.taken),
        ("a gain", seen.gains),
        ("a gain with records to fold", seen.folded),
        ("a gain of a copy that led before", seen.again),
        ("a loss with answers waiting", seen.losses),
        ("a drop naming a target", seen.moved),
        ("a drop naming no leader", seen.no_leader),
        ("an ask judged between a seal and its append", seen.window_appended),
        ("an ask judged between a seal and its drop", seen.window_dropped),
        ("a cut", seen.cuts),
        ("a cut of the copy's own entries", seen.cuts_own),
        ("an apply from bytes on a leader", seen.earlier),
        ("an apply from tail rows", seen.from_parts),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?}");
    }
}

#[test]
fn calls_at_gains_losses_and_drops_give_the_models_answers_and_rows() {
    // Step D1: the same runs with calls among the writes, against the
    // model's path with the table dial off (`Copy::new`). They
    // are made twice: against the model's path alone, with asks judged
    // between a seal and its append or drop; and with the plain model
    // beside, which cannot judge there (`run`).
    for plain in [false, true] {
        let mut seen = Seen::default();
        for seed in 1..=120 {
            run(seed, 160, true, false, plain, &mut seen);
        }
        let mut kinds = vec![
            ("a call taken", seen.calls),
            ("a copy of a call judged a repeat", seen.call_copies),
            ("a call handed up", seen.up),
            ("a running call answered unknown at a loss", seen.calls_lost),
            ("a running call answered unknown at a drop", seen.calls_dropped),
            ("a copy of a call answered unknown at a drop", seen.copies_dropped),
            ("a call that stayed through a drop", seen.stayed),
            ("a take", seen.taken),
            ("a gain", seen.gains),
            ("a gain with records to fold", seen.folded),
            ("a gain of a copy that led before", seen.again),
            ("a loss with answers waiting", seen.losses),
            ("a drop naming a target", seen.moved),
            ("a drop naming no leader", seen.no_leader),
            ("a cut", seen.cuts),
            ("a cut of the copy's own entries", seen.cuts_own),
            ("an apply from bytes on a leader", seen.earlier),
            ("an apply from tail rows", seen.from_parts),
        ];
        if !plain {
            kinds.push(("an ask judged between a seal and its append", seen.window_appended));
            kinds.push(("an ask judged between a seal and its drop", seen.window_dropped));
        }
        kinds.extend(retry_kinds(&seen));
        for (what, n) in kinds {
            assert!(n > 0, "no {what} came (the plain model beside: {plain}): {seen:?}");
        }
        assert!(seen.up < seen.calls, "no call left before a take handed it up (plain: {plain}): {seen:?}");
    }
}

#[test]
fn hand_ins_at_gains_losses_and_drops_give_the_models_answers_and_rows() {
    // Step D2: the same runs with hand-ins of the calls handed up, against
    // the model's path with the table dial off (`Copy::new`). They
    // are made twice, as the runs with calls are: against the model's path
    // alone, and with the plain model beside.
    for plain in [false, true] {
        hand_ins(plain);
    }
}

/// Step D2's runs with hand-ins, with the plain model beside or without:
/// each kind must come.
fn hand_ins(plain: bool) {
    let mut seen = Seen::default();
    for seed in 1..=200 {
        run(seed, 240, true, true, plain, &mut seen);
    }
    let mut kinds = vec![
        ("a hand-in judged", seen.hands),
        ("a handed-in write taken", seen.hand_taken),
        ("a handed-in remove of nothing", seen.hand_nothing),
        ("a handed-in write refused at once", seen.hand_refused_now),
        ("a handed-in write refused, its answer waiting", seen.hand_refused_waits),
        ("a late hand-in on a copy that does not lead", seen.late_follower),
        ("a late hand-in for a call that no longer runs", seen.late_left),
        ("a late hand-in for a call no copy took", seen.late_stray),
        ("a call answered in its last hand-in's step", seen.ends_now),
        ("a call answered at a later commit", seen.ends_committed),
        ("a call that threw", seen.threw),
        ("a commit that answered two calls", seen.ends_together),
        ("a hand-in after the handler's end", seen.after_end),
        ("a second end", seen.second_end),
        ("a handed-in write answered unknown at a loss", seen.hand_lost),
        ("a handed-in write answered unknown at a drop", seen.hand_dropped),
        ("an ended call answered unknown at a loss", seen.ended_lost),
        ("an ended call answered unknown at a drop", seen.ended_dropped),
        ("an ended call that waited through a drop", seen.ended_stayed),
        ("a call taken", seen.calls),
        ("a call handed up", seen.up),
        ("a running call answered unknown at a loss", seen.calls_lost),
        ("a running call answered unknown at a drop", seen.calls_dropped),
        ("a call that stayed through a drop", seen.stayed),
        ("a take", seen.taken),
        ("a gain with records to fold", seen.folded),
        ("a gain of a copy that led before", seen.again),
        ("a loss with answers waiting", seen.losses),
        ("a drop naming a target", seen.moved),
        ("a drop naming no leader", seen.no_leader),
        ("a cut of the copy's own entries", seen.cuts_own),
        ("an apply from bytes on a leader", seen.earlier),
        ("an apply from tail rows", seen.from_parts),
    ];
    kinds.extend(retry_kinds(&seen));
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came (the plain model beside: {plain}): {seen:?}");
    }
}

/// Step D3's kinds, which each run with calls must see. Under `kag-c0`:
/// a write and a call refused `retry` behind a live call, a copy of one
/// refused again, and a refused ask taken when sent again. Under the
/// control `ka-c0` no ask is refused so (`Judge::few`), and an ask behind
/// a live call must have been judged by the steps below.
fn retry_kinds(seen: &Seen) -> Vec<(&'static str, u64)> {
    if control() {
        assert_eq!(seen.retry_write + seen.retry_call, 0, "the control refuses no ask retry: {seen:?}");
        return vec![("an ask behind a live call judged by the steps below, as the control does", seen.behind_judged)];
    }
    assert_eq!(seen.behind_judged, 0, "under kag-c0 no ask behind a live call is judged further: {seen:?}");
    vec![
        ("a write refused retry behind a live call", seen.retry_write),
        ("a call refused retry behind a live call", seen.retry_call),
        ("a copy of an ask refused retry, refused again", seen.retry_again),
        ("an ask refused retry that is taken when sent again", seen.retry_then_taken),
    ]
}

/// The tests with calls, by name: each runs again as the control.
const WITH_CALLS: [&str; 2] = [
    "calls_at_gains_losses_and_drops_give_the_models_answers_and_rows",
    "hand_ins_at_gains_losses_and_drops_give_the_models_answers_and_rows",
];

#[test]
fn the_runs_with_calls_agree_as_the_control_ka_c0_too() {
    // Step D3: each run with calls or hand-ins is made again with both
    // paths, and the plain model where it runs beside, under the control
    // `ka-c0`, whose judge is `kag-c0`'s without the `retry` behind a live
    // call. The kernel's path runs the control with `stream-numbers.16`
    // switched off, and the switch is one for a process: so each run is
    // made in a copy of this test binary, alone on one thread. There no
    // ask is refused `retry`, every other kind must still come, and asks
    // behind a live call must be judged by the steps below.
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
