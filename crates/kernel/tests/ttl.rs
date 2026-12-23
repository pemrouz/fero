//! A row's ttl and its expiry (spec/SURFACE.md 5.13, "The tests, written
//! before the code", L1 to L14), through the door, on a leader and a
//! follower that applies the leader's batches from their bytes:
//!
//! - L1: a set with a ttl logs its end, W + ttl, and a follower holds it;
//! - L2: a row goes at the first seal past its end, by an expiry in the
//!   slot leader's own stream, with reason `ttl`;
//! - L3: what moves an end, at the log end and once applied;
//! - L4: before the term's first seal, what needs W is `retry`;
//! - L5: a gain builds the table of ends, a loss drops it, a drop builds
//!   it again;
//! - L6: a batch put back puts back the end it moved;
//! - L7: 100,000 rows that end go over several seals by the cap;
//! - L8: `touch`;
//! - L9: the `expired` guard;
//! - L10: `field-ttl`;
//! - L11: a key in the overlay keeps its end when it moves to its place;
//! - L12: the heap's bound;
//! - L13: a seeded run against a plain model;
//! - L14: a group whose rows have no end holds no table byte;
//! - and each of the step's markers, switched off in a copy of this binary,
//!   turns its tests red.
//!
//! Every ask is in stream 1, numbered from 1 by the harness, with the
//! number before it 0, so no gap is ever met.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::judge::{ABSENT_ROW, CONFLICT, FIELD_TTL, LEFT_OUT, TOO_LARGE};
use kernel::{Answer, CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_more_write, put_ask_touch, AskParts, Guard, Item, Write};
use wire::change::{put_steps, Step, Type};
use wire::edit::{set_at, Edit};
use wire::hand::{put_hand_in, put_number, put_whole_hand_in, Head, Outcome};
use wire::op::Op;
use wire::record::{Body, Reason, HEAD_MOST};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// A sealed batch's cap (`links.4`).
const CAP: u64 = 1 << 20;
/// What an empty batch takes in.
const ROOM_MOST: u64 = CAP - wire::batch::EMPTY as u64;
/// A record's most past its body (`batch.rs`).
const RECORD_MOST: u64 = HEAD_MOST + 3;
/// `retry` (SHAPES 11.7).
const RETRY: u8 = 142;

/// Set in a copy of this binary: the id it names is switched off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_TTL_OFF";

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

fn key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text("p"), Step::Text(row)]);
    out
}

/// A guard, as a test names it.
#[derive(Clone, Copy, Debug)]
enum G {
    None,
    Version(u64),
    Expired,
}

/// One ask on the row `["p", row]` at `path`.
#[derive(Clone, Debug)]
struct A {
    row: String,
    path: Vec<String>,
    /// The value set, an op's operand; `None` for a remove.
    value: Option<Value>,
    guard: G,
    ttl: u64,
    touch: bool,
    op: Option<O>,
    number: Option<u64>,
    copy: u64,
}

#[derive(Clone, Copy, Debug)]
enum O {
    Add,
    Merge,
}

fn set(row: &str, path: &[&str], value: Value) -> A {
    A {
        row: row.to_string(),
        path: path.iter().map(|s| s.to_string()).collect(),
        value: Some(value),
        guard: G::None,
        ttl: 0,
        touch: false,
        op: None,
        number: None,
        copy: 0,
    }
}

fn remove(row: &str) -> A {
    A { value: None, ..set(row, &[], Value::Null) }
}

fn touch(row: &str, ttl: u64) -> A {
    A { touch: true, ttl, ..set(row, &[], Value::Null) }
}

impl A {
    fn ttl(self, ttl: u64) -> A {
        A { ttl, ..self }
    }
    fn guard(self, guard: G) -> A {
        A { guard, ..self }
    }
    fn op(self, op: O) -> A {
        A { op: Some(op), ..self }
    }
    fn again(self, number: u64, copy: u64) -> A {
        A { number: Some(number), copy, ..self }
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16 and 20.
    fn bytes(&self) -> Vec<u8> {
        let rows = [Step::Text("p"), Step::Text(&self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let value = self.value.as_ref().map(enc);
        let guard = match self.guard {
            G::None => Guard::None,
            G::Version(seq) => Guard::Version(v(seq)),
            G::Expired => Guard::Expired,
        };
        let mut out = Vec::new();
        if self.touch {
            put_ask_touch(&mut out, &rows, guard, self.ttl);
            return out;
        }
        let op = self.op.map(|o| match o {
            O::Add => Op::Add,
            O::Merge => Op::Merge,
        });
        let ty = if value.is_some() { Type::Update } else { Type::Remove };
        put_ask_more_write(&mut out, false, ty, &rows, &path, None, value.as_deref(), guard, self.ttl, op);
        out
    }
}

/// One record of a batch, as a test reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rec {
    seq: u64,
    stream: u64,
    number: u64,
    floor: u64,
    key: Vec<u8>,
    path: Vec<String>,
    value: Option<Vec<u8>>,
    end: Option<u64>,
    reason: Option<Reason>,
}

/// A batch's change records, read strictly.
fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(data, &mut keys).expect("a sealed batch reads strictly");
    let mut out = Vec::new();
    for rec in batch.records() {
        if let Body::Change { numbers, change } = rec.body {
            let path = change
                .path()
                .map(|s| match s {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => n.to_string(),
                })
                .collect();
            out.push(Rec {
                seq: rec.seq,
                stream: numbers.stream,
                number: numbers.number,
                floor: numbers.floor,
                key: change.rows().bytes().to_vec(),
                path,
                value: change.value().map(<[u8]>::to_vec),
                end: rec.expiry(),
                reason: rec.reason(),
            });
        }
    }
    out
}

/// A leader and a follower, the follower applying the leader's batches
/// from their bytes; their roles swap at a switch.
struct T {
    g: [Group; 2],
    c: [Chunks; 2],
    fx: Effects,
    /// Which copy leads.
    lead: usize,
    term: u64,
    /// Each batch sealed and appended and not yet applied: its index, its
    /// term and its bytes.
    sealed: Vec<(u64, u64, Vec<u8>)>,
    index: u64,
    /// The next number of stream 1.
    next: u64,
}

impl T {
    fn new() -> T {
        let mut t = T {
            g: [group(&OPTS), group(&OPTS)],
            c: [Chunks::new(), Chunks::new()],
            fx: Effects::new(),
            lead: 0,
            term: 1,
            sealed: Vec::new(),
            index: 0,
            next: 1,
        };
        // In the copy of this binary that a bite runs, with one id off.
        #[cfg(feature = "switch")]
        if let Some(id) = std::env::var_os(OFF) {
            rule::switch_off(id.to_str().unwrap());
        }
        t.g[0].step(&mut t.c[0], Input::Gained { term: 1, tail: &[] }, &mut t.fx);
        t
    }

