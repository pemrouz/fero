//! The plain model in SHAPES's form, run in the leader-path world.
//!
//! The kernel's path (slice 1a, from step B1) writes SHAPES's bytes, so the
//! world builds its plain model with `Bytes::Shapes` for it. Until that
//! path exists, this test stands one in: `ShapesPath`, a test-only path
//! that runs the model's path and speaks SHAPES at the edge. It turns each
//! batch the model writes into SHAPES's form, with the copy's term and the
//! next record offset in its head, and turns each SHAPES entry back into
//! the model's form before the model applies it. Each row's key it shows as
//! SHAPES's row-key list.
//!
//! It finds the next offset its own way, as the kernel will: from the log's
//! bytes at a gain and at a drop (the last batch's base offset and count),
//! not by counting folded records as the plain model does. Its SHAPES bytes
//! come from the plain codec, which the golden files check
//! (`tests/plain_shapes.rs`), and its model bytes from a reader and writer
//! of this file. So a green seed says: the plain model, in SHAPES's form,
//! writes every batch byte for byte as a path that keeps the log does, term
//! and offset included, reads SHAPES's entries back, and shows the same
//! rows. Three slips of the stand-in, an offset one too high, a term one
//! too high and a next offset kept past a dropped batch, are caught by the
//! `append` monitor.
//!
//! The seeds rarely drop a batch, so a script drops one on purpose: the
//! scenario `transfer-drop` of `lead_script.rs`, run on the stand-in. A
//! leader transfer starts to a cut server, a write is proposed, Raft drops
//! it, and the batch after it must start where the log ends.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::exec::{Chaos, Exec};
use sim::lead::{
    run_lead_seed, AnswerOut, Ask, AskBody, Bytes, ChangeKind, Config, EndItem, Guard, HandIn, Judged, Key, LeadWorld,
    LogEntry, NumberedVisit, Path, PathTally, Plant, Plantable, RowVisit, StreamOption, TableItem, Taken, Val, Version,
    GROUPS, MOVED, RESOURCE, SERVERS,
};
use sim::lead_client::Status;
use sim::lead_path::ModelPath;
use sim::lead_plain_shapes::{
    put_batch, put_bytes, put_steps, put_value, read_batch, Body, Change, Head, Numbers, Outcome, Reader, Record, Step,
    Type,
};

/// The offset of a group's first record (SHAPES 5.3 field 5).
const FIRST_OFFSET: u64 = 1;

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

    fn varint(&mut self) -> u64 {
        let mut r = Reader::new(&self.b[self.at..]);
        let v = r.varint().expect("a varint");
        self.at = self.b.len() - usize::try_from(r.left()).unwrap();
        v
    }

    fn list(&mut self) -> Vec<Vec<u8>> {
        let n = self.varint();
        (0..n)
            .map(|_| {
                let len = usize::try_from(self.varint()).unwrap();
                self.at += len;
                self.b[self.at - len..self.at].to_vec()
            })
            .collect()
    }

    /// A value: the model's tags are SHAPES 4's, with the same bytes.
    fn value(&mut self) -> sim::lead_plain_shapes::Value {
        let mut r = Reader::new(&self.b[self.at..]);
        let v = r.value().expect("a value");
        self.at = self.b.len() - usize::try_from(r.left()).unwrap();
        v
    }
}

fn texts(l: Vec<Vec<u8>>) -> Vec<Step> {
    l.into_iter().map(Step::Text).collect()
}

fn untext(s: &[Step]) -> Vec<Vec<u8>> {
    s.iter()
        .map(|x| match x {
            Step::Text(t) => t.clone(),
            Step::Number(_) => panic!("a number step"),
        })
        .collect()
}

/// A batch in the model's form, as its writer time and SHAPES records.
fn from_model(data: &[u8]) -> (u64, Vec<Record>) {
    let mut c = Cur { b: data, at: 0 };
    let time = c.fixed(8);
    let count = c.fixed(4);
    let mut out = Vec::new();
    for _ in 0..count {
        let len = usize::try_from(c.varint()).unwrap();
        let end = c.at + len;
        let kind = c.byte();
        let seq = c.varint();
        let numbers = Some(Numbers { stream: c.fixed(8), number: c.varint(), floor: c.varint() });
        let rows = texts(c.list());
        let body = match (kind >> 2) & 7 {
            0 => {
                let remove = kind & 3 == 2;
                let path = texts(c.list());
                let value = if remove { None } else { Some(c.value()) };
                let ty = if remove { Type::Remove } else { Type::Update };
                Body::Change(Change { ty, rows, path, at: None, value })
            }
            1 => {
                let o = match c.byte() {
                    1 => Outcome::Refusal(c.byte()),
                    2 => Outcome::Nothing,
                    3 => Outcome::CallTaken,
                    n => panic!("outcome {n} is not run here"),
                };
                Body::Outcome(rows, o)
            }
            k => panic!("record kind {k}"),
        };
        assert_eq!(c.at, end, "a record's length");
        out.push(Record { seq, more: Vec::new(), numbers, mark: false, body, tail: Vec::new() });
    }
    assert_eq!(c.at, data.len(), "bytes after the records");
    (time, out)
}

