//! Batches (spec/SURFACE.md 5.8, "The tests, written before the code", B1
//! to B6 and B8; B7, the whole hand-in, is in `tests/hand.rs`), through
//! the door:
//!
//! - B1: all or none: a batch of three whose third item is refused, once
//!   for each refusal, leaves nothing (`writer-judging.6`); and, since the
//!   batches' review, the put back restores the facts last first, an
//!   overlay key's facts, and has the walk's index of the tail made again;
//! - B2: order: each item reads the log end with the items before it;
//! - B3: the answer: one, at the commit, with the last version and one
//!   entry an item, an op's with its result; a resend is a repeat;
//! - B4: a batch dropped before its commit leaves none of its items
//!   (`writer-judging.11`);
//! - B5: sizes: a batch is reckoned whole and never split;
//! - B6: `cross-partition` at the judge, and what is left out;
//! - Q4 (spec/SURFACE.md 5.11): an `equals` guard on a batch's item;
//! - the waiting lists' buffer keeps its room while the commit lags the
//!   judging (with `tally`, since the batches' review);
//! - B8: `writer-judging.6` and `writer-judging.11`, each switched off in a
//!   copy of this binary, turn their tests red.
//!
//! Every ask is in stream 1, numbered from 1 by the bench, with the
//! number before it 0, so no gap is ever met and a refused first send's
//! number is never used again. A batch takes one number.

use kernel::judge::{ABSENT_ROW, BAD_SHAPE, CROSS_PARTITION, LEFT_OUT, TOO_LARGE};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::code::NO_LEADER;
use wire::num::put_varint;
use wire::slot::slot_of;
use wire::value::{Value, ARRAY};
use wire::version::put_position;

mod common;
use common::ask::{add, batch, enc, num, obj, op, other_part, remove, set, v, Ask, G, O, P};
use common::bench::{conflict, done, made, refused, Bench, Said};

/// A batch's list (SHAPES 7.5 `ANSWER` field 10, spec/SURFACE.md 5.8 pick
/// 2), as a test builds it: one entry an item, each its version's
/// sequence as a position's bytes, and an op's result.
fn list(entries: &[(u64, Option<Vec<u8>>)]) -> Vec<u8> {
    let mut out = vec![ARRAY];
    put_varint(&mut out, entries.len() as u64);
    for (seq, made) in entries {
        out.push(ARRAY);
        put_varint(&mut out, if made.is_some() { 2 } else { 1 });
        let mut at = Vec::new();
        put_position(&mut at, v(*seq));
        out.extend(enc(&Value::Bytes(at)));
        if let Some(m) = made {
            out.extend(m);
        }
    }
    out
}

fn bounded(row: &str, n: i32, lo: Option<i32>, hi: Option<i32>) -> Ask {
    op(row, &[], O::Bounded(lo.map(Value::Int), hi.map(Value::Int)), Value::Int(n))
}

/// A whole-row set of `len` bytes.
fn big(row: &str, len: usize) -> Ask {
    set(row, &[], Value::Bytes(vec![7; len]))
}

impl Bench {
    /// The open batch's records and its bytes.
    fn open(&self) -> (u32, Vec<u8>) {
        let (bytes, count) = self.g.open();
        (count, bytes.to_vec())
    }
}

/// A group with rows `n` (5), `o` (an object), `s` (bytes) and `big` (a
/// row one float short of 64 MiB) applied.
fn ready(with_big: bool) -> Bench {
    let mut j = Bench::lead(1);
    j.ask(set("n", &[], Value::Int(5)));
    j.ask(set("o", &[], obj(&[("a", Value::Int(1))])));
    j.ask(set("s", &[], Value::Bytes(vec![1, 2, 3])));
    j.through();
    if with_big {
        const ROW_CAP: usize = 64 << 20;
        j.ask(set("big", &[], obj(&[("n", Value::Int(1))])));
        j.through();
        let each = 1_000_000;
        for k in 0..67 {
            j.ask(set("big", &[&format!("f{k:02}")], Value::Bytes(vec![7; each])));
            j.through();
        }
        let now = j.value("big").unwrap().len();
        let last = ROW_CAP - 1 - now - 1 - 4 - 1 - 3;
        j.ask(set("big", &["last"], Value::Bytes(vec![7; last])));
        j.through();
        assert_eq!(j.value("big").unwrap().len(), ROW_CAP - 1);
    }
    j
}

