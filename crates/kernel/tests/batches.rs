//! Batches (spec/SURFACE.md 5.8, "The tests, written before the code", B1
//! to B6 and B8; B7, the whole hand-in, is in `tests/hand.rs`), through
//! the door:
//!
//! - B1: all or none: a batch of three whose third item is refused, once
//!   for each refusal, leaves nothing (`writer-judging.6`); and, since the
//!   batches' review, the put back restores the facts last first, an
//!   overlay key's facts, and has the walk's index of the tail made again;
//! - B2: order: each item reads the log end with the items before it;
//! - B3: the answer: one, at the commit, with the last version and one
//!   entry an item, an op's with its result; a resend is a repeat;
//! - B4: a batch dropped before its commit leaves none of its items
//!   (`writer-judging.11`);
//! - B5: sizes: a batch is reckoned whole and never split;
//! - B6: `cross-partition` at the judge, and what is left out;
//! - Q4 (spec/SURFACE.md 5.11): an `equals` guard on a batch's item;
//! - the waiting lists' buffer keeps its room while the commit lags the
//!   judging (with `tally`, since the batches' review);
//! - B8: `writer-judging.6` and `writer-judging.11`, each switched off in a
//!   copy of this binary, turn their tests red.
//!
//! Every ask is in stream 1, numbered from 1 by the harness, with the
//! number before it 0, so no gap is ever met and a refused first send's
//! number is never used again. A batch takes one number.

use kernel::judge::{ABSENT_ROW, BAD_SHAPE, CONFLICT, CROSS_PARTITION, LEFT_OUT, TOO_LARGE};
use kernel::{Answer, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_write, AskParts, Guard, Item, Write};
use wire::change::{Step, Type};
use wire::num::put_varint;
use wire::op::{put_number, Op};
use wire::slot::slot_of;
use wire::value::{put_value, Value, ARRAY};
use wire::version::put_position;
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [7; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's `no-leader`.
const NO_LEADER: u8 = 140;

/// The partition every row is in, unless a test names another.
const P: &str = "p";

/// Set in a copy of this binary: the id it names is switched off (B8).
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_BATCHES_OFF";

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

/// The number `x` is, in its one legal form.
fn num(x: f64) -> Vec<u8> {
    let mut out = Vec::new();
    put_number(&mut out, x.to_bits());
    out
}

/// A partition of the other slot than [`P`]'s.
fn other_partition() -> &'static str {
    let p = slot_of(P.as_bytes(), 1);
    ["q", "r", "s", "t", "u"].into_iter().find(|q| slot_of(q.as_bytes(), 1) != p).expect("a partition")
}

/// A guard, as a test names it; `equals` with an int operand.
#[derive(Clone, Copy, Debug)]
enum G {
    None,
    Version(u64),
    Absent,
    Present,
    Equals(i32),
}

/// An op, as a test names it.
#[derive(Clone, Debug)]
enum O {
    Add,
    Bounded(Option<i32>, Option<i32>),
}

/// One write of an ask on the row `[part, row]` at `path`.
#[derive(Clone, Debug)]
struct A {
    part: &'static str,
    row: String,
    path: Vec<String>,
    /// The value set, an op's operand; `None` for a remove.
    value: Option<Value>,
    guard: G,
    op: Option<O>,
    marked: bool,
}

fn set(row: &str, path: &[&str], value: Value) -> A {
    A {
        part: P,
        row: row.to_string(),
        path: path.iter().map(|s| s.to_string()).collect(),
        value: Some(value),
        guard: G::None,
        op: None,
        marked: false,
    }
}

fn remove(row: &str) -> A {
    A { value: None, ..set(row, &[], Value::Null) }
}

fn add(row: &str, path: &[&str], n: i32) -> A {
    A { op: Some(O::Add), ..set(row, path, Value::Int(n)) }
}

