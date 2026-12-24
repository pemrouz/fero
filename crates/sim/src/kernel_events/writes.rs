//! The tables of writes: E2's asks, E4's judge, E5's seal and dropped
//! proposal, E6's commit, E7's apply, from the log's bytes and from the
//! judge's tail rows, E8's gain, E9's loss, E10's cut, E11's follower, and
//! E12's restart, whose new copy holds nothing.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::bench::{
    applied_mark, apply, batch, done, end_mark, end_row, end_time, ends, facts, gain, gain_on, judge, kept_index, key,
    now, obj, p_slot, reached, records, remove, rows_of, seal_open, seal_through, sealed_parts, set, table_of,
    verdicts, version, waiting, want, want_end_applied, want_end_is_applied, want_judged, want_rows, want_waiting,
    Bench, Rec, Said,
};
use crate::words::{MOVED, NO_LEADER, RESOURCE, UNKNOWN};
use kernel::judge::{ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT, GAP, SPARSE_HOLE};
use kernel::{EndItem, Entry, Input, TableItem, Verdict};
use wire::record::Body;
use wire::value::Value;
use wire::{Keys, Version};

/// E2, the asks a step hands the leader: their keys hashed, then their key
/// index entries found, then their places touched, before any is judged;
/// then each judged in order, as if each came in a step of its own. Each
/// ask probes the key index once, at the warming, and goes on from there
/// when judged: a new key judged again after its take in the same step
/// finds its entry by going on from its hole, which its take filled, with
/// no second probe (CP3). A repeat finds no entry, since the stream check
/// answers it first. A call's take through E4's stream check is stage D's.
pub(super) fn asks(b: &mut Bench) -> Result<(), String> {
    let asks = [
        set("arow", &[], obj(&[]), 1),
        set("brow", &[], Value::Int(2), 2),
        set("arow", &["f"], Value::Int(3), 3),
        set("brow", &[], Value::Int(2), 2).copy(1),
        set("crow", &[], Value::Int(9), 9).before(8),
        set("brow", &[], Value::Int(4), 4).guard(1),
        remove("drow", &[], 4),
    ];
    judge(b, &asks);
    let v = version;
    let want_v = [
        Verdict::Taken(v(1)),
        Verdict::Taken(v(2)),
        Verdict::Taken(v(3)),
        Verdict::Repeat,
        Verdict::Gap,
        Verdict::Conflict(v(2)),
        Verdict::Nothing(Version::ZERO),
    ];
    want_judged(b, &want_v, &[(9, 0, GAP, None, None, false)], "the step")?;
    let w = [done(1, 0, 1), done(2, 0, 2), done(3, 0, 3), done(2, 1, 2), (4, 0, CONFLICT, None, Some(2), false)];
    want_waiting(b, &[w.as_slice(), &[done(4, 0, 0)]].concat(), "the step")?;
    want(records(b) == 4, "the three takes and the remove of nothing are the open batch's records")?;
    let t = b.g.tally();
    let probes = (t.index_finds, t.stream_finds);
    want(probes == (7, 7), &format!("one probe of each table for each ask: {probes:?}"))?;
    // The same asks, one a step.
    let mut one = Bench::new();
    let mut at_once = Vec::new();
    for a in &asks {
        judge(&mut one, core::slice::from_ref(a));
        at_once.extend(now(&one));
    }
    want(at_once == now(b), "one a step, the same answers go at once")?;
    want(waiting(&one) == waiting(b), "one a step, the same answers wait")?;
    want(one.g.open() == b.g.open(), "one a step, the open batch holds the same bytes")?;
    let mut ends = [Vec::new(), Vec::new()];
    for (bench, end) in [&*b, &one].into_iter().zip(&mut ends) {
        bench.g.log_end(&bench.chunks, &mut |e| end.push(format!("{e:?}")));
    }
    want(ends[0] == ends[1], "one a step, the same log end")
}

