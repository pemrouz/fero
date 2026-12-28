//! Writes the leader expands into records of their own (spec/SURFACE.md
//! 5.9, "The tests"), through the door:
//!
//! - M1: a merge (`field-records.1`): on a row that is an object, one
//!   field set a key of its operand, in its order, in one entry, all or
//!   none; on a missing row, the whole row; on a number, `conflict`; its
//!   size reckoned per key; its `equals` guard judged once, on the whole
//!   row;
//! - R1 to R4 and R6: room writes (`room-write.1`, `.2`): `room.set`
//!   sets each row given and removes each other row the room holds at the
//!   log end, `room.remove()` removes them all, all or none, in one entry,
//!   and one too large for a batch is `room-too-large`, decided whole;
//! - gate 10: `field-records.1` switched off in a copy of this binary
//!   turns M1 red, `room-write.1` R1 and R2, and `room-write.2` R4; and
//!   `writer-judging.6` R3, `writer-judging.11` R6;
//! - and a test for each planted wrong form the others let pass: a row
//!   removed at the log end is not held, from a place or from the overlay,
//!   and a room's row is a key of exactly two steps (R2); a `room.set` is
//!   reckoned by its records (R4); a merge on an array, null or a text is
//!   `conflict` (M1); and a resent merge or room write is a repeat.
//!
//! - S1 and S2 (spec/SURFACE.md 5.12, item 1): a merge's sets are
//!   judged on the merge's one read of its row, the next read folds them
//!   as one run, and what it reads is the merged row, wherever the run's
//!   records sit.
//!
//! Every ask is in stream 1, numbered from 1 by the bench, with the
//! number before it 0, so no gap is ever met.

use kernel::judge::{BAD_KEY, BAD_SHAPE, CONFLICT, LEFT_OUT, ROOM_TOO_LARGE, TOO_LARGE, UNENCODABLE};
#[cfg(feature = "switch")]
use rule::copy::{bites, bites_each};
use wire::change::{Step, Steps};
use wire::code::{NO_LEADER, RETRY};
use wire::record::Body;
use wire::value::Value;
use wire::{Keys, Reader};

mod common;
use common::ask::{add, enc, obj, op, remove, room, set, Ask, G, O, P, S};
use common::bench::{conflict, done, refused, Bench};

/// Another room, whose rows a write to `P`'s room never touches.
const Q: &str = "q";

/// `room.set(rows)` on room `P`, the rows in this order.
fn room_set(rows: &[(&str, Value)]) -> Ask {
    room(Some(obj(rows)))
}

/// `room.remove()` on room `P`.
fn room_remove() -> Ask {
    room(None)
}

fn merge(row: &str, operand: Value) -> Ask {
    op(row, &[], O::Merge, operand)
}

/// One record of the open batch, as a test reads it: its sequence, its
/// row's second step, its field path, and its value's bytes (`None` for a
/// remove); an outcome record as its row and `outcome`.
type Rec = (u64, String, Vec<String>, Option<Vec<u8>>);

impl Bench {
    /// The open batch's records, in order.
    fn records(&self) -> Vec<Rec> {
        let (bytes, count) = self.g.open();
        let mut r = Reader::new(bytes);
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for _ in 0..count {
            let rec = r.record(&mut keys).expect("the judge's records read strictly");
            let texts = |s: Steps<'_>| -> Vec<String> {
                s.map(|st| match st {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => format!("#{n}"),
                })
                .collect()
            };
            out.push(match rec.body {
                Body::Change { change, .. } => {
                    let row = texts(change.rows()).get(1).cloned().unwrap_or_default();
                    (rec.seq, row, texts(change.path()), change.value().map(<[u8]>::to_vec))
                }
                Body::Outcome { row, outcome, .. } => {
                    let row = texts(row).pop().unwrap_or_default();
                    (rec.seq, row, vec![format!("{outcome:?}")], None)
                }
                other => panic!("a record the judge does not make here: {other:?}"),
            });
        }
        out
    }
}

/// A field set's record: its sequence, row, one-step path and value.
fn field(seq: u64, row: &str, key: &str, value: &Value) -> Rec {
    (seq, row.into(), vec![key.into()], Some(enc(value)))
}

/// A group with rows `n` (5) and `o` (`{ a: 1 }`) applied at sequences 1
/// and 2.
fn ready() -> Bench {
    let mut j = Bench::lead(1);
    j.ask(set("n", &[], Value::Int(5)));
    j.ask(set("o", &[], obj(&[("a", Value::Int(1))])));
    j.through();
    j
}

