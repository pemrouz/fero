//! The edits (NOTES 50, the kernel's design 3.6), each law and edge pinned
//! by hand, then a seeded check against a model of `data` 5.
//!
//! Every expected row below is written by hand from `data` 5's code, at its
//! commit `92b96c9`, file `kernel/node.ts`: `write` (line 450), whose
//! `Object.is(before, value)` check (line 486) drops a write that leaves
//! the leaf as it was; `leafAt` (line 220); `pathCopy` (line 275) and
//! `shallowCopy` (line 199), which it calls; `remove` (line 532) and
//! `pathDelete` (line 238). Each test names the lines it reads.

mod draw;

use draw::Rng;
use wire::change::{put_change, Type};
use wire::edit::{
    leaf_at, names_inherited, remove_at, set_at, set_each, set_or_span, EachRoom, Edit, FieldPath, Leaf, Span, Step,
};
use wire::value::{put_value, Value, DEPTH_MAX, OBJECT};
use wire::{Keys, Reader, Refused};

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

/// A byte in the buffer before each edit, to show an edit only appends.
const BEFORE: u8 = 0xaa;

/// `set_at`, read back: `None` for `Same`. It checks that the buffer is
/// left as it was on `Same`, and that a new row is one value, read
/// strictly.
fn set(row: &Value, path: &[Step<'_>], new: &Value) -> Result<Option<Value>, Refused> {
    let mut out = vec![BEFORE];
    let edit = set_at(&enc(row), path, &enc(new), &mut out);
    read_back(edit, &out)
}

/// `remove_at`, read back as [`set`] is.
fn remove(row: &Value, path: &[Step<'_>]) -> Result<Option<Value>, Refused> {
    let mut out = vec![BEFORE];
    let edit = remove_at(&enc(row), path, &mut out);
    read_back(edit, &out)
}

fn read_back(edit: Result<Edit, Refused>, out: &[u8]) -> Result<Option<Value>, Refused> {
    match edit {
        Ok(Edit::Changed) => {
            assert_eq!(out[0], BEFORE);
            let mut r = Reader::new(&out[1..]);
            let v = r.value_tree().expect("a changed row is read strictly");
            assert!(r.is_done(), "one value");
            Ok(Some(v))
        }
        Ok(Edit::Same) | Err(_) => {
            assert_eq!(out, [BEFORE], "the buffer moved");
            edit.map(|_| None)
        }
    }
}

// The first law. `write` at 486: `Object.is(leafAt(prev, path), value)`
// drops the write. `leafAt` at 220 gives undefined for a missing field.

#[test]
fn a_write_of_undefined_to_a_missing_field_writes_nothing() {
    let row = obj(&[("a", n(1))]);
    assert_eq!(set(&row, &[s("b")], &U), Ok(None));
    // Deeper: `leafAt` stops at the missing `b` and gives undefined.
    assert_eq!(set(&row, &[s("b"), s("c")], &U), Ok(None));
    // Through a value that holds no field (`leafAt` reads `(1).c`).
    assert_eq!(set(&row, &[s("a"), s("c")], &U), Ok(None));
    // A field that holds undefined is undefined too.
    assert_eq!(set(&obj(&[("a", U)]), &[s("a")], &U), Ok(None));
    // But undefined over a value is a write, and the field stays.
    assert_eq!(set(&row, &[s("a")], &U), Ok(Some(obj(&[("a", U)]))));
}

#[test]
fn a_write_of_what_is_there_already_changes_nothing_by_object_is() {
    let row = obj(&[("a", n(1)), ("b", t("x")), ("c", Value::Null), ("d", Value::Bool(true)), ("o", obj(&[]))]);
    assert_eq!(set(&row, &[s("a")], &n(1)), Ok(None));
    assert_eq!(set(&row, &[s("b")], &t("x")), Ok(None));
    assert_eq!(set(&row, &[s("c")], &Value::Null), Ok(None));
    assert_eq!(set(&row, &[s("d")], &Value::Bool(true)), Ok(None));
    // `Object.is` compares an object by which one it is: a new `{}` is
    // never the one there, so the write happens and the row is the same.
    assert_eq!(set(&row, &[s("o")], &obj(&[])), Ok(Some(row.clone())));
    assert_eq!(
        set(&row, &[s("a")], &n(2)),
        Ok(Some(obj(&[("a", n(2)), ("b", t("x")), ("c", Value::Null), ("d", Value::Bool(true)), ("o", obj(&[]))])))
    );
    // A whole row: `pathCopy` at 276 gives the value itself.
    assert_eq!(set(&t("r"), &[], &t("r")), Ok(None));
    assert_eq!(set(&row, &[], &t("r")), Ok(Some(t("r"))));
}

// The second law. `pathDelete` at 238: no own field, or a field that holds
// undefined (`probe[last] === undefined`), gives null, which `remove` at
// 532 drops.

#[test]
fn a_remove_of_a_field_that_holds_undefined_removes_nothing() {
    let row = obj(&[("a", U), ("b", n(1)), ("c", n(2))]);
    assert_eq!(remove(&row, &[s("a")]), Ok(None));
    assert_eq!(remove(&row, &[s("z")]), Ok(None));
    assert_eq!(remove(&row, &[s("b"), s("x")]), Ok(None));
    assert_eq!(remove(&row, &[s("z"), s("x")]), Ok(None));
    // A field that holds a value goes; the others keep their order.
    assert_eq!(remove(&row, &[s("b")]), Ok(Some(obj(&[("a", U), ("c", n(2))]))));
    // Deeper: the copy keeps the path's objects, without the field.
    let deep = obj(&[("p", obj(&[("q", n(1)), ("r", n(2))])), ("s", n(3))]);
    assert_eq!(remove(&deep, &[s("p"), s("q")]), Ok(Some(obj(&[("p", obj(&[("r", n(2))])), ("s", n(3))]))));
    assert_eq!(remove(&deep, &[s("p"), s("q"), s("x")]), Ok(None));
    // A whole row's remove is not an edit.
    assert_eq!(remove(&row, &[]), Err(Refused::EmptyPath));
}

// The third law. `pathCopy` at 282 to 291: a parent that is null or not an
// object (`typeof cur !== 'object'`) becomes `{}`.

#[test]
fn a_parent_that_is_not_an_object_becomes_a_clean_one() {
    let b2 = |v: Value| obj(&[("a", v)]);
    let want = b2(obj(&[("b", n(2))]));
    for parent in [n(1), Value::Null, U, Value::Bool(false), t("xy"), t("")] {
        assert_eq!(set(&b2(parent.clone()), &[s("a"), s("b")], &n(2)), Ok(Some(want.clone())), "{parent:?}");
    }
    // A missing parent too, at every step below it.
    assert_eq!(
        set(&obj(&[]), &[s("a"), s("b"), s("c")], &n(2)),
        Ok(Some(obj(&[("a", obj(&[("b", obj(&[("c", n(2))]))]))])))
    );
    // A whole row that is not an object or a text: `shallowCopy` at 199
    // spreads it, `{...1}` and `{...null}` being `{}`.
    for row in [n(1), Value::Null, U, Value::Bool(true)] {
        assert_eq!(set(&row, &[s("x")], &n(1)), Ok(Some(obj(&[("x", n(1))]))), "{row:?}");
    }
}

// The fourth law. `pathCopy` at 292: `dst[last] = value` keeps a key where
// it is and puts a new one last (the bytes keep that order; JavaScript
// lists index-like keys first on both sides, SHAPES 4).

#[test]
fn a_new_key_goes_last_and_a_key_there_keeps_its_place() {
    let row = obj(&[("b", n(1)), ("a", n(2))]);
    assert_eq!(set(&row, &[s("b")], &n(3)), Ok(Some(obj(&[("b", n(3)), ("a", n(2))]))));
    assert_eq!(set(&row, &[s("c")], &n(3)), Ok(Some(obj(&[("b", n(1)), ("a", n(2)), ("c", n(3))]))));
    assert_eq!(set(&row, &[Step::Number(0)], &n(3)), Ok(Some(obj(&[("b", n(1)), ("a", n(2)), ("0", n(3))]))));
    let deep = obj(&[("p", obj(&[("y", n(1)), ("x", n(2))])), ("q", n(3))]);
    assert_eq!(
        set(&deep, &[s("p"), s("z")], &n(4)),
        Ok(Some(obj(&[("p", obj(&[("y", n(1)), ("x", n(2)), ("z", n(4))])), ("q", n(3))])))
    );
}

#[test]
fn a_number_step_is_the_text_of_its_digits() {
    let row = obj(&[("0", n(1)), ("12", n(2))]);
    assert_eq!(leaf_at(&enc(&row), &[Step::Number(12)][..]), leaf_at(&enc(&row), &[s("12")][..]));
    assert_eq!(set(&row, &[Step::Number(0)], &n(1)), Ok(None));
    assert_eq!(set(&row, &[Step::Number(12)], &n(5)), Ok(Some(obj(&[("0", n(1)), ("12", n(5))]))));
    assert_eq!(remove(&row, &[Step::Number(0)]), Ok(Some(obj(&[("12", n(2))]))));
    let big = obj(&[("18446744073709551615", n(1))]);
    assert_eq!(remove(&big, &[Step::Number(u64::MAX)]), Ok(Some(obj(&[]))));
}

// The first edge: a whole row that is a text. `pathCopy` at 277 calls
// `shallowCopy(row)` (199), and `{...'ab'}` is `{"0":"a","1":"b"}`: one
// key a UTF-16 unit. Below the root a text is not spread (282 to 288).

#[test]
fn a_whole_row_text_spreads_its_units_then_takes_the_field() {
    let spread = obj(&[("0", t("a")), ("1", t("b")), ("x", n(1))]);
    assert_eq!(set(&t("ab"), &[s("x")], &n(1)), Ok(Some(spread)));
    // A step that names a unit takes its place.
    assert_eq!(set(&t("ab"), &[Step::Number(0)], &n(1)), Ok(Some(obj(&[("0", n(1)), ("1", t("b"))]))));
    // Below a unit, a clean `{}`: `'ab'['1']` is `'b'`, not an object.
    assert_eq!(set(&t("ab"), &[s("1"), s("y")], &n(1)), Ok(Some(obj(&[("0", t("a")), ("1", obj(&[("y", n(1))]))]))));
    // `leafAt` reads a unit, and its own unit and length.
    assert_eq!(set(&t("ab"), &[s("0")], &t("a")), Ok(None));
    assert_eq!(set(&t("ab"), &[s("0"), Step::Number(0)], &t("a")), Ok(None));
    assert_eq!(set(&t("ab"), &[s("1"), s("length")], &n(1)), Ok(None));
    assert_eq!(set(&t("ab"), &[s("length")], &n(2)), Ok(None));
    assert_eq!(set(&t("ab"), &[s("length")], &n(3)), Ok(Some(obj(&[("0", t("a")), ("1", t("b")), ("length", n(3))]))));
    // An empty text spreads to nothing.
    assert_eq!(set(&t(""), &[s("x")], &n(1)), Ok(Some(obj(&[("x", n(1))]))));
    // A character past U+FFFF is two units. `{...'a😀'}` holds each half
    // alone, which has no UTF-8 form; `TextEncoder` writes U+FFFD for it.
    let halves = obj(&[("0", t("a")), ("1", t("\u{fffd}")), ("2", t("\u{fffd}")), ("x", n(1))]);
    assert_eq!(set(&t("a\u{1f600}"), &[s("x")], &n(1)), Ok(Some(halves)));
    assert_eq!(set(&t("a\u{1f600}"), &[s("length")], &n(3)), Ok(None));
    // Below the root a text is a parent like any other value: clean.
    let row = obj(&[("s", t("ab"))]);
    assert_eq!(set(&row, &[s("s"), s("x")], &n(1)), Ok(Some(obj(&[("s", obj(&[("x", n(1))]))]))));
    assert_eq!(set(&row, &[s("s"), s("0")], &t("a")), Ok(None));
    assert_eq!(set(&row, &[s("s"), s("length")], &n(2)), Ok(None));
    // A remove through a text finds no object: `pathDelete` at 240 to 245.
    assert_eq!(remove(&row, &[s("s"), s("0")]), Ok(None));
    assert_eq!(remove(&t("ab"), &[s("0")]), Ok(None));
}

// The second edge: bytes. A `Uint8Array` is an object (`typeof`), so
// `pathCopy` at 290 calls `shallowCopy`, and `{...bytes}` is one key a
// byte, holding its number. A step that is not an index or `length` reads
// the prototype, and is refused (`inherited_names_are_refused_by_name`).

#[test]
fn bytes_spread_into_keys_holding_their_numbers_then_the_field() {
    let row = obj(&[("b", Value::Bytes(vec![1, 2]))]);
    assert_eq!(set(&row, &[s("b"), Step::Number(0)], &n(9)), Ok(Some(obj(&[("b", obj(&[("0", n(9)), ("1", n(2))]))]))));
    // An index past the end is a new key, after the bytes.
    assert_eq!(
        set(&row, &[s("b"), Step::Number(2)], &n(1)),
        Ok(Some(obj(&[("b", obj(&[("0", n(1)), ("1", n(2)), ("2", n(1))]))])))
    );
    assert_eq!(
        set(&row, &[s("b"), s("1"), s("y")], &n(1)),
        Ok(Some(obj(&[("b", obj(&[("0", n(1)), ("1", obj(&[("y", n(1))]))]))])))
    );
    // `leafAt` reads a byte as a number, and the count as `length`.
    assert_eq!(set(&row, &[s("b"), s("0")], &n(1)), Ok(None));
    assert_eq!(set(&row, &[s("b"), s("length")], &n(2)), Ok(None));
    assert_eq!(
        set(&row, &[s("b"), s("length")], &n(5)),
        Ok(Some(obj(&[("b", obj(&[("0", n(1)), ("1", n(2)), ("length", n(5))]))])))
    );
    // A whole row that is bytes spreads the same way.
    assert_eq!(set(&Value::Bytes(vec![7]), &[Step::Number(1)], &n(1)), Ok(Some(obj(&[("0", n(7)), ("1", n(1))]))));
    // `leafAt` reads an index past the end as undefined (a `Uint8Array`
    // never looks one up in its prototype), so undefined there is `Same`.
    assert_eq!(set(&Value::Bytes(vec![7]), &[Step::Number(1)], &U), Ok(None));
    // A remove of a byte spreads the others (`pathDelete` at 262 and 264,
    // after `hasOwn` at 245). `length` is not the bytes' own, and below a
    // byte is a number.
    assert_eq!(remove(&row, &[s("b"), Step::Number(0)]), Ok(Some(obj(&[("b", obj(&[("1", n(2))]))]))));
    assert_eq!(remove(&row, &[s("b"), s("length")]), Ok(None));
    assert_eq!(remove(&row, &[s("b"), Step::Number(2)]), Ok(None));
    assert_eq!(remove(&row, &[s("b"), Step::Number(0), s("x")]), Ok(None));
    assert_eq!(remove(&Value::Bytes(vec![5, 6]), &[s("1")]), Ok(Some(obj(&[("0", n(5))]))));
}

// The third edge: an array. `pathCopy` at 290 keeps an array
// (`shallowCopy` slices it) and sets the step on it: an item for an index,
// a named field otherwise. An index inside the array, or equal to its
// length, keeps it here too (V5-59). SHAPES 4 has no bytes for a named
// field or a hole, so any other step makes a clean `{}`: a split the
// judge never lets a write reach, since `shape-rule.2` refuses it (the
// kernel's design 2.5 and 3.6).

#[test]
fn below_an_array_an_index_inside_it_or_at_its_end_keeps_it() {
    let row = obj(&[("a", arr(&[n(1), n(2)]))]);
    // An item set, and an append, as data 5 gives them.
    assert_eq!(set(&row, &[s("a"), Step::Number(0)], &n(5)), Ok(Some(obj(&[("a", arr(&[n(5), n(2)]))]))));
    assert_eq!(set(&row, &[s("a"), s("1")], &n(5)), Ok(Some(obj(&[("a", arr(&[n(1), n(5)]))]))));
    assert_eq!(set(&row, &[s("a"), Step::Number(2)], &n(5)), Ok(Some(obj(&[("a", arr(&[n(1), n(2), n(5)]))]))));
    // Through an item, and through an append, which holds a clean `{}`.
    let deep = obj(&[("a", arr(&[obj(&[("x", n(1))])]))]);
    let want = obj(&[("a", arr(&[obj(&[("x", n(1)), ("y", n(2))])]))]);
    assert_eq!(set(&deep, &[s("a"), Step::Number(0), s("y")], &n(2)), Ok(Some(want)));
    let want = obj(&[("a", arr(&[obj(&[("x", n(1))]), obj(&[("y", n(2))])]))]);
    assert_eq!(set(&deep, &[s("a"), Step::Number(1), s("y")], &n(2)), Ok(Some(want)));
    // An append of undefined leaves the leaf as it was: `Same`, as in
    // data 5.
    assert_eq!(set(&row, &[s("a"), Step::Number(2)], &U), Ok(None));
    // data 5 gives an array with a named field, or with a hole, which have
    // no bytes: the split, which `shape-rule.2` keeps a judged write from.
    assert_eq!(set(&row, &[s("a"), s("x")], &n(1)), Ok(Some(obj(&[("a", obj(&[("x", n(1))]))]))));
    assert_eq!(set(&row, &[s("a"), Step::Number(3)], &n(1)), Ok(Some(obj(&[("a", obj(&[("3", n(1))]))]))));
    assert_eq!(set(&row, &[s("a"), s("01")], &n(1)), Ok(Some(obj(&[("a", obj(&[("01", n(1))]))]))));
    // `leafAt` reads an item and the count, as data 5 does.
    assert_eq!(set(&row, &[s("a"), Step::Number(1)], &n(2)), Ok(None));
    assert_eq!(set(&row, &[s("a"), s("length")], &n(2)), Ok(None));
    assert_eq!(set(&row, &[s("a"), Step::Number(1), s("x")], &U), Ok(None));
    // A whole row that is an array.
    assert_eq!(set(&arr(&[n(1)]), &[s("x")], &n(1)), Ok(Some(obj(&[("x", n(1))]))));
    assert_eq!(set(&arr(&[n(1)]), &[s("0")], &n(4)), Ok(Some(arr(&[n(4)]))));
    assert_eq!(set(&arr(&[n(1)]), &[s("1")], &n(4)), Ok(Some(arr(&[n(1), n(4)]))));
    assert_eq!(set(&arr(&[]), &[s("0")], &n(4)), Ok(Some(arr(&[n(4)]))));
}

// `pathDelete` at 244 to 255: an array's own item, or its own `length`,
// throws, and that throw comes before the undefined no-op at 260.
// Through an item, the copy keeps the array (264, `shallowCopy` slices).

#[test]
fn a_remove_of_an_item_is_a_sparse_hole_and_through_an_item_keeps_the_array() {
    let row = obj(&[("a", arr(&[obj(&[("x", n(1)), ("y", n(2))]), U]))]);
    assert_eq!(remove(&row, &[s("a"), Step::Number(0)]), Err(Refused::SparseHole));
    assert_eq!(remove(&row, &[s("a"), Step::Number(1)]), Err(Refused::SparseHole));
    assert_eq!(remove(&row, &[s("a"), s("length")]), Err(Refused::SparseHole));
    assert_eq!(remove(&arr(&[n(1)]), &[s("0")]), Err(Refused::SparseHole));
    // Not the array's own: no hole, nothing removed.
    assert_eq!(remove(&row, &[s("a"), Step::Number(2)]), Ok(None));
    assert_eq!(remove(&row, &[s("a"), s("x")]), Ok(None));
    assert_eq!(remove(&row, &[s("a"), s("01")]), Ok(None));
    assert_eq!(remove(&row, &[s("a"), s("length"), s("x")]), Ok(None));
    // Through an item.
    let want = obj(&[("a", arr(&[obj(&[("y", n(2))]), U]))]);
    assert_eq!(remove(&row, &[s("a"), Step::Number(0), s("x")]), Ok(Some(want)));
    assert_eq!(remove(&row, &[s("a"), Step::Number(0), s("z")]), Ok(None));
    assert_eq!(remove(&row, &[s("a"), Step::Number(1), s("z")]), Ok(None));
}

#[test]
fn leaf_at_reads_what_javascript_reads() {
    let row = enc(&obj(&[
        ("o", obj(&[("k", n(1))])),
        ("a", arr(&[t("i"), n(2)])),
        ("s", t("h\u{e9}\u{1f600}")),
        ("b", Value::Bytes(vec![200])),
    ]));
    let at = |path: &[Step<'_>]| leaf_at(&row, path).unwrap();
    assert_eq!(at(&[s("o"), s("k")]), Leaf::Value(&enc(&n(1))));
    assert_eq!(at(&[s("o"), s("z")]), Leaf::Undefined);
    assert_eq!(at(&[s("a"), Step::Number(0)]), Leaf::Value(&enc(&t("i"))));
    assert_eq!(at(&[s("a"), s("length")]), Leaf::Number(2));
    assert_eq!(at(&[s("a"), s("2")]), Leaf::Undefined);
    assert_eq!(at(&[s("s"), s("length")]), Leaf::Number(4));
    assert_eq!(at(&[s("s"), s("1")]), Leaf::Unit(0xe9));
    assert_eq!(at(&[s("s"), s("2")]), Leaf::Unit(0xd83d));
    assert_eq!(at(&[s("s"), s("3")]), Leaf::Unit(0xde00));
    assert_eq!(at(&[s("s"), s("1"), s("length")]), Leaf::Number(1));
    assert_eq!(at(&[s("s"), s("length"), s("x")]), Leaf::Undefined);
    assert_eq!(at(&[s("b"), s("0")]), Leaf::Number(200));
    assert_eq!(at(&[s("b"), s("length")]), Leaf::Number(1));
    assert_eq!(at(&[s("b"), s("1")]), Leaf::Undefined);
    // Not an index: a `Uint8Array` reads its prototype there.
    assert_eq!(leaf_at(&row, &[s("b"), s("00")][..]), Err(Refused::Inherited));
    // `Object.is` on what it read.
    assert!(at(&[s("s"), s("1")]).is(&enc(&t("\u{e9}"))));
    assert!(!at(&[s("s"), s("2")]).is(&enc(&t("\u{fffd}"))));
    assert!(at(&[s("b"), s("0")]).is(&enc(&n(200))));
    assert!(!at(&[s("o")]).is(&enc(&obj(&[("k", n(1))]))));
    assert!(at(&[s("z")]).is(&enc(&U)));
}

#[test]
fn a_write_that_would_nest_past_60_is_refused() {
    let names: Vec<String> = (0..80).map(|i| format!("k{i}")).collect();
    let path =
        |steps: u32| names.iter().take(usize::try_from(steps).unwrap()).map(|k| Step::Text(k)).collect::<Vec<_>>();
    let row = obj(&[]);
    assert!(set(&row, &path(DEPTH_MAX), &n(1)).unwrap().is_some());
    assert!(set(&row, &path(DEPTH_MAX - 1), &obj(&[])).unwrap().is_some());
    assert_eq!(set(&row, &path(DEPTH_MAX), &obj(&[])), Err(Refused::TooDeep));
    assert_eq!(set(&row, &path(DEPTH_MAX + 1), &n(1)), Err(Refused::TooDeep));
    // A write that changes nothing is `Same` before it is too deep: a unit
    // of a text reads itself at index 0, at any length of path.
    let mut long = vec![s("s")];
    long.extend([Step::Number(0); 100]);
    assert_eq!(set(&obj(&[("s", t("ab"))]), &long, &t("a")), Ok(None));
}

#[test]
fn bytes_that_do_not_parse_are_refused_by_name() {
    let mut out = vec![BEFORE];
    let cases: &[(&[u8], Refused)] = &[
        (&[], Refused::PastEnd),
        (&[0x08, 0x01], Refused::PastEnd),
        (&[0x08, 0x00, 0x01], Refused::Trailing),
        (&[0x01, 0x01], Refused::Trailing),
        (&[0x06, 0, 0, 0, 0, 0, 0, 0, 0], Refused::IntAsFloat),
        (&[0x00], Refused::BadTag),
        (&[0x0b, 0x00], Refused::MustUnderstand),
        (&[0x08, 0x01, 0x01, 0x61, 0x0c, 0x00], Refused::MustUnderstand),
        (&[0x08, 0x01, 0x01, 0x61, 0x06], Refused::PastEnd),
        (&[0x08, 0x01, 0x01, 0x61, 0x06, 0, 0, 0, 0, 0, 0, 0xf8, 0xff], Refused::OtherNan),
        (&[0x09, 0x02, 0x01], Refused::PastEnd),
    ];
    for (row, why) in cases {
        assert_eq!(set_at(row, &[s("x")][..], &[0x01], &mut out), Err(*why), "{row:02x?}");
        assert_eq!(remove_at(row, &[s("x"), s("y")][..], &mut out), Err(*why), "{row:02x?}");
        assert_eq!(out, [BEFORE]);
    }
    // The new value is read too.
    let row = enc(&obj(&[]));
    assert_eq!(set_at(&row, &[s("x")][..], &[0x01, 0x01], &mut out), Err(Refused::Trailing));
    assert_eq!(set_at(&row, &[s("x")][..], &[0x06], &mut out), Err(Refused::PastEnd));
    assert_eq!(set_at(&row, &[s("x")][..], &[0x06, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f], &mut out), Err(Refused::IntAsFloat));
    assert_eq!(set_at(&row, &[s("x")][..], &[], &mut out), Err(Refused::PastEnd));
    assert_eq!(out, [BEFORE]);
}

/// `Object.getOwnPropertyNames(Object.prototype)` in Node 22, written out
/// here again so a name dropped from the crate's list shows.
const OBJECT_PROTOTYPE: [&str; 12] = [
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];

// `leafAt` at 220 reads `cur[p]`, so a name on the prototype reads what
// the prototype holds. Each row's data 5 answer below was run through
// `leafAt`, `Object.is`, `pathCopy` and `pathDelete` as `write` (486) and
// `remove` (532) call them. It splits both ways, so the edits refuse.

#[test]
fn inherited_names_are_refused_by_name() {
    let bytes = obj(&[("b", Value::Bytes(vec![1, 2, 3]))]);
    let refused = Err(Refused::Inherited);
    // data 5 writes `{toString: undefined}`: `({}).toString` is a function.
    assert_eq!(set(&obj(&[]), &[s("toString")], &U), refused);
    // data 5 changes nothing: `({}).toString.length` is 0, and
    // `({}).constructor.name` is 'Object'.
    assert_eq!(set(&obj(&[]), &[s("toString"), s("length")], &n(0)), refused);
    assert_eq!(set(&obj(&[]), &[s("constructor"), s("name")], &t("Object")), refused);
    // data 5 changes nothing: three bytes' `byteLength` is 3, their
    // `BYTES_PER_ELEMENT` 1 and their `byteOffset` 0 (or not, by how the
    // decoder made them).
    assert_eq!(set(&bytes, &[s("b"), s("byteLength")], &n(3)), refused);
    assert_eq!(set(&bytes, &[s("b"), s("BYTES_PER_ELEMENT")], &n(1)), refused);
    assert_eq!(set(&bytes, &[s("b"), s("byteOffset")], &n(0)), refused);
    // data 5 writes `map: undefined` after the spread bytes: `map` is a
    // function. `x` reads undefined today, but an engine may add it.
    assert_eq!(set(&bytes, &[s("b"), s("map")], &U), refused);
    assert_eq!(set(&bytes, &[s("b"), s("x")], &U), refused);
    assert_eq!(set(&bytes, &[s("b"), s("x")], &n(1)), refused);
    assert_eq!(set(&Value::Bytes(vec![7]), &[s("x")], &n(1)), refused);
    // Below a number too: `(1).valueOf` is a function.
    assert_eq!(set(&obj(&[("a", n(1))]), &[s("a"), s("valueOf")], &U), refused);
    // By name, whatever the row holds, even an own field, even past a
    // missing one, and even where data 5 and the edit would agree: the path
    // alone shows it, so the judge can refuse it before it is logged.
    assert_eq!(set(&obj(&[]), &[s("toString")], &n(1)), refused);
    assert_eq!(set(&obj(&[("toString", n(1))]), &[s("toString")], &n(2)), refused);
    assert_eq!(set(&obj(&[]), &[s("z"), s("__proto__")], &n(1)), refused);
    // data 5 changes the prototype here: `{}.__proto__` is
    // `Object.prototype`, which owns `toString`.
    assert_eq!(remove(&obj(&[]), &[s("__proto__"), s("toString")]), refused);
    assert_eq!(remove(&obj(&[("toString", n(1))]), &[s("toString")]), refused);
    for name in OBJECT_PROTOTYPE {
        assert!(names_inherited(&[s("a"), s(name)][..]), "{name}");
        assert_eq!(set(&obj(&[]), &[s(name)], &n(1)), refused, "{name}");
        assert_eq!(remove(&obj(&[(name, n(1))]), &[s(name)]), refused, "{name}");
        assert_eq!(leaf_at(&enc(&obj(&[])), &[s(name)][..]), Err(Refused::Inherited), "{name}");
    }
    // A name that only looks like one is a field like any other.
    for name in ["tostring", "toString ", "prototype", "proto", "__proto", "length", "0"] {
        assert!(!names_inherited(&[s(name)][..]), "{name}");
        assert_eq!(set(&obj(&[]), &[s(name)], &n(1)), Ok(Some(obj(&[(name, n(1))]))), "{name}");
    }
    assert!(!names_inherited(&[Step::Number(0)][..]));
    // A remove below bytes takes only an item, as `pathDelete`'s
    // `Object.hasOwn` at 245 does, so it needs no refusal: data 5 removes
    // nothing here either.
    assert_eq!(remove(&bytes, &[s("b"), s("byteLength")]), Ok(None));
    assert_eq!(remove(&bytes, &[s("b"), s("buffer"), s("x")]), Ok(None));
    assert_eq!(remove(&bytes, &[s("b"), s("map"), s("length")]), Ok(None));
}

// ---------------------------------------------------------------------
// The seeded check: random rows, paths and values, each edit against a
// model of `data` 5's three functions over JavaScript-like values.

/// A JavaScript value, as `data` 5 holds one. A text is UTF-16 units, so a
/// lone half of a character is held as JavaScript holds it.
#[derive(Clone, Debug, PartialEq)]
enum Js {
    Undefined,
    Null,
    Bool(bool),
    Num(i64),
    /// A number that is not an int, as `f64::to_bits` gives it.
    Float(u64),
    Text(Vec<u16>),
    Object(Vec<(String, Js)>),
    Array(Vec<Js>),
    Bytes(Vec<u8>),
}

fn js(v: &Value) -> Js {
    match v {
        Value::Null => Js::Null,
        Value::Undefined => Js::Undefined,
        Value::Bool(b) => Js::Bool(*b),
        Value::Int(i) => Js::Num(i64::from(*i)),
        Value::Float(bits) => Js::Float(*bits),
        Value::Text(s) => Js::Text(s.encode_utf16().collect()),
        Value::Object(f) => Js::Object(f.iter().map(|(k, v)| (k.clone(), js(v))).collect()),
        Value::Array(a) => Js::Array(a.iter().map(js).collect()),
        Value::Bytes(b) => Js::Bytes(b.clone()),
    }
}

/// The bytes JavaScript's encoder writes: a lone half as U+FFFD.
fn to_value(v: &Js) -> Value {
    match v {
        Js::Undefined => Value::Undefined,
        Js::Null => Value::Null,
        Js::Bool(b) => Value::Bool(*b),
        Js::Num(n) => Value::Int(i32::try_from(*n).unwrap()),
        Js::Float(bits) => Value::Float(*bits),
        Js::Text(u) => Value::Text(String::from_utf16_lossy(u)),
        Js::Object(f) => Value::Object(f.iter().map(|(k, v)| (k.clone(), to_value(v))).collect()),
        Js::Array(a) => Value::Array(a.iter().map(to_value).collect()),
        Js::Bytes(b) => Value::Bytes(b.clone()),
    }
}

/// An index as JavaScript reads a property name.
fn index(name: &str) -> Option<usize> {
    let canonical =
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) && (name == "0" || !name.starts_with('0'));
    canonical.then(|| name.parse().ok()).flatten()
}

/// `cur[name]`, own properties only.
fn get(cur: &Js, name: &str) -> Js {
    match cur {
        Js::Object(f) => f.iter().find(|(k, _)| k == name).map_or(Js::Undefined, |(_, v)| v.clone()),
        Js::Array(a) if name == "length" => Js::Num(i64::try_from(a.len()).unwrap()),
        Js::Array(a) => index(name).and_then(|i| a.get(i)).cloned().unwrap_or(Js::Undefined),
        Js::Text(u) if name == "length" => Js::Num(i64::try_from(u.len()).unwrap()),
        Js::Text(u) => index(name).and_then(|i| u.get(i)).map_or(Js::Undefined, |&c| Js::Text(vec![c])),
        Js::Bytes(b) if name == "length" => Js::Num(i64::try_from(b.len()).unwrap()),
        Js::Bytes(b) => index(name).and_then(|i| b.get(i)).map_or(Js::Undefined, |&c| Js::Num(i64::from(c))),
        _ => Js::Undefined,
    }
}

/// `typeof v === 'object' && v !== null`.
fn is_object(v: &Js) -> bool {
    matches!(v, Js::Object(_) | Js::Array(_) | Js::Bytes(_))
}

/// `Object.hasOwn(v, name)`.
fn has_own(v: &Js, name: &str) -> bool {
    match v {
        Js::Object(f) => f.iter().any(|(k, _)| k == name),
        Js::Array(a) => name == "length" || index(name).is_some_and(|i| i < a.len()),
        Js::Bytes(b) => index(name).is_some_and(|i| i < b.len()),
        _ => false,
    }
}

/// `leafAt` (220).
fn leaf(row: &Js, path: &[String]) -> Js {
    let mut cur = row.clone();
    for p in path {
        if matches!(cur, Js::Null | Js::Undefined) {
            return Js::Undefined;
        }
        cur = get(&cur, p);
    }
    cur
}

/// `Object.is`, for a new value: an object, an array or bytes written is
/// never one already held. Two floats are read as JavaScript reads them,
/// as numbers: any two NaNs are the same, whatever their bits, and -0 is
/// not 0 (an int here, so never a float).
fn object_is(a: &Js, b: &Js) -> bool {
    match (a, b) {
        (Js::Float(x), Js::Float(y)) => {
            let (x, y) = (f64::from_bits(*x), f64::from_bits(*y));
            (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
        }
        _ => !is_object(a) && !is_object(b) && a == b,
    }
}

/// `shallowCopy` (199), as `pathCopy` calls it before it sets `step`,
/// with the kernel's split: an array is kept for an index inside it or
/// equal to its length, as data 5 keeps it, and becomes a clean `{}`,
/// counted, for any other step, where data 5 keeps it with a named field
/// or a hole.
fn copy_for_set(v: &Js, step: &str, split: &mut u32) -> Js {
    match v {
        Js::Object(f) => Js::Object(f.clone()),
        Js::Array(a) if index(step).is_some_and(|i| i <= a.len()) => Js::Array(a.clone()),
        Js::Array(_) => {
            *split += 1;
            Js::Object(Vec::new())
        }
        Js::Text(u) => Js::Object(u.iter().enumerate().map(|(i, &c)| (i.to_string(), Js::Text(vec![c]))).collect()),
        Js::Bytes(b) => {
            Js::Object(b.iter().enumerate().map(|(i, &c)| (i.to_string(), Js::Num(i64::from(c)))).collect())
        }
        _ => Js::Object(Vec::new()),
    }
}

/// `dst[name] = v` on an object, or on an array kept for an index inside
/// it or at its end.
fn put(dst: &mut Js, name: &str, v: Js) {
    if let Js::Array(a) = dst {
        let i = index(name).expect("an array is kept only for an index");
        if i < a.len() {
            a[i] = v;
        } else {
            a.push(v);
        }
        return;
    }
    let Js::Object(f) = dst else { unreachable!("a copy for a write is an object or an array") };
    match f.iter_mut().find(|(k, _)| k == name) {
        Some((_, old)) => *old = v,
        None => f.push((name.to_string(), v)),
    }
}

/// `pathCopy` (275).
fn path_copy(row: &Js, path: &[String], value: &Js, split: &mut u32) -> Js {
    if path.is_empty() {
        return value.clone();
    }
    let mut root = copy_for_set(row, &path[0], split);
    fill(&mut root, path, value, split);
    root
}

fn fill(dst: &mut Js, path: &[String], value: &Js, split: &mut u32) {
    let (p, rest) = path.split_first().unwrap();
    if rest.is_empty() {
        put(dst, p, value.clone());
        return;
    }
    let cur = get(dst, p);
    let mut next = if is_object(&cur) { copy_for_set(&cur, &rest[0], split) } else { Js::Object(Vec::new()) };
    fill(&mut next, rest, value, split);
    put(dst, p, next);
}

/// `pathDelete` (238): `Ok(None)` for its null, `Err` for its throw.
fn path_delete(row: &Js, path: &[String]) -> Result<Option<Js>, ()> {
    let (last, before) = path.split_last().unwrap();
    let mut probe = row.clone();
    for p in before {
        if !is_object(&probe) {
            return Ok(None);
        }
        probe = get(&probe, p);
    }
    if !is_object(&probe) || !has_own(&probe, last) {
        return Ok(None);
    }
    if matches!(probe, Js::Array(_)) {
        return Err(());
    }
    if get(&probe, last) == Js::Undefined {
        return Ok(None);
    }
    Ok(Some(drop_at(row, path)))
}

/// The copy `pathDelete` makes: `shallowCopy` keeps an array and spreads
/// bytes; then `delete dst[last]`.
fn drop_at(v: &Js, path: &[String]) -> Js {
    let (p, rest) = path.split_first().unwrap();
    let mut copy = match v {
        Js::Bytes(b) => {
            Js::Object(b.iter().enumerate().map(|(i, &c)| (i.to_string(), Js::Num(i64::from(c)))).collect())
        }
        other => other.clone(),
    };
    match &mut copy {
        Js::Object(f) => {
            let i = f.iter().position(|(k, _)| k == p).unwrap();
            if rest.is_empty() {
                f.remove(i);
            } else {
                f[i].1 = drop_at(&f[i].1, rest);
            }
        }
        Js::Array(a) => {
            let i = index(p).unwrap();
            a[i] = drop_at(&a[i], rest);
        }
        _ => unreachable!("pathDelete steps only through objects"),
    }
    copy
}

/// Whether an edit refuses `path` as [`Refused::Inherited`]: a name of
/// `Object.prototype` at any step, or, for a write, a step below bytes
/// that is not an index or `length`, as `leafAt` (220) walks to it.
fn inherited(row: &Js, path: &[String], write: bool) -> bool {
    if path.iter().any(|p| OBJECT_PROTOTYPE.contains(&p.as_str())) {
        return true;
    }
    let mut cur = row.clone();
    for p in path {
        match cur {
            Js::Null | Js::Undefined => return false,
            Js::Bytes(_) if write && p != "length" && index(p).is_none() => return true,
            _ => cur = get(&cur, p),
        }
    }
    false
}

fn depth_of(v: &Js) -> u32 {
    match v {
        Js::Object(f) => 1 + f.iter().map(|(_, v)| depth_of(v)).max().unwrap_or(0),
        Js::Array(a) => 1 + a.iter().map(depth_of).max().unwrap_or(0),
        _ => 0,
    }
}

impl Rng {
    fn name(&mut self) -> String {
        self.pick(&["a", "b", "x", "0", "1", "2", "01", "length", "", "toString", "a", "b", "x", "0", "1"]).to_string()
    }

    fn value(&mut self, deep: u32) -> Value {
        match self.index(if deep == 0 { 8 } else { 12 }) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => Value::Bool(self.index(2) == 1),
            3 => Value::Int(*self.pick(&[0, 1, 2, 3, -1, 200, 4096])),
            // -0, a NaN, 1.5, the infinities, 2^31 and the largest number.
            4 => Value::Float(*self.pick(&[
                0x8000_0000_0000_0000,
                0x7ff8_0000_0000_0000,
                0x3ff8_0000_0000_0000,
                0x7ff0_0000_0000_0000,
                0xfff0_0000_0000_0000,
                0x41e0_0000_0000_0000,
                0x7fef_ffff_ffff_ffff,
            ])),
            5 | 6 => t(self.pick(&["", "a", "ab", "\u{e9}", "a\u{1f600}", "length"])),
            7 => Value::Bytes(self.pick::<&[u8]>(&[&[], &[1], &[1, 2], &[0, 255, 3]]).to_vec()),
            8..=10 => {
                let mut fields: Vec<(String, Value)> = Vec::new();
                for _ in 0..self.index(4) {
                    let key = self.name();
                    if fields.iter().all(|(k, _)| *k != key) {
                        let v = self.value(deep - 1);
                        fields.push((key, v));
                    }
                }
                Value::Object(fields)
            }
            _ => Value::Array((0..self.index(3)).map(|_| self.value(deep - 1)).collect()),
        }
    }

    /// A path: mostly the names a row holds, then some it may not.
    fn path(&mut self, row: &Js) -> Vec<String> {
        let mut path = Vec::new();
        let mut cur = row.clone();
        for _ in 0..self.index(5) {
            let name = match &cur {
                Js::Object(f) if !f.is_empty() && self.index(4) > 0 => self.pick(f).0.clone(),
                Js::Array(a) if !a.is_empty() && self.index(4) > 0 => self.index(a.len()).to_string(),
                _ => self.name(),
            };
            cur = get(&cur, &name);
            path.push(name);
        }
        path
    }
}

/// The path as steps, a name that is an index sometimes as a number.
fn steps<'a>(path: &'a [String], rng: &mut Rng) -> Vec<Step<'a>> {
    path.iter()
        .map(|p| match index(p) {
            Some(i) if rng.index(2) == 0 => Step::Number(u64::try_from(i).unwrap()),
            _ => Step::Text(p),
        })
        .collect()
}