/// E4, the judge, one write at a time, at the log end, in
/// `writer-judging.7`'s order: a repeat at or below the mark answered from
/// its kept answer once that has committed; `gap` at once; a stale guard
/// refused `conflict` with the row's version, a first send's resting with
/// no record and a resend's logged; a field write to a row not there
/// refused `absent-row`; a remove of nothing logged with the row's
/// version; a take, its record in the open batch, its facts at the log end
/// (a new key's in the overlay), its answer kept and waiting. A floor
/// drops kept answers, and a repeat of one dropped is `skipped`. Applied,
/// the records move each new key to its place and note each number; the
/// judge then reads the log end, not the applied state. Applied in part,
/// a place keeps a log end past its record, and a key leaving the overlay
/// takes the overlay's facts (2.6 of the kernel's design). Each batch is
/// sealed, appended, committed and applied the leader's way (E5 to E7),
/// and a commit sends every answer waiting on its batch. Since V5-50, a
/// field write below bytes by a name refused `bad-shape` as a final
/// refusal: a first send's resting with no record, a resend's logged, and
/// a late first copy given the kept refusal (`shape-rule.3`).
pub(super) fn judge_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    judge(b, &[set("x", &[], obj(&[]), 1)]);
    want_judged(b, &[Verdict::Taken(v(1))], &[], "a whole-row set of a new key")?;
    want_waiting(b, &[done(1, 0, 1)], "the take")?;
    want(end_row(b, "x") == Some((1, true, true)), "a new key's facts are in the overlay")?;
    want(end_mark(b) == Some(1) && records(b) == 1, "the take raised the mark and wrote a record")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 2)]);
    want_judged(b, &[Verdict::Taken(v(2))], &[], "a field write to the key in the overlay")?;
    want(end_row(b, "x") == Some((2, true, true)), "the field write moved the overlay's version")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 2).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy at the mark")?;
    want_waiting(b, &[done(2, 1, 2)], "a repeat waits on its kept answer in the open batch")?;
    judge(b, &[set("x", &[], obj(&[]), 5).before(4)]);
    want_judged(b, &[Verdict::Gap], &[(5, 0, GAP, None, None, false)], "a number before above the mark")?;
    want(records(b) == 2 && end_mark(b) == Some(2), "a gap changes nothing")?;
    let stale = set("x", &[], obj(&[]), 3).guard(1);
    judge(b, core::slice::from_ref(&stale));
    want_judged(b, &[Verdict::Conflict(v(2))], &[], "a stale guard, first sent")?;
    want_waiting(b, &[(3, 0, CONFLICT, None, Some(2), false)], "a first send's refusal rests on the open batch")?;
    want(records(b) == 2 && end_mark(b) == Some(2), "a first send's refusal logs nothing")?;
    judge(b, &[stale.clone().copy(1)]);
    want_judged(b, &[Verdict::Conflict(v(2))], &[], "the stale guard resent")?;
    want(records(b) == 3 && end_mark(b) == Some(3), "a resend's refusal is logged")?;
    judge(b, &[stale.copy(2)]);
    want_judged(b, &[Verdict::Repeat], &[], "the stale guard sent once more")?;
    want_waiting(b, &[(3, 2, CONFLICT, None, Some(2), false)], "it gets the kept refusal")?;
    judge(b, &[set("y", &["a"], Value::Int(1), 4)]);
    want_judged(b, &[Verdict::Refused(ABSENT_ROW)], &[], "a field write to a row not there")?;
    want(records(b) == 3 && end_row(b, "y").is_none(), "absent-row, first sent, logs nothing")?;
    judge(b, &[remove("z", &[], 4)]);
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a remove of a row never written")?;
    want_waiting(b, &[done(4, 0, 0)], "a remove of nothing is answered with the row's version")?;
    want(records(b) == 4 && end_row(b, "z").is_none(), "it logs a record and leaves no row")?;
    judge(b, &[remove("x", &[], 5)]);
    want_judged(b, &[Verdict::Taken(v(5))], &[], "a whole remove of the key in the overlay")?;
    want(end_row(b, "x") == Some((5, false, true)), "the key is gone at the log end")?;
    // The writer's floor drops the answers kept below it. Row w's key has
    // another slot than its partition's: its record goes in p's slot.
    judge(b, &[set("w", &[], Value::Int(1), 6).floor(2)]);
    want_judged(b, &[Verdict::Taken(v(6))], &[], "a write with floor 2, in partition p's slot")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 1).copy(1), set("x", &["a"], Value::Int(1), 2).copy(2)]);
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[], "two copies below the mark")?;
    let skipped = (1, 1, 0, None, None, true);
    want_waiting(b, &[skipped, done(2, 2, 2)], "1 was dropped by the floor and is skipped; 2 is kept")?;
    // Applied: each key leaves the overlay for a place, and each number is
    // noted in the applied stream table.
    let before = waiting(b);
    let (sent, _) = seal_through(b, 1, 1, 4);
    want(sent == before, &format!("the commit sent every answer waiting, in the order judged: {sent:?}"))?;
    want(waiting(b).is_empty(), "no answer waits once its batch has committed")?;
    want_rows(b, &[("w", 6, Value::Int(1))], "applied, x was removed and w is there")?;
    want(end_row(b, "x") == Some((5, false, false)), "x has a place, removed")?;
    want(end_row(b, "w") == Some((6, true, false)), "w has a place")?;
    let mut table = Vec::new();
    b.g.table(&mut |t| table.push(t));
    let ps = p_slot();
    let seqs: Vec<u64> = table
        .iter()
        .filter_map(|t| match t {
            TableItem::Seq { slot, seq } if *slot == ps => Some(*seq),
            _ => None,
        })
        .collect();
    want(seqs == [6], &format!("p's slot applied sequence 6: {seqs:?}"))?;
    let mark = table.iter().find_map(|t| match t {
        TableItem::Mark { slot, stream: 1, mark } if *slot == ps => Some(*mark),
        _ => None,
    });
    want(mark == Some(6), &format!("the applied mark is the last number: {mark:?}"))?;
    let kept: Vec<(u64, u64)> = table
        .iter()
        .filter_map(|t| match t {
            TableItem::Kept { number, index, .. } => Some((*number, *index)),
            _ => None,
        })
        .collect();
    want(kept == [(2, 1), (3, 1), (4, 1), (5, 1), (6, 1)], &format!("kept from the floor, in entry 1: {kept:?}"))?;
    want(table.last() == Some(&TableItem::Time(4)), "the batch's writer time is applied")?;
    // The judge reads the log end: w's version there moves past its
    // applied one.
    judge(b, &[set("w", &[], Value::Int(2), 7).guard(6)]);
    want_judged(b, &[Verdict::Taken(v(7))], &[], "a write guarded by w's version")?;
    let entry2 = seal_open(b, 5);
    b.step(Input::Appended { index: 2, term: 1 });
    judge(b, &[set("w", &[], Value::Int(3), 8).guard(7)]);
    want_judged(b, &[Verdict::Taken(v(8))], &[], "a write guarded by w's log-end version, not its applied one")?;
    judge(b, &[remove("w", &[], 9), remove("w", &[], 10)]);
    let nothing = Verdict::Nothing(v(9));
    want_judged(b, &[Verdict::Taken(v(9)), nothing], &[], "a remove, then a remove of the row gone at the log end")?;
    // Part of what was judged applied: a place keeps a log end past its
    // record, and a key leaving the overlay takes the overlay's facts.
    b.step(Input::Committed { index: 2 });
    apply(b, 2, 1, &entry2);
    want(end_row(b, "w") == Some((9, false, false)), "w's record 7 applied alone: w stays gone at the log end")?;
    judge(b, &[remove("w", &[], 11)]);
    want_judged(b, &[Verdict::Nothing(v(9))], &[], "a remove of w after its record 7 applied")?;
    judge(b, &[set("n", &[], obj(&[]), 12)]);
    let entry3 = seal_open(b, 6);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("n", &["a"], Value::Int(1), 13)]);
    b.step(Input::Committed { index: 3 });
    apply(b, 3, 1, &entry3);
    want(
        end_row(b, "n") == Some((13, true, false)),
        "n's whole set applied alone: its place holds the field write's version",
    )?;
    judge(b, &[set("n", &["a"], Value::Int(2), 14).guard(13)]);
    want_judged(b, &[Verdict::Taken(v(14))], &[], "a write guarded by n's log-end version")?;
    // A field write below bytes by a name that is not an index or `length`
    // (`shape-rule.3`, V5-50): refused `bad-shape`, a final refusal. A
    // first send's logs nothing and rests on the open batch; a resend's is
    // logged and raises the mark, so a late first copy is a repeat that
    // gets the kept refusal.
    let bytes = Value::Object(vec![(String::from("b"), Value::Bytes(vec![1, 2]))]);
    judge(b, &[set("q", &[], bytes, 15)]);
    want_judged(b, &[Verdict::Taken(v(15))], &[], "a row holding bytes")?;
    let below = set("q", &["b", "c"], Value::Int(1), 16);
    let held = records(b);
    judge(b, core::slice::from_ref(&below));
    want_judged(b, &[Verdict::Refused(BAD_SHAPE)], &[], "a field write below bytes, first sent")?;
    want(records(b) == held && end_mark(b) == Some(15), "a first send's bad-shape logs nothing")?;
    want_waiting(b, &[(16, 0, BAD_SHAPE, None, None, false)], "it rests on the open batch")?;
    judge(b, &[below.clone().copy(1)]);
    want_judged(b, &[Verdict::Refused(BAD_SHAPE)], &[], "the write below bytes resent")?;
    want(records(b) == held + 1 && end_mark(b) == Some(16), "a resend's bad-shape is logged")?;
    judge(b, &[below.copy(0)]);
    want_judged(b, &[Verdict::Repeat], &[], "the late first copy")?;
    want_waiting(b, &[(16, 0, BAD_SHAPE, None, None, false)], "it gets the kept refusal")?;
    shape_rows(b)
}

