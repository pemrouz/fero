//! The kernel's judge against the model's, ask by ask, on seeded asks.
//!
//! Each seed makes a run of plain writes on a few streams and gives each
//! write to the model's path and to the kernel's path of one copy that
//! leads with nothing applied. After each write the two must agree on the
//! judgement, on the answers that go at once, on the whole log end (each
//! key's facts, each slot's sequence, each stream's mark and kept answers,
//! writer time) and on what they counted. At the end the model's batch,
//! read into SHAPES's records, must be the kernel's open batch byte for
//! byte, and the answers the model lets go once that batch commits must be
//! the answers waiting in the kernel, in the same order.
//!
//! The asks are drawn so that every refusal the model knows comes: `gap`,
//! a stale guard first sent and resent, a field write to a row not there
//! first sent and resent, a remove of nothing, a repeat answered from its
//! kept answer and one answered `skipped` below the writer's floor. The
//! test counts each and fails if a kind never came. The asks the model
//! cannot make (a count above 1, a mark, a guard other than a version)
//! are the kernel's own tests' (`crates/kernel/tests/judge.rs`).
//!
//! Each of the judge's rules but one bites here when switched off in the
//! kernel's path: `judged-writes.1`, `.4` and `.6`, `fold-all.2`,
//! `slot-sequence.1`, `stream-numbers.4` and `.6` to `.9`,
//! `client-sessions.7` and `record-key.1` (checked once by hand when this
//! test was written). `writer-judging.1` does not: nothing is applied here,
//! so the applied version its off form reads is the log end's too. E4's
//! table in `kernel_events.rs` applies a batch and bites it.
//!
//! It names no `wire` or `kernel` item: the kernel is reached through its
//! path, and SHAPES's records through the plain codec.

use sim::lead::{
    AnswerOut, Ask, AskBody, Change, ChangeKind, EndItem, Guard, Judged, Key, Path, StreamOption, Val, Verdict,
    Version, Writer,
};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;
use sim::lead_plain_shapes::{put_record, put_steps, Body, Numbers, Outcome, Reader, Record, Step, Type};

/// The refusal codes the model gives (SHAPES 11.7).
const GAP: u8 = 144;
const ABSENT_ROW: u8 = 15;

/// The writer time the model's batch is sealed with.
const CLOCK: u64 = 9;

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
    repeat: u64,
    /// Answers `skipped`, given at once or waiting.
    skipped: u64,
    records: u64,
    waiting: u64,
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

/// A write: a key of a small set across both slots, a field path, a set or
/// a remove, and a guard: none, the version the key had when this copy
/// last took it, or another.
fn change(d: &mut Draw, versions: &[(Key, Version)]) -> Change {
    let partition = d.pick(&[b"p".as_slice(), b"q", b"r"]).to_vec();
    let row = d.pick(&[None, Some(b"a".as_slice()), Some(b"b")]).map(<[u8]>::to_vec);
    let key = Key { group: 1, partition, row };
    let path = match d.below(10) {
        0..=4 => Vec::new(),
        5..=8 => vec![b"f".to_vec()],
        _ => vec![b"f".to_vec(), b"g".to_vec()],
    };
    let kind = if d.below(10) < 7 { ChangeKind::Set(value(d)) } else { ChangeKind::Remove };
    let known = versions.iter().find(|(k, _)| *k == key).map_or(Version::default(), |(_, v)| *v);
    let guard = match d.below(8) {
        0..=4 => Guard::None,
        5 | 6 => Guard::Version(known),
        _ => Guard::Version(Version { epoch: 0, seq: d.below(known.seq + 2) }),
    };
    Change { key, path, kind, guard }
}

/// The next ask of a seed: on one of three streams, a new write right after
/// the stream's mark most often; else a write past a gap, or a copy of one
/// sent before. Now and then the writer raises its floor, so that kept
/// answers are dropped and a copy of one is answered `skipped`.
fn ask(d: &mut Draw, writers: &mut [Writer1], versions: &[(Key, Version)], link: &mut u64) -> Ask {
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
        body: AskBody::Write(change(d, versions)),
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
                    n => panic!("outcome {n} is not a plain write's"),
                };
                Body::Outcome(rows, o)
            }
            k => panic!("record kind {k}"),
        };
        assert_eq!(c.at, end, "a record's length");
        put_record(&mut out, &Record { seq, more: Vec::new(), numbers, mark: None, body, tail: Vec::new() });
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