#[test]
fn seeded_edits_agree_with_a_model_of_data_5() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut changed, mut same, mut holes, mut split, mut spread) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let (mut by_name, mut below_bytes) = (0u32, 0u32);
    for _ in 0..40_000 {
        let row = rng.value(3);
        let row_js = js(&row);
        let path = rng.path(&row_js);
        let path_steps = steps(&path, &mut rng);
        let new = rng.value(2);
        let new_js = js(&new);
        let (row_bytes, new_bytes) = (enc(&row), enc(&new));

        // A write.
        let mut out = Vec::new();
        let edit = set_at(&row_bytes, &path_steps[..], &new_bytes, &mut out);
        let named = path.iter().any(|p| OBJECT_PROTOTYPE.contains(&p.as_str()));
        if inherited(&row_js, &path, true) {
            assert_eq!(edit, Err(Refused::Inherited), "{row:?} {path:?} {new:?}");
            assert!(out.is_empty());
            by_name += u32::from(named);
            below_bytes += u32::from(!named);
        } else {
            let model_same = object_is(&leaf(&row_js, &path), &new_js);
            let mut splits = 0;
            let model = path_copy(&row_js, &path, &new_js, &mut splits);
            match edit {
                Ok(Edit::Same) => {
                    assert!(model_same, "{row:?} {path:?} {new:?}");
                    assert!(out.is_empty());
                    assert!(leaf_at(&row_bytes, &path_steps[..]).unwrap().is(&new_bytes));
                    same += 1;
                }
                Ok(Edit::Changed) => {
                    assert!(!model_same, "{row:?} {path:?} {new:?}");
                    let mut r = Reader::new(&out);
                    let got = r.value_tree().expect("a new row is read strictly");
                    assert!(r.is_done());
                    assert_eq!(got, to_value(&model), "{row:?} {path:?} {new:?}");
                    // Reading the leaf back gives the value set.
                    assert_eq!(leaf_at(&out, &path_steps[..]), Ok(Leaf::Value(&new_bytes[..])), "{row:?} {path:?}");
                    changed += 1;
                    split += u32::from(splits > 0);
                    spread += u32::from(matches!(row_js, Js::Text(_) | Js::Bytes(_)) && !path.is_empty());
                }
                Err(why) => {
                    assert_eq!(why, Refused::TooDeep, "{row:?} {path:?} {new:?}");
                    assert!(depth_of(&model) > DEPTH_MAX || path.len() + 1 > 60);
                }
            }
        }

        // A remove, of the same path.
        if path.is_empty() {
            continue;
        }
        let mut out = Vec::new();
        let edit = remove_at(&row_bytes, &path_steps[..], &mut out);
        if inherited(&row_js, &path, false) {
            assert_eq!(edit, Err(Refused::Inherited), "{row:?} {path:?}");
            assert!(out.is_empty());
            continue;
        }
        match (edit, path_delete(&row_js, &path)) {
            (Ok(Edit::Same), Ok(None)) => assert!(out.is_empty()),
            (Ok(Edit::Changed), Ok(Some(model))) => {
                let mut r = Reader::new(&out);
                assert_eq!(r.value_tree(), Ok(to_value(&model)), "{row:?} {path:?}");
                assert!(r.is_done());
                assert_eq!(leaf_at(&out, &path_steps[..]), Ok(Leaf::Undefined));
                changed += 1;
            }
            (Err(Refused::SparseHole), Err(())) => {
                assert!(out.is_empty());
                holes += 1;
            }
            (edit, model) => panic!("{row:?} {path:?}: {edit:?} against {model:?}"),
        }
    }
    // Each kind of case came up often enough to mean something.
    assert!(
        changed > 10_000
            && same > 2_000
            && holes > 200
            && split > 200
            && spread > 200
            && by_name > 2_000
            && below_bytes > 500,
        "{changed} changed, {same} same, {holes} holes, {split} split, {spread} spread, \
         {by_name} refused by name, {below_bytes} refused below bytes"
    );
}