/// E4's rows of `shape-rule.2` (V5-59; the kernel's design 2.5 and 4.1):
/// on a row holding an array, a text and null, applied, a field write
/// below the text or null, or on the array by a name or an index past its
/// end, is refused `bad-shape`; a step `__proto__` `bad-key`; a remove of
/// the array's own item `sparse-hole`; an index inside the array and an
/// append at its length are taken. Then that append is sealed and
/// appended but not applied, and the judge reads it through the door: a
/// write at the index past the new end is refused, one at the new length
/// taken.
fn shape_rows(b: &mut Bench) -> Result<(), String> {
    let v = version;
    let refused = |b: &Bench, code: u8, what: &str| want(verdicts(b) == [Verdict::Refused(code)], what);
    let array = Value::Array(vec![Value::Int(1), Value::Int(2)]);
    let row = Value::Object(vec![
        (String::from("a"), array),
        (String::from("t"), Value::Text(String::from("ab"))),
        (String::from("n"), Value::Null),
    ]);
    judge(b, &[set("s", &[], row, 17)]);
    want_judged(b, &[Verdict::Taken(v(17))], &[], "a row holding an array, a text and null")?;
    seal_through(b, 4, 1, 7);
    let one = || Value::Int(1);
    // A first send's refusal leaves the mark where it was, so each is
    // numbered right after the last take.
    judge(b, &[set("s", &["t", "x"], one(), 18).before(17)]);
    refused(b, BAD_SHAPE, "a field write below a text")?;
    judge(b, &[set("s", &["n", "x"], one(), 19).before(17)]);
    refused(b, BAD_SHAPE, "a field write below null")?;
    judge(b, &[set("s", &["a", "x"], one(), 20).before(17)]);
    refused(b, BAD_SHAPE, "a field write on an array by a name")?;
    judge(b, &[set("s", &["a", "5"], one(), 21).before(17)]);
    refused(b, BAD_SHAPE, "a field write on an array past its end")?;
    judge(b, &[set("s", &["__proto__"], one(), 22).before(17)]);
    refused(b, BAD_KEY, "a step __proto__")?;
    judge(b, &[remove("s", &["a", "0"], 23).before(17)]);
    refused(b, SPARSE_HOLE, "a remove of an array's own item")?;
    want(records(b) == 0, "a first send's refusal logs nothing")?;
    judge(b, &[set("s", &["a", "0"], one(), 24).before(17)]);
    want_judged(b, &[Verdict::Taken(v(18))], &[], "an index inside the array")?;
    judge(b, &[set("s", &["a", "2"], one(), 25)]);
    want_judged(b, &[Verdict::Taken(v(19))], &[], "an append at the array's length")?;
    // Sealed and appended, not applied: the judge reads it through the
    // door, where the array is three items long.
    seal_open(b, 8);
    b.step(Input::Appended { index: 5, term: 1 });
    judge(b, &[set("s", &["a", "4"], one(), 26)]);
    refused(b, BAD_SHAPE, "past the end the held append left")?;
    judge(b, &[set("s", &["a", "3"], one(), 27).before(25)]);
    want_judged(b, &[Verdict::Taken(v(20))], &[], "an append at the length the held append left")
}