/// M1: on a row that is an object, one field set a key, in the operand's
/// order, in one entry; the answer at the commit is the last record's
/// version, with no value. Its guard is judged once, on the row.
#[test]
fn m1_a_merge_on_an_object_is_a_field_record_a_key() {
    let mut j = ready();
    let n = j.ask(merge("o", obj(&[("b", Value::Int(2)), ("a", Value::Int(3))])).guard(2));
    assert_eq!(j.records(), vec![field(3, "o", "b", &Value::Int(2)), field(4, "o", "a", &Value::Int(3))]);
    assert_eq!(j.waiting(), vec![done(n, 4)], "one answer, on the last record");
    assert_eq!(j.through(), vec![done(n, 4)], "no value: a merge's answer carries none");
    assert_eq!(j.value("o"), Some(enc(&obj(&[("a", Value::Int(3)), ("b", Value::Int(2))]))));
    // A guard that fails refuses the whole merge, nothing logged.
    let n = j.ask(merge("o", obj(&[("c", Value::Int(1))])).guard(2));
    assert_eq!(j.answer(n), conflict(n, 4));
    assert!(j.records().is_empty());
}

/// M1: on a row not there, the operand set as the whole row, one record.
#[test]
fn m1_a_merge_on_a_missing_row_sets_the_whole_row() {
    let mut j = ready();
    let operand = obj(&[("x", Value::Int(1)), ("y", Value::Int(2))]);
    let n = j.ask(merge("m", operand.clone()));
    assert_eq!(j.records(), vec![(3, "m".into(), vec![], Some(enc(&operand)))]);
    assert_eq!(j.through(), vec![done(n, 3)]);
    assert_eq!(j.value("m"), Some(enc(&operand)));
}

/// M1 and Q1 (spec/SURFACE.md 5.9 and 5.11): a merge's `equals` guard is
/// judged once, on the whole row: with a wrong operand `conflict` at the
/// row's version, nothing logged; with the right one, its keys in any
/// order, a field record a key; on a row not there, guarded by
/// `undefined`, the operand set as the whole row.
#[test]
fn m1_a_merges_equals_guard_is_judged_on_the_row() {
    let mut j = ready();
    let bc = obj(&[("b", Value::Int(2)), ("c", Value::Int(3))]);
    let n = j.ask(merge("o", bc.clone()).guard(G::Equals(obj(&[("a", Value::Int(2))]))));
    assert_eq!(j.answer(n), conflict(n, 2), "a wrong operand: the row's version");
    assert!(j.records().is_empty(), "nothing logged");
    let n = j.ask(merge("o", bc).guard(G::Equals(obj(&[("a", Value::Int(1))]))));
    assert_eq!(j.records(), vec![field(3, "o", "b", &Value::Int(2)), field(4, "o", "c", &Value::Int(3))]);
    assert_eq!(j.through(), vec![done(n, 4)]);
    // The row is now { a: 1, b: 2, c: 3 }: an operand with its keys the
    // other way round is equal.
    let cba = obj(&[("c", Value::Int(3)), ("b", Value::Int(2)), ("a", Value::Int(1))]);
    let n = j.ask(merge("o", obj(&[("d", Value::Int(4))])).guard(G::Equals(cba)));
    assert_eq!(j.records(), vec![field(5, "o", "d", &Value::Int(4))]);
    assert_eq!(j.waiting(), vec![done(n, 5)]);
    let operand = obj(&[("x", Value::Int(1))]);
    let n = j.ask(merge("m", operand.clone()).guard(G::Equals(Value::Undefined)));
    assert_eq!(j.records(), vec![field(5, "o", "d", &Value::Int(4)), (6, "m".into(), vec![], Some(enc(&operand)))]);
    assert_eq!(j.answer(n), done(n, 6), "a row not there reads `undefined`: the whole row set");
}

/// M1: on a row that is not an object, `conflict` with the row's version,
/// nothing logged.
#[test]
fn m1_a_merge_on_a_number_is_conflict() {
    let mut j = ready();
    let n = j.ask(merge("n", obj(&[("x", Value::Int(1))])));
    assert_eq!(j.answer(n), conflict(n, 1));
    assert!(j.records().is_empty());
}

