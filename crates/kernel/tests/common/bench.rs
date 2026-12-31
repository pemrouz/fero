//! The bench of the door tests: one group on one copy, given its inputs
//! one at a time as the shell gives them, with its log beside it. A test
//! asks, seals, places, commits and applies by hand, and reads each answer
//! as a [`Said`].

use kernel::judge::CONFLICT;
use kernel::{Answer, CallAsk, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{AskParts, Item, Write};
use wire::change::{put_steps, Step, Steps};
use wire::num::{len64, put_varint};
use wire::record::Body;
use wire::step::{flag, put_look, put_look_at, put_question, said, End};
use wire::value::{Value, ARRAY};
use wire::version::put_position;
use wire::{Keys, Reader, Version};

use super::ask::{ask, enc, key, link, v, Ask, What, P};
use super::group;

/// The group a bench holds unless its test says another: two slots, as the
/// simulator's runs of one group have.
pub const OPTS: GroupOpts =
    GroupOpts { resource: [5; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// One record of the open batch, as a test reads it: its sequence, its
/// row's second step, its field path, and its value's bytes (`None` for a
/// remove); an outcome record as its row and `outcome`.
pub type Rec = (u64, String, Vec<String>, Option<Vec<u8>>);

/// A field set's record: its sequence, row, one-step path and value.
pub fn field(seq: u64, row: &str, key: &str, value: &Value) -> Rec {
    (seq, row.into(), vec![key.into()], Some(enc(value)))
}

/// A batch's list (SHAPES 7.5 `ANSWER` field 10, spec/SURFACE.md 5.8 pick
/// 2), as a test builds it: one entry an item, each its version's
/// sequence as a position's bytes, and an op's result.
pub fn list(entries: &[(u64, Option<Vec<u8>>)]) -> Vec<u8> {
    let mut out = vec![ARRAY];
    put_varint(&mut out, entries.len() as u64);
    for (seq, made) in entries {
        out.push(ARRAY);
        put_varint(&mut out, if made.is_some() { 2 } else { 1 });
        let mut at = Vec::new();
        put_position(&mut at, v(*seq));
        out.extend(enc(&Value::Bytes(at)));
        if let Some(m) = made {
            out.extend(m);
        }
    }
    out
}

/// An answer, as a test reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub link: u32,
    /// The ask's number.
    pub ask: u64,
    pub copy: u64,
    pub code: u8,
    /// The sequences of its version and its current.
    pub version: Option<u64>,
    pub current: Option<u64>,
    pub skipped: bool,
    /// The server a `moved` names.
    pub server: Option<u32>,
    /// The value it carries: an op's result, a batch's list, or the place of
    /// a batch's item refused, a varint.
    pub value: Option<Vec<u8>>,
}

/// Refused by `code`, a first send's.
pub fn refused(ask: u64, code: u8) -> Said {
    Said { link: link(0), ask, copy: 0, code, version: None, current: None, skipped: false, server: None, value: None }
}

/// Done, at the version of sequence `seq`.
pub fn done(ask: u64, seq: u64) -> Said {
    Said { version: Some(seq), ..refused(ask, 0) }
}

/// Done, with a value.
pub fn made(ask: u64, seq: u64, value: Vec<u8>) -> Said {
    Said { value: Some(value), ..done(ask, seq) }
}

/// Refused `conflict`, the row at sequence `current`.
pub fn conflict(ask: u64, current: u64) -> Said {
    Said { current: Some(current), ..refused(ask, CONFLICT) }
}

impl Said {
    /// The answer to copy `copy`.
    pub fn copy(self, copy: u64) -> Said {
        Said { link: link(copy), copy, ..self }
    }

    /// A batch's refusal, for its item `n`.
    pub fn item(self, n: u8) -> Said {
        Said { value: Some(vec![n]), ..self }
    }

    /// The same, carrying `value`.
    pub fn with(self, value: &Value) -> Said {
        Said { value: Some(enc(value)), ..self }
    }

    pub fn read(a: &Answer, value: Option<Vec<u8>>) -> Said {
        Said {
            link: a.reply.link,
            ask: a.reply.ask,
            copy: a.copy,
            code: a.code,
            version: a.version.map(|v| v.seq()),
            current: a.current.map(|v| v.seq()),
            skipped: a.skipped,
            server: a.server,
            value,
        }
    }
}

/// The answers to an ask that holds its number.
impl Ask {
    /// Its token's link and ask number, by which a question names a call.
    pub fn name(&self) -> (u32, u64) {
        self.token.unwrap_or_else(|| (link(self.copy), self.number.expect("the test numbers this ask")))
    }

    pub fn refused(&self, code: u8) -> Said {
        let (link, ask) = self.name();
        Said { link, copy: self.copy, ..refused(ask, code) }
    }

    /// Done, at the version of sequence `seq`.
    pub fn done(&self, seq: u64) -> Said {
        Said { version: Some(seq), ..self.refused(0) }
    }

    /// Done, its answer's value and version no more kept.
    pub fn skipped(&self) -> Said {
        Said { skipped: true, ..self.refused(0) }
    }
}

/// The reply token of `a`, whose number is `number`.
fn reply(a: &Ask, number: u64) -> Reply {
    let (link, ask) = a.token.unwrap_or((link(a.copy), number));
    Reply { link, tag: 4, ask, session: 1 }
}

/// A row a look says a write changes: its key's bytes, and the row before
/// and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub key: Vec<u8>,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

/// The flag of a step's first question.
pub const FIRST: u8 = flag::FIRST;

/// What a look reads: the room of the partition `P`, or a row of it, or a
/// place in one.
#[derive(Clone, Copy)]
pub enum Look<'a> {
    Room,
    Row(&'a str),
    Place(&'a str, &'a [Step<'a>]),
}

/// The bytes of a question (SHAPES 10.2) of the step of `call`, its token's
/// link and ask number: its flags; the code and the value its handler ended
/// with, if it did; its writes so far; and what a look reads.
pub fn question(call: (u32, u64), flags: u8, end: Option<(u8, &Value)>, writes: &[Ask], looks: &[Look<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let value = end.map(|(_, value)| enc(value));
    let end = end.zip(value.as_ref()).map(|((code, _), value)| End { code, value });
    put_question(&mut out, call, flags, end.as_ref(), len64(writes));
    out.extend(writes.iter().flat_map(Ask::bytes));
    if end.is_none() {
        put_varint(&mut out, len64(looks));
    }
    for look in looks {
        match look {
            Look::Room => put_look(&mut out, true, &ask("", &[], What::Remove).keyed(&[P]).rows()),
            Look::Row(row) => put_look(&mut out, false, &key(P, row)),
            Look::Place(row, path) => {
                let mut steps = Vec::new();
                put_steps(&mut steps, path);
                put_look_at(&mut out, &key(P, row), &steps);
            }
        }
    }
    out
}

/// What is said to a question whose write at `at` is refused by `code`,
/// naming a row's version or a fence, or nothing (SHAPES 10.2).
pub fn refusal(at: u8, code: u8, names: Option<Version>) -> Vec<u8> {
    let mut out = vec![said::REFUSED, at, code, u8::from(names.is_some())];
    if let Some(version) = names {
        put_position(&mut out, version);
    }
    out
}

/// One entry of a log: its index, its term and its bytes.
pub type Logged = (u64, u64, Vec<u8>);

pub struct Bench {
    pub g: Group,
    pub c: Chunks,
    /// What the last step gave.
    pub fx: Effects,
    /// The term the copy leads in, if any.
    pub term: Option<u64>,
    /// The entries it knows: those it appended, or a test gave it.
    pub log: Vec<Logged>,
    /// The batch sealed and not yet given its place in the log.
    pub waits: Option<Vec<u8>>,
    /// The next number of stream 1.
    pub next: u64,
    /// The clock a seal reads.
    pub clock: u64,
    /// Whether a step is given the batches held, as the shell gives them.
    /// A test of asks that read none of them says no, and so shows it.
    pub door: bool,
}

/// The entries of `log` past the applied one.
fn past(log: &[Logged], applied: u64) -> &[Logged] {
    &log[log.partition_point(|e| e.0 <= applied)..]
}

/// The same, as Raft gives a tail.
fn tail(log: &[Logged], applied: u64) -> Vec<Entry<'_>> {
    past(log, applied).iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect()
}

impl Bench {
    /// The version's sequence a row holds at the log end.
    pub fn end_seq(&self, row: &str) -> u64 {
        let want = key(P, row);
        let mut found = 0;
        self.g.log_end(&self.c, &mut |e| {
            if let EndItem::Row { key, version, .. } = e {
                if key == want {
                    found = version.seq();
                }
            }
        });
        found
    }

    /// A new copy that leads in `term`, with nothing to fold.
    pub fn lead(term: u64) -> Bench {
        let mut b = Bench::follower();
        b.gain(term);
        b
    }

    /// A new copy that does not lead.
    pub fn follower() -> Bench {
        Bench::of(&OPTS)
    }

    /// The same, of a group made with `opts`.
    pub fn of(opts: &GroupOpts) -> Bench {
        let (g, c, fx) = (group(opts), Chunks::new(), Effects::new());
        Bench { g, c, fx, term: None, log: Vec::new(), waits: None, next: 1, clock: 5, door: true }
    }

    /// The copy leads in `term`; what its log holds past the applied entry
    /// is the tail it folds.
    pub fn gain(&mut self, term: u64) {
        let tail = tail(&self.log, self.g.applied());
        self.g.step(&mut self.c, Input::Gained { term, tail: &tail }, &mut self.fx);
        self.term = Some(term);
    }

    /// The copy leads no more, and the batch that waits goes with its term:
    /// the answers that go.
    pub fn lose(&mut self) -> Vec<Said> {
        self.step(Input::Lost);
        (self.term, self.waits) = (None, None);
        self.now()
    }

    /// One input, with every batch the copy holds sealed and not applied
    /// through the door, the one that waits for its place as index 0
    /// (DESIGN 2.5).
    pub fn step(&mut self, i: Input<'_>) {
        if !self.door {
            return self.g.step(&mut self.c, i, &mut self.fx);
        }
        let sealed = past(&self.log, self.g.applied()).iter().map(|e| (e.0, &e.2[..]));
        let held: Vec<(u64, &[u8])> = sealed.chain(self.waits.iter().map(|b| (0, &b[..]))).collect();
        self.g.step_held(&mut self.c, i, &held, &mut self.fx);
    }

    /// One question: what is said to it; none when the open batch must be
    /// sealed first.
    pub fn question(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut keys = Keys::new();
        let mut r = Reader::new(bytes);
        let q = r.question(&mut keys).expect("a test's question reads strictly");
        assert!(r.is_done());
        self.step(Input::Step(q));
        assert_eq!(self.fx.full.is_some(), self.fx.said.is_empty(), "something is said, or the batch is full");
        self.fx.full.is_none().then(|| self.fx.said.clone())
    }

    /// A look of a step after `writes`: what is said to it.
    pub fn look(&mut self, call: (u32, u64), flags: u8, writes: &[Ask], looks: &[Look<'_>]) -> Vec<u8> {
        self.question(&question(call, flags, None, writes, looks)).expect("there is room")
    }

    /// The end of a step that gives nothing back: what is said to it.
    pub fn ends(&mut self, call: (u32, u64), flags: u8, writes: &[Ask]) -> Vec<u8> {
        self.question(&question(call, flags, Some((0, &Value::Undefined)), writes, &[])).expect("there is room")
    }

    /// A step in one question, its end, by `code` with `value`: the answers
    /// at once. It must stand.
    pub fn end_as(&mut self, call: (u32, u64), code: u8, value: &Value, writes: &[Ask]) -> Vec<Said> {
        let told = self.question(&question(call, FIRST, Some((code, value)), writes, &[]));
        assert_eq!(told.expect("there is room")[0], said::STANDS, "the end of {call:?}");
        self.now()
    }

    /// Gives `asks` through the door in one step, a call alone: their
    /// numbers.
    pub fn asks(&mut self, asks: &[Ask]) -> Vec<u64> {
        let mut number = |a: &Ask| {
            a.number.unwrap_or_else(|| {
                self.next += 1;
                self.next - 1
            })
        };
        let numbers: Vec<u64> = asks.iter().map(&mut number).collect();
        if let [a @ Ask { what: What::Call, .. }] = asks {
            let &Ask { stream, floor, copy, before, .. } = a;
            let (rows, number) = (a.rows(), numbers[0]);
            let rows = Reader::new(&rows).steps().expect("a test's row key reads strictly");
            self.step(Input::Call(CallAsk { reply: reply(a, number), stream, number, floor, copy, before, rows }));
            return numbers;
        }
        self.as_read(asks, &numbers, |b, list| b.step(Input::Asks(list)));
        numbers
    }

    /// `f` on `asks`, none a call, as the door reads them, each with its
    /// number.
    fn as_read(&mut self, asks: &[Ask], numbers: &[u64], f: impl FnOnce(&mut Bench, &[kernel::Ask<'_>])) {
        let writes: Vec<(Vec<u8>, Vec<u8>)> =
            asks.iter().map(|a| (a.bytes(), a.more.iter().flat_map(Ask::bytes).collect())).collect();
        let mut keys = Keys::new();
        let mut list = Vec::new();
        for ((a, &number), (first, next)) in asks.iter().zip(numbers).zip(&writes) {
            let item = match a.what {
                What::Mark(slot) => Item::Mark(slot),
                _ => {
                    let first = Reader::new(first).ask_write(&mut keys).expect("a test's write reads strictly");
                    Item::Write(Write { next, ..first })
                }
            };
            let &Ask { stream, floor, copy, before, count, .. } = a;
            let parts = AskParts { stream, number, floor, copy, before, count, item };
            list.push(kernel::Ask { reply: reply(a, number), parts });
        }
        f(self, &list);
    }

    /// A look at `asks`, numbered writes of one slot (spec/RULES.md 3): the
    /// pairs of each looked at. None when the open batch must be sealed first.
    pub fn tried(&mut self, asks: &[Ask]) -> Option<Vec<Vec<Pair>>> {
        let numbers: Vec<u64> = asks.iter().map(|a| a.number.expect("the test numbers this ask")).collect();
        self.as_read(asks, &numbers, |b, list| b.step(Input::Look(list)));
        assert_eq!(self.now(), [], "a look answers nothing");
        if self.fx.full.is_some() {
            assert_eq!((self.fx.looked, self.fx.said.len()), (0, 0), "a look that waits for a seal says nothing");
            return None;
        }
        let (mut r, mut keys, mut last) = (Reader::new(&self.fx.said), Keys::new(), None);
        let mut all = Vec::new();
        for _ in 0..self.fx.looked {
            let mut pairs = Vec::new();
            loop {
                let key = r.steps().unwrap();
                if key.left() == 0 {
                    break;
                }
                let mut row = |last: Option<&Pair>| match r.u8().unwrap() {
                    said::GONE => None,
                    said::WROTE => Some(r.value(&mut keys).unwrap().to_vec()),
                    said::LAST => last.expect("a pair before this one").after.clone(),
                    b => panic!("no such row: {b}"),
                };
                let before = row(last.as_ref());
                let pair = Pair { key: key.bytes().to_vec(), before, after: row(None) };
                last = Some(pair.clone());
                pairs.push(pair);
            }
            all.push(pairs);
        }
        assert!(r.is_done(), "a look says no more than its pairs");
        Some(all)
    }

    /// `a`, a numbered write, refused by its resource's check, with `code`,
    /// for the row with the key `row`.
    pub fn refuse(&mut self, a: &Ask, code: u8, row: &[u8]) {
        let number = a.number.expect("the test numbers this ask");
        self.as_read(core::slice::from_ref(a), &[number], |b, list| b.step(Input::Refuse(&list[0], code, row)));
        assert_eq!(self.fx.full, None);
    }

    /// One ask: its number.
    pub fn ask(&mut self, a: Ask) -> u64 {
        self.asks(&[a])[0]
    }

    /// One ask: the answers that go at once.
    pub fn judge(&mut self, a: &Ask) -> Vec<Said> {
        self.asks(core::slice::from_ref(a));
        self.now()
    }

    /// The entries it knows and has not applied.
    pub fn unapplied(&self) -> &[Logged] {
        past(&self.log, self.g.applied())
    }

    /// The same bench, its next seal's clock at `clock`.
    pub fn at(&mut self, clock: u64) -> &mut Bench {
        self.clock = clock;
        self
    }

    /// The open batch sealed, left to wait for its place: its bytes, none
    /// when it held no record, and then none waits.
    pub fn seal(&mut self) -> Vec<u8> {
        self.step(Input::Seal { clock: self.clock });
        let data = core::mem::take(&mut self.fx.batch);
        if !data.is_empty() {
            self.waits = Some(data.clone());
        }
        data
    }

    /// The batch that waits given its place, the log's next entry: its
    /// index.
    pub fn place(&mut self) -> u64 {
        self.place_at(self.log.last().map_or(1, |e| e.0 + 1))
    }

    /// The same, at `index`.
    pub fn place_at(&mut self, index: u64) -> u64 {
        let term = self.term.expect("a copy that appends leads");
        self.step(Input::Appended { index, term });
        self.log.push((index, term, self.waits.take().expect("a batch waits")));
        index
    }

    /// The open batch sealed and given its place: its index.
    pub fn append(&mut self) -> u64 {
        self.seal();
        self.place()
    }

    /// The entries up to `index` committed: the answers that go.
    pub fn commit(&mut self, index: u64) -> Vec<Said> {
        self.step(Input::Committed { index });
        self.now()
    }

    /// Entry `index` applied: how many notices it made.
    pub fn apply(&mut self, index: u64) -> u32 {
        let (_, term, data) = self.log.iter().find(|e| e.0 == index).expect("an entry the test holds").clone();
        self.step(Input::Apply(Entry { index, term, data: &data }));
        self.fx.made
    }

    /// The open batch sealed, placed, committed and applied: the answers
    /// its commit sent.
    pub fn through(&mut self) -> Vec<Said> {
        let index = self.append();
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    /// Raft dropped the batch that waits, a transfer naming the server
    /// `target`: the answers that go.
    pub fn drop_batch(&mut self, target: Option<u32>) -> Vec<Said> {
        let tail = tail(&self.log, self.g.applied());
        self.g.step(&mut self.c, Input::Dropped { target, tail: &tail }, &mut self.fx);
        self.waits = None;
        self.now()
    }

    /// The answers the last step gave, each with the value it carries.
    pub fn now(&self) -> Vec<Said> {
        let value = |answer: u32| {
            let e = self.fx.ends.iter().find(|e| e.answer == answer)?;
            let (at, len) = (usize::try_from(e.value.at).unwrap(), usize::try_from(e.value.len).unwrap());
            Some(self.fx.results[at..at + len].to_vec())
        };
        (0..).zip(&self.fx.answers).map(|(i, a)| Said::read(a, value(i))).collect()
    }

    /// A take: the calls it hands up, each by its name.
    pub fn take(&mut self) -> Vec<(u32, u64)> {
        self.step(Input::Take);
        self.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect()
    }

    /// Every answer waiting on a record; a value goes with the commit.
    pub fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(Said::read(&a, None)));
        out
    }

    /// The answer to ask `number`: given in the last step, or the latest
    /// one waiting.
    pub fn answer(&self, number: u64) -> Said {
        let mut all = self.now().into_iter().chain(self.waiting());
        all.rfind(|a| a.ask == number).unwrap_or_else(|| panic!("no answer to ask {number}"))
    }

    /// How many records the open batch holds.
    pub fn count(&self) -> u32 {
        self.g.open().1
    }

    /// The open batch's records, in bytes, and how many.
    pub fn open(&self) -> (Vec<u8>, u32) {
        let (bytes, count) = self.g.open();
        (bytes.to_vec(), count)
    }

    /// The open batch's records, in order.
    pub fn records(&self) -> Vec<Rec> {
        let (bytes, count) = self.g.open();
        let mut r = Reader::new(bytes);
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for _ in 0..count {
            let rec = r.record(&mut keys).expect("the judge's records read strictly");
            let texts = |s: Steps<'_>| -> Vec<String> {
                s.map(|st| match st {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => format!("#{n}"),
                })
                .collect()
            };
            out.push(match rec.body {
                Body::Change { change, .. } => {
                    let row = texts(change.rows()).get(1).cloned().unwrap_or_default();
                    (rec.seq, row, texts(change.path()), change.value().map(<[u8]>::to_vec))
                }
                Body::Outcome { row, outcome, .. } => {
                    let row = texts(row).pop().unwrap_or_default();
                    (rec.seq, row, vec![format!("{outcome:?}")], None)
                }
                other => panic!("a record the judge does not make here: {other:?}"),
            });
        }
        out
    }

    /// The whole log end as a set, each fact as its debug text.
    pub fn end(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("{e:?}")));
        out.sort_unstable();
        out
    }

    /// What the last step judged: each ask's verdict, the sequence it was
    /// stamped with, and the mark.
    #[cfg(feature = "tally")]
    pub fn judged(&self) -> Vec<(kernel::Verdict, Option<u64>, u64)> {
        self.fx.judged.iter().map(|j| (j.verdict, j.stamped.map(|v| v.seq()), j.mark)).collect()
    }

    /// The applied rows, in the order the copy holds them: each key's
    /// bytes, its version's sequence and its value's bytes.
    pub fn rows(&self) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, b| out.push((k.to_vec(), v.seq(), b.to_vec())));
        out
    }

    /// The applied tables, sorted: each copy lists a stream where it first
    /// found it.
    pub fn table(&self) -> Vec<TableItem> {
        let mut out = Vec::new();
        self.g.table(&mut |t| out.push(t));
        out.sort_unstable();
        out
    }

    /// The applied value of row `["p", row]`, if it is there.
    pub fn value(&self, row: &str) -> Option<Vec<u8>> {
        self.value_in(P, row)
    }

    /// The applied value of row `[part, row]`, if it is there.
    pub fn value_in(&self, part: &str, row: &str) -> Option<Vec<u8>> {
        let want = key(part, row);
        let mut found = None;
        self.g.rows(&self.c, &mut |k, _, b| {
            if k == want {
                found = Some(b.to_vec());
            }
        });
        found
    }
}
