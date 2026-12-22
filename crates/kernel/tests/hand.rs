//! Hand-ins (DESIGN 2.4, 2.5, 2.7; the leader-path page's E3, E5, E6 and
//! E9), as step D2 builds them, through the door:
//!
//! - a handed-in write: judged by the judge's own code, logged in the slot
//!   leader's stream, numbered by the slot's sequence with its floor that
//!   number, byte for byte what `wire` writes; answered with the call's
//!   token, and named in the effects with its number in the run;
//! - only the guard it carries: a stale one is `conflict`, the log end's
//!   is taken, and a refusal is a first send's, which logs nothing;
//! - a write to another slot takes that slot's sequence and stream;
//! - the end: the call's answer with its value once every record of the
//!   run has committed, at once when all have; a refusal's code, one
//!   SHAPES 11.7 names, sent as the hand-in gave it, with its reason,
//!   and with changes only after `threw` (the reader of the bytes holds
//!   both, and the kernel reads nothing into the code); two ends on one
//!   entry in the order taken;
//! - a hand-in after the end is the run's, and a second end takes the
//!   first one's place;
//! - an end for a call no take has handed up, and a commit that answers a
//!   call while a newer one waits for its take: each call not yet handed
//!   up that still runs goes up, once, and no other;
//! - a late hand-in: dropped, each change `unknown` at once, on a copy
//!   that leads and on one that leads in no term;
//! - a drop and a loss: a handed-in write's answer and a call whose newest
//!   record went are `unknown`; an end that waits on an entry appended
//!   waits through a drop, for that entry's commit and no earlier one;
//! - a gain folds a record of the slot leader's stream;
//! - the caller's faults, each a panic that names it before anything
//!   changes: bytes that do not read, group "none", another group or
//!   resource, a number not above the run's last, and two running calls
//!   with one link and one ask number;
//! - with the `tally` feature, the judgements, and the room of the values
//!   kept for ends that wait, which is used again;
//! - Q4 (spec/SURFACE.md 5.11): a handed-in change's `equals` guard, and
//!   (since its review) in a hand-in taken whole, where it reads the
//!   changes before it and one that fails puts the whole back;
//! - B7 (spec/SURFACE.md 5.8): a hand-in taken whole (`writer-judging.6`),
//!   all or none, never split, and that id switched off in a copy of this
//!   binary turning it red; each of its changes answered `unknown` at a
//!   drop, a loss and when it is late, but only the refused change of one
//!   put back (since the batches' review).

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::judge::{CROSS_PARTITION, FORBIDDEN, LEFT_OUT, TOO_LARGE};
use kernel::{Answer, CallAsk, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_op_write, put_ask_write, Guard};
use wire::batch::read;
use wire::change::{put_steps, Step, Type};
use wire::hand::{put_hand_in, put_number, put_whole_hand_in, Head, Outcome};
use wire::record::{put_change_record, put_outcome_record, Body, Numbers, Outcome as RecordOutcome};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's codes a hand-in's tests meet.
const ABSENT_ROW: u8 = 15;
const CONFLICT: u8 = 50;
const UNKNOWN: u8 = 91;
const MOVED: u8 = 141;
const GAP: u8 = 144;

/// Set in a copy of this binary: the id it names is switched off (B7).
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_HAND_OFF";

/// The partition every test's rows are in, and one in the other slot.
const P: &str = "p";

fn other_partition() -> &'static str {
    let p = slot_of(P.as_bytes(), 1);
    ["q", "r", "s", "t", "u"]
        .into_iter()
        .find(|q| slot_of(q.as_bytes(), 1) != p)
        .expect("a partition of the other slot")
}

/// The partition a test's call on `row` goes to: one of its own, in
/// `part`'s slot. While a call of a stream to a partition runs, a later
/// ask of that stream to that partition is refused `retry`
/// (`stream-numbers.16`), and every call and plain write here is in
/// stream 1. So each call gets a partition no other ask of its test
/// names; it shares `part`'s slot, so the stream's numbers and the slot's
/// sequences are what they would be on `part`.
fn call_part(part: &str, row: &str) -> String {
    let slot = slot_of(part.as_bytes(), 1);
    (0u32..)
        .map(|n| format!("{row}@{n}"))
        .find(|own| slot_of(own.as_bytes(), 1) == slot)
        .expect("some partition falls in each slot")
}

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

/// One change of a hand-in: its number in the run and its write, on the
/// row `[part, row]`.
#[derive(Clone, Copy, Debug)]
struct W {
    number: u64,
    part: &'static str,
    row: &'static str,
    field: Option<&'static str>,
    /// The int set; none for a remove.
    value: Option<i32>,
    guard: Option<u64>,
    /// An `equals` guard of this int, in place of the version guard
    /// (spec/SURFACE.md 5.11).
    equals: Option<i32>,
    /// An add of the int (since slice 4's A2).
    add: bool,
    /// When above 0, the value set is bytes of this length.
    size: usize,
    /// A merge of an object of these keys and ints (since the merges'
    /// step, spec/SURFACE.md 5.9), in place of the value.
    merge: Option<&'static [(&'static str, i32)]>,
}

fn set(number: u64, row: &'static str, value: i32) -> W {
    W {
        number,
        part: P,
        row,
        field: None,
        value: Some(value),
        guard: None,
        equals: None,
        add: false,
        size: 0,
        merge: None,
    }
}

fn merge(number: u64, row: &'static str, fields: &'static [(&'static str, i32)]) -> W {
    W { merge: Some(fields), ..set(number, row, 0) }
}

fn object(fields: &[(&str, i32)]) -> Value {
    Value::Object(fields.iter().map(|(k, n)| (k.to_string(), Value::Int(*n))).collect())
}

fn remove(number: u64, row: &'static str) -> W {
    W { value: None, ..set(number, row, 0) }
}

impl W {
    fn field(self, name: &'static str) -> W {
        W { field: Some(name), ..self }
    }
    fn guard(self, seq: u64) -> W {
        W { guard: Some(seq), ..self }
    }
    fn equals(self, n: i32) -> W {
        W { equals: Some(n), ..self }
    }
    fn part(self, part: &'static str) -> W {
        W { part, ..self }
    }
    fn add(self) -> W {
        W { add: true, ..self }
    }
    fn size(self, size: usize) -> W {
        W { size, ..self }
    }
}

/// How a hand-in's turn ended.
#[derive(Clone, Debug)]
enum End {
    Goes,
    Ended(Value),
    Refused(u8, Value),
}

/// One change's write, as an ask holds one (SHAPES 7.5 fields 14 and 15).
fn put_write(out: &mut Vec<u8>, w: &W) {
    let value = w.value.map(|n| if w.size > 0 { bytes(&Value::Bytes(vec![7; w.size])) } else { bytes(&Value::Int(n)) });
    let ty = if w.value.is_some() { Type::Update } else { Type::Remove };
    let path: Vec<Step<'_>> = w.field.iter().map(|f| Step::Text(f)).collect();
    let equal = w.equals.map(|n| bytes(&Value::Int(n)));
    let guard = match (&equal, w.guard) {
        (Some(operand), _) => Guard::Equals(operand),
        (None, seq) => seq.map_or(Guard::None, |seq| Guard::Version(v(seq))),
    };
    let rows = [Step::Text(w.part), Step::Text(w.row)];
    if let Some(fields) = w.merge {
        return put_ask_op_write(out, false, &rows, &path, &bytes(&object(fields)), guard, wire::op::Op::Merge);
    }
    match (w.add, &value) {
        (true, Some(n)) => put_ask_op_write(out, false, &rows, &path, n, guard, wire::op::Op::Add),
        _ => put_ask_write(out, ty, &rows, &path, None, value.as_deref(), guard),
    }
}

/// The record a handed-in write leaves, as `wire` writes it: the slot's
/// sequence `seq`, in the slot leader's stream, numbered `seq`, its floor
/// `seq`.
fn own_record(w: &W, seq: u64) -> Vec<u8> {
    let mut ask = Vec::new();
    put_write(&mut ask, w);
    let mut keys = Keys::new();
    let write = Reader::new(&ask).ask_write(&mut keys).expect("a test's write reads strictly");
    let mut out = Vec::new();
    put_change_record(&mut out, seq, &Numbers { stream: 0, number: seq, floor: seq }, &write.change);
    out
}

/// A row key's bytes, as SHAPES 5.1 writes one list.
fn key(part: &str, row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(part), Step::Text(row)]);
    out
}

/// A hand-in's bytes (SHAPES 10.2) for `opts`' group.
fn hand_bytes(opts: &GroupOpts, call: (u32, u64), end: &End, ws: &[W]) -> Vec<u8> {
    hand_bytes_as(opts, call, end, ws, false)
}

/// A hand-in's bytes, taken whole when `whole` (field 3's bit 7, with 0
/// checks).
fn hand_bytes_as(opts: &GroupOpts, call: (u32, u64), end: &End, ws: &[W], whole: bool) -> Vec<u8> {
    let head = Head { resource: opts.resource, group: opts.group, link: call.0, ask: call.1 };
    let value = match end {
        End::Goes => Vec::new(),
        End::Ended(v) | End::Refused(_, v) => bytes(v),
    };
    let outcome = match end {
        End::Goes => Outcome::Goes,
        End::Ended(_) => Outcome::Ended(&value),
        End::Refused(code, _) => Outcome::Refused { code: *code, reason: &value },
    };
    let mut out = Vec::new();
    let count = u64::try_from(ws.len()).unwrap();
    if whole {
        put_whole_hand_in(&mut out, &head, outcome, count);
    } else {
        put_hand_in(&mut out, &head, outcome, count);
    }
    for w in ws {
        put_number(&mut out, w.number);
        put_write(&mut out, w);
    }
    out
}

/// An answer, as a test reads it: the link and the ask number of its
/// reply token, its copy, its code, its version's sequence and its
/// current's.
type Said = (u32, u64, u64, u8, Option<u64>, Option<u64>);

fn said(a: &Answer) -> Said {
    (a.reply.link, a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()))
}

/// A call's token in these tests: its link and its ask number.
type Call = (u32, u64);

/// A stream at the log end: its mark, and each number it keeps an answer
/// for, with the answer's code and version.
type StreamEnd = (u64, Vec<(u64, u8, Option<Version>)>);