    fn follower(&self) -> usize {
        1 - self.lead
    }

    /// Gives `asks` through the leader's door in one step: their numbers.
    fn asks(&mut self, asks: &[A]) -> Vec<u64> {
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
                let w = Reader::new(b).ask_write(&mut keys).expect("a test's write reads strictly");
                let parts =
                    AskParts { stream: 1, number, floor: 0, copy: a.copy, before: 0, count: 1, item: Item::Write(w) };
                kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts }
            })
            .collect();
        let held: Vec<(u64, &[u8])> = self.sealed.iter().map(|e| (e.0, &e.2[..])).collect();
        let l = self.lead;
        self.g[l].step_held(&mut self.c[l], Input::Asks(&list), &held, &mut self.fx);
        numbers
    }

    fn ask(&mut self, a: A) -> u64 {
        self.asks(&[a])[0]
    }

    /// One ask of a batch of `writes`: its number.
    fn batch(&mut self, writes: &[A]) -> u64 {
        self.next += 1;
        let number = self.next - 1;
        let first = writes[0].bytes();
        let rest: Vec<u8> = writes[1..].iter().flat_map(A::bytes).collect();
        let mut keys = Keys::new();
        let w = Reader::new(&first).ask_write(&mut keys).expect("a test's write reads strictly");
        let w = Write { next: &rest, ..w };
        let count = u64::try_from(writes.len()).unwrap();
        let parts = AskParts { stream: 1, number, floor: 0, copy: 0, before: 0, count, item: Item::Write(w) };
        let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
        let held: Vec<(u64, &[u8])> = self.sealed.iter().map(|e| (e.0, &e.2[..])).collect();
        let l = self.lead;
        self.g[l].step_held(&mut self.c[l], Input::Asks(&[ask]), &held, &mut self.fx);
        number
    }

    /// The code of the answer to ask `number`: given in the last step, or
    /// waiting on a record not yet committed.
    fn code(&self, number: u64) -> u8 {
        let mut found: Option<Answer> = self.fx.answers.iter().rev().find(|a| a.reply.ask == number).copied();
        if found.is_none() {
            self.g[self.lead].waiting(&mut |a| {
                if a.reply.ask == number {
                    found = Some(a);
                }
            });
        }
        found.unwrap_or_else(|| panic!("no answer to ask {number}")).code
    }

    /// The answer to ask `number`, as `code` finds it.
    fn answer(&self, number: u64) -> Answer {
        let mut found: Option<Answer> = self.fx.answers.iter().rev().find(|a| a.reply.ask == number).copied();
        if found.is_none() {
            self.g[self.lead].waiting(&mut |a| {
                if a.reply.ask == number {
                    found = Some(a);
                }
            });
        }
        found.unwrap_or_else(|| panic!("no answer to ask {number}"))
    }

    /// A seal at `clock`, the batch given its place at once: its bytes,
    /// if it held records.
    fn seal(&mut self, clock: u64) -> Option<Vec<u8>> {
        let data = self.seal_waits(clock)?;
        self.index += 1;
        let l = self.lead;
        self.g[l].step(&mut self.c[l], Input::Appended { index: self.index, term: self.term }, &mut self.fx);
        self.sealed.push((self.index, self.term, data.clone()));
        Some(data)
    }

    /// A seal at `clock`, its batch left to wait for its place.
    fn seal_waits(&mut self, clock: u64) -> Option<Vec<u8>> {
        let l = self.lead;
        self.g[l].step(&mut self.c[l], Input::Seal { clock }, &mut self.fx);
        let data = core::mem::take(&mut self.fx.batch);
        (!data.is_empty()).then_some(data)
    }

    /// The oldest `k` batches committed and applied on both copies.
    fn apply(&mut self, k: usize) {
        for _ in 0..k.min(self.sealed.len()) {
            let (index, term, data) = self.sealed.remove(0);
            let l = self.lead;
            self.g[l].step(&mut self.c[l], Input::Committed { index }, &mut self.fx);
            for i in 0..2 {
                self.g[i].step(&mut self.c[i], Input::Apply(Entry { index, term, data: &data }), &mut self.fx);
            }
        }
    }

    fn apply_all(&mut self) {
        self.apply(self.sealed.len());
    }

    /// A seal at `clock` and every batch applied: the batch's records.
    fn through(&mut self, clock: u64) -> Vec<Rec> {
        let data = self.seal(clock);
        self.apply_all();
        data.map(|d| records(&d)).unwrap_or_default()
    }

    /// The leader loses its term and the other copy gains the next, with
    /// every batch not yet applied as its tail.
    fn switch(&mut self) {
        let l = self.lead;
        self.g[l].step(&mut self.c[l], Input::Lost, &mut self.fx);
        self.term += 1;
        self.lead = 1 - l;
        let n = self.lead;
        let tail: Vec<Entry<'_>> =
            self.sealed.iter().map(|(index, term, data)| Entry { index: *index, term: *term, data }).collect();
        self.g[n].step(&mut self.c[n], Input::Gained { term: self.term, tail: &tail }, &mut self.fx);
    }

    fn ends(&self, i: usize, row: &str) -> Option<(u64, u64)> {
        self.g[i].ends(&self.c[i], &key(row))
    }

    /// The leader's end at the log end of `row`, 0 for none.
    fn end_at_end(&self, row: &str) -> u64 {
        self.ends(self.lead, row).map_or(0, |e| e.1)
    }

    /// Copy `i`'s applied rows.
    fn rows(&self, i: usize) -> BTreeMap<Vec<u8>, Vec<u8>> {
        let mut out = BTreeMap::new();
        self.g[i].rows(&self.c[i], &mut |k, _, b| {
            out.insert(k.to_vec(), b.to_vec());
        });
        out
    }

    /// Copy `i`'s applied ends, by row.
    fn applied_ends(&self, i: usize) -> BTreeMap<Vec<u8>, u64> {
        self.rows(i)
            .keys()
            .filter_map(|k| {
                let e = self.g[i].ends(&self.c[i], k).unwrap().0;
                (e != 0).then(|| (k.clone(), e))
            })
            .collect()
    }

    fn value(&self, i: usize, row: &str) -> Option<Vec<u8>> {
        self.rows(i).get(&key(row)).cloned()
    }

    /// The row number of `row` on copy `i`, read once a take makes the
    /// reads see it.
    fn place(&mut self, i: usize, row: &str) -> u32 {
        self.g[i].step(&mut self.c[i], Input::Take, &mut self.fx);
        let mut out = Vec::new();
        self.g[i].read_row(&self.c[i], &key(row), &mut out).expect("the row is there").0
    }
}

