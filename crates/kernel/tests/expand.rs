//! Writes the leader expands into records of their own (spec/SURFACE.md
//! 5.9, "The tests, written before the code"), through the door:
//!
//! - M1: a merge (`field-records.1`): on a row that is an object, one
//!   field set a key of its operand, in its order, in one entry, all or
//!   none; on a missing row, the whole row; on a number, `conflict`; its
//!   size reckoned per key; its `equals` guard judged once, on the whole
//!   row (since the `equals` step's review);
//! - R1 to R4 and R6: room writes (`room-write.1`, `.2`): `room.set`
//!   sets each row given and removes each other row the room holds at the
//!   log end, `room.remove()` removes them all, all or none, in one entry,
//!   and one too large for a batch is `room-too-large`, decided whole;
//! - gate 10: `field-records.1` switched off in a copy of this binary
//!   turns M1 red, `room-write.1` R1 and R2, and `room-write.2` R4; and
//!   `writer-judging.6` R3, `writer-judging.11` R6;
//! - and, since the step's review, a test for each planted wrong form the
//!   others let pass: a row removed at the log end is not held, from a
//!   place or from the overlay, and a room's row is a key of exactly two
//!   steps (R2); a `room.set` is reckoned by its records (R4); a merge on
//!   an array, null or a text is `conflict` (M1); and a resent merge or
//!   room write is a repeat.
//!
//! - S1 and S2 (spec/SURFACE.md 5.12, item 1): a merge's sets are
//!   judged on the merge's one read of its row, the next read folds them
//!   as one run, and what it reads is the merged row, wherever the run's
//!   records sit.
//!
//! Every ask is in stream 1, numbered from 1 by the harness, with the
//! number before it 0, so no gap is ever met.

