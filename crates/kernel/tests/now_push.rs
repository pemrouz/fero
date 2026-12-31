//! The ops that give a time and put items (spec/SURFACE.md 5.6 picks 14
//! and 15), and a merge or a push as a batch's item (pick 16), through the
//! door. `tests/step.rs` draws them in a step's writes (S1, S2), and
//! `tests/mix.rs` and `mix_calls.rs` among every other write:
//!
//! - V16: `now` gives the leader's writer time and what it adds, wherever
//!   it lands; `retry` before the term's first seal; what is left out;
//! - V17: a push on an array is one field set an item, past the last, in
//!   one entry, wherever the array's records sit; its answer is the new
//!   length;
//! - V18: a push on what is missing sets the items whole; on anything else
//!   it is `conflict`; what is left out;
//! - V19: a push's row is measured, to 64 MiB, and its ask against a
//!   batch's room;
//! - V20: a merge and a push inside a batch: one entry each in the list,
//!   the items after them see what they made, and a refusal anywhere
//!   leaves nothing;
//! - V21: `field-records.1`, `judged-writes.2` and `writer-judging.6`,
//!   each switched off in a copy of this binary, turn their tests red.

mod common;

use common::ask::{add, batch, enc, num, obj, op, set, text, Ask, G, O};
use common::bench::{conflict, done, field, list, made, refused, Bench, Rec};
use kernel::judge::{ABSENT_PATH, ABSENT_ROW, BAD_KEY, BAD_SHAPE, FIELD_TTL, LEFT_OUT, TOO_LARGE};
#[cfg(feature = "switch")]
use rule::copy::{bites, bites_each};
use wire::code::RETRY;
use wire::value::Value;

/// 2^53 - 1, the largest whole number a time may be.
const MOST: f64 = 9_007_199_254_740_991.0;

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn float(x: f64) -> Value {
    Value::Float(x.to_bits())
}

fn ints(from: i32, to: i32) -> Vec<Value> {
    (from..to).map(int).collect()
}

fn now(row: &str, path: &[&str], plus: Value) -> Ask {
    op(row, path, O::Now, plus)
}

fn push(row: &str, path: &[&str], items: &[Value]) -> Ask {
    op(row, path, O::Push, Value::Array(items.to_vec()))
}

fn merge(row: &str, fields: &[(&str, Value)]) -> Ask {
    op(row, &[], O::Merge, obj(fields))
}

/// A field set's record on a path of several steps.
fn deep(seq: u64, row: &str, path: &[&str], value: &Value) -> Rec {
    (seq, row.into(), path.iter().map(|s| (*s).to_string()).collect(), Some(enc(value)))
}

/// A group with rows `o` (an object: a number, a text, an array of three,
/// one two levels down, bytes, null and a field set to undefined), `l` (an
/// array of two) and `n` (5), applied at sequences 1 to 3.
fn ready() -> Bench {
    let mut j = Bench::lead(1);
    let o = obj(&[
        ("a", int(1)),
        ("s", text("txt")),
        ("l", Value::Array(ints(0, 3))),
        ("d", obj(&[("l", Value::Array(ints(7, 8)))])),
        ("raw", Value::Bytes(vec![1, 2, 3])),
        ("nil", Value::Null),
        ("u", Value::Undefined),
    ]);
    j.ask(set("o", &[], o));
    j.ask(set("l", &[], Value::Array(ints(0, 2))));
    j.ask(set("n", &[], int(5)));
    j.through();
    j
}

