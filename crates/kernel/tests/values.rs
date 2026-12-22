//! The value at the log end, read for every check (spec/SURFACE.md 5.6,
//! A2's frame, "The tests, written before the code", V1 to V11), through
//! the door:
//!
//! - V1, V2: a field's `absent` and `present` (`field-guards.1`), read on
//!   the field at the log end, wherever its records sit, and on a row not
//!   there;
//! - V3 to V7: the ops (`judged-writes.2`, `.3`): their results with
//!   JavaScript's numbers, the record a plain set of the result, the answer
//!   at the commit carrying the result, what is missing, the bounds, what
//!   is not a number, and one row written by ops many times wherever its
//!   records sit;
//! - V8: sizes (`writer-judging.8`): a field op that would take a row past
//!   64 MiB, and an op whose ask could never fit with 8 bytes more;
//! - V9: a repeat of an op carries its version and no result (the hand-in
//!   half is in `tests/hand.rs`);
//! - V10: what stays left out;
//! - V11: each of A2's four ids, switched off in a copy of this binary,
//!   turns its tests red, and since `equals` (spec/SURFACE.md 5.11)
//!   `field-guards.1` turns Q2 red and `judged-writes.1` Q1;
//! - Q1 to Q4 (5.11, "The tests of the guard and the client"): the
//!   `equals` guard on a row and on a field at the log end, on a row not
//!   there, and every way a write comes (a batch's item in
//!   `tests/batches.rs`, a hand-in's change in `tests/hand.rs`);
//! - since A2's review: a deriver's marked op, its record and its
//!   refusal at a bound (`srchi-marks.6`).
//!
//! Every ask is in stream 1, numbered from 1 by the harness (a deriver's
//! in its reader's stream, numbered by its test), with the number before
//! it 0, so no gap is ever met and a refused first send's number is never
//! used again.
#![allow(clippy::float_arithmetic)]