/// The most bytes a whole-row set of `row` to bytes can hold while its
/// record's most, as the door reckons it, stays `under` bytes below an
/// empty batch's room.
fn filling(row: &str, under: u64) -> usize {
    // The change: the row key, the path's count, then the value: its tag,
    // its length's varint and its bytes.
    let room = ROOM_MOST - under - RECORD_MOST - u64::try_from(key(row).len()).unwrap() - 1;
    let mut n = room - 1;
    while 1 + u64::from(wire::num::varint_len(n)) + n > room {
        n -= 1;
    }
    let size = usize::try_from(n).unwrap();
    assert_eq!(
        u64::try_from(enc(&Value::Bytes(vec![0; size])).len()).unwrap(),
        1 + u64::from(wire::num::varint_len(n)) + n
    );
    size
}

/// L1: a set with ttl 1,000 judged after a seal stamped 5,000 logs field
/// 12 = 6,000, and a follower applying the bytes holds the same end.
#[test]
fn l1_a_ttl_becomes_an_end_from_the_last_seal() {
    let mut t = T::new();
    assert!(t.seal(5_000).is_none(), "an empty seal seals nothing");
    let n = t.ask(set("x", &[], obj(&[("a", Value::Int(1))])).ttl(1_000));
    assert_eq!(t.code(n), 0);
    assert_eq!(t.end_at_end("x"), 6_000, "the end at the log end, before the seal");
    let recs = t.through(5_100);
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].end, Some(6_000), "field 12 is W + ttl, W the last seal's time");
    assert_eq!(t.ends(0, "x"), Some((6_000, 6_000)), "the leader's");
    assert_eq!(t.ends(1, "x"), Some((6_000, 6_000)), "the follower's, from the bytes");
}

/// L1, W never goes back in a term (7.2 item 29): an empty seal at 10,000
/// sets W, and a later seal whose clock went back to 6,000 stamps its
/// batch as `writer-time.3` says, the larger of the clock and the log's
/// last time, and leaves W at 10,000, so a ttl judged after it ends from
/// 10,000.
#[test]
fn l1_w_never_goes_back() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], Value::Int(1)));
    t.through(1_100);
    assert!(t.seal(10_000).is_none(), "an empty seal");
    assert_eq!(t.g[0].expiry().0, Some(10_000));
    t.ask(set("y", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.end_at_end("y"), 10_500);
    let data = t.seal(6_000).expect("y's set");
    let mut keys = Keys::new();
    let stamp = wire::batch::read(&data, &mut keys).unwrap().head().time;
    assert_eq!(stamp, 6_000, "the stamp is writer-time.3's, as before");
    assert_eq!(t.g[0].expiry().0, Some(10_000), "W does not go back");
    t.ask(set("z", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.end_at_end("z"), 10_500, "an end from W, 10,000");
    assert_eq!(t.through(7_000).len(), 1, "z's set, and no expiry");
    assert_eq!(t.g[0].expiry().0, Some(10_000));
    assert!(t.seal(10_500).is_none(), "neither end has passed");
    let recs = t.through(10_501);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<BTreeSet<_>>(), [key("y"), key("z")].into());
    assert_eq!(t.g[0].expiry().0, Some(10_501));
}

/// L2: at a seal stamped 6,000 nothing goes; at 6,001 one kind 3 record in
/// the slot leader's stream, number and floor its slot sequence, reason
/// `ttl`; both copies' rows are the same after its apply.
#[test]
fn l2_a_row_goes_at_the_first_seal_past_its_end() {
    let mut t = T::new();
    t.seal(5_000);
    t.asks(&[set("x", &[], Value::Int(1)).ttl(1_000), set("y", &[], Value::Int(2))]);
    t.through(5_000);
    assert!(t.seal(6_000).is_none(), "an end equal to now stays");
    let data = t.seal(6_001).expect("the expiry is sealed");
    let recs = records(&data);
    assert_eq!(recs.len(), 1, "one expiry");
    let r = &recs[0];
    assert_eq!(r.key, key("x"));
    assert_eq!((r.stream, r.number, r.floor), (0, r.seq, r.seq), "the slot leader's own stream");
    assert_eq!(r.reason, Some(Reason::Ttl));
    assert_eq!((r.path.len(), r.value.as_ref()), (0, None), "a whole remove");
    assert_eq!(t.end_at_end("x"), 0, "gone at the log end");
    // The slot leader's stream notes the expiry at the log end, done with
    // its version, as every copy's apply notes it.
    let done = Some(v(r.seq));
    let mut noted = Vec::new();
    t.g[0].log_end(&t.c[0], &mut |e| match e {
        kernel::EndItem::Mark { stream: 0, mark, .. } => noted.push((mark, None)),
        kernel::EndItem::Kept { stream: 0, number, code, version, .. } => noted.push((number, Some((code, version)))),
        _ => {}
    });
    assert_eq!(noted, [(r.seq, None), (r.seq, Some((0, done)))], "noted at the log end");
    t.apply_all();
    for i in 0..2 {
        let mut noted = Vec::new();
        t.g[i].table(&mut |e| match e {
            kernel::TableItem::Mark { stream: 0, mark, .. } => noted.push((mark, None)),
            kernel::TableItem::Kept { stream: 0, number, code, version, .. } => {
                noted.push((number, Some((code, version))))
            }
            _ => {}
        });
        assert_eq!(noted, [(r.seq, None), (r.seq, Some((0, done)))], "copy {i}'s, applied");
    }
    assert_eq!(t.rows(0), t.rows(1), "the leader's rows and the follower's");
    assert_eq!(t.value(0, "x"), None);
    assert_eq!(t.value(0, "y"), Some(enc(&Value::Int(2))));
    assert!(t.seal(7_000).is_none(), "it went once");
}