/// Done at the version of sequence `seq`, to a handed-in write of `call`.
fn done(call: Call, seq: u64) -> Said {
    (call.0, call.1, 0, 0, Some(seq), None)
}

/// A refusal by `code`, to a handed-in write of `call` or to `call`
/// itself.
fn refused(call: Call, code: u8) -> Said {
    (call.0, call.1, 0, code, None, None)
}

/// One group on one copy, and every entry it appended.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    term: Option<u64>,
    log: Vec<(u64, u64, Vec<u8>)>,
    /// The next number of stream 1, the stream every call here is in.
    next: u64,
}

impl T {
    fn follower() -> T {
        let t = T { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), term: None, log: Vec::new(), next: 1 };
        // In the copy of this binary that a bite runs, with one id off.
        #[cfg(feature = "switch")]
        if let Some(id) = std::env::var_os(OFF) {
            rule::switch_off(id.to_str().unwrap());
        }
        t
    }

    /// A new copy that leads in `term`, with nothing to fold.
    fn new(term: u64) -> T {
        let mut t = T::follower();
        t.gain(term, &[]);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// A call on the row `row`, in a partition of its own in `part`'s
    /// slot, in stream 1 with its next number and `reply` as its token:
    /// the answers at once.
    fn call_with(&mut self, reply: Reply, part: &'static str, row: &'static str) -> Vec<Said> {
        let number = self.next;
        self.next += 1;
        self.call_in(1, number, reply, part, row)
    }

    /// A call on the row `row`, in a partition of the call's own in
    /// `part`'s slot ([`call_part`]), in `stream` with `number` and the
    /// number before it, and `reply` as its token: the answers at once.
    fn call_in(&mut self, stream: u64, number: u64, reply: Reply, part: &'static str, row: &'static str) -> Vec<Said> {
        let part = call_part(part, row);
        let mut rows = Vec::new();
        put_steps(&mut rows, &[Step::Text(&part), Step::Text(row)]);
        let rows = Reader::new(&rows).steps().expect("a test's row key reads strictly");
        let ask = CallAsk { reply, stream, number, floor: 0, copy: 2, before: number - 1, rows };
        self.step(Input::Call(ask));
        self.now()
    }

    /// A call on the row `row` taken, in a partition of its own in
    /// `part`'s slot, on link `link`: its token's link and ask number. The ask number is the call's number in stream
    /// 1, so two calls here never share both.
    fn call_on(&mut self, link: u32, part: &'static str, row: &'static str) -> Call {
        let ask = self.next;
        let said = self.call_with(Reply { link, tag: 4, ask, session: 9 }, part, row);
        assert!(said.is_empty(), "the call is taken, and its take answers nothing");
        (link, ask)
    }

    /// A plain write through the door: a whole-row set of 7 on `["p",
    /// row]`, in stream 1 with its next number, on link 1. Its number, and
    /// the answers at once.
    fn plain(&mut self, row: &'static str) -> (u64, Vec<Said>) {
        let number = self.next;
        self.next += 1;
        (number, self.outside(1, number, number - 1, number, row))
    }

    /// A write from outside, through the door's asks: a whole-row set of 7
    /// on `["p", row]`, in `stream` with `number` and the number before
    /// `before`, on link 1 with the ask number `ask`. The answers at once.
    fn outside(&mut self, stream: u64, number: u64, before: u64, ask: u64, row: &'static str) -> Vec<Said> {
        let value = bytes(&Value::Int(7));
        let mut item = Vec::new();
        put_ask_write(&mut item, Type::Update, &[Step::Text(P), Step::Text(row)], &[], None, Some(&value), Guard::None);
        let mut keys = Keys::new();
        let write = Reader::new(&item).ask_write(&mut keys).expect("a test's write reads strictly");
        let parts = wire::ask::AskParts {
            stream,
            number,
            floor: 0,
            copy: 0,
            before,
            count: 1,
            item: wire::ask::Item::Write(write),
        };
        let reply = Reply { link: 1, tag: 4, ask, session: 9 };
        self.step(Input::Asks(&[kernel::Ask { reply, parts }]));
        self.now()
    }

    fn call(&mut self, row: &'static str) -> Call {
        self.call_on(3, P, row)
    }

    /// A call taken, its take record sealed, appended, committed and
    /// applied, and the call handed up.
    fn running(&mut self, row: &'static str) -> Call {
        let call = self.call(row);
        self.through();
        assert_eq!(self.take(), [call], "the call goes up");
        call
    }

    /// One hand-in of `call` through the door: the answers at once.
    fn hand(&mut self, call: Call, end: End, ws: &[W]) -> Vec<Said> {
        let bytes = hand_bytes(&OPTS, call, &end, ws);
        self.step(Input::HandIn(&bytes));
        self.now()
    }

    /// One hand-in of `call` taken whole: the answers at once.
    fn whole(&mut self, call: Call, end: End, ws: &[W]) -> Vec<Said> {
        let bytes = hand_bytes_as(&OPTS, call, &end, ws, true);
        self.step(Input::HandIn(&bytes));
        self.now()
    }

    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// Which of the last step's answers are handed-in writes': each one's
    /// place and its number in the run.
    fn hands(&self) -> Vec<(u32, u64)> {
        self.fx.hands.iter().map(|h| (h.answer, h.number)).collect()
    }

    /// Which of the last step's answers are calls' at their end: each
    /// one's place and its value's bytes.
    fn ends(&self) -> Vec<(u32, Vec<u8>)> {
        let value = |e: &kernel::CallEnd| {
            let (at, len) = (usize::try_from(e.value.at).unwrap(), usize::try_from(e.value.len).unwrap());
            self.fx.results[at..at + len].to_vec()
        };
        self.fx.ends.iter().map(|e| (e.answer, value(e))).collect()
    }

    /// What the last step judged, when the tally is built: the verdict,
    /// the sequence it was stamped with, and the mark.
    #[cfg(feature = "tally")]
    fn judged(&self) -> Vec<(kernel::Verdict, Option<u64>, u64)> {
        self.fx.judged.iter().map(|j| (j.verdict, j.stamped.map(|v| v.seq()), j.mark)).collect()
    }

    /// Every answer waiting on the tail, each with its number in the run
    /// when it is a handed-in write's, else 0.
    fn waiting(&self) -> Vec<(Said, u64)> {
        let mut out = Vec::new();
        self.g.waiting_hands(&mut |a, hand| out.push((said(&a), hand)));
        out
    }

    /// The open batch sealed: its bytes, or none when it held no record.
    fn seal(&mut self) -> Vec<u8> {
        self.step(Input::Seal { clock: 50 });
        core::mem::take(&mut self.fx.batch)
    }

    /// The open batch sealed and appended as the next entry: its index.
    fn seal_append(&mut self) -> u64 {
        let data = self.seal();
        assert!(!data.is_empty(), "a test seals a batch that holds records");
        let index = self.log.last().map_or(1, |e| e.0 + 1);
        let term = self.term.expect("a copy that appends leads");
        self.step(Input::Appended { index, term });
        self.log.push((index, term, data));
        index
    }

    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.step(Input::Committed { index });
        self.now()
    }

    fn apply(&mut self, index: u64) {
        let (i, term, data) = self.log.iter().find(|e| e.0 == index).expect("an entry the test holds").clone();
        self.step(Input::Apply(Entry { index: i, term, data: &data }));
    }

    /// The open batch sealed, appended, committed and applied: the answers
    /// its commit sent.
    fn through(&mut self) -> Vec<Said> {
        let index = self.seal_append();
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    fn gain(&mut self, term: u64, tail: &[(u64, u64, Vec<u8>)]) {
        let tail: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Gained { term, tail: &tail }, &mut self.fx);
        self.term = Some(term);
    }

    fn lose(&mut self) -> Vec<Said> {
        self.step(Input::Lost);
        self.term = None;
        self.now()
    }

    /// Raft dropped the batch just sealed, a transfer naming `target`.
    fn drop_batch(&mut self, target: u32) -> Vec<(Said, Option<u32>)> {
        let applied = self.g.applied();
        let tail: Vec<Entry<'_>> =
            self.log.iter().filter(|e| e.0 > applied).map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target: Some(target), tail: &tail }, &mut self.fx);
        self.fx.answers.iter().map(|a| (said(a), a.server)).collect()
    }

    /// A take: the calls it hands up.
    fn take(&mut self) -> Vec<Call> {
        self.step(Input::Take);
        self.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect()
    }

    /// The mark of `stream` in the slot of partition `part` at the log
    /// end, and the numbers it keeps an answer for, each with its code
    /// and its version.
    fn end_of(&self, part: &str, stream: u64) -> StreamEnd {
        let slot = u32::from(slot_of(part.as_bytes(), 1));
        let (mut mark, mut kept) = (0, Vec::new());
        self.g.log_end(&self.c, &mut |e| match e {
            EndItem::Mark { slot: s, stream: st, mark: m } if s == slot && st == stream => mark = m,
            EndItem::Kept { slot: s, stream: st, number, code, version, .. } if s == slot && st == stream => {
                kept.push((number, code, version));
            }
            _ => {}
        });
        kept.sort_unstable();
        (mark, kept)
    }

    /// The whole log end as a set, each fact as its debug text.
    fn whole_end(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("{e:?}")));
        out.sort_unstable();
        out
    }

    /// The applied tables, as a set.
    fn table(&self) -> Vec<TableItem> {
        let mut out = Vec::new();
        self.g.table(&mut |t| out.push(t));
        out.sort_unstable();
        out
    }

    /// The applied rows, as a set: each key's bytes, its version's
    /// sequence and its value's bytes.
    fn rows(&self) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, val| out.push((k.to_vec(), v.seq(), val.to_vec())));
        out.sort();
        out
    }
}

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

/// Each record of a sealed batch: its sequence, its stream, number and
/// floor, and whether it holds a change.
fn records(data: &[u8]) -> Vec<(u64, u64, u64, u64, bool)> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).expect("a sealed batch reads strictly");
    batch
        .records()
        .map(|r| match r.body {
            Body::Change { numbers: n, .. } => (r.seq, n.stream, n.number, n.floor, true),
            Body::Outcome { numbers: n, .. } => (r.seq, n.stream, n.number, n.floor, false),
            other => panic!("a record no test here makes: {other:?}"),
        })
        .collect()
}