/// E5, the seal and the batch's place in the log. A seal of no record
/// gives no batch. A seal fills the head: the resource and group, the term
/// the copy leads in, the offset of its first record, the writer time,
/// never back (`writer-time.3`), and the count; then the checksum
/// (`batch-checksum.1`). The batch holds the judge's records as it wrote
/// them, each with its slot's sequence (`slot-sequence.1`) and its
/// writer's numbers (`stream-numbers.5`), and the next batch starts where
/// it ends. A kept answer names its batch until the batch has a place in
/// the log, then the entry's index (2.6 of the kernel's design).
pub(super) fn seal_table(b: &mut Bench) -> Result<(), String> {
    b.step(Input::Seal { clock: 9 });
    want(b.fx.batch.is_empty(), "a seal of no record gives no batch")?;
    gain(b, 2);
    judge(b, &[set("x", &[], obj(&[]), 1), set("x", &["a"], Value::Int(1), 2).floor(1), remove("z", &[], 3)]);
    let written = b.g.open().0.to_vec();
    want(records(b) == 3, "the judge wrote three records")?;
    want(kept_index(b, 1) == Some(0), "a kept answer in the open batch names no index")?;
    let data = seal_open(b, 1_000);
    want(records(b) == 0, "the seal empties the open batch")?;
    let mut keys = Keys::new();
    let read = wire::batch::read(&data, &mut keys).map_err(|why| format!("the sealed batch does not read: {why:?}"))?;
    let h = read.head();
    let head = (h.resource, h.group, h.term, h.base, h.time, read.count());
    let what = format!("the head names the group, term 2, offset 1, the clock and three records: {head:?}");
    want(head == (RESOURCE, 0, 2, 1, 1_000, 3), &what)?;
    want(read.records_bytes() == written.as_slice(), "the batch holds the judge's records as it wrote them")?;
    let numbers: Vec<(u64, u64, u64)> = read
        .records()
        .map(|r| match r.body {
            Body::Change { numbers: n, .. } | Body::Outcome { numbers: n, .. } | Body::Mark { numbers: n, .. } => {
                (r.seq, n.number, n.floor)
            }
            Body::Skipped { .. } => (r.seq, 0, 0),
        })
        .collect();
    let what = format!("each record has its slot's sequence and its writer's numbers: {numbers:?}");
    want(numbers == [(1, 1, 0), (2, 2, 1), (3, 3, 0)], &what)?;
    want(kept_index(b, 1) == Some(0), "sealed, a kept answer names no index until its batch has a place")?;
    b.step(Input::Appended { index: 4, term: 2 });
    want(kept_index(b, 1) == Some(4), "appended, a kept answer names its entry's index")?;
    // The clock goes back; writer time does not.
    judge(b, &[set("y", &[], Value::Int(1), 4)]);
    let data = seal_open(b, 5);
    let read = wire::batch::read(&data, &mut keys).map_err(|why| format!("the next batch does not read: {why:?}"))?;
    let (base, time) = (read.head().base, read.head().time);
    let what = format!("the next batch starts at offset 4 and keeps writer time 1000: {base}, {time}");
    want((base, time) == (4, 1_000), &what)?;
    want(end_time(b) == Some(1_000), "writer time at the log end is the batch's")?;
    want(b.g.applied() == 0 && applied_mark(b).is_none(), "nothing is applied before a commit")
}

/// E5, a dropped proposal (`writer-judging.11`): Raft dropped the newest
/// batch sealed. Each answer resting on it or on the open batch goes now,
/// in the order judged: `moved` naming the transfer's target, or
/// `no-leader` naming none when there is none. The answers on an entry
/// already appended wait on. The log end is built again without the
/// batch dropped, as a gain with the same tail builds it, so the judge
/// takes the resent writes again and the next batch starts where the
/// dropped one did. The leader's own batches of its term still apply from
/// its tail rows.
pub(super) fn drop_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    apply(b, 1, 1, &[]);
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2)]);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    judge(
        b,
        &[set("x", &["a"], Value::Int(5), 3), set("w", &[], obj(&[]), 4), set("y", &[], Value::Int(3), 5).guard(9)],
    );
    let what = "two takes, then a first send's refusal resting on the open batch";
    want_judged(b, &[Verdict::Taken(v(3)), Verdict::Taken(v(4)), Verdict::Conflict(v(2))], &[], what)?;
    let _ = seal_open(b, 4);
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let moved = |n| (n, 0, MOVED, None, None, false);
    let got = now(b);
    want(got == [moved(3), moved(4), moved(5)], &format!("the dropped batch's answers go `moved`: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server == Some(2)), "each `moved` names the transfer's target")?;
    want(waiting(b) == [done(1, 0, 1), done(2, 0, 2)], "the answers on entry 2 wait on")?;
    // A copy that gains with entry 2 in its tail builds the same log end.
    let mut g = Bench::new();
    apply(&mut g, 1, 1, &[]);
    gain_on(&mut g, 1, &[(2, 1, &e2)]);
    want(ends(b) == ends(&g), &format!("the log end built again: {:?}, a gain's {:?}", ends(b), ends(&g)))?;
    // The writer sends its writes again; they are taken again, at the same
    // versions, and the next batch starts where the dropped one did.
    let again = [set("x", &["a"], Value::Int(5), 3), set("w", &[], obj(&[]), 4)];
    judge(b, &again);
    judge(&mut g, &again);
    want_judged(b, &[Verdict::Taken(v(3)), Verdict::Taken(v(4))], &[], "the writes sent again")?;
    let e3 = seal_open(b, 5);
    let (mine, theirs) = (sealed_parts(&e3, "the next batch")?, sealed_parts(&seal_open(&mut g, 5), "a gain's batch")?);
    want(mine.0 == 3 && mine == theirs, &format!("the next batch starts at offset 3, as a gain's does: {mine:?}"))?;
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now(b);
    let all = [done(1, 0, 1), done(2, 0, 2), done(3, 0, 3), done(4, 0, 4)];
    want(got == all, &format!("the commit sends them: {got:?}"))?;
    apply(b, 2, 1, &e2);
    apply(b, 3, 1, &e3);
    want_rows(b, &[("x", 3, obj(&[("a", 5)])), ("y", 2, Value::Int(2)), ("w", 4, obj(&[]))], "applied")?;
    let parts = b.g.tally().from_parts;
    want(parts == 2, &format!("entries 2 and 3 are the leader's own, applied from tail rows: {parts}"))?;
    // With no leader known, a dropped batch's answers go `no-leader`.
    judge(b, &[set("q", &[], Value::Int(1), 5)]);
    let _ = seal_open(b, 6);
    b.step(Input::Dropped { target: None, tail: &[] });
    let got = now(b);
    want(got == [(5, 0, NO_LEADER, None, None, false)], &format!("with no target, `no-leader`: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`no-leader` names no server")
}

/// E6, the commit: an answer waits until the entry that holds its record
/// commits, then goes, in the order judged: a take's and a remove of
/// nothing's (`writer-judging.10`), a resend's logged refusal's
/// (`writer-judging.2`), and each answer that rests on the batch with no
/// record of its own. A commit below the entry sends nothing. A first
/// send's refusal rests on the open batch if it holds records, else on the
/// newest batch not yet committed, else it goes at once (2.5 of the
/// kernel's design). A repeat waits for the commit of the answer it was
/// kept for, and once that has committed goes at once
/// (`stream-numbers.8`).
pub(super) fn commit_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    judge(b, &[set("x", &[], obj(&[]), 1)]);
    want_judged(b, &[Verdict::Taken(v(1))], &[], "a take waits for its commit")?;
    judge(b, &[set("x", &[], obj(&[]), 1).copy(2)]);
    want_judged(b, &[Verdict::Repeat], &[], "a repeat waits for the commit of its kept answer")?;
    judge(b, &[set("x", &[], obj(&[]), 2).guard(5).copy(1)]);
    want_judged(b, &[Verdict::Conflict(v(1))], &[], "a resend's logged refusal waits for its commit")?;
    judge(b, &[remove("z", &[], 3)]);
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a remove of nothing waits for its commit")?;
    let _ = seal_open(b, 1);
    b.step(Input::Appended { index: 2, term: 1 });
    // The open batch is empty, and batch 0 has not committed: a first
    // send's refusal rests on batch 0.
    judge(b, &[set("x", &[], obj(&[]), 4).guard(9)]);
    want_judged(b, &[Verdict::Conflict(v(1))], &[], "a first send's refusal rests on the newest batch")?;
    // Batch 1: a take, and a first send's refusal resting on it while open.
    // A first send's refusal leaves the mark where it was, so the number
    // after it comes right after the mark.
    judge(b, &[set("y", &[], Value::Int(1), 5).before(3), set("y", &[], Value::Int(2), 6).guard(9)]);
    want_judged(b, &[Verdict::Taken(v(4)), Verdict::Conflict(v(4))], &[], "a take, then a refusal on the open batch")?;
    let _ = seal_open(b, 2);
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 1 });
    want(now(b).is_empty(), "a commit below the batch's entry sends nothing")?;
    b.step(Input::Committed { index: 2 });
    let refused = |n, copy, at| (n, copy, CONFLICT, None, Some(at), false);
    let first = [done(1, 0, 1), done(1, 2, 1), refused(2, 1, 1), done(3, 0, 0), refused(4, 0, 1)];
    let got = now(b);
    want(got == first, &format!("entry 2's commit sends batch 0's answers in the order judged: {got:?}"))?;
    want(waiting(b) == [done(5, 0, 4), refused(6, 0, 4)], "batch 1's answers wait")?;
    want(kept_index(b, 1) == Some(2) && kept_index(b, 5) == Some(3), "each kept answer names its entry")?;
    b.step(Input::Committed { index: 3 });
    let got = now(b);
    want(got == [done(5, 0, 4), refused(6, 0, 4)], &format!("entry 3's commit sends batch 1's: {got:?}"))?;
    want(waiting(b).is_empty(), "nothing waits once every batch has committed")?;
    judge(b, &[set("y", &[], Value::Int(3), 7).before(5).guard(9)]);
    let what = "every batch committed and the open batch empty, a first send's refusal goes at once";
    want_judged(b, &[Verdict::Conflict(v(4))], &[refused(7, 0, 4)], what)?;
    judge(b, &[set("x", &[], obj(&[]), 1).copy(3)]);
    want_judged(b, &[Verdict::Repeat], &[done(1, 3, 1)], "a repeat of an answer kept on a committed entry goes at once")
}