/// M1: all or none. A key the judge refuses after one it took leaves
/// nothing: no record, the slot's sequence and the log end as before.
#[test]
fn m1_a_merge_is_all_or_none() {
    let mut j = ready();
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

/// `shape-rule.2`: a key a value inherits is refused on a row not there as
/// on one there: `__proto__` `bad-key`, another left out. Such a merge is a
/// whole-row set, and its row would hold the name.
#[test]
fn m1_a_merge_names_no_inherited_key_on_a_row_not_there() {
    let mut j = ready();
    for row in ["o", "m"] {
        for (name, code) in [("__proto__", BAD_KEY), ("toString", LEFT_OUT)] {
            let n = j.ask(merge(row, obj(&[("b", Value::Int(2)), (name, Value::Int(3))])));
            assert_eq!(j.answer(n), refused(n, code), "{name} on {row}");
            assert!(j.records().is_empty(), "{name} on {row}: nothing logged");
        }
    }
}

/// M1: a merge is reckoned by the records it makes, a key at a time, so
/// one that fits what is left of the batch by its bytes but not by its
/// records stops the step, and is judged whole in the next batch.
#[test]
fn m1_a_merge_is_reckoned_by_its_records() {
    let mut j = ready();
    // About 7,000 bytes of operand, about 66,000 of records.
    let keys: Vec<(String, Value)> = (0..1000).map(|k| (format!("k{k:03}"), Value::Int(1))).collect();
    let operand = Value::Object(keys);
    // Fill the open batch so that about 30,000 bytes are left.
    let fill = (1usize << 20) - 30_000 - 200;
    j.ask(set("f", &[], Value::Bytes(vec![7; fill])));
    let n = j.ask(merge("o", operand.clone()));
    assert_eq!(j.fx.full, Some(0), "its records do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it is judged");
    j.through();
    j.ask(merge("o", operand).again(n, 0));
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
    let mut j = Bench::lead(1);
    let n = j.ask(room_set(&[("b", int(2)), ("a", int(1))]));
    assert_eq!(j.records(), vec![row_set(1, "b", &int(2)), row_set(2, "a", &int(1))]);
    assert_eq!(j.waiting(), vec![done(n, 2)], "one answer, on the last record");
    assert_eq!(j.through(), vec![done(n, 2)]);
    assert_eq!((j.value("a"), j.value("b")), (Some(enc(&int(1))), Some(enc(&int(2)))));
}

/// R1: on a full room, a set for each row given and a remove for each
/// other row the room holds at the log end: some given and held (`o`),
/// some given and not (`z`), some held and not given (`n`, applied, and
/// `q`, in the open batch). A row of another room, `Q`'s, in another slot
/// with a sequence of its own, stays.
#[test]
fn r1_a_room_set_on_a_full_room_removes_the_rows_not_given() {
    let mut j = ready();
    j.ask(set("n", &[], int(9)).part(Q));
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
    assert_eq!(j.through(), vec![done(3, 1), done(q, 3), done(n, 7)]);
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
    let mut j = Bench::lead(1);
    j.ask(set("a", &[], int(1)));
    j.through();
    j.ask(set("b", &[], int(2)));
    j.append();
    let c = j.ask(set("c", &[], int(3)));
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_set(3, "c", &int(3)), row_remove(4, "a"), row_remove(5, "b"), row_remove(6, "c")]);
    assert_eq!(j.waiting().last(), Some(&done(n, 6)));
    let d = j.ask(set("d", &[], int(4)));
    j.commit(2);
    j.apply(2);
    assert_eq!(j.through(), vec![done(c, 3), done(n, 6), done(d, 7)]);
    assert_eq!((j.value("a"), j.value("b"), j.value("c")), (None, None, None));
    assert_eq!(j.value("d"), Some(enc(&int(4))), "the next ask's row stays");
}

