//! The tables of steps (spec/STEPS.md 1): E3's, a look and an end, an end
//! that wrote nothing, a clash and the late ones, and those in a dropped
//! batch (E5) and at a loss (E9).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::bench::{
    apply, batch, bytes, ends, gain, gain_on, judge, records, remove, seal_open, sealed_parts, set, table_of, version,
    want, want_rows, Ask, Bench, Rec, Said,
};
use super::retry::{asked, now_from, want_taken_at, want_up_out, Out, P};
use crate::num::{ix, len64};
use crate::words::{MOVED, THREW, UNKNOWN};
use kernel::judge::{ABSENT_ROW, CONFLICT};
use kernel::{Entry, Input, Reply};
use wire::num::put_varint;
use wire::step::{flag, put_look, put_question, said, End};
use wire::value::Value;
use wire::version::put_position;
use wire::{Keys, Reader};

/// Asks one question of the step of the call `to` names, the first of its
/// try: its writes so far, then a look at the row `["p", look]`, or with
/// `end`, a code and a value, its end. Gives what is said to it.
pub(super) fn step(b: &mut Bench, to: Reply, end: Option<(u8, &Value)>, writes: &[Ask<'_>], look: &str) -> Vec<u8> {
    asks(b, to, flag::FIRST, end, writes, look)
}

/// The same, with `flags`.
fn asks(b: &mut Bench, to: Reply, flags: u8, end: Option<(u8, &Value)>, writes: &[Ask<'_>], look: &str) -> Vec<u8> {
    let value = end.map(|(code, v)| (code, bytes(v)));
    let end = value.as_ref().map(|(code, value)| End { code: *code, value });
    let mut out = Vec::new();
    put_question(&mut out, (to.link, to.ask), flags, end.as_ref(), len64(writes));
    writes.iter().for_each(|w| out.extend_from_slice(&w.write()));
    if end.is_none() {
        put_varint(&mut out, 1);
        put_look(&mut out, false, &super::bench::key(look));
    }
    let q = Reader::new(&out).question(&mut Keys::new()).expect("a table's question reads back");
    b.step(Input::Step(q));
    b.fx.said.clone()
}

/// What is said to a question that stands: each of `writes` made nothing,
/// then `row`, what a look read.
fn stands(writes: u32, row: &[u8]) -> Vec<u8> {
    let mut out = vec![said::STANDS];
    (0..writes).for_each(|_| out.extend_from_slice(&bytes(&Value::Undefined)));
    out.extend_from_slice(row);
    out
}

/// What a look reads of a row: its version and its value.
fn row(seq: u64, value: &Value) -> Vec<u8> {
    let mut out = vec![said::ROW];
    put_position(&mut out, version(seq));
    out.extend_from_slice(&bytes(value));
    out
}

/// Which of the last step's answers are calls' at their handler's end:
/// each one's place among the answers and its value's bytes.
pub(super) fn ended(b: &Bench) -> Vec<(u32, Vec<u8>)> {
    let value = |s: kernel::Span| b.fx.results[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    b.fx.ends.iter().map(|e| (e.answer, value(e.value))).collect()
}

/// `Ok` when the last step answered nobody.
fn silent(b: &Bench, what: &str) -> Result<(), String> {
    want(b.fx.answers.is_empty() && ended(b).is_empty(), &format!("{what}: no answer: {:?}", b.fx.answers))
}

/// The open batch sealed and appended as entry `index` of term 1.
fn append(b: &mut Bench, index: u64) -> Vec<u8> {
    let data = seal_open(b, index);
    b.step(Input::Appended { index, term: 1 });
    data
}

/// Entry `index` committed: the answers it sent.
fn commit(b: &mut Bench, index: u64) -> Vec<(u32, Said)> {
    b.step(Input::Committed { index });
    now_from(b)
}

/// The same entry through: appended, committed and applied.
fn through(b: &mut Bench, index: u64) -> Vec<u8> {
    let data = append(b, index);
    let _ = commit(b, index);
    apply(b, index, 1, &data);
    data
}

/// `n` calls on `p`, one a writer, taken into entry 2, which goes through, and
/// handed up. Entry 1 is the empty one of the term.
fn running(b: &mut Bench, n: u64) -> Result<(Vec<Out<'static>>, Vec<u8>), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let calls: Vec<_> = (1..=n).map(|w| asked(w, 1, P)).collect();
    for (c, seq) in calls.iter().zip(1..) {
        want_taken_at(b, c, seq, "a call on `p`")?;
    }
    let data = through(b, 2);
    want_up_out(b, &calls, 1, "the calls go up")?;
    Ok((calls, data))
}

/// E3, a look, then the end of its step (spec/STEPS.md 1). A look with a set
/// and a refused write says which was refused and why, one whose guard fails
/// with the version the row holds. Without them the look
/// stands, and reads the row the step set as its own write, with no version.
/// Neither leaves a thing: the log end is what it was. Another look reads the
/// row a plain write made, with its version. The end's three writes, a set, a
/// field's set and a remove of nothing, are three records, each in stream 0,
/// numbered by its sequence, its floor that number (`stream-numbers.12`),
/// byte for byte what `wire` writes. No answer goes until the commit, which
/// sends the call's, with its value. The two copies, one from its tail rows
/// and one from bytes, apply the same tables, and a loss answers nobody.
pub(super) fn step_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(&mut f, 1);
    apply(&mut f, 1, 1, &[]);
    let (calls, e2) = running(b, 1)?;
    let c = &calls[0];
    apply(&mut f, 2, 1, &e2);
    judge(b, &[set("w", &[], Value::Int(8), 1).stream(5)]);
    let e3 = through(b, 3);
    apply(&mut f, 3, 1, &e3);
    let stood = ends(b);
    let one = super::bench::obj(&[("f", 1)]);
    let (x, bad) = (set("x", &[], one.clone(), 1), set("nope", &["f"], Value::Int(1), 1));
    let got = step(b, c.reply(), None, &[x.clone(), bad], "x");
    want(got == [said::REFUSED, 1, ABSENT_ROW, 0], &format!("the second write is refused, by its place: {got:?}"))?;
    let mut held = vec![said::REFUSED, 0, CONFLICT, 1];
    put_position(&mut held, version(2));
    let got = step(b, c.reply(), None, &[set("w", &[], Value::Null, 1).guard(1)], "w");
    want(got == held, &format!("a write whose guard fails is refused with the row's version: {got:?}"))?;
    let got = step(b, c.reply(), None, core::slice::from_ref(&x), "x");
    let own = [&[said::WROTE][..], &bytes(&one)].concat();
    want(got == stands(1, &own), &format!("a look reads the step's own write: {got:?}"))?;
    let got = step(b, c.reply(), None, &[], "w");
    want(got == stands(0, &row(2, &Value::Int(8))), &format!("and another's row, with its version: {got:?}"))?;
    want(ends(b) == stood && records(b) == 0, "a look leaves the log end as it was")?;
    silent(b, "after a look")?;
    let value = Value::Text(String::from("fin"));
    let writes = [x, set("x", &["f"], Value::Int(2), 1), remove("gone", &[], 1)];
    let got = step(b, c.reply(), Some((0, &value)), &writes, "");
    want(got == stands(3, &[]), &format!("the end stands: {got:?}"))?;
    silent(b, "at the end")?;
    let data = append(b, 4);
    let x2 = Rec::Set("x", &["f"], Value::Int(2));
    let recs = [Rec::Own(&Rec::Set("x", &[], one)), Rec::Own(&x2), Rec::Own(&Rec::Nothing("gone"))];
    let (got, wanted) = (sealed_parts(&data, "the batch")?, sealed_parts(&batch(1, 3, &recs), "the batch by hand")?);
    want(got == wanted, &format!("three records in stream 0, byte for byte: {got:?}"))?;
    let got = commit(b, 4);
    want(got == [c.said(0)], &format!("the commit sends the call's answer: {got:?}"))?;
    want(ended(b) == [(0, bytes(&value))], "with its value")?;
    let rows = [("w", 2, Value::Int(8)), ("x", 4, super::bench::obj(&[("f", 2)]))];
    for g in [&mut *b, &mut f] {
        apply(g, 4, 1, &data);
        want_rows(g, &rows, "the rows applied")?;
    }
    want(table_of(b) == table_of(&f), "the leader's tables, from its tail rows, are the follower's, from bytes")?;
    b.step(Input::Lost);
    silent(b, "at a loss, the call gone")
}

/// E3 and E6, an end with no write (`method-steps.5`). With nothing before
/// it that has not committed, it is answered in its step, a throw with its
/// code and its reason. Else it waits for all that was at the log end it was
/// judged on, here a plain write: a commit that does not reach it answers
/// nobody, and the one that does answers the calls in the order taken, not
/// the order ended.
pub(super) fn step_end_table(b: &mut Bench) -> Result<(), String> {
    let (calls, _) = running(b, 3)?;
    let (first, second, third) = (&calls[0], &calls[1], &calls[2]);
    let reason = Value::Text(String::from("boom"));
    let _ = step(b, third.reply(), Some((THREW, &reason)), &[], "");
    want(now_from(b) == [third.said(THREW)], "an end on what has committed is answered at once")?;
    want(ended(b) == [(0, bytes(&reason))], "with its reason")?;
    judge(b, &[set("w", &[], Value::Int(1), 1).stream(5)]);
    let _ = step(b, second.reply(), Some((0, &Value::Int(3))), &[], "");
    silent(b, "an end behind a write not committed")?;
    let _ = append(b, 3);
    let _ = step(b, first.reply(), Some((0, &Value::Int(2))), &[], "");
    silent(b, "and one behind it once appended")?;
    b.step(Input::Committed { index: 2 });
    silent(b, "at a commit that does not reach it")?;
    let got = commit(b, 3);
    let answers = [(0, b.fx.answers[0].reply.ask), (1, 1), (2, 1)];
    want(got.len() == 3 && answers[0].1 == 1, &format!("the write's answer, then the calls': {got:?}"))?;
    want(got[1..] == [first.said(0), second.said(0)], &format!("in the order taken: {got:?}"))?;
    let wanted = [(1, bytes(&Value::Int(2))), (2, bytes(&Value::Int(3)))];
    want(ended(b) == wanted, "each with its own value")
}

/// E3, a clash (`method-steps.4`): a plain write judged after a step's first
/// look changes what it may have read, so its next question is told so and
/// leaves nothing; its next try, from the start, stands. And a question
/// behind one that did not stand is let go.
pub(super) fn step_clash_table(b: &mut Bench) -> Result<(), String> {
    let (calls, _) = running(b, 2)?;
    let (first, second) = (&calls[0], &calls[1]);
    let _ = step(b, first.reply(), None, &[], "x");
    judge(b, &[set("x", &[], Value::Int(1), 1).stream(5)]);
    let end = Some((0, &Value::Null));
    let x = [set("x", &[], Value::Int(2), 1)];
    let got = asks(b, first.reply(), 0, end, &x, "");
    want(got == [said::CLASH] && records(b) == 1, &format!("a write between two questions: {got:?}"))?;
    let got = asks(b, second.reply(), flag::FIRST | flag::BEHIND, end, &[], "");
    want(got == [said::SKIPPED], &format!("a question behind it is let go: {got:?}"))?;
    let got = step(b, first.reply(), end, &x, "");
    want(got == stands(1, &[]) && records(b) == 2, &format!("the next try stands: {got:?}"))?;
    silent(b, "and waits for its commit")
}

/// E3, late questions (`stream-numbers.13`): of a call never taken, of one
/// that ended, of one taken in an earlier term, on the copy that leads in no
/// term and after the next gain. Each is told so, answers nobody and leaves
/// no record.
pub(super) fn step_late_table(b: &mut Bench) -> Result<(), String> {
    let (calls, _) = running(b, 2)?;
    let (first, second) = (&calls[0], &calls[1]);
    let late = |b: &mut Bench, to: Reply, what: &str| {
        let got = step(b, to, Some((0, &Value::Null)), &[set("x", &[], Value::Int(1), 1)], "");
        want(got == [said::LATE] && records(b) == 0, &format!("{what}: late, with no record: {got:?}"))?;
        silent(b, what)
    };
    late(b, Reply { link: 9, tag: 5, ask: 77, session: 6 }, "a call never taken")?;
    let _ = step(b, first.reply(), Some((0, &Value::Null)), &[], "");
    want(now_from(b) == [first.said(0)], "the first call ends, and is answered")?;
    late(b, first.reply(), "a call that ended")?;
    b.step(Input::Lost);
    want(now_from(b) == [second.said(UNKNOWN)], "the loss answers the second call `unknown`")?;
    late(b, second.reply(), "a call on the copy that leads in no term")?;
    gain(b, 2);
    late(b, second.reply(), "a call of an earlier term, after the next gain")
}

/// E5, steps at a drop. The first call's end is in an entry appended, the
/// second's in the batch dropped, after a plain write, and the third's in the
/// open batch behind it. The drop answers the write `moved`, then the second
/// and the third call `unknown`, with no value. The first keeps waiting: the
/// commit of its entry answers it. A question of the second is late, and the
/// next call takes a sequence a dropped record had.
pub(super) fn step_drop_table(b: &mut Bench) -> Result<(), String> {
    let (calls, e2) = running(b, 3)?;
    let (first, second, third) = (&calls[0], &calls[1], &calls[2]);
    let end = |b: &mut Bench, c: &Out<'_>, row: &str, seq: u64| {
        let _ = step(b, c.reply(), Some((0, &Value::Int(1))), &[set(row, &[], Value::Int(1), 1)], "");
        let at = b.fx.judged.last().and_then(|j| j.stamped);
        want(at == Some(version(seq)), &format!("the write of {row} is stamped {seq}: {at:?}"))
    };
    end(b, first, "x", 4)?;
    let e3 = append(b, 3);
    judge(b, &[set("m", &[], Value::Int(7), 1).stream(5)]);
    end(b, second, "y", 6)?;
    let _ = seal_open(b, 5);
    end(b, third, "z", 7)?;
    let tail = [Entry { index: 2, term: 1, data: &e2 }, Entry { index: 3, term: 1, data: &e3 }];
    b.step(Input::Dropped { target: Some(2), tail: &tail[1..] });
    let got = now_from(b);
    let good = got.len() == 3 && got[0].1 .2 == MOVED && got[1..] == [second.said(UNKNOWN), third.said(UNKNOWN)];
    want(good, &format!("the write `moved`, then the two calls `unknown`: {got:?}"))?;
    let servers: Vec<_> = b.fx.answers.iter().map(|a| a.server).collect();
    want(servers == [Some(2), None, None] && ended(b).is_empty(), "with no server and no value")?;
    let got = step(b, second.reply(), None, &[], "x");
    want(got == [said::LATE], &format!("a question of the second call is late: {got:?}"))?;
    want_taken_at(b, &asked(4, 1, P), 5, "a new call takes the sequence the plain write had")?;
    let got = commit(b, 3);
    want(got == [first.said(0)], &format!("the commit of the first call's entry answers it: {got:?}"))
}

/// E9, steps at a loss. One call has ended and its record is appended, one
/// has looked and goes on. The loss answers both `unknown`, in the order
/// taken, with no value. After a gain with that entry in the tail, the fold
/// has put the row's version and the slot's sequence where the end left them:
/// a new call's step reads the row, and its own write takes the next.
pub(super) fn step_loss_table(b: &mut Bench) -> Result<(), String> {
    let (calls, _) = running(b, 2)?;
    let (first, second) = (&calls[0], &calls[1]);
    let _ = step(b, second.reply(), Some((0, &Value::Int(5))), &[set("x", &[], Value::Int(1), 1)], "");
    let e3 = append(b, 3);
    let _ = step(b, first.reply(), None, &[], "x");
    b.step(Input::Lost);
    let got = now_from(b);
    want(got == [first.said(UNKNOWN), second.said(UNKNOWN)], &format!("both `unknown`, as taken: {got:?}"))?;
    want(ended(b).is_empty() && records(b) == 0, "with no value, and the open batch is empty")?;
    gain_on(b, 2, &[(3, 1, &e3)]);
    let new = asked(1, 2, P);
    want_taken_at(b, &new, 4, "a new call, past the folded record's sequence")?;
    let got = step(b, new.reply(), None, &[], "x");
    want(got == stands(0, &row(3, &Value::Int(1))), &format!("its look reads the folded row: {got:?}"))?;
    let _ = step(b, new.reply(), Some((0, &Value::Null)), &[set("x", &[], Value::Int(2), 1)], "");
    let at = b.fx.judged.last().and_then(|j| j.stamped);
    want(at == Some(version(5)), &format!("its write takes the slot's next sequence: {at:?}"))
}