use kernel::judge::{ABSENT_ROW, BAD_SHAPE, CONFLICT, LEFT_OUT, TOO_LARGE};
use kernel::{Answer, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_write, AskParts, Guard, Item, Write};
use wire::change::{Step, Type};
use wire::op::{put_number, Op};
use wire::record::{Body, Outcome, HAS_MARK, MARK_STREAM};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [5; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// A deriver reader's stream: bit 63, a name part, source slot 7.
const DERIVER: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

/// Set in a copy of this binary: the id it names is switched off (V11).
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_VALUES_OFF";

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

fn enc(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

/// The number the machine's double `x` is, in its one legal form.
fn num(x: f64) -> Vec<u8> {
    let mut out = Vec::new();
    put_number(&mut out, x.to_bits());
    out
}

fn float(x: f64) -> Value {
    Value::Float(x.to_bits())
}

/// A guard, as a test names it; `equals` with its operand.
#[derive(Clone, Debug)]
enum G {
    None,
    Version(u64),
    Absent,
    Present,
    Equals(Value),
    Lock,
}

/// An op, as a test names it; a bound is any value.
#[derive(Clone, Debug)]
enum O {
    Add,
    Max,
    Min,
    Bounded(Option<Value>, Option<Value>),
}

/// One ask on the row `["p", row]` at `path`.
#[derive(Clone, Debug)]
struct A {
    row: String,
    path: Vec<String>,
    /// The value set, an op's operand; `None` for a remove.
    value: Option<Value>,
    guard: G,
    op: Option<O>,
    /// An insert: its write is built by hand, since `wire`'s read refuses
    /// an op on one (V10).
    insert: bool,
    /// The number of an ask sent again; else the harness numbers it.
    number: Option<u64>,
    copy: u64,
    /// Its stream: 1, or a deriver reader's, whose writes are marked.
    stream: u64,
}

fn set(row: &str, path: &[&str], value: Value) -> A {
    A {
        row: row.to_string(),
        path: path.iter().map(|s| s.to_string()).collect(),
        value: Some(value),
        guard: G::None,
        op: None,
        insert: false,
        number: None,
        copy: 0,
        stream: 1,
    }
}

fn remove(row: &str, path: &[&str]) -> A {
    A { value: None, ..set(row, path, Value::Null) }
}

fn add(row: &str, path: &[&str], n: Value) -> A {
    A { op: Some(O::Add), ..set(row, path, n) }
}

fn op(row: &str, path: &[&str], o: O, n: Value) -> A {
    A { op: Some(o), ..set(row, path, n) }
}

impl A {
    fn guard(self, guard: G) -> A {
        A { guard, ..self }
    }
    fn again(self, number: u64, copy: u64) -> A {
        A { number: Some(number), copy, ..self }
    }
    /// A deriver's marked write, numbered `number` in the reader's stream.
    fn from(self, number: u64) -> A {
        A { number: Some(number), stream: DERIVER, ..self }
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16.
    fn bytes(&self) -> Vec<u8> {
        let rows = [Step::Text("p"), Step::Text(&self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let value = self.value.as_ref().map(enc);
        let equal = match &self.guard {
            G::Equals(operand) => enc(operand),
            _ => Vec::new(),
        };
        let guard = match self.guard {
            G::None => Guard::None,
            G::Version(seq) => Guard::Version(v(seq)),
            G::Absent => Guard::Absent,
            G::Present => Guard::Present,
            G::Equals(_) => Guard::Equals(&equal),
            G::Lock => Guard::Lock("me", v(1)),
        };
        let (lo, hi) = match &self.op {
            Some(O::Bounded(lo, hi)) => (lo.as_ref().map(enc), hi.as_ref().map(enc)),
            _ => (None, None),
        };
        let mut out = Vec::new();
        match (&self.op, &value) {
            (Some(o), Some(operand)) if !self.insert => {
                let o = match o {
                    O::Add => Op::Add,
                    O::Max => Op::Max,
                    O::Min => Op::Min,
                    O::Bounded(..) => Op::Bounded { min: lo.as_deref(), max: hi.as_deref() },
                };
                put_ask_op_write(&mut out, self.stream == DERIVER, &rows, &path, operand, guard, o);
            }
            _ => {
                let ty = match (self.insert, &value) {
                    (true, _) => Type::Insert,
                    (false, Some(_)) => Type::Update,
                    (false, None) => Type::Remove,
                };
                put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
            }
        }
        out
    }
}

/// An answer, as a test reads it: the ask's number, its copy, its code,
/// the sequences of its version and current, and the result it carries.
type Said = (u64, u64, u8, Option<u64>, Option<u64>, Option<Vec<u8>>);

fn done(number: u64, seq: u64) -> Said {
    (number, 0, 0, Some(seq), None, None)
}

/// Done, with the result `made`.
fn made(number: u64, seq: u64, made: Vec<u8>) -> Said {
    (number, 0, 0, Some(seq), None, Some(made))
}

fn conflict(number: u64, current: u64) -> Said {
    (number, 0, CONFLICT, None, Some(current), None)
}

fn refused(number: u64, code: u8) -> Said {
    (number, 0, code, None, None, None)
}

/// One group on one copy, judging asks, with every batch it sealed held
/// for the door.
struct J {
    g: Group,
    c: Chunks,
    fx: Effects,
    /// Each batch sealed and appended, by its entry's index, until applied.
    entries: Vec<(u64, Vec<u8>)>,
    /// The batch sealed and not yet given its place, the door's index 0.
    waits: Option<Vec<u8>>,
    /// The next number of stream 1.
    next: u64,
}

impl J {
    fn new() -> J {
        let mut j =
            J { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), entries: Vec::new(), waits: None, next: 1 };
        // In the copy of this binary that a bite runs, with one id off.
        #[cfg(feature = "switch")]
        if let Some(id) = std::env::var_os(OFF) {
            rule::switch_off(id.to_str().unwrap());
        }
        j.g.step(&mut j.c, Input::Gained { term: 1, tail: &[] }, &mut j.fx);
        j
    }

    /// Gives `asks` through the door in one step: their numbers.
    fn judge(&mut self, asks: &[A]) -> Vec<u64> {
        let numbers: Vec<u64> = asks
            .iter()
            .map(|a| {
                a.number.unwrap_or_else(|| {
                    self.next += 1;
                    self.next - 1
                })
            })
            .collect();
        let bytes: Vec<Vec<u8>> = asks.iter().map(A::bytes).collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&bytes)
            .zip(&numbers)
            .map(|((a, b), &number)| {
                let mut w = Reader::new(b).ask_write(&mut keys).expect("a test's write reads strictly");
                if a.insert {
                    w = Write { op: Some(Op::Add), ..w };
                }
                let parts = AskParts {
                    stream: a.stream,
                    number,
                    floor: 0,
                    copy: a.copy,
                    before: 0,
                    count: 1,
                    item: Item::Write(w),
                };
                kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts }
            })
            .collect();
        let mut held: Vec<(u64, &[u8])> = self.entries.iter().map(|e| (e.0, &e.1[..])).collect();
        if let Some(b) = &self.waits {
            held.push((0, b));
        }
        self.g.step_held(&mut self.c, Input::Asks(&list), &held, &mut self.fx);
        numbers
    }

    /// One ask: its number.
    fn ask(&mut self, a: A) -> u64 {
        self.judge(&[a])[0]
    }

    /// The answers the last step gave, each with the result it carries.
    fn now(&self) -> Vec<Said> {
        let result = |i: u32| {
            self.fx.ends.iter().find(|e| e.answer == i).map(|e| {
                let at = usize::try_from(e.value.at).unwrap();
                self.fx.results[at..at + usize::try_from(e.value.len).unwrap()].to_vec()
            })
        };
        (0u32..).zip(&self.fx.answers).map(|(i, a)| said(a, result(i))).collect()
    }

    /// Every answer waiting, with no result: a result goes with the commit.
    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a, None)));
        out
    }

    /// The answer to copy `copy` of ask `number`: given in the last step,
    /// or the latest one waiting.
    fn answer(&self, number: u64, copy: u64) -> Said {
        self.now()
            .into_iter()
            .chain(self.waiting())
            .rfind(|a| a.0 == number && a.1 == copy)
            .unwrap_or_else(|| panic!("no answer to ask {number}, copy {copy}"))
    }

    fn records(&self) -> u32 {
        self.g.open().1
    }

    /// The open batch sealed, left to wait for its place.
    fn seal_waits(&mut self) {
        self.g.step(&mut self.c, Input::Seal { clock: 5 }, &mut self.fx);
        self.waits = Some(core::mem::take(&mut self.fx.batch));
    }

    /// The batch that waits given its place as entry `index`.
    fn place(&mut self, index: u64) {
        self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
        let data = self.waits.take().expect("a batch waits");
        self.entries.push((index, data));
    }

    /// The open batch sealed and appended as entry `index`.
    fn seal(&mut self, index: u64) {
        self.seal_waits();
        self.place(index);
    }

    /// Entries up to `index` committed: the answers that go.
    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        self.now()
    }

    fn apply(&mut self, index: u64) {
        let k = self.entries.iter().position(|e| e.0 == index).expect("an entry the test sealed");
        let (_, data) = self.entries.remove(k);
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
    }

    /// The open batch sealed as entry `index`, committed and applied: the
    /// answers the commit sent.
    fn through(&mut self, index: u64) -> Vec<Said> {
        self.seal(index);
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    /// The applied value of row `["p", row]`, if it is there.
    fn value(&self, row: &str) -> Option<Vec<u8>> {
        let mut want = Vec::new();
        wire::change::put_steps(&mut want, &[Step::Text("p"), Step::Text(row)]);
        let mut found = None;
        self.g.rows(&self.c, &mut |k, _, b| {
            if k == want.as_slice() {
                found = Some(b.to_vec());
            }
        });
        found
    }

    /// The version's sequence a row holds at the log end.
    fn end_seq(&self, row: &str) -> u64 {
        let mut want = Vec::new();
        wire::change::put_steps(&mut want, &[Step::Text("p"), Step::Text(row)]);
        let mut found = 0;
        self.g.log_end(&self.c, &mut |e| {
            if let kernel::EndItem::Row { key, version, .. } = e {
                if key == want.as_slice() {
                    found = version.seq();
                }
            }
        });
        found
    }

    /// The open batch's records: each change's type, field path's bytes
    /// and value's bytes.
    fn logged(&self) -> Vec<(Type, Vec<u8>, Option<Vec<u8>>)> {
        let (bytes, count) = self.g.open();
        let mut r = Reader::new(bytes);
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for _ in 0..count {
            let rec = r.record(&mut keys).expect("a record reads strictly");
            if let Body::Change { change, .. } = rec.body {
                out.push((change.ty(), change.path().bytes().to_vec(), change.value().map(<[u8]>::to_vec)));
            }
        }
        out
    }
}

fn said(a: &Answer, result: Option<Vec<u8>>) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), result)
}