/// One seed's run: `n` asks, each judged by both paths and compared.
fn run(seed: u64, n: u32, seen: &mut Seen) {
    let opt = StreamOption::parse("kag-c0").expect("kag-c0 is an option");
    let mut m = ModelPath::new_copy(0, 1, opt);
    let mut k = KernelPath::new_copy(0, 1, opt);
    let mut d = Draw(seed);
    let mut writers: Vec<Writer1> = (0..3).map(|_| Writer1::default()).collect();
    let mut versions: Vec<(Key, Version)> = Vec::new();
    let mut link = 0;
    for i in 0..n {
        let a = ask(&mut d, &mut writers, &versions, &mut link);
        let (mut mo, mut ko) = (Vec::new(), Vec::new());
        let mj = m.judge(&a, &mut mo);
        let kj = k.judge(&a, &mut ko);
        let at = format!("seed {seed}, ask {i}: {a:?}");
        assert_eq!(kj, mj, "the judgement, {at}");
        assert_eq!(ko, mo, "the answers given at once, {at}");
        assert_eq!(end_of(&k, false), end_of(&m, true), "the log end, {at}");
        assert_eq!(k.tally(), m.tally(), "the counts, {at}");
        let AskBody::Write(c) = &a.body else { unreachable!("a plain write") };
        note(seen, &mj, &a, &mo);
        seen.skipped += count_skipped(&mo);
        writers[usize::try_from(a.stream - 1).unwrap()].mark = mj.mark;
        if let Verdict::Taken(v) = mj.verdict {
            match versions.iter_mut().find(|(key, _)| *key == c.key) {
                Some((_, kept)) => *kept = v,
                None => versions.push((c.key.clone(), v)),
            }
        }
    }
    // The model seals its open batch; the kernel's stays open until step
    // B6. Then the batch commits in the model, and the answers it lets go
    // are those waiting in the kernel, in order.
    let (open, count) = k.open();
    let mut waiting = Vec::new();
    k.waiting(&mut waiting);
    let mut let_go = Vec::new();
    match m.batch(CLOCK) {
        Some(model) => {
            let (bytes, n) = records_of(&model);
            assert_eq!(count, n, "seed {seed}: the open batch's records");
            assert!(open == bytes, "seed {seed}: the open batch's bytes");
            m.appended(1, 1);
            m.committed(1, &mut let_go);
        }
        None => assert_eq!(count, 0, "seed {seed}: the model has no batch"),
    }
    assert_eq!(waiting, let_go, "seed {seed}: the answers waiting on the open batch");
    seen.records += u64::from(count);
    seen.waiting += u64::try_from(waiting.len()).unwrap();
    seen.skipped += count_skipped(&waiting);
}

fn count_skipped(out: &[AnswerOut]) -> u64 {
    u64::try_from(out.iter().filter(|o| o.answer.skipped).count()).unwrap()
}

/// Counts what one judgement was, by the model's word.
fn note(seen: &mut Seen, j: &Judged, a: &Ask, out: &[AnswerOut]) {
    match j.verdict {
        Verdict::Taken(_) => seen.taken += 1,
        Verdict::Nothing(_) => seen.nothing += 1,
        Verdict::Gap => {
            assert_eq!(out.first().map(|o| o.answer.code), Some(GAP), "gap goes at once");
            seen.gap += 1;
        }
        Verdict::Conflict(_) if j.logged() => seen.conflict_logged += 1,
        Verdict::Conflict(_) => seen.conflict_first += 1,
        Verdict::Refused(ABSENT_ROW) if j.logged() => seen.absent_logged += 1,
        Verdict::Refused(ABSENT_ROW) => seen.absent_first += 1,
        Verdict::Repeat => seen.repeat += 1,
        v => panic!("the model judged {v:?} for a plain write, {a:?}"),
    }
}

#[test]
fn the_kernels_judge_gives_the_models_answers_and_records() {
    let mut seen = Seen::default();
    for seed in 1..=60 {
        run(seed, 160, &mut seen);
    }
    let kinds = [
        ("taken", seen.taken),
        ("a remove of nothing", seen.nothing),
        ("gap", seen.gap),
        ("conflict, first sent", seen.conflict_first),
        ("conflict, resent and logged", seen.conflict_logged),
        ("absent-row, first sent", seen.absent_first),
        ("absent-row, resent and logged", seen.absent_logged),
        ("a repeat", seen.repeat),
        ("a repeat answered skipped", seen.skipped),
        ("records", seen.records),
        ("answers waiting", seen.waiting),
    ];
    for (what, n) in kinds {
        assert!(n > 0, "no {what} came: {seen:?}");
    }
}
