//! The tables of hand-ins: E3's, among them an end alone, a throw and the
//! late ones, and those in a dropped batch (E5) and at a loss (E9).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::bench::{
    apply, batch, bytes, done, gain, gain_on, judge, now, p_slot, records, remove, said, seal_open, seal_through,
    sealed_parts, set, table_of, version, waiting, want, want_judged, want_rows, Ask, Bench, Rec, Said,
};
use super::calls::{call, called, now_to, unknown, want_call, want_up, Called};
use crate::num::{ix, len64};
use crate::words::{MOVED, RESOURCE, THREW, UNKNOWN};
use kernel::judge::{ABSENT_ROW, CONFLICT};
use kernel::{Answer, EndItem, Entry, Input, Reply, Verdict};
use wire::hand::{put_hand_in, put_number};
use wire::value::Value;
use wire::Version;

/// How a table's hand-in says its turn ended (SHAPES 10.2 fields 3 to 5).
pub(super) enum Turn {
    /// The handler goes on.
    Goes,
    /// It ended, with this return value.
    Ended(Value),
    /// The app code refused, with this code, one SHAPES 11.7 names, and
    /// this reason.
    Refused(u8, Value),
}

/// Gives one hand-in through the door, as SHAPES 10.2's bytes written with
/// `wire`'s writers: for this group, naming the ask by `to`'s link and ask
/// number, the only parts of a token a hand-in holds. Each change is its
/// number in the run, which is its `Ask`'s number here, then its write as
/// an ask holds one.
pub(super) fn hand_in(b: &mut Bench, to: Reply, turn: &Turn, changes: &[Ask<'_>]) {
    let head = wire::hand::Head { resource: RESOURCE, group: 0, link: to.link, ask: to.ask };
    let value = match turn {
        Turn::Goes => Vec::new(),
        Turn::Ended(v) | Turn::Refused(_, v) => bytes(v),
    };
    let outcome = match turn {
        Turn::Goes => wire::hand::Outcome::Goes,
        Turn::Ended(_) => wire::hand::Outcome::Ended(&value),
        Turn::Refused(code, _) => wire::hand::Outcome::Refused { code: *code, reason: &value },
    };
    let mut out = Vec::new();
    put_hand_in(&mut out, &head, outcome, len64(changes));
    for c in changes {
        put_number(&mut out, c.number);
        out.extend_from_slice(&c.write());
    }
    b.step(Input::HandIn(&out));
}

/// Which of the last step's answers are handed-in writes': each one's
/// place among the answers and its number in the run.
pub(super) fn handed(b: &Bench) -> Vec<(u32, u64)> {
    b.fx.hands.iter().map(|h| (h.answer, h.number)).collect()
}

/// Which of the last step's answers are calls' at their handler's end:
/// each one's place among the answers and its value's bytes.
pub(super) fn ended(b: &Bench) -> Vec<(u32, Vec<u8>)> {
    let value = |s: kernel::Span| b.fx.results[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    b.fx.ends.iter().map(|e| (e.answer, value(e.value))).collect()
}

/// Every answer waiting, each with the link of its reply token and, when
/// it is a handed-in write's, its number in the run, else 0.
fn waiting_hands(b: &Bench) -> Vec<(u32, Said, u64)> {
    let mut out = Vec::new();
    b.g.waiting_hands(&mut |a, number| out.push((a.reply.link, said(&a), number)));
    out
}

/// The last step's judgements: each verdict, the version stamped and the
/// mark.
pub(super) fn stamps(b: &Bench) -> Vec<(Verdict, Option<Version>, u64)> {
    b.fx.judged.iter().map(|j| (j.verdict, j.stamped, j.mark)).collect()
}

/// A stream at the log end: its mark, and each number it keeps an answer
/// for, with the answer's code and version.
type StreamEnd = (Option<u64>, Vec<(u64, u8, Option<Version>)>);

/// The slot leader's own stream, 0, at the log end in the slot of
/// partition `p`.
fn own_end(b: &Bench) -> StreamEnd {
    let slot = p_slot();
    let (mut mark, mut kept) = (None, Vec::new());
    b.g.log_end(&b.chunks, &mut |e| match e {
        EndItem::Mark { slot: s, stream: 0, mark: m } if s == slot => mark = Some(m),
        EndItem::Kept { slot: s, stream: 0, number, code, version, .. } if s == slot => {
            kept.push((number, code, version));
        }
        _ => {}
    });
    kept.sort_unstable();
    (mark, kept)
}

/// The answer of a call itself, by `code`: the call's number, its copy
/// number, and no version.
fn call_said(c: &Called<'_>, code: u8) -> (u32, Said) {
    (c.reply().link, (c.number, c.copy, code, None, None, false))
}

/// The answer to a handed-in write of call `c`: done at the version of
/// sequence `seq`. A handed-in write's answer has the call's token and
/// copy number 0.
fn hand_done(c: &Called<'_>, seq: u64) -> (u32, Said) {
    (c.reply().link, done(c.number, 0, seq))
}

/// `unknown`, to a handed-in write of call `c`.
fn hand_unknown(c: &Called<'_>) -> (u32, Said) {
    (c.reply().link, unknown(c.number, 0))
}

/// `Ok` when the last step dropped a hand-in that named `link` and `ask`,
/// its changes numbered `numbers`: each is answered `unknown` at once, to
/// a token of the hand-in's link and ask number alone, with no server, and
/// `hands` names each with its number; each is judged `Dropped`, with no
/// stamp and mark 0; no call is answered; and the open batch holds no
/// record.
fn want_late(b: &Bench, link: u32, ask: u64, numbers: &[u64], what: &str) -> Result<(), String> {
    let token = Reply { link, tag: 0, ask, session: 0 };
    let each = |a: &Answer| a.reply == token && said(a) == unknown(ask, 0) && a.server.is_none();
    let good = b.fx.answers.len() == numbers.len() && b.fx.answers.iter().all(each);
    let got = &b.fx.answers;
    want(good, &format!("{what}: each change is `unknown` at once, to the hand-in's link and ask number: {got:?}"))?;
    let named: Vec<(u32, u64)> = (0..).zip(numbers.iter().copied()).collect();
    let got = handed(b);
    want(got == named, &format!("{what}: `hands` names each answer with its number in the run: {got:?}"))?;
    want(ended(b).is_empty(), &format!("{what}: no call is answered"))?;
    let got = stamps(b);
    let dropped = got.len() == numbers.len() && got.iter().all(|j| *j == (Verdict::Dropped, None, 0));
    want(dropped, &format!("{what}: each change is judged `Dropped`, with no stamp and mark 0: {got:?}"))?;
    want(records(b) == 0, &format!("{what}: a late hand-in logs no record"))
}

/// E3, a hand-in that goes on, then one that ends (the kernel's design,
/// 2.8). The first holds four changes, numbered 1, 2, 4 and 5 in the run:
/// a whole-row set of a new row; a field write to a row not there; a set
/// of the first row with a stale version guard; and a set of it with the
/// guard of its log-end version. They are judged `Taken` with the slot's
/// next sequence, `Refused` by `absent-row`, `Conflict` with the row's
/// log-end version (`writer-judging.9`), and `Taken` with the sequence
/// after. Each taken write is stamped with its version and its mark is its
/// sequence; each refusal has no stamp, and its mark is the own stream's
/// as it stands. No answer goes at once: all four wait, in the order
/// judged. The batch sealed holds two records, byte for byte what `wire`
/// writes: each in stream 0, numbered by its sequence, its floor that
/// number (`stream-numbers.12`). The log-end mark of stream 0 in the slot
/// is the last sequence, and that number's answer alone is kept. The
/// commit sends the four answers in order, each with the call's reply
/// token, and `hands` names each with its number in the run; the call
/// gets no answer, since its handler goes on. The apply writes the row,
/// from the leader's tail rows and from a follower's bytes, and the two
/// copies' tables agree. The second hand-in ends with a return value and
/// holds one change, numbered 9: a remove of a row not there, judged
/// `Nothing`, a record with no change. No answer goes at once, since the
/// call's answer waits for that record. Its commit sends the write's
/// answer, done with version (0, 0), then the call's: code 0, to the
/// taken copy's reply token and copy number, and `ends` names it with the
/// return value's bytes. The call has left: a later loss answers nothing.
pub(super) fn hand_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    // The call is taken as copy 2 of its ask: its take record is entry 2.
    let c = called("c", 1).copy(2);
    call(b, &c);
    let (_, e2) = seal_through(b, 2, 1, 3);
    apply(&mut f, 2, 1, &e2);
    want_up(b, &[c], 1, "the call goes up")?;
    let changes = [
        set("x", &[], Value::Int(1), 1),
        set("nope", &["f"], Value::Int(1), 2),
        set("x", &[], Value::Int(2), 4).guard(1),
        set("x", &[], Value::Int(3), 5).guard(2),
    ];
    hand_in(b, c.reply(), &Turn::Goes, &changes);
    let got = stamps(b);
    let wanted = [
        (Verdict::Taken(version(2)), Some(version(2)), 2),
        (Verdict::Refused(ABSENT_ROW), None, 2),
        (Verdict::Conflict(version(2)), None, 2),
        (Verdict::Taken(version(3)), Some(version(3)), 3),
    ];
    let what = "taken, `absent-row`, `conflict` with the log-end version, taken; a refusal stamps nothing";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(now(b).is_empty(), "no answer goes at once")?;
    let link = c.reply().link;
    let four = [
        (hand_done(&c, 2), 1),
        ((link, (1, 0, ABSENT_ROW, None, None, false)), 2),
        ((link, (1, 0, CONFLICT, None, Some(2), false)), 4),
        (hand_done(&c, 3), 5),
    ];
    let got = waiting_hands(b);
    let wanted = four.map(|((link, said), number)| (link, said, number));
    want(got == wanted, &format!("all four wait, in the order judged, each with its number in the run: {got:?}"))?;
    let got = own_end(b);
    let what = "stream 0's log-end mark is the last sequence, and that number's answer alone is kept";
    want(got == (Some(3), vec![(3, 0, Some(version(3)))]), &format!("{what}: {got:?}"))?;
    let data = seal_open(b, 4);
    let by_hand =
        batch(1, 2, &[Rec::Own(&Rec::Set("x", &[], Value::Int(1))), Rec::Own(&Rec::Set("x", &[], Value::Int(3)))]);
    let (got, wanted) = (sealed_parts(&data, "the sealed batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    let what = "two records, each in stream 0, numbered by its sequence, its floor that number, byte for byte";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    b.step(Input::Appended { index: 3, term: 1 });
    want(now(b).is_empty(), "an append sends nothing")?;
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    want(got == four.map(|w| w.0), &format!("the commit sends the four answers in the order judged: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.reply == c.reply()), "each answer carries the call's reply token")?;
    let got = handed(b);
    let what = "`hands` names each answer with its number in the run";
    want(got == [(0, 1), (1, 2), (2, 4), (3, 5)], &format!("{what}: {got:?}"))?;
    want(ended(b).is_empty(), "the handler goes on, so the call gets no answer")?;
    for g in [&mut *b, &mut f] {
        apply(g, 3, 1, &data);
        want_rows(g, &[("x", 3, Value::Int(3))], "the apply writes the row")?;
    }
    want(table_of(b) == table_of(&f), "the leader's tables, from its tail rows, are the follower's, from bytes")?;
    // The second hand-in: one change, and the handler's end.
    let value = Value::Text(String::from("fin"));
    hand_in(b, c.reply(), &Turn::Ended(value.clone()), &[remove("gone", &[], 9)]);
    let got = stamps(b);
    let what = "a remove of a row not there is a record with no change, at the slot's next sequence";
    want(got == [(Verdict::Nothing(version(0)), Some(version(4)), 4)], &format!("{what}: {got:?}"))?;
    want(now(b).is_empty(), "no answer at once: the call's answer waits for that record")?;
    let data = seal_open(b, 5);
    let by_hand = batch(1, 4, &[Rec::Own(&Rec::Nothing("gone"))]);
    let (got, wanted) = (sealed_parts(&data, "the second batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    want(got == wanted, &format!("the record with no change, in stream 0, byte for byte: {got:?}"))?;
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 4 });
    let got = now_to(b);
    let what = "the commit sends the write's answer, done with version (0, 0), then the call's, to the copy taken";
    want(got == [hand_done(&c, 0), call_said(&c, 0)], &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.reply == c.reply()), "both carry the reply token the call was taken with")?;
    want(handed(b) == [(0, 9)], "`hands` names the write's answer with its number in the run")?;
    let got = ended(b);
    want(got == [(1, bytes(&value))], &format!("`ends` names the call's answer with its return value: {got:?}"))?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("the call has left, so a later loss answers nothing: {got:?}"))
}

/// E3 and E6, the end alone (2.5). A call whose take record has committed
/// is ended by a hand-in with no change: its answer goes in that step,
/// with its value, and no judgement is made. Two more calls are taken
/// into the open batch and handed up, and each is ended the same way, the
/// second taken first ended: no answer at once
/// (`writer-judging.10`); none at a commit that does not reach their take
/// records; and the commit that reaches them answers both, in the order
/// taken, each with its own value.
pub(super) fn hand_end_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let a = called("a", 1);
    call(b, &a);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[a], 1, "the first call goes up")?;
    let one = Value::Text(String::from("one"));
    hand_in(b, a.reply(), &Turn::Ended(one.clone()), &[]);
    let got = now_to(b);
    want(got == [call_said(&a, 0)], &format!("an end whose take record has committed is answered at once: {got:?}"))?;
    let got = ended(b);
    want(got == [(0, bytes(&one))], &format!("with its value: {got:?}"))?;
    want(handed(b).is_empty() && stamps(b).is_empty(), "an end alone is no judgement, and no write's answer")?;
    want(records(b) == 0, "and it logs no record")?;
    // Entry 3 holds a plain write, appended and not committed.
    judge(b, &[set("w", &[], Value::Int(1), 2)]);
    let _ = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    // Two more calls, taken into the open batch and handed up.
    let (first, second) = (called("b", 3), called("c", 4).copy(1));
    call(b, &first);
    call(b, &second);
    want_up(b, &[first, second], 1, "both go up, their take records in the open batch")?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(3)), &[]);
    let got = now_to(b);
    want(got.is_empty() && ended(b).is_empty(), &format!("the call taken second, ended first, waits: {got:?}"))?;
    hand_in(b, first.reply(), &Turn::Ended(Value::Int(2)), &[]);
    let got = now_to(b);
    want(got.is_empty() && ended(b).is_empty(), &format!("and the call taken first waits: {got:?}"))?;
    let got = waiting(b);
    want(got == [done(2, 0, 2)], &format!("an end that waits is no answer of the tail: the write's alone: {got:?}"))?;
    let _ = seal_open(b, 5);
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "a commit that does not reach their take records answers the write alone";
    want(got == [(0, done(2, 0, 2))] && ended(b).is_empty(), &format!("{what}: {got:?}"))?;
    b.step(Input::Committed { index: 4 });
    let got = now_to(b);
    let what = "the commit that reaches their take records answers both, in the order taken";
    want(got == [call_said(&first, 0), call_said(&second, 0)], &format!("{what}: {got:?}"))?;
    let got = ended(b);
    let wanted = [(0, bytes(&Value::Int(2))), (1, bytes(&Value::Int(3)))];
    want(got == wanted, &format!("each with its own value: {got:?}"))?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("no call runs, so a loss answers nothing: {got:?}"))
}

