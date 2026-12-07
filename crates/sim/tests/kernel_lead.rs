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
//! (the kernel's design, 2.5 and 2.7). The model's path then runs as the
//! kernel does at that step: under `ka-c0`, whose judge is `kag-c0`'s
//! without the `retry` behind a live call (the kernel's step D3), and with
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
//! It names no `wire` or `kernel` item: the kernel is reached through its
//! path, and a key's bytes through the plain codec.

use sim::lead::{
    AnswerOut, Ask, AskBody, Call, Change, ChangeKind, EndItem, Guard, Judged, Key, LogEntry, Method, Path, Plantable,
    StreamOption, TableItem, Val, Verdict, Version, Writer,
};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;
use sim::lead_plain_shapes::{put_steps, Reader, Step};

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
    /// The kernel's path is `kag-c0`, the one option it builds. Without
    /// calls the model's is `kag-c0` too. With calls the model runs as the
    /// kernel does at step D1: under `ka-c0`, with the table dial off.
    fn new(server: u32, calls: bool) -> Copy {
        let kag = StreamOption::parse("kag-c0").expect("kag-c0 is an option");
        let ka = StreamOption::parse("ka-c0").expect("ka-c0 is an option");
        let mut m = ModelPath::new_copy(server, 1, if calls { ka } else { kag });
        if calls {
            m.set_call_table(false);
        }
        Copy { m, k: KernelPath::new_copy(server, 1, kag), log: Vec::new() }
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
}

/// One ask as it was sent: its session, its link ask number and its copy.
type Sent = (u64, u64, u32);

/// The refusal a copy that can no longer end a run gives (SHAPES 11.7).
const UNKNOWN: u8 = 91;

/// The answers of a loss or of a drop on the two paths, `ko` the kernel's
/// and `mo` the model's: those that waited, in the same order; then each
/// running call's own `unknown`, to the ask taken (`taken` holds each),
/// which the kernel gives in the order taken and the model in the order of
/// its table, so as a set. Gives how many answers were a running call's.
fn same_answers(ko: &[AnswerOut], mo: &[AnswerOut], taken: &[Sent], at: &str) -> u64 {
    let own = |o: &AnswerOut| taken.contains(&(o.answer.session, o.answer.link_ask, o.answer.copy));
    let split = |out: &[AnswerOut]| {
        let cut = out.iter().position(own).unwrap_or(out.len());
        assert!(out[cut..].iter().all(own), "the running calls answer after the answers that waited, {at}");
        assert!(out[cut..].iter().all(|o| o.answer.code == UNKNOWN), "a running call answers `unknown`, {at}");
        let mut calls = out[cut..].to_vec();
        calls.sort();
        (out[..cut].to_vec(), calls)
    };
    let (kernel, model) = (split(ko), split(mo));
    assert_eq!(kernel.0, model.0, "the answers that waited, {at}");
    assert_eq!(kernel.1, model.1, "the running calls' answers, {at}");
    u64::try_from(kernel.1.len()).unwrap()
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
/// writes or without.
fn run(seed: u64, steps: u32, calls: bool, seen: &mut Seen) {
    let mut c = [Copy::new(0, calls), Copy::new(1, calls)];
    // Each ask a leader judged taken as a call, and those of them that run
    // on the leader now.
    let mut taken: Vec<Sent> = Vec::new();
    let mut running: Vec<Sent> = Vec::new();
    let mut d = Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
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
                    taken: &mut taken,
                    running: &mut running,
                };
                w.few(&mut c[l], seen, &at);
            }
            // The leader seals, and its batch is appended or dropped; now
            // and then it judges a few writes first, after the seal.
            Some(l) if r < 58 => {
                time = (time + d.below(12)).saturating_sub(4);
                let (mb, kb) = (c[l].m.batch(time), c[l].k.batch(time));
                assert_eq!(mb.is_some(), kb.is_some(), "a batch on both paths or neither, {at}");
                if let (Some(model), Some(kernel)) = (mb, kb) {
                    let mut window = 0;
                    if d.below(3) == 0 {
                        let mut w = Judge {
                            d: &mut d,
                            writers: &mut writers,
                            versions: &mut versions,
                            link: &mut link,
                            calls,
                            taken: &mut taken,
                            running: &mut running,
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
                        let own = same_answers(&ko, &mo, &taken, &format!("a dropped batch, {at}"));
                        seen.calls_dropped += own;
                        let all = u64::try_from(ko.iter().filter(|o| o.answer.code == UNKNOWN).count()).unwrap();
                        seen.copies_dropped += all - own;
                        // The calls it answered left; the others run on.
                        running.retain(|id| {
                            !ko.iter().any(|o| (o.answer.session, o.answer.link_ask, o.answer.copy) == *id)
                        });
                        seen.stayed += u64::try_from(running.len()).unwrap();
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
                    assert_eq!(ko, mo, "the answers a commit lets go, {at}, copy {n}");
                    let upto = copy.m.applied() + d.below(commit - copy.m.applied() + 1);
                    let before = copy.k.tally();
                    let from = copy.m.applied();
                    let due: Vec<Ent> =
                        copy.log.iter().filter(|e| e.index > from && e.index <= upto).cloned().collect();
                    for e in due {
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
                    let own = same_answers(&ko, &mo, &taken, &format!("a loss, {at}"));
                    assert_eq!(own, u64::try_from(running.len()).unwrap(), "each running call answers at a loss, {at}");
                    seen.calls_lost += own;
                    running.clear();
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
            }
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
    taken: &'a mut Vec<Sent>,
    running: &'a mut Vec<Sent>,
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
            note(&mj, &a, self.writers, self.versions, seen);
            let id = (a.session, a.link_ask, a.copy);
            match mj.verdict {
                Verdict::Call => {
                    assert!(
                        !self.taken.contains(&id) && ko.is_empty(),
                        "a call is taken once and answers nothing, {at}"
                    );
                    self.taken.push(id);
                    self.running.push(id);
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
        run(seed, 160, false, &mut seen);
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
    // model's path as the kernel runs at that step (`Copy::new`).
    let mut seen = Seen::default();
    for seed in 1..=120 {
        run(seed, 160, true, &mut seen);
    }
    let kinds = [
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
    assert!(seen.up < seen.calls, "no call left before a take handed it up: {seen:?}");
}