/// V1: a field's `absent` and `present` read the field at the log end on
/// a row there: never written, written in the open batch, in a batch
/// sealed and not yet applied (read through the door), applied, removed
/// in the open batch, removed and applied, holding `undefined`, and below
/// a parent that is a number. Each refusal is `conflict` with the row's
/// version at the log end.
#[test]
fn v1_a_fields_absent_and_present_read_the_field_at_the_log_end() {
    let mut j = J::new();
    j.ask(set("x", &[], obj(&[("name", text("u")), ("p", Value::Int(5)), ("u", Value::Undefined)])));
    j.through(1);
    // Never written.
    let n = j.ask(set("x", &["a"], Value::Int(1)).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 1), "never written: not there");
    let n = j.ask(set("x", &["a"], Value::Int(1)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 2));
    // Written in the open batch.
    let n = j.ask(set("x", &["a"], Value::Int(2)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), conflict(n, 2), "written in the open batch: there");
    let n = j.ask(set("x", &["a"], Value::Int(2)).guard(G::Present));
    assert_eq!(j.answer(n, 0), done(n, 3));
    // In a batch sealed and not yet given its place: through the door.
    j.seal_waits();
    let n = j.ask(set("x", &["a"], Value::Int(3)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), conflict(n, 3), "sealed, not applied: there");
    let n = j.ask(set("x", &["a"], Value::Int(3)).guard(G::Present));
    assert_eq!(j.answer(n, 0), done(n, 4));
    // Applied.
    j.place(2);
    j.seal(3);
    j.commit(3);
    j.apply(2);
    j.apply(3);
    let n = j.ask(set("x", &["a"], Value::Int(4)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), conflict(n, 4), "applied: there");
    // Removed in the open batch: not there.
    let n = j.ask(remove("x", &["a"]).guard(G::Present));
    assert_eq!(j.answer(n, 0), done(n, 5));
    let n = j.ask(set("x", &["a"], Value::Int(5)).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 5), "removed in the open batch: not there");
    let n = j.ask(set("x", &["a"], Value::Int(5)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 6));
    // Removed and applied.
    let n = j.ask(remove("x", &["a"]));
    assert_eq!(j.answer(n, 0), done(n, 7));
    j.through(4);
    let n = j.ask(set("x", &["a"], Value::Int(6)).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 7), "removed and applied: not there");
    // Holding `undefined`, applied (the row's first value holds it): not
    // there, as `set(fn)` sends `absent` when it read `undefined` (API.md
    // 3.7). A field set to `undefined` where none is changes nothing, by
    // `data` 5's laws, so only a whole row's value holds one.
    let n = j.ask(set("x", &["u"], Value::Int(1)).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 7), "holding undefined, applied: not there");
    // Below a parent that is a number: nothing there. A remove there is
    // taken by `shape-rule.2`, so its guard is read.
    let n = j.ask(remove("x", &["p", "q"]).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 7), "below a number: not there");
    let n = j.ask(remove("x", &["p", "q"]).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 8));
    // A field there passes `present`, wherever it sits.
    let n = j.ask(remove("x", &["name"]).guard(G::Present));
    assert_eq!(j.answer(n, 0), done(n, 9));
    // Holding `undefined` in the open batch, by a whole-row set.
    j.ask(set("x", &[], obj(&[("u", Value::Undefined)])));
    let n = j.ask(set("x", &["u"], Value::Int(1)).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 10), "holding undefined, in the open batch: not there");
    let n = j.ask(set("x", &["u"], Value::Int(1)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 11));
}

/// V2: field guards on a row not there: a field write is `absent-row`
/// whatever its guard, a field remove guarded by `present` is `conflict`,
/// by `absent` a remove of nothing. A failed field guard is a final
/// refusal: a first send leaves no record and no mark, a resend is logged.
#[test]
fn v2_field_guards_on_a_row_not_there_and_a_failed_one_is_final() {
    let mut j = J::new();
    for g in [G::Absent, G::Present] {
        let n = j.ask(set("y", &["a"], Value::Int(1)).guard(g.clone()));
        assert_eq!(j.answer(n, 0), refused(n, ABSENT_ROW), "{g:?}: absent-row first");
    }
    let n = j.ask(remove("y", &["a"]).guard(G::Present));
    assert_eq!(j.answer(n, 0), conflict(n, 0));
    let n = j.ask(remove("y", &["a"]).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 0), "a remove of nothing, with the row's version");
    // A failed field guard: final.
    j.ask(set("x", &[], obj(&[("a", Value::Int(1))])));
    let before = j.records();
    let n = j.ask(set("x", &["a"], Value::Int(2)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), conflict(n, 2));
    assert_eq!(j.records(), before, "a first send's refusal leaves no record");
    j.ask(set("x", &["a"], Value::Int(2)).guard(G::Absent).again(n, 1));
    assert_eq!(j.answer(n, 1), (n, 1, CONFLICT, None, Some(2), None));
    assert_eq!(j.records(), before + 1, "a resend's refusal is logged");
}

/// V3: the ops' results, record and answer: add on ints, on floats, past
/// an i32, to -0 and from it, with `NaN` and the infinities; max and min
/// with -0 and +0 and with `NaN`. Each record is a plain set of the
/// result, and the answer at the commit carries the version and the
/// result.
#[test]
fn v3_an_ops_result_is_a_plain_set_and_its_answer_carries_it() {
    let inf = f64::INFINITY;
    let cases: [(Value, O, Value, f64); 16] = [
        (Value::Int(5), O::Add, Value::Int(3), 8.0),
        (float(0.1), O::Add, float(0.2), 0.1 + 0.2),
        (Value::Int(i32::MAX), O::Add, Value::Int(1), 2_147_483_648.0),
        (Value::Int(i32::MIN), O::Add, Value::Int(-1), -2_147_483_649.0),
        (float(-0.0), O::Add, float(-0.0), -0.0),
        (float(-0.0), O::Add, Value::Int(0), 0.0),
        (float(-0.0), O::Add, Value::Int(1), 1.0),
        (Value::Int(1), O::Add, float(-1.0e300), -1.0e300),
        (float(f64::NAN), O::Add, Value::Int(1), f64::NAN),
        (float(inf), O::Add, float(-inf), f64::NAN),
        (float(inf), O::Add, Value::Int(1), inf),
        (float(-0.0), O::Max, Value::Int(0), 0.0),
        (Value::Int(0), O::Min, float(-0.0), -0.0),
        (float(f64::NAN), O::Max, Value::Int(1), f64::NAN),
        (Value::Int(1), O::Min, float(f64::NAN), f64::NAN),
        (Value::Int(7), O::Min, Value::Int(-7), -7.0),
    ];
    let mut j = J::new();
    for (k, (start, _, _, _)) in cases.iter().enumerate() {
        j.ask(set(&format!("r{k}"), &[], start.clone()));
    }
    j.through(1);
    let mut numbers = Vec::new();
    for (k, (_, o, operand, _)) in cases.iter().enumerate() {
        numbers.push(j.ask(op(&format!("r{k}"), &[], o.clone(), operand.clone())));
    }
    // Each record is a plain set of the result.
    let logged = j.logged();
    assert_eq!(logged.len(), cases.len());
    for (k, (ty, path, value)) in logged.iter().enumerate() {
        assert_eq!(
            (*ty, path.as_slice(), value.clone()),
            (Type::Update, &[0u8][..], Some(num(cases[k].3))),
            "case {k}"
        );
    }
    let sent = j.through(2);
    let want: Vec<Said> = numbers.iter().zip(&cases).zip(17..).map(|((&n, c), seq)| made(n, seq, num(c.3))).collect();
    assert_eq!(sent, want, "each answer at the commit carries its version and its result");
    for (k, c) in cases.iter().enumerate() {
        assert_eq!(j.value(&format!("r{k}")), Some(num(c.3)), "case {k}: the row holds the result");
    }
    // A field op, with its result the field's.
    j.ask(set("f", &[], obj(&[("name", text("user")), ("n", Value::Int(2))])));
    let n = j.ask(add("f", &["n"], Value::Int(40)));
    let sent = j.through(3);
    assert_eq!(sent.last(), Some(&made(n, 34, num(42.0))));
    assert_eq!(j.value("f"), Some(enc(&obj(&[("name", text("user")), ("n", Value::Int(42))]))));
}