/// L3: what moves an end (pick 6), each judged at the log end, then
/// applied on both copies.
#[test]
fn l3_what_moves_an_end() {
    let mut t = T::new();
    t.seal(1_000);
    let row = obj(&[("a", Value::Int(1))]);
    // A set with a ttl.
    t.ask(set("x", &[], row.clone()).ttl(500));
    assert_eq!(t.end_at_end("x"), 1_500);
    t.through(1_100);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((1_500, 1_500)), Some((1_500, 1_500))));
    // A plain set clears it.
    t.ask(set("x", &[], row.clone()));
    assert_eq!(t.end_at_end("x"), 0, "a plain set clears the end at the log end");
    t.through(1_200);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((0, 0)), Some((0, 0))));
    // A new ttl moves it; a field write keeps it.
    t.ask(set("x", &[], row.clone()).ttl(1_000));
    assert_eq!(t.end_at_end("x"), 2_200);
    t.through(1_300);
    t.ask(set("x", &["b"], Value::Int(2)));
    assert_eq!(t.end_at_end("x"), 2_200, "a field write keeps the end");
    t.through(1_400);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((2_200, 2_200)), Some((2_200, 2_200))));
    // A remove drops it.
    t.ask(remove("x"));
    assert_eq!(t.end_at_end("x"), 0);
    t.through(1_500);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((0, 0)), Some((0, 0))));
    // A whole-row op with a ttl sets the end it carries; one without clears.
    t.ask(set("n", &[], Value::Int(1)));
    t.through(1_600);
    t.ask(set("n", &[], Value::Int(5)).op(O::Add).ttl(300));
    assert_eq!(t.end_at_end("n"), 1_900, "a whole-row op with a ttl");
    t.through(1_700);
    assert_eq!((t.ends(0, "n"), t.ends(1, "n")), (Some((1_900, 1_900)), Some((1_900, 1_900))));
    assert_eq!(t.value(1, "n"), t.value(0, "n"));
    t.ask(set("n", &[], Value::Int(5)).op(O::Add));
    assert_eq!(t.end_at_end("n"), 0, "a whole-row op without one");
    t.through(1_800);
    assert_eq!((t.ends(0, "n"), t.ends(1, "n")), (Some((0, 0)), Some((0, 0))));
    assert_eq!(t.g[0].expiry().2, 0, "no table entry is left");
}

/// L4: a ttl write, a touch and an `expired` guard on a row with an end,
/// before the term's first seal, are `retry`; after an empty seal they are
/// judged.
#[test]
fn l4_before_the_terms_first_seal_what_needs_w_is_retry() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], Value::Int(1)).ttl(10_000));
    t.through(1_100);
    t.switch();
    assert_eq!(t.g[t.lead].expiry().0, None, "no W before the term's first seal");
    let a = t.ask(set("y", &[], Value::Int(2)).ttl(100));
    assert_eq!(t.code(a), RETRY, "a set with a ttl");
    let b = t.ask(touch("x", 100));
    assert_eq!(t.code(b), RETRY, "a touch");
    // A row not there, and a row with no end: an `expired` guard on them
    // needs no W.
    let c = t.ask(set("y", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(c), 0);
    let d = t.ask(set("y", &[], Value::Int(4)).guard(G::Expired));
    assert_eq!(t.code(d), CONFLICT, "y has no end");
    let g = t.ask(set("x", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), RETRY, "a row with an end");
    assert!(t.seal(1_200).is_some());
    assert_eq!(t.g[t.lead].expiry().0, Some(1_200));
    let a = t.ask(set("y", &[], Value::Int(2)).ttl(100));
    assert_eq!(t.code(a), 0);
    let b = t.ask(touch("x", 100));
    assert_eq!(t.code(b), 0);
    let g = t.ask(set("x", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), CONFLICT, "judged: its end has not passed");
}

/// L5: a gain builds the table of ends from the applied rows and the log
/// tail, and its rows go at the right seal; a loss drops it; a drop
/// builds it again.
#[test]
fn l5_a_gain_builds_the_table_a_loss_drops_it_a_drop_builds_it_again() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("a", &[], Value::Int(1)).ttl(500));
    t.through(1_100);
    t.ask(set("b", &[], Value::Int(2)).ttl(1_000));
    t.seal(1_200).expect("b's set, not applied");
    t.switch();
    let (l, f) = (t.lead, t.follower());
    assert_eq!(t.g[f].expiry(), (None, 0, 1, 0), "the loss drops the heap and W; the table stays");
    assert_eq!(t.ends(l, "a"), Some((1_500, 1_500)), "from the applied rows");
    assert_eq!(t.ends(l, "b"), Some((0, 2_100)), "from the log tail");
    let (_, pairs, _, live) = t.g[l].expiry();
    assert_eq!((pairs, live), (2, 2));
    let recs = t.through(1_600);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")], "a goes, b stays");
    let recs = t.through(2_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("b")]);
    assert_eq!(t.rows(0), t.rows(1));
    // A drop: c's end moves past a seal, and the batch is dropped.
    t.ask(set("c", &[], Value::Int(3)).ttl(100));
    t.through(2_200);
    t.ask(set("c", &[], Value::Int(3)).ttl(10_000));
    assert!(t.seal_waits(2_400).is_some(), "the pair of c's old end is passed over");
    let l = t.lead;
    t.g[l].step(&mut t.c[l], Input::Dropped { target: None, tail: &[] }, &mut t.fx);
    assert_eq!(t.end_at_end("c"), 2_201, "c's end at the log end is its applied one again");
    let recs = t.through(2_500);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("c")], "built again: c goes");
}

/// L5, the tail's fold: a gain folds each whole-row set its tail holds
/// into the end at the log end, on a row with a place and on a key in the
/// overlay, so the new leader's first seals expire what the log end says,
/// before the tail is applied.
#[test]
fn l5_a_gain_folds_the_ends_its_tail_moves() {
    let mut t = T::new();
    t.seal(1_000);
    t.asks(&[set("a", &[], Value::Int(1)).ttl(500), set("b", &[], Value::Int(1)).ttl(500)]);
    t.through(1_100);
    // (a) a row with a place, set again with a later ttl, and (b) one set
    // again with none, each sealed and not applied; (c) a new key set with
    // a ttl and then plainly, and (d) one set plainly and then with a ttl,
    // both in the overlay.
    t.asks(&[
        set("a", &[], Value::Int(2)).ttl(10_000),
        set("b", &[], Value::Int(2)),
        set("c", &[], Value::Int(1)).ttl(400),
        set("d", &[], Value::Int(1)),
    ]);
    t.seal(1_200).expect("the first sets");
    t.asks(&[set("c", &[], Value::Int(2)), set("d", &[], Value::Int(2)).ttl(300)]);
    t.seal(1_300).expect("the second sets");
    t.switch();
    let l = t.lead;
    assert_eq!(t.ends(l, "a"), Some((1_500, 11_100)), "(a) the tail's later end");
    assert_eq!(t.ends(l, "b"), Some((1_500, 0)), "(b) the tail's plain set clears it");
    assert_eq!(t.ends(l, "c"), Some((0, 0)), "(c) the plain set after the ttl");
    assert_eq!(t.ends(l, "d"), Some((0, 1_500)), "(d) the ttl after the plain set");
    assert_eq!(t.g[l].expiry().3, 2, "two live ends: a's and d's");
    // The new leader's first seal comes before the tail is applied: only d
    // has passed its end at the log end.
    let data = t.seal(1_600).expect("d's expiry");
    let gone: Vec<Vec<u8>> = records(&data).into_iter().filter(|r| r.reason.is_some()).map(|r| r.key).collect();
    assert_eq!(gone, [key("d")], "a, b and c stay");
    t.apply_all();
    assert_eq!(t.rows(0), t.rows(1));
    for (row, value) in [("a", Some(2)), ("b", Some(2)), ("c", Some(2)), ("d", None)] {
        assert_eq!(t.value(l, row), value.map(|x| enc(&Value::Int(x))), "{row}");
    }
    assert!(t.seal(11_100).is_none(), "a's end, 11,100, has not passed");
    let recs = t.through(11_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")]);
    assert_eq!(t.rows(0), t.rows(1));
    assert_eq!(t.g[l].expiry().3, 0);
}

/// L6: a batch whose later item is refused puts back the end its earlier
/// item moved, at the log end and in the heap's reading.
#[test]
fn l6_a_batch_put_back_puts_back_the_end() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("a", &[], Value::Int(1)).ttl(500));
    t.through(1_100);
    let live = t.g[0].expiry().3;
    let n = t.batch(&[set("a", &[], Value::Int(2)).ttl(9_000), set("a", &[], Value::Int(3)).guard(G::Version(99))]);
    assert_eq!(t.code(n), CONFLICT);
    assert_eq!(t.end_at_end("a"), 1_500, "the end put back");
    assert_eq!(t.g[0].expiry().3, live, "the live ends too");
    let recs = t.through(1_600);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")], "a goes at its old end");
}

