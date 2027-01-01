//! A field write under a parent that is not there (`shape-rule.1`;
//! spec/SURFACE.md 5.6 pick 13), through the door:
//!
//! - V12: which paths are refused `absent-path`, which are taken, and what
//!   comes before and after it in the judge's order;
//! - V13: the parent read at the log end wherever its records sit, and a
//!   batch's item that sees the items before it;
//! - V14: a first send's refusal leaves no record, a resend's is logged;
//! - V15: switched off, a clean `{}` is made as before, and V12 is red.

mod common;

use common::ask::{add, batch, obj, remove, set, text, G};
use common::bench::{conflict, done, refused, Bench};
use kernel::judge::{ABSENT_PATH, ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::value::Value;

/// V12's row: a parent of each kind.
fn row() -> Value {
    obj(&[
        ("a", obj(&[("b", Value::Int(1))])),
        ("u", Value::Undefined),
        ("yes", Value::Bool(true)),
        ("n", Value::Null),
        ("s", text("ab")),
        ("l", Value::Array(vec![obj(&[("x", Value::Int(1))])])),
        ("raw", Value::Bytes(vec![7, 8])),
    ])
}

#[test]
fn v12_a_field_write_under_a_missing_parent_is_absent_path() {
    let mut j = Bench::lead(1);
    let absent: [&[&str]; 9] = [
        &["z", "q"],
        &["z", "q", "r"],
        &["a", "z", "q"],
        &["u", "q"],
        &["u", "q", "r"],
        // The append's own item, and what a boolean gives way to, are not
        // there to write below.
        &["l", "1", "q"],
        &["l", "0", "z", "q"],
        &["yes", "q", "r"],
        &["raw", "7", "q"],
    ];
    j.ask(set("x", &[], row()));
    j.through();
    for path in absent {
        let n = j.ask(set("x", path, Value::Int(1)));
        assert_eq!(j.answer(n), refused(n, ABSENT_PATH), "{path:?}");
        let n = j.ask(add("x", path, Value::Int(1)));
        assert_eq!(j.answer(n), refused(n, ABSENT_PATH), "{path:?}: an op");
        // Before the guard, whatever it says.
        for g in [G::Absent, G::Present, G::Version(1), G::Version(9)] {
            let n = j.ask(set("x", path, Value::Int(1)).guard(g.clone()));
            assert_eq!(j.answer(n), refused(n, ABSENT_PATH), "{path:?} {g:?}");
        }
    }
    assert_eq!(j.count(), 0, "no first send's refusal leaves a record");
    // The first parent that refuses decides, and a name of the path comes
    // before any of them.
    for (path, code) in [
        (&["n", "q", "r"][..], BAD_SHAPE),
        (&["s", "q", "r"], BAD_SHAPE),
        (&["l", "9", "q"], BAD_SHAPE),
        (&["z", "__proto__", "q"], BAD_KEY),
    ] {
        let n = j.ask(set("x", path, Value::Int(1)));
        assert_eq!(j.answer(n), refused(n, code), "{path:?}");
    }
    // A row not there is told first.
    let n = j.ask(set("y", &["a", "b"], Value::Int(1)));
    assert_eq!(j.answer(n), refused(n, ABSENT_ROW));
    // The last step may be missing, and a remove refuses nothing here.
    let taken: [&[&str]; 6] = [&["z"], &["a", "z"], &["u"], &["l", "1"], &["l", "0", "z"], &["yes", "q"]];
    for path in taken {
        let mut j = Bench::lead(1);
        j.ask(set("x", &[], row()));
        let n = j.ask(set("x", path, Value::Int(1)));
        assert_eq!(j.answer(n), done(n, 2), "{path:?}");
    }
    for path in absent {
        let mut j = Bench::lead(1);
        j.ask(set("x", &[], row()));
        let n = j.ask(remove("x", path));
        assert_eq!(j.answer(n), done(n, 2), "{path:?}: a remove");
    }
}

#[test]
fn v13_the_parent_is_read_at_the_log_end_wherever_its_records_sit() {
    let mut j = Bench::lead(1);
    let below = |j: &mut Bench, code: u8, at: &str| {
        let n = j.ask(set("x", &["p", "q"], Value::Int(1)).guard(G::Version(99)));
        // Taken by the shape, the guard refuses it, so nothing moves.
        let want = if code == CONFLICT { conflict(n, j.end_seq("x")) } else { refused(n, code) };
        assert_eq!(j.answer(n), want, "{at}");
    };
    j.ask(set("x", &[], obj(&[])));
    below(&mut j, ABSENT_PATH, "never set, in the open batch");
    j.ask(set("x", &["p"], obj(&[])));
    below(&mut j, CONFLICT, "set in the open batch");
    j.through();
    below(&mut j, CONFLICT, "set and applied");
    j.ask(remove("x", &["p"]));
    below(&mut j, ABSENT_PATH, "removed in the open batch");
    j.through();
    below(&mut j, ABSENT_PATH, "removed and applied");
    // A batch's items: the first makes the parent the second needs.
    let n = j.ask(batch(&[set("x", &["p"], obj(&[])), set("x", &["p", "q"], Value::Int(1))]));
    let v = j.end_seq("x");
    assert_eq!(j.waiting(), [done(n, v)], "both, one answer on the last");
    // The other way round neither is taken.
    let n = j.ask(batch(&[set("x", &["o", "q"], Value::Int(1)), set("x", &["o"], obj(&[]))]));
    assert_eq!(j.answer(n), refused(n, ABSENT_PATH));
    assert_eq!(j.end_seq("x"), v, "nothing of it is kept");
}

#[test]
fn v14_a_resends_refusal_is_logged() {
    let mut j = Bench::lead(1);
    j.ask(set("x", &[], obj(&[])));
    let before = j.count();
    let n = j.ask(set("x", &["p", "q"], Value::Int(1)));
    assert_eq!(j.answer(n), refused(n, ABSENT_PATH));
    assert_eq!(j.count(), before, "a first send's leaves no record");
    j.ask(set("x", &["p", "q"], Value::Int(1)).again(n, 1));
    assert_eq!(j.answer(n), refused(n, ABSENT_PATH).copy(1));
    assert_eq!(j.count(), before + 1, "a resend's is logged");
}

#[cfg(feature = "switch")]
#[test]
fn v15_shape_rule_1_switched_off_bites() {
    bites("shape-rule.1", "v12_a_field_write_under_a_missing_parent_is_absent_path");
    bites("shape-rule.1", "v13_the_parent_is_read_at_the_log_end_wherever_its_records_sit");
}