use kernel::judge::{BAD_KEY, BAD_SHAPE, CONFLICT, ROOM_TOO_LARGE, TOO_LARGE, UNENCODABLE};
use kernel::{Answer, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_room_write, put_ask_write, AskParts, Guard, Item};
use wire::change::{Step, Type};
use wire::op::Op;
use wire::record::Body;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [7; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The partition, a room at depth 2, every row is in.
const P: &str = "p";
/// Another room, whose rows a write to `P`'s room never touches.
const Q: &str = "q";
/// `no-leader` (SHAPES 11.7): a dropped batch's answer.
const NO_LEADER: u8 = 140;
/// `retry` (SHAPES 11.7).
const RETRY: u8 = 142;

/// Set in a copy of this binary: the id it names is switched off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_EXPAND_OFF";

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

/// What one write of an ask does.
#[derive(Clone, Debug)]
enum Do {
    /// A set of the value at the path; a remove with none.
    Plain(Option<Value>),
    /// `op.merge` of the operand, on the row.
    Merge(Value),
    /// `room.set(rows)` of these rows, or with none `room.remove()`, on
    /// the room.
    Room(Option<Value>),
}

/// One write of an ask on the row `[P, row]` at `path`.
#[derive(Clone, Debug)]
struct A {
    room: &'static str,
    row: String,
    path: Vec<String>,
    what: Do,
    guard: Option<u64>,
    /// An `equals` guard's operand (spec/SURFACE.md 5.11), in place of
    /// the version guard.
    equals: Option<Value>,
}

fn set(row: &str, path: &[&str], value: Value) -> A {
    A {
        room: P,
        row: row.into(),
        path: path.iter().map(|s| s.to_string()).collect(),
        what: Do::Plain(Some(value)),
        guard: None,
        equals: None,
    }
}

/// `room.set(rows)` on room `P`, the rows in this order.
fn room_set(rows: &[(&str, Value)]) -> A {
    A { what: Do::Room(Some(obj(rows))), ..set("", &[], Value::Null) }
}

/// `room.remove()` on room `P`.
fn room_remove() -> A {
    A { what: Do::Room(None), ..set("", &[], Value::Null) }
}

fn merge(row: &str, operand: Value) -> A {
    A { what: Do::Merge(operand), ..set(row, &[], Value::Null) }
}

impl A {
    /// With a `version` guard of sequence `seq`.
    fn guard(self, seq: u64) -> A {
        A { guard: Some(seq), ..self }
    }

    /// With an `equals` guard of `operand`.
    fn equals(self, operand: Value) -> A {
        A { equals: Some(operand), ..self }
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16.
    fn bytes(&self) -> Vec<u8> {
        let rows = [Step::Text(self.room), Step::Text(&self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let operand = self.equals.as_ref().map(enc);
        let guard = match (&operand, self.guard) {
            (Some(operand), _) => Guard::Equals(operand),
            (None, seq) => seq.map_or(Guard::None, |s| Guard::Version(v(s))),
        };
        let mut out = Vec::new();
        match &self.what {
            Do::Plain(value) => {
                let value = value.as_ref().map(enc);
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
            }
            Do::Merge(operand) => put_ask_op_write(&mut out, false, &rows, &path, &enc(operand), guard, Op::Merge),
            Do::Room(value) => {
                let value = value.as_ref().map(enc);
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_room_write(&mut out, ty, &rows[..1], &[], None, value.as_deref(), Guard::None);
            }
        }
        out
    }
}

/// An answer, as a test reads it: the ask's number, its code, the
/// sequences of its version and current, and whether it carries a value.
type Said = (u64, u8, Option<u64>, Option<u64>, bool);

fn done(number: u64, seq: u64) -> Said {
    (number, 0, Some(seq), None, false)
}

fn conflict(number: u64, current: u64) -> Said {
    (number, CONFLICT, None, Some(current), false)
}

fn refused(number: u64, code: u8) -> Said {
    (number, code, None, None, false)
}

/// One record of the open batch, as a test reads it: its sequence, its
/// row's second step, its field path, and its value's bytes (`None` for a
/// remove); an outcome record as its row and `outcome`.
type Rec = (u64, String, Vec<String>, Option<Vec<u8>>);

/// One group on one copy, judging asks, with every batch it sealed held
/// for the door.
struct J {
    g: Group,
    c: Chunks,
    fx: Effects,
    entries: Vec<(u64, Vec<u8>)>,
    waits: Option<Vec<u8>>,
    next: u64,
}

impl J {
    fn new() -> J {
        let mut j = J::follower();
        j.g.step(&mut j.c, Input::Gained { term: 1, tail: &[] }, &mut j.fx);
        j
    }

    /// A copy that does not lead.
    fn follower() -> J {
        let j = J { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), entries: Vec::new(), waits: None, next: 1 };
        #[cfg(feature = "switch")]
        if let Some(id) = std::env::var_os(OFF) {
            rule::switch_off(id.to_str().unwrap());
        }
        j
    }

    /// Gives one ask of the write `a` through the door: its number.
    fn ask(&mut self, a: A) -> u64 {
        let number = self.next;
        self.next += 1;
        self.send(&a.bytes(), number)
    }

    /// Gives one ask of one write's bytes `w`, numbered `number`.
    fn send(&mut self, w: &[u8], number: u64) -> u64 {
        let mut keys = Keys::new();
        let w = Reader::new(w).ask_write(&mut keys).expect("a test's write reads strictly");
        let parts = AskParts { stream: 1, number, floor: 0, copy: 0, before: 0, count: 1, item: Item::Write(w) };
        let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
        let mut held: Vec<(u64, &[u8])> = self.entries.iter().map(|e| (e.0, &e.1[..])).collect();
        if let Some(b) = &self.waits {
            held.push((0, b));
        }
        self.g.step_held(&mut self.c, Input::Asks(&[ask]), &held, &mut self.fx);
        number
    }

    fn now(&self) -> Vec<Said> {
        let valued = |i: u32| self.fx.ends.iter().any(|e| e.answer == i);
        (0u32..).zip(&self.fx.answers).map(|(i, a)| said(a, valued(i))).collect()
    }

    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a, false)));
        out
    }

    /// The answer to ask `number`: given in the last step, or the latest
    /// one waiting.
    fn answer(&self, number: u64) -> Said {
        self.now()
            .into_iter()
            .chain(self.waiting())
            .rfind(|a| a.0 == number)
            .unwrap_or_else(|| panic!("no answer to ask {number}"))
    }

    /// The open batch's records, in order.
    fn records(&self) -> Vec<Rec> {
        let (bytes, count) = self.g.open();
        let mut r = Reader::new(bytes);
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for _ in 0..count {
            let rec = r.record(&mut keys).expect("the judge's records read strictly");
            let texts = |s: wire::change::Steps<'_>| -> Vec<String> {
                s.map(|st| match st {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => format!("#{n}"),
                })
                .collect()
            };
            out.push(match rec.body {
                Body::Change { change, .. } => {
                    let rows = texts(change.rows());
                    (
                        rec.seq,
                        rows.get(1).cloned().unwrap_or_default(),
                        texts(change.path()),
                        change.value().map(<[u8]>::to_vec),
                    )
                }
                Body::Outcome { row, outcome, .. } => {
                    let rows = texts(row);
                    (rec.seq, rows.last().cloned().unwrap_or_default(), vec![format!("{outcome:?}")], None)
                }
                other => panic!("a record the judge does not make here: {other:?}"),
            });
        }
        out
    }

    /// Raft dropped the batch that waits: the answers it sent.
    fn drop_batch(&mut self) -> Vec<Said> {
        let tail: Vec<Entry<'_>> = self.entries.iter().map(|e| Entry { index: e.0, term: 1, data: &e.1 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target: None, tail: &tail }, &mut self.fx);
        self.waits = None;
        self.now()
    }

    fn seal_waits(&mut self) {
        self.g.step(&mut self.c, Input::Seal { clock: 5 }, &mut self.fx);
        self.waits = Some(core::mem::take(&mut self.fx.batch));
    }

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

    fn through(&mut self, index: u64) -> Vec<Said> {
        self.seal(index);
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    /// The applied value of row `[P, row]`, if it is there.
    fn value(&self, row: &str) -> Option<Vec<u8>> {
        self.value_in(P, row)
    }

    /// The applied value of row `[room, row]`, if it is there.
    fn value_in(&self, room: &str, row: &str) -> Option<Vec<u8>> {
        let mut want = Vec::new();
        wire::change::put_steps(&mut want, &[Step::Text(room), Step::Text(row)]);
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

fn said(a: &Answer, valued: bool) -> Said {
    (a.reply.ask, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), valued)
}

/// A field set's record: its sequence, row, one-step path and value.
fn field(seq: u64, row: &str, key: &str, value: &Value) -> Rec {
    (seq, row.into(), vec![key.into()], Some(enc(value)))
}

/// A group with rows `n` (5) and `o` (`{ a: 1 }`) applied at sequences 1
/// and 2, and the next entry's index.
fn ready() -> (J, u64) {
    let mut j = J::new();
    j.ask(set("n", &[], Value::Int(5)));
    j.ask(set("o", &[], obj(&[("a", Value::Int(1))])));
    j.through(1);
    (j, 2)
}

/// M1: on a row that is an object, one field set a key, in the operand's
/// order, in one entry; the answer at the commit is the last record's
/// version, with no value. Its guard is judged once, on the row.
#[test]
fn m1_a_merge_on_an_object_is_a_field_record_a_key() {
    let (mut j, index) = ready();
    let n = j.ask(merge("o", obj(&[("b", Value::Int(2)), ("a", Value::Int(3))])).guard(2));
    assert_eq!(j.records(), vec![field(3, "o", "b", &Value::Int(2)), field(4, "o", "a", &Value::Int(3))]);
    assert_eq!(j.waiting(), vec![done(n, 4)], "one answer, on the last record");
    assert_eq!(j.through(index), vec![done(n, 4)], "no value: a merge's answer carries none");
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(3)), ("b", Value::Int(2))]))));
    // A guard that fails refuses the whole merge, nothing logged.
    let n = j.ask(merge("o", obj(&[("c", Value::Int(1))])).guard(2));
    assert_eq!(j.answer(n), conflict(n, 4));
    assert!(j.records().is_empty());
}

/// M1: on a row not there, the operand set as the whole row, one record.
#[test]
fn m1_a_merge_on_a_missing_row_sets_the_whole_row() {
    let (mut j, index) = ready();
    let operand = obj(&[("x", Value::Int(1)), ("y", Value::Int(2))]);
    let n = j.ask(merge("m", operand.clone()));
    assert_eq!(j.records(), vec![(3, "m".into(), vec![], Some(enc(&operand)))]);
    assert_eq!(j.through(index), vec![done(n, 3)]);
    assert_eq!(j.value("m"), Some(enc(&operand)));
}

