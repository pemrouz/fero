//! Writes the leader expands into records of their own (spec/SURFACE.md
//! 5.9, "The tests, written before the code"), through the door:
//!
//! - M1: a merge (`field-records.1`): on a row that is an object, one
//!   field set a key of its operand, in its order, in one entry, all or
//!   none; on a missing row, the whole row; on a number, `conflict`; its
//!   size reckoned per key;
//! - gate 10: `field-records.1` switched off in a copy of this binary
//!   turns M1 red.
//!
//! Every ask is in stream 1, numbered from 1 by the harness, with the
//! number before it 0, so no gap is ever met.

use kernel::judge::{BAD_KEY, CONFLICT};
use kernel::{Answer, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_write, AskParts, Guard, Item};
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
}

/// One write of an ask on the row `[P, row]` at `path`.
#[derive(Clone, Debug)]
struct A {
    row: String,
    path: Vec<String>,
    what: Do,
    guard: Option<u64>,
}

fn set(row: &str, path: &[&str], value: Value) -> A {
    A { row: row.into(), path: path.iter().map(|s| s.to_string()).collect(), what: Do::Plain(Some(value)), guard: None }
}

fn merge(row: &str, operand: Value) -> A {
    A { what: Do::Merge(operand), ..set(row, &[], Value::Null) }
}

impl A {
    /// With a `version` guard of sequence `seq`.
    fn guard(self, seq: u64) -> A {
        A { guard: Some(seq), ..self }
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16.
    fn bytes(&self) -> Vec<u8> {
        let rows = [Step::Text(P), Step::Text(&self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let guard = self.guard.map_or(Guard::None, |s| Guard::Version(v(s)));
        let mut out = Vec::new();
        match &self.what {
            Do::Plain(value) => {
                let value = value.as_ref().map(enc);
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
            }
            Do::Merge(operand) => put_ask_op_write(&mut out, false, &rows, &path, &enc(operand), guard, Op::Merge),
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
        let mut j =
            J { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), entries: Vec::new(), waits: None, next: 1 };
        #[cfg(feature = "switch")]
        if let Some(id) = std::env::var_os(OFF) {
            rule::switch_off(id.to_str().unwrap());
        }
        j.g.step(&mut j.c, Input::Gained { term: 1, tail: &[] }, &mut j.fx);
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
                    (rec.seq, rows[1].clone(), texts(change.path()), change.value().map(<[u8]>::to_vec))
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
