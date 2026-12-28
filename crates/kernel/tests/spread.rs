//! A write below a bytes value spreads the bytes into an object's keys
//! (DESIGN 3.6), so the row after it can be far larger than the row and the
//! change, and one deeper. The judge holds such a write to the row's cap and
//! to the depth a record may have, so that every copy can read what it logs.

mod common;

use common::ask::{add, obj, remove, set, Ask};
use common::bench::{conflict, done, refused, Bench};
use kernel::judge::{BAD_SHAPE, TOO_LARGE};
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

/// `writer-judging.8`, at its edge: 1 MB of bytes that spread add 8,888,890
/// bytes to their row, so a row of 58.3 MB would pass the cap by 81 kB and
/// one of 58 MB stays under it.
#[test]
fn bytes_that_spread_are_measured_at_the_cap_s_edge() {
    let mut j = Bench::lead(1);
    for (row, last, code) in [("over", 300_000, TOO_LARGE), ("under", 1_000, 0)] {
        j.ask(set(row, &[], obj(&[])));
        for k in 0..59 {
            let size = if k == 58 { last } else { 1_000_000 };
            j.ask(set(row, &[&format!("f{k}")], Value::Bytes(vec![200; size])));
            j.through();
        }
        let n = j.ask(remove(row, &["f0", "0"]));
        assert_eq!(j.answer(n).code, code, "{row}");
        if code == 0 {
            j.through();
        }
        assert!(len64(&j.value(row).unwrap()) <= ROW_CAP, "{row}");
    }
}

/// CP1: a write or a remove beside bytes spreads none, and a row far from
/// its cap cannot pass it, so the judge makes no copy of the row to measure
/// it, and its room stays as it was.
#[cfg(feature = "tally")]
#[test]
fn a_write_beside_bytes_copies_no_row_far_from_its_cap() {
    let mut j = Bench::lead(1);
    j.ask(set("r", &[], obj(&[("n", Value::Int(1))])));
    for k in 0..12 {
        j.ask(set("r", &[&format!("f{k}")], Value::Bytes(vec![200; 1_000_000])));
        j.through();
    }
    for w in [remove("r", &["n"]), set("r", &["new"], Value::Int(1))] {
        j.ask(w);
        j.through();
    }
    let kept = j.g.room().warm;
    assert!(kept < 1_000, "the judge made a row of 12 MB to measure it, and keeps {kept} bytes of room");
}

/// `shape-rule.2`: bytes at the deepest place a value may have. A remove of
/// one of them would nest the others' keys one deeper, past what a record
/// can hold: `bad-shape`. One place higher the remove is taken, and a copy that replays the log reads the row.
#[test]
fn a_remove_that_spreads_bytes_past_60_deep_is_refused() {
    for (under, code) in [(DEPTH_MAX, BAD_SHAPE), (DEPTH_MAX - 1, 0)] {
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

/// A row `x` with two bytes as deep as a value may nest, and the path of
/// the first of them.
fn deepest() -> (Ask, Vec<&'static str>) {
    let mut path = vec!["a"; usize::try_from(DEPTH_MAX).unwrap()];
    let row = path.iter().fold(Value::Bytes(vec![1, 2]), |v, name| obj(&[(name, v)]));
    path.push("0");
    (set("x", &[], row), path)
}

/// `client-sessions.7`: a client does not check a remove's depth, so it
/// sends this one, and sends it again when a leader is lost. The refusal
/// rests on the row, so a resend's is logged and answered, and the next
/// write of the stream goes on. With no answer the client would send it
/// for ever, and each write behind it would be `gap` for ever.
#[test]
fn a_remove_that_spreads_bytes_past_60_deep_is_answered_on_a_resend() {
    let (row, path) = deepest();
    let mut j = Bench::lead(1);
    j.ask(row.numbered(1));
    j.through();
    let again = remove("x", &path).numbered(2).copy(1);
    let mut said = j.judge(&again);
    said.extend(j.judge(&set("y", &[], Value::Int(1)).numbered(3)));
    let codes: Vec<u8> = said.iter().map(|s| s.code).collect();
    assert_eq!(codes, [], "neither goes at once: not left out, which no resend hears of, and no `gap`");
    assert_eq!(j.through(), [again.refused(BAD_SHAPE), done(3, 3)]);
}

/// The same path, where no bytes spread: a guard that fails is still
/// `conflict` first (`writer-judging.7`), and a remove of a byte past the
/// end removes nothing and is taken (DESIGN 2.5, "Shape rules").
#[test]
fn a_remove_past_60_deep_that_spreads_nothing_is_judged_as_any() {
    let (row, mut path) = deepest();
    let mut j = Bench::lead(1);
    j.ask(row);
    j.through();
    let n = j.ask(remove("x", &path).guard(9));
    assert_eq!(j.answer(n), conflict(n, 1));
    path.pop();
    path.push("2");
    let n = j.ask(remove("x", &path));
    assert_eq!(j.through(), [done(n, 2)]);
}

/// `writer-judging.2`: the row it is refused for may not have committed, so
/// the refusal waits until it has.
#[test]
fn a_remove_that_spreads_bytes_past_60_deep_is_refused_once_its_row_commits() {
    let (row, path) = deepest();
    let mut j = Bench::lead(1);
    j.ask(row);
    let gone = remove("x", &path).numbered(2);
    assert_eq!(j.judge(&gone), [], "refused by a row that may never commit");
    assert_eq!(j.through(), [done(1, 1), gone.refused(BAD_SHAPE)]);
}