/// M1 and Q1 (spec/SURFACE.md 5.9 and 5.11): a merge's `equals` guard is
/// judged once, on the whole row: with a wrong operand `conflict` at the
/// row's version, nothing logged; with the right one, its keys in any
/// order, a field record a key; on a row not there, guarded by
/// `undefined`, the operand set as the whole row.
#[test]
fn m1_a_merges_equals_guard_is_judged_on_the_row() {
    let (mut j, index) = ready();
    let bc = obj(&[("b", Value::Int(2)), ("c", Value::Int(3))]);
    let n = j.ask(merge("o", bc.clone()).equals(obj(&[("a", Value::Int(2))])));
    assert_eq!(j.answer(n), conflict(n, 2), "a wrong operand: the row's version");
    assert!(j.records().is_empty(), "nothing logged");
    let n = j.ask(merge("o", bc).equals(obj(&[("a", Value::Int(1))])));
    assert_eq!(j.records(), vec![field(3, "o", "b", &Value::Int(2)), field(4, "o", "c", &Value::Int(3))]);
    assert_eq!(j.through(index), vec![done(n, 4)]);
    // The row is now { a: 1, b: 2, c: 3 }: an operand with its keys the
    // other way round is equal.
    let cba = obj(&[("c", Value::Int(3)), ("b", Value::Int(2)), ("a", Value::Int(1))]);
    let n = j.ask(merge("o", obj(&[("d", Value::Int(4))])).equals(cba));
    assert_eq!(j.records(), vec![field(5, "o", "d", &Value::Int(4))]);
    assert_eq!(j.waiting(), vec![done(n, 5)]);
    let operand = obj(&[("x", Value::Int(1))]);
    let n = j.ask(merge("m", operand.clone()).equals(Value::Undefined));
    assert_eq!(j.records(), vec![field(5, "o", "d", &Value::Int(4)), (6, "m".into(), vec![], Some(enc(&operand)))]);
    assert_eq!(j.answer(n), done(n, 6), "a row not there reads `undefined`: the whole row set");
}

/// M1: on a row that is not an object, `conflict` with the row's version,
/// nothing logged.
#[test]
fn m1_a_merge_on_a_number_is_conflict() {
    let (mut j, _) = ready();
    let n = j.ask(merge("n", obj(&[("x", Value::Int(1))])));
    assert_eq!(j.answer(n), conflict(n, 1));
    assert!(j.records().is_empty());
}

/// M1: all or none. A key the judge refuses after one it took leaves
/// nothing: no record, the slot's sequence and the log end as before.
#[test]
fn m1_a_merge_is_all_or_none() {
    let (mut j, _) = ready();
    let before = j.end();
    let n = j.ask(merge("o", obj(&[("b", Value::Int(2)), ("__proto__", Value::Int(3))])));
    assert_eq!(j.answer(n), refused(n, BAD_KEY));
    assert!(j.records().is_empty());
    assert_eq!(j.end(), before, "the log end as before the merge");
    // The next write takes the sequence the merge's first record had.
    let n = j.ask(set("o", &["b"], Value::Int(9)));
    assert_eq!(j.records(), vec![field(3, "o", "b", &Value::Int(9))]);
    assert_eq!(j.answer(n), done(n, 3));
}

/// M1: a merge is reckoned by the records it makes, a key at a time, so
/// one that fits what is left of the batch by its bytes but not by its
/// records stops the step, and is judged whole in the next batch.
#[test]
fn m1_a_merge_is_reckoned_by_its_records() {
    let (mut j, index) = ready();
    // About 7,000 bytes of operand, about 66,000 of records.
    let keys: Vec<(String, Value)> = (0..1000).map(|k| (format!("k{k:03}"), Value::Int(1))).collect();
    let operand = Value::Object(keys);
    let mut w = Vec::new();
    merge("o", operand.clone()).bytes().clone_into(&mut w);
    // Fill the open batch so that about 30,000 bytes are left.
    let fill = (1usize << 20) - 30_000 - 200;
    j.ask(set("f", &[], Value::Bytes(vec![7; fill])));
    let n = j.ask(merge("o", operand));
    assert_eq!(j.fx.full, Some(0), "its records do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it is judged");
    j.through(index);
    j.send(&w, n);
    assert_eq!(j.fx.full, None);
    assert_eq!(j.records().len(), 1000, "one record a key, alone in the next batch");
}

/// A whole-row set's record: its sequence, row and value.
fn row_set(seq: u64, row: &str, value: &Value) -> Rec {
    (seq, row.into(), vec![], Some(enc(value)))
}

/// A whole-row remove's record.
fn row_remove(seq: u64, row: &str) -> Rec {
    (seq, row.into(), vec![], None)
}

fn int(n: i32) -> Value {
    Value::Int(n)
}

/// R1: on an empty room, `room.set` is one whole-row set a row given, in
/// the order its bytes hold them, in one entry, answered at the commit
/// with the last record's version and no value.
#[test]
fn r1_a_room_set_on_an_empty_room_sets_each_row() {
    let mut j = J::new();
    let n = j.ask(room_set(&[("b", int(2)), ("a", int(1))]));
    assert_eq!(j.records(), vec![row_set(1, "b", &int(2)), row_set(2, "a", &int(1))]);
    assert_eq!(j.waiting(), vec![done(n, 2)], "one answer, on the last record");
    assert_eq!(j.through(1), vec![done(n, 2)]);
    assert_eq!((j.value("a"), j.value("b")), (Some(enc(&int(1))), Some(enc(&int(2)))));
}

/// R1: on a full room, a set for each row given and a remove for each
/// other row the room holds at the log end: some given and held (`o`),
/// some given and not (`z`), some held and not given (`n`, applied, and
/// `q`, in the open batch). A row of another room, `Q`'s, in another slot
/// with a sequence of its own, stays.
#[test]
fn r1_a_room_set_on_a_full_room_removes_the_rows_not_given() {
    let (mut j, index) = ready();
    j.ask(A { room: Q, ..set("n", &[], int(9)) });
    let q = j.ask(set("q", &[], int(1)));
    let n = j.ask(room_set(&[("o", int(7)), ("z", int(8))]));
    assert_eq!(
        j.records(),
        vec![
            (1, "n".into(), vec![], Some(enc(&int(9)))),
            row_set(3, "q", &int(1)),
            row_set(4, "o", &int(7)),
            row_set(5, "z", &int(8)),
            row_remove(6, "n"),
            row_remove(7, "q"),
        ]
    );
    assert_eq!(j.through(index), vec![done(3, 1), done(q, 3), done(n, 7)]);
    assert_eq!(j.value("o"), Some(enc(&int(7))));
    assert_eq!(j.value("z"), Some(enc(&int(8))));
    assert_eq!((j.value("n"), j.value("q")), (None, None), "held and not given: removed");
    assert_eq!(j.value_in(Q, "n"), Some(enc(&int(9))), "another room's row stays");
}