/// R2: on an empty room, `room.remove()` and `room.set({})` each log one
/// outcome record, as a remove of nothing does, answered with its
/// version.
#[test]
fn r2_a_room_write_that_makes_no_record_logs_one_outcome() {
    let mut j = Bench::lead(1);
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![(1, P.into(), vec!["RoomNothing".into()], None)]);
    let m = j.ask(room_set(&[]));
    assert_eq!(j.records().len(), 2);
    assert_eq!(j.records()[1].0, 2);
    assert_eq!(j.through(), vec![done(n, 1), done(m, 2)]);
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
    let mut j = Bench::lead(1);
    j.ask(set("x", &[], int(1)));
    let n = j.ask(room_remove().part(Q));
    let m = j.ask(room_set(&[]).part(Q));
    let resent = [room_remove().part(Q).again(n, 0), room_set(&[]).part(Q).again(m, 0)];
    j.append();
    let sent = j.commit(1);
    let (first, second) = (j.answer(n), j.answer(m));
    assert_eq!(sent.iter().filter(|a| a.ask == n || a.ask == m).count(), 2, "both answered at the commit");
    assert!(first.version.is_some_and(|s| s != 0) && second.version.is_some_and(|s| s != 0), "{first:?} {second:?}");
    j.apply(1);
    let alike = |j: &mut Bench, copy: &str| {
        for (w, want) in resent.iter().zip([&first, &second]) {
            j.ask(w.clone());
            assert_eq!(&j.answer(want.ask), want, "resent to {copy}");
        }
    };
    alike(&mut j, "the copy that judged it");
    // The same copy, once it lost and gained again, answers from what it
    // applied.
    j.lose();
    j.gain(2);
    alike(&mut j, "the copy that judged it, leading again");
    let mut f = Bench::follower();
    f.log.clone_from(&j.log);
    f.apply(1);
    f.gain(2);
    alike(&mut f, "a copy that took it from the log");
    let mut t = Bench::follower();
    t.log.clone_from(&j.log);
    t.gain(2);
    alike(&mut t, "a copy that leads with it in its tail");
}

/// R3: all or none. A `room.set` whose second row is `undefined` is
/// refused `unencodable` whole: no record, the slot's sequence and the
/// log end as before. A row nested 60 deep, past a room's row's 59, never
/// reaches the judge: the read refuses the room's value `TooDeep`
/// (spec/SURFACE.md 5.9).
#[test]
fn r3_a_room_write_is_all_or_none() {
    let mut j = ready();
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
/// written alone nests 60 (spec/SURFACE.md 5.9).
#[test]
fn r3_a_room_s_row_nests_at_most_59_deep() {
    let read = |a: Ask| Reader::new(&a.bytes()).ask_write(&mut Keys::new()).map(|_| ());
    assert_eq!(read(room_set(&[("y", nested(59))])), Ok(()));
    assert_eq!(read(room_set(&[("y", nested(60))])), Err(wire::Refused::TooDeep));
    assert_eq!(read(set("y", &[], nested(60))), Ok(()), "the same row alone nests 60");
    let mut j = Bench::lead(1);
    let n = j.ask(room_set(&[("y", nested(59))]));
    assert_eq!(j.records(), vec![row_set(1, "y", &nested(59))]);
    assert_eq!(j.through(), vec![done(n, 1)]);
}

/// Gives `count` rows to room `P`, a batch for each 4,000, applied.
fn rows(j: &mut Bench, count: usize) {
    for k in 0..count {
        j.ask(set(&format!("r{k:05}"), &[], int(1)));
        if k % 4000 == 3999 {
            j.through();
        }
    }
    if !count.is_multiple_of(4000) {
        j.through();
    }
}

/// R4: a room write whose records could never fit one empty batch is
/// refused `room-too-large`, decided whole: nothing written, and on a
/// first send no record.
#[test]
fn r4_a_room_too_large_for_any_batch_is_refused_whole() {
    let mut j = Bench::lead(1);
    rows(&mut j, 40_000);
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
    let mut j = Bench::lead(1);
    rows(&mut j, 5_000);
    j.ask(set("f", &[], Value::Bytes(vec![7; 900 << 10])).part(Q));
    let n = j.ask(room_remove());
    assert_eq!(j.fx.full, Some(0), "its removes do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it is judged");
    // While the batch before waits for its place: `retry`.
    j.seal();
    j.ask(set("g", &[], Value::Bytes(vec![7; 900 << 10])).part(Q));
    j.ask(room_remove().again(n, 0));
    assert_eq!(j.answer(n), refused(n, RETRY));
    let index = j.place();
    j.commit(index);
    j.apply(index);
    j.through();
    j.ask(room_remove().again(n, 0));
    assert_eq!(j.fx.full, None);
    assert_eq!(j.records().len(), 5_000, "one remove a row, alone in the next batch");
    assert_eq!(j.through().last(), Some(&done(n, 10_000)), "Q's rows in a slot of their own");
    assert_eq!(j.value("r00000"), None);
}

/// R6: a room write sealed, then dropped before its commit
/// (`writer-judging.11`): its answer is `no-leader`, none of its records
/// stays, and the next `room.remove()` removes the rows as they were
/// before it.
#[test]
fn r6_a_dropped_room_write_leaves_none_of_its_records() {
    let mut j = ready();
    let before = j.end();
    let n = j.ask(room_set(&[("x", int(1))]));
    j.seal();
    assert_eq!(j.drop_batch(None), [refused(n, NO_LEADER)]);
    assert_eq!(j.end(), before, "the log end is built again without it");
    let m = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(3, "n"), row_remove(4, "o")], "the rows before it, not x");
    assert_eq!(j.through(), vec![done(m, 4)]);
}