/// B1: all or none. A batch of three, a new row, an add of 1 on `n` and
/// a third item refused, once for each refusal: a stale `version` guard,
/// a field write to a row not there (`absent-row`), a write below bytes
/// by a name (`bad-shape`), a bound crossed on `n`, and an op that takes
/// its row past 64 MiB (`too-large`). The answer is that item's refusal,
/// a first send's; a `conflict` names the row's version as it stands, not
/// the one item 2 gave and the put back took away. Nothing is logged: the
/// open batch holds what it held before (one record), the log end is as
/// before, and later asks see none of the batch: an `absent` guard on
/// item 1's new row passes, and an add on `n` reads 5.
#[test]
fn b1_a_batch_whose_third_item_is_refused_leaves_nothing() {
    // A float is 9 bytes, `big`'s `n` 2: past 64 MiB.
    let past = add("big", &["n"], Value::Float(2_147_483_648.0f64.to_bits()));
    let third: [(&str, Ask, Said); 5] = [
        ("a stale guard", set("o", &[], Value::Int(0)).guard(G::Version(9)), conflict(0, 2)),
        ("a row not there", set("none", &["f"], Value::Int(1)), refused(0, ABSENT_ROW)),
        ("below bytes", set("s", &["x"], Value::Int(1)), refused(0, BAD_SHAPE)),
        ("a bound crossed", bounded("n", 1, None, Some(0)), conflict(0, 1)),
        ("past 64 MiB", past, refused(0, TOO_LARGE)),
    ];
    for (what, item, want) in third {
        let mut j = ready(what == "past 64 MiB");
        j.ask(set("w", &[], Value::Int(1)));
        let before = (j.open(), j.end());
        let n = j.ask(batch(&[set("x", &[], Value::Int(1)), add("n", &[], Value::Int(1)), item]));
        let want = Said { ask: n, ..want };
        assert_eq!(j.answer(n), want, "{what}: the third item's refusal answers the batch");
        assert_eq!((j.open(), j.end()), before, "{what}: nothing of the batch is logged or stays at the log end");
        let a = j.ask(set("x", &[], Value::Int(2)).guard(G::Absent));
        assert_eq!(j.answer(a).code, 0, "{what}: item 1's row is not there");
        j.ask(add("n", &[], Value::Int(1)));
        j.through();
        assert_eq!(j.value("n"), Some(num(6.0)), "{what}: the add after the batch read 5");
    }
}

/// B1, the put back's order (the review of A2's batches): two items that
/// change one key write down its facts twice, each as it was before that
/// item, so the put back must restore them last first. Two adds on `n`
/// and a third item refused: `n`'s version must be the one it had before
/// the batch, 1, so a `version` guard of 1 passes. Restored first to
/// last, it would be the one the first add gave, 4.
#[test]
fn b1_the_put_back_restores_each_fact_last_first() {
    let mut j = ready(false);
    let n = j.ask(batch(&[add("n", &[], Value::Int(1)), add("n", &[], Value::Int(1)), bounded("n", 1, None, Some(0))]));
    assert_eq!(j.answer(n), conflict(n, 1), "the bound crossed, on n at its version before the batch");
    let a = j.ask(set("n", &[], Value::Int(0)).guard(G::Version(1)));
    assert_eq!(j.answer(a).code, 0, "n's version is 1 again");
}