/// R2: `room.remove()` removes every row the room holds at the log end:
/// one applied, one in a batch sealed and held at the door, and one an
/// earlier ask put in the open batch. A row the next ask writes stays.
#[test]
fn r2_a_room_remove_removes_every_row_held() {
    let mut j = J::new();
    j.ask(set("a", &[], int(1)));
    j.through(1);
    j.ask(set("b", &[], int(2)));
    j.seal(2);
    let c = j.ask(set("c", &[], int(3)));
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_set(3, "c", &int(3)), row_remove(4, "a"), row_remove(5, "b"), row_remove(6, "c")]);
    assert_eq!(j.waiting().last(), Some(&done(n, 6)));
    let d = j.ask(set("d", &[], int(4)));
    j.commit(2);
    j.apply(2);
    assert_eq!(j.through(3), vec![done(c, 3), done(n, 6), done(d, 7)]);
    assert_eq!((j.value("a"), j.value("b"), j.value("c")), (None, None, None));
    assert_eq!(j.value("d"), Some(enc(&int(4))), "the next ask's row stays");
}

/// R2: on an empty room, `room.remove()` and `room.set({})` each log one
/// outcome record, as a remove of nothing does, answered with its
/// version.
#[test]
fn r2_a_room_write_that_makes_no_record_logs_one_outcome() {
    let mut j = J::new();
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![(1, P.into(), vec!["RoomNothing".into()], None)]);
    let m = j.ask(room_set(&[]));
    assert_eq!(j.records().len(), 2);
    assert_eq!(j.records()[1].0, 2);
    assert_eq!(j.through(1), vec![done(n, 1), done(m, 2)]);
}

/// R2, its resend (found beside the recorder's tools, 2026-12-22): a room
/// write that made no record is answered with its outcome record's
/// version when it is sent, and alike when it is sent again: to the copy
/// that judged it once the entry is applied, and once it leads again, to a
/// copy that took the entry
/// from the log and then leads, and to one that leads with the entry not
/// yet applied, in the tail it folds. Red before the fix: a copy that
/// applied the outcome kept the room key's version as a remove of nothing
/// keeps its row's, (0, 0), since a room's key is no row.
#[test]
fn r2_a_room_write_that_made_no_record_is_answered_alike_when_resent() {
    let mut j = J::new();
    j.ask(set("x", &[], int(1)));
    let w = A { room: Q, ..room_remove() }.bytes();
    let n = j.next;
    j.next += 1;
    j.send(&w, n);
    let w2 = A { room: Q, ..room_set(&[]) }.bytes();
    let m = j.next;
    j.next += 1;
    j.send(&w2, m);
    j.seal(1);
    let entry = j.entries[0].1.clone();
    let sent = j.commit(1);
    let (first, second) = (j.answer(n), j.answer(m));
    assert_eq!(sent.iter().filter(|a| a.0 == n || a.0 == m).count(), 2, "both answered at the commit");
    assert!(first.2.is_some_and(|s| s != 0) && second.2.is_some_and(|s| s != 0), "{first:?} {second:?}");
    j.apply(1);
    j.send(&w, n);
    assert_eq!(j.answer(n), first, "resent to the copy that judged it");
    j.send(&w2, m);
    assert_eq!(j.answer(m), second, "resent to the copy that judged it");
    // The same copy, once it lost and gained again, answers from what it
    // applied.
    j.g.step(&mut j.c, Input::Lost, &mut j.fx);
    j.g.step(&mut j.c, Input::Gained { term: 2, tail: &[] }, &mut j.fx);
    j.send(&w, n);
    assert_eq!(j.answer(n), first, "resent to the copy that judged it, leading again");
    j.send(&w2, m);
    assert_eq!(j.answer(m), second, "resent to the copy that judged it, leading again");
    let mut f = J::follower();
    f.g.step(&mut f.c, Input::Apply(Entry { index: 1, term: 1, data: &entry }), &mut f.fx);
    f.g.step(&mut f.c, Input::Gained { term: 2, tail: &[] }, &mut f.fx);
    f.send(&w, n);
    assert_eq!(f.answer(n), first, "resent to a copy that took it from the log");
    f.send(&w2, m);
    assert_eq!(f.answer(m), second, "resent to a copy that took it from the log");
    let mut t = J::follower();
    let tail = [Entry { index: 1, term: 1, data: &entry }];
    t.g.step(&mut t.c, Input::Gained { term: 2, tail: &tail }, &mut t.fx);
    t.send(&w, n);
    assert_eq!(t.answer(n), first, "resent to a copy that leads with it in its tail");
    t.send(&w2, m);
    assert_eq!(t.answer(m), second, "resent to a copy that leads with it in its tail");
}

/// R3: all or none. A `room.set` whose second row is `undefined` is
/// refused `unencodable` whole: no record, the slot's sequence and the
/// log end as before. A row nested 60 deep, past a room's row's 59, never
/// reaches the judge: the read refuses the room's value `TooDeep`
/// (spec/SURFACE.md 5.9, as built).
#[test]
fn r3_a_room_write_is_all_or_none() {
    let (mut j, _) = ready();
    let before = j.end();
    let n = j.ask(room_set(&[("x", int(1)), ("y", Value::Undefined)]));
    assert_eq!(j.answer(n), refused(n, UNENCODABLE));
    assert!(j.records().is_empty());
    assert_eq!(j.end(), before, "the log end as before the room write");
    let m = j.ask(set("x", &[], int(2)));
    assert_eq!(j.records(), vec![row_set(3, "x", &int(2))]);
    assert_eq!(j.answer(m), done(m, 3));
    let w = room_set(&[("x", int(1)), ("y", nested(60))]).bytes();
    assert_eq!(Reader::new(&w).ask_write(&mut Keys::new()).map(|_| ()), Err(wire::Refused::TooDeep));
}

/// A row nested `n` deep around an int.
fn nested(n: usize) -> Value {
    let mut v = int(1);
    for _ in 0..n {
        v = Value::Array(vec![v]);
    }
    v
}

/// R3's limit, stated exactly: a room write's value is one value, the
/// object of its rows, and a value nests at most 60 deep with that object
/// counting one. So a room's row nests at most 59 deep, where the same row
/// written alone nests 60 (spec/SURFACE.md 5.9, as built, stated at the
/// step's review).
#[test]
fn r3_a_room_s_row_nests_at_most_59_deep() {
    let read = |a: A| Reader::new(&a.bytes()).ask_write(&mut Keys::new()).map(|_| ());
    assert_eq!(read(room_set(&[("y", nested(59))])), Ok(()));
    assert_eq!(read(room_set(&[("y", nested(60))])), Err(wire::Refused::TooDeep));
    assert_eq!(read(set("y", &[], nested(60))), Ok(()), "the same row alone nests 60");
    let mut j = J::new();
    let n = j.ask(room_set(&[("y", nested(59))]));
    assert_eq!(j.records(), vec![row_set(1, "y", &nested(59))]);
    assert_eq!(j.through(1), vec![done(n, 1)]);
}