/// L7: 100,000 rows that end go over several seals by the cap, each once,
/// in order of their ends; no batch passes 1 MiB.
#[test]
fn l7_many_ends_go_over_several_seals_by_the_cap() {
    let mut t = T::new();
    let mut order: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    for chunk in 0..10u64 {
        t.seal(1_000 + chunk);
        let asks: Vec<A> =
            (0..10_000u64).map(|i| set(&format!("r{}", chunk * 10_000 + i), &[], Value::Int(1)).ttl(100)).collect();
        for a in &asks {
            order.insert(key(&a.row), 1_100 + chunk);
        }
        t.asks(&asks);
        assert_eq!(t.fx.full, None, "10,000 small sets fit a batch");
        t.through(1_000 + chunk);
    }
    let mut gone: Vec<Vec<u8>> = Vec::new();
    let mut seals = 0;
    while let Some(data) = t.seal(5_000) {
        assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
        seals += 1;
        gone.extend(records(&data).into_iter().map(|r| r.key));
    }
    t.apply_all();
    assert!(seals >= 2, "{seals} seals");
    assert_eq!(gone.len(), 100_000);
    assert_eq!(gone.iter().collect::<BTreeSet<_>>().len(), 100_000, "each once");
    let ends: Vec<u64> = gone.iter().map(|k| order[k]).collect();
    assert!(ends.windows(2).all(|w| w[0] <= w[1]), "in order of their ends");
    assert!(t.rows(0).is_empty() && t.rows(1).is_empty());
}

/// A call on `["p", "h"]` taken, the first of its writer's (stream 4 +
/// `number`, so it waits on no other call that runs): its take record
/// goes into the open batch.
fn call(t: &mut T, number: u64) {
    let rows = key("h");
    let steps = Reader::new(&rows).steps().unwrap();
    let reply = Reply { link: 9, tag: 4, ask: 70 + number, session: 9 };
    let call = CallAsk { reply, stream: 4 + number, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
    let l = t.lead;
    t.g[l].step(&mut t.c[l], Input::Call(call), &mut t.fx);
}

/// A hand-in for the call `number` of `writes`, numbered 1 up in its run,
/// taken `whole` or not: the codes its writes are answered, given at once
/// or waiting, and where the door stopped, if it did.
fn hand_in(t: &mut T, number: u64, whole: bool, writes: &[A]) -> (Vec<u8>, Option<u32>) {
    let mut hand = Vec::new();
    let head = Head { resource: OPTS.resource, group: OPTS.group, link: 9, ask: 70 + number };
    let count = u64::try_from(writes.len()).unwrap();
    if whole {
        put_whole_hand_in(&mut hand, &head, Outcome::Goes, count);
    } else {
        put_hand_in(&mut hand, &head, Outcome::Goes, count);
    }
    for (n, w) in (1u64..).zip(writes) {
        put_number(&mut hand, n);
        hand.extend_from_slice(&w.bytes());
    }
    let l = t.lead;
    t.g[l].step(&mut t.c[l], Input::HandIn(&hand), &mut t.fx);
    let mine = |a: &Answer| a.reply.link == 9 && a.reply.ask == 70 + number;
    let mut codes: Vec<u8> = t.fx.answers.iter().filter(|a| mine(a)).map(|a| a.code).collect();
    t.g[l].waiting(&mut |a| {
        if mine(&a) {
            codes.push(a.code);
        }
    });
    (codes, t.fx.full)
}

/// A whole-row set of `row` with a ttl of 100, its record's most with the
/// ttl's bytes `under` bytes below an empty batch's room, past it when
/// `under` is below 11 (`filling`'s most has no ttl).
fn ttl_set(row: &str, under: u64) -> A {
    set(row, &[], Value::Bytes(vec![0; filling(row, under)])).ttl(100)
}

/// L7, a ttl's bytes at the cap (pick 8): a record with a ttl holds up to
/// 11 bytes more than the same write's most without one ([`ttl_set`]).
/// Here a single write, one byte past the room and at it.
#[test]
fn l7_a_single_writes_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let n = t.ask(ttl_set("big", 10));
    assert_eq!(t.code(n), TOO_LARGE, "a ttl's 11 bytes past the room");
    let n = t.ask(ttl_set("big", 11));
    assert_eq!(t.code(n), 0, "a ttl's 11 bytes at the room");
    let data = t.seal(1_100).expect("the set");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    assert_eq!(records(&data)[0].end, Some(1_100));
}

/// L7, a ttl's bytes at the cap: a batch's item, the batch reckoned whole
/// with its small item.
#[test]
fn l7_a_batch_items_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let small = set("s", &[], Value::Int(1));
    let room = RECORD_MOST + u64::try_from(key("s").len() + 1 + enc(&Value::Int(1)).len()).unwrap();
    let n = t.batch(&[ttl_set("big", room + 10), small.clone()]);
    assert_eq!(t.code(n), TOO_LARGE, "a batch whose item's ttl takes it past the room");
    let n = t.batch(&[ttl_set("big", room + 11), small]);
    assert_eq!(t.code(n), 0, "a batch whose item's ttl takes it to the room");
    let data = t.seal(1_100).expect("the batch");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
}