/// V16: the time is the last seal's, not a clock that has gone on since;
/// it replaces a number, a text, what is missing and a whole row, and is
/// never `conflict` but by its guard.
#[test]
fn v16_now_is_the_writer_time_and_what_it_adds() {
    let mut j = ready();
    j.at(1_798_700_000_123);
    j.ask(set("n", &[], int(6)));
    j.through();
    j.at(1_798_700_009_999);
    let w = 1_798_700_000_123.0;
    let mut asks = Vec::new();
    for (row, path) in [("o", &["a"][..]), ("o", &["s"]), ("o", &["new"]), ("o", &["l", "3"]), ("n", &[]), ("x", &[])] {
        asks.push(j.ask(now(row, path, int(0))));
        asks.push(j.ask(now(row, path, int(60_000))));
        assert_eq!(j.records().last().unwrap().3, Some(num(w + 60_000.0)), "{row} {path:?}");
    }
    let g = j.ask(now("o", &["a"], int(0)).guard(2));
    assert_eq!(j.answer(g), conflict(g, 12), "its guard is judged as any write's");
    let sent = j.through();
    for (i, pair) in asks.chunks(2).enumerate() {
        let seq = 5 + 2 * u64::try_from(i).unwrap();
        for (ask, seq, at) in [(pair[0], seq, w), (pair[1], seq + 1, w + 60_000.0)] {
            assert_eq!(sent.iter().find(|a| a.ask == ask), Some(&made(ask, seq, num(at))));
        }
    }
    let n = j.ask(now("n", &[], int(0)));
    assert_eq!(*j.through().last().unwrap(), made(n, 17, num(1_798_700_009_999.0)), "the next seal's time");
}

/// V16: before the term's first seal the leader has no writer time, so a
/// `now` is `retry`, as a ttl's write is, and its number is free again.
#[test]
fn v16_now_before_the_terms_first_seal_is_retry() {
    let mut j = Bench::lead(1);
    let early = j.ask(now("n", &[], int(0)));
    assert_eq!(j.answer(early), refused(early, RETRY));
    let part = j.ask(batch(&[set("m", &[], int(1)), now("n", &[], int(0))]));
    assert_eq!((j.answer(part), j.count()), (refused(part, RETRY), 0), "in a batch");
    j.at(70);
    j.ask(set("m", &[], int(1)));
    j.through();
    let n = j.ask(now("n", &[], int(1)));
    assert_eq!(j.through(), [made(n, 2, num(71.0))]);
}

/// V16: an operand that is not a whole number of milliseconds from 0 to
/// 2^53 - 1, or a sum past it, is left out; the sum at it is taken. On a
/// row not there a field's is `absent-row`, below what is missing
/// `absent-path`.
#[test]
fn v16_what_now_leaves_out() {
    let mut j = ready();
    let w = 5.0;
    let odd = [
        int(-1),
        float(-0.0),
        float(0.5),
        float(f64::NAN),
        float(f64::INFINITY),
        float(MOST + 1.0),
        float(MOST - w + 1.0),
        text("5"),
        Value::Null,
        Value::Undefined,
    ];
    for x in odd {
        let n = j.ask(now("o", &["a"], x.clone()));
        assert_eq!((j.now(), j.count()), (vec![refused(n, LEFT_OUT)], 0), "{x:?}");
    }
    let n = j.ask(now("o", &["a"], float(MOST - w)));
    assert_eq!(j.through(), [made(n, 4, num(MOST))]);
    for (a, code) in [
        (now("no", &["a"], int(0)), ABSENT_ROW),
        (now("o", &["no", "a"], int(0)), ABSENT_PATH),
        (now("o", &["a"], int(0)).ttl(5), FIELD_TTL),
    ] {
        let n = j.ask(a);
        assert_eq!(j.answer(n), refused(n, code));
    }
    let n = j.ask(now("fresh", &[], int(0)).ttl(1000));
    assert_eq!(j.through(), [made(n, 5, num(w))], "a whole row's may carry a ttl");
}

/// V17: on an array one field set an item, from the index past the last,
/// in one entry; one answer, on the last record, with the new length. A
/// guard is judged once, on the path.
#[test]
fn v17_a_push_is_a_set_an_item_past_the_last() {
    let mut j = ready();
    let items = [text("p"), obj(&[("q", int(1))])];
    let n = j.ask(push("o", &["l"], &items).guard(G::Present));
    assert_eq!(j.records(), [deep(4, "o", &["l", "3"], &items[0]), deep(5, "o", &["l", "4"], &items[1])]);
    assert_eq!(j.waiting().len(), 1, "one answer, on the last record");
    // The same step's next one reads what this one made, field and whole
    // row alike, through the open batch and then applied.
    let again = j.ask(push("o", &["l"], &[int(9)]));
    let two = j.ask(push("o", &["d", "l"], &[int(8)]));
    let whole = j.ask(push("l", &[], &[int(2), int(3)]));
    assert_eq!(
        j.records()[2..],
        [
            deep(6, "o", &["l", "5"], &int(9)),
            deep(7, "o", &["d", "l", "1"], &int(8)),
            field(8, "l", "2", &int(2)),
            field(9, "l", "3", &int(3)),
        ]
    );
    let want = [made(n, 5, num(5.0)), made(again, 6, num(6.0)), made(two, 7, num(2.0)), made(whole, 9, num(4.0))];
    assert_eq!(j.through(), want);
    assert_eq!(j.value("l"), Some(enc(&Value::Array(ints(0, 4)))));
    let n = j.ask(push("l", &[], &[int(4)]));
    assert_eq!(j.through(), [made(n, 10, num(5.0))], "on the row applied");
    assert_eq!(j.value("l"), Some(enc(&Value::Array(ints(0, 5)))));
    let n = j.ask(push("l", &[], &[int(4)]).guard(9));
    assert_eq!((j.answer(n), j.count()), (conflict(n, 10), 0), "a guard that fails");
}