/// Each record's bytes of a sealed batch.
fn record_bytes(data: &[u8]) -> Vec<Vec<u8>> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).expect("a sealed batch reads strictly");
    batch.records().map(|r| r.bytes.to_vec()).collect()
}

/// The answer of `call` itself by `code`: its token's two numbers and the
/// copy number every call here is taken with.
fn ended(call: Call, code: u8) -> Said {
    (call.0, call.1, 2, code, None, None)
}

#[test]
fn a_handed_in_write_is_logged_in_the_slot_leaders_stream_and_answered_with_the_calls_token() {
    let mut t = T::new(2);
    let c = t.running("y");
    // Four changes numbered 1, 2, 4 and 5: a set, a field write to a row
    // not there, a set with a stale guard, and a set with the log end's.
    let ws = [set(1, "a", 1), set(2, "b", 1).field("f"), set(4, "a", 2).guard(1), set(5, "a", 3).guard(2)];
    assert!(t.hand(c, End::Goes, &ws).is_empty(), "each answer waits for the open batch");
    assert!(t.hands().is_empty() && t.ends().is_empty());
    #[cfg(feature = "tally")]
    {
        use kernel::Verdict::{Conflict, Refused, Taken};
        let want = [
            (Taken(v(2)), Some(2), 2),
            (Refused(ABSENT_ROW), None, 2),
            (Conflict(v(2)), None, 2),
            (Taken(v(3)), Some(3), 3),
        ];
        assert_eq!(t.judged(), want, "the guard is tested at the log end, and a refusal stamps nothing");
    }
    let conflict = (c.0, c.1, 0, CONFLICT, None, Some(2));
    let want = [(done(c, 2), 1), (refused(c, ABSENT_ROW), 2), (conflict, 4), (done(c, 3), 5)];
    assert_eq!(t.waiting(), want, "in the order judged, each with its number in the run");
    // The slot leader's stream at the log end: its mark is the last
    // record's number, and the floor let the answer below it go.
    assert_eq!(t.end_of(P, 0), (3, vec![(3, 0, Some(v(3)))]));
    // Two records, byte for byte what wire writes: the stream 0, the
    // number the slot's sequence, the floor that number.
    let data = t.seal();
    assert_eq!(record_bytes(&data), [own_record(&ws[0], 2), own_record(&ws[3], 3)]);
    assert_eq!(records(&data), [(2, 0, 2, 2, true), (3, 0, 3, 3, true)]);
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 2, term });
    t.log.push((2, term, data));
    assert_eq!(t.waiting(), want, "an append sends nothing");
    // The commit sends the four in the order judged, with the call's
    // token and copy 0, and names each as a handed-in write's.
    let sent = t.commit(2);
    assert_eq!(sent, want.map(|w| w.0));
    assert!(t.fx.answers.iter().all(|a| a.reply == Reply { link: 3, tag: 4, ask: 1, session: 9 } && !a.skipped));
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 4), (3, 5)]);
    assert!(t.ends().is_empty(), "the handler goes on: no call is answered");
    assert!(t.waiting().is_empty());
    // The apply writes the row, from rows here and from bytes on a copy
    // that follows, and the two agree.
    t.apply(2);
    assert_eq!(t.rows(), [(key(P, "a"), 3, bytes(&Value::Int(3)))]);
    let mut f = T::follower();
    f.log = t.log.clone();
    f.apply(1);
    f.apply(2);
    assert_eq!(f.rows(), t.rows());
    assert_eq!(f.table(), t.table());
    // The call still runs: a loss answers it `unknown`.
    assert_eq!(t.lose(), [ended(c, UNKNOWN)]);
}

/// V9 (spec/SURFACE.md 5.6): a handed-in op's answer carries its result
/// at the commit, as a handed-in write's numbered in its run; its record
/// is a plain set of the result, so a copy that follows applies the same
/// row. A field op on a row not there is `absent-row`.
#[test]
fn a_handed_in_ops_answer_carries_its_result() {
    let mut t = T::new(2);
    let c = t.running("y");
    let ws = [set(1, "a", 5), set(2, "a", -2).add(), set(3, "b", 4).field("n").add(), set(4, "a", 10).add()];
    assert!(t.hand(c, End::Goes, &ws).is_empty(), "each answer waits for the open batch");
    let index = t.seal_append();
    let sent = t.commit(index);
    assert_eq!(sent, [done(c, 2), done(c, 3), refused(c, ABSENT_ROW), done(c, 4)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3), (3, 4)]);
    assert_eq!(t.ends(), [(1, bytes(&Value::Int(3))), (3, bytes(&Value::Int(13)))], "each op's result");
    t.apply(index);
    assert_eq!(t.rows(), [(key(P, "a"), 4, bytes(&Value::Int(13)))]);
    let mut f = T::follower();
    f.log = t.log.clone();
    f.apply(1);
    f.apply(index);
    assert_eq!(f.rows(), t.rows(), "a copy that follows applies the plain sets");
}

/// A handed-in merge (spec/SURFACE.md 5.9, what changed, items 1 and 5):
/// on a row not there, the whole row; on an object, a field set a key, all
/// numbered by the slot's next sequence, its first record's, and answered
/// once, on its last record, with no value. As a whole hand-in's change it
/// is not built: left out, and nothing of the hand-in is logged.
#[test]
fn a_handed_in_merge_is_a_field_record_a_key_numbered_by_its_first() {
    let mut t = T::new(2);
    let c = t.running("y");
    let ws = [merge(1, "a", &[("x", 1)]), merge(2, "a", &[("y", 2), ("x", 3)]), set(3, "b", 4)];
    assert!(t.hand(c, End::Goes, &ws).is_empty(), "each answer waits for the open batch");
    let index = t.seal_append();
    let data = t.log.last().unwrap().2.clone();
    assert_eq!(
        records(&data),
        [(2, 0, 2, 2, true), (3, 0, 3, 3, true), (4, 0, 3, 3, true), (5, 0, 5, 5, true)],
        "the call's take is 1; the merge's two records carry its one number"
    );
    assert_eq!(t.commit(index), [done(c, 2), done(c, 4), done(c, 5)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)]);
    assert!(t.ends().is_empty(), "a merge's answer carries no value");
    t.apply(index);
    assert_eq!(t.rows()[0], (key(P, "a"), 4, bytes(&object(&[("x", 3), ("y", 2)]))));
    // Taken whole, a merge is left out, and the hand-in with it: only that
    // change is answered.
    let ws = [set(4, "c", 1), merge(5, "a", &[("z", 1)])];
    assert_eq!(t.whole(c, End::Goes, &ws), [refused(c, LEFT_OUT)]);
    assert_eq!(t.hands(), [(0, 5)]);
    assert!(t.seal().is_empty(), "nothing is logged");
    // Its records are reckoned a key at a time: a hand-in whose bytes fit
    // what is left of the batch, but whose merge's records do not, waits
    // for the seal, nothing of it judged.
    let keys: Vec<(&'static str, i32)> =
        (0..1000).map(|k| (&*Box::leak(format!("k{k:03}").into_boxed_str()), 1)).collect();
    let keys: &'static [(&'static str, i32)] = Box::leak(keys.into_boxed_slice());
    assert!(t.hand(c, End::Goes, &[set(6, "f", 0).size(1_000_000)]).is_empty());
    let count = t.g.open().1;
    assert!(t.hand(c, End::Goes, &[merge(7, "a", keys)]).is_empty());
    assert_eq!(t.fx.full, Some(0), "it waits for the seal");
    assert_eq!(t.g.open().1, count, "nothing of it is judged");
}

/// Q4 (spec/SURFACE.md 5.11): a handed-in change's `equals` guard is
/// judged at the log end, on a row and on a field, as an ask's is; one
/// that fails is `conflict` with the row's version, and logs nothing; on
/// a row not there the row reads `undefined`, and a field write is
/// `absent-row` first.
#[test]
fn a_handed_in_changes_equals_guard_is_judged_at_the_log_end() {
    let mut t = T::new(2);
    let c = t.running("y");
    let ws = [
        set(1, "a", 1),
        set(2, "a", 2).equals(1),
        set(3, "a", 3).equals(1),
        set(4, "b", 4).field("f").equals(0),
        set(5, "c", 1).equals(0),
        remove(6, "c").equals(1),
    ];
    assert!(t.hand(c, End::Goes, &ws).is_empty(), "each answer waits for the open batch");
    let conflict = |seq| (c.0, c.1, 0, CONFLICT, None, Some(seq));
    let want = [
        (done(c, 2), 1),
        (done(c, 3), 2),
        (conflict(3), 3),
        (refused(c, ABSENT_ROW), 4),
        (conflict(0), 5),
        (conflict(0), 6),
    ];
    assert_eq!(t.waiting(), want, "in the order judged");
    let index = t.seal_append();
    t.commit(index);
    t.apply(index);
    assert_eq!(t.rows(), [(key(P, "a"), 3, bytes(&Value::Int(2)))]);
    let ws = [merge(7, "d", &[("g", 5)]), set(8, "d", 6).field("g").equals(5), set(9, "d", 7).field("g").equals(5)];
    assert!(t.hand(c, End::Goes, &ws).is_empty());
    assert_eq!(t.waiting(), [(done(c, 4), 7), (done(c, 5), 8), (conflict(5), 9)], "a field's");
}

#[test]
fn a_refused_handed_in_write_goes_at_once_when_nothing_waits_and_leaves_no_record() {
    let mut t = T::new(2);
    let c = t.running("y");
    let w = set(1, "b", 1).field("f");
    assert_eq!(t.hand(c, End::Goes, &[w]), [refused(c, ABSENT_ROW)], "a first send's refusal, on a log end committed");
    assert_eq!(t.hands(), [(0, 1)]);
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Refused(ABSENT_ROW), None, 0)]);
    assert!(t.waiting().is_empty());
    assert_eq!(t.end_of(P, 0), (0, vec![]), "the slot leader's stream holds nothing of it");
    assert!(t.seal().is_empty(), "no record");
    // A stale guard on a row never written: `conflict`, with the version
    // the leader holds, at once too.
    let said = t.hand(c, End::Goes, &[set(2, "b", 1).guard(4)]);
    assert_eq!(said, [(c.0, c.1, 0, CONFLICT, None, Some(0))]);
    assert_eq!(t.hands(), [(0, 2)]);
    assert!(t.seal().is_empty());
}