fn put_list(out: &mut Vec<u8>, l: &[Vec<u8>]) {
    put_varint_model(out, u64::try_from(l.len()).unwrap());
    for s in l {
        put_bytes(out, s);
    }
}

fn put_varint_model(out: &mut Vec<u8>, v: u64) {
    sim::lead_plain_shapes::put_varint(out, v);
}

/// SHAPES records as a batch in the model's form.
fn to_model(time: u64, records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(time.to_le_bytes());
    out.extend(u32::try_from(records.len()).unwrap().to_le_bytes());
    for r in records {
        let n = r.numbers.expect("numbers");
        let mut body = Vec::new();
        let (kind, rows) = match &r.body {
            Body::Change(c) => (if c.ty == Type::Remove { 2 } else { 0 }, &c.rows),
            Body::Outcome(rows, _) => (4, rows),
            other => panic!("a body not in the model: {other:?}"),
        };
        body.push(kind);
        put_varint_model(&mut body, r.seq);
        body.extend(n.stream.to_le_bytes());
        put_varint_model(&mut body, n.number);
        put_varint_model(&mut body, n.floor);
        put_list(&mut body, &untext(rows));
        match &r.body {
            Body::Change(c) => {
                put_list(&mut body, &untext(&c.path));
                if let Some(v) = &c.value {
                    put_value(&mut body, v);
                }
            }
            Body::Outcome(_, Outcome::Refusal(code)) => body.extend([1, *code]),
            Body::Outcome(_, Outcome::Nothing) => body.push(2),
            Body::Outcome(_, Outcome::CallTaken) => body.push(3),
            _ => unreachable!(),
        }
        put_varint_model(&mut out, u64::try_from(body.len()).unwrap());
        out.extend(body);
    }
    out
}

/// A row's key: the model's list as SHAPES's row-key list.
fn key_out(model: &[u8]) -> Vec<u8> {
    let mut c = Cur { b: model, at: 0 };
    let steps = texts(c.list());
    assert_eq!(c.at, model.len(), "bytes after a key");
    let mut out = Vec::new();
    put_steps(&mut out, &steps);
    out
}

/// A SHAPES entry as the model's entry; an empty one stays empty.
fn entry_to_model(e: &LogEntry) -> LogEntry {
    if e.data.is_empty() {
        return e.clone();
    }
    let (head, records) = read_batch(&e.data).expect("SHAPES reads every entry");
    LogEntry { index: e.index, term: e.term, data: to_model(head.time, &records) }
}

/// The next record offset after a log: the last batch's base offset and
/// count, or `before` when no entry holds a batch.
fn next_after(tail: &[LogEntry], before: u64) -> u64 {
    tail.iter().rfind(|e| !e.data.is_empty()).map_or(before, |e| {
        let (head, records) = read_batch(&e.data).expect("SHAPES reads every entry");
        head.base + u64::try_from(records.len()).unwrap()
    })
}

/// The test-only path. `SLIP` plants a mistake in its head: 1 an offset one
/// too high, 2 a term one too high, 3 a next offset not found again when
/// Raft drops a batch, so it still counts the dropped records.
#[derive(Debug)]
struct ShapesPath<const SLIP: u8> {
    inner: ModelPath,
    group: u32,
    term: u64,
    /// The next record offset after the applied entries.
    applied_next: u64,
    /// The next record offset at the log end, while it leads.
    next: u64,
}

impl<const SLIP: u8> Plantable for ShapesPath<SLIP> {
    fn set_plant(&mut self, p: Plant) {
        self.inner.set_plant(p);
    }

    fn carry_from(&mut self, old: &Self) {
        self.inner.carry_from(&old.inner);
    }

    fn set_free_list(&mut self, on: bool) {
        self.inner.set_free_list(on);
    }
}

impl<const SLIP: u8> Path for ShapesPath<SLIP> {
    const BYTES: Bytes = Bytes::Shapes;

    fn new_copy(server: u32, group: u32, opt: StreamOption) -> Self {
        let inner = ModelPath::new_copy(server, group, opt);
        ShapesPath { inner, group, term: 0, applied_next: FIRST_OFFSET, next: FIRST_OFFSET }
    }

    fn judge(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        self.inner.judge(ask, out)
    }