/// E7 from the log's bytes: a new key takes a place at its first
/// whole-row set, and a later whole-row set finds that place through the
/// key index (`row-store.1`); a field write and a field remove apply to
/// the row's bytes (`fold-all.1`); the version moves even when the value
/// does not (`row-version.1`); and each record that moved a version makes
/// a notice. A record on a row that is not there changes nothing, and nor
/// does a refused edit; a removed row's place keeps its remove's version.
/// A long row takes a write in place and one of another length. As a
/// follower, each place's log end stays its applied state.
pub(super) fn apply_bytes(b: &mut Bench) -> Result<(), String> {
    let one = obj(&[("a", 1)]);
    let recs = [Rec::Set("x", &[], one), Rec::Set("x", &["a"], Value::Int(2)), Rec::Set("x", &["a"], Value::Int(2))];
    apply(b, 1, 1, &batch(1, 1, &recs));
    want(b.g.applied() == 1, "entry 1 is applied")?;
    want(b.fx.made == 3, &format!("each of entry 1's three records made a notice, not {}", b.fx.made))?;
    let what = "after entry 1, the field write is in the row, and its version moved at the write of the same value";
    want_rows(b, &[("x", 3, obj(&[("a", 2)]))], what)?;
    want_end_applied(b, "after entry 1")?;
    let recs = [Rec::Set("x", &[], obj(&[("a", 3), ("b", 4)])), Rec::Remove("x", &["b"]), Rec::Remove("y", &[])];
    apply(b, 2, 1, &batch(1, 4, &recs));
    want(b.fx.made == 2, &format!("entry 2's set and field remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 2, the second set found the row's place, the field remove applied, and the remove of a row not there changed nothing";
    want_rows(b, &[("x", 5, obj(&[("a", 3)]))], what)?;
    want_end_applied(b, "after entry 2")?;
    // A long row: a leaf written in place, one of another length, and a
    // refused edit, which makes no notice and keeps the version.
    let recs = [
        Rec::Set("x", &[], wide(Value::Int(1), Value::Int(2))),
        Rec::Set("x", &["a"], Value::Int(9)),
        Rec::Set("x", &["b"], Value::Text(String::from("longer"))),
        Rec::Set("x", &["toString"], Value::Int(1)),
    ];
    apply(b, 3, 1, &batch(1, 7, &recs));
    want(
        b.fx.made == 3,
        &format!("entry 3's two writes and set made a notice each, the refused edit none, not {}", b.fx.made),
    )?;
    let after = wide(Value::Int(9), Value::Text(String::from("longer")));
    want_rows(
        b,
        &[("x", 9, after)],
        "after entry 3, the long row took both writes and kept its version at the refused edit",
    )?;
    let p = b.chunks.place(0);
    want(!p.is_inline() && p.value_len() > 88, "the long row's value is held past its place")?;
    want_end_applied(b, "after entry 3")?;
    // A whole remove, then records on the row not there.
    let recs = [Rec::Remove("x", &[]), Rec::Remove("x", &[]), Rec::Set("x", &["a"], Value::Int(1))];
    apply(b, 4, 1, &batch(1, 11, &recs));
    want(b.fx.made == 1, &format!("entry 4's first remove made a notice, the rest none, not {}", b.fx.made))?;
    want_rows(b, &[], "after entry 4, the row is gone")?;
    let p = b.chunks.place(0);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (11, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
}

/// A row past a place's 88 bytes: `a` and `b`, then 24 int fields more.
pub(super) fn wide(a: Value, b: Value) -> Value {
    let mut fields = vec![(String::from("a"), a), (String::from("b"), b)];
    fields.extend((0..24).map(|k| (format!("f{k}"), Value::Int(k))));
    Value::Object(fields)
}

/// E7 from the judge's tail rows: the leader applies its own entry from
/// what its judge kept, with no hash and no parse (`row-store.2`), only
/// when the entry is the one it appended in the term it leads in
/// (`row-store.9`), and makes the rows, versions, notices and tables a
/// follower makes from the entry's bytes. Each record's number is noted in
/// the applied table (`stream-numbers.5`). A key judged with no place
/// leaves the overlay for one at its first whole-row set applied, taking
/// the overlay's log-end facts, even when the judge took a later field
/// write of it. An entry of another term at the index the leader appended
/// applies from its own bytes.
pub(super) fn apply_rows(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(
        b,
        &[
            set("x", &[], obj(&[("a", 1)]), 1),
            set("x", &["a"], Value::Int(2), 2),
            set("y", &[], Value::Int(1), 3),
            remove("y", &[], 4),
            set("x", &["b"], Value::Int(3), 5),
            remove("z", &[], 6),
        ],
    );
    let (_, data) = seal_through(b, 2, 1, 7);
    apply(&mut f, 2, 1, &data);
    let (mine, theirs) = (b.g.tally().from_parts, f.g.tally().from_parts);
    want(
        (mine, theirs) == (1, 0),
        &format!("the leader applied from its tail rows, the follower from bytes: {mine}, {theirs}"),
    )?;
    want(b.fx.made == 5 && f.fx.made == 5, "each record that moved a version made a notice, on both")?;
    want(rows_of(b) == rows_of(&f), "the leader's rows are the follower's")?;
    want(table_of(b) == table_of(&f), "the leader's applied tables are the follower's")?;
    want(b.g.window() == f.g.window(), "the leader's notices are the follower's")?;
    want(applied_mark(b) == Some(6), "the applied mark is the last number")?;
    want_rows(b, &[("x", 5, obj(&[("a", 2), ("b", 3)]))], "x took its field writes; y was set and removed")?;
    // A key's first whole set applied while the judge has taken a later
    // field write of it.
    judge(b, &[set("k", &[], obj(&[]), 7)]);
    let entry3 = seal_open(b, 8);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("k", &["a"], Value::Int(1), 8)]);
    b.step(Input::Committed { index: 3 });
    apply(b, 3, 1, &entry3);
    apply(&mut f, 3, 1, &entry3);
    want(end_row(b, "k") == Some((8, true, false)), "k has a place, which holds its field write's log-end facts")?;
    want(rows_of(b) == rows_of(&f) && b.g.window() == f.g.window(), "entry 3 made the follower's rows and notices")?;
    // Entry 4 is another term's at the index the leader appended its batch
    // at: in a world the loss comes first (E9's table), here the door is
    // given it alone. The entry applies from its own bytes, not the tail rows.
    let _ = seal_open(b, 9);
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 4 });
    let theirs = batch(2, 8, &[Rec::Set("q", &[], Value::Int(5))]);
    apply(b, 4, 2, &theirs);
    let what = "entry 4, of term 2, applied from its bytes: q is there, and k's field write is not";
    want_rows(b, &[("x", 5, obj(&[("a", 2), ("b", 3)])), ("k", 7, obj(&[])), ("q", 8, Value::Int(5))], what)
}