/// E3, a `threw` with writes before it (2.5). A hand-in that goes on
/// holds one set; the next has outcome 2, with the code `threw` and a
/// reason, and one more set. Both sets are taken: the writes made before
/// the throw stay (`methods.10`). The commit sends both writes' answers,
/// then the call's: the code as the hand-in gave it, with the reason's
/// bytes. The apply writes both rows. A second call refused with another
/// code SHAPES 11.7 names (`rule`), and no change, is answered with that
/// code at once: the kernel reads nothing into the code. A code 11.7 does
/// not name never reaches the kernel: the reader of the bytes refuses the
/// hand-in.
pub(super) fn hand_threw_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let c = called("c", 1);
    call(b, &c);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[c], 1, "the call goes up")?;
    hand_in(b, c.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "the set of the hand-in that goes on")?;
    let reason = Value::Text(String::from("boom"));
    hand_in(b, c.reply(), &Turn::Refused(THREW, reason.clone()), &[set("y", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the set that comes with the throw is taken too")?;
    want(ended(b).is_empty(), "the call's answer waits for its writes")?;
    let data = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "the commit sends both writes' answers, then the call's, with the code as the hand-in gave it";
    want(got == [hand_done(&c, 2), hand_done(&c, 3), call_said(&c, THREW)], &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1), (1, 2)], "`hands` names the two writes' answers")?;
    let got = ended(b);
    want(got == [(2, bytes(&reason))], &format!("`ends` names the call's answer with the reason's bytes: {got:?}"))?;
    apply(b, 3, 1, &data);
    let rows = [("x", 2, Value::Int(1)), ("y", 3, Value::Int(2))];
    want_rows(b, &rows, "the apply writes both rows: the writes before a throw stay")?;
    // A second call, refused with another code 11.7 names: `rule`.
    const RULE: u8 = 52;
    let d = called("d", 2);
    call(b, &d);
    let _ = seal_through(b, 4, 1, 5);
    want_up(b, &[d], 1, "the second call goes up")?;
    hand_in(b, d.reply(), &Turn::Refused(RULE, Value::Undefined), &[]);
    let got = now_to(b);
    want(got == [call_said(&d, RULE)], &format!("another named code is given as it came, at once: {got:?}"))?;
    let got = ended(b);
    want(got == [(0, bytes(&Value::Undefined))], &format!("with its reason, here undefined: {got:?}"))
}

