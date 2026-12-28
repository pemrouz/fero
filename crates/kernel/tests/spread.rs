//! A write below a bytes value spreads the bytes into an object's keys
//! (DESIGN 3.6), so the row after it can be far larger than the row and the
//! change, and one deeper. The judge holds such a write to the row's cap and
//! to the depth a record may have, so that every copy can read what it logs.

mod common;

use common::ask::{add, obj, remove, set, Ask};
use common::bench::{done, refused, Bench};
use kernel::judge::{LEFT_OUT, TOO_LARGE};
use wire::flow::ROW_CAP;
use wire::num::len64;
use wire::value::{depth, Value, DEPTH_MAX};

/// `writer-judging.8`: a row of 60 MB, in fields of 1 MB of bytes each. A
/// set, a remove or an op below one of them makes about 10 MB of its 1 MB,
/// which passes the cap: `too-large`, and nothing logged. The same three on
/// a small row are taken.
#[test]
fn a_write_that_spreads_bytes_keeps_the_row_under_its_cap() {
    let below = |row: &str| -> [Ask; 3] {
        [set(row, &["f0", "0"], Value::Int(1)), remove(row, &["f1", "0"]), add(row, &["f2", "9999999"], Value::Int(1))]
    };
    let mut j = Bench::lead(1);
    for (row, fields, size) in [("big", 60, 1_000_000), ("small", 3, 1_000)] {
        j.ask(set(row, &[], obj(&[])));
        for k in 0..fields {
            j.ask(set(row, &[&format!("f{k}")], Value::Bytes(vec![200; size])));
            j.through();
        }
    }
    for w in below("big") {
        let (what, n) = (format!("{w:?}"), j.ask(w));
        assert_eq!(j.answer(n), refused(n, TOO_LARGE), "{what}");
    }
    assert!(j.count() == 0, "nothing logged");
    for w in below("small") {
        let (what, n) = (format!("{w:?}"), j.ask(w));
        assert_eq!(j.waiting().last().map(|s| (s.ask, s.code)), Some((n, 0)), "{what}");
    }
    j.through();
    assert!(len64(&j.value("big").unwrap()) < ROW_CAP);
}

/// `shape-rule.2`: bytes at the deepest place a value may have. A remove of
/// one of them would nest the others' keys one deeper, past what a record
/// can hold: left out, as a set that nests past 60 is. One place higher the
/// remove is taken, and a copy that replays the log reads the row.
#[test]
fn a_remove_that_spreads_bytes_past_60_deep_is_left_out() {
    for (under, code) in [(DEPTH_MAX, LEFT_OUT), (DEPTH_MAX - 1, 0)] {
        let mut path = vec!["a"; usize::try_from(under).unwrap()];
        let row = path.iter().fold(Value::Bytes(vec![1, 2]), |v, name| obj(&[(name, v)]));
        path.push("0");
        let mut j = Bench::lead(1);
        j.ask(set("x", &[], row));
        j.through();
        let n = j.ask(remove("x", &path));
        if code == 0 {
            assert_eq!(j.through(), [done(n, 2)]);
        } else {
            assert_eq!(j.answer(n), refused(n, code));
        }
        assert_eq!(depth(&j.value("x").unwrap()), Ok(DEPTH_MAX), "{under} under");
        let mut f = Bench::follower();
        f.log.clone_from(&j.log);
        for index in 1..=u64::try_from(j.log.len()).unwrap() {
            f.apply(index);
        }
        assert_eq!(f.rows(), j.rows());
    }
}
