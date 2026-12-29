//! The tables of the deriver's design's kernel rows (its 5.4): a deriver's
//! marked writes and bare marks through the same door, `KM1` to `KM7`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::bench::{
    apply, done, end_mark, end_row, ends, gain, gain_on, judge, now, obj, p_slot, records, remove, rows_of, seal_open,
    seal_through, sealed_parts, set, steps, table_of, verdicts, version, waiting, want, want_judged, want_rows,
    want_waiting, Ask, Bench, Said,
};
use crate::words::SLOTS;
use kernel::judge::{ABSENT_ROW, CONFLICT, GAP, LEFT_OUT};
use kernel::{EndItem, Entry, Input, TableItem, Verdict};
use wire::ask::{begin_ask, put_ask_marked_write, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::Type;
use wire::record::{Body, HAS_MARK, KIND_OUTCOME, MARK_STREAM};
use wire::value::Value;
use wire::{Keys, Reader, Version};

/// A deriver reader's name part, bits 12 to 62 of its streams.
const NAME: u64 = 0x3_9cf6_1f15_2e4a;

/// The deriver reader's stream on source slot `source`.
const fn deriver(source: u64) -> u64 {
    MARK_STREAM | (NAME << 12) | source
}

/// A deriver's marked write of `value` to the whole row, numbered `number`
/// in [`deriver`]`(7)` right after `before`.
fn marked(row: &str, value: Value, number: u64, before: u64) -> Ask<'_> {
    Ask { stream: deriver(7), marked: true, before, ..set(row, &[], value, number) }
}

/// A deriver's bare mark to output slot `slot`, numbered `number` in
/// [`deriver`]`(7)` right after `before`.
fn bare(slot: u16, number: u64, before: u64) -> Ask<'static> {
    Ask { stream: deriver(7), bare: Some(slot), before, ..set("x", &[], Value::Null, number) }
}

/// The other of the tables' two slots from partition `p`'s: a bare mark's
/// output slot that no row here takes, so its sequence counts bare marks.
fn q_slot() -> u16 {
    u16::try_from(p_slot() ^ 1).unwrap_or_default()
}

/// Stream `stream`'s mark in `slot`, applied or at the log end: none while
/// that layer has not noted it.
fn mark_in(b: &Bench, slot: u32, stream: u64, applied: bool) -> Option<u64> {
    let mut found = None;
    let mut see = |s: u32, st: u64, mark: u64| {
        if (s, st) == (slot, stream) {
            found = Some(mark);
        }
    };
    if applied {
        b.g.table(&mut |t| {
            if let TableItem::Mark { slot: s, stream: st, mark } = t {
                see(s, st, mark);
            }
        });
    } else {
        b.g.log_end(&b.chunks, &mut |e| {
            if let EndItem::Mark { slot: s, stream: st, mark } = e {
                see(s, st, mark);
            }
        });
    }
    found
}

/// Slot `slot`'s sequence, applied or at the log end.
fn seq_in(b: &Bench, slot: u32, applied: bool) -> Option<u64> {
    let mut found = None;
    if applied {
        b.g.table(&mut |t| {
            if let TableItem::Seq { slot: s, seq } = t {
                if s == slot {
                    found = Some(seq);
                }
            }
        });
    } else {
        b.g.log_end(&b.chunks, &mut |e| {
            if let EndItem::Seq { slot: s, seq } = e {
                if s == slot {
                    found = Some(seq);
                }
            }
        });
    }
    found
}

/// One record of the open batch, as a table reads it: its kind byte, its
/// record kind, its stream and number, and a bare mark's slot.
type Put = (u8, u8, u64, u64, Option<u16>);

/// The open batch's records, each read strictly.
fn open_records(b: &Bench, what: &str) -> Result<Vec<Put>, String> {
    let (bytes, count) = b.g.open();
    let mut r = Reader::new(bytes);
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for _ in 0..count {
        let rec = r.record(&mut keys).map_err(|why| format!("{what}: a record does not read: {why:?}"))?;
        let mut head = Reader::new(rec.bytes);
        let _ = head.varint();
        let kind = head.u8().unwrap_or_default();
        let (numbers, slot) = match rec.body {
            Body::Change { numbers, .. } | Body::Outcome { numbers, .. } => (numbers, None),
            Body::Mark { numbers, slot } => (numbers, Some(slot)),
            // A system record (kind 4) names no stream: the first entry's
            // records sit in the home group's open batch (spec/HEAL.md 2.3).
            Body::Skipped { .. } => continue,
        };
        out.push((kind, (kind >> 2) & 0b111, numbers.stream, numbers.number, slot));
    }
    Ok(out)
}