#[test]
fn a_handed_in_write_to_another_slot_takes_that_slots_sequence() {
    let mut t = T::new(2);
    let q = other_partition();
    let c = t.running("y");
    // The call's partition's slot is at sequence 1, the other at 0.
    let ws = [set(1, "a", 1).part(q), set(2, "a", 1)];
    assert!(t.hand(c, End::Goes, &ws).is_empty());
    let data = t.seal();
    assert_eq!(records(&data), [(1, 0, 1, 1, true), (2, 0, 2, 2, true)]);
    assert_eq!(record_bytes(&data), [own_record(&ws[0], 1), own_record(&ws[1], 2)]);
    assert_eq!(t.end_of(q, 0), (1, vec![(1, 0, Some(v(1)))]), "each slot has its own stream 0");
    assert_eq!(t.end_of(P, 0), (2, vec![(2, 0, Some(v(2)))]));
    assert_eq!(t.waiting(), [(done(c, 1), 1), (done(c, 2), 2)]);
}

#[test]
fn a_handed_in_write_for_a_slot_the_log_does_not_hold_open_is_moved_at_once_and_the_run_goes_on() {
    // `slot-table.1`, held without a switch, as an ask's write's
    // (`tests/judge.rs`; DESIGN 2.5 step 0). Of its two slots the group
    // holds only the call's partition's.
    let mine = u32::from(slot_of(P.as_bytes(), 1));
    let mut t = T { g: group(&GroupOpts { held: (mine, 1), ..OPTS }), ..T::follower() };
    t.gain(2, &[]);
    let q = other_partition();
    let c = t.running("y");
    // The second of three changes is for the other slot. It is answered
    // `moved` at once, with the call's token and its number in the run,
    // though the first one's answer waits.
    let ws = [set(1, "a", 1), set(2, "a", 1).part(q), set(3, "b", 2)];
    assert_eq!(t.hand(c, End::Goes, &ws), [refused(c, MOVED)]);
    assert_eq!(t.hands(), [(0, 2)]);
    assert!(t.fx.answers.iter().all(|a| a.server.is_none()), "the group names no server");
    #[cfg(feature = "tally")]
    {
        use kernel::Verdict::{Moved, Taken};
        assert_eq!(t.judged(), [(Taken(v(2)), Some(2), 2), (Moved, None, 0), (Taken(v(3)), Some(3), 3)]);
    }
    // Nothing of the other slot changes, and the two for the slot held
    // are logged as ever.
    let other = format!("slot: {}", 1 - mine);
    let of_other: Vec<String> = t.whole_end().into_iter().filter(|e| e.contains(&other)).collect();
    assert_eq!(of_other, [format!("Seq {{ slot: {}, seq: 0 }}", 1 - mine)], "the other slot's sequence, still 0");
    assert_eq!(t.waiting(), [(done(c, 2), 1), (done(c, 3), 3)]);
    // The run goes on: its end waits for its records and then answers.
    assert!(t.hand(c, End::Ended(Value::Int(9)), &[]).is_empty());
    let data = t.seal();
    assert_eq!(record_bytes(&data), [own_record(&ws[0], 2), own_record(&ws[2], 3)]);
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 2, term });
    assert_eq!(t.commit(2), [done(c, 2), done(c, 3), ended(c, 0)]);
    assert_eq!(t.ends(), [(2, bytes(&Value::Int(9)))]);
}

#[test]
fn a_run_of_numbers_may_skip_and_a_hand_in_with_nothing_says_nothing() {
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.hand(c, End::Goes, &[set(3, "a", 1)]).is_empty());
    assert!(t.hand(c, End::Goes, &[]).is_empty(), "no change and no end");
    #[cfg(feature = "tally")]
    assert!(t.judged().is_empty());
    assert!(t.hand(c, End::Goes, &[set(10, "a", 2), set(12, "a", 3)]).is_empty());
    assert_eq!(t.waiting(), [(done(c, 2), 3), (done(c, 3), 10), (done(c, 4), 12)]);
    assert_eq!(t.through(), [done(c, 2), done(c, 3), done(c, 4)]);
}

#[test]
fn a_remove_of_a_row_not_there_is_logged_and_the_end_waits_for_it() {
    let mut t = T::new(2);
    let c = t.running("y");
    let value = Value::Int(7);
    let w = remove(9, "zz");
    assert!(t.hand(c, End::Ended(value.clone()), &[w]).is_empty(), "the write waits, and so the end");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Nothing(v(0)), Some(2), 2)], "only the write is judged");
    let nothing = (c.0, c.1, 0, 0, Some(0), None);
    assert_eq!(t.waiting(), [(nothing, 9)], "the call's answer is no rest of the tail");
    let data = t.seal();
    // The record with no change, byte for byte, in the stream 0.
    let rows = key(P, "zz");
    let steps = Reader::new(&rows).steps().unwrap();
    let mut rec = Vec::new();
    put_outcome_record(&mut rec, 2, &Numbers { stream: 0, number: 2, floor: 2 }, &steps, RecordOutcome::Nothing);
    assert_eq!(record_bytes(&data), [rec]);
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 2, term });
    t.log.push((2, term, data));
    // The commit: the write's answer, then the call's with its value.
    assert_eq!(t.commit(2), [nothing, ended(c, 0)]);
    assert_eq!(t.hands(), [(0, 9)]);
    assert_eq!(t.ends(), [(1, bytes(&value))]);
    let a = t.fx.answers[1];
    assert_eq!(a.reply, Reply { link: 3, tag: 4, ask: 1, session: 9 }, "the token the call was taken with");
    // The call has left: a loss answers nothing, and no take hands it up.
    assert!(t.take().is_empty());
    assert!(t.lose().is_empty());
}

#[test]
fn an_end_with_every_record_committed_answers_at_once_with_its_value() {
    let mut t = T::new(2);
    let c = t.running("y");
    let value = Value::Text("ok".into());
    assert_eq!(t.hand(c, End::Ended(value.clone()), &[]), [ended(c, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&value))]);
    assert!(t.hands().is_empty());
    #[cfg(feature = "tally")]
    assert!(t.judged().is_empty(), "an end is no judgement");
    assert!(t.seal().is_empty(), "and no record");
    // After a handed-in write committed, the next hand-in's end goes at
    // once too.
    let d = t.running("z");
    assert!(t.hand(d, End::Goes, &[set(1, "a", 1)]).is_empty());
    assert_eq!(t.through(), [done(d, 3)]);
    assert_eq!(t.hand(d, End::Ended(Value::Undefined), &[]), [ended(d, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&Value::Undefined))]);
    assert!(t.lose().is_empty(), "no call runs");
}

#[test]
fn an_end_waits_for_its_runs_newest_record_and_two_ends_leave_in_the_order_taken() {
    let mut t = T::new(2);
    // A's take record is appended and not committed; B's and C's are in
    // the open batch.
    let a = t.call_on(3, P, "a");
    assert_eq!(t.seal_append(), 1);
    let b = t.call_on(4, P, "b");
    let c = t.call_on(5, P, "c");
    assert_eq!(t.take(), [a, b, c]);
    // C ends first, then B, then A: none is answered.
    assert!(t.hand(c, End::Ended(Value::Int(3)), &[]).is_empty());
    assert!(t.hand(b, End::Ended(Value::Int(2)), &[]).is_empty());
    assert!(t.hand(a, End::Ended(Value::Int(1)), &[]).is_empty());
    assert!(t.ends().is_empty());
    assert!(t.waiting().is_empty(), "an end that waits is no rest of the tail");
    assert_eq!(t.seal_append(), 2);
    // The commit of entry 1 reaches A's take record alone.
    assert_eq!(t.commit(1), [ended(a, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&Value::Int(1)))]);
    // The commit of entry 2 answers B and C, in the order taken, each
    // with its own value.
    assert_eq!(t.commit(2), [ended(b, 0), ended(c, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&Value::Int(2))), (1, bytes(&Value::Int(3)))]);
    assert!(t.commit(2).is_empty(), "once");
}

#[test]
fn a_refusal_carries_its_code_as_given_and_its_reason() {
    let mut t = T::new(2);
    let c = t.running("y");
    let reason = Value::Text("boom".into());
    // A throw comes with the changes made before it: they are taken.
    assert!(t.hand(c, End::Refused(56, reason.clone()), &[set(1, "a", 1)]).is_empty());
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 2), ended(c, 56)]);
    assert_eq!(t.hands(), [(0, 1)]);
    assert_eq!(t.ends(), [(1, bytes(&reason))]);
    t.apply(index);
    assert_eq!(t.rows(), [(key(P, "a"), 2, bytes(&Value::Int(1)))], "a throw's write is applied");
    // Another code SHAPES 11.7 names, `rule` (52), with no change, at
    // once: the kernel reads nothing into the code. A code 11.7 does not
    // name never reaches it: the reader of the bytes refuses the hand-in.
    let d = t.running("z");
    assert_eq!(t.hand(d, End::Refused(52, Value::Undefined), &[]), [ended(d, 52)]);
    assert_eq!(t.ends(), [(0, bytes(&Value::Undefined))]);
}

#[test]
fn a_hand_in_after_the_end_is_the_runs_and_a_second_end_takes_the_first_ones_place() {
    let mut t = T::new(2);
    let c = t.call("y");
    assert_eq!(t.take(), [c]);
    assert!(t.hand(c, End::Ended(Value::Int(1)), &[set(1, "a", 1)]).is_empty());
    // The call still waits, so a hand-in that names it is its run's.
    assert!(t.hand(c, End::Goes, &[set(2, "b", 2)]).is_empty());
    assert_eq!(t.waiting(), [(done(c, 2), 1), (done(c, 3), 2)]);
    assert!(t.hand(c, End::Ended(Value::Int(9)), &[]).is_empty());
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 2), done(c, 3), ended(c, 0)], "one answer for the call");
    assert_eq!(t.ends(), [(2, bytes(&Value::Int(9)))], "the second end's value");
    // Answered, the call runs no more: the next hand-in is late.
    assert_eq!(t.hand(c, End::Goes, &[set(3, "a", 3)]), [(c.0, c.1, 0, UNKNOWN, None, None)]);
}

