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
//! A second run gives the asks in steps: the kernel takes each step's asks
//! at once, warmed together, while the model judges them one at a time.
//! Now and then the model seals what it judged since its last batch, which
//! must be the next part of the kernel's open batch, byte for byte; and now
//! and then the oldest batch sealed is applied on both, while the asks
//! after it are judged on past it, so a key's log end runs ahead of its
//! applied facts. The model leads there, as the copy that judges does, and
//! applies its own batches from its parts; the kernel applies them from
//! their bytes, sealed by the test. After each step and each apply the
//! two must agree on the judgements, the answers given at once, the log
//! end, the applied rows and tables, and what they counted. Three things
//! are left out of that check until step B6, which builds them in the
//! kernel: which entry the log end's kept answers name (the kernel's name
//! none before B6's append), the log end's writer time (the kernel stamps
//! it at B6's seal), and the applies counted from the judge's parts (the
//! kernel applies from bytes before B6).
//!
//! Each of the judge's rules but one bites in the first run when switched
//! off in the kernel's path: `judged-writes.1`, `.4` and `.6`,
//! `fold-all.2`, `slot-sequence.1`, `stream-numbers.4` and `.6` to `.9`,
//! `client-sessions.7` and `record-key.1` (checked once by hand when this
//! test was written). `writer-judging.1` does not: nothing is applied
//! there, so the applied version its off form reads is the log end's too.
//! The second run applies, and bites it (checked once by hand), as E4's
//! table in `kernel_events.rs` does.
//!
//! It names no `wire` or `kernel` item: the kernel is reached through its
//! path, and SHAPES's records through the plain codec.

use sim::lead::{
    AnswerOut, Ask, AskBody, Change, ChangeKind, EndItem, Guard, Judged, Key, LogEntry, Path, PathTally, StreamOption,
    TableItem, Val, Verdict, Version, Writer,
};
use sim::lead_kernel::{KernelPath, RESOURCE};
use sim::lead_path::ModelPath;
use sim::lead_plain_shapes::{
    put_batch, put_record, put_steps, Body, Head, Numbers, Outcome, Reader, Record, Step, Type,
};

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

/// The next ask of a seed: on one of three streams, a new write right after
/// the stream's mark most often; else a write past a gap, or a copy of one
/// sent before. Now and then the writer raises its floor, so that kept
/// answers are dropped and a copy of one is answered `skipped`.
fn ask(
    d: &mut Draw,
    keys: Keys,
    writers: &mut [Writer1],
    versions: &[(Key, Version)],
    link: &mut u64,
    world: bool,
) -> Ask {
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
        body: AskBody::Write(change(d, keys, versions, world)),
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
        let a = ask(&mut d, Keys::Few, &mut writers, &versions, &mut link, false);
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

/// The log end as `end_of` gives it, less what step B6 builds in the
/// kernel: the entry each kept answer names, set to 0, since the kernel's
/// names none before B6's append; and the writer time, set to 0, since the
/// kernel stamps it at B6's seal (`writer-time.3`).
fn end_before_b6<P: Path>(p: &P, model: bool) -> Vec<EndItem> {
    let mut items: Vec<EndItem> = end_of(p, model)
        .into_iter()
        .map(|i| match i {
            EndItem::Kept { slot, stream, number, code, version, current, .. } => {
                EndItem::Kept { slot, stream, number, code, version, current, index: 0 }
            }
            EndItem::Time(_) => EndItem::Time(0),
            other => other,
        })
        .collect();
    items.sort();
    items
}

/// What a path counted, less the applies from the judge's parts, which the
/// kernel's path makes from bytes before step B6.
fn counts_before_b6<P: Path>(p: &P) -> PathTally {
    PathTally { from_parts: 0, earlier_from_bytes: 0, ..p.tally() }
}

/// The two paths agree on all a check compares after a step or an apply.
fn agree(m: &ModelPath, k: &KernelPath, at: &str) {
    assert_eq!(end_before_b6(k, false), end_before_b6(m, true), "the log end, {at}");
    assert_eq!(k.applied(), m.applied(), "the applied index, {at}");
    assert_eq!(rows_of(k, false), rows_of(m, true), "the applied rows, {at}");
    assert_eq!(table_of(k), table_of(m), "the applied tables, {at}");
    assert_eq!(counts_before_b6(k), counts_before_b6(m), "the counts, {at}");
}

/// A batch the model sealed, as each path applies it: the model's entry,
/// and the same records in SHAPES's bytes for the kernel.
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
}