/// B1, an overlay key's facts (the review of A2's batches): a key judged
/// and not yet applied sits in the overlay, and an item that changes it
/// writes down its overlay facts, which the put back restores. `w` is set
/// in the open batch (version 4); a batch removes it and is refused by a
/// stale guard on `o`. `w` must be there at version 4 again: a `version`
/// guard of 4 on it passes, and a `present` guard too.
#[test]
fn b1_the_put_back_restores_an_overlay_keys_facts() {
    let mut j = ready(false);
    let w = j.ask(set("w", &[], Value::Int(1)));
    assert_eq!(j.answer(w).version, Some(4));
    let n = j.ask(batch(&[remove("w", &[]), set("o", &[], Value::Int(0)).guard(G::Version(9))]));
    assert_eq!(j.answer(n), conflict(n, 2));
    let a = j.ask(set("w", &[], Value::Int(2)).guard(G::Version(4)));
    assert_eq!(j.answer(a).code, 0, "w at version 4, as before the batch");
    let a = j.ask(set("w", &[], Value::Int(3)).guard(G::Present));
    assert_eq!(j.answer(a).code, 0, "w is there");
}

/// B1, the walk's index of the tail (the review of A2's batches): the put
/// back takes the batch's tail rows away, so the walk's index of the tail
/// must be made again (`Tail::cuts`), or a later read of the key folds a
/// record that is gone. `k` is `{a: 1}` in the open batch; a batch sets
/// `k.b` and `k.c` and is refused by a stale guard; then `z` and `k.d`
/// are set, taking the places in the order judged those rows had. `k.b`
/// must not be there: a field `absent` guard on it passes.
#[test]
fn b1_the_put_back_makes_the_walks_index_of_the_tail_again() {
    let mut j = ready(false);
    j.ask(set("k", &[], obj(&[("a", Value::Int(1))])));
    let n = j.ask(batch(&[
        set("k", &["b"], Value::Int(2)),
        set("k", &["c"], Value::Int(3)),
        set("o", &[], Value::Int(0)).guard(G::Version(9)),
    ]));
    assert_eq!(j.answer(n), conflict(n, 2));
    j.ask(set("z", &[], Value::Int(1)));
    j.ask(set("k", &["d"], Value::Int(4)));
    let a = j.ask(set("k", &["b"], Value::Int(5)).guard(G::Absent));
    assert_eq!(j.answer(a).code, 0, "k.b is not there");
}

/// B2: order. Each item reads the log end with the items before it: a
/// `present` guard on item 2 sees item 1's new row, and an `absent` one
/// is refused; two adds of 1 on one row add 2; a `version` guard on item
/// 2 with the row's version before item 1 is refused, naming that
/// version, which the put back gave the row again.
#[test]
fn b2_each_item_reads_the_log_end_with_the_items_before_it() {
    let mut j = ready(false);
    let n = j.ask(batch(&[set("x", &[], Value::Int(1)), set("x", &[], Value::Int(2)).guard(G::Present)]));
    assert_eq!(j.answer(n).code, 0, "present sees item 1's row");
    let n = j.ask(batch(&[set("y", &[], Value::Int(1)), set("y", &[], Value::Int(2)).guard(G::Absent)]));
    assert_eq!(j.answer(n), conflict(n, 0), "absent is refused; y is not there once put back");
    let n = j.ask(batch(&[add("n", &[], Value::Int(1)), add("n", &[], Value::Int(1))]));
    assert_eq!(j.answer(n).code, 0);
    let n = j.ask(batch(&[set("o", &[], Value::Int(0)), set("o", &[], Value::Int(1)).guard(G::Version(2))]));
    assert_eq!(j.answer(n), conflict(n, 2), "the row's version before item 1 is stale inside the batch");
    j.through();
    assert_eq!(j.value("x"), Some(enc(&Value::Int(2))));
    assert_eq!(j.value("y"), None);
    assert_eq!(j.value("n"), Some(num(7.0)), "two adds of 1 on 5");
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(1))]))), "the refused batch left o");
}