/// V4: what is missing starts from its identity: add, max and min on a
/// row never written, on a removed row, on a field a row lacks and on one
/// that holds `undefined`. A field op on a row not there is `absent-row`.
#[test]
fn v4_an_op_on_what_is_missing_starts_from_its_identity() {
    let mut j = J::new();
    j.ask(set("gone", &[], Value::Int(9)));
    j.ask(remove("gone", &[]));
    j.ask(set("x", &[], obj(&[("u", Value::Undefined)])));
    j.through(1);
    let asks = [
        add("a", &[], Value::Int(-3)),
        op("b", &[], O::Max, Value::Int(-3)),
        op("c", &[], O::Min, float(2.5)),
        add("gone", &[], Value::Int(4)),
        add("x", &["n"], float(-0.0)),
        op("x", &["u"], O::Max, Value::Int(-1)),
        op("x", &["m"], O::Min, Value::Int(6)),
    ];
    let numbers = j.judge(&asks);
    // 0 + -0 is +0 in JavaScript.
    let results = [num(-3.0), num(-3.0), num(2.5), num(4.0), num(0.0), num(-1.0), num(6.0)];
    let sent = j.through(2);
    let want: Vec<Said> = numbers.iter().zip(&results).zip(4..).map(|((&n, r), seq)| made(n, seq, r.clone())).collect();
    assert_eq!(sent, want);
    assert_eq!(j.value("gone"), Some(num(4.0)), "a whole-row op on a row not there makes it");
    let n = j.ask(add("none", &["n"], Value::Int(1)));
    assert_eq!(j.answer(n, 0), refused(n, ABSENT_ROW), "a field op on a row not there");
}

/// V5: bounds, by JavaScript's `<` and `>`: a sum below `min` and above
/// `max` is `conflict` with the row's version; one equal to each is
/// taken; a `NaN` sum crosses none; a `min` above the `max` refuses every
/// sum, a `NaN` one too. A crossed bound is a final refusal: a first send
/// leaves no record.
#[test]
fn v5_a_bound_crossed_is_a_final_conflict() {
    let mut j = J::new();
    j.ask(set("s", &[], Value::Int(5)));
    j.ask(set("nan", &[], float(f64::NAN)));
    j.through(1);
    let bounded = |n: i32, lo: Option<i32>, hi: Option<i32>| {
        op("s", &[], O::Bounded(lo.map(Value::Int), hi.map(Value::Int)), Value::Int(n))
    };
    let n = j.ask(bounded(-6, Some(0), None));
    assert_eq!(j.answer(n, 0), conflict(n, 1), "below min");
    assert_eq!(j.records(), 0, "no record");
    let n = j.ask(bounded(6, None, Some(10)));
    assert_eq!(j.answer(n, 0), conflict(n, 1), "above max");
    let n = j.ask(bounded(-5, Some(0), Some(10)));
    assert_eq!(j.answer(n, 0), done(n, 3), "equal to min: taken");
    let n = j.ask(bounded(10, Some(0), Some(10)));
    assert_eq!(j.answer(n, 0), done(n, 4), "equal to max: taken");
    let n = j.ask(bounded(0, Some(10), Some(1)));
    assert_eq!(j.answer(n, 0), conflict(n, 4), "min above max: every sum refused");
    let lo = Some(Value::Int(0));
    let n = j.ask(op("nan", &[], O::Bounded(lo.clone(), Some(Value::Int(1))), Value::Int(1)));
    assert_eq!(j.answer(n, 0), done(n, 5), "a NaN sum crosses none");
    // A `NaN` sum with a `min` above the `max`: the stricter reading wins,
    // and every sum is refused (A2's pick 4, as amended at its review).
    let n = j.ask(op("nan", &[], O::Bounded(Some(Value::Int(10)), Some(Value::Int(1))), Value::Int(1)));
    assert_eq!(j.answer(n, 0), conflict(n, 5), "min above max refuses a NaN sum too");
    let n = j.ask(op("s", &[], O::Bounded(Some(float(f64::NAN)), None), Value::Int(-100)));
    assert_eq!(j.answer(n, 0), done(n, 6), "a NaN bound is crossed by none");
    let sent = j.through(2);
    let results: Vec<Option<Vec<u8>>> = sent.iter().filter(|s| s.2 == 0).map(|s| s.5.clone()).collect();
    assert_eq!(results, [Some(num(0.0)), Some(num(10.0)), Some(num(f64::NAN)), Some(num(-90.0))]);
}

/// V6: an op on what is not a number is `conflict` with the row's
/// version: a text, an object, an array, null, a boolean and bytes, on a
/// whole row and at a field.
#[test]
fn v6_an_op_on_what_is_not_a_number_is_conflict() {
    let others = [
        text("7"),
        obj(&[("a", Value::Int(1))]),
        Value::Array(vec![Value::Int(1)]),
        Value::Null,
        Value::Bool(true),
        Value::Bytes(vec![1]),
    ];
    let mut j = J::new();
    for (k, o) in others.iter().enumerate() {
        j.ask(set(&format!("w{k}"), &[], o.clone()));
        j.ask(set(&format!("f{k}"), &[], obj(&[("n", o.clone())])));
    }
    j.through(1);
    for (k, _) in others.iter().enumerate() {
        let seq = j.end_seq(&format!("w{k}"));
        let n = j.ask(add(&format!("w{k}"), &[], Value::Int(1)));
        assert_eq!(j.answer(n, 0), conflict(n, seq), "whole row {k}");
        let seq = j.end_seq(&format!("f{k}"));
        let n = j.ask(op(&format!("f{k}"), &["n"], O::Max, Value::Int(1)));
        assert_eq!(j.answer(n, 0), conflict(n, seq), "field {k}");
    }
    assert_eq!(j.records(), 0);
}

/// V6, parts: a byte of bytes and bytes' `length`, which JavaScript reads
/// as numbers, are not numbers to an op: `conflict` with the row's
/// version, as on bytes. An op at a text's `length` or unit, or at an
/// array's `length`, is refused `bad-shape` by `shape-rule.2` before it
/// reads anything (A2's "decided while building", item 1, as corrected at
/// its review).
#[test]
fn v6_an_op_on_a_part_of_bytes_is_conflict_and_on_a_text_or_an_arrays_length_bad_shape() {
    let mut j = J::new();
    let row = obj(&[("b", Value::Bytes(vec![7, 8])), ("s", text("ab")), ("a", Value::Array(vec![Value::Int(1)]))]);
    j.ask(set("x", &[], row));
    j.through(1);
    let seq = j.end_seq("x");
    for path in [["b", "0"], ["b", "length"]] {
        let n = j.ask(add("x", &path, Value::Int(1)));
        assert_eq!(j.answer(n, 0), conflict(n, seq), "{path:?}");
    }
    for path in [["s", "length"], ["s", "0"], ["a", "length"]] {
        let n = j.ask(add("x", &path, Value::Int(1)));
        assert_eq!(j.answer(n, 0), refused(n, BAD_SHAPE), "{path:?}");
    }
    assert_eq!(j.records(), 0);
}

