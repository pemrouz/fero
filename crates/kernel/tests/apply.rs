//! The apply from bytes and the fold (DESIGN 2.2, 2.3, 3.6; the
//! leader-path page's E7 and E11), as step B4 builds them, through the
//! door:
//!
//! - a whole-row set makes a row, and a later one finds its place through
//!   the key index; a remove takes the row out; a record on a key with no
//!   row changes nothing;
//! - every edit law `wire`'s tests pin by hand, now applied to a stored
//!   row, each giving `set_at`'s or `remove_at`'s row, and the version
//!   moving even when the value does not; a refused edit changes nothing;
//! - a same-length write through an array index, and one of a leaf that
//!   would nest past 60, each giving `set_at`'s row or refusal (2.3);
//! - wide rows and long rows;
//! - a seeded run against a plain model of rows;
//! - after every entry, every place's log end at its applied state, as a
//!   follower keeps it;
//! - the head checks, each a named kernel fault.

extern crate alloc;

use alloc::collections::BTreeMap;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::chunks::CHUNK;
use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Type};
use wire::edit::{remove_at, set_at, Edit, Step};
use wire::record::{put_change_record, put_outcome_record, Numbers, Outcome};
use wire::value::{put_value, Value, DEPTH_MAX};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const RES: [u8; 16] = [7; 16];
const OPTS: GroupOpts = GroupOpts { resource: RES, group: 3, slots: 16, held: (0, 16), key: kernel::index::Key::FIXED };
const NUMBERS: Numbers = Numbers { stream: 9, number: 1, floor: 0 };

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn t(s: &str) -> Value {
    Value::Text(s.to_string())
}

fn n(i: i32) -> Value {
    Value::Int(i)
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn arr(items: &[Value]) -> Value {
    Value::Array(items.to_vec())
}

fn s(name: &str) -> Step<'_> {
    Step::Text(name)
}

const U: Value = Value::Undefined;

/// A row key's bytes as a place holds them: the list of its steps, its
/// count first (SHAPES 5.1 field 2).
fn key_bytes(rows: &[Step<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, rows);
    out
}

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

