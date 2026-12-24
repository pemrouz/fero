//! The tables of calls: one taken, a copy of one, one refused `gap` (E2),
//! one in a dropped batch (E5), and those that run at a loss (E9).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::bench::{
    applied_mark, apply, batch, call_key, done, end_mark, gain, gain_on, judge, now, records, said, seal_open,
    seal_through, sealed_parts, set, table_of, version, waiting, want, want_judged, want_rows, Bench, Rec, Said,
};
use crate::words::{MOVED, UNKNOWN};
use kernel::judge::GAP;
use kernel::{CallAsk, EndItem, Entry, Input, Reply, TableItem, Verdict};
use wire::value::Value;
use wire::{Reader, Version};

/// One call of a table, in stream 1, on the row `row` of a partition of
/// its own in `p`'s slot (`bench.rs`, `call_part`): its number, the number before
/// it and its copy. Its reply token's link is its copy
/// number, so a table tells a copy's answer from the taken copy's.
#[derive(Clone, Copy)]
pub(super) struct Called<'a> {
    pub(super) row: &'a str,
    pub(super) number: u64,
    pub(super) before: u64,
    pub(super) copy: u64,
}

/// A call on `row`, numbered `number` right after `number - 1`.
pub(super) fn called(row: &str, number: u64) -> Called<'_> {
    Called { row, number, before: number - 1, copy: 0 }
}

impl Called<'_> {
    pub(super) fn copy(self, copy: u64) -> Self {
        Called { copy, ..self }
    }

    /// The call's reply token.
    pub(super) fn reply(&self) -> Reply {
        let link = u32::try_from(self.copy).expect("a table's copy number is small");
        Reply { link, tag: 0, ask: self.number, session: 1 }
    }
}

/// Gives one call through the door, by its own input: the parts the judge
/// reads of it, its row key as SHAPES 5.1's list.
pub(super) fn call(b: &mut Bench, c: &Called<'_>) {
    let rows = call_key(c.row);
    let rows = Reader::new(&rows).steps().expect("a table's row key reads back");
    let (stream, floor) = (1, 0);
    let ask = CallAsk { reply: c.reply(), stream, number: c.number, floor, copy: c.copy, before: c.before, rows };
    b.step(Input::Call(ask));
}

/// `skipped`, to copy `copy` of ask `number`.
fn skipped(number: u64, copy: u64) -> Said {
    (number, copy, 0, None, None, true)
}

/// `unknown`, to copy `copy` of ask `number`.
pub(super) fn unknown(number: u64, copy: u64) -> Said {
    (number, copy, UNKNOWN, None, None, false)
}

/// The answers the last step gave at once, each with the link of its reply
/// token.
pub(super) fn now_to(b: &Bench) -> Vec<(u32, Said)> {
    b.fx.answers.iter().map(|a| (a.reply.link, said(a))).collect()
}

/// Every answer waiting, each with the link of its reply token.
fn waiting_to(b: &Bench) -> Vec<(u32, Said)> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push((a.reply.link, said(&a))));
    out
}

/// A take, and `Ok` when it handed up exactly `calls`, in order, each with
/// its reply token and the term `term`.
pub(super) fn want_up(b: &mut Bench, calls: &[Called<'_>], term: u64, what: &str) -> Result<(), String> {
    b.step(Input::Take);
    let got: Vec<(Reply, u64)> = b.fx.calls.iter().map(|c| (c.reply, c.term)).collect();
    let wanted: Vec<(Reply, u64)> = calls.iter().map(|c| (c.reply(), term)).collect();
    want(got == wanted, &format!("{what}: the take handed up {got:?}"))
}

/// `Ok` when the last step judged one call taken, stamped with the version
/// of sequence `seq`, its mark the call's number `number`, and answered
/// nothing.
pub(super) fn want_call(b: &Bench, seq: u64, number: u64, what: &str) -> Result<(), String> {
    want_judged(b, &[Verdict::Call], &[], what)?;
    let j = b.fx.judged[0];
    let good = (j.stamped, j.mark) == (Some(version(seq)), number);
    want(good, &format!("{what}: stamped with the take record's version, the mark the call's number: {j:?}"))
}

/// Stream 1's kept answer for `number` at the log end: its code and its
/// version. Done with no version is how a kept `skipped` shows here: no
/// view holds the `skipped` flag itself, the model's or the kernel's, so
/// a table reads the flag through the answer a copy gets (`call-copy`).
fn end_kept(b: &Bench, number: u64) -> Option<(u8, Option<Version>)> {
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Kept { stream: 1, number: n, code, version, .. } = e {
            if n == number {
                found = Some((code, version));
            }
        }
    });
    found
}