/// R2: a row applied, then removed in the open batch, is not held at the
/// log end, though it is still applied: `room.remove()` makes no record for
/// it (plant: the place's applied presence read in place of its log end's).
#[test]
fn r2_a_row_removed_in_the_open_batch_is_not_held() {
    let mut j = ready();
    j.ask(remove("n", &[]));
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(3, "n"), row_remove(4, "o")], "o's remove alone, n's before it");
    assert_eq!(j.answer(n), done(n, 4));
}

/// R2: a row an earlier ask set and a later one removed, both in the open
/// batch, is in the overlay and not there at the log end: `room.remove()`
/// makes no record for it, so it logs one outcome record (plant: the
/// overlay's presence passed over).
#[test]
fn r2_a_row_set_then_removed_in_the_open_batch_is_not_held() {
    let mut j = Bench::lead(1);
    j.ask(set("c", &[], int(3)));
    j.ask(remove("c", &[]));
    let n = j.ask(room_remove());
    let nothing = (3, P.into(), vec!["RoomNothing".into()], None);
    assert_eq!(j.records(), vec![row_set(1, "c", &int(3)), row_remove(2, "c"), nothing]);
    assert_eq!(j.answer(n), done(n, 3));
}

/// R2: a room's rows are the keys of exactly two steps whose first is the
/// room's: the room's own key, one of three steps and one of another
/// partition whose step begins with the room's stay (plant: the count of
/// two steps not checked).
#[test]
fn r2_only_a_key_of_two_steps_is_a_row_of_the_room() {
    let mut j = Bench::lead(1);
    j.ask(set("", &[], int(1)).keyed(&[P]));
    j.ask(set("", &[], int(2)).keyed(&[P, "x", "y"]));
    j.ask(set("", &[], int(3)).keyed(&[P, "a"]));
    j.ask(set("", &[], int(4)).keyed(&["pq", "a"]));
    j.through();
    let n = j.ask(room_remove());
    assert_eq!(j.records(), vec![row_remove(4, "a")], "one remove, of [p, a]");
    assert_eq!(j.answer(n), done(n, 4));
}

/// R4: a `room.set` whose rows fit what is left of the batch by their
/// bytes, but not by the records they make, stops the step with nothing of
/// it judged, and the open batch stays within its cap (plant: the sets
/// reckoned at one record's most and the change's bytes).
#[test]
fn r4_a_room_set_is_reckoned_by_its_records() {
    let mut j = Bench::lead(1);
    let rows: Vec<(String, Value)> = (0..1000).map(|k| (format!("k{k:03}"), int(1))).collect();
    let fill = (1usize << 20) - 30_000 - 200;
    j.ask(set("f", &[], Value::Bytes(vec![7; fill])).part(Q));
    j.ask(room(Some(Value::Object(rows))));
    assert_eq!(j.fx.full, Some(0), "its records do not fit what is left");
    assert_eq!(j.records().len(), 1, "nothing of it judged");
    assert!(j.g.open().0.len() <= 1 << 20, "the open batch within its cap");
}

/// A resend of a room write taken, and of a merge taken, before the commit
/// is a repeat: no record more, and the answer the first's (plant: the
/// stream left unnoted at a merge's or a room write's end).
#[test]
fn a_resent_room_write_or_merge_is_a_repeat() {
    let mut j = ready();
    let w = room_set(&[("x", int(1))]);
    let n = j.ask(w.clone());
    let count = j.records().len();
    j.ask(w.again(n, 0));
    assert_eq!(j.records().len(), count, "a room write's resend is a repeat");
    let w = merge("o", obj(&[("b", int(2))]));
    let m = j.ask(w.clone());
    let count = j.records().len();
    j.ask(w.again(m, 0));
    assert_eq!(j.records().len(), count, "a merge's resend is a repeat");
    let sent = j.through();
    assert_eq!(sent.iter().rfind(|a| a.ask == n), Some(&done(n, 5)));
    assert_eq!(sent.iter().rfind(|a| a.ask == m), Some(&done(m, 6)));
}