/// V17: past nine and past ninety-nine items the index grows a digit, and
/// an empty array's first item is its index 0; a repeat carries its
/// version and no length.
#[test]
fn v17_a_pushs_indexes_grow_and_a_repeat_has_no_length() {
    let mut j = ready();
    j.ask(set("l", &[], Value::Array(vec![])));
    j.through();
    let w = push("l", &[], &ints(0, 101));
    let n = j.ask(w.clone());
    let paths: Vec<String> = j.records().into_iter().map(|r| r.2.concat()).collect();
    assert_eq!(paths, (0..101).map(|i| i.to_string()).collect::<Vec<_>>());
    j.ask(w.again(n, 0));
    assert_eq!(j.count(), 101, "a push's resend is a repeat");
    assert_eq!(j.through(), [made(n, 105, num(101.0)), done(n, 105)]);
    assert_eq!(j.value("l"), Some(enc(&Value::Array(ints(0, 101)))));
}

/// V18: on what is missing, or undefined, the items are set whole, one
/// record, whole row and field alike; the answer is their number.
#[test]
fn v18_a_push_on_what_is_missing_sets_the_items_whole() {
    let mut j = ready();
    let items = ints(4, 6);
    let mut want = Vec::new();
    for (i, (row, path)) in [("x", &[][..]), ("o", &["new"]), ("o", &["u"]), ("o", &["d", "m"])].into_iter().enumerate()
    {
        let seq = 4 + u64::try_from(i).unwrap();
        want.push(made(j.ask(push(row, path, &items)), seq, num(2.0)));
        assert_eq!(j.records()[i..], [deep(seq, row, path, &Value::Array(items.clone()))]);
    }
    assert_eq!(j.through(), want);
    assert_eq!(j.value("x"), Some(enc(&Value::Array(items))));
}

/// V18: on what is there and no array, `conflict` with the row's version;
/// a push's operand is an array of one item at least; and what any field
/// write is refused by.
#[test]
fn v18_a_push_on_anything_else_is_conflict() {
    let mut j = ready();
    for (row, path, at) in [
        ("o", &["a"][..], 1),
        ("o", &["s"], 1),
        ("o", &["d"], 1),
        ("o", &["raw"], 1),
        ("o", &["nil"], 1),
        ("o", &[], 1),
        ("n", &[], 3),
    ] {
        let n = j.ask(push(row, path, &[int(1)]));
        assert_eq!((j.now(), j.count()), (vec![conflict(n, at)], 0), "{row} {path:?}");
    }
    // An `undefined` set past the last would change nothing, and the item
    // after it would then be past the end.
    let gap = Value::Array(vec![Value::Undefined, int(1)]);
    for x in [Value::Array(vec![]), gap, int(1), Value::Undefined, obj(&[("0", int(1))])] {
        let n = j.ask(op("o", &["l"], O::Push, x.clone()));
        assert_eq!((j.now(), j.count()), (vec![refused(n, LEFT_OUT)], 0), "{x:?}");
    }
    for (a, code) in [
        (push("no", &["l"], &[int(1)]), ABSENT_ROW),
        (push("o", &["no", "l"], &[int(1)]), ABSENT_PATH),
        (push("o", &["__proto__"], &[int(1)]), BAD_KEY),
        (push("o", &["raw", "x"], &[int(1)]), BAD_SHAPE),
        (push("l", &[], &[int(1)]).ttl(5), FIELD_TTL),
        (push("x", &[], &[int(1)]).tied(), FIELD_TTL),
    ] {
        let n = j.ask(a);
        assert_eq!((j.answer(n), j.count()), (refused(n, code), 0), "{code}");
    }
}