/// The deriver's marks of name part `h`, as `marks` gives them: each
/// stream's slot, the stream and its mark.
fn marks(b: &Bench, h: u64) -> Vec<(u16, u64, u64)> {
    let mut out = Vec::new();
    b.g.marks(h, &mut |slot, stream, mark| out.push((slot, stream, mark)));
    out
}

/// A bare mark's answer: done, with no version.
fn mark_done(number: u64, copy: u64) -> Said {
    (number, copy, 0, None, None, false)
}

/// KM1 (the deriver's design, 5.4): a marked write above the mark is
/// judged as any write. Its record carries bit 6 and the reader's stream;
/// the mark rises at the log end, then at the apply, and a follower's
/// apply of the same bytes raises its own. A marked remove of a row not
/// there is logged as any remove of nothing (`judged-writes.4`), an
/// outcome record with bit 6 that raises the mark, done at the commit with
/// the row's version as it stands, and a copy after the commit gets that
/// answer at once.
pub(super) fn mark_write(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (p, n) = (p_slot(), 3 * 256);
    judge(b, &[marked("x", Value::Int(1), n, 0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a marked write is taken")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one change record, bit 6 set, the reader's stream and mark: {got:?}");
    want(got == [(HAS_MARK, 0, deriver(7), n, None)], &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n), "the mark at the log end")?;
    // A marked remove of a row never there: a record with no change.
    let n2 = 4 * 256;
    let nothing = Ask { stream: deriver(7), marked: true, before: n, ..remove("y", &[], n2) };
    judge(b, core::slice::from_ref(&nothing));
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a marked remove of a row not there")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("a second record, an outcome with bit 6, the reader's stream and number: {got:?}");
    let outcome = (HAS_MARK | (KIND_OUTCOME << 2), KIND_OUTCOME, deriver(7), n2, None);
    want(got.len() == 2 && got.get(1) == Some(&outcome), &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n2), "the remove raised the mark at the log end")?;
    want(end_row(b, "y").is_none(), "and made no row")?;
    let what = "both answers wait for the commit, the remove's with the version as it stands";
    want(waiting(b) == [done(n, 0, 1), done(n2, 0, 0)], what)?;
    want(mark_in(b, p, deriver(7), true).is_none(), "no applied mark before the apply")?;
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent == [done(n, 0, 1), done(n2, 0, 0)], &format!("the commit sends both done: {sent:?}"))?;
    want(mark_in(b, p, deriver(7), true) == Some(n2), "the applied mark after the apply")?;
    apply(&mut f, 2, 1, &data);
    want(mark_in(&f, p, deriver(7), true) == Some(n2), "a follower's applied mark from the same bytes")?;
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")?;
    judge(b, &[nothing.copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[done(n2, 1, 0)], "a copy after the commit gets its kept answer at once")?;
    want(records(b) == 0, "no record for a copy")
}