/// M1: a merge on a row that is an array, null or a text is `conflict` with
/// the row's version, nothing logged (plant: `conflict` only on a number).
#[test]
fn m1_a_merge_on_an_array_null_or_text_is_conflict() {
    let mut j = Bench::lead(1);
    j.ask(set("arr", &[], Value::Array(vec![int(1)])));
    j.ask(set("nul", &[], Value::Null));
    j.ask(set("txt", &[], Value::Text("hi".into())));
    j.through();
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
    let mut j = ready();
    j.ask(set("n", &[], obj(&[("z", int(0))])));
    j.ask(merge("n", obj(&[("y", int(1))])));
    assert_eq!(j.records()[1], field(4, "n", "y", &int(1)));
    j.ask(remove("o", &[]));
    j.ask(merge("o", obj(&[("y", int(1))])));
    assert_eq!(j.records()[3], row_set(6, "o", &obj(&[("y", int(1))])));
    j.through();
    assert_eq!(j.value("n"), Some(enc(&obj(&[("z", int(0)), ("y", int(1))]))));
    assert_eq!(j.value("o"), Some(enc(&obj(&[("y", int(1))]))));
}

/// A row a `room.set` gives, or a key a merge sets, that holds bytes is
/// known to: a field write below those bytes by a name, in the open batch
/// after it, is refused `bad-shape` (`shape-rule.3`), its value read
/// through the tail. Each set's value is the ask's own bytes, given apart
/// from its key, so whether it holds bytes is read from it (plant:
/// the flag false).
#[test]
fn a_set_given_apart_that_holds_bytes_is_read_below_them() {
    let blob = obj(&[("b", Value::Bytes(vec![1, 2, 3]))]);
    let mut j = Bench::lead(1);
    j.ask(room_set(&[("r", blob.clone()), ("s", int(1))]));
    let n = j.ask(set("r", &["b", "x"], int(1)));
    assert_eq!(j.answer(n), refused(n, BAD_SHAPE), "below a room's row's bytes");
    let mut j = ready();
    j.ask(merge("o", blob));
    let n = j.ask(set("o", &["b", "x"], int(1)));
    assert_eq!(j.answer(n), refused(n, BAD_SHAPE), "below a merged key's bytes");
}

/// 5.12's W1, the kernel's side of the client's bound: a merge is
/// reckoned a record a key (`merge_most`: a record's most and its change,
/// and for each key a record's most, the row key's bytes and 2) against an
/// empty batch's room, 2^20 less 55. At it, taken, its 2,000 records in
/// one batch; one byte past it, `too-large`, nothing logged. The client
/// reckons it the same way (`client/test/size.test.ts`, W1).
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
    let mut j = ready();
    let past = j.ask(merge("o", operand(n + 1)));
    assert_eq!(j.answer(past).code, TOO_LARGE, "one byte past");
    assert!(j.records().is_empty(), "nothing logged");
    let at = j.ask(merge("o", operand(n)));
    assert_eq!(j.records().len(), 2000, "a record a key");
    assert_eq!(j.through(), vec![done(at, 2002)], "taken at the bound");
}