/// E8, a gain: before any judgement the log end is built again from the
/// applied state and the log's tail (`writer-judging.5`). A follower that
/// gains with the old leader's last batch in its tail, and a new leader's
/// empty entry after it, holds the old leader's log end, judges the next
/// asks as the old leader does, and seals its first batch where the old
/// leader's next would start, with the same records. The folded entry
/// applies from its bytes, and the log end the new leader judged past it
/// holds through that apply: on a key with a place whose log end is its
/// record there, on one with a place written past its record, and on one
/// that moves from the overlay to its place; its own batch applies from
/// its tail rows.
pub(super) fn gain_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2), remove("z", &[], 3)]);
    let (_, e2) = seal_through(b, 2, 1, 4);
    apply(&mut f, 2, 1, &e2);
    let stale = set("y", &[], Value::Int(3), 7).guard(1);
    judge(
        b,
        &[
            set("x", &["a"], Value::Int(5), 4),
            set("w", &[], obj(&[]), 5),
            remove("y", &[], 6),
            stale.clone().copy(1),
            set("w", &["b"], Value::Int(1), 8).guard(9),
        ],
    );
    let e3 = seal_open(b, 6);
    b.step(Input::Appended { index: 3, term: 1 });
    gain_on(&mut f, 3, &[(3, 1, &e3), (4, 2, &[])]);
    want(ends(&f) == ends(b), &format!("the gain built the old leader's log end: {:?}, {:?}", ends(&f), ends(b)))?;
    want(f.g.applied() == 2 && rows_of(&f) == rows_of(b), "the gain applied nothing")?;
    // The same asks on both: a field write guarded by w's version at the
    // log end, a repeat of a number in entry 3, a gap, the stale write
    // sent once more, and a set of y, which has a place, past its remove
    // in entry 3. x's log end stays at its record there.
    let next = [
        set("w", &["b"], Value::Int(1), 8).guard(5),
        set("x", &["a"], Value::Int(5), 4).copy(2),
        set("q", &[], Value::Int(1), 11).before(10),
        stale.copy(2),
        set("y", &[], Value::Int(4), 9),
    ];
    judge(b, &next);
    let (vb, nb, wb) = (verdicts(b), now(b), waiting(b));
    judge(&mut f, &next);
    let what = format!("the new leader judges as the old one: {:?} {:?}, {vb:?} {nb:?}", verdicts(&f), now(&f));
    want(verdicts(&f) == vb && now(&f) == nb, &what)?;
    want(wb.ends_with(&waiting(&f)), &format!("the same answers wait: {:?}", waiting(&f)))?;
    want(vb.first() == Some(&Verdict::Taken(version(8))), "the guard read w's version at the log end")?;
    let old = sealed_parts(&seal_open(b, 7), "the old leader's batch")?;
    let fdata = seal_open(&mut f, 7);
    let new = sealed_parts(&fdata, "the new leader's batch")?;
    let what = format!("the first batch starts at offset 8, of term 3, with the same records: {new:?}, {old:?}");
    want(old.0 == 8 && (new.0, new.1, &new.2) == (old.0, 3, &old.2), &what)?;
    // The new leader appends its batch after its own empty entry; then the
    // old leader's entry commits and applies from its bytes, and the log
    // end holds: x's place keeps its record's facts, y's the set past
    // entry 3 gave, and w's new place the overlay's.
    f.step(Input::Appended { index: 5, term: 3 });
    let before = facts(&f);
    f.step(Input::Committed { index: 3 });
    let sent = now(&f);
    let repeats = [done(4, 2, 4), (7, 2, CONFLICT, None, Some(6), false)];
    want(sent == repeats, &format!("entry 3's commit sends the repeats of its records' answers: {sent:?}"))?;
    apply(&mut f, 3, 1, &e3);
    want(f.g.tally().from_parts == 0, "the old leader's entry applies from its bytes")?;
    want(facts(&f) == before, &format!("the log end holds through the apply: {:?}, {before:?}", facts(&f)))?;
    let mut y = Vec::new();
    f.g.log_end(&f.chunks, &mut |e| {
        if let EndItem::Row { key: k, version: v, here, overlay } = e {
            if k == key("y").as_slice() {
                y.push((v, here, overlay));
            }
        }
    });
    want(y == [(version(9), true, false)], &format!("y's place keeps its log end past entry 3's record: {y:?}"))?;
    let mut g = Bench::new();
    for (i, t, d) in [(1, 1, &[][..]), (2, 1, &e2), (3, 1, &e3)] {
        apply(&mut g, i, t, d);
    }
    want(rows_of(&f) == rows_of(&g) && table_of(&f) == table_of(&g), "the apply made a follower's rows and tables")?;
    apply(&mut f, 4, 2, &[]);
    f.step(Input::Committed { index: 5 });
    let sent = now(&f);
    let what = format!("entry 5's commit sends its two takes' answers: {sent:?}");
    want(sent == [done(8, 0, 8), done(9, 0, 9)] && waiting(&f).is_empty(), &what)?;
    apply(&mut f, 5, 3, &fdata);
    want(f.g.tally().from_parts == 1, "the new leader's own batch applies from its tail rows")
}