/// L7, a ttl's bytes at the cap: a hand-in's change, into an empty batch,
/// taken whole and not. Past the room it is too large, as a single write
/// is; at the room, taken.
#[test]
fn l7_a_hand_ins_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let cases = [(1, true, 10, TOO_LARGE), (2, false, 10, TOO_LARGE), (3, true, 11, 0), (4, false, 11, 0)];
    for (number, whole, under, want) in cases {
        let ctx = format!("{under} below the room, whole: {whole}");
        call(&mut t, number);
        t.through(1_100);
        let w = t.g[t.lead].expiry().0.unwrap();
        let (codes, full) = hand_in(&mut t, number, whole, &[ttl_set("big", under)]);
        assert_eq!((codes.as_slice(), full), (&[want][..], None), "{ctx}");
        let data = t.seal(1_200);
        if want == 0 {
            let data = data.expect("the hand-in's set");
            assert!(u64::try_from(data.len()).unwrap() <= CAP, "{ctx}: a batch of {} bytes", data.len());
            assert_eq!(records(&data)[0].end, Some(w + 100), "{ctx}");
        } else {
            assert_eq!(data, None, "{ctx}: nothing logged");
        }
        t.apply_all();
    }
}

/// L8: `touch` resets the end and keeps the value at the log end and the
/// row's place; a row not there is `absent-row`; with no ttl it is left
/// out; with a guard it is judged; one whose record passes an empty batch
/// is `too-large`.
#[test]
fn l8_touch() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], obj(&[("a", Value::Int(1))])).ttl(1_000));
    t.through(1_100);
    let place = t.place(0, "x");
    // A field write judged and not applied: the touch takes the value at
    // the log end.
    t.ask(set("x", &["b"], Value::Int(2)));
    t.seal(1_150);
    let n = t.ask(touch("x", 5_000));
    assert_eq!(t.code(n), 0);
    let version = t.answer(n).version.unwrap().seq();
    assert_eq!(t.end_at_end("x"), 6_150);
    t.through(1_200);
    let want = enc(&obj(&[("a", Value::Int(1)), ("b", Value::Int(2))]));
    assert_eq!((t.value(0, "x"), t.value(1, "x")), (Some(want.clone()), Some(want)));
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((6_150, 6_150)), Some((6_150, 6_150))));
    assert_eq!(t.place(0, "x"), place, "the row keeps its place");
    let a = t.ask(touch("nope", 100));
    assert_eq!(t.code(a), ABSENT_ROW);
    let b = t.ask(touch("x", 0));
    assert_eq!(t.code(b), LEFT_OUT, "a touch with no ttl");
    let c = t.ask(touch("x", 100).guard(G::Version(version + 7)));
    assert_eq!(t.code(c), CONFLICT);
    let d = t.ask(touch("x", 100).guard(G::Version(version)));
    assert_eq!(t.code(d), 0);
    t.through(1_300);
    assert_eq!(t.ends(1, "x"), Some((1_300, 1_300)));
    // A row whose set fits an empty batch, and whose touch does not.
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 5)])));
    let recs = t.through(1_400);
    assert_eq!(recs.len(), 1, "the set fits");
    let e = t.ask(touch("big", 100));
    assert_eq!(t.code(e), TOO_LARGE);
}

/// L8, the fit: a touch whose record fits an empty batch but not what is
/// left of one that holds records is `retry`, and the batch sealed stays
/// under the cap; sent again into the next batch, it is taken.
#[test]
fn l8_a_touch_that_does_not_fit_what_is_left_is_retry() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 64)])));
    assert_eq!(t.through(1_100).len(), 1, "the set fits an empty batch");
    let s = t.ask(set("s", &[], Value::Bytes(vec![1; 1_000])));
    assert_eq!(t.code(s), 0);
    let n = t.ask(touch("big", 100));
    assert_eq!(t.code(n), RETRY, "the touch does not fit what is left");
    assert_eq!(t.end_at_end("big"), 0, "a touch refused moves no end");
    let data = t.seal(1_200).expect("s's set");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    assert_eq!(records(&data).iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("s")]);
    let n = t.ask(touch("big", 100));
    assert_eq!(t.code(n), 0, "an empty batch takes it");
    let data = t.seal(1_300).expect("the touch");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    let recs = records(&data);
    assert_eq!((recs.len(), recs[0].end), (1, Some(1_300)));
    t.apply_all();
    assert_eq!((t.ends(0, "big"), t.ends(1, "big")), (Some((1_300, 1_300)), Some((1_300, 1_300))));
}

/// L9: the `expired` guard, judged on the row's end at the log end.
#[test]
fn l9_the_expired_guard() {
    let mut t = T::new();
    t.seal(1_000);
    t.asks(&[
        set("y", &[], obj(&[("a", Value::Int(1))])),
        set("z", &[], obj(&[("a", Value::Int(1))])).ttl(100),
        set("q", &[], Value::Int(1)).ttl(100),
        set("e", &[], obj(&[("a", Value::Int(1))])).ttl(200),
    ]);
    t.through(1_050);
    // A row not there passes.
    let a = t.ask(set("w", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(a), 0);
    // A row with no end, or an end not passed: `conflict` with its version.
    let y = t.ends(0, "y");
    assert_eq!(y, Some((0, 0)));
    let b = t.ask(set("y", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(b), CONFLICT);
    assert!(t.answer(b).current.is_some());
    let c = t.ask(set("z", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(c), CONFLICT, "1,100 is not below 1,050");
    // On a field write it reads the row, not the field.
    let d = t.ask(set("y", &["q"], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(d), CONFLICT, "a field missing on a row with no end");
    // The end at the log end, not the applied one: q's moves far, judged.
    t.ask(set("q", &[], Value::Int(2)).ttl(10_000));
    t.seal(1_200);
    let f = t.ask(set("q", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(f), CONFLICT, "q's applied end has passed; its end at the log end has not");
    // An end equal to W has not passed.
    assert_eq!(t.end_at_end("e"), 1_200);
    let g = t.ask(set("e", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), CONFLICT, "1,200 is not below 1,200");
    t.through(1_200);
    // An end passed whose expiry waits on the cap passes: e's expiry does
    // not fit a batch a large set has filled (z went at 1,200).
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 0)])));
    let recs = t.through(1_300);
    assert_eq!(recs.len(), 1, "e's expiry waits");
    assert_eq!(t.end_at_end("e"), 1_200, "below W, 1,300");
    let h = t.ask(set("e", &["b"], Value::Int(2)).guard(G::Expired));
    assert_eq!(t.code(h), 0, "an end passed, its expiry waiting");
}