#[test]
fn an_end_before_any_take_leaves_only_the_calls_not_yet_handed_up_to_go_up() {
    // DESIGN 5.2's fixed test of an end before any take. A hand-in may
    // name any running call, one no take has handed up among them.
    let mut t = T::new(2);
    // A's take record has committed and no take has run: its end is
    // answered in that step, with its value, and no take hands it up.
    let a = t.call("a");
    assert!(t.through().is_empty());
    let five = Value::Int(5);
    assert_eq!(t.hand(a, End::Ended(five.clone()), &[]), [ended(a, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&five))]);
    assert!(t.take().is_empty(), "a call answered before any take is not handed up");
    // A call taken after goes up at the next take.
    let b = t.call("b");
    assert_eq!(t.take(), [b]);
    assert!(t.take().is_empty(), "once");
    // Three calls whose take records have committed: B handed up, C and D
    // not. C's end is answered at once, and the take hands up D alone.
    let c = t.call("c");
    let d = t.call("d");
    assert!(t.through().is_empty());
    assert_eq!(t.hand(c, End::Ended(Value::Int(6)), &[]), [ended(c, 0)]);
    assert_eq!(t.take(), [d], "the call not yet handed up that still runs");
    // B, handed up long ago, ends while E waits for its take: E goes up.
    let e = t.call("e");
    assert_eq!(t.hand(b, End::Ended(Value::Int(7)), &[]), [ended(b, 0)]);
    assert_eq!(t.take(), [e]);
    // F's take record is in the open batch, so its end waits. F still
    // runs: the take hands it up, once, and the commit answers it.
    let f = t.call("f");
    assert!(t.hand(f, End::Ended(Value::Int(8)), &[]).is_empty(), "the end waits for the take record");
    assert_eq!(t.take(), [f], "a call whose end waits still runs");
    assert!(t.take().is_empty(), "once");
    let index = t.seal_append();
    assert_eq!(t.commit(index), [ended(f, 0)]);
    assert_eq!(t.ends(), [(0, bytes(&Value::Int(8)))]);
    assert!(t.take().is_empty());
    // D and E run on: a loss answers them alone.
    assert_eq!(t.lose(), [ended(d, UNKNOWN), ended(e, UNKNOWN)]);
}

#[test]
fn a_commit_that_answers_an_ended_call_leaves_a_newer_call_to_go_up() {
    // DESIGN 5.2's fixed test of an end answered at a commit while a
    // newer call waits for its take.
    let mut t = T::new(2);
    let a = t.running("a");
    let five = Value::Int(5);
    assert!(t.hand(a, End::Ended(five.clone()), &[set(1, "x", 1)]).is_empty(), "the end waits for the write's record");
    // B is taken into the same open batch, and no take runs.
    let b = t.call("b");
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(a, 2), ended(a, 0)]);
    assert_eq!(t.ends(), [(1, bytes(&five))]);
    t.apply(index);
    assert_eq!(t.take(), [b], "the newer call still goes up");
    assert!(t.take().is_empty(), "once");
    // The same when no take handed up the call that ended: of two calls
    // taken into one open batch, either ends and waits, the commit
    // answers it, and the take after hands up the other alone. The calls
    // of each round are on rows, and so partitions, of their own: one of
    // the first round still runs in the second.
    for (first, [one, two]) in [(true, ["c", "d"]), (false, ["e", "f"])] {
        let c = t.call(one);
        let d = t.call(two);
        let (gone, stays) = if first { (c, d) } else { (d, c) };
        assert!(t.hand(gone, End::Ended(Value::Int(6)), &[]).is_empty(), "the end waits for the take record");
        assert_eq!(t.through(), [ended(gone, 0)]);
        assert_eq!(t.take(), [stays], "the other call alone");
        assert!(t.take().is_empty(), "once");
    }
    // B and the two calls left run on: a loss answers each, in the order
    // taken.
    assert_eq!(t.lose().len(), 3);
}

#[test]
fn a_hand_in_whose_call_does_not_run_is_dropped_and_each_change_is_unknown_at_once() {
    let mut t = T::new(2);
    // No call was ever taken with this link and ask number.
    let stray = (8, 44);
    let unknown = |call: Call| (call.0, call.1, 0, UNKNOWN, None, None);
    let said = t.hand(stray, End::Ended(Value::Int(1)), &[set(3, "a", 1), set(7, "b", 1)]);
    assert_eq!(said, [unknown(stray), unknown(stray)]);
    assert_eq!(t.hands(), [(0, 3), (1, 7)]);
    assert!(t.ends().is_empty(), "its outcome is not read: no call is answered");
    assert!(t
        .fx
        .answers
        .iter()
        .all(|a| a.reply == Reply { link: 8, tag: 0, ask: 44, session: 0 } && a.server.is_none()));
    #[cfg(feature = "tally")]
    {
        assert_eq!(t.judged(), [(kernel::Verdict::Dropped, None, 0), (kernel::Verdict::Dropped, None, 0)]);
        assert_eq!(t.g.tally().hands_dropped, 2);
    }
    assert!(t.seal().is_empty(), "nothing is logged");
    assert!(t.waiting().is_empty());
    assert_eq!(t.end_of(P, 0), (0, vec![]));
    // A call that ended and was answered.
    let c = t.running("y");
    assert_eq!(t.hand(c, End::Ended(Value::Int(1)), &[]), [ended(c, 0)]);
    assert_eq!(t.hand(c, End::Goes, &[set(1, "a", 1)]), [unknown(c)]);
    assert_eq!(t.hands(), [(0, 1)]);
    // A call taken in a term this copy led in: after the loss, and after
    // the next gain.
    let d = t.running("z");
    assert!(t.hand(d, End::Goes, &[set(1, "a", 1)]).is_empty());
    assert_eq!(t.lose(), [(d.0, d.1, 0, UNKNOWN, None, None), ended(d, UNKNOWN)]);
    assert_eq!(t.hand(d, End::Goes, &[set(2, "a", 2)]), [unknown(d)], "on a copy that leads in no term");
    assert!(t.hand(d, End::Ended(Value::Int(1)), &[]).is_empty(), "an end alone says nothing");
    let tail = t.log.clone();
    t.gain(3, &tail[2..]);
    assert_eq!(t.hand(d, End::Ended(Value::Int(1)), &[set(3, "a", 3)]), [unknown(d)], "in the next term");
    assert!(t.ends().is_empty());
    assert!(t.seal().is_empty());
}

#[test]
fn a_hand_in_on_a_copy_that_never_led_is_dropped() {
    let mut t = T::follower();
    let said = t.hand((3, 1), End::Refused(56, Value::Undefined), &[set(1, "a", 1)]);
    assert_eq!(said, [(3, 1, 0, UNKNOWN, None, None)]);
    assert_eq!(t.hands(), [(0, 1)]);
    assert!(t.ends().is_empty());
    #[cfg(feature = "tally")]
    assert_eq!(t.g.tally().hands_dropped, 1);
}

#[test]
fn a_drop_answers_unknown_for_what_went_and_an_end_on_an_entry_appended_waits_for_its_commit() {
    let mut t = T::new(2);
    let a = t.call_on(3, P, "a");
    let b = t.call_on(4, P, "b");
    let c = t.call_on(5, P, "c");
    assert!(t.through().is_empty());
    assert_eq!(t.take(), [a, b, c]);
    // Entry 2 holds a plain write, appended and not committed.
    let (first, said) = t.plain("m");
    assert!(said.is_empty());
    assert_eq!(t.seal_append(), 2);
    // Entry 3 holds A's write, and A ended: both wait.
    assert!(t.hand(a, End::Ended(Value::Int(1)), &[set(1, "a", 1)]).is_empty());
    assert_eq!(t.seal_append(), 3);
    // The batch that will be dropped: a plain write and B's write.
    let (second, said) = t.plain("n");
    assert!(said.is_empty());
    assert!(t.hand(b, End::Goes, &[set(2, "b", 2)]).is_empty());
    let dropped = t.seal();
    assert_eq!(records(&dropped), [(6, 1, second, 0, true), (7, 0, 7, 7, true)]);
    // C's write is in the open batch behind it.
    assert!(t.hand(c, End::Goes, &[set(3, "c", 3)]).is_empty());
    // The drop, in the order judged: the plain write may go to the
    // target; a handed-in write may not, so it is `unknown`; then each
    // call whose newest record went, in the order taken.
    let plain = |number: u64, code: u8| (1, number, 0, code, None, None);
    let unknown = |call: Call| (call.0, call.1, 0, UNKNOWN, None, None);
    let said = t.drop_batch(2);
    let want = [
        (plain(second, MOVED), Some(2)),
        (unknown(b), None),
        (unknown(c), None),
        (ended(b, UNKNOWN), None),
        (ended(c, UNKNOWN), None),
    ];
    assert_eq!(said, want);
    assert_eq!(t.hands(), [(1, 2), (2, 3)]);
    assert!(t.ends().is_empty());
    // A's write and A's end still wait, on entry 3.
    assert_eq!(t.waiting(), [((1, first, 0, 0, Some(4), None), 0), (done(a, 5), 1)]);
    assert_eq!(t.commit(2), [(1, first, 0, 0, Some(4), None)], "entry 2's commit does not reach A's record");
    assert!(t.ends().is_empty());
    assert_eq!(t.commit(3), [done(a, 5), ended(a, 0)]);
    assert_eq!(t.hands(), [(0, 1)]);
    assert_eq!(t.ends(), [(1, bytes(&Value::Int(1)))]);
    // B left: its next hand-in is late, and no take hands a call up.
    assert_eq!(t.hand(b, End::Ended(Value::Int(2)), &[set(4, "b", 4)]), [unknown(b)]);
    assert!(t.take().is_empty());
    // The slot's sequence and stream 1's mark went back: a new call's
    // take record and its write take the sequences the dropped records
    // had.
    t.next = second;
    let d = t.call_on(6, P, "d");
    assert!(t.hand(d, End::Goes, &[set(1, "d", 4)]).is_empty());
    assert_eq!(records(&t.seal()), [(6, 1, second, 0, false), (7, 0, 7, 7, true)]);
}