/// V1, parts: for a field's `absent` and `present`, a part of a text or
/// of bytes (a `length`, a unit, a byte) is there, and so is a name below
/// bytes that is not an index or `length`, which JavaScript reads from a
/// prototype (`wire`'s `Inherited`). Each is read by a remove, which
/// `shape-rule.2` and `shape-rule.3` take there, each on a row of its own.
#[test]
fn v1_a_part_of_a_text_or_of_bytes_is_there() {
    let paths = [["s", "length"], ["s", "0"], ["b", "length"], ["b", "0"], ["b", "foo"]];
    let mut j = J::new();
    for k in 0..paths.len() {
        j.ask(set(&format!("x{k}"), &[], obj(&[("b", Value::Bytes(vec![7, 8])), ("s", text("ab"))])));
    }
    j.through(1);
    for (k, path) in paths.iter().enumerate() {
        let row = format!("x{k}");
        let seq = j.end_seq(&row);
        let n = j.ask(remove(&row, path).guard(G::Absent));
        assert_eq!(j.answer(n, 0), conflict(n, seq), "{path:?}: there");
        let n = j.ask(remove(&row, path).guard(G::Present));
        assert_eq!(j.answer(n, 0).2, 0, "{path:?}: there");
    }
    j.through(2);
}

/// V7: one row written by ops many times: inside one open batch, across a
/// batch sealed and not given its place, one appended and not applied,
/// and after the apply. Each op reads the one before it, so the row ends
/// at the count, on a whole row and at a field.
#[test]
fn v7_each_op_reads_the_one_before_it_wherever_it_sits() {
    for path in [&[][..], &["n"][..]] {
        let mut j = J::new();
        // The first entry the ops sit in.
        let mut e = 1;
        if !path.is_empty() {
            j.ask(set("c", &[], obj(&[("name", text("user"))])));
            j.through(1);
            e = 2;
        }
        let incr = || add("c", path, Value::Int(1));
        let mut numbers = j.judge(&[incr(), incr(), incr()]);
        j.seal_waits();
        numbers.extend(j.judge(&[incr(), incr()]));
        j.place(e);
        numbers.push(j.ask(incr()));
        j.seal(e + 1);
        let sent = j.commit(e + 1);
        let results: Vec<Option<Vec<u8>>> = sent.iter().map(|s| s.5.clone()).collect();
        let want: Vec<Option<Vec<u8>>> = (1..=6).map(|k| Some(num(f64::from(k)))).collect();
        assert_eq!(results, want, "{path:?}: each op read the one before it");
        assert_eq!(sent.iter().map(|s| s.0).collect::<Vec<_>>(), numbers);
        j.apply(e);
        j.ask(incr());
        j.apply(e + 1);
        j.ask(incr());
        let sent = j.through(e + 2);
        let results: Vec<Option<Vec<u8>>> = sent.iter().map(|s| s.5.clone()).collect();
        assert_eq!(results, [Some(num(7.0)), Some(num(8.0))], "{path:?}: after each apply");
        let row = if path.is_empty() { num(8.0) } else { enc(&obj(&[("name", text("user")), ("n", Value::Int(8))])) };
        assert_eq!(j.value("c"), Some(row));
    }
}

/// V8, the row: a field op that would take a row past 64 MiB is
/// `too-large`, a final refusal, and one that keeps it at 64 MiB is
/// taken.
#[test]
fn v8_a_field_op_keeps_its_row_within_64_mib() {
    const ROW_CAP: usize = 64 << 20;
    let mut j = J::new();
    j.ask(set("big", &[], obj(&[("n", Value::Int(1))])));
    j.through(1);
    // 67 fields of bytes, each in a batch of its own, then one more that
    // brings the row to one byte below 64 MiB.
    let each = 1_000_000;
    let mut index = 2;
    for k in 0..67 {
        j.ask(set("big", &[&format!("f{k:02}")], Value::Bytes(vec![7; each])));
        j.through(index);
        index += 1;
    }
    let now = j.value("big").unwrap().len();
    // The last field: its name's length and 4 bytes, the bytes' tag, and
    // a 3-byte length.
    let last = ROW_CAP - 1 - now - 1 - 4 - 1 - 3;
    j.ask(set("big", &["last"], Value::Bytes(vec![7; last])));
    j.through(index);
    index += 1;
    assert_eq!(j.value("big").unwrap().len(), ROW_CAP - 1);
    // n: 1 is 2 bytes, 64 is 3: the row is 64 MiB, taken.
    let seq = j.end_seq("big") + 1;
    let n = j.ask(add("big", &["n"], Value::Int(63)));
    assert_eq!(j.answer(n, 0), done(n, seq));
    j.through(index);
    index += 1;
    assert_eq!(j.value("big").unwrap().len(), ROW_CAP);
    // 65 is 3 bytes too: still 64 MiB.
    let n = j.ask(add("big", &["n"], Value::Int(1)));
    assert_eq!(j.answer(n, 0), done(n, seq + 1));
    j.through(index);
    // A float is 9 bytes: past 64 MiB, refused, a final refusal.
    let n = j.ask(add("big", &["n"], float(2_147_483_648.0)));
    assert_eq!(j.answer(n, 0), refused(n, TOO_LARGE));
    assert_eq!(j.records(), 0, "a first send's refusal leaves no record");
}