/// The same, applied.
fn applied_kept(b: &Bench, number: u64) -> Option<(u8, Option<Version>)> {
    let mut found = None;
    b.g.table(&mut |t| {
        if let TableItem::Kept { stream: 1, number: n, code, version, .. } = t {
            if n == number {
                found = Some((code, version));
            }
        }
    });
    found
}

/// E2, a call taken (the kernel's design, 2.5). The call goes through the
/// stream check a write goes through and is taken: the take record goes
/// into the open batch (`stream-numbers.5`), an outcome with no change
/// that holds the slot's next sequence, the call's numbers, its path's
/// row steps and outcome 3, byte for byte what `wire` writes. The
/// judgement is `Call`, stamped with the record's version, and its mark is
/// the call's number. No answer comes at the take, at the commit or at
/// the apply. The log-end mark is the call's number at once and the
/// applied mark after the apply, with `skipped` kept for it. The apply,
/// from the leader's tail rows and from a follower's bytes, writes no row
/// and makes no notice. The next take hands the call up, once, with its
/// reply token and the term. A write of the same writer to another
/// partition of the slot, whose number before is the call's, is taken,
/// with the slot's next sequence.
pub(super) fn call_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 2);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 2, &[]);
    }
    // A write of the same writer first, on another row of the partition:
    // the take record takes the slot's next sequence after it.
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let c = called("y", 2);
    call(b, &c);
    want_call(b, 2, 2, "a call's take")?;
    want(waiting(b) == [done(1, 0, 1)], "no answer waits for the call: the write's alone")?;
    want(end_mark(b) == Some(2), "the log-end mark is the call's number at once")?;
    want(end_kept(b, 2) == Some((0, None)), "`skipped` is kept for the call's number at the log end")?;
    let data = seal_open(b, 3);
    let by_hand = batch(2, 1, &[Rec::Set("x", &[], Value::Int(1)), Rec::Call("y")]);
    let (got, wanted) = (sealed_parts(&data, "the sealed batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    let what = format!("the batch holds the write's record, then the take record, byte for byte: {got:?}");
    want(got == wanted, &what)?;
    b.step(Input::Appended { index: 2, term: 2 });
    want_up(b, &[c], 2, "the take after the call")?;
    want_up(b, &[], 2, "the take after that")?;
    b.step(Input::Committed { index: 2 });
    let got = now(b);
    want(got == [done(1, 0, 1)], &format!("the commit answers the write alone: {got:?}"))?;
    for g in [&mut *b, &mut f] {
        apply(g, 2, 2, &data);
        let (made, answers) = (g.fx.made, g.fx.answers.len());
        want(made == 1 && answers == 0, &format!("the apply makes the write's notice alone: {made}, {answers}"))?;
        want_rows(g, &[("x", 1, Value::Int(1))], "the take record writes no row")?;
        want(applied_mark(g) == Some(2), "the applied mark is the call's number after the apply")?;
        want(applied_kept(g, 2) == Some((0, None)), "`skipped` is kept for the call's number, applied")?;
    }
    want(table_of(b) == table_of(&f), "the leader's tables, from its tail rows, are the follower's, from bytes")?;
    want_up(&mut f, &[], 2, "a follower hands up no call")?;
    judge(b, &[set("x", &[], Value::Int(2), 3)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the writer's next write, right after the call's number")
}

/// E2, a copy of a taken call. The kernel keeps no table of running calls
/// (2.5 step 1): the take record put the call's number at the mark, so the
/// copy is a repeat. It logs no second record and no second call goes up.
/// It gets no answer while the take record has not committed, and
/// `skipped` once it has, to the copy's own reply token and copy number;
/// the copy taken gets nothing there. A copy judged after that commit is
/// told `skipped` at once. Each of those copies reads the answer the judge
/// kept at the log end. After the apply, a loss and a gain put the log
/// end back to the applied state, so a copy judged then reads the answer
/// the apply kept, from the leader's tail rows: `skipped` still, at once.
pub(super) fn call_copy_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let c = called("x", 1);
    call(b, &c);
    want_call(b, 1, 1, "the call's take")?;
    call(b, &c.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy while the take record is in the open batch")?;
    want(records(b) == 1, "the copy logs no second record")?;
    let data = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    call(b, &c.copy(2));
    want_judged(b, &[Verdict::Repeat], &[], "a copy once the take record is appended")?;
    want(records(b) == 0, "it logs no record either")?;
    let both = [(1, skipped(1, 1)), (2, skipped(1, 2))];
    let w = waiting_to(b);
    want(w == both, &format!("each copy's `skipped` waits, for its own reply token: {w:?}"))?;
    want_up(b, &[c], 1, "one call goes up, the copy taken")?;
    want_up(b, &[], 1, "no second call goes up")?;
    b.step(Input::Committed { index: 1 });
    let got = now_to(b);
    want(got.is_empty(), &format!("no answer before the take record commits: {got:?}"))?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    let what = "the take record's commit tells each copy `skipped`, and the copy taken nothing";
    want(got == both, &format!("{what}: {got:?}"))?;
    call(b, &c.copy(3));
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 3)], "a copy after the commit is told at once")?;
    apply(b, 2, 1, &data);
    call(b, &c.copy(4));
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 4)], "and after the apply")?;
    want_up(b, &[], 1, "no copy went up")?;
    // The answer the apply kept, read: the loss answers the call that
    // runs, the gain builds the log end again from the applied state, and
    // a copy judged then is answered from what the apply kept.
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [(0, unknown(1, 0))], &format!("the loss answers the call that runs `unknown`: {got:?}"))?;
    gain(b, 2);
    call(b, &c.copy(5));
    let what = "a copy after a loss and a gain is told `skipped` at once, from the answer the apply kept";
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 5)], what)?;
    want_up(b, &[], 2, "and no call goes up in the new term")
}