fn bounded(row: &str, n: i32, lo: Option<i32>, hi: Option<i32>) -> A {
    A { op: Some(O::Bounded(lo, hi)), ..set(row, &[], Value::Int(n)) }
}

/// A whole-row set of `len` bytes.
fn big(row: &str, len: usize) -> A {
    set(row, &[], Value::Bytes(vec![7; len]))
}

impl A {
    fn guard(self, guard: G) -> A {
        A { guard, ..self }
    }
    fn part(self, part: &'static str) -> A {
        A { part, ..self }
    }
    fn marked(self) -> A {
        A { marked: true, op: Some(O::Add), ..self }
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16.
    fn bytes(&self) -> Vec<u8> {
        let rows = [Step::Text(self.part), Step::Text(&self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let value = self.value.as_ref().map(enc);
        let equal = match self.guard {
            G::Equals(n) => enc(&Value::Int(n)),
            _ => Vec::new(),
        };
        let guard = match self.guard {
            G::None => Guard::None,
            G::Version(seq) => Guard::Version(v(seq)),
            G::Absent => Guard::Absent,
            G::Present => Guard::Present,
            G::Equals(_) => Guard::Equals(&equal),
        };
        let (lo, hi) = match &self.op {
            Some(O::Bounded(lo, hi)) => (lo.map(|n| enc(&Value::Int(n))), hi.map(|n| enc(&Value::Int(n)))),
            _ => (None, None),
        };
        let mut out = Vec::new();
        match (&self.op, &value) {
            (Some(o), Some(operand)) => {
                let o = match o {
                    O::Add => Op::Add,
                    O::Bounded(..) => Op::Bounded { min: lo.as_deref(), max: hi.as_deref() },
                };
                put_ask_op_write(&mut out, self.marked, &rows, &path, operand, guard, o);
            }
            _ => {
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
            }
        }
        out
    }
}

/// An answer, as a test reads it: the ask's number, its copy, its code,
/// the sequences of its version and current, and the value it carries.
type Said = (u64, u64, u8, Option<u64>, Option<u64>, Option<Vec<u8>>);

fn done(number: u64, seq: u64) -> Said {
    (number, 0, 0, Some(seq), None, None)
}

/// A batch's answer: done at `seq`, the last record's version, with its
/// list.
fn listed(number: u64, seq: u64, list: Vec<u8>) -> Said {
    (number, 0, 0, Some(seq), None, Some(list))
}

fn conflict(number: u64, current: u64) -> Said {
    (number, 0, CONFLICT, None, Some(current), None)
}

fn refused(number: u64, code: u8) -> Said {
    (number, 0, code, None, None, None)
}

/// A batch's list (SHAPES 7.5 `ANSWER` field 10, spec/SURFACE.md 5.8 pick
/// 2), as a test builds it: one entry an item, each its version's
/// sequence as a position's bytes, and an op's result.
fn list(entries: &[(u64, Option<Vec<u8>>)]) -> Vec<u8> {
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

    /// Gives one ask of `writes` through the door, its count `count`,
    /// numbered `number` (the harness's next when none), copy `copy`: its
    /// number.
    fn send(&mut self, writes: &[A], count: u64, number: Option<u64>, copy: u64) -> u64 {
        let number = number.unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        let first = writes[0].bytes();
        let rest: Vec<u8> = writes[1..].iter().flat_map(A::bytes).collect();
        let mut keys = Keys::new();
        let w = Reader::new(&first).ask_write(&mut keys).expect("a test's write reads strictly");
        let w = Write { next: &rest, ..w };
        let stream = if writes[0].marked { MARKS } else { 1 };
        let parts = AskParts { stream, number, floor: 0, copy, before: 0, count, item: Item::Write(w) };
        let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
        let mut held: Vec<(u64, &[u8])> = self.entries.iter().map(|e| (e.0, &e.1[..])).collect();
        if let Some(b) = &self.waits {
            held.push((0, b));
        }
        self.g.step_held(&mut self.c, Input::Asks(&[ask]), &held, &mut self.fx);
        number
    }

    /// One batch of `writes`: its number.
    fn batch(&mut self, writes: &[A]) -> u64 {
        self.send(writes, writes.len() as u64, None, 0)
    }

    /// One ask of one write: its number.
    fn ask(&mut self, a: A) -> u64 {
        self.batch(&[a])
    }

    /// The answers the last step gave, each with the value it carries.
    fn now(&self) -> Vec<Said> {
        let result = |i: u32| {
            self.fx.ends.iter().find(|e| e.answer == i).map(|e| {
                let at = usize::try_from(e.value.at).unwrap();
                self.fx.results[at..at + usize::try_from(e.value.len).unwrap()].to_vec()
            })
        };
        (0u32..).zip(&self.fx.answers).map(|(i, a)| said(a, result(i))).collect()
    }

    /// Every answer waiting, with no value: a value goes with the commit.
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

    /// The open batch's records and its bytes.
    fn open(&self) -> (u32, Vec<u8>) {
        let (bytes, count) = self.g.open();
        (count, bytes.to_vec())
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

    fn seal(&mut self, index: u64) {
        self.seal_waits();
        self.place(index);
    }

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

    /// Raft dropped the batch that waits: the answers it sent.
    fn drop_batch(&mut self) -> Vec<Said> {
        let tail: Vec<Entry<'_>> = self.entries.iter().map(|e| Entry { index: e.0, term: 1, data: &e.1 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target: None, tail: &tail }, &mut self.fx);
        self.waits = None;
        self.now()
    }

    /// The applied value of row `[P, row]`, if it is there.
    fn value(&self, row: &str) -> Option<Vec<u8>> {
        let mut want = Vec::new();
        wire::change::put_steps(&mut want, &[Step::Text(P), Step::Text(row)]);
        let mut found = None;
        self.g.rows(&self.c, &mut |k, _, b| {
            if k == want.as_slice() {
                found = Some(b.to_vec());
            }
        });
        found
    }

    /// The whole log end as a set, each fact as its debug text.
    fn end(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("{e:?}")));
        out.sort_unstable();
        out
    }
}

/// A deriver reader's stream, whose writes are marked.
const MARKS: u64 = wire::record::MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

fn said(a: &Answer, value: Option<Vec<u8>>) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), value)
}