/// E9, a loss: every answer waiting goes now, `unknown`, in the order
/// judged (`writer-judging.3`); the log end goes back to the applied state
/// (`writer-judging.5`), at a cost of at most one place, one stream and
/// one slot a tail row, counted wherever each is read or written (PK7);
/// nothing waits and the open batch is empty. Rows judged in the term
/// lost never apply in another (`row-store.9`): another leader's entry at
/// the index the copy appended applies from its own bytes, as on a
/// follower. The copy then gains again as a follower does.
pub(super) fn loss_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2)]);
    let (_, e2) = seal_through(b, 2, 1, 3);
    apply(&mut f, 2, 1, &e2);
    // Entry 3 holds a field write and a resend's logged refusal, and a
    // first send's refusal rests on it; the open batch holds a take and a
    // remove of nothing.
    let stale = set("y", &[], Value::Int(3), 4).guard(1);
    judge(b, &[set("x", &["a"], Value::Int(5), 3), stale.copy(1), set("y", &[], Value::Int(3), 5).guard(1)]);
    let _ = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("w", &[], obj(&[]), 6).before(4), remove("z", &[], 7)]);
    let before = waiting(b);
    want(before.len() == 5 && records(b) == 2, &format!("five answers wait: {before:?}"))?;
    let was = reached(b);
    b.step(Input::Lost);
    let now_reached = reached(b);
    let unknown: Vec<Said> = before.iter().map(|w| (w.0, w.1, UNKNOWN, None, None, false)).collect();
    let got = now(b);
    want(got == unknown, &format!("each answer waiting goes `unknown`, in the order judged: {got:?}"))?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    want_end_is_applied(b, "after the loss")?;
    // The places are counted inside the only two ways to a place, to read
    // it and to write it, and the streams and slots inside their tables,
    // so a walk of every place, stream or slot made beside the reset
    // shows, wherever it is made, whether it reads each one or writes it:
    // of the four tail rows, the field write's is on x's place and the
    // resend's logged refusal's on y's; w's is in the overlay, and the
    // remove of nothing names none; each row puts back its stream and its
    // slot. The views read above read every place, so the counts are taken
    // right after the loss.
    let reset: Vec<u64> = (0..5).map(|i| now_reached[i] - was[i]).collect();
    let what = format!(
        "the reset walked the four tail rows, read no place, wrote x's and y's, and put back the stream and the \
         slot of each row: {reset:?}"
    );
    want(reset == [4, 0, 2, 4, 4], &what)?;
    // Another leader, of term 2, wrote entry 3: it applies from its bytes.
    let theirs = batch(2, 3, &[Rec::Set("q", &[], Value::Int(5))]);
    b.step(Input::Cut { from: 3 });
    for g in [&mut *b, &mut f] {
        g.step(Input::Committed { index: 3 });
        apply(g, 3, 2, &theirs);
    }
    let what = "entry 3 of term 2 applied from its bytes: q is there, and x's field write is not";
    want_rows(b, &[("x", 1, obj(&[("a", 1)])), ("y", 2, Value::Int(2)), ("q", 3, Value::Int(5))], what)?;
    want(rows_of(b) == rows_of(&f) && table_of(b) == table_of(&f), "the rows and tables are a follower's")?;
    // It gains again, as the follower does.
    gain(b, 3);
    gain(&mut f, 3);
    want(ends(b) == ends(&f), &format!("the gain again: {:?}, a follower's {:?}", ends(b), ends(&f)))?;
    let next = [set("q", &[], Value::Int(6), 4).guard(3), set("w", &["a"], Value::Int(1), 5)];
    judge(b, &next);
    let vb = verdicts(b);
    judge(&mut f, &next);
    want(vb == verdicts(&f) && b.g.open() == f.g.open(), "it judges as the follower does")?;
    want(
        vb == [Verdict::Taken(version(4)), Verdict::Refused(ABSENT_ROW)],
        &format!("q's guard holds; w is not there: {vb:?}"),
    )
}