#[test]
fn a_refused_handed_in_write_that_waits_is_unknown_at_a_drop_and_never_moved() {
    let mut t = T::new(2);
    let c = t.running("y");
    // The batch that will be dropped holds a plain write. Two handed-in
    // writes are judged after its seal and refused: a field write to a
    // row not there, and a stale guard. Each refusal rests on that batch.
    let (plain, said) = t.plain("m");
    assert!(said.is_empty());
    let dropped = t.seal();
    assert_eq!(records(&dropped), [(2, 1, plain, 0, true)]);
    let ws = [set(1, "b", 1).field("f"), set(2, "b", 1).guard(4)];
    assert!(t.hand(c, End::Goes, &ws).is_empty(), "a refusal waits for the log end it was judged on");
    let conflict = (c.0, c.1, 0, CONFLICT, None, Some(0));
    let waits = [((1, plain, 0, 0, Some(2), None), 0), (refused(c, ABSENT_ROW), 1), (conflict, 2)];
    assert_eq!(t.waiting(), waits);
    assert!(t.seal().is_empty(), "a refusal logs no record");
    // The drop: the plain write may go to the target. A handed-in write
    // may not, refused or taken: its handler runs here, so it is
    // `unknown`, with no server.
    let unknown = (c.0, c.1, 0, UNKNOWN, None, None);
    let said = t.drop_batch(2);
    assert_eq!(said, [((1, plain, 0, MOVED, None, None), Some(2)), (unknown, None), (unknown, None)]);
    assert_eq!(t.hands(), [(1, 1), (2, 2)]);
    assert!(t.waiting().is_empty());
    // The call's newest record is its take record, which committed: it
    // still runs, and a loss answers it.
    assert_eq!(t.lose(), [ended(c, UNKNOWN)]);
}

#[test]
fn an_ended_call_whose_newest_record_is_dropped_is_unknown_and_gets_no_value() {
    let mut t = T::new(2);
    let c = t.running("y");
    let d = t.running("z");
    // C's write is in the batch that will be dropped, D's in the open
    // batch behind it, and both handlers have ended: each end waits for
    // its write's record.
    assert!(t.hand(c, End::Ended(Value::Int(1)), &[set(1, "a", 1)]).is_empty());
    assert!(!t.seal().is_empty());
    assert!(t.hand(d, End::Ended(Value::Int(2)), &[set(1, "b", 2)]).is_empty());
    // The drop: each write is `unknown`, then each call, in the order
    // taken. An ended call is `unknown` like any other, with no value.
    let unknown = |call: Call| (call.0, call.1, 0, UNKNOWN, None, None);
    let said = t.drop_batch(2);
    let want = [(unknown(c), None), (unknown(d), None), (ended(c, UNKNOWN), None), (ended(d, UNKNOWN), None)];
    assert_eq!(said, want);
    assert_eq!(t.hands(), [(0, 1), (1, 1)]);
    assert!(t.ends().is_empty(), "`unknown` has no value");
    // Both left: no take hands one up, a hand-in of either is late, and a
    // loss answers nothing.
    assert!(t.take().is_empty());
    assert_eq!(t.hand(c, End::Goes, &[set(2, "a", 2)]), [unknown(c)]);
    assert_eq!(t.hand(d, End::Ended(Value::Int(3)), &[set(2, "b", 3)]), [unknown(d)]);
    assert!(t.ends().is_empty());
    assert!(t.lose().is_empty());
}

#[test]
fn a_loss_answers_unknown_for_each_handed_in_write_that_waits_then_for_each_call() {
    let mut t = T::new(2);
    let a = t.running("a");
    // A's first write is appended and not committed; its second is in the
    // open batch, with B's take record. B ended, and waits.
    assert!(t.hand(a, End::Goes, &[set(1, "a", 1)]).is_empty());
    assert_eq!(t.seal_append(), 2);
    assert!(t.hand(a, End::Goes, &[set(2, "a", 2)]).is_empty());
    let b = t.call_on(4, P, "b");
    assert_eq!(t.take(), [b]);
    assert!(t.hand(b, End::Ended(Value::Int(5)), &[]).is_empty());
    let unknown = |call: Call| (call.0, call.1, 0, UNKNOWN, None, None);
    assert_eq!(t.lose(), [unknown(a), unknown(a), ended(a, UNKNOWN), ended(b, UNKNOWN)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2)]);
    assert!(t.ends().is_empty(), "a call that is `unknown` has no value");
    assert!(t.waiting().is_empty());
    // The next gain folds entry 2: the slot leader's stream is at the
    // folded record's number.
    let tail = t.log.clone();
    t.gain(3, &tail[1..]);
    assert_eq!(t.end_of(P, 0), (2, vec![(2, 0, Some(v(2)))]));
    assert_eq!(t.hand(a, End::Goes, &[set(3, "a", 3)]), [unknown(a)], "a run of an earlier term");
    // A new call: its take record and its write take the slot's next
    // sequences, past the folded record's.
    t.next = 2;
    let d = t.call_on(6, P, "d");
    assert_eq!(t.take(), [d]);
    assert!(t.hand(d, End::Goes, &[set(1, "d", 1)]).is_empty());
    assert_eq!(records(&t.seal()), [(3, 1, 2, 0, false), (4, 0, 4, 4, true)]);
}

#[test]
fn an_ask_from_outside_in_the_slot_leaders_stream_is_left_out_and_a_handed_in_write_still_passes() {
    // DESIGN 2.5, "An ask from outside in the own stream": only a
    // hand-in's write is judged in stream 0; the others are answered
    // `forbidden` (21) since slice 1b's H6.
    let left_out = |ask: u64, copy: u64| (1, ask, copy, FORBIDDEN, None, None);
    let mut t = T::new(2);
    let c = t.running("y");
    let before = (t.whole_end(), t.rows());
    assert_eq!(t.end_of(P, 0), (0, vec![]), "no hand-in yet: stream 0 holds nothing");
    // An outside set in stream 0, numbered far above the slot's sequence,
    // which is 1: left out at once, before the stream check.
    assert_eq!(t.outside(0, 100, 0, 900, "z"), [left_out(900, 0)]);
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Refused(FORBIDDEN), None, 0)], "no stamp, and mark 0: no state is read");
    assert!(t.hands().is_empty() && t.ends().is_empty() && t.waiting().is_empty());
    assert_eq!(t.end_of(P, 0), (0, vec![]), "stream 0's mark is as it was");
    assert_eq!((t.whole_end(), t.rows()), before, "the log end and the rows are as they were");
    assert!(t.seal().is_empty(), "no record");
    // So a running call's hand-in with one set is taken at the slot's
    // next sequence, 2, logged and applied.
    assert!(t.hand(c, End::Goes, &[set(1, "a", 1)]).is_empty());
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Taken(v(2)), Some(2), 2)]);
    assert_eq!(t.waiting(), [(done(c, 2), 1)]);
    let index = t.seal_append();
    assert_eq!(records(&t.log.last().unwrap().2), [(2, 0, 2, 2, true)], "logged in stream 0, numbered 2");
    assert_eq!(t.commit(index), [done(c, 2)]);
    t.apply(index);
    assert_eq!(t.rows(), [(key(P, "a"), 2, bytes(&Value::Int(1)))]);
    let own = (2, vec![(2, 0, Some(v(2)))]);
    assert_eq!(t.end_of(P, 0), own);
    // An outside set in stream 0 at the number of that committed record,
    // first with no number before and then with the one before it: left
    // out, and not told the record's answer, done at sequence 2.
    let stands = (t.whole_end(), t.rows());
    for (ask, before) in [(901, 0), (902, 1)] {
        assert_eq!(t.outside(0, 2, before, ask, "z"), [left_out(ask, 0)]);
        #[cfg(feature = "tally")]
        assert_eq!(t.judged(), [(kernel::Verdict::Refused(FORBIDDEN), None, 0)]);
    }
    // One right after the mark is left out too, so it takes no record's
    // place in the stream.
    assert_eq!(t.outside(0, 3, 2, 903, "z"), [left_out(903, 0)]);
    // An outside call in stream 0 is left out the same way, to its own
    // token and copy, and starts no run: no take hands it up, and a
    // hand-in that names it is late.
    let reply = Reply { link: 1, tag: 4, ask: 904, session: 9 };
    assert_eq!(t.call_in(0, 3, reply, P, "z"), [left_out(904, 2)]);
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Refused(FORBIDDEN), None, 0)]);
    assert!(t.take().is_empty(), "no call goes up");
    assert_eq!(t.hand((1, 904), End::Goes, &[set(1, "z", 1)]), [(1, 904, 0, UNKNOWN, None, None)]);
    assert!(t.seal().is_empty(), "none of them left a record");
    assert_eq!((t.whole_end(), t.rows()), stands, "and the log end and the rows are as they were");
    // A handed-in write still passes: the next one takes sequence 3.
    assert!(t.hand(c, End::Goes, &[set(2, "b", 2)]).is_empty());
    assert_eq!(t.waiting(), [(done(c, 3), 2)]);
    assert_eq!(records(&t.seal()), [(3, 0, 3, 3, true)]);
    // With an outside ask among a step's asks, the others are judged in
    // their order, each answered in its place.
    let mut t = T::new(2);
    let value = bytes(&Value::Int(7));
    let mut items = [Vec::new(), Vec::new(), Vec::new()];
    for (item, row) in items.iter_mut().zip(["a", "b", "c"]) {
        put_ask_write(item, Type::Update, &[Step::Text(P), Step::Text(row)], &[], None, Some(&value), Guard::None);
    }
    let mut keys = [Keys::new(), Keys::new(), Keys::new()];
    let mut asks = Vec::new();
    // A gap in stream 1, the own stream's, then stream 1's first write.
    for ((item, keys), (stream, number, before)) in items.iter().zip(&mut keys).zip([(1, 2, 1), (0, 1, 0), (1, 1, 0)]) {
        let write = Reader::new(item).ask_write(keys).expect("a test's write reads strictly");
        let parts = wire::ask::AskParts {
            stream,
            number,
            floor: 0,
            copy: 0,
            before,
            count: 1,
            item: wire::ask::Item::Write(write),
        };
        asks.push(kernel::Ask { reply: Reply { link: 1, tag: 4, ask: 10 + number + stream, session: 9 }, parts });
    }
    t.step(Input::Asks(&asks));
    assert_eq!(t.now(), [(1, 13, 0, GAP, None, None), left_out(11, 0)], "the gap, then the ask left out");
    assert_eq!(t.waiting().len(), 1, "and the third is taken: its answer waits");
    assert_eq!(records(&t.seal()), [(1, 1, 1, 0, true)]);
}