/// E3, late hand-ins (2.8, `stream-numbers.13`). On a copy that leads, a
/// hand-in that names no running call, with two changes and an end: each
/// change is answered `unknown` at once, its reply token the hand-in's
/// link and ask number, and `hands` names it with its number in the run;
/// each is judged `Dropped`, with no stamp and mark 0; no record, so a
/// seal gives no batch; and no call is answered. The same holds for a
/// hand-in of a call that ended and was answered; and of a call taken in
/// an earlier term: after the loss, on the copy that leads in no term,
/// and after the next gain.
pub(super) fn hand_late_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // No call was taken with this link and ask number. A hand-in holds
    // only those two of a token.
    let stray = Reply { link: 9, tag: 5, ask: 77, session: 6 };
    let changes = [set("x", &[], Value::Int(1), 3), remove("y", &[], 4)];
    hand_in(b, stray, &Turn::Ended(Value::Int(1)), &changes);
    want_late(b, 9, 77, &[3, 4], "a hand-in that names no running call")?;
    want(seal_open(b, 2).is_empty(), "so a seal gives no batch")?;
    // A call that ended and was answered.
    let c = called("c", 1);
    call(b, &c);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[c], 1, "the first call goes up")?;
    hand_in(b, c.reply(), &Turn::Ended(Value::Int(5)), &[]);
    let got = now_to(b);
    want(got == [call_said(&c, 0)], &format!("the first call ends, and is answered: {got:?}"))?;
    hand_in(b, c.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_late(b, 0, 1, &[1], "a hand-in of a call that ended and was answered")?;
    want(seal_open(b, 4).is_empty(), "it gives no batch either")?;
    // A call taken in term 1: after the loss, and after the next gain.
    let d = called("d", 2);
    call(b, &d);
    let _ = seal_through(b, 3, 1, 5);
    want_up(b, &[d], 1, "the second call goes up")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [call_said(&d, UNKNOWN)], &format!("the loss answers the second call `unknown`: {got:?}"))?;
    hand_in(b, d.reply(), &Turn::Goes, &[set("x", &[], Value::Int(2), 1)]);
    want_late(b, 0, 2, &[1], "a hand-in on the copy that leads in no term")?;
    gain(b, 2);
    hand_in(b, d.reply(), &Turn::Ended(Value::Int(1)), &[set("x", &[], Value::Int(3), 2)]);
    want_late(b, 0, 2, &[2], "a hand-in of a call of an earlier term, after the next gain")?;
    want(seal_open(b, 6).is_empty(), "and no batch in the new term")?;
    want_rows(b, &[], "no late change wrote a row")
}