/// E10, a cut: the log is cut from an index. No row, table or log-end
/// fact changes, on a follower or on a copy whose own entry was cut after
/// its loss, and the entry written at that index next applies from its
/// bytes.
pub(super) fn cut_table(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    apply(b, 2, 1, &batch(1, 1, &[Rec::Set("x", &[], obj(&[]))]));
    let seen = (rows_of(b), table_of(b), ends(b), b.g.applied());
    b.step(Input::Cut { from: 3 });
    want((rows_of(b), table_of(b), ends(b), b.g.applied()) == seen, "a follower's cut changes nothing")?;
    apply(b, 3, 2, &batch(2, 2, &[Rec::Set("y", &[], Value::Int(1))]));
    want_rows(b, &[("x", 1, obj(&[])), ("y", 2, Value::Int(1))], "the entry at the cut index applied")?;
    // A copy that led, appended entry 2 and lost: its entry is cut, and the
    // new leader's entry 2 applies from its bytes.
    let mut l = Bench::new();
    gain(&mut l, 1);
    apply(&mut l, 1, 1, &[]);
    judge(&mut l, &[set("x", &[], Value::Int(1), 1)]);
    let _ = seal_open(&mut l, 1);
    l.step(Input::Appended { index: 2, term: 1 });
    l.step(Input::Lost);
    let seen = (rows_of(&l), table_of(&l), ends(&l), l.g.applied());
    l.step(Input::Cut { from: 2 });
    want((rows_of(&l), table_of(&l), ends(&l), l.g.applied()) == seen, "the cut of its own entry changes nothing")?;
    l.step(Input::Committed { index: 2 });
    apply(&mut l, 2, 2, &batch(2, 1, &[Rec::Set("y", &[], Value::Int(1))]));
    want_rows(&l, &[("y", 1, Value::Int(1))], "the new leader's entry 2 applied from its bytes")?;
    want(l.g.tally().from_parts == 0, "nothing applied from tail rows")
}

/// E11, a follower applies: E7 from the log's bytes, each entry once and
/// in order, across a new leader's own empty entry and a new term. An
/// outcome record takes an offset and changes no row, and so do a refused
/// edit and records on a removed row. Each place's log end stays its
/// applied state, the removed row's too.
pub(super) fn follower(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    want(b.g.applied() == 1 && b.fx.made == 0, "a new leader's empty entry is applied and makes no notice")?;
    let recs = [Rec::Set("x", &[], obj(&[])), Rec::Nothing("z"), Rec::Set("y", &[], Value::Int(7))];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want(b.fx.made == 2, &format!("entry 2's two sets made a notice each, not {}", b.fx.made))?;
    want_rows(b, &[("x", 1, obj(&[])), ("y", 3, Value::Int(7))], "after entry 2")?;
    want_end_applied(b, "after entry 2")?;
    let recs = [Rec::Set("x", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 3, 2, &batch(2, 4, &recs));
    want(b.g.applied() == 3, "entry 3 is applied")?;
    want(b.fx.made == 2, &format!("entry 3's field write and remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 3, of term 2, the field write is in the row and the removed row is gone";
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], what)?;
    want_end_applied(b, "after entry 3")?;
    // A refused edit, and records on the removed row: no notice, and each
    // row keeps its version.
    let recs = [Rec::Remove("x", &["toString"]), Rec::Set("y", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 4, 2, &batch(2, 6, &recs));
    want(b.fx.made == 0, &format!("entry 4 made no notice, not {}", b.fx.made))?;
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], "after entry 4, the refused edit kept the row and its version")?;
    let p = b.chunks.place(1);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (5, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
}

/// E12, a restart: memory goes. A new copy has counted nothing, applied
/// nothing and taken nothing; it has no row, applied or at the log end; its
/// slot sequences, stream table and writer time hold only zeros; and a read
/// finds nothing. The counts are read first, since the reads after them
/// reach every slot and are counted (PK7).
pub(super) fn new_copy(b: &mut Bench) -> Result<(), String> {
    want(b.g.tally() == kernel::Tally::default(), "a new copy has counted nothing")?;
    want(b.g.applied() == 0, "a new copy has applied nothing")?;
    want(b.g.taken() == 0, "a new copy has taken nothing")?;
    let mut rows = 0u32;
    b.g.rows(&b.chunks, &mut |_, _, _| rows += 1);
    b.g.read_pass(&b.chunks, &mut |_, _, _, _| rows += 1);
    want(rows == 0, "a new copy has no row")?;
    let mut table = Vec::new();
    b.g.table(&mut |t| table.push(t));
    let zero = |t: &TableItem| matches!(t, TableItem::Seq { seq: 0, .. } | TableItem::Time(0));
    want(table.iter().all(zero), &format!("a new copy's applied tables hold only zeros: {table:?}"))?;
    let mut end = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| {
        if !matches!(e, EndItem::Seq { seq: 0, .. } | EndItem::Time(0)) {
            end.push(format!("{e:?}"));
        }
    });
    want(end.is_empty(), &format!("a new copy's log end holds only zeros: {end:?}"))?;
    let mut out = Vec::new();
    want(b.g.read(&b.chunks, &[1, 1, 1, b'p'], &mut out).is_none(), "a new copy's read finds nothing")?;
    want(b.g.key_at(&b.chunks, 0, &mut out).is_none(), "a new copy has no row number 0")
}