/// V19: a push that would take its row past 64 MiB is `too-large` whole,
/// and one that brings it there is taken: the array's count is a byte
/// longer at 128 items, which is reckoned too.
#[test]
fn v19_a_push_keeps_its_row_within_64_mib() {
    const ROW_CAP: usize = 64 << 20;
    let mut j = Bench::lead(1);
    let short = Value::Array(ints(0, 60));
    j.ask(set("big", &[], obj(&[("l", short)])));
    j.through();
    let mut left = 67;
    while left > 0 {
        j.ask(push("big", &["l"], &[Value::Bytes(vec![7; 1_000_000])]));
        j.through();
        left -= 1;
    }
    // 127 items now: the next makes the count two bytes long.
    let now = j.value("big").unwrap().len();
    let last = ROW_CAP - now - 1 - 1 - 3;
    let n = j.ask(push("big", &["l"], &[Value::Bytes(vec![7; last + 1])]));
    assert_eq!((j.answer(n), j.count()), (refused(n, TOO_LARGE), 0), "one byte past");
    let n = j.ask(push("big", &["l"], &[Value::Bytes(vec![7; last - 2]), int(1)]));
    assert_eq!((j.answer(n), j.count()), (done(n, 70), 2), "two items to the byte");
    j.through();
    assert_eq!(j.value("big").unwrap().len(), ROW_CAP);
    let n = j.ask(push("big", &["l"], &[int(1)]));
    assert_eq!(j.answer(n), refused(n, TOO_LARGE), "nothing more goes in");
}

/// V19: a push is reckoned a record an item against an empty batch's room,
/// 2^20 less 55: a record's most and its change, and for each item a
/// record's most, its key, its path and 10 for the index. At it, taken;
/// one byte past it, `too-large`, nothing logged.
#[test]
fn v19_a_push_at_an_empty_batchs_room_is_taken_and_one_byte_past_is_too_large() {
    const ROOM: usize = (1 << 20) - 55;
    let ask = |n: usize| {
        let mut items = ints(0, 1999);
        items.push(text(&"x".repeat(n)));
        push("o", &["l"], &items)
    };
    let most = |n: usize| {
        let bytes = ask(n).bytes();
        let mut keys = wire::Keys::new();
        let w = wire::Reader::new(&bytes).ask_write(&mut keys).expect("a test's write reads strictly");
        let c = w.change;
        52 + c.bytes().len() + 2000 * (52 + c.rows().bytes().len() + c.path().bytes().len() + 10)
    };
    let n = 700_000 + ROOM - most(700_000);
    assert_eq!(most(n), ROOM);
    let mut j = ready();
    let past = j.ask(ask(n + 1));
    assert_eq!((j.answer(past), j.count()), (refused(past, TOO_LARGE), 0), "one byte past");
    let at = j.ask(ask(n));
    assert_eq!(j.count(), 2000, "a record an item");
    assert_eq!(j.through(), [made(at, 2003, num(2003.0))], "taken at the bound");
}

/// V20: a merge and a push as a batch's items: each is one entry of the
/// list, its last record's version, a push's with the new length; the
/// items after them see what they made, and they what came before.
#[test]
fn v20_a_batch_takes_a_merge_and_a_push() {
    let mut j = ready();
    let n = j.ask(batch(&[
        set("o", &["b"], int(1)),
        merge("o", &[("a", int(2)), ("b", int(3)), ("c", int(4))]),
        add("o", &["b"], int(10)),
        push("o", &["l"], &[int(3), int(4)]),
        push("o", &["l"], &[int(5)]),
        merge("fresh", &[("z", int(1))]),
        push("fresh", &["list"], &[int(1)]),
        now("n", &[], int(1)),
    ]));
    assert_eq!(
        j.records(),
        [
            field(4, "o", "b", &int(1)),
            field(5, "o", "a", &int(2)),
            field(6, "o", "b", &int(3)),
            field(7, "o", "c", &int(4)),
            field(8, "o", "b", &int(13)),
            deep(9, "o", &["l", "3"], &int(3)),
            deep(10, "o", &["l", "4"], &int(4)),
            deep(11, "o", &["l", "5"], &int(5)),
            deep(12, "fresh", &[], &obj(&[("z", int(1))])),
            field(13, "fresh", "list", &Value::Array(ints(1, 2))),
            deep(14, "n", &[], &int(6)),
        ]
    );
    let answers = list(&[
        (4, None),
        (7, None),
        (8, Some(num(13.0))),
        (10, Some(num(5.0))),
        (11, Some(num(6.0))),
        (12, None),
        (13, Some(num(1.0))),
        (14, Some(num(6.0))),
    ]);
    assert_eq!(j.through(), [made(n, 14, answers)]);
    assert_eq!(j.value("fresh"), Some(enc(&obj(&[("z", int(1)), ("list", Value::Array(ints(1, 2)))]))));
}