/// L10: a ttl on a field write, a field batch item, a merge and a
/// handler's field change is refused `field-ttl`, logged on a resend.
#[test]
fn l10_a_ttl_on_a_field_is_refused() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], obj(&[("a", Value::Int(1))])));
    t.through(1_100);
    let n = t.ask(set("x", &["a"], Value::Int(2)).ttl(100));
    assert_eq!(t.code(n), FIELD_TTL);
    assert_eq!(t.g[0].open().1, 0, "a first send's refusal leaves no record");
    let again = t.ask(set("x", &["a"], Value::Int(2)).ttl(100).again(n, 1));
    assert_eq!(t.code(again), FIELD_TTL);
    assert_eq!(t.g[0].open().1, 1, "a resend's is logged");
    let b = t.batch(&[set("y", &[], Value::Int(1)), set("x", &["b"], Value::Int(2)).ttl(100)]);
    assert_eq!(t.code(b), FIELD_TTL);
    let m = t.ask(set("x", &[], obj(&[("c", Value::Int(3))])).op(O::Merge).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a row there");
    let m = t.ask(set("new", &[], obj(&[("c", Value::Int(3))])).op(O::Merge).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a row not there");
    let m = t.ask(set("x", &["f"], obj(&[("c", Value::Int(3))])).op(O::Merge).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a field, which is left out with no ttl");
    let m = t.ask(set("x", &["f"], obj(&[("c", Value::Int(3))])).op(O::Merge));
    assert_eq!(t.code(m), LEFT_OUT, "a merge on a field with no ttl");
    // A handler's field change.
    let rows = key("x");
    let steps = Reader::new(&rows).steps().unwrap();
    let reply = Reply { link: 9, tag: 4, ask: 77, session: 9 };
    let call = CallAsk { reply, stream: 5, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
    t.g[0].step(&mut t.c[0], Input::Call(call), &mut t.fx);
    let mut hand = Vec::new();
    let head = Head { resource: OPTS.resource, group: OPTS.group, link: 9, ask: 77 };
    put_hand_in(&mut hand, &head, Outcome::Goes, 1);
    put_number(&mut hand, 1);
    let (r, p) = ([Step::Text("p"), Step::Text("x")], [Step::Text("a")]);
    let value = enc(&Value::Int(4));
    put_ask_more_write(&mut hand, false, Type::Update, &r, &p, None, Some(&value), Guard::None, 100, None);
    t.g[0].step(&mut t.c[0], Input::HandIn(&hand), &mut t.fx);
    let mut codes: Vec<u8> = t.fx.answers.iter().filter(|a| a.reply.link == 9).map(|a| a.code).collect();
    t.g[0].waiting(&mut |a| {
        if a.reply.link == 9 {
            codes.push(a.code);
        }
    });
    assert_eq!(codes, [FIELD_TTL], "the handler's field change");
}

/// L11: a key in the overlay set with a ttl keeps its end and goes at the
/// right seal, before its first apply moves it to a place and after.
#[test]
fn l11_a_key_in_the_overlay_keeps_its_end() {
    let mut t = T::new();
    t.seal(1_000);
    // Before the move: sealed, not applied, and it goes from the overlay.
    t.ask(set("k", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.ends(0, "k"), Some((0, 1_500)), "in the overlay");
    t.seal(1_100);
    let data = t.seal(1_600).expect("k's expiry");
    assert_eq!(records(&data).iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("k")]);
    t.apply_all();
    assert_eq!((t.value(0, "k"), t.value(1, "k")), (None, None));
    // After the move: applied, then it goes from its place.
    t.ask(set("m", &[], Value::Int(1)).ttl(500));
    t.through(1_700);
    assert_eq!((t.ends(0, "m"), t.ends(1, "m")), (Some((2_100, 2_100)), Some((2_100, 2_100))));
    assert!(t.seal(2_100).is_none());
    let recs = t.through(2_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("m")]);
    assert_eq!((t.value(0, "m"), t.value(1, "m")), (None, None));
}

/// L12: after 10,000 moves of one row's end, the heap holds at most twice
/// the live ends plus 64 pairs.
#[test]
fn l12_the_heap_holds_its_bound() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("other", &[], Value::Int(1)).ttl(1_000_000));
    for i in 1..=10_000u64 {
        t.ask(set("x", &[], Value::Int(1)).ttl(1_000 + i));
        let (_, pairs, _, live) = t.g[0].expiry();
        assert_eq!(live, 2);
        assert!(pairs <= 2 * live + 64, "{pairs} pairs at move {i}");
        if i % 1_000 == 0 {
            t.through(1_000);
        }
    }
}

/// A small seeded source of numbers (xorshift).
struct Rand(u64);