/// E5, hand-ins at a drop (2.7, 2.8). Three calls run. The first call's
/// handed-in write is in an entry appended and not committed, and its
/// handler has ended, so its answer waits. The second call's handed-in
/// write is in the batch dropped, after a plain write. The third call's
/// handed-in write is in the open batch behind it. The drop answers, in
/// order: the plain write `moved` with the target; the second call's
/// write and the third call's write `unknown` with no target, each named
/// in `hands` with its number in the run; then the second call and the
/// third `unknown`. The first call's write keeps waiting, and so does its
/// end: a commit that does not reach its entry sends nothing, and the
/// commit that does sends the write's answer, then the call's with its
/// value. A hand-in of the second call after the drop is late. No take
/// hands a call up after. The log end is built again, so a new call's
/// take record and its handed-in write take sequences the dropped
/// records had.
pub(super) fn hand_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds the three take records, at sequences 1 to 3.
    let (first, second, third) = (called("a", 1), called("b", 2).copy(1), called("c", 3).copy(2));
    for c in [&first, &second, &third] {
        call(b, c);
    }
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[first, second, third], 1, "the three calls go up")?;
    // Entry 3, appended and not committed: the first call's write, and
    // its handler's end.
    hand_in(b, first.reply(), &Turn::Ended(Value::Int(1)), &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(4))], &[], "the first call's write")?;
    let e3 = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    // The batch that will be dropped: a plain write, then the second
    // call's write.
    judge(b, &[set("m", &[], Value::Int(7), 4)]);
    hand_in(b, second.reply(), &Turn::Goes, &[set("y", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(6))], &[], "the second call's write, after the plain write")?;
    let _ = seal_open(b, 5);
    // The third call's write is in the open batch behind it.
    hand_in(b, third.reply(), &Turn::Goes, &[set("z", &[], Value::Int(3), 3)]);
    want_judged(b, &[Verdict::Taken(version(7))], &[], "the third call's write")?;
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 3, term: 1, data: &e3 }] });
    let got: Vec<((u32, Said), Option<u32>)> =
        b.fx.answers.iter().map(|a| ((a.reply.link, said(a)), a.server)).collect();
    let wanted = [
        ((0, (4, 0, MOVED, None, None, false)), Some(2)),
        (hand_unknown(&second), None),
        (hand_unknown(&third), None),
        (call_said(&second, UNKNOWN), None),
        (call_said(&third, UNKNOWN), None),
    ];
    let what = "the plain write is `moved` with the target; the two writes, then the two calls, `unknown` with none";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    let got = handed(b);
    want(got == [(1, 2), (2, 3)], &format!("`hands` names the two writes' answers, each with its number: {got:?}"))?;
    want(ended(b).is_empty(), "`ends` names no call: `unknown` has no value")?;
    let got = waiting_hands(b);
    let (link, write) = hand_done(&first, 4);
    want(got == [(link, write, 1)], &format!("the first call's write keeps waiting: {got:?}"))?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    want(got.is_empty(), &format!("a commit that does not reach its entry sends nothing: {got:?}"))?;
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "the commit that reaches it sends the write's answer, then the call's";
    want(got == [hand_done(&first, 4), call_said(&first, 0)], &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1)], "`hands` names the write's answer")?;
    let got = ended(b);
    want(got == [(1, bytes(&Value::Int(1)))], &format!("`ends` names the call's answer with its value: {got:?}"))?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(2)), &[set("y", &[], Value::Int(4), 4)]);
    want_late(b, 1, 2, &[4], "a hand-in of the second call after the drop")?;
    want_up(b, &[], 1, "no take hands a call up after")?;
    // The log end is built again without the dropped records: number 4 of
    // stream 1 and the slot's sequences 5 and 6 are free.
    let new = called("d", 4);
    call(b, &new);
    want_call(b, 5, 4, "a new call's take record takes the sequence the dropped plain write had")?;
    hand_in(b, new.reply(), &Turn::Goes, &[set("y", &[], Value::Int(9), 1)]);
    let what = "its handed-in write takes the sequence the dropped handed-in write had";
    want_judged(b, &[Verdict::Taken(version(6))], &[], what)
}