/// A group with rows `n` (5), `o` (an object), `s` (bytes) and `big` (a
/// row one float short of 64 MiB) applied, and the next entry's index.
fn ready(with_big: bool) -> (J, u64) {
    let mut j = J::new();
    j.ask(set("n", &[], Value::Int(5)));
    j.ask(set("o", &[], obj(&[("a", Value::Int(1))])));
    j.ask(set("s", &[], Value::Bytes(vec![1, 2, 3])));
    j.through(1);
    let mut index = 2;
    if with_big {
        const ROW_CAP: usize = 64 << 20;
        j.ask(set("big", &[], obj(&[("n", Value::Int(1))])));
        j.through(index);
        index += 1;
        let each = 1_000_000;
        for k in 0..67 {
            j.ask(set("big", &[&format!("f{k:02}")], Value::Bytes(vec![7; each])));
            j.through(index);
            index += 1;
        }
        let now = j.value("big").unwrap().len();
        let last = ROW_CAP - 1 - now - 1 - 4 - 1 - 3;
        j.ask(set("big", &["last"], Value::Bytes(vec![7; last])));
        j.through(index);
        index += 1;
        assert_eq!(j.value("big").unwrap().len(), ROW_CAP - 1);
    }
    (j, index)
}

/// B1: all or none. A batch of three, a new row, an add of 1 on `n` and
/// a third item refused, once for each refusal: a stale `version` guard,
/// a field write to a row not there (`absent-row`), a write below bytes
/// by a name (`bad-shape`), a bound crossed on `n`, and an op that takes
/// its row past 64 MiB (`too-large`). The answer is that item's refusal,
/// a first send's; a `conflict` names the row's version as it stands, not
/// the one item 2 gave and the put back took away. Nothing is logged: the
/// open batch holds what it held before (one record), the log end is as
/// before, and later asks see none of the batch: an `absent` guard on
/// item 1's new row passes, and an add on `n` reads 5.
#[test]
fn b1_a_batch_whose_third_item_is_refused_leaves_nothing() {
    // A float is 9 bytes, `big`'s `n` 2: past 64 MiB.
    let past = A { value: Some(Value::Float(2_147_483_648.0f64.to_bits())), ..add("big", &["n"], 0) };
    let third: [(&str, A, Said); 5] = [
        ("a stale guard", set("o", &[], Value::Int(0)).guard(G::Version(9)), conflict(0, 2)),
        ("a row not there", set("none", &["f"], Value::Int(1)), refused(0, ABSENT_ROW)),
        ("below bytes", set("s", &["x"], Value::Int(1)), refused(0, BAD_SHAPE)),
        ("a bound crossed", bounded("n", 1, None, Some(0)), conflict(0, 1)),
        ("past 64 MiB", past, refused(0, TOO_LARGE)),
    ];
    for (what, item, want) in third {
        let (mut j, index) = ready(what == "past 64 MiB");
        j.ask(set("w", &[], Value::Int(1)));
        let before = (j.open(), j.end());
        let n = j.batch(&[set("x", &[], Value::Int(1)), add("n", &[], 1), item]);
        let want = (n, want.1, want.2, want.3, want.4, want.5);
        assert_eq!(j.answer(n, 0), want, "{what}: the third item's refusal answers the batch");
        assert_eq!((j.open(), j.end()), before, "{what}: nothing of the batch is logged or stays at the log end");
        let a = j.ask(set("x", &[], Value::Int(2)).guard(G::Absent));
        assert_eq!(j.answer(a, 0).2, 0, "{what}: item 1's row is not there");
        j.ask(add("n", &[], 1));
        j.through(index);
        assert_eq!(j.value("n"), Some(num(6.0)), "{what}: the add after the batch read 5");
    }
}