    fn batch(&mut self, clock: u64) -> Option<Vec<u8>> {
        let model = self.inner.batch(clock)?;
        let (time, records) = from_model(&model);
        let base = self.next + u64::from(SLIP == 1);
        let term = self.term + u64::from(SLIP == 2);
        let head = Head { resource: RESOURCE, group: u16::try_from(self.group).unwrap(), term, base, time };
        self.next += u64::try_from(records.len()).unwrap();
        Some(put_batch(&head, &records))
    }

    fn appended(&mut self, index: u64, term: u64) {
        self.inner.appended(index, term);
    }

    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        if SLIP != 3 {
            self.next = next_after(tail, self.applied_next);
        }
        let tail: Vec<LogEntry> = tail.iter().map(entry_to_model).collect();
        self.inner.dropped(target, &tail, out);
    }

    fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>) {
        self.inner.committed(c, out);
    }

    fn apply(&mut self, e: &LogEntry) -> u32 {
        self.applied_next = next_after(core::slice::from_ref(e), self.applied_next);
        self.inner.apply(&entry_to_model(e))
    }

    fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        self.term = term;
        self.next = next_after(tail, self.applied_next);
        let tail: Vec<LogEntry> = tail.iter().map(entry_to_model).collect();
        self.inner.gained(term, &tail);
    }

    fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        self.inner.lost(out);
    }

    fn cut(&mut self, from: u64) {
        self.inner.cut(from);
    }

    fn applied(&self) -> u64 {
        self.inner.applied()
    }

    fn rows(&self, f: &mut RowVisit<'_>) {
        self.inner.rows(&mut |k, v, b| f(&key_out(k), v, b));
    }

    fn table(&self, f: &mut dyn FnMut(TableItem)) {
        self.inner.table(f);
    }

    fn log_end(&self, f: &mut dyn FnMut(EndItem)) {
        self.inner.log_end(&mut |i| match i {
            EndItem::Row { key, version, here, overlay } => {
                f(EndItem::Row { key: key_out(&key), version, here, overlay });
            }
            other => f(other),
        });
    }

    fn tally(&self) -> PathTally {
        self.inner.tally()
    }

    fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.inner.hand_in(h, out)
    }

    fn take(&mut self) -> Taken {
        self.inner.take()
    }

    fn taken(&self) -> u64 {
        self.inner.taken()
    }

    fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)> {
        self.inner.read(key)
    }

    fn read_pass(&self, f: &mut NumberedVisit<'_>) {
        self.inner.read_pass(&mut |row, k, v, b| f(row, &key_out(k), v, b));
    }

    fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        self.inner.key_at(row).map(|k| key_out(&k))
    }

    fn listen(&mut self, on: bool) {
        self.inner.listen(on);
    }
}

/// Runs `seeds` of a configuration on the stand-in, and how many batches
/// the `append` monitor compared.
fn run<const SLIP: u8>(cfg: Config, seeds: core::ops::RangeInclusive<u64>) -> u64 {
    let opt = StreamOption::parse("kag-c0").expect("the pick");
    let mut exec = Exec::new(LeadWorld::<ShapesPath<SLIP>>::new(cfg, opt));
    let mut append = 0;
    for seed in seeds {
        let _ = run_lead_seed(&mut exec, seed);
        append += exec.world().seen().append;
    }
    append
}

#[test]
fn the_plain_model_writes_and_reads_shapes_in_every_configuration() {
    for name in Config::ALL {
        let cfg = Config::named(name).expect("a configuration");
        let batches = run::<0>(cfg, 1..=2);
        assert!(batches > 20, "{name}: only {batches} batches compared");
        let batches = run::<0>(Config { writes_only: true, ..cfg }, 1..=2);
        assert!(batches > 20, "{name}, writes only: only {batches} batches compared");
    }
}

#[test]
fn a_wrong_offset_or_term_is_caught_by_append() {
    let offset = catch_unwind(AssertUnwindSafe(|| run::<1>(Config::BASE, 1..=1))).expect_err("an offset one too high");
    let term = catch_unwind(AssertUnwindSafe(|| run::<2>(Config::BASE, 1..=1))).expect_err("a term one too high");
    for p in [offset, term] {
        let text = p.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.starts_with("monitor: append:"), "caught by another check: {text}");
    }
}

type Shapes<const SLIP: u8> = LeadWorld<ShapesPath<SLIP>>;

/// Ticks until `cond` holds, at most `max` ticks.
fn until<const SLIP: u8>(e: &mut Exec<Shapes<SLIP>>, max: u32, what: &str, cond: impl Fn(&Shapes<SLIP>) -> bool) {
    for _ in 0..max {
        if cond(e.world()) {
            return;
        }
        e.tick();
    }
    assert!(cond(e.world()), "not reached in {max} ticks: {what}");
}