/// E9, hand-ins at a loss (2.7, 2.8). A call's handed-in write is in an
/// entry appended and not committed, and another is in the open batch; a
/// second call, taken into the open batch, has ended and waits for its
/// take record. The loss answers the two writes `unknown`, in the order
/// judged, each named in `hands`; then the two calls `unknown`, in the
/// order taken, and `ends` names none, so the second call gets no value.
/// After a gain with the entry in its tail, the fold has put the own
/// stream's log-end mark at the folded record's number, which is its
/// sequence; a hand-in of the first call is late; and a new call's
/// handed-in write takes the slot's next sequence, past the folded
/// record's and the new take record's.
pub(super) fn hand_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let first = called("a", 1).copy(3);
    call(b, &first);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[first], 1, "the first call goes up")?;
    // Its first write is in entry 3, appended and not committed; its
    // second is in the open batch.
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "the first call's first write")?;
    let e3 = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the first call's second write")?;
    // A second call, taken into the open batch, ends and waits.
    let second = called("d", 2).copy(1);
    call(b, &second);
    want_call(b, 4, 2, "the second call's take")?;
    want_up(b, &[second], 1, "the second call goes up")?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(5)), &[]);
    want(now(b).is_empty(), "the second call's end waits for its take record")?;
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [hand_unknown(&first), hand_unknown(&first), call_said(&first, UNKNOWN), call_said(&second, UNKNOWN)];
    let what = "the loss answers the two writes `unknown`, in the order judged, then the two calls, in the order taken";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    let got = handed(b);
    want(got == [(0, 1), (1, 2)], &format!("`hands` names the two writes' answers: {got:?}"))?;
    want(ended(b).is_empty(), "`ends` names none: the second call gets no value")?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    // The copy gains again, with entry 3 in its tail.
    gain_on(b, 2, &[(3, 1, &e3)]);
    let got = own_end(b);
    let what = "the fold put the own stream's log-end mark at the folded record's number, its sequence";
    want(got == (Some(2), vec![(2, 0, Some(version(2)))]), &format!("{what}: {got:?}"))?;
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(3), 3)]);
    want_late(b, 3, 1, &[3], "a hand-in of the first call, a call of an earlier term")?;
    // The second call's take record went with the loss, so number 2 of
    // stream 1 is free: a new call takes it, at the slot's next sequence.
    let new = called("n", 2);
    call(b, &new);
    want_call(b, 3, 2, "a new call's take record, past the folded record's sequence")?;
    want_up(b, &[new], 2, "the new call goes up in the new term")?;
    hand_in(b, new.reply(), &Turn::Goes, &[set("x", &[], Value::Int(4), 1)]);
    let got = stamps(b);
    let what = "its handed-in write takes the slot's next sequence, past the new take record's";
    want(got == [(Verdict::Taken(version(4)), Some(version(4)), 4)], &format!("{what}: {got:?}"))
}