/// B1, the put back's order (the review of A2's batches): two items that
/// change one key write down its facts twice, each as it was before that
/// item, so the put back must restore them last first. Two adds on `n`
/// and a third item refused: `n`'s version must be the one it had before
/// the batch, 1, so a `version` guard of 1 passes. Restored first to
/// last, it would be the one the first add gave, 4.
#[test]
fn b1_the_put_back_restores_each_fact_last_first() {
    let (mut j, _) = ready(false);
    let n = j.batch(&[add("n", &[], 1), add("n", &[], 1), bounded("n", 1, None, Some(0))]);
    assert_eq!(j.answer(n, 0), conflict(n, 1), "the bound crossed, on n at its version before the batch");
    let a = j.ask(set("n", &[], Value::Int(0)).guard(G::Version(1)));
    assert_eq!(j.answer(a, 0).2, 0, "n's version is 1 again");
}

/// B1, an overlay key's facts (the review of A2's batches): a key judged
/// and not yet applied sits in the overlay, and an item that changes it
/// writes down its overlay facts, which the put back restores. `w` is set
/// in the open batch (version 4); a batch removes it and is refused by a
/// stale guard on `o`. `w` must be there at version 4 again: a `version`
/// guard of 4 on it passes, and a `present` guard too.
#[test]
fn b1_the_put_back_restores_an_overlay_keys_facts() {
    let (mut j, _) = ready(false);
    let w = j.ask(set("w", &[], Value::Int(1)));
    assert_eq!(j.answer(w, 0).3, Some(4));
    let n = j.batch(&[remove("w"), set("o", &[], Value::Int(0)).guard(G::Version(9))]);
    assert_eq!(j.answer(n, 0), conflict(n, 2));
    let a = j.ask(set("w", &[], Value::Int(2)).guard(G::Version(4)));
    assert_eq!(j.answer(a, 0).2, 0, "w at version 4, as before the batch");
    let a = j.ask(set("w", &[], Value::Int(3)).guard(G::Present));
    assert_eq!(j.answer(a, 0).2, 0, "w is there");
}