/// Q4 (spec/SURFACE.md 5.11): an `equals` guard on a batch's item reads
/// the log end with the items before it, on a row and on a field; one that
/// fails refuses the batch whole, `conflict` with the row's version, and
/// leaves nothing.
#[test]
fn q4_an_equals_guard_on_a_batchs_item() {
    let mut j = ready(false);
    let n = j.ask(batch(&[set("n", &[], Value::Int(6)), set("n", &[], Value::Int(7)).guard(G::Equals(Value::Int(6)))]));
    assert_eq!(j.answer(n).code, 0, "item 2 reads item 1's value");
    let n = j.ask(batch(&[
        set("o", &["a"], Value::Int(2)),
        set("o", &["a"], Value::Int(3)).guard(G::Equals(Value::Int(2))),
    ]));
    assert_eq!(j.answer(n).code, 0, "a field's, too");
    let before = (j.open(), j.end());
    let n =
        j.ask(batch(&[set("n", &[], Value::Int(8)), set("o", &["a"], Value::Int(4)).guard(G::Equals(Value::Int(2)))]));
    assert_eq!(j.answer(n), conflict(n, 7), "item 2's equals fails: the batch is refused");
    assert_eq!((j.open(), j.end()), before, "nothing of the batch is logged or stays at the log end");
    j.through();
    assert_eq!(j.value("n"), Some(enc(&Value::Int(7))));
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(3))]))));
}

/// B3: the answer. A batch of an op, a set and a remove is answered once,
/// at the commit, done with its last item's version and a list with one
/// entry an item, the op's with its result, the others with none. A
/// remove of nothing's entry is the row's version as it stands: here a
/// remove's of the batch before. A resend is a repeat: the last item's
/// kept answer, its version alone.
#[test]
fn b3_a_batch_is_answered_once_with_each_items_version_and_an_ops_result() {
    let mut j = ready(false);
    let first = [add("n", &[], Value::Int(2)), set("x", &[], Value::Int(1)), remove("s", &[])];
    let a = j.ask(batch(&first));
    assert!(j.now().is_empty(), "the answer waits for the commit");
    assert_eq!(j.waiting(), [done(a, 6)], "one answer, on the last record");
    let b = j.ask(batch(&[remove("s", &[]), set("y", &[], Value::Int(1))]));
    assert_eq!(j.waiting(), [done(a, 6), done(b, 8)]);
    let sent = j.through();
    let want_a = list(&[(4, Some(num(7.0))), (5, None), (6, None)]);
    let want_b = list(&[(6, None), (8, None)]);
    assert_eq!(sent, [made(a, 6, want_a), made(b, 8, want_b)]);
    j.ask(batch(&first).again(a, 1));
    assert_eq!(j.now(), [done(a, 6).copy(1)], "a repeat: the version alone");
}

/// B4: a batch sealed, then dropped before its commit
/// (`writer-judging.11`): its answer is `no-leader`, none of its items
/// stays, and the next asks on its rows read the state before it.
#[test]
fn b4_a_dropped_batch_leaves_none_of_its_items() {
    let mut j = ready(false);
    let before = j.end();
    let n = j.ask(batch(&[set("x", &[], Value::Int(1)), add("n", &[], Value::Int(5))]));
    j.seal();
    assert_eq!(j.drop_batch(None), [refused(n, NO_LEADER)]);
    assert_eq!(j.end(), before, "the log end is built again without the batch");
    let a = j.ask(set("x", &[], Value::Int(2)).guard(G::Absent));
    assert_eq!(j.answer(a).code, 0, "item 1's row is not there");
    j.ask(add("n", &[], Value::Int(1)));
    j.through();
    assert_eq!(j.value("n"), Some(num(6.0)), "the op read 5");
}