/// Gate 10: `room-write.1` off makes no remove.
#[cfg(feature = "switch")]
#[test]
fn r1_r2_room_write_1_switched_off_bites() {
    bites_each(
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
    bites("room-write.2", "r4_a_room_too_large_for_any_batch_is_refused_whole");
}

/// `writer-judging.6` off puts nothing back: R3's first row stays logged.
#[cfg(feature = "switch")]
#[test]
fn r3_writer_judging_6_switched_off_bites() {
    bites("writer-judging.6", "r3_a_room_write_is_all_or_none");
}

/// `writer-judging.11` off keeps a dropped batch's records.
#[cfg(feature = "switch")]
#[test]
fn r6_writer_judging_11_switched_off_bites() {
    bites("writer-judging.11", "r6_a_dropped_room_write_leaves_none_of_its_records");
}

/// Gate 10: `field-records.1` off logs the operand as a whole-row set and
/// reckons it as a plain write.
#[cfg(feature = "switch")]
#[test]
fn m1_field_records_1_switched_off_bites() {
    bites_each(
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
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], row(0)));
    j.through();
    let t = j.g.tally();
    let n = j.ask(merge("o", row(1)));
    assert_eq!(j.waiting(), vec![done(n, 65)], "taken, its sets one record a key");
    let u = j.g.tally();
    assert_eq!(u.walk_folded - t.walk_folded, 0, "the merge's step folds none of its own sets");
    let n = j.ask(set("o", &["k00", "a"], int(9)));
    assert_eq!(j.waiting().last(), Some(&done(n, 66)));
    let w = j.g.tally();
    assert_eq!((w.walk_folded - u.walk_folded, w.walk_runs - u.walk_runs), (64, 1), "one run of 64 sets");
    j.through();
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
fn s2_merge() -> Ask {
    let text = Value::Text("text".into());
    merge("o", obj(&[("a", int(10)), ("s", text), ("add", obj(&[])), ("u", Value::Undefined), ("keep", int(3))]))
}

/// S2: what writes after the merge read at the log end is the merged row.
/// `z`: a key an earlier write set to that number, which the merge leaves.
fn s2_reads_the_merged_row(j: &mut Bench, z: Option<i32>, case: &str) {
    let code = |j: &Bench, n: u64| j.answer(n).code;
    let last = |j: &Bench| j.records().last().map(|r| (r.2.clone(), r.3.clone()));
    // An op on a key the merge set to a number adds to that number.
    let n = j.ask(add("o", &["a"], int(5)));
    assert_eq!(code(j, n), 0, "{case}: the op taken");
    assert_eq!(last(j), Some((vec!["a".into()], Some(enc(&int(15))))), "{case}: 10 and 5");
    if let Some(z) = z {
        let n = j.ask(add("o", &["z"], int(1)));
        assert_eq!(code(j, n), 0, "{case}: the op on z taken");
        assert_eq!(last(j), Some((vec!["z".into()], Some(enc(&int(z + 1))))), "{case}: z as the write before set it");
    }
    // A field write below a key the merge set to a text.
    let n = j.ask(set("o", &["s", "x"], int(1)));
    assert_eq!(code(j, n), BAD_SHAPE, "{case}: below the merged text");
    // A key the merge added is there; one it set to `undefined` is not.
    let n = j.ask(set("o", &["add"], int(1)).guard(G::Absent));
    assert_eq!(code(j, n), CONFLICT, "{case}: the added key is there");
    let n = j.ask(set("o", &["u"], int(1)).guard(G::Present));
    assert_eq!(code(j, n), CONFLICT, "{case}: undefined on a key not held adds nothing");
    let n = j.ask(set("o", &["add"], int(2)).guard(G::Present));
    assert_eq!(code(j, n), 0, "{case}: present on the added key");
    let n = j.ask(set("o", &["u"], int(2)).guard(G::Absent));
    assert_eq!(code(j, n), 0, "{case}: absent on the key undefined left out");
    // The key the merge set to what it held is held still.
    let n = j.ask(set("o", &["keep"], int(1)).guard(G::Present));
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
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], s2_row()));
    j.through();
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, None, "applied");
    // On a row in the overlay, made earlier in the open batch.
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], s2_row()));
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, None, "overlay");
    // Field writes before the merge in the open batch.
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], s2_row()));
    j.through();
    j.ask(set("o", &["a"], int(100)));
    j.ask(set("o", &["z"], int(50)));
    j.ask(s2_merge());
    s2_reads_the_merged_row(&mut j, Some(50), "writes before");
    // The merge's batch sealed, held through the door.
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], s2_row()));
    j.through();
    j.ask(set("o", &["z"], int(7)));
    j.ask(s2_merge());
    j.seal();
    s2_reads_the_merged_row(&mut j, Some(7), "sealed");
    // After a cut: the merge's batch placed, the one after it dropped, so
    // the read folds every record from the applied row, the writes before
    // the merge in the same run as its sets.
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], s2_row()));
    j.through();
    j.ask(set("o", &["a"], int(100)));
    j.ask(set("o", &["z"], int(7)));
    j.ask(s2_merge());
    j.append();
    j.ask(set("p", &[], int(1)));
    j.seal();
    j.drop_batch(None);
    s2_reads_the_merged_row(&mut j, Some(7), "after a cut");
}