// A field write of the same length, written over the old leaf's bytes in
// place (the kernel's design 2.3). Where the path leads through objects and
// arrays' items to a value that is there, `set_at`'s row is the old one with
// that value's bytes written over: it keeps the array for an index inside
// it, as data 5 does (3.6; V5-59). A leaf of the same length can still nest
// past 60. These pin what that way of writing may lean on, and where it must
// not.

/// `row` with the bytes of the leaf at `path` written over by `new`: none
/// unless the leaf is a value the row holds and `new` has its length.
fn written_over(row: &[u8], path: &[Step<'_>], new: &[u8]) -> Option<Vec<u8>> {
    let Ok(Leaf::Value(old)) = leaf_at(row, path) else { return None };
    if old.len() != new.len() {
        return None;
    }
    let start = old.as_ptr().addr() - row.as_ptr().addr();
    let mut out = row.to_vec();
    out[start..start + new.len()].copy_from_slice(new);
    Some(out)
}

/// Whether every step of `path` walks into an object of `row`.
fn walks_objects_only(row: &[u8], path: &[Step<'_>]) -> bool {
    (0..path.len()).all(|i| matches!(leaf_at(row, &path[..i]), Ok(Leaf::Value(v)) if v.first() == Some(&OBJECT)))
}

/// `set_at`'s answer and the bytes it wrote.
fn set_bytes(row: &[u8], path: &[Step<'_>], new: &[u8]) -> Result<(Edit, Vec<u8>), Refused> {
    let mut out = Vec::new();
    set_at(row, path, new, &mut out).map(|edit| (edit, out))
}

#[test]
fn a_same_length_leaf_is_written_over_only_where_every_step_walks_an_object() {
    // Through objects, writing over the leaf gives `set_at`'s row.
    let row = enc(&obj(&[("a", obj(&[("b", n(1)), ("c", t("x"))]))]));
    let path = [s("a"), s("b")];
    assert!(walks_objects_only(&row, &path));
    let over = written_over(&row, &path, &enc(&n(2))).unwrap();
    assert_eq!(set_bytes(&row, &path, &enc(&n(2))), Ok((Edit::Changed, over)));
    // `Same` is `Object.is` on the leaf, as `set_at` gives it, not equal
    // bytes: an object written over an equal one is a change.
    assert_eq!(set_bytes(&row, &path, &enc(&n(1))), Ok((Edit::Same, Vec::new())));
    let row = enc(&obj(&[("a", obj(&[]))]));
    assert_eq!(written_over(&row, &[s("a")], &enc(&obj(&[]))).as_ref(), Some(&row));
    assert_eq!(set_bytes(&row, &[s("a")], &enc(&obj(&[]))), Ok((Edit::Changed, row.clone())));

    // Through an array's item, `set_at` keeps the array, so its row is the
    // one written over too, though the step is not into an object.
    let row = enc(&obj(&[("a", arr(&[n(1), n(2)]))]));
    let path = [s("a"), Step::Number(0)];
    assert!(!walks_objects_only(&row, &path));
    let over = written_over(&row, &path, &enc(&n(3))).unwrap();
    assert_eq!(Reader::new(&over).value_tree(), Ok(obj(&[("a", arr(&[n(3), n(2)]))])));
    assert_eq!(set_bytes(&row, &path, &enc(&n(3))), Ok((Edit::Changed, over)));
    // A whole row that is an array.
    let row = enc(&arr(&[n(1), n(2)]));
    let over = written_over(&row, &[Step::Number(1)], &enc(&n(5))).unwrap();
    assert_eq!(Reader::new(&over).value_tree(), Ok(arr(&[n(1), n(5)])));
    assert_eq!(set_bytes(&row, &[Step::Number(1)], &enc(&n(5))), Ok((Edit::Changed, over)));

    // Past 60 deep: a value nested 60 deep written over a text of its
    // length, one step down. `set_at` refuses it; written over, the row
    // nests 61 deep and its strict read refuses it.
    let mut deep = n(1);
    for _ in 0..DEPTH_MAX {
        deep = obj(&[("k", deep)]);
    }
    let new = enc(&deep);
    let text = t(&"x".repeat(new.len() - 3));
    assert_eq!(enc(&text).len(), new.len());
    let row = enc(&obj(&[("s", text)]));
    assert!(walks_objects_only(&row, &[s("s")]));
    let over = written_over(&row, &[s("s")], &new).unwrap();
    assert_eq!(Reader::new(&over).value_tree(), Err(Refused::TooDeep));
    assert_eq!(set_bytes(&row, &[s("s")], &new), Err(Refused::TooDeep));
}

#[test]
fn seeded_same_length_writes_through_objects_give_set_ats_row() {
    let mut rng = Rng(0x6a09_e667_f3bc_c908);
    let (mut over, mut same, mut items) = (0u32, 0u32, 0u32);
    for _ in 0..200_000 {
        let row = rng.value(3);
        let path = rng.path(&js(&row));
        if path.is_empty() {
            continue;
        }
        let path_steps = steps(&path, &mut rng);
        let row_bytes = enc(&row);
        // A new value of the old leaf's length, from a few draws.
        let Ok(Leaf::Value(old)) = leaf_at(&row_bytes, &path_steps[..]) else { continue };
        let Some(new_bytes) = (0..32).map(|_| enc(&rng.value(2))).find(|b| b.len() == old.len()) else { continue };
        let written = written_over(&row_bytes, &path_steps, &new_bytes).expect("the leaf's length");
        // A leaf the row holds as a value is reached through objects and
        // arrays' items alone, and `set_at` keeps both.
        match set_bytes(&row_bytes, &path_steps, &new_bytes) {
            Ok((Edit::Changed, out)) => {
                assert_eq!(out, written, "{row:?} {path:?}");
                if walks_objects_only(&row_bytes, &path_steps) {
                    over += 1;
                } else {
                    items += 1;
                }
            }
            Ok((Edit::Same, _)) => {
                assert_eq!(written, row_bytes, "{row:?} {path:?}");
                same += 1;
            }
            Err(why) => panic!("{row:?} {path:?}: {why:?}"),
        }
    }
    assert!(over > 2_000 && same > 500 && items > 800, "{over} written over, {same} same, {items} through an item");
}

// `set_or_span` says where the old leaf sits only where the path leads
// through objects and arrays to a value that is there, after `set_at`'s own
// checks in its order. The kernel's fold writes a new leaf of the same
// length there in place, and splices one of another length in, so each
// answer must be `set_at`'s, and its row the splice, at any length.

/// `row` with its bytes `start..start + len` replaced by `new`.
fn spliced(row: &[u8], start: u64, len: u64, new: &[u8]) -> Vec<u8> {
    let (start, len) = (usize::try_from(start).unwrap(), usize::try_from(len).unwrap());
    let mut out = row[..start].to_vec();
    out.extend_from_slice(new);
    out.extend_from_slice(&row[start + len..]);
    out
}

/// `set_or_span`'s answer, its row held to be `set_at`'s where it makes one
/// and nothing written where it makes none.
fn leaf_span(row: &[u8], path: &[Step<'_>], new: &[u8]) -> Result<Span, Refused> {
    let mut out = Vec::new();
    let span = set_or_span(row, path, new, &mut out);
    if span == Ok(Span::Made) {
        assert_eq!(set_bytes(row, path, new), Ok((Edit::Changed, out)));
    } else {
        assert!(out.is_empty(), "{path:?}: {span:?}");
    }
    span
}

#[test]
fn a_leaf_span_is_given_only_for_a_value_that_is_there() {
    // Through objects: the old leaf's bytes, and `set_at`'s row is the old
    // one with them replaced, at the same length or not.
    let row = enc(&obj(&[("a", obj(&[("b", n(1)), ("c", t("x"))])), ("d", n(2))]));
    let path = [s("a"), s("c")];
    let Ok(Span::Leaf { start, len }) = leaf_span(&row, &path, &enc(&t("y"))) else { panic!("a span") };
    assert_eq!(
        Ok(Leaf::Value(&row[usize::try_from(start).unwrap()..][..usize::try_from(len).unwrap()])),
        leaf_at(&row, &path[..])
    );
    for new in [enc(&t("y")), enc(&t("longer")), enc(&n(7))] {
        assert_eq!(set_bytes(&row, &path, &new), Ok((Edit::Changed, spliced(&row, start, len, &new))));
    }
    // An empty path's leaf is the whole row.
    assert_eq!(leaf_span(&row, &[], &enc(&n(1))), Ok(Span::Leaf { start: 0, len: u64::try_from(row.len()).unwrap() }));
    // `Same` is `Leaf::is`, as `set_at` gives it: an equal object is not.
    assert_eq!(leaf_span(&row, &[s("a"), s("b")], &enc(&n(1))), Ok(Span::Same));
    let row = enc(&obj(&[("a", obj(&[]))]));
    assert_eq!(leaf_span(&row, &[s("a")], &enc(&obj(&[]))), Ok(Span::Leaf { start: 4, len: 2 }));

    // Through an array too, for an index inside it.
    let row = enc(&obj(&[("a", arr(&[n(1), n(2)]))]));
    assert_eq!(leaf_span(&row, &[s("a"), Step::Number(0)], &enc(&n(3))), Ok(Span::Leaf { start: 6, len: 2 }));
    assert_eq!(leaf_span(&enc(&arr(&[n(1)])), &[s("0")], &enc(&n(3))), Ok(Span::Leaf { start: 2, len: 2 }));

    // At an array's end, on a missing field, and into a text or a number,
    // the row is made.
    assert_eq!(leaf_span(&row, &[s("a"), Step::Number(2)], &enc(&n(3))), Ok(Span::Made));
    assert_eq!(leaf_span(&row, &[s("a"), Step::Number(3)], &enc(&n(3))), Ok(Span::Made));
    assert_eq!(leaf_span(&row, &[s("b")], &enc(&n(3))), Ok(Span::Made));
    assert_eq!(leaf_span(&enc(&t("ab")), &[Step::Number(0)], &enc(&t("c"))), Ok(Span::Made));
    assert_eq!(leaf_span(&enc(&obj(&[("a", n(1))])), &[s("a"), s("b")], &enc(&n(3))), Ok(Span::Made));
    // A write of undefined to a field the row lacks leaves it as it was.
    assert_eq!(leaf_span(&enc(&obj(&[])), &[s("a")], &enc(&U)), Ok(Span::Same));

    // The refusals `set_at` makes before it writes, in its order.
    let row = enc(&obj(&[("a", n(1))]));
    assert_eq!(leaf_span(&row, &[s("toString")], &enc(&n(1))), Err(Refused::Inherited));
    assert_eq!(leaf_span(&row, &[s("b"), s("__proto__")], &enc(&n(1))), Err(Refused::Inherited));
    // A new value that does not parse, as `depth` refuses it.
    let bad = leaf_span(&row, &[s("a")], &[OBJECT]);
    assert!(bad.is_err());
    assert_eq!(bad.map(|_| ()), set_bytes(&row, &[s("a")], &[OBJECT]).map(|_| ()));
    // A leaf of the same length that would nest past 60 is refused, as
    // `set_at` refuses it; the same leaf as it is, is `Same` first.
    let mut deep = n(1);
    for _ in 0..DEPTH_MAX {
        deep = obj(&[("k", deep)]);
    }
    let new = enc(&deep);
    let row = enc(&obj(&[("s", t(&"x".repeat(new.len() - 3)))]));
    assert_eq!(leaf_span(&row, &[s("s")], &new), Err(Refused::TooDeep));
    assert_eq!(set_bytes(&row, &[s("s")], &new), Err(Refused::TooDeep));
    let row = enc(&obj(&[("s", n(5))]));
    assert_eq!(leaf_span(&row, &[s("s")], &enc(&n(5))), Ok(Span::Same));
}

#[test]
fn seeded_leaf_spans_agree_with_set_at() {
    // Every answer of `set_or_span` is `set_at`'s: a refusal is the same
    // refusal, `Same` is `Same`, and a span is where `set_at` writes the
    // new leaf into the old row, at any length. A row is made only where no
    // value is there.
    let mut rng = Rng(0xbb67_ae85_84ca_a73b);
    let (mut at, mut in_place, mut same, mut copy, mut refused) = (0u32, 0u32, 0u32, 0u32, 0u32);
    for _ in 0..100_000 {
        let row = rng.value(3);
        let path = rng.path(&js(&row));
        let path_steps = steps(&path, &mut rng);
        let row_bytes = enc(&row);
        let Ok(old) = leaf_at(&row_bytes, &path_steps[..]) else {
            // Both refuse as the leaf does.
            let new = enc(&rng.value(2));
            let (edit, span) = (set_bytes(&row_bytes, &path_steps, &new), leaf_span(&row_bytes, &path_steps, &new));
            assert!(edit.is_err() && edit.map(|_| ()) == span.map(|_| ()), "{row:?} {path:?}");
            refused += 1;
            continue;
        };
        // Half the time, a new value of the old leaf's length.
        let new_bytes = match old {
            Leaf::Value(v) if rng.index(2) == 0 => {
                (0..32).map(|_| enc(&rng.value(2))).find(|b| b.len() == v.len()).unwrap_or_else(|| enc(&rng.value(2)))
            }
            _ => enc(&rng.value(2)),
        };
        let span = leaf_span(&row_bytes, &path_steps, &new_bytes);
        let edit = set_bytes(&row_bytes, &path_steps, &new_bytes);
        let there = matches!(old, Leaf::Value(_));
        match span {
            Err(why) => {
                assert_eq!(edit, Err(why), "{row:?} {path:?}");
                refused += 1;
            }
            Ok(Span::Same) => {
                assert_eq!(edit, Ok((Edit::Same, Vec::new())), "{row:?} {path:?}");
                same += 1;
            }
            Ok(Span::Leaf { start, len }) => {
                assert!(there, "{row:?} {path:?}");
                let start_ix = usize::try_from(start).unwrap();
                assert_eq!(old, Leaf::Value(&row_bytes[start_ix..start_ix + usize::try_from(len).unwrap()]));
                assert_eq!(edit, Ok((Edit::Changed, spliced(&row_bytes, start, len, &new_bytes))), "{row:?} {path:?}");
                at += 1;
                if usize::try_from(len).unwrap() == new_bytes.len() {
                    in_place += 1;
                }
            }
            Ok(Span::Made) => {
                assert!(!there, "{row:?} {path:?}");
                copy += 1;
            }
        }
    }
    assert!(
        at > 10_000 && in_place > 2_000 && same > 1_000 && copy > 10_000 && refused > 2_000,
        "{at} spans, {in_place} of the same length, {same} same, {copy} made, {refused} refused"
    );
}

#[test]
fn a_change_read_from_bytes_edits_as_its_steps_do() {
    // The edits walk a change's path where it sits in the change's bytes,
    // with no copy into a slice. Each gives what the same steps give as a
    // slice: the same answer, and the same bytes out.
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut keys = Keys::new();
    let mut walked = 0u32;
    for _ in 0..20_000 {
        let row = rng.value(3);
        let path = rng.path(&js(&row));
        let path_steps = steps(&path, &mut rng);
        let (row_bytes, new_bytes) = (enc(&row), enc(&rng.value(2)));
        let mut change = Vec::new();
        put_change(&mut change, &[s("r")], &path_steps, None, Some(&new_bytes));
        let c = Reader::new(&change).change(Type::Update, false, &mut keys).expect("a change of good steps reads");
        let (list, slice) = (c.path(), &path_steps[..]);
        assert_eq!(
            (list.step_count(), list.split_step().map(|(step, _)| step)),
            (slice.step_count(), slice.split_step().map(|(step, _)| step))
        );
        assert_eq!(names_inherited(list), names_inherited(slice), "{path:?}");
        assert_eq!(leaf_at(&row_bytes, list), leaf_at(&row_bytes, slice), "{row:?} {path:?}");
        let (mut a, mut b) = (Vec::new(), Vec::new());
        assert_eq!(set_at(&row_bytes, list, &new_bytes, &mut a), set_at(&row_bytes, slice, &new_bytes, &mut b));
        assert_eq!(a, b, "{row:?} {path:?}");
        let (mut a, mut b) = (Vec::new(), Vec::new());
        assert_eq!(remove_at(&row_bytes, list, &mut a), remove_at(&row_bytes, slice, &mut b));
        assert_eq!(a, b, "{row:?} {path:?}");
        // A list part walked is the rest of the path.
        if let Some((_, rest)) = list.split_step() {
            assert_eq!(leaf_at(&row_bytes, rest), leaf_at(&row_bytes, &path_steps[1..]), "{row:?} {path:?}");
            walked += 1;
        }
    }
    assert!(walked > 5_000, "{walked}");
}

/// The float's leaf, as `data` 5's `Object.is` reads it (SHAPES 4,
/// 10.6): a NaN written over a NaN
/// leaves the row as it was, and so does -0 over -0; -0 over 0 and 0 over
/// -0 are changes. The strict read takes a NaN in one form of bits only,
/// so a compare of bytes gives each of these, and no other NaN can be
/// written over one.
#[test]
fn a_nan_over_a_nan_is_the_same_and_minus_zero_is_not_zero() {
    let (nan, minus_zero, zero) = (Value::Float(0x7ff8_0000_0000_0000), Value::Float(0x8000_0000_0000_0000), n(0));
    let leaf = [s("x")];
    let cases = [
        (&nan, &nan, Edit::Same),
        (&minus_zero, &minus_zero, Edit::Same),
        (&minus_zero, &zero, Edit::Changed),
        (&zero, &minus_zero, Edit::Changed),
        (&nan, &minus_zero, Edit::Changed),
    ];
    for (held, new, want) in cases {
        let row = enc(&obj(&[("x", held.clone())]));
        let mut out = Vec::new();
        assert_eq!(set_at(&row, &leaf[..], &enc(new), &mut out), Ok(want), "{held:?} {new:?}");
        assert_eq!(leaf_at(&row, &leaf[..]).unwrap().is(&enc(new)), want == Edit::Same, "{held:?} {new:?}");
        let span = leaf_span(&row, &leaf, &enc(new)).unwrap();
        assert_eq!(span == Span::Same, want == Edit::Same, "{held:?} {new:?}");
        if want == Edit::Changed {
            assert_eq!(out, enc(&obj(&[("x", new.clone())])));
        }
    }
    // A NaN in another form never reads, so it is never written over one.
    let row = enc(&obj(&[("x", nan.clone())]));
    let other = enc(&Value::Float(0x7ff8_0000_0000_0001));
    assert_eq!(set_at(&row, &leaf[..], &other, &mut Vec::new()), Err(Refused::OtherNan));
    assert_eq!(leaf_span(&row, &leaf, &other), Err(Refused::OtherNan));
    // Below a float, as below an int, a write makes a clean `{}`.
    let mut out = Vec::new();
    assert_eq!(set_at(&row, &[s("x"), s("y")][..], &enc(&n(1)), &mut out), Ok(Edit::Changed));
    assert_eq!(out, enc(&obj(&[("x", obj(&[("y", n(1))]))])));
}

// `shape_at`: what `shape-rule.2` reads of a write's parents (V5-59; the
// kernel's design 2.5). A field write below a text, a number or null, or
// an array stepped by a name, `length` or an index past its end, is
// `bad-shape`; a remove of an array's own item or `length` is
// `sparse-hole`; an index inside an array or at its end is taken.

#[test]
fn shape_at_reads_each_parent_by_its_kind() {
    use wire::edit::{shape_at, Shape};
    let at = |row: &Value, path: &[Step<'_>], remove: bool| shape_at(&enc(row), path, remove).unwrap();
    let row = obj(&[
        ("o", obj(&[("x", n(1))])),
        ("a", arr(&[obj(&[("x", n(1))]), n(2)])),
        ("t", t("ab")),
        ("n", n(3)),
        ("f", Value::Float(0x3ff8_0000_0000_0000)),
        ("z", Value::Null),
        ("u", U),
        ("b", Value::Bool(true)),
        ("y", Value::Bytes(vec![1, 2])),
    ]);
    // Objects and booleans take any step below, absent or not.
    for path in [vec![s("o"), s("x")], vec![s("o"), s("q")], vec![s("q")], vec![s("b"), s("r")]] {
        assert_eq!(at(&row, &path, false), Shape::Fits, "{path:?}");
        assert_eq!(at(&row, &path, true), Shape::Fits, "{path:?}");
    }
    // A parent absent, undefined, or below what a boolean gives way to
    // refuses a write; a remove past it changes nothing.
    let below = |a, b| vec![s(a), s("q"), s(b)];
    for path in [below("o", "r"), below("q", "r"), vec![s("u"), s("r")], below("u", "r"), below("b", "r")] {
        assert_eq!(at(&row, &path, false), Shape::AbsentPath, "{path:?}");
        assert_eq!(at(&row, &path, true), Shape::Fits, "{path:?}");
    }
    // A text, a number, a float and null refuse a write below them; a
    // remove below them changes nothing.
    for name in ["t", "n", "f", "z"] {
        for below in [s("x"), s("0"), s("length")] {
            assert_eq!(at(&row, &[s(name), below], false), Shape::BadShape, "{name}");
            assert_eq!(at(&row, &[s(name), below], true), Shape::Fits, "{name}");
        }
    }
    // The row itself as a parent.
    assert_eq!(at(&t("ab"), &[s("x")], false), Shape::BadShape);
    assert_eq!(at(&n(1), &[s("x")], false), Shape::BadShape);
    assert_eq!(at(&Value::Null, &[s("x")], false), Shape::BadShape);
    assert_eq!(at(&Value::Bool(false), &[s("x")], false), Shape::Fits);
    assert_eq!(at(&U, &[s("x")], false), Shape::AbsentPath);
    // An array: an index inside it or at its end is taken, and a step
    // below an item reads the item; a name, `length` or an index past its
    // end refuses a write.
    assert_eq!(at(&row, &[s("a"), Step::Number(1)], false), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), Step::Number(2)], false), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), Step::Number(2), s("x")], false), Shape::AbsentPath);
    assert_eq!(at(&row, &[s("a"), Step::Number(0), s("x")], false), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), Step::Number(1), s("x")], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("a"), Step::Number(3)], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("a"), s("x")], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("a"), s("length")], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("a"), s("01")], false), Shape::BadShape);
    assert_eq!(at(&arr(&[]), &[s("0")], false), Shape::Fits);
    assert_eq!(at(&arr(&[]), &[s("x")], false), Shape::BadShape);
    // A remove: an array's own item or `length` is a hole; any other
    // remove through an array changes nothing; through an item it walks on.
    assert_eq!(at(&row, &[s("a"), Step::Number(0)], true), Shape::SparseHole);
    assert_eq!(at(&row, &[s("a"), s("length")], true), Shape::SparseHole);
    assert_eq!(at(&row, &[s("a"), Step::Number(2)], true), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), s("x")], true), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), s("x"), s("y")], true), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), Step::Number(0), s("x")], true), Shape::Fits);
    assert_eq!(at(&row, &[s("a"), Step::Number(1), s("x")], true), Shape::Fits);
    assert_eq!(at(&arr(&[n(1)]), &[s("0")], true), Shape::SparseHole);
    // Bytes: an index inside them or `length` reads a number, which
    // refuses a write below it; an index past the end reads nothing; any
    // other name is `shape-rule.3`'s, so this walk stops with no refusal.
    assert_eq!(at(&row, &[s("y"), Step::Number(0)], false), Shape::Fits);
    assert_eq!(at(&row, &[s("y"), Step::Number(0), s("x")], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("y"), s("length"), s("x")], false), Shape::BadShape);
    assert_eq!(at(&row, &[s("y"), Step::Number(5)], false), Shape::Fits);
    assert_eq!(at(&row, &[s("y"), Step::Number(5), s("x")], false), Shape::AbsentPath);
    assert_eq!(at(&row, &[s("y"), s("x"), s("q")], false), Shape::Fits);
    assert_eq!(at(&row, &[s("y"), Step::Number(0)], true), Shape::Fits);
    // The first step that refuses decides: a hole past a text is not read.
    assert_eq!(at(&obj(&[("t", t("a"))]), &[s("t"), s("x")], false), Shape::BadShape);
}