/// KM2: a copy of a marked write at or below the mark is a repeat, never
/// judged again: its kept answer, done with its record's version, or,
/// once the reader's floor passes it, `skipped`; no record either way.
pub(super) fn mark_repeat(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let (n1, n2, n3) = (3 * 256, 5 * 256, 7 * 256);
    judge(b, &[marked("x", Value::Int(1), n1, 0), marked("y", Value::Int(2), n2, n1)]);
    let (sent, _) = seal_through(b, 2, 1, 1);
    want(sent == [done(n1, 0, 1), done(n2, 0, 2)], &format!("both taken: {sent:?}"))?;
    judge(b, &[marked("y", Value::Int(2), n2, n1).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[done(n2, 1, 2)], "a copy at the mark gets its kept answer")?;
    judge(b, &[marked("z", Value::Int(3), n3, n2).floor(n2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "a write whose floor passes the first")?;
    judge(b, &[marked("x", Value::Int(1), n1, 0).copy(1)]);
    let skipped = (n1, 1, 0, None, None, true);
    want(verdicts(b) == [Verdict::Repeat], "a copy below the floor is a repeat")?;
    want_waiting(b, &[skipped], "below the floor its answer is `skipped`, resting on the open batch")?;
    want(records(b) == 1, "no record for a repeat")?;
    want(mark_in(b, p_slot(), deriver(7), false) == Some(n3), "the mark stays at the newest number")
}

/// KM3 (`srchi-marks.6`, by V5-49 item 5): a deriver's marked write
/// refused on the row is logged on its first send too, an outcome record
/// with bit 6 that raises the mark, so its answer waits for the commit; an
/// unmarked write's first-send refusal beside it is still left out. A copy
/// before the commit waits on the kept refusal, one after it gets the
/// refusal at once, and once the reader's floor passes it, `skipped`. A
/// follower's apply of the same bytes gives the leader's tables, and a
/// resend is logged as before.
pub(super) fn mark_refused(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let p = p_slot();
    let (n1, n2, n3, n4, n5) = (3 * 256, 4 * 256, 4 * 256 + 1, 5 * 256, 6 * 256);
    let refusal = HAS_MARK | (KIND_OUTCOME << 2);
    judge(b, &[marked("x", Value::Int(1), n1, 0)]);
    let (_, e2) = seal_through(b, 2, 1, 1);
    // A stale guard and a field write to a row not there, each first sent.
    let stale = marked("x", Value::Int(2), n2, n1).guard(0);
    let absent = Ask { path: &["a"], ..marked("y", Value::Int(3), n3, n2) };
    judge(b, core::slice::from_ref(&stale));
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "a marked write's stale guard, first sent")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one refusal record, bit 6 set, the reader's stream and number: {got:?}");
    want(got == [(refusal, KIND_OUTCOME, deriver(7), n2, None)], &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n2), "the refusal raised the mark at the log end")?;
    let conflict = |copy: u64| (n2, copy, CONFLICT, None, Some(1), false);
    want(waiting(b) == [conflict(0)], "its answer waits for its record's commit")?;
    judge(b, core::slice::from_ref(&absent));
    let what = "a marked field write to a row not there, first sent";
    want_judged(b, &[Verdict::Refused(ABSENT_ROW)], &[], what)?;
    let got = open_records(b, "the open batch")?;
    let what = format!("a second refusal record: {got:?}");
    want(got.get(1) == Some(&(refusal, KIND_OUTCOME, deriver(7), n3, None)), &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n3) && end_row(b, "y").is_none(), "the mark raised, no row")?;
    let absent_row = |copy: u64| (n3, copy, ABSENT_ROW, None, None, false);
    // An unmarked write's stale guard, first sent, is still left out.
    judge(b, &[set("x", &[], Value::Int(9), 1).guard(0)]);
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "an unmarked write's stale guard, first sent")?;
    want(records(b) == 2 && end_mark(b).is_none(), "it is left out of the log, with no mark on its stream")?;
    judge(b, &[stale.clone().copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the refused write before the commit")?;
    want(records(b) == 2, "a copy puts no record")?;
    let plain = (1, 0, CONFLICT, None, Some(1), false);
    let before = waiting(b);
    let what = format!("every answer waits, in the order judged: {before:?}");
    want(before == [conflict(0), absent_row(0), plain, conflict(1)], &what)?;
    let (sent, e3) = seal_through(b, 3, 1, 2);
    want(sent == before, &format!("the commit sends them in that order: {sent:?}"))?;
    want(mark_in(b, p, deriver(7), true) == Some(n3), "the applied mark is the second refusal's")?;
    let kept: Vec<(u64, u8, Option<u64>)> = table_of(b)
        .iter()
        .filter_map(|t| match t {
            TableItem::Kept { stream, number, code, current, .. } if *stream == deriver(7) => {
                Some((*number, *code, current.map(|v| v.seq())))
            }
            _ => None,
        })
        .collect();
    let what = format!("the applied kept answers: the write's, then both refusals: {kept:?}");
    want(kept == [(n1, 0, None), (n2, CONFLICT, Some(1)), (n3, ABSENT_ROW, None)], &what)?;
    want_rows(b, &[("x", 1, Value::Int(1))], "the refusals change no row")?;
    apply(&mut f, 2, 1, &e2);
    apply(&mut f, 3, 1, &e3);
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")?;
    // After the commit, a copy gets the kept refusal at once.
    judge(b, &[stale.clone().copy(2), absent.clone().copy(1)]);
    let what = "copies after the commit get the kept refusals at once";
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[conflict(2), absent_row(1)], what)?;
    want(records(b) == 0, "no record for a copy")?;
    judge(b, &[marked("z", Value::Int(4), n4, n3).floor(n3)]);
    want_judged(b, &[Verdict::Taken(version(4))], &[], "a write whose floor passes the first refusal")?;
    judge(b, &[stale.copy(3), absent.copy(2)]);
    let what = "below the floor the first is `skipped`; the second is still kept";
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[absent_row(2)], what)?;
    want_waiting(b, &[(n2, 3, 0, None, None, true)], "`skipped` rests on the open batch")?;
    // A resend whose first send never came is logged, as before.
    judge(b, &[marked("x", Value::Int(5), n5, n4).guard(0).copy(1)]);
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "a resend's stale guard")?;
    want(records(b) == 2 && mark_in(b, p, deriver(7), false) == Some(n5), "a resend's refusal is logged")?;
    want_waiting(b, &[(n5, 1, CONFLICT, None, Some(1), false)], "and its answer waits for the commit")
}