/// E2, a call that meets `gap`: its number before is above the mark, so
/// the stream check refuses it `gap` at once (`stream-numbers.6`), judged
/// `Gap`. It logs no record, so a seal gives no batch; the mark does not
/// move and nothing is kept for its number; nothing is handed up, and no
/// call runs.
pub(super) fn call_gap_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let _ = seal_through(b, 2, 1, 3);
    // Number 3 names 2 before, and the mark is 1.
    call(b, &called("y", 3));
    let gap = (3, 0, GAP, None, None, false);
    want_judged(b, &[Verdict::Gap], &[gap], "a call whose number before is above the mark")?;
    want(records(b) == 0, "a call refused `gap` logs no record")?;
    want(seal_open(b, 4).is_empty(), "so a seal gives no batch")?;
    want(end_mark(b) == Some(1), "the mark does not move")?;
    want(end_kept(b, 3).is_none(), "nothing is kept for its number")?;
    want_up(b, &[], 1, "nothing is handed up")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("no call runs, so a loss answers nothing: {got:?}"))
}

/// E5, a call in a dropped batch (2.7). The call whose take record the
/// batch held answers `unknown`, which names no server, while a plain
/// write of the same batch is refused `moved` with the transfer's target.
/// A copy of the call that waited is `unknown` too, and so is a call
/// whose take record is in the open batch behind the one dropped. Those
/// calls leave the running calls: no take hands one up after, and a later
/// loss answers them nothing. The log end is built again, so the call's
/// number is free: the same call sent again is taken. A call whose take
/// record was appended before the drop stays, and goes up. Two such calls
/// stay here, their take records in one entry: a take handed the first up
/// before the drop, so the take after the drop hands up the second alone,
/// and the first never again. A copy of a call whose answer is kept no
/// more, since a later write's floor passed its number, is a repeat told
/// `skipped`, which rests on the log end it was judged on, here the batch
/// sealed: at the drop it is `unknown` too, as any answer to a call's
/// copy, and not `moved`.
pub(super) fn call_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds the take records of two calls that stay. A take hands
    // the first up before the drop; none comes between the second call's
    // take and the drop.
    let stays = called("x", 1);
    call(b, &stays);
    want_up(b, &[stays], 1, "the first call that stays goes up before the drop")?;
    let later = called("v", 2);
    call(b, &later);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    // The batch that will be dropped: a plain write, and a call's take
    // record. The write's floor is past the first call's number, so the
    // answer kept for that number goes.
    let write = set("y", &[], Value::Int(1), 3).floor(2);
    judge(b, core::slice::from_ref(&write));
    let gone = called("z", 4);
    call(b, &gone);
    let _ = seal_open(b, 4);
    // Judged after the seal: a copy of that call, which waits on the take
    // record in the batch sealed; a copy of the first call, a repeat with
    // no answer kept, whose `skipped` rests on the batch sealed; and a
    // call whose take record is in the open batch behind it.
    call(b, &gone.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the call in the batch sealed")?;
    call(b, &stays.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the first call, whose answer is kept no more")?;
    let w = waiting_to(b);
    let rests = [(0, done(3, 0, 3)), (1, skipped(4, 1)), (1, skipped(1, 1))];
    want(w == rests, &format!("the write's answer waits, then each copy's `skipped`: {w:?}"))?;
    call(b, &called("w", 5));
    want_call(b, 5, 5, "a call judged after the seal")?;
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let got: Vec<(u32, Said, Option<u32>)> = b.fx.answers.iter().map(|a| (a.reply.link, said(a), a.server)).collect();
    let wanted = [
        (0, (3, 0, MOVED, None, None, false), Some(2)),
        (1, unknown(4, 1), None),
        (1, unknown(1, 1), None),
        (0, unknown(4, 0), None),
        (0, unknown(5, 0), None),
    ];
    let what = "the write is `moved` with the target; the two copies, then the two calls, are `unknown` with none";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    let what = "the take after the drop hands up the call that stays and had not gone up, alone";
    want_up(b, &[later], 1, what)?;
    // The log end is built again without the batch, so the numbers after
    // the second call's are free: the writer sends the write and the call
    // again, and both are taken, at the same versions.
    want(end_mark(b) == Some(2), "the mark is the number of the second call that stays")?;
    judge(b, core::slice::from_ref(&write));
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the write sent again")?;
    let again = gone.copy(2);
    call(b, &again);
    want_call(b, 4, 4, "the same call sent again")?;
    want_up(b, &[again], 1, "it goes up, as the copy taken")?;
    // A loss answers the write that waits, then the three calls that run;
    // the call that left with the open batch gets nothing.
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [(0, unknown(3, 0)), (0, unknown(1, 0)), (0, unknown(2, 0)), (2, unknown(4, 2))];
    want(got == wanted, &format!("a later loss answers the calls that run, and no call that left: {got:?}"))
}

/// E9, a call at a loss. Each answer that waited goes `unknown`, a
/// waiting copy of a call among them; then each running call answers
/// `unknown`, to the reply token of the copy taken, in the order taken,
/// whether a take handed it up or not. The running calls are gone: the
/// copy gains again with the take record in its tail, the fold puts the
/// call's number at the mark and makes no running call, so the take after
/// hands up nothing. A copy of the call is then a repeat, told `skipped`
/// once the take record commits. The take record that was in the open
/// batch went with the loss, so its call's number is free.
pub(super) fn call_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds a write and a call's take record.
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let c = called("y", 2);
    call(b, &c);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    want_up(b, &[c], 1, "the first call goes up before the loss")?;
    // A copy of it waits; a second call is in the open batch, not handed
    // up.
    call(b, &c.copy(1));
    let d = called("z", 3);
    call(b, &d);
    want_call(b, 3, 3, "the second call's take")?;
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [(0, unknown(1, 0)), (1, unknown(2, 1)), (0, unknown(2, 0)), (0, unknown(3, 0))];
    let what = "the answers that waited go `unknown`, the copy's among them, then each running call's";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    // The copy gains again, with entry 2 in its tail.
    gain_on(b, 2, &[(2, 1, &e2)]);
    want(end_mark(b) == Some(2), "the gain folded the take record: the mark is the first call's number")?;
    want_up(b, &[], 2, "the take after the gain hands up nothing")?;
    call(b, &c.copy(2));
    want_judged(b, &[Verdict::Repeat], &[], "a copy after the gain is a repeat, and waits")?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    want(got == [(2, skipped(2, 2))], &format!("the take record's commit tells it `skipped`: {got:?}"))?;
    // The second call's take record went with the loss: sent again, the
    // call is taken in the new term, and only it runs there.
    call(b, &d);
    want_call(b, 3, 3, "the second call sent again in the new term")?;
    want_up(b, &[d], 2, "it goes up in the new term")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [(0, unknown(3, 0))], &format!("a later loss answers the new term's call alone: {got:?}"))
}