/// V8, the record: an op whose ask could never fit a batch with 8 bytes
/// more is `too-large`, where the same ask as a plain set is taken.
#[test]
fn v8_an_op_that_could_never_fit_with_8_bytes_more_is_too_large() {
    // The longest row key a plain whole-row set of an int takes into an
    // empty batch: the same key with an op could never fit.
    let fits = |len: usize| {
        let mut j = J::new();
        let n = j.ask(set(&"k".repeat(len), &[], Value::Int(1)));
        j.answer(n, 0).2 == 0
    };
    let (mut lo, mut hi) = (1 << 19, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mut j = J::new();
    let n = j.ask(add(&"k".repeat(lo), &[], Value::Int(1)));
    assert_eq!(j.answer(n, 0), refused(n, TOO_LARGE), "with 8 bytes more it could never fit");
    // 8 bytes shorter, it fits.
    let n = j.ask(add(&"k".repeat(lo - 8), &[], Value::Int(1)));
    assert_eq!(j.answer(n, 0), done(n, 1));
}

/// V9: a resend of a taken op is a repeat, answered done with its version
/// and no result: a kept answer holds none (the kernel page's 7.3 item
/// 12).
#[test]
fn v9_a_repeat_of_an_op_carries_its_version_and_no_result() {
    let mut j = J::new();
    let n = j.ask(add("r", &[], Value::Int(5)));
    assert_eq!(j.through(1), [made(n, 1, num(5.0))]);
    j.ask(add("r", &[], Value::Int(5)).again(n, 1));
    assert_eq!(j.now(), [(n, 1, 0, Some(1), None, None)], "the kept answer, at once: no result");
    assert_eq!(j.value("r"), Some(num(5.0)), "not added twice");
}

/// A deriver's marked op, as API.md's `set(op.incr(1), { from: e })`
/// sends it: taken, its record a plain set of the result, with bit 6 and
/// in the reader's stream, and its answer at the commit carrying the
/// result. One refused at a bound is logged on its first send, with bit
/// 6, as any marked write refused on its row is (`srchi-marks.6`).
#[test]
fn a_derivers_marked_op_logs_its_result_and_its_refusal_at_a_bound() {
    let record = |j: &J| {
        let (bytes, count) = j.g.open();
        assert_eq!(count, 1);
        let rec = Reader::new(bytes).record(&mut Keys::new()).expect("a record reads strictly");
        assert_eq!(rec.bytes[1] & HAS_MARK, HAS_MARK, "with bit 6");
        match rec.body {
            Body::Change { numbers, change } => {
                (numbers.stream, numbers.number, change.value().map(<[u8]>::to_vec), None)
            }
            Body::Outcome { numbers, outcome, .. } => (numbers.stream, numbers.number, None, Some(outcome)),
            other => panic!("a change or an outcome: {other:?}"),
        }
    };
    let mut j = J::new();
    j.ask(set("x", &[], Value::Int(5)));
    j.through(1);
    let n = j.ask(add("x", &[], Value::Int(1)).from(5 * 256 + 1));
    assert_eq!(record(&j), (DERIVER, n, Some(num(6.0)), None), "a plain set of the result");
    assert_eq!(j.through(2), [made(n, 2, num(6.0))]);
    let n = j.ask(op("x", &[], O::Bounded(Some(Value::Int(0)), None), Value::Int(-7)).from(6 * 256 + 1));
    assert_eq!(j.now(), [], "its refusal waits on its record");
    assert_eq!(record(&j), (DERIVER, n, None, Some(Outcome::Refusal(CONFLICT))), "logged on its first send");
    assert_eq!(j.through(3), [conflict(n, 2)]);
    assert_eq!(j.value("x"), Some(num(6.0)));
}

/// An op's answer waits on a batch appended and not committed when Raft
/// drops the batch after it: the answer waits on as a rest, and the
/// commit sends it with its result.
#[test]
fn an_ops_result_waits_through_a_drop_of_a_later_batch() {
    let mut j = J::new();
    let n = j.ask(add("r", &[], Value::Int(2)));
    j.seal(1);
    let m = j.ask(add("r", &[], Value::Int(3)));
    j.seal_waits();
    let tail = [Entry { index: 1, term: 1, data: &j.entries[0].1 }];
    j.g.step(&mut j.c, Input::Dropped { target: None, tail: &tail }, &mut j.fx);
    let gone: Vec<(u64, u8)> = j.fx.answers.iter().map(|a| (a.reply.ask, a.code)).collect();
    assert_eq!(gone.iter().map(|g| g.0).collect::<Vec<_>>(), [m], "the dropped batch's answer goes");
    assert!(j.fx.ends.is_empty(), "with no result");
    assert_eq!(j.commit(1), [made(n, 1, num(2.0))]);
}

/// V10: still left out, changing nothing: `lock`, an op with a text or
/// another operand or bound that is not a number, and an op on an insert.
/// `equals` is no longer among them (spec/SURFACE.md 5.11), nor `expired`
/// since A3's first part (5.13 pick 13), whose field write here is now a
/// field remove's `lock`.
#[test]
fn v10_what_a2_holds_back_stays_left_out() {
    let mut j = J::new();
    j.ask(set("x", &[], obj(&[("a", Value::Int(1))])));
    let end = j.end_seq("x");
    let asks = [
        set("x", &[], Value::Int(1)).guard(G::Lock),
        set("x", &["a"], Value::Int(1)).guard(G::Lock),
        remove("x", &["a"]).guard(G::Lock),
        op("x", &["a"], O::Max, text("b")),
        op("x", &[], O::Min, Value::Null),
        add("x", &["a"], Value::Bytes(vec![1])),
        op("x", &["a"], O::Bounded(Some(text("0")), None), Value::Int(1)),
        op("x", &["a"], O::Bounded(None, Some(Value::Bool(true))), Value::Int(1)),
        A { insert: true, ..add("x", &[], Value::Int(1)) },
    ];
    for a in asks {
        let n = j.ask(a.clone());
        assert_eq!(j.now(), [refused(n, LEFT_OUT)], "{a:?}");
        assert_eq!((j.records(), j.end_seq("x")), (1, end), "{a:?} changed nothing");
    }
}

/// A field op may carry a guard, judged before the op (A2's pick 10).
#[test]
fn a_guard_on_an_op_is_judged_before_it() {
    let mut j = J::new();
    j.ask(set("x", &[], obj(&[("n", Value::Int(1))])));
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), conflict(n, 1));
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Present));
    assert_eq!(j.answer(n, 0), done(n, 2));
    let n = j.ask(add("x", &["m"], Value::Int(1)).guard(G::Version(1)));
    assert_eq!(j.answer(n, 0), conflict(n, 2));
    let n = j.ask(add("x", &["m"], Value::Int(1)).guard(G::Version(2)));
    assert_eq!(j.answer(n, 0), done(n, 3));
    let sent = j.through(1);
    let want = [done(1, 1), conflict(2, 1), made(3, 2, num(2.0)), conflict(4, 2), made(5, 3, num(1.0))];
    assert_eq!(sent, want, "the refused first sends rest on the open batch");
}

/// V11 (gate 10): in a copy of this binary with `id` off, each test of
/// `tests` goes red.
#[cfg(feature = "switch")]
fn bites(id: &str, tests: &[&str]) {
    if std::env::var_os(OFF).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--test-threads", "1"])
        .args(tests)
        .env(OFF, id)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let failed = format!(" {} failed;", tests.len());
    assert!(!out.status.success() && text.contains(&failed), "the copy with {id} off:\n{text}");
}

#[cfg(feature = "switch")]
#[test]
fn v11_field_guards_1_switched_off_bites() {
    bites("field-guards.1", &["v1_a_fields_absent_and_present_read_the_field_at_the_log_end"]);
    bites("field-guards.1", &["q2_a_fields_equals_reads_the_field_at_the_log_end"]);
}

#[cfg(feature = "switch")]
#[test]
fn v11_judged_writes_1_switched_off_bites() {
    bites("judged-writes.1", &["q1_a_rows_equals_reads_the_row_at_the_log_end"]);
}