/// KM4: a bare mark (`srchi-marks.12`) is a record of its own, kind 2 with
/// bit 6, its slot and its numbers, and no key. A number before above its
/// mark is `gap`; a copy waits on its kept answer, done with no version,
/// and once the floor passes it is `skipped`. Its apply, from tail rows
/// or from bytes, raises its slot's sequence and its mark and makes no
/// notice. A slot the group does not have is left out, with no stream.
/// A bare mark takes its own slot's sequence, slot 1's as well as slot
/// 0's, and in a step among keyed writes it leaves each write its own key.
pub(super) fn mark_bare(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (q, n, n2) = (q_slot(), 3 * 256 + 255, 4 * 256 + 255);
    let qs = u32::from(q);
    judge(b, &[bare(q, n, 0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a bare mark is taken")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one record of kind 2, bit 6, its slot and numbers: {got:?}");
    want(got == [(HAS_MARK | (2 << 2), 2, deriver(7), n, Some(q))], &what)?;
    want(mark_in(b, qs, deriver(7), false) == Some(n), "its mark at the log end")?;
    want(seq_in(b, qs, false) == Some(1), "its slot's sequence at the log end")?;
    judge(b, &[bare(q, n2, n + 1)]);
    let what = "a number before above the mark";
    want_judged(b, &[Verdict::Gap], &[(n2, 0, GAP, None, None, false)], what)?;
    judge(b, &[bare(q, n, 0).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy before the commit waits")?;
    want(waiting(b) == [mark_done(n, 0), mark_done(n, 1)], "both wait on the record's commit")?;
    let notices = b.g.window().len();
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent == [mark_done(n, 0), mark_done(n, 1)], &format!("the commit sends both, done: {sent:?}"))?;
    want(b.fx.made == 0 && b.g.window().len() == notices, "no notice at its apply from tail rows")?;
    want(b.g.tally().from_parts == 1, "the leader's own entry applies from its tail rows")?;
    want(mark_in(b, qs, deriver(7), true) == Some(n), "its applied mark")?;
    want(seq_in(b, qs, true) == Some(1), "its slot's applied sequence")?;
    apply(&mut f, 2, 1, &data);
    want(f.fx.made == 0 && f.g.window().is_empty(), "no notice at its apply from bytes")?;
    want(mark_in(&f, qs, deriver(7), true) == Some(n), "a follower's applied mark")?;
    want(table_of(&f) == table_of(b), "the follower's tables are the leader's")?;
    judge(b, &[bare(q, n2, n).floor(n + 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "a bare mark whose floor passes the first")?;
    judge(b, &[bare(q, n, 0).copy(2)]);
    want_waiting(b, &[(n, 2, 0, None, None, true)], "a copy below the floor is `skipped`")?;
    let past = u16::try_from(SLOTS).unwrap_or(u16::MAX);
    judge(b, &[bare(past, 5 * 256 + 255, n2)]);
    let left = (5 * 256 + 255, 0, LEFT_OUT, None, None, false);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &[left], "a slot past the group's count is left out")?;
    let streams = marks(b, NAME);
    want(streams.iter().all(|m| m.0 != past), &format!("no stream made for it: {streams:?}"))?;
    want(records(b) == 1, "one record open: the second bare mark")?;
    // A bare mark to slot 1, after a plain write there, takes slot 1's
    // next sequence; slot 0's stays.
    let (p, np) = (p_slot(), 3 * 256 + 255);
    let ps = u16::try_from(p).unwrap_or_default();
    judge(b, &[set("w", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a plain write to slot 1")?;
    judge(b, &[bare(ps, np, 0)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "a bare mark to slot 1 takes slot 1's sequence")?;
    let what = "slot 1's sequence rose, slot 0's did not";
    want(seq_in(b, p, false) == Some(2) && seq_in(b, qs, false) == Some(2), what)?;
    want(mark_in(b, p, deriver(7), false) == Some(np), "its mark in slot 1 at the log end")?;
    let (sent, e3) = seal_through(b, 3, 1, 2);
    let last = [done(1, 0, 1), mark_done(np, 0)];
    want(sent.ends_with(&last), &format!("the commit sends both done: {sent:?}"))?;
    want(seq_in(b, p, true) == Some(2) && seq_in(b, qs, true) == Some(2), "the applied sequences of both slots")?;
    want(mark_in(b, p, deriver(7), true) == Some(np), "the applied mark in slot 1")?;
    // One step: a write to a new key, a bare mark, and a field write to
    // the key guarded by the first write's version.
    let nq = 5 * 256 + 255;
    let step = [set("v", &[], obj(&[("a", 1)]), 2), bare(q, nq, n2), set("v", &["a"], Value::Int(2), 3).guard(3)];
    judge(b, &step);
    let what = "a write, a bare mark, and a guarded field write to the same key";
    want_judged(b, &[Verdict::Taken(version(3)), Verdict::Taken(version(3)), Verdict::Taken(version(4))], &[], what)?;
    let (sent, e4) = seal_through(b, 4, 1, 3);
    let what = format!("the commit sends each done, in order: {sent:?}");
    want(sent == [done(2, 0, 3), mark_done(nq, 0), done(3, 0, 4)], &what)?;
    want(seq_in(b, p, true) == Some(4) && seq_in(b, qs, true) == Some(3), "the applied sequences after the step")?;
    want_rows(b, &[("v", 4, obj(&[("a", 2)])), ("w", 1, Value::Int(1))], "the rows after the step")?;
    apply(&mut f, 3, 1, &e3);
    apply(&mut f, 4, 1, &e4);
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")
}

/// The body of an `ASK` with `stream` and one write, marked or not, read
/// strictly as the shell reads a client's (SHAPES 7.5).
fn read_ask(stream: u64, mark: bool) -> Result<(), wire::Refused> {
    let mut m = Vec::new();
    let head = AskHead {
        ask: 1,
        kind: AskKind::Write,
        resource: [0; 16],
        check: None,
        stream,
        number: 1,
        floor: 0,
        copy: 0,
        time_left: 0,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 1,
        call_id: 1,
    };
    let at = begin_ask(&mut m, &head);
    let put = if mark { put_ask_marked_write } else { put_ask_write };
    put(&mut m, Type::Remove, &steps(&["p", "x"]), &[], None, None, Guard::None);
    wire::frame::end_message(&mut m, at, 0)?;
    let (flags, body) = (m.get(1).copied().unwrap_or_default(), m.get(6..).unwrap_or_default());
    wire::ask::ask(flags, body, &mut Keys::new()).map(|_| ())
}

/// KM5: what slice 1 leaves out leaves no mark: a marked add whose operand
/// is a text is left out and the same number with a version guard is then
/// taken; an ask of two items is left out. Bit 6 without bit 63, or
/// bit 63 without bit 6, is refused `BadMark` by the whole ask's read, and
/// left out at the judge, which may be given parts no such read checked.
pub(super) fn mark_left_out(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let n = 3 * 256;
    let left = |n: u64| [(n, 0, LEFT_OUT, None, None, false)];
    judge(b, &[marked("x", Value::Int(1), n, 0).text_add()]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n), "an add of a text is left out")?;
    want(mark_in(b, p_slot(), deriver(7), false).is_none(), "and raises no mark")?;
    judge(b, &[marked("x", Value::Int(1), n, 0).guard(0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "the same number with a version guard is taken")?;
    judge(b, &[marked("y", Value::Int(2), n + 256, n).count(2)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n + 256), "a count of 2 is left out")?;
    let read = [read_ask(1, true), read_ask(deriver(7), false), read_ask(deriver(7), true), read_ask(1, false)];
    let bad = Err(wire::Refused::BadMark);
    let what = format!("the read refuses a bit 6 that does not match bit 63: {read:?}");
    want(read == [bad, bad, Ok(()), Ok(())], &what)?;
    judge(b, &[set("z", &[], Value::Int(3), 1).marked(true)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(1), "bit 6 on a plain stream is left out")?;
    judge(b, &[marked("z", Value::Int(3), n + 256, n).marked(false)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n + 256), "bit 63 with no bit 6 is left out")?;
    want(records(b) == 1, "one record: the write taken")?;
    want(mark_in(b, p_slot(), deriver(7), false) == Some(n), "the mark is the taken write's")
}

/// KM6: `marks` (call 6, `srchi-marks.14`) gives the deriver reader's
/// streams of one name part, each with its applied mark, never the log
/// end's: a stream of another name part and a plain stream are not given,
/// nor a stream whose records are all in the tail, and a name part with no
/// stream gives nothing. A stream is given only at a mark above 0, so the
/// streams the leader's judge made for a marked write left out and for a
/// `gap` are not given either: the leader gives what a follower of the
/// same log gives.
pub(super) fn marks_of(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (p, q) = (u16::try_from(p_slot()).unwrap_or_default(), q_slot());
    let other = MARK_STREAM | ((NAME + 1) << 12) | 7;
    let (n, m) = (3 * 256, 4 * 256 + 255);
    judge(
        b,
        &[
            marked("x", Value::Int(1), n, 0),
            bare(q, m, 0).stream(deriver(9)),
            marked("y", Value::Int(2), n, 0).stream(other),
            set("w", &[], Value::Int(3), 1).stream(NAME << 12),
        ],
    );
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent.len() == 4, &format!("all four taken: {sent:?}"))?;
    apply(&mut f, 2, 1, &data);
    let mut got = marks(b, NAME);
    got.sort_unstable();
    let mut wanted = vec![(p, deriver(7), n), (q, deriver(9), m)];
    wanted.sort_unstable();
    want(got == wanted, &format!("the name part's two streams, with their marks: {got:?}"))?;
    judge(b, &[marked("x", Value::Int(4), 6 * 256, n), marked("z", Value::Int(5), 7 * 256, 0).stream(deriver(11))]);
    let mut got = marks(b, NAME);
    got.sort_unstable();
    want(got == wanted, &format!("marks in the tail are not given, nor a stream there alone: {got:?}"))?;
    let (left, gapped) = (8 * 256, 9 * 256);
    judge(
        b,
        &[
            marked("v", Value::Int(6), left, 0).stream(deriver(12)).count(2),
            marked("u", Value::Int(7), gapped, left).stream(deriver(13)),
        ],
    );
    let at_once = [(left, 0, LEFT_OUT, None, None, false), (gapped, 0, GAP, None, None, false)];
    want(now(b) == at_once, &format!("a marked write left out, and a gap: {:?}", now(b)))?;
    let mut got = marks(b, NAME);
    got.sort_unstable();
    want(got == wanted, &format!("the streams the judge made for them are not given: {got:?}"))?;
    let mut follower = marks(&f, NAME);
    follower.sort_unstable();
    want(follower == got, &format!("a follower of the same log gives the same: {follower:?}"))?;
    let got = marks(b, NAME + 2);
    want(got.is_empty(), &format!("a name part with no stream gives nothing: {got:?}"))
}

/// KM7: a deriver's records through a change of leader. A marked write and
/// a bare mark in a tail lost with its leader are taken again by the next
/// leader, whose marks are the applied ones; folded at a gain from a kept
/// tail, their copies are repeats. A drop after an appended batch that
/// holds a bare mark folds it again: the next batch starts past it, and
/// the appended entry applies from the rows the fold gave.
pub(super) fn mark_new_leader(b: &mut Bench) -> Result<(), String> {
    let (q, n, m) = (q_slot(), 3 * 256, 3 * 256 + 255);
    let asks = [marked("x", Value::Int(1), n, 0), bare(q, m, 0)];
    let again: Vec<Ask<'_>> = asks.iter().map(|a| a.clone().copy(1)).collect();
    // A lost tail: the next leader takes both again.
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &asks);
    let _ = seal_open(b, 1);
    b.step(Input::Appended { index: 2, term: 1 });
    b.step(Input::Lost);
    want(mark_in(b, p_slot(), deriver(7), false).is_none(), "a loss sets the mark back to the applied layer")?;
    gain_on(&mut f, 2, &[(2, 2, &[])]);
    judge(&mut f, &again);
    let taken = [Verdict::Taken(version(1)), Verdict::Taken(version(1))];
    want_judged(&f, &taken, &[], "the next leader takes both again")?;
    // A kept tail folded at a gain: their copies are repeats.
    let mut old = Bench::new();
    let mut g = Bench::new();
    gain(&mut old, 1);
    for c in [&mut old, &mut g] {
        apply(c, 1, 1, &[]);
    }
    judge(&mut old, &asks);
    let e2 = seal_open(&mut old, 1);
    old.step(Input::Appended { index: 2, term: 1 });
    gain_on(&mut g, 2, &[(2, 1, &e2), (3, 2, &[])]);
    want(ends(&g) == ends(&old), &format!("the gain built the old leader's log end: {:?}", ends(&g)))?;
    judge(&mut g, &again);
    want_judged(&g, &[Verdict::Repeat, Verdict::Repeat], &[], "folded, their copies are repeats")?;
    g.step(Input::Committed { index: 3 });
    let sent = now(&g);
    want(sent == [done(n, 1, 1), mark_done(m, 1)], &format!("the commit sends their kept answers: {sent:?}"))?;
    apply(&mut g, 2, 1, &e2);
    apply(&mut g, 3, 2, &[]);
    let (gm, gq) = (mark_in(&g, p_slot(), deriver(7), true), mark_in(&g, u32::from(q), deriver(7), true));
    want(gm == Some(n) && gq == Some(m), &format!("both applied marks: {gm:?} {gq:?}"))?;
    // A drop after a batch holding a bare mark was appended.
    let mut d = Bench::new();
    gain(&mut d, 1);
    apply(&mut d, 1, 1, &[]);
    judge(&mut d, &[bare(q, m, 0)]);
    let e2 = seal_open(&mut d, 1);
    d.step(Input::Appended { index: 2, term: 1 });
    judge(&mut d, &[set("y", &[], Value::Int(2), 1)]);
    let _ = seal_open(&mut d, 2);
    d.step(Input::Dropped { target: None, tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    judge(&mut d, &[set("y", &[], Value::Int(2), 1), bare(q, m + 256, m)]);
    let e3 = seal_open(&mut d, 3);
    let (base, ..) = sealed_parts(&e3, "the batch after the drop")?;
    want(base == 2, &format!("the next batch starts past the bare mark: offset {base}"))?;
    d.step(Input::Appended { index: 3, term: 1 });
    d.step(Input::Committed { index: 3 });
    apply(&mut d, 2, 1, &e2);
    apply(&mut d, 3, 1, &e3);
    want(d.g.tally().from_parts == 2, "both entries apply from tail rows, the fold's and the judge's")?;
    let mut h = Bench::new();
    for (i, t, data) in [(1, 1, &[][..]), (2, 1, &e2), (3, 1, &e3)] {
        apply(&mut h, i, t, data);
    }
    want(table_of(&d) == table_of(&h) && rows_of(&d) == rows_of(&h), "a follower's tables and rows")
}