/// One seed's run in steps: `steps` steps of one to `most` asks on `keys`,
/// with seals and applies of part of what was judged between them.
fn run_steps(seed: u64, steps: u32, keys: Keys, most: u64, seen: &mut Seen, stepped: &mut Stepped) {
    let opt = StreamOption::parse("kag-c0").expect("kag-c0 is an option");
    let mut m = ModelPath::new_copy(0, 1, opt);
    m.gained(1, &[]);
    let mut k = KernelPath::new_copy(0, 1, opt);
    let mut d = Draw(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut writers: Vec<Writer1> = (0..3).map(|_| Writer1::default()).collect();
    let mut versions: Vec<(Key, Version)> = Vec::new();
    let mut link = 0;
    // The kernel's open batch keeps every record judged before step B6:
    // the records the model sealed so far are its first `sealed`, in its
    // first `sealed_bytes` bytes.
    let (mut sealed, mut sealed_bytes) = (0u32, 0usize);
    let mut index = 0u64;
    let mut pending: Vec<Sealed> = Vec::new();
    for step in 0..steps {
        let n = 1 + d.below(most);
        let mut asks = Vec::new();
        for _ in 0..n {
            let a = ask(&mut d, keys, &mut writers, &versions, &mut link, true);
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
            let AskBody::Write(c) = &a.body else { unreachable!("a plain write") };
            if let Verdict::Taken(v) = j.verdict {
                match versions.iter_mut().find(|(key, _)| *key == c.key) {
                    Some((_, kept)) => *kept = v,
                    None => versions.push((c.key.clone(), v)),
                }
            }
        }
        seen.skipped += count_skipped(&mo);
        // Now and then the model seals what it judged since its last batch.
        if d.below(3) == 0 {
            if let Some(model) = m.batch(CLOCK) {
                let (bytes, count) = records_of(&model);
                let (open, _) = k.open();
                assert!(open[sealed_bytes..] == bytes[..], "seed {seed}, step {step}: the open batch's next records");
                let mut r = Reader::new(&bytes);
                let records: Vec<Record> = (0..count).map(|_| r.record().expect("a record")).collect();
                let head = Head { resource: RESOURCE, group: 1, term: 1, base: u64::from(sealed) + 1, time: CLOCK };
                index += 1;
                m.appended(index, 1);
                pending.push(Sealed {
                    model: LogEntry { index, term: 1, data: model },
                    kernel: LogEntry { index, term: 1, data: put_batch(&head, &records) },
                });
                sealed += count;
                sealed_bytes += bytes.len();
            }
        }
        // Now and then the oldest batch sealed is applied on both.
        if d.below(3) == 0 && !pending.is_empty() {
            let b = pending.remove(0);
            stepped.behind += u64::from(!pending.is_empty() || k.open().1 > sealed);
            m.apply(&b.model);
            k.apply(&b.kernel);
            agree(&m, &k, &format!("seed {seed}, step {step}: the apply of entry {}", b.model.index));
        }
    }
    // The rest is sealed and appended; nothing more is applied. Then
    // everything commits in the model, and the answers it lets go are
    // those waiting in the kernel, in order.
    let (open, count) = k.open();
    if let Some(model) = m.batch(CLOCK) {
        let (bytes, n) = records_of(&model);
        assert!(open[sealed_bytes..] == bytes[..], "seed {seed}: the open batch's last records");
        sealed += n;
        index += 1;
        m.appended(index, 1);
    }
    assert_eq!(count, sealed, "seed {seed}: the open batch's records");
    let mut waiting = Vec::new();
    k.waiting(&mut waiting);
    let mut let_go = Vec::new();
    m.committed(index, &mut let_go);
    assert_eq!(waiting, let_go, "seed {seed}: the answers waiting on the open batch");
    let t = k.tally();
    stepped.end_differs += t.end_differs;
    stepped.overlay_only += t.overlay_only;
    seen.records += u64::from(count);
    seen.waiting += u64::try_from(waiting.len()).unwrap();
    seen.skipped += count_skipped(&waiting);
}

#[test]
fn steps_of_asks_and_applies_of_part_give_the_models_answers_and_rows() {
    let mut seen = Seen::default();
    let mut stepped = Stepped::default();
    for seed in 1..=60 {
        run_steps(seed, 40, Keys::Few, 8, &mut seen, &mut stepped);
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
        ("a step of several asks", stepped.many),
        ("an apply behind the asks judged", stepped.behind),
        ("a log end ahead of the applied facts", stepped.end_differs),
        ("a key only the overlay held", stepped.overlay_only),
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
        run_steps(seed, 200, Keys::Many(400), 64, &mut seen, &mut stepped);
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