/// B5: sizes. A batch is reckoned whole: one that fits only an empty
/// batch stops the step at its place and goes alone into the next; one
/// that fits by its bytes but not with 8 more for an op waits too; one
/// that could never fit is `too-large`, with nothing logged.
#[test]
fn b5_a_batch_is_reckoned_whole() {
    const KIB_400: usize = 400 << 10;
    let mut j = Bench::lead(1);
    j.ask(big("a", KIB_400));
    let writes = [set("b", &[], Value::Int(1)), big("c", KIB_400), big("d", KIB_400)];
    let n = j.ask(batch(&writes));
    assert_eq!(j.fx.full, Some(0), "it does not fit what is left");
    assert_eq!(j.count(), 1, "nothing of it is judged");
    j.append();
    j.ask(batch(&writes).again(n, 0));
    assert_eq!(j.fx.full, None);
    assert_eq!(j.count(), 3, "alone in the next batch");
    // The longest second item that fits behind one record as a set: as an
    // add, 8 bytes more, it waits.
    let fits = |len: usize, op: bool| {
        let mut j = Bench::lead(1);
        j.ask(set("a", &[], Value::Int(1)));
        let second =
            if op { add(&"k".repeat(len), &[], Value::Int(1)) } else { set(&"k".repeat(len), &[], Value::Int(1)) };
        j.ask(batch(&[set("b", &[], Value::Int(1)), second]));
        j.fx.full.is_none()
    };
    let (mut lo, mut hi) = (1 << 19, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(mid, false) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert!(!fits(lo, true), "an op's 8 bytes more do not fit");
    assert!(fits(lo - 8, true));
    // Never: refused `too-large`, a first send's, nothing logged.
    let mut j = Bench::lead(1);
    let n = j.ask(batch(&[big("a", KIB_400), big("b", KIB_400), big("c", KIB_400)]));
    assert_eq!(j.answer(n), refused(n, TOO_LARGE));
    assert_eq!(j.count(), 0);
}

/// B6: items in two partitions are refused `cross-partition`, a final
/// refusal; a count above the writes given, and a marked item, leave the
/// ask out, as slice 1 left out every ask of more than one.
#[test]
fn b6_two_partitions_are_refused_and_a_short_count_or_a_mark_left_out() {
    let mut j = Bench::lead(1);
    let n = j.ask(batch(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1)).part(other_part())]));
    assert_eq!(j.answer(n), refused(n, CROSS_PARTITION));
    assert_eq!(j.count(), 0);
    let same_slot =
        (0u32..).map(|k| format!("p{k}")).find(|q| slot_of(q.as_bytes(), 1) == slot_of(P.as_bytes(), 1)).unwrap();
    let q: &'static str = Box::leak(same_slot.into_boxed_str());
    let n = j.ask(batch(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1)).part(q)]));
    assert_eq!(j.answer(n), refused(n, CROSS_PARTITION), "one slot, two partitions");
    let n = j.ask(batch(&[set("a", &[], Value::Int(1)), set("b", &[], Value::Int(1))]).count(3));
    assert_eq!(j.answer(n).code, LEFT_OUT, "a count above the writes");
    let n = j.ask(batch(&[set("a", &[], Value::Int(1)), add("b", &[], Value::Int(1)).marked()]));
    assert_eq!(j.answer(n).code, LEFT_OUT, "a marked item");
    assert_eq!(j.count(), 0);
}

/// The review of A2's batches: the lists of client batches' answers wait
/// in one buffer until each answer goes. With the commit one batch behind
/// the judging, as in a pipeline, a list always waits, and the buffer must
/// still keep only what waits: the tail's room is the same round after
/// round. Before the fix it was emptied only when no list waited, so it
/// grew with every batch (about 16 bytes an item kept for ever).
#[cfg(feature = "tally")]
#[test]
fn the_waiting_lists_keep_their_room_while_the_commit_lags_the_judging() {
    let mut j = Bench::lead(1);
    // Batch r (from 1) logs sequences 2r - 1 and 2r, its add making r.
    let round = |j: &mut Bench| {
        let n = j.ask(batch(&[add("a", &[], Value::Int(1)), set("b", &[], Value::Int(2))]));
        let r = j.append() - 1;
        if r > 0 {
            let want = list(&[(2 * r - 1, Some(num(r as f64))), (2 * r, None)]);
            assert_eq!(j.commit(r), [made(n - 1, 2 * r, want)], "the batch before is answered, its list whole");
            j.apply(r);
        }
    };
    for _ in 1..=64 {
        round(&mut j);
    }
    let room = j.g.room().tail;
    for _ in 65..=2_064 {
        round(&mut j);
    }
    assert_eq!(j.g.room().tail, room, "the tail's room after 2,000 batches more");
}

#[cfg(feature = "switch")]
#[test]
fn b8_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", "b1_a_batch_whose_third_item_is_refused_leaves_nothing");
}

#[cfg(feature = "switch")]
#[test]
fn b8_writer_judging_11_switched_off_bites() {
    bites("writer-judging.11", "b4_a_dropped_batch_leaves_none_of_its_items");
}