/// Gives `count` rows to room `P`, a batch for each 4,000, applied: the
/// next entry's index.
fn rows(j: &mut J, count: usize, mut index: u64) -> u64 {
    for k in 0..count {
        j.ask(set(&format!("r{k:05}"), &[], int(1)));
        if k % 4000 == 3999 {
            j.through(index);
            index += 1;
        }
    }
    if !count.is_multiple_of(4000) {
        j.through(index);
        index += 1;
    }
    index
}

/// R4: a room write whose records could never fit one empty batch is
/// refused `room-too-large`, decided whole: nothing written, and on a
/// first send no record.
#[test]
fn r4_a_room_too_large_for_any_batch_is_refused_whole() {
    let mut j = J::new();
    rows(&mut j, 40_000, 1);
    let before = j.end();
    let n = j.ask(room_remove());
    assert_eq!(j.answer(n), refused(n, ROOM_TOO_LARGE));
    assert!(j.records().is_empty(), "nothing written");
    assert_eq!(j.end(), before);
    assert_eq!(j.value("r00000"), Some(enc(&int(1))));
}

/// R4: one that fits only an empty batch, while the open batch holds
/// records, stops the step and is taken whole in the next batch; while
/// the batch before waits for its place it is answered `retry`.
#[test]
fn r4_a_room_write_that_fits_only_an_empty_batch_waits_for_one() {
    let mut j = J::new();
    let index = rows(&mut j, 5_000, 1);
    j.ask(A { room: Q, ..set("f", &[], Value::Bytes(vec![7; 900 << 10])) });
    let w = room_remove().bytes();
    let n = j.next;
    j.next += 1;
    j.send(&w, n);
    assert_eq!(j.fx.full, Some(0), "its removes do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it is judged");
    // While the batch before waits for its place: `retry`.
    j.seal_waits();
    j.ask(A { room: Q, ..set("g", &[], Value::Bytes(vec![7; 900 << 10])) });
    j.send(&w, n);
    assert_eq!(j.answer(n), (n, RETRY, None, None, false));
    j.place(index);
    j.commit(index);
    j.apply(index);
    j.through(index + 1);
    j.send(&w, n);
    assert_eq!(j.fx.full, None);
    assert_eq!(j.records().len(), 5_000, "one remove a row, alone in the next batch");
    assert_eq!(j.through(index + 2).last(), Some(&done(n, 10_000)), "Q's rows in a slot of their own");
    assert_eq!(j.value("r00000"), None);
}

/// R6: a room write sealed, then dropped before its commit
/// (`writer-judging.11`): its answer is `no-leader`, none of its records
/// stays, and the next `room.remove()` removes the rows as they were
/// before it.
#[test]
fn r6_a_dropped_room_write_leaves_none_of_its_records() {
    let (mut j, index) = ready();
    let before = j.end();
    let n = j.ask(room_set(&[("x", int(1))]));
    j.seal_waits();
    assert_eq!(j.drop_batch(), [refused(n, NO_LEADER)]);
    assert_eq!(j.end(), before, "the log end is built again without it");
    let m = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(3, "n"), row_remove(4, "o")], "the rows before it, not x");
    assert_eq!(j.through(index), vec![done(m, 4)]);
}

/// One whole-row write at the key of these steps, any count of them: a
/// set of `value`, or a remove with none. Its ask's number.
fn put_at(j: &mut J, steps: &[&str], value: Option<Value>) -> u64 {
    let rows: Vec<Step<'_>> = steps.iter().map(|s| Step::Text(s)).collect();
    let value = value.as_ref().map(enc);
    let ty = if value.is_some() { Type::Update } else { Type::Remove };
    let mut out = Vec::new();
    put_ask_write(&mut out, ty, &rows, &[], None, value.as_deref(), Guard::None);
    let n = j.next;
    j.next += 1;
    j.send(&out, n)
}

/// R2: a row applied, then removed in the open batch, is not held at the
/// log end, though it is still applied: `room.remove()` makes no record
/// for it (fixed at the review: plant the place's applied presence read
/// in place of its log end's).
#[test]
fn r2_a_row_removed_in_the_open_batch_is_not_held() {
    let (mut j, _) = ready();
    j.ask(A { what: Do::Plain(None), ..set("n", &[], Value::Null) });
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(3, "n"), row_remove(4, "o")], "o's remove alone, n's before it");
    assert_eq!(j.answer(n), done(n, 4));
}

/// R2: a row an earlier ask set and a later one removed, both in the open
/// batch, is in the overlay and not there at the log end: `room.remove()`
/// makes no record for it, so it logs one outcome record (fixed at the
/// review: plant the overlay's presence passed over).
#[test]
fn r2_a_row_set_then_removed_in_the_open_batch_is_not_held() {
    let mut j = J::new();
    j.ask(set("c", &[], int(3)));
    j.ask(A { what: Do::Plain(None), ..set("c", &[], Value::Null) });
    let n = j.ask(room_remove());
    let nothing = (3, P.into(), vec!["RoomNothing".into()], None);
    assert_eq!(j.records(), vec![row_set(1, "c", &int(3)), row_remove(2, "c"), nothing]);
    assert_eq!(j.answer(n), done(n, 3));
}

/// R2: a room's rows are the keys of exactly two steps whose first is the
/// room's: the room's own key, one of three steps and one of another
/// partition whose step begins with the room's stay (fixed at the review:
/// plant the count of two steps not checked).
#[test]
fn r2_only_a_key_of_two_steps_is_a_row_of_the_room() {
    let mut j = J::new();
    put_at(&mut j, &[P], Some(int(1)));
    put_at(&mut j, &[P, "x", "y"], Some(int(2)));
    put_at(&mut j, &[P, "a"], Some(int(3)));
    put_at(&mut j, &["pq", "a"], Some(int(4)));
    j.through(1);
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(4, "a")], "one remove, of [p, a]");
    assert_eq!(j.answer(n), done(n, 4));
}