#[cfg(feature = "switch")]
#[test]
fn v11_judged_writes_2_switched_off_bites() {
    bites("judged-writes.2", &["v3_an_ops_result_is_a_plain_set_and_its_answer_carries_it"]);
}

#[cfg(feature = "switch")]
#[test]
fn v11_judged_writes_3_switched_off_bites() {
    bites("judged-writes.3", &["v4_an_op_on_what_is_missing_starts_from_its_identity"]);
}

#[cfg(feature = "switch")]
#[test]
fn v11_writer_judging_8_switched_off_bites() {
    bites(
        "writer-judging.8",
        &["v8_a_field_op_keeps_its_row_within_64_mib", "v8_an_op_that_could_never_fit_with_8_bytes_more_is_too_large"],
    );
}

/// `v` with every object's keys in reverse order, at every level.
fn reversed(v: &Value) -> Value {
    match v {
        Value::Object(fields) => Value::Object(fields.iter().rev().map(|(k, v)| (k.clone(), reversed(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

/// A row for Q1 and Q2, with objects below it, and the same row changed
/// deep inside, its length kept.
fn q_rows() -> (Value, Value) {
    let row = |y: i32| {
        obj(&[
            ("name", text("user")),
            ("n", Value::Int(7)),
            (
                "deep",
                obj(&[
                    ("x", Value::Int(1)),
                    ("y", Value::Int(y)),
                    ("list", Value::Array(vec![obj(&[("a", Value::Null), ("b", Value::Bool(true))])])),
                ]),
            ),
            ("u", Value::Undefined),
        ])
    };
    (row(2), row(3))
}

/// Q1: a row's `equals` reads the row's value at the log end: never
/// written (only `undefined` passes), written in the open batch, in a
/// batch sealed and not yet applied (through the door), applied, and
/// removed in the open batch and applied. The same value with its keys in
/// another order passes; a changed one is `conflict` with the row's
/// version, a final refusal: a first send leaves no record, a resend is
/// logged.
#[test]
fn q1_a_rows_equals_reads_the_row_at_the_log_end() {
    let (row, other) = q_rows();
    let back = reversed(&row);
    let mut j = J::new();
    // Never written: the row reads `undefined`.
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), conflict(n, 0), "never written");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.answer(n, 0), done(n, 1));
    // Written in the open batch.
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), done(n, 2), "in the open batch, keys in another order");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(reversed(&other))));
    assert_eq!(j.answer(n, 0), conflict(n, 2), "in the open batch, changed deep inside");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.answer(n, 0), conflict(n, 2), "in the open batch, there");
    // In a batch sealed and not yet given its place: through the door.
    j.seal_waits();
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), done(n, 3), "sealed, not applied");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(other.clone())));
    assert_eq!(j.answer(n, 0), conflict(n, 3), "sealed, not applied, changed");
    // Applied.
    j.place(1);
    j.seal(2);
    j.commit(2);
    j.apply(1);
    j.apply(2);
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), done(n, 4), "applied");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(other.clone())));
    assert_eq!(j.answer(n, 0), conflict(n, 4), "applied, changed");
    // Applied, then set again in the open batch: the log end, not the
    // applied value.
    j.ask(set("x", &[], other.clone()));
    let n = j.ask(set("x", &[], other.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), conflict(n, 5), "the applied value is not the log end");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(reversed(&other))));
    assert_eq!(j.answer(n, 0), done(n, 6), "the open batch's value is");
    // A failed `equals` is final.
    let before = j.records();
    let m = j.ask(set("x", &[], row.clone()).guard(G::Equals(other.clone())));
    assert_eq!(j.answer(m, 0), conflict(m, 6));
    assert_eq!(j.records(), before, "a first send's refusal leaves no record");
    j.ask(set("x", &[], row.clone()).guard(G::Equals(other.clone())).again(m, 1));
    assert_eq!(j.answer(m, 1), (m, 1, CONFLICT, None, Some(6), None));
    assert_eq!(j.records(), before + 1, "a resend's refusal is logged");
    // Removed in the open batch: `undefined` again. Each logged record
    // takes a sequence, refusals and removes of nothing too, so the
    // versions below are read from the log end.
    let n = j.ask(remove("x", &[]).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0).2, 0);
    let at = j.end_seq("x");
    let n = j.ask(set("x", &[], row.clone()).guard(G::Equals(back.clone())));
    assert_eq!(j.answer(n, 0), conflict(n, at), "removed in the open batch");
    // A remove guarded by `undefined` on a row not there: a remove of
    // nothing, with the row's version.
    let n = j.ask(remove("x", &[]).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.answer(n, 0), done(n, at), "a remove of nothing");
    // Removed and applied.
    j.through(3);
    let at = j.end_seq("x");
    let n = j.ask(set("x", &[], Value::Int(1)).guard(G::Equals(Value::Null)));
    assert_eq!(j.answer(n, 0), conflict(n, at), "removed and applied: undefined, not null");
    let n = j.ask(set("x", &[], Value::Int(1)).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.answer(n, 0).2, 0, "removed and applied: undefined");
    // A scalar row by its value: an int is not a float of another number.
    j.through(4);
    let at = j.end_seq("x");
    let n = j.ask(set("x", &[], Value::Int(2)).guard(G::Equals(float(1.5))));
    assert_eq!(j.answer(n, 0), conflict(n, at));
    let n = j.ask(set("x", &[], Value::Int(2)).guard(G::Equals(Value::Int(1))));
    assert_eq!(j.answer(n, 0), done(n, at + 1));
}