/// What a panic must leave as it was: the answers that wait, the open
/// batch's records, and the slot leader's stream.
fn stand(t: &T) -> (Vec<(Said, u64)>, u32, StreamEnd) {
    (t.waiting(), t.g.open().1, t.end_of(P, 0))
}

#[test]
fn bytes_that_do_not_read_as_a_hand_in_panic_naming_the_refusal() {
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.hand(c, End::Goes, &[set(1, "a", 1)]).is_empty());
    let before = stand(&t);
    let text = panic_text(|| t.step(Input::HandIn(&[]))).expect("no bytes are no hand-in");
    assert!(text.contains("does not read as SHAPES 10.2's bytes") && text.contains("PastEnd"), "{text}");
    // A byte after the last change.
    let mut bytes = hand_bytes(&OPTS, c, &End::Goes, &[set(2, "a", 2)]);
    bytes.push(0);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("a byte too many");
    assert!(text.contains("Trailing"), "{text}");
    // Numbers that do not rise inside one hand-in.
    let bytes = hand_bytes(&OPTS, c, &End::Goes, &[set(3, "a", 2), set(3, "a", 3)]);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("a number twice");
    assert!(text.contains("BadHand"), "{text}");
    assert_eq!(stand(&t), before, "nothing changed");
}

#[test]
fn a_hand_in_for_group_none_or_another_group_or_resource_panics() {
    let mut t = T::new(2);
    let c = t.running("y");
    let before = stand(&t);
    // Group "none": a root call's end.
    let mut bytes = Vec::new();
    let value = self::bytes(&Value::Int(1));
    put_hand_in(&mut bytes, &Head::of_no_group(c.0, c.1), Outcome::Ended(&value), 0);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("group none");
    assert!(text.contains("names no group") && text.contains("root call"), "{text}");
    // Another group of this resource.
    let other = GroupOpts { group: 2, ..OPTS };
    let bytes = hand_bytes(&other, c, &End::Goes, &[set(1, "a", 1)]);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("another group");
    assert!(text.contains("a hand-in for group 2") && text.contains("reached group 1"), "{text}");
    // This group's number in another resource.
    let other = GroupOpts { resource: [7; 16], ..OPTS };
    let bytes = hand_bytes(&other, c, &End::Goes, &[set(1, "a", 1)]);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("another resource");
    assert!(text.contains("a hand-in for group 1 of resource [07, 07") && text.contains("reached group 1"), "{text}");
    assert_eq!(stand(&t), before, "nothing changed");
    // The call still runs.
    assert_eq!(t.hand(c, End::Ended(Value::Int(1)), &[]), [ended(c, 0)]);
}

#[test]
fn a_hand_in_numbered_at_or_below_its_runs_last_number_panics() {
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.hand(c, End::Goes, &[set(2, "a", 1), set(5, "a", 2)]).is_empty());
    let before = stand(&t);
    for first in [5, 2, 1] {
        let bytes = hand_bytes(&OPTS, c, &End::Ended(Value::Int(1)), &[set(first, "a", 3), set(9, "a", 4)]);
        let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("a number not above the run's last");
        assert!(text.contains(&format!("numbered {first} in its run")) && text.contains("not above 5"), "{text}");
    }
    assert_eq!(stand(&t), before, "nothing changed, and the call did not end");
    // A refused write counts too: its number was given.
    assert!(t.hand(c, End::Goes, &[set(6, "b", 1).field("f")]).is_empty());
    let bytes = hand_bytes(&OPTS, c, &End::Goes, &[set(6, "a", 3)]);
    let text = panic_text(|| t.step(Input::HandIn(&bytes))).expect("a refused write's number again");
    assert!(text.contains("not above 6"), "{text}");
    // The next number goes.
    assert!(t.hand(c, End::Goes, &[set(7, "a", 3)]).is_empty());
}

#[test]
fn a_call_taken_with_a_running_calls_link_and_ask_number_panics() {
    let mut t = T::new(2);
    let c = t.call("y");
    let reply = Reply { link: c.0, tag: 4, ask: c.1, session: 9 };
    let text = panic_text(|| drop(t.call_with(reply, P, "z"))).expect("two running calls with one name");
    assert!(
        text.contains("a call is taken on link 3 with ask number 1") && text.contains("a running call has both"),
        "{text}"
    );
    assert_eq!(t.g.open().1, 1, "only the first call's take record");
    // Another link with the same ask number, and the same link with
    // another ask number, are other calls.
    t.next = 2;
    assert!(t.call_with(Reply { link: 4, ..reply }, P, "z").is_empty());
    assert!(t.call_with(Reply { ask: 7, ..reply }, P, "w").is_empty());
    assert_eq!(t.take(), [c, (4, 1), (3, 7)]);
    // Once the first has left, its two numbers are free again.
    assert!(t.hand(c, End::Ended(Value::Int(1)), &[]).is_empty());
    assert_eq!(t.through(), [ended(c, 0)]);
    assert!(t.call_with(reply, P, "v").is_empty());
    assert_eq!(t.take(), [c]);
}

#[cfg(feature = "tally")]
#[test]
fn the_room_of_the_values_kept_for_ends_that_wait_is_used_again() {
    let mut t = T::new(2);
    let value = Value::Text("a value some bytes long, kept while its call waits".into());
    let round = |t: &mut T| {
        // Three calls end before their take records commit, each with a
        // value kept; the commit answers them and gives the room back.
        let calls = [t.call_on(3, P, "a"), t.call_on(4, P, "b"), t.call_on(5, P, "c")];
        assert_eq!(t.take(), calls);
        for (c, n) in calls.iter().zip(1..) {
            assert!(t.hand(*c, End::Ended(value.clone()), &[set(n, "a", 1)]).is_empty());
        }
        let sent = t.through();
        assert_eq!(sent.len(), 6);
        assert_eq!(sent[3..], calls.map(|c| ended(c, 0)));
    };
    round(&mut t);
    round(&mut t);
    let room = t.g.room().calls;
    assert!(room > 0);
    for _ in 0..50 {
        round(&mut t);
    }
    assert_eq!(t.g.room().calls, room, "the same room, round after round");
    // A loss with a value kept leaves the room as it is. Whether the
    // buffer came back shows only when the next value is kept: the test
    // below reads that, for each way a kept value leaves.
    let c = t.call("y");
    assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty());
    assert_eq!(t.lose(), [ended(c, UNKNOWN)]);
    assert_eq!(t.g.room().calls, room);
}

#[cfg(feature = "tally")]
#[test]
fn a_kept_values_buffer_comes_back_after_a_second_end_a_loss_and_a_drop() {
    // A value kept for an end that waits leaves three ways besides the
    // commit that answers its call: a second end takes its place, a loss
    // ends its call, and a drop takes its call's newest record. Each must
    // give the value's buffer back. A buffer not given back keeps its
    // room, so the room right after shows nothing; the next value kept
    // then takes a new buffer. So each round is made again and again, and
    // the calls' room must be the same after every round.
    const ROUNDS: usize = 12;
    let value = Value::Text("x".repeat(100));
    let same = |rooms: &[u64], what: &str| {
        assert_eq!(rooms.len(), ROUNDS);
        assert!(rooms[0] > 0, "{what}: a value was kept");
        assert!(rooms.iter().all(|r| *r == rooms[0]), "{what}: the calls' room is not the same each round: {rooms:?}");
    };
    // A second end, then the commit that answers the call.
    let mut t = T::new(2);
    let mut rooms = Vec::new();
    for _ in 0..ROUNDS {
        let c = t.call("y");
        assert_eq!(t.take(), [c]);
        assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty(), "the end waits for the take record");
        assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty(), "and the second end waits in its place");
        assert_eq!(t.through(), [ended(c, 0)]);
        rooms.push(t.g.room().calls);
    }
    same(&rooms, "after a second end");
    // A loss with an end that waits, then a gain in the next term.
    let mut t = T::new(2);
    let mut rooms = Vec::new();
    for term in (3..).take(ROUNDS) {
        let c = t.call("y");
        assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty());
        assert_eq!(t.lose(), [ended(c, UNKNOWN)]);
        rooms.push(t.g.room().calls);
        // The take record went with the loss, so the call's number is
        // free again.
        t.next -= 1;
        t.gain(term, &[]);
    }
    same(&rooms, "after a loss");
    // A drop of the batch that holds an ended call's take record.
    let mut t = T::new(2);
    let mut rooms = Vec::new();
    for _ in 0..ROUNDS {
        let c = t.call("y");
        assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty());
        assert!(!t.seal().is_empty());
        assert_eq!(t.drop_batch(2), [(ended(c, UNKNOWN), None)]);
        rooms.push(t.g.room().calls);
        t.next -= 1;
    }
    same(&rooms, "after a drop");
    // The three ways and the commit in turn, on one copy: still the same
    // room after each round.
    let mut t = T::new(2);
    let mut rooms = Vec::new();
    for round in 0..ROUNDS {
        let c = t.call("y");
        assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty());
        match round % 4 {
            0 => assert_eq!(t.through(), [ended(c, 0)]),
            1 => {
                assert!(t.hand(c, End::Ended(value.clone()), &[]).is_empty());
                assert_eq!(t.through(), [ended(c, 0)]);
            }
            2 => {
                assert!(!t.seal().is_empty());
                assert_eq!(t.drop_batch(2), [(ended(c, UNKNOWN), None)]);
                t.next -= 1;
            }
            _ => {
                assert_eq!(t.lose(), [ended(c, UNKNOWN)]);
                t.next -= 1;
                let (applied, term) = (t.g.applied(), 3 + u64::try_from(round).unwrap());
                let tail: Vec<_> = t.log.iter().filter(|e| e.0 > applied).cloned().collect();
                t.gain(term, &tail);
            }
        }
        rooms.push(t.g.room().calls);
    }
    same(&rooms, "after each way in turn");
}