/// R4: a `room.set` whose rows fit what is left of the batch by their
/// bytes, but not by the records they make, stops the step with nothing
/// of it judged, and the open batch stays within its cap (fixed at the
/// review: plant the sets reckoned at one record's most and the change's
/// bytes).
#[test]
fn r4_a_room_set_is_reckoned_by_its_records() {
    let mut j = J::new();
    let rows: Vec<(String, Value)> = (0..1000).map(|k| (format!("k{k:03}"), int(1))).collect();
    let fill = (1usize << 20) - 30_000 - 200;
    j.ask(A { room: Q, ..set("f", &[], Value::Bytes(vec![7; fill])) });
    j.ask(A { what: Do::Room(Some(Value::Object(rows))), ..set("", &[], Value::Null) });
    assert_eq!(j.fx.full, Some(0), "its records do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it judged");
    assert!(j.g.open().0.len() <= 1 << 20, "the open batch within its cap");
}

/// A resend of a room write taken, and of a merge taken, before the
/// commit is a repeat: no record more, and the answer the first's (fixed
/// at the review: plant the stream left unnoted at a merge's or a room
/// write's end).
#[test]
fn a_resent_room_write_or_merge_is_a_repeat() {
    let (mut j, index) = ready();
    let w = room_set(&[("x", int(1))]).bytes();
    let n = j.next;
    j.next += 1;
    j.send(&w, n);
    let count = j.records().len();
    j.send(&w, n);
    assert_eq!(j.records().len(), count, "a room write's resend is a repeat");
    let w = merge("o", obj(&[("b", int(2))])).bytes();
    let m = j.next;
    j.next += 1;
    j.send(&w, m);
    let count = j.records().len();
    j.send(&w, m);
    assert_eq!(j.records().len(), count, "a merge's resend is a repeat");
    let sent = j.through(index);
    assert_eq!(sent.iter().rfind(|a| a.0 == n), Some(&done(n, 5)));
    assert_eq!(sent.iter().rfind(|a| a.0 == m), Some(&done(m, 6)));
}

/// M1: a merge on a row that is an array, null or a text is `conflict`
/// with the row's version, nothing logged (fixed at the review: plant
/// `conflict` only on a number).
#[test]
fn m1_a_merge_on_an_array_null_or_text_is_conflict() {
    let mut j = J::new();
    j.ask(set("arr", &[], Value::Array(vec![int(1)])));
    j.ask(set("nul", &[], Value::Null));
    j.ask(set("txt", &[], Value::Text("hi".into())));
    j.through(1);
    for (row, seq) in [("arr", 1), ("nul", 2), ("txt", 3)] {
        let n = j.ask(merge(row, obj(&[("x", int(1))])));
        assert_eq!(j.answer(n), conflict(n, seq), "{row}");
        assert!(j.records().is_empty(), "{row}");
    }
}

/// M1: a merge on a row an earlier ask set in the open batch reads it at
/// the log end, an object, so it is a field set a key; on a row removed in
/// the open batch, the whole row.
#[test]
fn m1_a_merge_reads_its_row_at_the_log_end() {
    let (mut j, index) = ready();
    j.ask(set("n", &[], obj(&[("z", int(0))])));
    j.ask(merge("n", obj(&[("y", int(1))])));
    assert_eq!(j.records()[1], field(4, "n", "y", &int(1)));
    j.ask(A { what: Do::Plain(None), ..set("o", &[], Value::Null) });
    j.ask(merge("o", obj(&[("y", int(1))])));
    assert_eq!(j.records()[3], row_set(6, "o", &obj(&[("y", int(1))])));
    j.through(index);
    assert_eq!(j.value("n"), Some(enc(&obj(&[("z", int(0)), ("y", int(1))]))));
    assert_eq!(j.value("o"), Some(enc(&obj(&[("y", int(1))]))));
}

/// A row a `room.set` gives, or a key a merge sets, that holds bytes is
/// known to: a field write below those bytes by a name, in the open batch
/// after it, is refused `bad-shape` (`shape-rule.3`), its value read
/// through the tail. Each set's value is the ask's own bytes, given apart
/// from its key, so whether it holds bytes is read from it (fixed at the
/// review, with the one copy of CP2: plant the flag false).
#[test]
fn a_set_given_apart_that_holds_bytes_is_read_below_them() {
    let blob = obj(&[("b", Value::Bytes(vec![1, 2, 3]))]);
    let mut j = J::new();
    j.ask(room_set(&[("r", blob.clone()), ("s", int(1))]));
    let n = j.ask(set("r", &["b", "x"], int(1)));
    assert_eq!(j.answer(n), refused(n, BAD_SHAPE), "below a room's row's bytes");
    let (mut j, _) = ready();
    j.ask(merge("o", blob));
    let n = j.ask(set("o", &["b", "x"], int(1)));
    assert_eq!(j.answer(n), refused(n, BAD_SHAPE), "below a merged key's bytes");
}

/// 5.12's W1, the kernel's side of the client's bound: a merge is
/// reckoned a record a key (`merge_most`: a record's most and its change,
/// and for each key a record's most, the row key's bytes and 2) against an
/// empty batch's room, 2^20 less 55. At it, taken, its 2,000 records in
/// one batch; one byte past it, `too-large`, nothing logged. The client
/// reckons it the same way (`client/test/write.test.ts`, W1).
#[test]
fn w1_a_merge_at_an_empty_batch_s_room_is_taken_and_one_byte_past_is_too_large() {
    const ROOM: usize = (1 << 20) - 55;
    let operand = |n: usize| {
        let small = (1..2000).map(|k| (format!("k{k}"), int(k)));
        Value::Object(small.chain([("pad".to_string(), Value::Text("x".repeat(n)))]).collect())
    };
    let most = |n: usize| {
        let bytes = merge("o", operand(n)).bytes();
        let mut keys = Keys::new();
        let w = Reader::new(&bytes).ask_write(&mut keys).expect("a test's write reads strictly");
        52 + w.change.bytes().len() + 2000 * (52 + w.change.rows().bytes().len() + 2)
    };
    let n = 1_000_000 + ROOM - most(1_000_000);
    assert_eq!(most(n), ROOM);
    let (mut j, index) = ready();
    let past = j.ask(merge("o", operand(n + 1)));
    assert_eq!(j.answer(past).1, TOO_LARGE, "one byte past");
    assert!(j.records().is_empty(), "nothing logged");
    let at = j.ask(merge("o", operand(n)));
    assert_eq!(j.records().len(), 2000, "a record a key");
    assert_eq!(j.through(index), vec![done(at, 2002)], "taken at the bound");
}

/// Runs this test binary again with `id` off, the tests named, and
/// expects each to fail.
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

/// Gate 10: `room-write.1` off makes no remove.
#[cfg(feature = "switch")]
#[test]
fn r1_r2_room_write_1_switched_off_bites() {
    bites(
        "room-write.1",
        &[
            "r1_a_room_set_on_a_full_room_removes_the_rows_not_given",
            "r2_a_room_remove_removes_every_row_held",
            "r6_a_dropped_room_write_leaves_none_of_its_records",
        ],
    );
}