/// Q2: a field's `equals` reads the field at the log end, wherever its
/// records sit: written in the open batch, sealed and not yet applied,
/// applied. An object in another key order passes; a sibling written
/// between does not refuse it; a field the row lacks, and one below a
/// number, pass only `undefined`; a field holding `undefined` passes
/// `undefined`; a text's `length` and a byte are compared as numbers; a
/// name below bytes that reads a prototype's never equals.
#[test]
fn q2_a_fields_equals_reads_the_field_at_the_log_end() {
    let (row, _) = q_rows();
    let deep = obj(&[
        ("x", Value::Int(1)),
        ("y", Value::Int(2)),
        ("list", Value::Array(vec![obj(&[("a", Value::Null), ("b", Value::Bool(true))])])),
    ]);
    let mut j = J::new();
    j.ask(set("x", &[], row.clone()));
    // In the open batch.
    let n = j.ask(set("x", &["n"], Value::Int(8)).guard(G::Equals(Value::Int(7))));
    assert_eq!(j.answer(n, 0), done(n, 2), "a field in the open batch");
    let n = j.ask(set("x", &["n"], Value::Int(9)).guard(G::Equals(Value::Int(7))));
    assert_eq!(j.answer(n, 0), conflict(n, 2), "the field the batch set before");
    // A sibling written between does not refuse it.
    j.ask(set("x", &["name"], text("other")));
    let n = j.ask(set("x", &["deep", "x"], Value::Int(5)).guard(G::Equals(Value::Int(1))));
    assert_eq!(j.answer(n, 0), done(n, 4), "a sibling written between");
    let n = j.ask(remove("x", &["deep", "x"]).guard(G::Equals(Value::Int(5))));
    assert_eq!(j.answer(n, 0), done(n, 5));
    j.ask(set("x", &["deep", "x"], Value::Int(1)));
    // Sealed, not applied: an object in another key order.
    j.seal_waits();
    let n = j.ask(set("x", &["deep", "z"], Value::Int(1)).guard(G::Absent));
    assert_eq!(j.answer(n, 0), done(n, 7));
    let n = j.ask(remove("x", &["deep", "z"]).guard(G::Equals(Value::Int(1))));
    assert_eq!(j.answer(n, 0), done(n, 8));
    let n = j.ask(set("x", &["deep"], deep.clone()).guard(G::Equals(reversed(&deep))));
    assert_eq!(j.answer(n, 0), done(n, 9), "an object in another key order");
    // Applied.
    j.place(1);
    j.seal(2);
    j.commit(2);
    j.apply(1);
    j.apply(2);
    let mut changed = reversed(&deep);
    if let Value::Object(f) = &mut changed {
        f[0].1 = Value::Array(vec![obj(&[("b", Value::Bool(false)), ("a", Value::Null)])]);
    }
    let n = j.ask(set("x", &["deep"], deep.clone()).guard(G::Equals(changed)));
    assert_eq!(j.answer(n, 0), conflict(n, 9), "applied, changed deep inside");
    let n = j.ask(set("x", &["deep"], deep.clone()).guard(G::Equals(reversed(&deep))));
    assert_eq!(j.answer(n, 0), done(n, 10), "applied");
    // A field the row lacks, below a number, holding undefined.
    for (path, what) in [
        (&["none"][..], "a field the row lacks"),
        (&["n", "q"][..], "below a number"),
        (&["u"][..], "holding undefined"),
    ] {
        let at = j.end_seq("x");
        let n = j.ask(remove("x", path).guard(G::Equals(Value::Null)));
        assert_eq!(j.answer(n, 0), conflict(n, at), "{what}: only undefined");
        let n = j.ask(remove("x", path).guard(G::Equals(Value::Undefined)));
        assert_eq!(j.answer(n, 0).2, 0, "{what}: undefined");
        j.ask(set("x", &[], row.clone()));
    }
    // A text's `length`, compared as a number.
    let at = j.end_seq("x");
    let n = j.ask(remove("x", &["name", "length"]).guard(G::Equals(Value::Int(5))));
    assert_eq!(j.answer(n, 0), conflict(n, at), "\"user\" is 4 long");
    let n = j.ask(remove("x", &["name", "length"]).guard(G::Equals(text("4"))));
    assert_eq!(j.answer(n, 0), conflict(n, at), "a length is a number, not a text");
    let n = j.ask(remove("x", &["name", "0"]).guard(G::Equals(text("u"))));
    assert_eq!(j.answer(n, 0).2, 0, "a text's unit is a text of one unit");
    // Bytes: a byte compared as a number; a name below them that is not
    // an index or `length` reads a prototype's, which never equals.
    j.ask(set("x", &["raw"], Value::Bytes(vec![9, 2])));
    let at = j.end_seq("x");
    for operand in [Value::Undefined, Value::Null, Value::Int(9)] {
        let n = j.ask(remove("x", &["raw", "foo"]).guard(G::Equals(operand.clone())));
        assert_eq!(j.answer(n, 0), conflict(n, at), "{operand:?}: a prototype's name never equals");
    }
    let n = j.ask(remove("x", &["raw", "0"]).guard(G::Equals(Value::Int(2))));
    assert_eq!(j.answer(n, 0), conflict(n, at), "the byte at 0 is 9");
    let n = j.ask(remove("x", &["raw", "0"]).guard(G::Equals(Value::Int(9))));
    assert_eq!(j.answer(n, 0).2, 0, "a byte is a number");
}

/// Q3: a row not there. A field write with `equals` is `absent-row`
/// first, whatever its operand; a field remove with `equals: undefined`
/// is a remove of nothing, with any other operand `conflict`.
#[test]
fn q3_equals_on_a_row_not_there() {
    let mut j = J::new();
    for operand in [Value::Undefined, Value::Int(1)] {
        let n = j.ask(set("y", &["a"], Value::Int(1)).guard(G::Equals(operand.clone())));
        assert_eq!(j.answer(n, 0), refused(n, ABSENT_ROW), "{operand:?}: absent-row first");
    }
    let n = j.ask(remove("y", &["a"]).guard(G::Equals(Value::Null)));
    assert_eq!(j.answer(n, 0), conflict(n, 0));
    let n = j.ask(remove("y", &["a"]).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.answer(n, 0), done(n, 0), "a remove of nothing, with the row's version");
}

/// Q4: every way a write comes, here an op and a deriver's marked write:
/// `equals` on an op is judged before it; a deriver's marked write whose
/// `equals` fails is refused on the row and logged on its first send, with
/// bit 6 (`srchi-marks.6`). A batch's item is in `tests/batches.rs`, a
/// hand-in's change in `tests/hand.rs`.
#[test]
fn q4_equals_on_an_op_and_on_a_derivers_marked_write() {
    let mut j = J::new();
    j.ask(set("x", &[], obj(&[("n", Value::Int(1)), ("m", obj(&[("a", Value::Int(1)), ("b", Value::Int(2))]))])));
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Equals(Value::Int(2))));
    assert_eq!(j.answer(n, 0), conflict(n, 1));
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Equals(Value::Int(1))));
    assert_eq!(j.answer(n, 0), done(n, 2));
    // Two steps down, at `m.a`: the guard reads the leaf the op's path
    // names, not the object `m` above it.
    let n = j.ask(add("x", &["m", "a"], Value::Int(1)).guard(G::Equals(Value::Int(1))));
    assert_eq!(j.answer(n, 0), done(n, 3));
    j.through(1);
    // A deriver's marked write.
    let record = |j: &J| {
        let (bytes, count) = j.g.open();
        assert_eq!(count, 1);
        let rec = Reader::new(bytes).record(&mut Keys::new()).expect("a record reads strictly");
        assert_eq!(rec.bytes[1] & HAS_MARK, HAS_MARK, "with bit 6");
        match rec.body {
            Body::Outcome { numbers, outcome, .. } => (numbers.stream, numbers.number, outcome),
            other => panic!("an outcome: {other:?}"),
        }
    };
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Equals(Value::Int(9))).from(7 * 256 + 1));
    assert_eq!(j.now(), [], "its refusal waits on its record");
    assert_eq!(record(&j), (DERIVER, n, Outcome::Refusal(CONFLICT)), "logged on its first send");
    assert_eq!(j.through(2), [conflict(n, 3)]);
    let n = j.ask(add("x", &["n"], Value::Int(1)).guard(G::Equals(Value::Int(2))).from(8 * 256 + 1));
    assert_eq!(j.through(3), [made(n, 5, num(3.0))], "the logged refusal took sequence 4");
}