/// B1, the walk's index of the tail (the review of A2's batches): the put
/// back takes the batch's tail rows away, so the walk's index of the tail
/// must be made again (`Tail::cuts`), or a later read of the key folds a
/// record that is gone. `k` is `{a: 1}` in the open batch; a batch sets
/// `k.b` and `k.c` and is refused by a stale guard; then `z` and `k.d`
/// are set, taking the places in the order judged those rows had. `k.b`
/// must not be there: a field `absent` guard on it passes.
#[test]
fn b1_the_put_back_makes_the_walks_index_of_the_tail_again() {
    let (mut j, _) = ready(false);
    j.ask(set("k", &[], obj(&[("a", Value::Int(1))])));
    let n = j.batch(&[
        set("k", &["b"], Value::Int(2)),
        set("k", &["c"], Value::Int(3)),
        set("o", &[], Value::Int(0)).guard(G::Version(9)),
    ]);
    assert_eq!(j.answer(n, 0), conflict(n, 2));
    j.ask(set("z", &[], Value::Int(1)));
    j.ask(set("k", &["d"], Value::Int(4)));
    let a = j.ask(set("k", &["b"], Value::Int(5)).guard(G::Absent));
    assert_eq!(j.answer(a, 0).2, 0, "k.b is not there");
}

/// B2: order. Each item reads the log end with the items before it: a
/// `present` guard on item 2 sees item 1's new row, and an `absent` one
/// is refused; two adds of 1 on one row add 2; a `version` guard on item
/// 2 with the row's version before item 1 is refused, naming that
/// version, which the put back gave the row again.
#[test]
fn b2_each_item_reads_the_log_end_with_the_items_before_it() {
    let (mut j, index) = ready(false);
    let n = j.batch(&[set("x", &[], Value::Int(1)), set("x", &[], Value::Int(2)).guard(G::Present)]);
    assert_eq!(j.answer(n, 0).2, 0, "present sees item 1's row");
    let n = j.batch(&[set("y", &[], Value::Int(1)), set("y", &[], Value::Int(2)).guard(G::Absent)]);
    assert_eq!(j.answer(n, 0), conflict(n, 0), "absent is refused; y is not there once put back");
    let n = j.batch(&[add("n", &[], 1), add("n", &[], 1)]);
    assert_eq!(j.answer(n, 0).2, 0);
    let n = j.batch(&[set("o", &[], Value::Int(0)), set("o", &[], Value::Int(1)).guard(G::Version(2))]);
    assert_eq!(j.answer(n, 0), conflict(n, 2), "the row's version before item 1 is stale inside the batch");
    j.through(index);
    assert_eq!(j.value("x"), Some(enc(&Value::Int(2))));
    assert_eq!(j.value("y"), None);
    assert_eq!(j.value("n"), Some(num(7.0)), "two adds of 1 on 5");
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(1))]))), "the refused batch left o");
}

/// Q4 (spec/SURFACE.md 5.11): an `equals` guard on a batch's item reads
/// the log end with the items before it, on a row and on a field; one that
/// fails refuses the batch whole, `conflict` with the row's version, and
/// leaves nothing.
#[test]
fn q4_an_equals_guard_on_a_batchs_item() {
    let (mut j, index) = ready(false);
    let n = j.batch(&[set("n", &[], Value::Int(6)), set("n", &[], Value::Int(7)).guard(G::Equals(6))]);
    assert_eq!(j.answer(n, 0).2, 0, "item 2 reads item 1's value");
    let n = j.batch(&[set("o", &["a"], Value::Int(2)), set("o", &["a"], Value::Int(3)).guard(G::Equals(2))]);
    assert_eq!(j.answer(n, 0).2, 0, "a field's, too");
    let before = (j.open(), j.end());
    let n = j.batch(&[set("n", &[], Value::Int(8)), set("o", &["a"], Value::Int(4)).guard(G::Equals(2))]);
    assert_eq!(j.answer(n, 0), conflict(n, 7), "item 2's equals fails: the batch is refused");
    assert_eq!((j.open(), j.end()), before, "nothing of the batch is logged or stays at the log end");
    j.through(index);
    assert_eq!(j.value("n"), Some(enc(&Value::Int(7))));
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(3))]))));
}