/// The last record of the open batch: its field path and value.
fn last(j: &Bench) -> Option<(Vec<String>, Option<Vec<u8>>)> {
    j.records().last().map(|r| (r.2.clone(), r.3.clone()))
}

/// S2: the record right after a run, in the same fold, is folded too: a
/// whole-row set the walk meets after the merge's run, with no read
/// between (the write before the merge keeps a fold, so the next read
/// folds the run and the set from it). The only test that turns red when the
/// walk skips the record after a run (`i = i.saturating_sub(m)` in
/// `Walk::fold`).
#[test]
fn s2_a_whole_row_set_right_after_a_run_is_folded() {
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    j.through();
    j.ask(set("o", &["z"], int(7)));
    j.ask(merge("o", obj(&[("a", int(10)), ("b", int(2))])));
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    let n = j.ask(add("o", &["a"], int(5)));
    assert_eq!(j.answer(n).code, 0, "the op taken");
    assert_eq!(last(&j), Some((vec!["a".into()], Some(enc(&int(6))))), "the whole-row set after the run: 1 and 5");
}

/// A group whose row `o`, `{ a: 1, n: {} }` applied, took a merge and then
/// the write `after`, in a batch placed, the batch after it dropped: a cut,
/// so the next read folds every record from the applied row in one walk,
/// the merge's run and the record right after it.
fn after_a_run_past_a_cut(after: Ask) -> Bench {
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], obj(&[("a", int(1)), ("n", obj(&[]))])));
    j.through();
    j.ask(merge("o", obj(&[("a", int(10)), ("b", int(2))])));
    j.ask(after);
    j.append();
    j.ask(set("p", &[], int(1)));
    j.seal();
    j.drop_batch(None);
    j
}

/// S2, past a cut: a field write two steps deep right after the run is
/// folded. Planted as above, red.
#[test]
fn s2_past_a_cut_a_deeper_write_right_after_a_run_is_folded() {
    let mut j = after_a_run_past_a_cut(set("o", &["n", "x"], int(1)));
    let n = j.ask(set("o", &["n", "x"], int(2)).guard(G::Present));
    assert_eq!(j.answer(n).code, 0, "n.x is there");
    let n = j.ask(add("o", &["a"], int(5)));
    assert_eq!(j.answer(n).code, 0, "the op taken");
    assert_eq!(last(&j), Some((vec!["a".into()], Some(enc(&int(15))))), "the run folded before it");
}

/// S2, past a cut: a field remove right after the run is folded. Planted
/// as above, red.
#[test]
fn s2_past_a_cut_a_field_remove_right_after_a_run_is_folded() {
    let mut j = after_a_run_past_a_cut(remove("o", &["a"]));
    let n = j.ask(set("o", &["a"], int(1)).guard(G::Absent));
    assert_eq!(j.answer(n).code, 0, "a is not there");
    let n = j.ask(set("o", &["b"], int(1)).guard(G::Present));
    assert_eq!(j.answer(n).code, 0, "b, the run's, is");
}

/// S2: a set at a number step is never a run's name, though its step is
/// one step deep: the walk folds it by `set_at`, as field `0`, and the
/// sets after it as a run. Past a cut, so one walk folds the three. The
/// only test that turns red when the walk reads the step's number as a
/// text's length (the step's tag not checked), so field `0` is written as
/// a field named by the empty text.
#[test]
fn s2_a_number_step_is_never_a_run_s_name() {
    let mut j = Bench::lead(1);
    j.ask(set("o", &[], obj(&[("a", int(1))])));
    j.through();
    let n = j.ask(Ask { path: vec![S::Number(0)], ..set("o", &[], int(5)) });
    assert_eq!(j.answer(n).code, 0, "the set at a number step taken");
    j.ask(set("o", &["b"], int(2)));
    j.ask(set("o", &["c"], int(3)));
    j.append();
    j.ask(set("p", &[], int(1)));
    j.seal();
    j.drop_batch(None);
    let n = j.ask(set("o", &["0"], int(1)).guard(G::Present));
    assert_eq!(j.answer(n).code, 0, "field 0 is there");
    let n = j.ask(set("o", &[""], int(1)).guard(G::Absent));
    assert_eq!(j.answer(n).code, 0, "no field named by the empty text");
    let n = j.ask(set("o", &["c"], int(1)).guard(G::Present));
    assert_eq!(j.answer(n).code, 0, "the run after it folded");
}