/// Gate 10: `room-write.2` off refuses `too-large`, the plain write's name.
#[cfg(feature = "switch")]
#[test]
fn r4_room_write_2_switched_off_bites() {
    bites("room-write.2", &["r4_a_room_too_large_for_any_batch_is_refused_whole"]);
}

/// `writer-judging.6` off puts nothing back: R3's first row stays logged.
#[cfg(feature = "switch")]
#[test]
fn r3_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", &["r3_a_room_write_is_all_or_none"]);
}

/// `writer-judging.11` off keeps a dropped batch's records.
#[cfg(feature = "switch")]
#[test]
fn r6_writer_judging_11_switched_off_bites() {
    bites("writer-judging.11", &["r6_a_dropped_room_write_leaves_none_of_its_records"]);
}

/// Gate 10: `field-records.1` off logs the operand as a whole-row set and
/// reckons it as a plain write.
#[cfg(feature = "switch")]
#[test]
fn m1_field_records_1_switched_off_bites() {
    bites(
        "field-records.1",
        &["m1_a_merge_on_an_object_is_a_field_record_a_key", "m1_a_merge_is_reckoned_by_its_records"],
    );
}

// S1 and S2 (spec/SURFACE.md 5.12, item 1): a merge's field sets are
// judged on the merge's one read of its row, and the walk folds a run of
// one-step field sets on an object in one pass, so a merge costs about
// its keys and the next read of the row about its keys too.

/// S1: a merge of 64 keys on a row applied that holds them folds no field
/// change in its own step, where each of its sets read the row before
/// (63 changes folded, one by one: plant the read back in the judge); and
/// the next write on the row folds the 64 sets as one run, one copy of the
/// row.
#[cfg(feature = "tally")]
#[test]
fn s1_a_merge_folds_none_of_its_sets_and_the_next_read_folds_them_as_one_run() {
    let row = |r: i32| Value::Object((0..64).map(|k| (format!("k{k:02}"), obj(&[("a", int(k + r))]))).collect());
    let mut j = J::new();
    j.ask(set("o", &[], row(0)));
    j.through(1);
    let t = j.g.tally();
    let n = j.ask(merge("o", row(1)));
    assert_eq!(j.waiting(), vec![done(n, 65)], "taken, its sets one record a key");
    let u = j.g.tally();
    assert_eq!(u.ends_folded - t.ends_folded, 0, "the merge's step folds none of its own sets");
    let n = j.ask(set("o", &["k00", "a"], int(9)));
    assert_eq!(j.waiting().last(), Some(&done(n, 66)));
    let w = j.g.tally();
    assert_eq!((w.ends_folded - u.ends_folded, w.ends_runs - u.ends_runs), (64, 1), "one run of 64 sets");
    j.through(2);
    let mut want = row(1);
    if let Value::Object(fields) = &mut want {
        fields[0].1 = obj(&[("a", int(9))]);
    }
    assert_eq!(j.value("o"), Some(enc(&want)));
}

/// S2's row before its merge.
fn s2_row() -> Value {
    obj(&[("a", int(1)), ("s", int(2)), ("keep", int(3))])
}

/// S2's merge: a number and a text on keys the row holds, a key added,
/// `undefined` on a key the row does not hold, and a key set to what it
/// holds.
fn s2_merge() -> A {
    let text = Value::Text("text".into());
    merge("o", obj(&[("a", int(10)), ("s", text), ("add", obj(&[])), ("u", Value::Undefined), ("keep", int(3))]))
}

/// One ask on the row `[P, o]` at `path`: a set of `value` under `guard`,
/// or with `add` an `op.incr` of it.
fn s2_ask(j: &mut J, path: &[&str], value: &Value, guard: Guard<'_>, add: bool) -> u64 {
    let rows = [Step::Text(P), Step::Text("o")];
    let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
    let mut w = Vec::new();
    if add {
        put_ask_op_write(&mut w, false, &rows, &path, &enc(value), guard, Op::Add);
    } else {
        put_ask_write(&mut w, Type::Update, &rows, &path, None, Some(&enc(value)), guard);
    }
    let number = j.next;
    j.next += 1;
    j.send(&w, number)
}

/// S2: what writes after the merge read at the log end is the merged row.
/// `z`: a key an earlier write set to that number, which the merge leaves.
fn s2_reads_the_merged_row(j: &mut J, z: Option<i32>, case: &str) {
    let code = |j: &J, n: u64| j.answer(n).1;
    let last = |j: &J| j.records().last().map(|r| (r.2.clone(), r.3.clone()));
    // An op on a key the merge set to a number adds to that number.
    let n = s2_ask(j, &["a"], &int(5), Guard::None, true);
    assert_eq!(code(j, n), 0, "{case}: the op taken");
    assert_eq!(last(j), Some((vec!["a".into()], Some(enc(&int(15))))), "{case}: 10 and 5");
    if let Some(z) = z {
        let n = s2_ask(j, &["z"], &int(1), Guard::None, true);
        assert_eq!(code(j, n), 0, "{case}: the op on z taken");
        assert_eq!(last(j), Some((vec!["z".into()], Some(enc(&int(z + 1))))), "{case}: z as the write before set it");
    }
    // A field write below a key the merge set to a text.
    let n = s2_ask(j, &["s", "x"], &int(1), Guard::None, false);
    assert_eq!(code(j, n), BAD_SHAPE, "{case}: below the merged text");
    // A key the merge added is there; one it set to `undefined` is not.
    let n = s2_ask(j, &["add"], &int(1), Guard::Absent, false);
    assert_eq!(code(j, n), CONFLICT, "{case}: the added key is there");
    let n = s2_ask(j, &["u"], &int(1), Guard::Present, false);
    assert_eq!(code(j, n), CONFLICT, "{case}: undefined on a key not held adds nothing");
    let n = s2_ask(j, &["add"], &int(2), Guard::Present, false);
    assert_eq!(code(j, n), 0, "{case}: present on the added key");
    let n = s2_ask(j, &["u"], &int(2), Guard::Absent, false);
    assert_eq!(code(j, n), 0, "{case}: absent on the key undefined left out");
    // The key the merge set to what it held is held still.
    let n = s2_ask(j, &["keep"], &int(1), Guard::Present, false);
    assert_eq!(code(j, n), 0, "{case}: keep still held");
}