#[test]
fn proto_is_told_apart_from_the_other_inherited_names() {
    use wire::edit::{names_inherited_but_proto, names_proto};
    let p: &[Step<'_>] = &[s("a"), s("__proto__")];
    assert!(names_proto(p) && !names_inherited_but_proto(p) && names_inherited(p));
    let p: &[Step<'_>] = &[s("toString"), s("b")];
    assert!(!names_proto(p) && names_inherited_but_proto(p) && names_inherited(p));
    let p: &[Step<'_>] = &[s("__proto__"), s("valueOf")];
    assert!(names_proto(p) && names_inherited_but_proto(p));
    let p: &[Step<'_>] = &[s("a"), Step::Number(0), s("proto")];
    assert!(!names_proto(p) && !names_inherited_but_proto(p) && !names_inherited(p));
}

/// `shape-rule.1` and `.2` read on a row of the model of data 5, by the
/// rules' own words: each step's parent by its kind, the first refusal
/// deciding.
fn model_shape(row: &Js, path: &[String], remove: bool) -> wire::edit::Shape {
    use wire::edit::Shape;
    let mut cur = row.clone();
    for (k, p) in path.iter().enumerate() {
        let last = k + 1 == path.len();
        // What the step leads to is not there.
        let gone = if remove || last { Shape::Fits } else { Shape::AbsentPath };
        cur = match &cur {
            Js::Object(f) => match f.iter().find(|(key, _)| key == p) {
                Some((_, v)) => v.clone(),
                None => return gone,
            },
            Js::Undefined => return if remove { Shape::Fits } else { Shape::AbsentPath },
            Js::Bool(_) => return gone,
            Js::Null | Js::Num(_) | Js::Float(_) | Js::Text(_) => {
                return if remove { Shape::Fits } else { Shape::BadShape };
            }
            Js::Array(a) => match index(p) {
                Some(i) if i < a.len() && remove && last => return Shape::SparseHole,
                Some(i) if i < a.len() => a[i].clone(),
                Some(i) if i == a.len() && !remove => return gone,
                _ if remove => return if last && p == "length" { Shape::SparseHole } else { Shape::Fits },
                _ => return Shape::BadShape,
            },
            Js::Bytes(b) => {
                let number = match index(p) {
                    Some(i) => i < b.len(),
                    None if p == "length" => true,
                    None => return Shape::Fits,
                };
                return if number && !remove && !last { Shape::BadShape } else { gone };
            }
        };
    }
    Shape::Fits
}

#[test]
fn seeded_shape_at_reads_as_the_rule_and_keeps_the_edits_from_their_splits() {
    use wire::edit::{shape_at, Shape};
    let mut rng = Rng(0x510e_527f_ade6_82d1);
    let (mut fits, mut absent, mut bad, mut holes) = (0u32, 0u32, 0u32, 0u32);
    for _ in 0..40_000 {
        let row = rng.value(3);
        let row_js = js(&row);
        let path = rng.path(&row_js);
        if path.is_empty() || path.iter().any(|p| OBJECT_PROTOTYPE.contains(&p.as_str())) {
            continue;
        }
        let path_steps = steps(&path, &mut rng);
        let row_bytes = enc(&row);
        for remove in [false, true] {
            let got = shape_at(&row_bytes, &path_steps[..], remove).expect("a row read strictly walks");
            assert_eq!(got, model_shape(&row_js, &path, remove), "{row:?} {path:?} remove {remove}");
            match got {
                Shape::Fits => fits += 1,
                Shape::AbsentPath => absent += 1,
                Shape::BadShape => bad += 1,
                Shape::SparseHole => holes += 1,
            }
            if remove {
                // A hole is what data 5's `pathDelete` throws on, and only
                // that.
                if !inherited(&row_js, &path, false) {
                    assert_eq!(got == Shape::SparseHole, path_delete(&row_js, &path).is_err(), "{row:?} {path:?}");
                }
            } else if got != Shape::BadShape && !inherited(&row_js, &path, true) {
                // A write `shape-rule.2` takes meets no split: the edits
                // give data 5's row, under a missing parent too.
                let mut splits = 0;
                let _ = path_copy(&row_js, &path, &js(&n(1)), &mut splits);
                assert_eq!(splits, 0, "{row:?} {path:?}");
            }
        }
    }
    let said = format!("{fits} taken, {absent} absent-path, {bad} bad-shape, {holes} holes");
    assert!(fits > 20_000 && absent > 1_000 && bad > 5_000 && holes > 300, "{said}");
}

// S3 (spec/SURFACE.md 5.12): `set_each`, a run of field sets one step
// deep on an object written in one pass, gives the row `set_at` of each
// set in turn gives, byte for byte, a refusal changing nothing.

/// A value that nests `d` deep: `d` arrays, one inside the other.
fn nested(d: u32) -> Value {
    (0..d).fold(n(1), |v, _| arr(&[v]))
}

/// The smallest value that nests `d` deep: `d` arrays, the innermost
/// empty, two bytes each. At 60 deep it is 120 bytes, the shortest value
/// `set_each` walks for its depth.
fn hollow(d: u32) -> Value {
    (1..d).fold(arr(&[]), |v, _| arr(&[v]))
}

/// S3's names: short ones, and names of 8 bytes or more that share their
/// first 8 bytes, which `set_each` compares by those bytes first and by
/// the whole name only when they are equal (`userName1` and `userName2`
/// are such keys); one a byte longer than another, one that differs past
/// its 8th byte by a zero byte, by a byte past 127 or in a character of
/// two bytes and more.
const S3_NAMES: [&str; 22] = [
    "a",
    "b",
    "c",
    "d",
    "x",
    "y",
    "0",
    "1",
    "12",
    "length",
    "",
    "\u{e9}",
    "abcdefg",
    "abcdefgh",
    "abcdefghi",
    "abcdefgh\0",
    "abcdefgi",
    "abcdefgh\u{e9}",
    "userName1",
    "userName2",
    "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{540d}",
    "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{540d}\u{1f600}",
];

/// `set_at` of each set in turn on `row`, a refusal changing nothing: the
/// row, whether any set changed it, and what each set did, `None` for a
/// refusal (since spec/SURFACE.md 5.14).
fn one_by_one(row: &[u8], sets: &[(Step<'_>, Vec<u8>)]) -> (Vec<u8>, bool, Vec<Option<Edit>>) {
    let (mut cur, mut changed, mut did) = (row.to_vec(), false, Vec::new());
    for (step, value) in sets {
        let mut out = Vec::new();
        let done = set_at(&cur, &[*step][..], value, &mut out).ok();
        if done == Some(Edit::Changed) {
            cur = out;
            changed = true;
        }
        did.push(done);
    }
    (cur, changed, did)
}

/// What `set_each`'s room says each set of its last run did, by its place
/// in the run.
fn did(room: &EachRoom, len: usize) -> Vec<Option<Edit>> {
    (0..u32::try_from(len).unwrap()).map(|i| room.did(i)).collect()
}

/// `set_each` of `sets` on `row`, with `room`, after a byte in the buffer.
/// It takes every set.
fn each(row: &[u8], sets: &[(Step<'_>, Vec<u8>)], room: &mut EachRoom) -> (Option<Edit>, Vec<u8>) {
    let names: Vec<Vec<u8>> = sets
        .iter()
        .map(|(step, _)| match step {
            Step::Text(t) => t.as_bytes().to_vec(),
            Step::Number(i) => i.to_string().into_bytes(),
        })
        .collect();
    let mut out = vec![BEFORE];
    let run = names.iter().zip(sets).map(|(name, (_, value))| (&name[..], &value[..]));
    let (taken, edit) = set_each(row, run, room, &mut out);
    assert_eq!(usize::try_from(taken).unwrap(), sets.len(), "every set taken");
    (edit, out)
}

#[test]
fn s3_set_each_gives_set_at_of_each_set_in_turn() {
    let mut rng = Rng(0x510e_527f_ade6_82d1);
    let mut room = EachRoom::default();
    let pool = S3_NAMES;
    assert_eq!(enc(&hollow(DEPTH_MAX)).len(), 2 * usize::try_from(DEPTH_MAX).unwrap(), "the shortest 60 deep");
    let (mut changed, mut same, mut kept_out, mut added, mut held, mut twice, mut thrice) = (0, 0, 0, 0, 0, 0, 0);
    let (mut deep, mut by_name, mut numbers, mut edge, mut fronts, mut long) = (0, 0, 0, 0, 0, 0);
    let (mut set_same, mut set_back, mut set_refused) = (0, 0, 0);
    for case in 0..2_000 {
        // A row: an object of up to 24 fields, some named as the pool.
        let mut fields: Vec<(String, Value)> = Vec::new();
        for f in 0..rng.index(24) {
            let key = if rng.index(2) == 0 { rng.pick(&pool).to_string() } else { format!("f{f}") };
            if fields.iter().all(|(k, _)| *k != key) {
                let v = if rng.index(8) == 0 { U } else { rng.value(2) };
                fields.push((key, v));
            }
        }
        let row_value = Value::Object(fields.clone());
        let row = enc(&row_value);
        // A run of 2 to 40 sets, and one run in fifty of 150 to 400: names
        // the row holds, the pool's, the inherited ones, a number step for
        // a name of digits, and in a long run names it adds. One run in
        // eight is quiet: each set leaves its field as it was, by
        // `Object.is`, or is refused.
        let quiet = case % 8 == 0;
        let len = if case % 50 == 1 { 150 + rng.index(251) } else { 2 + rng.index(39) };
        let held_as = |name: &str| fields.iter().find(|(f, _)| f == name).map(|(_, v)| v.clone());
        let names: Vec<String> = (0..len)
            .map(|_| match rng.index(10) {
                0..=2 if !fields.is_empty() => rng.pick(&fields).0.clone(),
                3 => rng.pick(&OBJECT_PROTOTYPE).to_string(),
                4 if len > 100 => format!("n{}", rng.index(len)),
                _ => rng.pick(&pool).to_string(),
            })
            .filter(|name| !quiet || held_as(name).is_none_or(|v| wire::value::by_value(&enc(&v))))
            .collect();
        let sets: Vec<(Step<'_>, Vec<u8>)> = names
            .iter()
            .map(|name| {
                let step = match index(name) {
                    Some(i) if rng.index(2) == 0 => Step::Number(u64::try_from(i).unwrap()),
                    _ => Step::Text(name),
                };
                let value = match rng.index(12) {
                    _ if quiet => held_as(name).unwrap_or(U),
                    0..=2 => U,
                    3 => match rng.index(5) {
                        // 120 bytes, 60 deep: walked, and too deep; and 118
                        // bytes, 59 deep, not walked.
                        0 => hollow(DEPTH_MAX),
                        1 => hollow(DEPTH_MAX - 1),
                        _ => nested(*rng.pick(&[DEPTH_MAX - 2, DEPTH_MAX - 1, DEPTH_MAX])),
                    },
                    _ => rng.value(2),
                };
                (step, enc(&value))
            })
            .collect();
        if sets.len() < 2 {
            continue;
        }
        let (want, any, outcomes) = one_by_one(&row, &sets);
        let (edit, out) = each(&row, &sets, &mut room);
        // What each set did, as `set_at` of each in turn gives it (spec/
        // SURFACE.md 5.14): the apply's notice of each record reads it.
        assert_eq!(did(&room, sets.len()), outcomes, "case {case}: what each set did, {row_value:?} {names:?}");
        set_same += outcomes.iter().filter(|d| **d == Some(Edit::Same)).count();
        set_refused += outcomes.iter().filter(|d| d.is_none()).count();
        // A set that leaves its field as an earlier set of the run left
        // it, which the row held otherwise.
        set_back += (1..sets.len())
            .filter(|&k| {
                outcomes[k] == Some(Edit::Same)
                    && names[..k].contains(&names[k])
                    && held_as(&names[k]).is_none_or(|v| enc(&v) != sets[k].1)
            })
            .count();
        match edit {
            Some(Edit::Changed) => {
                assert!(any, "case {case}: a change where each in turn changes nothing");
                assert_eq!(out[0], BEFORE, "case {case}: appended");
                assert_eq!(&out[1..], &want[..], "case {case}: {row_value:?} {names:?}");
                changed += 1;
            }
            Some(Edit::Same) => {
                assert!(!any, "case {case}: same where a set in turn changes the row");
                assert_eq!(out, [BEFORE], "case {case}: the buffer moved");
                same += 1;
            }
            None => panic!("case {case}: an object read strictly is written in one pass"),
        }
        // What the run met, so each kind of case is seen to come up.
        let front = |name: &str| name.as_bytes().iter().take(8).copied().collect::<Vec<u8>>();
        long += usize::from(names.len() > 100);
        for (k, (step, value)) in sets.iter().enumerate() {
            let name = &names[k];
            let first = names.iter().position(|m| m == name) == Some(k);
            let times = names.iter().filter(|m| *m == name).count();
            let in_row = fields.iter().any(|(f, _)| f == name);
            twice += usize::from(first && times == 2);
            thrice += usize::from(first && times >= 3);
            held += usize::from(first && in_row);
            added += usize::from(first && !in_row && want.len() > row.len());
            kept_out += usize::from(!in_row && value[..] == enc(&U)[..] && times == 1);
            deep += usize::from(value.len() > 100);
            edge += usize::from(value.len() == 120 && *value == enc(&hollow(DEPTH_MAX)));
            fronts += usize::from(first && names.iter().any(|m| m != name && front(m) == front(name)));
            by_name += usize::from(OBJECT_PROTOTYPE.contains(&name.as_str()));
            numbers += usize::from(matches!(step, Step::Number(_)));
        }
    }
    assert!(
        changed > 1_500
            && same > 150
            && kept_out > 500
            && added > 500
            && held > 2_000
            && twice > 1_000
            && thrice > 1_000
            && deep > 1_000
            && by_name > 2_000
            && numbers > 1_000
            && edge > 300
            && fronts > 2_000
            && long > 30
            && set_same > 1_000
            && set_back > 100
            && set_refused > 1_000,
        "{changed} changed, {same} same, {kept_out} undefined on a field not held, {added} added, {held} held, \
         {twice} named twice, {thrice} three times or more, {deep} deep, {by_name} inherited, {numbers} number \
         steps, {edge} of 120 bytes 60 deep, {fronts} names sharing their first 8 bytes with another, {long} long \
         runs, {set_same} sets as it was, {set_back} of them as an earlier set left it, {set_refused} refused"
    );
}

#[test]
fn s3_set_each_by_hand() {
    let mut room = EachRoom::default();
    let row = enc(&obj(&[("a", n(1)), ("b", n(2))]));
    let sets = |list: &[(&'static str, Value)]| -> Vec<(Step<'static>, Vec<u8>)> {
        list.iter().map(|(k, v)| (Step::Text(k), enc(v))).collect()
    };
    let read = |out: &[u8]| Reader::new(&out[1..]).value_tree().unwrap();
    // A held field takes the run's last value where it sits; new fields
    // go after, in the order of the set that first adds each.
    let (edit, out) = each(&row, &sets(&[("y", n(9)), ("b", n(3)), ("x", n(4)), ("b", n(5)), ("y", n(6))]), &mut room);
    assert_eq!(edit, Some(Edit::Changed));
    assert_eq!(read(&out), obj(&[("a", n(1)), ("b", n(5)), ("y", n(6)), ("x", n(4))]));
    // Undefined on a field not held adds nothing; set again after, the
    // field goes where that later set puts it.
    let (edit, out) = each(&row, &sets(&[("y", U), ("x", n(4)), ("y", n(7))]), &mut room);
    assert_eq!(edit, Some(Edit::Changed));
    assert_eq!(read(&out), obj(&[("a", n(1)), ("b", n(2)), ("x", n(4)), ("y", n(7))]));
    // Undefined on a field held is a change: the field stays, holding it.
    let (_, out) = each(&row, &sets(&[("a", U), ("c", U)]), &mut room);
    assert_eq!(read(&out), obj(&[("a", U), ("b", n(2))]));
    // Sets that leave every field as it was, an inherited name and a
    // value too deep change nothing.
    let deep = nested(DEPTH_MAX);
    let (edit, out) = each(&row, &sets(&[("a", n(1)), ("toString", n(1)), ("c", deep), ("d", U)]), &mut room);
    assert_eq!((edit, out), (Some(Edit::Same), vec![BEFORE]));
    // What each set did (spec/SURFACE.md 5.14): left as it was, refused
    // twice, left as it was; and none past the run.
    let same = Some(Edit::Same);
    assert_eq!(did(&room, 5), [same, None, None, same, None]);
    // A field set and set back is the old row, though it changed: each set
    // changed it. Set again to what the run's set before it left, it is as
    // it was.
    let (edit, out) = each(&row, &sets(&[("a", n(8)), ("a", n(1)), ("a", n(1))]), &mut room);
    assert_eq!(edit, Some(Edit::Changed));
    assert_eq!(&out[1..], &row[..]);
    assert_eq!(did(&room, 3), [Some(Edit::Changed), Some(Edit::Changed), same]);
    // A row that is not an object is the caller's to write one by one, and
    // the room says nothing of its sets.
    for not in [n(1), t("ab"), arr(&[n(1)]), Value::Null] {
        assert_eq!(each(&enc(&not), &sets(&[("a", n(1)), ("b", n(2))]), &mut room), (None, vec![BEFORE]));
        assert_eq!(did(&room, 2), [None, None]);
    }
    // A row that does not read is too, the buffer as it was.
    let mut bad = row.clone();
    bad.push(0);
    assert_eq!(each(&bad, &sets(&[("a", n(1)), ("b", n(2))]), &mut room), (None, vec![BEFORE]));
    // A field count that crosses a varint's byte as the run adds fields:
    // 127 fields and two added, 16,383 and one added beside one changed.
    for (held, adds) in [(127, &[("x", n(1)), ("y", n(1))][..]), (16_383, &[("x", n(1)), ("f3", n(9))][..])] {
        let big = enc(&Value::Object((0..held).map(|k| (format!("f{k}"), n(k))).collect()));
        let sets = sets(adds);
        let (edit, out) = each(&big, &sets, &mut room);
        assert_eq!(edit, Some(Edit::Changed));
        assert_eq!(&out[1..], &one_by_one(&big, &sets).0[..], "{held} fields");
    }
}