/// B7 (spec/SURFACE.md 5.8 picks 7 and 8): a hand-in taken whole. Taken,
/// each change is answered at the commit with its version, an op's with
/// its result, each named by its number in the run. Its last change
/// refused: nothing is logged, the slot leader's stream and every row
/// are as before, and only that change is answered, at once. One that
/// could never fit an empty batch: its first change answered
/// `too-large`. One that does not fit what is left: the step stops at
/// it, nothing judged, and it goes whole into the next batch. Changes in
/// two partitions: the first answered `cross-partition`.
#[test]
fn b7_a_whole_hand_in_is_taken_whole_or_not_at_all() {
    const KIB_400: usize = 400 << 10;
    let mut t = T::new(2);
    let c = t.running("y");
    let ws = [set(1, "a", 5), set(2, "a", 2).add(), set(3, "b", 1)];
    assert!(t.whole(c, End::Goes, &ws).is_empty(), "each answer waits for the open batch");
    #[cfg(feature = "tally")]
    {
        let taken = |seq| (kernel::Verdict::Taken(v(seq)), Some(seq), seq);
        assert_eq!(t.judged(), [taken(2), taken(3), taken(4)], "each change judged once the hand-in is taken");
    }
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 2), done(c, 3), done(c, 4)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)]);
    assert_eq!(t.ends(), [(1, bytes(&Value::Int(7)))], "the op's result");
    t.apply(index);
    let (end, rows) = (t.whole_end(), t.rows());
    // The last change refused `absent-row`.
    let ws = [set(4, "c", 1), set(5, "a", 1).add(), set(6, "d", 1).field("f")];
    assert_eq!(t.whole(c, End::Goes, &ws), [refused(c, ABSENT_ROW)], "only the refused change, at once");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Refused(ABSENT_ROW), None, 4)], "only the refusal, at its stream's mark");
    assert_eq!(t.hands(), [(0, 6)]);
    assert!(t.seal().is_empty(), "nothing is logged");
    assert_eq!((t.whole_end(), t.rows()), (end.clone(), rows.clone()), "the log end and the rows are as before");
    // Too large: its first change.
    let ws = [set(7, "e", 0).size(KIB_400), set(8, "f", 0).size(KIB_400), set(9, "g", 0).size(KIB_400)];
    assert_eq!(t.whole(c, End::Goes, &ws), [refused(c, TOO_LARGE)]);
    assert_eq!(t.hands(), [(0, 7)]);
    assert!(t.seal().is_empty());
    // In two partitions: its first change.
    let ws = [set(10, "h", 1), set(11, "i", 1).part(other_partition())];
    assert_eq!(t.whole(c, End::Goes, &ws), [refused(c, CROSS_PARTITION)]);
    assert_eq!(t.hands(), [(0, 10)]);
    assert_eq!((t.whole_end(), t.rows()), (end, rows));
    // Does not fit what is left: the step stops at 0, nothing judged.
    let ws = [set(12, "e", 0).size(KIB_400), set(13, "f", 0).size(KIB_400)];
    assert!(t.whole(c, End::Goes, &ws).is_empty());
    assert_eq!(t.fx.full, None);
    let more = [set(14, "g", 0).size(KIB_400), set(15, "h", 0).size(10)];
    assert!(t.whole(c, End::Goes, &more).is_empty());
    assert_eq!(t.fx.full, Some(0), "it stops before its first change");
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 5), done(c, 6)]);
    assert_eq!(t.hands(), [(0, 12), (1, 13)]);
    t.apply(index);
    assert!(t.whole(c, End::Ended(Value::Int(1)), &more).is_empty());
    assert_eq!(t.fx.full, None);
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 7), done(c, 8), ended(c, 0)], "whole in the next batch, then the end");
}

/// B7 and Q4 (spec/SURFACE.md 5.8 and 5.11): in a hand-in taken whole, an
/// `equals` guard reads what the changes before it set. One that fails
/// refuses the whole: only that change is answered, at once, `conflict`
/// with the row's version once the changes before it are put back;
/// nothing is logged; the log end and the rows are as before.
#[test]
fn b7_a_whole_hand_ins_equals_guard_reads_its_own_changes() {
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.whole(c, End::Goes, &[set(1, "a", 5)]).is_empty());
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 2)]);
    t.apply(index);
    let (end, rows) = (t.whole_end(), t.rows());
    let ws = [set(2, "a", 7), set(3, "a", 8).equals(7), set(4, "a", 9).equals(99)];
    let conflict = (c.0, c.1, 0, CONFLICT, None, Some(2));
    assert_eq!(t.whole(c, End::Goes, &ws), [conflict], "only the refused change, at a's version after the put back");
    assert_eq!(t.hands(), [(0, 4)]);
    assert!(t.seal().is_empty(), "nothing is logged");
    assert_eq!((t.whole_end(), t.rows()), (end, rows), "the log end and the rows are as before");
    // The first two alone are taken: the second reads the first's 7.
    let ws = [set(5, "a", 7), set(6, "a", 8).equals(7)];
    assert!(t.whole(c, End::Goes, &ws).is_empty());
    let index = t.seal_append();
    assert_eq!(t.commit(index), [done(c, 3), done(c, 4)]);
    t.apply(index);
    assert_eq!(t.rows(), [(key(P, "a"), 4, bytes(&Value::Int(8)))]);
}

/// B7, the review of A2's batches: a whole hand-in whose changes are not
/// committed has EACH change answered `unknown`, each named by its number
/// in the run, not only the first, on a drop of the batch that holds them
/// (`writer-judging.11`), on a loss, and when it is late
/// (`stream-numbers.13`). The run that handed it in must wait for every
/// one of those answers (server/run.ts).
#[test]
fn b7_each_change_of_a_whole_hand_in_is_unknown_on_a_drop_a_loss_and_late() {
    let unknown = |call: Call| (call.0, call.1, 0, UNKNOWN, None, None);
    let ws = [set(1, "a", 1), set(2, "b", 2).add(), set(3, "c", 3)];
    // A drop of the batch that holds it: each change, then the call, whose
    // newest record went.
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.whole(c, End::Goes, &ws).is_empty());
    assert!(!t.seal().is_empty());
    let said = t.drop_batch(2);
    assert_eq!(said, [(unknown(c), None), (unknown(c), None), (unknown(c), None), (ended(c, UNKNOWN), None)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)], "a drop: each change by its number");
    // A loss: each change, then the call.
    let mut t = T::new(2);
    let c = t.running("y");
    assert!(t.whole(c, End::Goes, &ws).is_empty());
    assert_eq!(t.lose(), [unknown(c), unknown(c), unknown(c), ended(c, UNKNOWN)]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)], "a loss: each change by its number");
    // Late: on a copy that leads in no term, and for a call that does not
    // run, each change at once.
    assert_eq!(t.whole(c, End::Goes, &ws), [unknown(c); 3]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)], "late, in no term: each change by its number");
    let mut t = T::new(2);
    let stray = (8, 44);
    assert_eq!(t.whole(stray, End::Goes, &ws), [unknown(stray); 3]);
    assert_eq!(t.hands(), [(0, 1), (1, 2), (2, 3)], "late, no such call: each change by its number");
    assert!(t.seal().is_empty(), "nothing is logged");
    // Refused, and so put back, while a batch waits: only the refused
    // change is answered, its refusal resting on that batch, so a drop of
    // it answers that change alone `unknown`, and no other change of the
    // hand-in, first or not.
    for (refused_at, ws) in [
        (2, [set(1, "a", 1), set(2, "b", 1).field("f"), set(3, "c", 3)]),
        (1, [set(1, "b", 1).field("f"), set(2, "a", 1), set(3, "c", 3)]),
    ] {
        let mut t = T::new(2);
        let c = t.running("y");
        let (plain, said) = t.plain("m");
        assert!(said.is_empty());
        assert!(!t.seal().is_empty(), "a batch waits");
        assert!(t.whole(c, End::Goes, &ws).is_empty(), "the refusal waits for the log end it was judged on");
        assert_eq!(t.waiting(), [((1, plain, 0, 0, Some(2), None), 0), (refused(c, ABSENT_ROW), refused_at)]);
        let said = t.drop_batch(2);
        assert_eq!(said, [((1, plain, 0, MOVED, None, None), Some(2)), (unknown(c), None)]);
        assert_eq!(t.hands(), [(1, refused_at)], "the refused change alone");
    }
}

/// B7, the review of A2's batches: a whole hand-in that could never fit
/// an empty batch is refused `too-large` whole (spec/SURFACE.md 5.8 pick
/// 6) also while the batch before waits for its place and the open batch
/// holds records, where the cap's check says "wait", not "never". It was
/// judged past the cap there: an open batch of four records past 1 MiB.
/// Its first change is answered, resting on the log end; nothing of it is
/// judged, and the step does not stop.
#[test]
fn b7_a_whole_hand_in_past_any_batch_is_too_large_while_the_batch_before_waits() {
    const KIB_400: usize = 400 << 10;
    let mut t = T::new(2);
    let c = t.running("y");
    let (first, said) = t.plain("m");
    assert!(said.is_empty());
    assert!(!t.seal().is_empty(), "the batch before waits for its place");
    let (second, said) = t.plain("n");
    assert!(said.is_empty());
    let ws = [set(1, "e", 0).size(KIB_400), set(2, "f", 0).size(KIB_400), set(3, "g", 0).size(KIB_400)];
    assert!(t.whole(c, End::Goes, &ws).is_empty(), "the refusal waits for the log end it was judged on");
    assert_eq!(t.fx.full, None, "the step goes on");
    assert_eq!(t.g.open().1, 1, "nothing of it is judged: the open batch holds the plain write alone");
    let plain = |number: u64, seq: u64| ((1, number, 0, 0, Some(seq), None), 0);
    assert_eq!(t.waiting(), [plain(first, 2), plain(second, 3), (refused(c, TOO_LARGE), 1)]);
}

/// B7 (gate 10): in a copy of this binary with `id` off, each test of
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
fn b7_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", &["b7_a_whole_hand_in_is_taken_whole_or_not_at_all"]);
}