/// S2: a write after a merge reads the merged row at the log end, before
/// the apply: on a row applied, on a row in the overlay, with field writes
/// before the merge in the open batch (one on a key the merge sets again),
/// with the merge's batch sealed and held through the door, and after a
/// cut, where the walk's index is made again. Planted: a run's folded row
/// dropped, so the row before the run is read; a run's sets folded last
/// first.
#[test]
fn s2_a_write_after_a_merge_reads_the_merged_row() {
    // On a row applied.
    let mut j = J::new();
    j.ask(set("o", &[], s2_row()));
    j.through(1);
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, None, "applied");
    // On a row in the overlay, made earlier in the open batch.
    let mut j = J::new();
    j.ask(set("o", &[], s2_row()));
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, None, "overlay");
    // Field writes before the merge in the open batch.
    let mut j = J::new();
    j.ask(set("o", &[], s2_row()));
    j.through(1);
    j.ask(set("o", &["a"], int(100)));
    j.ask(set("o", &["z"], int(50)));
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, Some(50), "writes before");
    // The merge's batch sealed, held through the door.
    let mut j = J::new();
    j.ask(set("o", &[], s2_row()));
    j.through(1);
    j.ask(set("o", &["z"], int(7)));
    j.ask(s2_merge());
    j.seal_waits();
    s2_reads_the_merged_row(&mut j, Some(7), "sealed");
    // After a cut: the merge's batch placed, the one after it dropped, so
    // the read folds every record from the applied row, the writes before
    // the merge in the same run as its sets.
    let mut j = J::new();
    j.ask(set("o", &[], s2_row()));
    j.through(1);
    j.ask(set("o", &["a"], int(100)));
    j.ask(set("o", &["z"], int(7)));
    j.ask(s2_merge());
    j.seal(2);
    j.ask(set("p", &[], int(1)));
    j.seal_waits();
    j.drop_batch();
    s2_reads_the_merged_row(&mut j, Some(7), "after a cut");
}

/// The last record of the open batch: its field path and value.
fn last(j: &J) -> Option<(Vec<String>, Option<Vec<u8>>)> {
    j.records().last().map(|r| (r.2.clone(), r.3.clone()))
}

/// S2: the record right after a run, in the same fold, is folded too: a
/// whole-row set the walk meets after the merge's run, with no read
/// between (the write before the merge keeps a fold, so the next read
/// folds the run and the set from it). Fixed at the speed items' review:
/// planted, the walk skipping the record after a run
/// (`i = i.saturating_sub(m)` in `Ends::fold`) turns it red, where the
/// suite was green on it.
#[test]
fn s2_a_whole_row_set_right_after_a_run_is_folded() {
    let mut j = J::new();
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    j.through(1);
    j.ask(set("o", &["z"], int(7)));
    j.ask(merge("o", obj(&[("a", int(10)), ("b", int(2))])));
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    let n = s2_ask(&mut j, &["a"], &int(5), Guard::None, true);
    assert_eq!(j.answer(n).1, 0, "the op taken");
    assert_eq!(last(&j), Some((vec!["a".into()], Some(enc(&int(6))))), "the whole-row set after the run: 1 and 5");
}

/// A group whose row `o`, `{ a: 1, n: {} }` applied, took a merge and then
/// the write `after`, in a batch placed, the batch after it dropped: a cut,
/// so the next read folds every record from the applied row in one walk,
/// the merge's run and the record right after it.
fn after_a_run_past_a_cut(after: A) -> J {
    let mut j = J::new();
    j.ask(set("o", &[], obj(&[("a", int(1)), ("n", obj(&[]))])));
    j.through(1);
    j.ask(merge("o", obj(&[("a", int(10)), ("b", int(2))])));
    j.ask(after);
    j.seal(2);
    j.ask(set("p", &[], int(1)));
    j.seal_waits();
    j.drop_batch();
    j
}

/// S2, past a cut: a field write two steps deep right after the run is
/// folded. Planted as above, red.
#[test]
fn s2_past_a_cut_a_deeper_write_right_after_a_run_is_folded() {
    let mut j = after_a_run_past_a_cut(set("o", &["n", "x"], int(1)));
    let n = s2_ask(&mut j, &["n", "x"], &int(2), Guard::Present, false);
    assert_eq!(j.answer(n).1, 0, "n.x is there");
    let n = s2_ask(&mut j, &["a"], &int(5), Guard::None, true);
    assert_eq!(j.answer(n).1, 0, "the op taken");
    assert_eq!(last(&j), Some((vec!["a".into()], Some(enc(&int(15))))), "the run folded before it");
}

/// S2, past a cut: a field remove right after the run is folded. Planted
/// as above, red.
#[test]
fn s2_past_a_cut_a_field_remove_right_after_a_run_is_folded() {
    let mut j = after_a_run_past_a_cut(A { what: Do::Plain(None), ..set("o", &["a"], Value::Null) });
    let n = s2_ask(&mut j, &["a"], &int(1), Guard::Absent, false);
    assert_eq!(j.answer(n).1, 0, "a is not there");
    let n = s2_ask(&mut j, &["b"], &int(1), Guard::Present, false);
    assert_eq!(j.answer(n).1, 0, "b, the run's, is");
}

/// S2: a set at a number step is never a run's name, though its step is
/// one step deep: the walk folds it by `set_at`, as field `0`, and the
/// sets after it as a run. Past a cut, so one walk folds the three. Fixed
/// at the speed items' review: planted, the walk reading the step's
/// number as a text's length (the step's tag not checked), so field `0`
/// is written as a field named by the empty text, turns it red, where the
/// suite was green on it.
#[test]
fn s2_a_number_step_is_never_a_run_s_name() {
    let mut j = J::new();
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    j.through(1);
    let rows = [Step::Text(P), Step::Text("o")];
    let mut w = Vec::new();
    put_ask_write(&mut w, Type::Update, &rows, &[Step::Number(0)], None, Some(&enc(&int(5))), Guard::None);
    let number = j.next;
    j.next += 1;
    j.send(&w, number);
    assert_eq!(j.answer(number).1, 0, "the set at a number step taken");
    j.ask(set("o", &["b"], int(2)));
    j.ask(set("o", &["c"], int(3)));
    j.seal(2);
    j.ask(set("p", &[], int(1)));
    j.seal_waits();
    j.drop_batch();
    let n = s2_ask(&mut j, &["0"], &int(1), Guard::Present, false);
    assert_eq!(j.answer(n).1, 0, "field 0 is there");
    let n = s2_ask(&mut j, &[""], &int(1), Guard::Absent, false);
    assert_eq!(j.answer(n).1, 0, "no field named by the empty text");
    let n = s2_ask(&mut j, &["c"], &int(1), Guard::Present, false);
    assert_eq!(j.answer(n).1, 0, "the run after it folded");
}