impl Rand {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// L13's plain model of the log end: each row there, with its end.
#[derive(Default)]
struct Model {
    rows: BTreeMap<String, u64>,
    now: Option<u64>,
}

/// L13's fold of the committed log: each row's value and end.
fn fold(log: &mut BTreeMap<Vec<u8>, (Vec<u8>, u64)>, recs: &[Rec]) {
    for r in recs {
        match (&r.value, r.path.is_empty()) {
            (Some(value), true) => {
                log.insert(r.key.clone(), (value.clone(), r.end.unwrap_or(0)));
            }
            (Some(value), false) => {
                let Some(row) = log.get_mut(&r.key) else { continue };
                let mut steps = Vec::new();
                let path: Vec<Step<'_>> = r.path.iter().map(|s| Step::Text(s)).collect();
                put_steps(&mut steps, &path);
                let path = Reader::new(&steps).steps().unwrap();
                let mut out = Vec::new();
                if let Ok(Edit::Changed) = set_at(&row.0, path, value, &mut out) {
                    row.0 = out;
                }
            }
            (None, true) => {
                log.remove(&r.key);
            }
            (None, false) => panic!("L13 makes no field remove"),
        }
    }
}

/// L13: seeded, 200 runs: sets with and without a ttl, field writes,
/// removes, touches, `expired` guards, seals at rising times, applies at
/// random lags, and now and then a loss and a gain, the new leader's tail
/// holding batches not yet applied; every answer, every expiry, and every
/// row and end on the leader and the follower read as a plain model reads
/// them.
#[test]
fn l13_seeded_runs_read_as_a_plain_model() {
    for seed in 1..=200u64 {
        run(seed);
    }
}

fn run(seed: u64) {
    let mut r = Rand(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut t = T::new();
    let mut m = Model::default();
    let mut log: BTreeMap<Vec<u8>, (Vec<u8>, u64)> = BTreeMap::new();
    let mut clock = 1_000u64;
    let names = ["r0", "r1", "r2", "r3", "r4", "r5"];
    for step in 0..120i32 {
        let row = names[usize::try_from(r.below(6)).unwrap()];
        let ttl = [0, 0, 10, 20, 30, 50][usize::try_from(r.below(6)).unwrap()];
        let there = m.rows.contains_key(row);
        let end = m.rows.get(row).copied().unwrap_or(0);
        let ctx = format!("seed {seed} step {step} {row}");
        match r.below(10) {
            0..=2 => {
                let n = t.ask(set(row, &[], obj(&[("a", Value::Int(step))])).ttl(ttl));
                if ttl != 0 && m.now.is_none() {
                    assert_eq!(t.code(n), RETRY, "{ctx}");
                } else {
                    assert_eq!(t.code(n), 0, "{ctx}");
                    m.rows.insert(row.to_string(), if ttl == 0 { 0 } else { m.now.unwrap() + ttl });
                }
            }
            3 => {
                let n = t.ask(set(row, &["b"], Value::Int(step)));
                assert_eq!(t.code(n), if there { 0 } else { ABSENT_ROW }, "{ctx}");
            }
            4 => {
                let n = t.ask(remove(row));
                assert_eq!(t.code(n), 0, "{ctx}");
                m.rows.remove(row);
            }
            5 => {
                let ttl = ttl.max(10);
                let n = t.ask(touch(row, ttl));
                let want = match (m.now, there) {
                    (None, _) => RETRY,
                    (Some(_), false) => ABSENT_ROW,
                    (Some(now), true) => {
                        m.rows.insert(row.to_string(), now + ttl);
                        0
                    }
                };
                assert_eq!(t.code(n), want, "{ctx}");
            }
            6 => {
                let n = t.ask(set(row, &[], obj(&[("e", Value::Int(1))])).guard(G::Expired));
                let want = match (there, end, m.now) {
                    (false, _, _) => 0,
                    (true, 0, _) => CONFLICT,
                    (true, _, None) => RETRY,
                    (true, e, Some(now)) if e < now => 0,
                    _ => CONFLICT,
                };
                assert_eq!(t.code(n), want, "{ctx}");
                if want == 0 {
                    m.rows.insert(row.to_string(), 0);
                }
            }
            7 | 8 => {
                clock += r.below(30);
                let data = t.seal(clock);
                m.now = Some(clock);
                let mut want: BTreeSet<Vec<u8>> = BTreeSet::new();
                m.rows.retain(|k, e| {
                    let goes = *e != 0 && *e < clock;
                    if goes {
                        want.insert(key(k));
                    }
                    !goes
                });
                let recs = data.as_deref().map(records).unwrap_or_default();
                let gone: BTreeSet<Vec<u8>> =
                    recs.iter().filter(|x| x.reason.is_some()).map(|x| x.key.clone()).collect();
                assert_eq!(gone, want, "{ctx}: the expiries at {clock}");
                for x in recs.iter().filter(|x| x.reason.is_some()) {
                    assert_eq!((x.stream, x.number, x.floor), (0, x.seq, x.seq), "{ctx}");
                }
                if let Some(d) = data {
                    t.sealed.last_mut().unwrap().2 = d;
                }
                let lag = usize::try_from(r.below(3)).unwrap();
                while t.sealed.len() > lag {
                    let recs = records(&t.sealed[0].2);
                    fold(&mut log, &recs);
                    t.apply(1);
                }
                check(&t, &m, &log, &ctx);
            }
            _ => {
                if r.below(4) == 0 {
                    // A loss and a gain, with up to two batches sealed and
                    // not yet applied, which the new leader folds as its
                    // tail.
                    clock += 1;
                    t.seal(clock);
                    m.rows.retain(|_, e| *e == 0 || *e >= clock);
                    let lag = usize::try_from(r.below(3)).unwrap();
                    while t.sealed.len() > lag {
                        fold(&mut log, &records(&t.sealed[0].2));
                        t.apply(1);
                    }
                    t.switch();
                    m.now = None;
                    check(&t, &m, &log, &ctx);
                }
            }
        }
    }
}

/// L13's check: both copies' applied rows and ends are the log's fold, and
/// the leader's ends at the log end are the model's.
fn check(t: &T, m: &Model, log: &BTreeMap<Vec<u8>, (Vec<u8>, u64)>, ctx: &str) {
    let rows: BTreeMap<Vec<u8>, Vec<u8>> = log.iter().map(|(k, v)| (k.clone(), v.0.clone())).collect();
    let ends: BTreeMap<Vec<u8>, u64> = log.iter().filter(|(_, v)| v.1 != 0).map(|(k, v)| (k.clone(), v.1)).collect();
    for i in 0..2 {
        assert_eq!(t.rows(i), rows, "{ctx}: copy {i}'s rows");
        assert_eq!(t.applied_ends(i), ends, "{ctx}: copy {i}'s applied ends");
    }
    for (row, &end) in &m.rows {
        assert_eq!(t.end_at_end(row), end, "{ctx}: {row}'s end at the log end");
    }
}

/// L14: a group whose rows have no end holds no table byte.
#[test]
fn l14_rows_with_no_end_hold_no_table_byte() {
    let mut t = T::new();
    t.seal(1_000);
    for round in 0..5u64 {
        let asks: Vec<A> = (0..100u64).map(|i| set(&format!("r{i}"), &[], Value::Int(1))).collect();
        t.asks(&asks);
        t.ask(set("r1", &["b"], Value::Int(2)));
        t.ask(remove("r2"));
        t.through(1_000 + round);
    }
    for i in 0..2 {
        let (_, pairs, entries, live) = t.g[i].expiry();
        assert_eq!((pairs, entries, live), (0, 0, 0), "copy {i}");
    }
}

/// Runs `tests` in a copy of this binary with `id` switched off: each must
/// fail.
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
fn writer_time_4_switched_off_bites() {
    bites("writer-time.4", &["l2_a_row_goes_at_the_first_seal_past_its_end"]);
}

#[cfg(feature = "switch")]
#[test]
fn writer_time_5_switched_off_bites() {
    bites("writer-time.5", &["l2_a_row_goes_at_the_first_seal_past_its_end"]);
}

#[cfg(feature = "switch")]
#[test]
fn judged_writes_5_switched_off_bites() {
    bites("judged-writes.5", &["l8_touch"]);
}

#[cfg(feature = "switch")]
#[test]
fn field_records_2_switched_off_bites() {
    bites("field-records.2", &["l10_a_ttl_on_a_field_is_refused"]);
}

#[cfg(feature = "switch")]
#[test]
fn judged_writes_1_switched_off_bites_the_expired_guard() {
    bites("judged-writes.1", &["l9_the_expired_guard"]);
}

#[cfg(feature = "switch")]
#[test]
fn writer_judging_8_switched_off_bites() {
    bites("writer-judging.8", &["l8_touch"]);
}