/// Client `c` makes a write to `key`, aimed at `server`; its link ask.
fn write<const SLIP: u8>(e: &mut Exec<Shapes<SLIP>>, c: u32, server: u32, key: &Key, v: Val) -> u64 {
    let now = e.now();
    let s = e.world_mut().client_session(c);
    s.aim(key.group, server);
    let n = u64::try_from(s.asks.len()).unwrap();
    let change = sim::lead::Change { key: key.clone(), path: Vec::new(), kind: ChangeKind::Set(v), guard: Guard::None };
    s.make(AskBody::Write(change), now);
    n
}

/// Ticks until client `c`'s ask has its last answer; its code.
fn done<const SLIP: u8>(e: &mut Exec<Shapes<SLIP>>, c: u32, link_ask: u64, max: u32) -> u8 {
    let at = usize::try_from(link_ask).unwrap();
    let c = usize::try_from(c).unwrap();
    until(e, max, "an ask answered", |w| matches!(w.clients()[c].session.asks[at].status, Status::Done { .. }));
    match e.world().clients()[c].session.asks[at].status {
        Status::Done { code, .. } => code,
        _ => unreachable!("done above"),
    }
}

/// What a dropped batch showed on the stand-in.
#[derive(Debug)]
struct DropRun {
    /// Proposals Raft dropped.
    dropped: u64,
    /// Batches `append` compared before the transfer, up to the drop (the
    /// dropped batch is compared before it is proposed), and in all.
    append_before: u64,
    append_at_drop: u64,
    append: u64,
}

/// The scenario `transfer-drop` (`lead_script.rs`) on the stand-in, from a
/// calm world whose clients make nothing of their own, to the end-of-seed
/// checks.
fn transfer_drop<const SLIP: u8>() -> DropRun {
    let opt = StreamOption::parse("kag-c0").expect("the pick");
    let calm = Chaos { ticks: 0, ..Chaos::CALM };
    let cfg = Config { name: "shapes-drop", chaos: calm, burst_per_1000: 0, skew_max: 0, ..Config::BASE };
    let mut e = Exec::new(Shapes::<SLIP>::new(cfg, opt));
    e.begin(1, Chaos::CALM);
    e.world_mut().record(true);
    until(&mut e, 100, "both groups lead", |w| (0..GROUPS).all(|g| w.leader_of(g).is_some()));
    for _ in 0..5 {
        e.tick();
    }
    let l = e.world().leader_of(0).expect("a leader");
    let a = Key { group: 0, partition: b"a".to_vec(), row: None };
    let first = write(&mut e, 0, l, &a, Val::Obj(vec![(b"g".to_vec(), Val::Int(1))]));
    assert_eq!(done(&mut e, 0, first, 40), 0, "a first write is done");
    let append_before = e.world().seen().append;
    // The transferee is cut, so the transfer stays open until it times out,
    // and the write proposed meanwhile is dropped.
    let t = (l + 1) % SERVERS;
    let now = e.now();
    e.cut_now(t, now + 30);
    e.world_mut().transfer(0, t);
    let w1 = write(&mut e, 0, l, &a, Val::Int(7));
    let s = e.world().clients()[0].session.id;
    until(&mut e, 20, "the write judged", |w| w.notes().iter().any(|n| n.session == s && n.link_ask == w1));
    for _ in 0..2 {
        e.tick();
    }
    let dropped = e.world().counters.dropped;
    let append_at_drop = e.world().seen().append;
    let mine = |o: &&AnswerOut| o.answer.session == s && o.answer.link_ask == w1;
    let first = e.world().drop_answers().iter().find(mine).map(|o| (o.answer.code, o.answer.leader));
    assert_eq!(first, Some((MOVED, Some(t))), "the dropped write was refused moved, naming the target");
    assert_eq!(done(&mut e, 0, w1, 80), 0, "the write landed once the transfer ended");
    // The end of a seed: every link healed, settled, then `finish`.
    e.heal();
    until(&mut e, 200, "settled", Shapes::<SLIP>::settled);
    e.world_mut().close_seed();
    e.world().finish_check();
    DropRun { dropped, append_before, append_at_drop, append: e.world().seen().append }
}

#[test]
fn after_a_dropped_batch_the_next_starts_where_the_log_ends() {
    let d = transfer_drop::<0>();
    assert!(d.dropped >= 1, "Raft dropped no proposal");
    assert!(d.append_at_drop > d.append_before, "the dropped batch was not compared");
    assert!(d.append > d.append_at_drop, "no batch compared after the drop");
}

#[test]
fn a_next_offset_kept_past_a_drop_is_caught_by_append() {
    let p = catch_unwind(AssertUnwindSafe(transfer_drop::<3>)).expect_err("a next offset kept past a drop");
    let text = p.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(text.starts_with("monitor: append:"), "caught by another check: {text}");
}