/// B3: the answer. A batch of an op, a set and a remove is answered once,
/// at the commit, done with its last item's version and a list with one
/// entry an item, the op's with its result, the others with none. A
/// remove of nothing's entry is the row's version as it stands: here a
/// remove's of the batch before. A resend is a repeat: the last item's
/// kept answer, its version alone.
#[test]
fn b3_a_batch_is_answered_once_with_each_items_version_and_an_ops_result() {
    let (mut j, index) = ready(false);
    let first = [add("n", &[], 2), set("x", &[], Value::Int(1)), remove("s")];
    let a = j.batch(&first);
    assert!(j.now().is_empty(), "the answer waits for the commit");
    assert_eq!(j.waiting(), [done(a, 6)], "one answer, on the last record");
    let b = j.batch(&[remove("s"), set("y", &[], Value::Int(1))]);
    assert_eq!(j.waiting(), [done(a, 6), done(b, 8)]);
    let sent = j.through(index);
    let want_a = list(&[(4, Some(num(7.0))), (5, None), (6, None)]);
    let want_b = list(&[(6, None), (8, None)]);
    assert_eq!(sent, [listed(a, 6, want_a), listed(b, 8, want_b)]);
    j.send(&first, 3, Some(a), 1);
    assert_eq!(j.now(), [(a, 1, 0, Some(6), None, None)], "a repeat: the version alone");
}

/// B4: a batch sealed, then dropped before its commit
/// (`writer-judging.11`): its answer is `no-leader`, none of its items
/// stays, and the next asks on its rows read the state before it.
#[test]
fn b4_a_dropped_batch_leaves_none_of_its_items() {
    let (mut j, index) = ready(false);
    let before = j.end();
    let n = j.batch(&[set("x", &[], Value::Int(1)), add("n", &[], 5)]);
    j.seal_waits();
    assert_eq!(j.drop_batch(), [refused(n, NO_LEADER)]);
    assert_eq!(j.end(), before, "the log end is built again without the batch");
    let a = j.ask(set("x", &[], Value::Int(2)).guard(G::Absent));
    assert_eq!(j.answer(a, 0).2, 0, "item 1's row is not there");
    j.ask(add("n", &[], 1));
    j.through(index);
    assert_eq!(j.value("n"), Some(num(6.0)), "the op read 5");
}