/// One record of a batch.
#[derive(Clone, Debug)]
enum Rec<'a> {
    /// An update: a whole-row set when the path is empty.
    Set(Vec<Step<'a>>, Vec<Step<'a>>, Vec<u8>),
    /// A remove: a whole row's when the path is empty.
    Remove(Vec<Step<'a>>, Vec<Step<'a>>),
    /// An outcome with no change: a remove of nothing.
    Nothing(Vec<Step<'a>>),
    /// An insert.
    Insert(Vec<Step<'a>>, Vec<u8>),
}

/// Appends `r` to an open batch, with sequence `seq`.
fn put(out: &mut Vec<u8>, seq: u64, r: &Rec<'_>) {
    let mut keys = Keys::new();
    let mut bytes = Vec::new();
    let (ty, rows, path, value) = match r {
        Rec::Set(rows, path, value) => (Type::Update, rows, &path[..], Some(&value[..])),
        Rec::Remove(rows, path) => (Type::Remove, rows, &path[..], None),
        Rec::Insert(rows, value) => (Type::Insert, rows, &[][..], Some(&value[..])),
        Rec::Nothing(rows) => {
            put_steps(&mut bytes, rows);
            let steps = Reader::new(&bytes).steps().expect("a row key reads");
            put_outcome_record(out, seq, &NUMBERS, &steps, Outcome::Nothing);
            return;
        }
    };
    put_change(&mut bytes, rows, path, None, value);
    let change = Reader::new(&bytes).change(ty, false, &mut keys).expect("a change reads");
    put_change_record(out, seq, &NUMBERS, &change);
}

/// One group on one copy, fed committed entries in order, as a follower.
struct Run {
    g: Group,
    c: Chunks,
    fx: Effects,
    index: u64,
    next: u64,
    term: u64,
    seq: u64,
}

impl Run {
    fn new() -> Run {
        Run { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), index: 0, next: 1, term: 1, seq: 0 }
    }

    /// The next batch's bytes, as a leader of term `term` seals it, each
    /// record stamped with the next sequence.
    fn batch(&mut self, recs: &[Rec<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        begin(&mut out);
        for r in recs {
            self.seq += 1;
            put(&mut out, self.seq, r);
        }
        let head = Head { resource: RES, group: OPTS.group, term: self.term, base: self.next, time: 0 };
        seal(&mut out, &head, u32::try_from(recs.len()).unwrap()).unwrap();
        out
    }

    /// Applies `data` as the next entry. A follower keeps no log-end facts
    /// apart from the applied ones, so after each entry every place's log
    /// end is its applied version and presence.
    fn step(&mut self, data: &[u8]) {
        self.index += 1;
        let e = Entry { index: self.index, term: self.term, data };
        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);
        for k in 0..self.c.count() {
            for at in 0..CHUNK {
                let row = Chunks::row(k, at);
                let p = self.c.place(row);
                let (end, applied) = ((p.end(), p.here_at_end()), (p.applied(), p.here_applied()));
                assert_eq!(end, applied, "entry {}: row {row}'s log end is not its applied state", self.index);
            }
        }
    }

    /// Applies one batch of `recs` and gives the notices it made.
    fn apply(&mut self, recs: &[Rec<'_>]) -> u32 {
        let data = self.batch(recs);
        self.step(&data);
        self.next += u64::try_from(recs.len()).unwrap();
        self.fx.made
    }

    /// Each row there: its key's bytes, its version, its value's bytes.
    fn rows(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, b| out.push((k.to_vec(), v, b.to_vec())));
        out
    }

    /// The row at `key`, as a version and a value read strictly.
    fn row(&self, key: &[Step<'_>]) -> Option<(Version, Value)> {
        let k = key_bytes(key);
        let found: Vec<_> = self.rows().into_iter().filter(|(rk, _, _)| *rk == k).collect();
        assert!(found.len() <= 1, "one row a key: {found:?}");
        found.into_iter().next().map(|(_, v, b)| (v, Reader::new(&b).value_tree().expect("a row reads strictly")))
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

const K1: [Step<'static>; 1] = [Step::Text("k1")];
const K2: [Step<'static>; 2] = [Step::Text("p"), Step::Number(2)];

fn set<'a>(rows: &[Step<'a>], path: &[Step<'a>], value: &Value) -> Rec<'a> {
    Rec::Set(rows.to_vec(), path.to_vec(), enc(value))
}

fn remove<'a>(rows: &[Step<'a>], path: &[Step<'a>]) -> Rec<'a> {
    Rec::Remove(rows.to_vec(), path.to_vec())
}

// ---- rows made, found and taken out ----

#[test]
fn a_whole_set_makes_a_row_and_a_later_one_finds_its_place() {
    let mut run = Run::new();
    assert_eq!(run.apply(&[set(&K1, &[], &obj(&[("a", n(1))]))]), 1);
    assert_eq!(run.g.applied(), 1);
    assert_eq!(run.row(&K1), Some((v(1), obj(&[("a", n(1))]))));
    // A second set of the same key finds its place: still one row. A key
    // of two steps is a row of its own.
    assert_eq!(run.apply(&[set(&K1, &[], &t("x")), set(&K2, &[], &n(5))]), 2);
    assert_eq!(run.row(&K1), Some((v(2), t("x"))));
    assert_eq!(run.row(&K2), Some((v(3), n(5))));
    assert_eq!(run.rows().len(), 2);
    assert_eq!(run.rows()[1].0, key_bytes(&K2), "the key is the row key's list, its count first");
    assert_eq!(run.g.applied(), 2);
}

#[test]
fn a_remove_takes_the_row_out_and_a_set_brings_it_back() {
    let mut run = Run::new();
    run.apply(&[set(&K1, &[], &obj(&[("a", n(1))]))]);
    assert_eq!(run.apply(&[remove(&K1, &[])]), 1);
    assert_eq!(run.row(&K1), None);
    // A record on the row that is not there changes nothing, not even its
    // version: a remove, a field write, a field remove.
    assert_eq!(run.apply(&[remove(&K1, &[]), set(&K1, &[s("a")], &n(2)), remove(&K1, &[s("a")])]), 0);
    assert_eq!(run.row(&K1), None);
    assert_eq!(run.apply(&[set(&K1, &[], &n(7))]), 1);
    assert_eq!(run.row(&K1), Some((v(6), n(7))));
    assert_eq!(run.rows().len(), 1, "the key kept its one place");
}

#[test]
fn a_record_on_a_key_never_set_changes_nothing() {
    let mut run = Run::new();
    assert_eq!(run.apply(&[set(&K1, &[s("a")], &n(1)), remove(&K1, &[s("a")]), remove(&K1, &[])]), 0);
    assert!(run.rows().is_empty());
    // The key still gets one place at its first whole-row set.
    assert_eq!(run.apply(&[set(&K1, &[], &n(1)), set(&K1, &[], &n(2))]), 2);
    assert_eq!(run.row(&K1), Some((v(5), n(2))));
}

#[test]
fn an_outcome_takes_an_offset_and_makes_no_notice() {
    let mut run = Run::new();
    // The outcome counts as a record: the next batch starts one past it,
    // which the head check would refuse were it not counted.
    assert_eq!(run.apply(&[Rec::Nothing(K1.to_vec()), set(&K2, &[], &n(1))]), 1);
    assert_eq!(run.apply(&[set(&K2, &[], &n(2))]), 1);
    assert_eq!(run.row(&K2), Some((v(3), n(2))));
    assert_eq!(run.row(&K1), None);
}

#[test]
fn an_empty_entry_moves_the_applied_index_only() {
    let mut run = Run::new();
    run.step(&[]);
    assert_eq!((run.g.applied(), run.fx.made), (1, 0));
    assert_eq!(run.apply(&[set(&K1, &[], &n(1))]), 1);
    assert_eq!(run.g.applied(), 2);
}

/// The records a group applied, outcome records among them, and none for
/// an empty entry (spec/SHELL.md 2.15, as built at HT4, pick 15).
#[test]
fn a_group_counts_the_records_it_applied() {
    let mut run = Run::new();
    assert_eq!(run.g.records(), 0);
    run.step(&[]);
    assert_eq!(run.g.records(), 0, "an empty entry holds no record");
    run.apply(&[Rec::Nothing(K1.to_vec()), set(&K2, &[], &n(1))]);
    run.apply(&[set(&K1, &[], &n(1)), set(&K2, &[], &n(2)), set(&K1, &[], &n(3))]);
    assert_eq!(run.g.records(), 5);
}

// ---- the edit laws through the store ----

/// What a field edit on a stored row gives.
#[derive(Clone, Debug, PartialEq)]
enum Want {
    /// The row is this; the version moved.
    Row(Value),
    /// The row is as it was; the version moved.
    Same,
    /// Refused: the row and its version are as they were, and no notice.
    Nothing,
}

/// Sets `row` whole, then folds one field edit on it: `new` at `path`, or
/// a remove at `path` when `new` is none. Checks what the store holds
/// against `want`, and against `wire`'s edits on the same bytes.
fn edit_case(what: &str, row: &Value, path: &[Step<'_>], new: Option<&Value>, want: &Want) {
    let mut run = Run::new();
    run.apply(&[set(&K1, &[], row)]);
    let rec = match new {
        Some(value) => set(&K1, path, value),
        None => remove(&K1, path),
    };
    let made = run.apply(&[rec]);
    let mut out = Vec::new();
    let edit = match new {
        Some(value) => set_at(&enc(row), path, &enc(value), &mut out),
        None => remove_at(&enc(row), path, &mut out),
    };
    let stored = run.rows();
    let bytes = stored.first().map(|(_, _, b)| b.clone());
    match want {
        Want::Row(after) => {
            assert_eq!((made, run.row(&K1)), (1, Some((v(2), after.clone()))), "{what}");
            assert_eq!(edit, Ok(Edit::Changed), "{what}");
            assert_eq!(bytes, Some(out), "{what}: the store holds set_at's bytes");
        }
        Want::Same => {
            assert_eq!((made, run.row(&K1)), (1, Some((v(2), row.clone()))), "{what}");
            assert_eq!(edit, Ok(Edit::Same), "{what}");
            assert_eq!(bytes, Some(enc(row)), "{what}");
        }
        Want::Nothing => {
            assert_eq!((made, run.row(&K1)), (0, Some((v(1), row.clone()))), "{what}");
            assert!(edit.is_err(), "{what}: {edit:?}");
            assert_eq!(bytes, Some(enc(row)), "{what}");
        }
    }
}

#[test]
fn the_edit_laws_hold_through_the_store() {
    use Want::{Nothing, Row, Same};
    let a1 = obj(&[("a", n(1))]);
    // A write that leaves the leaf as it was moves the version only.
    edit_case("undefined to a missing field", &a1, &[s("b")], Some(&U), &Same);
    edit_case("undefined below a missing field", &a1, &[s("b"), s("c")], Some(&U), &Same);
    edit_case("undefined over a value", &a1, &[s("a")], Some(&U), &Row(obj(&[("a", U)])));
    let row = obj(&[("a", n(1)), ("b", t("x")), ("c", Value::Null), ("d", Value::Bool(true)), ("o", obj(&[]))]);
    edit_case("the same int", &row, &[s("a")], Some(&n(1)), &Same);
    edit_case("the same text", &row, &[s("b")], Some(&t("x")), &Same);
    edit_case("the same null", &row, &[s("c")], Some(&Value::Null), &Same);
    edit_case("the same boolean", &row, &[s("d")], Some(&Value::Bool(true)), &Same);
    edit_case("an equal object is a write", &row, &[s("o")], Some(&obj(&[])), &Row(row.clone()));
    let a2 = obj(&[("a", n(2)), ("b", t("x")), ("c", Value::Null), ("d", Value::Bool(true)), ("o", obj(&[]))]);
    edit_case("an int over an int, in place", &row, &[s("a")], Some(&n(2)), &Row(a2));
    // A remove of a field that holds undefined, or none, removes nothing.
    let row = obj(&[("a", U), ("b", n(1)), ("c", n(2))]);
    edit_case("a remove of undefined", &row, &[s("a")], None, &Same);
    edit_case("a remove of a missing field", &row, &[s("z")], None, &Same);
    edit_case("a remove below a value", &row, &[s("b"), s("x")], None, &Same);
    edit_case("a remove of a value", &row, &[s("b")], None, &Row(obj(&[("a", U), ("c", n(2))])));
    let deep = obj(&[("p", obj(&[("q", n(1)), ("r", n(2))])), ("s", n(3))]);
    let want = obj(&[("p", obj(&[("r", n(2))])), ("s", n(3))]);
    edit_case("a remove deeper", &deep, &[s("p"), s("q")], None, &Row(want));
    // A parent that is not an object becomes a clean one.
    for parent in [n(1), Value::Null, U, Value::Bool(false), t("xy"), t("")] {
        let row = obj(&[("a", parent)]);
        edit_case(
            "a parent not an object",
            &row,
            &[s("a"), s("b")],
            Some(&n(2)),
            &Row(obj(&[("a", obj(&[("b", n(2))]))])),
        );
    }
    let want = obj(&[("a", obj(&[("b", obj(&[("c", n(2))]))]))]);
    edit_case("a missing parent", &obj(&[]), &[s("a"), s("b"), s("c")], Some(&n(2)), &Row(want));
    for row in [n(1), Value::Null, U, Value::Bool(true)] {
        edit_case("a whole row not an object", &row, &[s("x")], Some(&n(1)), &Row(obj(&[("x", n(1))])));
    }
    // A new key goes last; a key there keeps its place.
    let row = obj(&[("b", n(1)), ("a", n(2))]);
    edit_case("a key there", &row, &[s("b")], Some(&n(3)), &Row(obj(&[("b", n(3)), ("a", n(2))])));
    edit_case("a new key", &row, &[s("c")], Some(&n(3)), &Row(obj(&[("b", n(1)), ("a", n(2)), ("c", n(3))])));
    // A number step is the text of its digits.
    let row = obj(&[("0", n(1)), ("12", n(2))]);
    edit_case("a number step, same", &row, &[Step::Number(0)], Some(&n(1)), &Same);
    edit_case("a number step", &row, &[Step::Number(12)], Some(&n(5)), &Row(obj(&[("0", n(1)), ("12", n(5))])));
    edit_case("a number step's remove", &row, &[Step::Number(0)], None, &Row(obj(&[("12", n(2))])));
    // A whole row that is a text spreads its units, then takes the field.
    let spread = obj(&[("0", t("a")), ("1", t("b")), ("x", n(1))]);
    edit_case("a text row", &t("ab"), &[s("x")], Some(&n(1)), &Row(spread));
    edit_case("a text row's length", &t("ab"), &[s("length")], Some(&n(2)), &Same);
    // Bytes spread into keys holding their numbers, then take the field.
    let row = obj(&[("b", Value::Bytes(vec![1, 2]))]);
    edit_case(
        "bytes",
        &row,
        &[s("b"), Step::Number(0)],
        Some(&n(9)),
        &Row(obj(&[("b", obj(&[("0", n(9)), ("1", n(2))]))])),
    );
    edit_case("a byte's remove", &row, &[s("b"), Step::Number(0)], None, &Row(obj(&[("b", obj(&[("1", n(2))]))])));
    // Below an array, an index inside it sets the item and one at its end
    // appends, the array kept (3.6, since V5-59); any other step makes a
    // clean `{}`, which `shape-rule.2` keeps a judged write from. A new
    // leaf of the old one's length through an array index is not written
    // in place: the row is set_at's (2.3).
    let row = obj(&[("a", arr(&[n(1), n(2)]))]);
    let want = Row(obj(&[("a", arr(&[n(5), n(2)]))]));
    edit_case("same length through an array index", &row, &[s("a"), Step::Number(0)], Some(&n(5)), &want);
    let want = Row(obj(&[("a", arr(&[n(1), n(2), n(5)]))]));
    edit_case("an append at an array's length", &row, &[s("a"), Step::Number(2)], Some(&n(5)), &want);
    let want = Row(obj(&[("a", obj(&[("x", n(5))]))]));
    edit_case("a name below an array", &row, &[s("a"), s("x")], Some(&n(5)), &want);
    edit_case("an item as it was", &row, &[s("a"), Step::Number(1)], Some(&n(2)), &Same);
    edit_case("a whole row that is an array", &arr(&[n(1)]), &[s("x")], Some(&n(1)), &Row(obj(&[("x", n(1))])));
    // A remove of an array's item is refused (a sparse hole): the row and
    // its version stay. Through an item, the array is kept.
    let row = obj(&[("a", arr(&[obj(&[("x", n(1)), ("y", n(2))]), U]))]);
    edit_case("an item's remove", &row, &[s("a"), Step::Number(0)], None, &Nothing);
    edit_case("an array's length removed", &row, &[s("a"), s("length")], None, &Nothing);
    let want = Row(obj(&[("a", arr(&[obj(&[("y", n(2))]), U]))]));
    edit_case("a remove through an item", &row, &[s("a"), Step::Number(0), s("x")], None, &want);
    // A step by an inherited name is refused, in a write or a remove.
    edit_case("an inherited name", &a1, &[s("toString")], Some(&n(1)), &Nothing);
    edit_case("an inherited name below", &a1, &[s("a"), s("__proto__")], Some(&n(1)), &Nothing);
    edit_case("an inherited name removed", &a1, &[s("constructor")], None, &Nothing);
    edit_case("a byte's name", &obj(&[("b", Value::Bytes(vec![1]))]), &[s("b"), s("buffer")], Some(&n(1)), &Nothing);
}

#[test]
fn a_same_length_leaf_that_would_nest_past_60_is_refused() {
    // A value nested 60 deep over a text of its length, one step down:
    // set_at refuses it, so the fold does too, though the leaf's bytes
    // have the old one's length (2.3).
    let mut deep = n(1);
    for _ in 0..DEPTH_MAX {
        deep = obj(&[("k", deep)]);
    }
    let text = t(&"x".repeat(enc(&deep).len() - 3));
    assert_eq!(enc(&text).len(), enc(&deep).len());
    let row = obj(&[("s", text)]);
    edit_case("past 60 at the same length", &row, &[s("s")], Some(&deep), &Want::Nothing);
    // One level less fits.
    let Value::Object(fields) = &deep else { unreachable!() };
    let less = fields[0].1.clone();
    let row = obj(&[("s", t(&"x".repeat(enc(&less).len() - 3)))]);
    edit_case("60 at the same length", &row, &[s("s")], Some(&less), &Want::Row(obj(&[("s", less.clone())])));
}

// ---- wide rows and long rows ----

/// An object of `n` keys, `k0` to `k{n-1}`, each holding its number.
fn wide(keys: i32) -> Value {
    Value::Object((0..keys).map(|i| (format!("k{i}"), n(i))).collect())
}

#[test]
fn wide_rows_take_field_writes_and_removes() {
    for keys in [17, 40] {
        let row = wide(keys);
        // Each field written in place, then one of another length, then
        // removed, against wire's own edits.
        for i in [0, keys / 2, keys - 1] {
            let name = format!("k{i}");
            let path = [s(&name)];
            let mut out = Vec::new();
            let _ = set_at(&enc(&row), &path[..], &enc(&n(i + 1)), &mut out);
            let want = Reader::new(&out).value_tree().unwrap();
            edit_case("a wide row's field", &row, &path, Some(&n(i + 1)), &Want::Row(want));
            let mut out = Vec::new();
            let _ = set_at(&enc(&row), &path[..], &enc(&t("a longer value")), &mut out);
            let want = Reader::new(&out).value_tree().unwrap();
            edit_case("a wide row's field, longer", &row, &path, Some(&t("a longer value")), &Want::Row(want));
            let mut out = Vec::new();
            let _ = remove_at(&enc(&row), &path[..], &mut out);
            let want = Reader::new(&out).value_tree().unwrap();
            edit_case("a wide row's field removed", &row, &path, None, &Want::Row(want));
        }
        edit_case("a wide row's new field", &row, &[s("new")], Some(&n(1)), &{
            let Value::Object(mut f) = row.clone() else { unreachable!() };
            f.push(("new".to_string(), n(1)));
            Want::Row(Value::Object(f))
        });
    }
}

#[test]
fn long_rows_cross_the_88_byte_line_both_ways() {
    // A row starts inline, grows past 88 bytes with a field write, takes
    // a same-length write while long, then shrinks back.
    let mut run = Run::new();
    run.apply(&[set(&K1, &[], &obj(&[("a", n(1)), ("b", t("short"))]))]);
    let long = "y".repeat(120);
    assert_eq!(run.apply(&[set(&K1, &[s("b")], &t(&long))]), 1);
    assert_eq!(run.row(&K1), Some((v(2), obj(&[("a", n(1)), ("b", t(&long))]))));
    let other = "z".repeat(120);
    assert_eq!(run.apply(&[set(&K1, &[s("b")], &t(&other)), set(&K1, &[s("a")], &n(2))]), 2);
    assert_eq!(run.row(&K1), Some((v(4), obj(&[("a", n(2)), ("b", t(&other))]))));
    assert_eq!(run.apply(&[remove(&K1, &[s("b")])]), 1);
    assert_eq!(run.row(&K1), Some((v(5), obj(&[("a", n(2))]))));
    // A long key: past 88 bytes alone, beside a short one.
    let long_key = "q".repeat(100);
    let lk = [Step::Text(long_key.as_str())];
    assert_eq!(run.apply(&[set(&lk, &[], &obj(&[("x", n(1))])), set(&lk, &[s("x")], &n(3))]), 2);
    assert_eq!(run.row(&lk), Some((v(7), obj(&[("x", n(3))]))));
    assert_eq!(run.apply(&[set(&lk, &[s("x")], &n(3))]), 1, "the same value is a notice too");
    assert_eq!(run.row(&lk), Some((v(8), obj(&[("x", n(3))]))));
    assert_eq!(run.rows().len(), 2);
}

// ---- a seeded run against a plain model of rows ----

/// A fixed xorshift, so every run draws the same cases.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn name(&mut self) -> &'static str {
        ["a", "b", "c", "x", "0", "1", "length", "toString"][usize::try_from(self.below(8)).unwrap()]
    }

    fn value(&mut self, deep: u32) -> Value {
        match self.below(if deep == 0 { 6 } else { 9 }) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => n(i32::try_from(self.below(300)).unwrap()),
            3 => t(&"w".repeat(usize::try_from(self.below(4)).unwrap())),
            4 => t(&"L".repeat(usize::try_from(80 + self.below(60)).unwrap())),
            5 => Value::Bool(self.below(2) == 0),
            6 => wide(i32::try_from(10 + self.below(20)).unwrap()),
            7 => arr(&[n(1), n(2)]),
            _ => {
                let mut fields: Vec<(String, Value)> = Vec::new();
                for _ in 0..self.below(4) {
                    let key = self.name().to_string();
                    if fields.iter().all(|(k, _)| *k != key) {
                        fields.push((key, self.value(deep - 1)));
                    }
                }
                Value::Object(fields)
            }
        }
    }
}

/// The plain model: each key's version, whether it is there, its bytes.
type Model = BTreeMap<Vec<u8>, (Version, bool, Vec<u8>)>;

/// Folds one record into the model, with `wire`'s edits on its bytes, and
/// says whether it made a notice.
fn model_fold(m: &mut Model, key: Vec<u8>, path: &[Step<'_>], new: Option<&[u8]>, at: Version) -> bool {
    if path.is_empty() {
        match (new, m.get(&key)) {
            (Some(b), _) => {
                m.insert(key, (at, true, b.to_vec()));
                return true;
            }
            (None, Some((_, true, _))) => {
                m.insert(key, (at, false, Vec::new()));
                return true;
            }
            (None, _) => return false,
        }
    }
    let Some((ver, true, bytes)) = m.get_mut(&key) else { return false };
    let mut out = Vec::new();
    let edit = match new {
        Some(b) => set_at(bytes, path, b, &mut out),
        None => remove_at(bytes, path, &mut out),
    };
    match edit {
        Ok(Edit::Changed) => *bytes = out,
        Ok(Edit::Same) => {}
        Err(_) => return false,
    }
    *ver = at;
    true
}

#[test]
fn seeded_applies_agree_with_a_plain_model_of_rows() {
    let mut rng = Rng(0x243f_6a88_85a3_08d3);
    let long_key = "K".repeat(95);
    let keys: Vec<Vec<Step<'_>>> = vec![
        vec![s("a")],
        vec![s("b")],
        vec![Step::Number(7)],
        vec![s("p"), s("r")],
        vec![s("p"), Step::Number(1)],
        vec![s(&long_key)],
    ];
    let mut run = Run::new();
    let mut model = Model::new();
    let (mut notices, mut field_writes, mut refused) = (0u32, 0u32, 0u32);
    for _ in 0..3_000 {
        let mut recs = Vec::new();
        let mut want_made = 0u32;
        for _ in 0..=rng.below(6) {
            let key = &keys[usize::try_from(rng.below(6)).unwrap()];
            let path: Vec<Step<'_>> = match rng.below(3) {
                0 => Vec::new(),
                _ => (0..=rng.below(2)).map(|_| s(rng.name())).collect(),
            };
            let value = (rng.below(5) > 0).then(|| enc(&rng.value(2)));
            let at = v(run.seq + u64::try_from(recs.len()).unwrap() + 1);
            let made = model_fold(&mut model, key_bytes(key), &path, value.as_deref(), at);
            want_made += u32::from(made);
            if !path.is_empty() {
                field_writes += 1;
                refused += u32::from(!made && model.get(&key_bytes(key)).is_some_and(|r| r.1));
            }
            recs.push(match value {
                Some(b) => Rec::Set(key.clone(), path, b),
                None => Rec::Remove(key.clone(), path),
            });
        }
        assert_eq!(run.apply(&recs), want_made, "notices made");
        notices += want_made;
        let want: Vec<_> = model.iter().filter(|(_, r)| r.1).map(|(k, r)| (k.clone(), r.0, r.2.clone())).collect();
        let mut got = run.rows();
        got.sort();
        assert_eq!(got, want, "after entry {}", run.index);
    }
    assert!(
        notices > 4_000 && field_writes > 4_000 && refused > 100,
        "{notices} notices, {field_writes} field edits, {refused} refused"
    );
}

// ---- the head checks ----

/// The panic of applying `data` as entry `index` of term `term` on a run
/// that applied one batch.
fn fault(data: impl FnOnce(&mut Run) -> (u64, u64, Vec<u8>)) -> String {
    let mut run = Run::new();
    run.apply(&[set(&K1, &[], &n(1))]);
    let (index, term, bytes) = data(&mut run);
    let e = Entry { index, term, data: &bytes };
    panic_text(|| run.g.step(&mut run.c, Input::Apply(e), &mut run.fx)).unwrap_or_default()
}

#[test]
fn a_batch_that_is_not_this_groups_next_is_a_named_fault() {
    let good = |run: &mut Run| (2, 1, run.batch(&[set(&K1, &[], &n(2))]));
    // The entry after the last applied, and no other.
    let text = fault(|run| (3, 1, good(run).2));
    assert_eq!(text, "fold-all.1: entry 3 comes to apply after entry 1; each is applied once, in order");
    let text = fault(|run| (1, 1, good(run).2));
    assert_eq!(text, "fold-all.1: entry 1 comes to apply after entry 1; each is applied once, in order");
    // Bytes that do not read: one bit of a record flipped.
    let text = fault(|run| {
        let (i, term, mut b) = good(run);
        let at = b.len() - 6;
        b[at] ^= 1;
        (i, term, b)
    });
    assert_eq!(text, "batch-checksum.1: entry 2 does not read as a batch: BadCrc");
    // Another resource's or group's batch.
    for (resource, g) in [([8; 16], OPTS.group), (RES, OPTS.group + 1)] {
        let text = fault(|_| {
            let mut out = Vec::new();
            begin(&mut out);
            put(&mut out, 2, &set(&K1, &[], &n(2)));
            seal(&mut out, &Head { resource, group: g, term: 1, base: 2, time: 0 }, 1).unwrap();
            (2, 1, out)
        });
        let want =
            format!("kernel: entry 2 holds a batch of group {g} of another resource or group, not this group's 3");
        assert_eq!(text, want);
    }
    // A batch of another term than its entry's.
    let text = fault(|run| {
        run.term = 2;
        let b = good(run).2;
        (2, 1, b)
    });
    assert_eq!(text, "kernel: entry 2 is of term 1, and its batch says term 2");
    // A batch that does not start at the next offset: a record lost, or
    // counted twice.
    for base in [1, 3] {
        let text = fault(|run| {
            run.next = base;
            good(run)
        });
        let want =
            format!("kernel: entry 2's batch starts at offset {base}, and the next record to apply has offset 2");
        assert_eq!(text, want);
    }
    // An insert: this group's judge never takes one (step B5), so no
    // batch it wrote holds one.
    let text = fault(|run| (2, 1, run.batch(&[Rec::Insert(K1.to_vec(), enc(&n(1)))])));
    assert_eq!(text, "kernel: entry 2 holds an insert, which this group's judge never takes (DESIGN 2.5)");
}