/// V20: all or none. A merge or a push refused, or a refusal after one,
/// leaves nothing of the batch: not its first item, not the merge's own
/// first fields. The row is as it was to the next write.
#[test]
fn v20_a_refusal_leaves_nothing_of_a_batch() {
    let mut j = ready();
    let end = j.end();
    let first = || set("o", &["b"], int(1));
    let made = || [merge("o", &[("a", int(2)), ("k", int(3))]), push("o", &["l"], &[int(3), int(4)])];
    let [m, p] = made();
    for (items, answer) in [
        (vec![first(), merge("n", &[("a", int(1))])], conflict(0, 3).item(1)),
        (vec![first(), merge("o", &[("a", int(2)), ("__proto__", int(3))])], refused(0, BAD_KEY).item(1)),
        (vec![first(), push("o", &["s"], &[int(1)])], conflict(0, 1).item(1)),
        (vec![first(), m, p, push("o", &["l"], &[int(1)]).guard(G::Absent)], conflict(0, 1).item(3)),
        (made().into_iter().chain([set("no", &["a"], int(1))]).collect(), refused(0, ABSENT_ROW).item(2)),
        (made().into_iter().chain([op("o", &[], O::Merge, obj(&[]))]).collect(), refused(0, LEFT_OUT)),
    ] {
        let n = j.ask(batch(&items));
        let want = common::bench::Said { ask: n, ..answer };
        assert_eq!((j.now(), j.count()), (vec![want], 0), "{items:?}");
        assert_eq!(j.end(), end, "{items:?}");
    }
    let n = j.ask(push("o", &["l"], &[int(3)]));
    assert_eq!(j.through(), [common::bench::made(n, 4, num(4.0))]);
}

/// V20: a batch is reckoned as the sum: two pushes that each fit, past the
/// room together, are `too-large` whole.
#[test]
fn v20_a_batch_of_pushes_is_reckoned_whole() {
    let half = || push("o", &["l"], &[Value::Bytes(vec![7; 524_200])]);
    let mut j = ready();
    let n = j.ask(batch(&[half(), half()]));
    assert_eq!((j.answer(n), j.count()), (refused(n, TOO_LARGE), 0));
    let n = j.ask(batch(&[half(), push("o", &["l"], &[Value::Bytes(vec![7; 520_000])])]));
    assert_eq!(j.answer(n).code, 0);
    j.through();
}

#[cfg(feature = "switch")]
#[test]
fn v21_field_records_1_switched_off_bites() {
    bites("field-records.1", "v20_a_batch_takes_a_merge_and_a_push");
}

#[cfg(feature = "switch")]
#[test]
fn v21_judged_writes_2_switched_off_bites() {
    bites_each(
        "judged-writes.2",
        &["v16_now_is_the_writer_time_and_what_it_adds", "v17_a_push_is_a_set_an_item_past_the_last"],
    );
}

#[cfg(feature = "switch")]
#[test]
fn v21_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", "v20_a_refusal_leaves_nothing_of_a_batch");
}

#[cfg(feature = "switch")]
#[test]
fn v21_writer_judging_8_switched_off_bites() {
    bites_each(
        "writer-judging.8",
        &[
            "v19_a_push_keeps_its_row_within_64_mib",
            "v19_a_push_at_an_empty_batchs_room_is_taken_and_one_byte_past_is_too_large",
        ],
    );
}