/// B5: sizes. A batch is reckoned whole: one that fits only an empty
/// batch stops the step at its place and goes alone into the next; one
/// that fits by its bytes but not with 8 more for an op waits too; one
/// that could never fit is `too-large`, with nothing logged.
#[test]
fn b5_a_batch_is_reckoned_whole() {
    const KIB_400: usize = 400 << 10;
    let mut j = J::new();
    j.ask(big("a", KIB_400));
    let writes = [set("b", &[], Value::Int(1)), big("c", KIB_400), big("d", KIB_400)];
    let n = j.batch(&writes);
    assert_eq!(j.fx.full, Some(0), "it does not fit what is left");
    assert_eq!(j.open().0, 1, "nothing of it is judged");
    j.seal(1);
    j.send(&writes, 3, Some(n), 0);
    assert_eq!(j.fx.full, None);
    assert_eq!(j.open().0, 3, "alone in the next batch");
    // The longest second item that fits behind one record as a set: as an
    // add, 8 bytes more, it waits.
    let fits = |len: usize, op: bool| {
        let mut j = J::new();
        j.ask(set("a", &[], Value::Int(1)));
        let second = if op { add(&"k".repeat(len), &[], 1) } else { set(&"k".repeat(len), &[], Value::Int(1)) };
        j.batch(&[set("b", &[], Value::Int(1)), second]);
        j.fx.full.is_none()
    };
    let (mut lo, mut hi) = (1 << 19, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(mid, false) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert!(!fits(lo, true), "an op's 8 bytes more do not fit");
    assert!(fits(lo - 8, true));
    // Never: refused `too-large`, a first send's, nothing logged.
    let mut j = J::new();
    let n = j.batch(&[big("a", KIB_400), big("b", KIB_400), big("c", KIB_400)]);
    assert_eq!(j.answer(n, 0), refused(n, TOO_LARGE));
    assert_eq!(j.open().0, 0);
}

/// B6: items in two partitions are refused `cross-partition`, a final
/// refusal; a count above the writes given, and a marked item, leave the
/// ask out, as slice 1 left out every ask of more than one.
#[test]
fn b6_two_partitions_are_refused_and_a_short_count_or_a_mark_left_out() {
    let mut j = J::new();
    let n = j.batch(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1)).part(other_partition())]);
    assert_eq!(j.answer(n, 0), refused(n, CROSS_PARTITION));
    assert_eq!(j.open().0, 0);
    let same_slot =
        (0u32..).map(|k| format!("p{k}")).find(|q| slot_of(q.as_bytes(), 1) == slot_of(P.as_bytes(), 1)).unwrap();
    let q: &'static str = Box::leak(same_slot.into_boxed_str());
    let n = j.batch(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1)).part(q)]);
    assert_eq!(j.answer(n, 0), refused(n, CROSS_PARTITION), "one slot, two partitions");
    let n = j.send(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1))], 3, None, 0);
    assert_eq!(j.answer(n, 0).2, LEFT_OUT, "a count above the writes");
    let n = j.batch(&[set("a", &[], Value::Int(1)), add("b", &[], 1).marked()]);
    assert_eq!(j.answer(n, 0).2, LEFT_OUT, "a marked item");
    assert_eq!(j.open().0, 0);
}

/// The review of A2's batches: the lists of client batches' answers wait
/// in one buffer until each answer goes. With the commit one batch behind
/// the judging, as in a pipeline, a list always waits, and the buffer must
/// still keep only what waits: the tail's room is the same round after
/// round. Before the fix it was emptied only when no list waited, so it
/// grew with every batch (about 16 bytes an item kept for ever).
#[cfg(feature = "tally")]
#[test]
fn the_waiting_lists_keep_their_room_while_the_commit_lags_the_judging() {
    let mut j = J::new();
    // Batch r (from 1) logs sequences 2r - 1 and 2r, its add making r.
    let round = |j: &mut J, index: u64| {
        let n = j.batch(&[add("a", &[], 1), set("b", &[], Value::Int(2))]);
        j.seal(index);
        if index > 1 {
            let r = index - 1;
            let want = list(&[(2 * r - 1, Some(num(r as f64))), (2 * r, None)]);
            assert_eq!(j.commit(r), [listed(n - 1, 2 * r, want)], "the batch before is answered, its list whole");
            j.apply(r);
        }
    };
    for index in 1..=64 {
        round(&mut j, index);
    }
    let room = j.g.room().tail;
    for index in 65..=2_064 {
        round(&mut j, index);
    }
    assert_eq!(j.g.room().tail, room, "the tail's room after 2,000 batches more");
}

/// B8 (gate 10): in a copy of this binary with `id` off, each test of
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
fn b8_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", &["b1_a_batch_whose_third_item_is_refused_leaves_nothing"]);
}

#[cfg(feature = "switch")]
#[test]
fn b8_writer_judging_11_switched_off_bites() {
    bites("writer-judging.11", &["b4_a_dropped_batch_leaves_none_of_its_items"]);
}
