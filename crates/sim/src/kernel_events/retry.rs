//! The tables of `retry` behind a live call (`stream-numbers.16`), over E2,
//! E3, E5 and E9.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::bench::{
    apply, bytes, done, end_mark, ends, gain, gain_on, records, said, seal_open, set, version, want, Bench, Said,
};
use super::hands::{ended, hand_in, handed, stamps, Turn};
use crate::words::{RETRY, UNKNOWN};
use kernel::{Answer, CallAsk, Entry, Input, Reply, Verdict};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::slot::slot_of;
use wire::value::Value;
use wire::{Keys, Reader};

/// The partition the `retry` tables write to, as a step.
const P: Step<'static> = Step::Text("p");

/// A text partition of `p`'s slot that is not `p` (`same`), or one of the
/// other slot.
fn part_in(same: bool) -> Step<'static> {
    let names = ["q", "r", "s", "t", "u", "v", "w"];
    let found = names.into_iter().find(|n| (slot_of(n.as_bytes(), 1) == slot_of(b"p", 1)) == same);
    Step::Text(found.expect("a partition falls in each of the two slots"))
}

/// One ask from outside in the `retry` tables: a whole-row set of 7 on the
/// row `x` of the partition `part`, or a call on its row `c`; in the
/// stream `stream`, with its number, the number before it and its copy.
/// Its reply token's link is 100 times its stream plus its copy, and its
/// ask number is its number: a table tells any two asks apart, and a copy
/// from the copy before, and no two calls share a link and an ask number
/// (SHAPES 10.2 field 2).
#[derive(Clone, Copy)]
struct Out<'a> {
    call: bool,
    stream: u64,
    number: u64,
    before: u64,
    copy: u64,
    part: Step<'a>,
}

/// Writer `stream`'s write to `part`, numbered `number` right after
/// `number - 1`.
fn wrote(stream: u64, number: u64, part: Step<'_>) -> Out<'_> {
    Out { call: false, stream, number, before: number - 1, copy: 0, part }
}

/// Writer `stream`'s call on `part`, numbered `number` right after
/// `number - 1`.
fn asked(stream: u64, number: u64, part: Step<'_>) -> Out<'_> {
    Out { call: true, ..wrote(stream, number, part) }
}

/// An answer in the `retry` tables: its token's link, which names the
/// ask's stream and copy, and what it says.
type From = (u32, Said);

fn from(a: &Answer) -> From {
    (a.reply.link, said(a))
}

/// The answers the last step gave at once, each with its token's link.
fn now_from(b: &Bench) -> Vec<From> {
    b.fx.answers.iter().map(from).collect()
}

/// Every answer waiting, each with its token's link.
fn waiting_from(b: &Bench) -> Vec<From> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push(from(&a)));
    out
}

impl Out<'_> {
    fn copy(self, copy: u64) -> Self {
        Out { copy, ..self }
    }

    fn before(self, before: u64) -> Self {
        Out { before, ..self }
    }

    fn reply(&self) -> Reply {
        let link = u32::try_from(100 * self.stream + self.copy).expect("a table's stream and copy are small");
        Reply { link, tag: 0, ask: self.number, session: self.stream }
    }

    /// The ask's answer by `code`, with no version: to its own token and
    /// copy number.
    fn said(&self, code: u8) -> From {
        (self.reply().link, (self.number, self.copy, code, None, None, false))
    }

    /// Done at the version of sequence `seq`.
    fn done(&self, seq: u64) -> From {
        (self.reply().link, done(self.number, self.copy, seq))
    }

    /// The answer to a write the call's handler handed in: done at the
    /// version of sequence `seq`, with the call's token and copy number 0.
    fn handed_done(&self, seq: u64) -> From {
        (self.reply().link, done(self.number, 0, seq))
    }

    /// Gives the ask through the door: a write by the asks' input, a call
    /// by its own.
    fn give(&self, b: &mut Bench) {
        let rows = [self.part, Step::Text(if self.call { "c" } else { "x" })];
        let (stream, number, floor, copy, before) = (self.stream, self.number, 0, self.copy, self.before);
        if self.call {
            let mut key = Vec::new();
            put_steps(&mut key, &rows);
            let rows = Reader::new(&key).steps().expect("a table's row key reads back");
            b.step(Input::Call(CallAsk { reply: self.reply(), stream, number, floor, copy, before, rows }));
            return;
        }
        let value = bytes(&Value::Int(7));
        let mut w = Vec::new();
        put_ask_write(&mut w, Type::Update, &rows, &[], None, Some(&value), Guard::None);
        let mut keys = Keys::new();
        let write = Reader::new(&w).ask_write(&mut keys).expect("a table's write reads back");
        let parts = AskParts { stream, number, floor, copy, before, count: 1, item: Item::Write(write) };
        b.step(Input::Asks(&[kernel::Ask { reply: self.reply(), parts }]));
    }
}

/// Gives `o` and wants it refused `retry` as the kernel's design fixes it
/// (2.5, "`retry` behind a live call"): the answer at once, code 142, to
/// the ask's own token and copy number, with no version and no server,
/// and named by neither `hands` nor `ends`; judged `Retry`, with no stamp,
/// its mark `mark`, the stream's as it stands; and nothing changed: the
/// whole log end, the open batch's records and the answers that wait are
/// what they were.
fn want_retry(b: &mut Bench, o: &Out<'_>, mark: u64, what: &str) -> Result<(), String> {
    let stood = (ends(b), records(b), waiting_from(b));
    o.give(b);
    let got = &b.fx.answers;
    let one = got.len() == 1 && got[0].reply == o.reply() && from(&got[0]) == o.said(RETRY) && got[0].server.is_none();
    let how = "`retry` at once, to the ask's own token and copy number, with no version and no server";
    want(one, &format!("{what}: {how}: {got:?}"))?;
    want(handed(b).is_empty() && ended(b).is_empty(), &format!("{what}: neither `hands` nor `ends` names it"))?;
    let got = stamps(b);
    let how = "judged `Retry`, with no stamp, the mark the stream's as it stands";
    want(got == [(Verdict::Retry, None, mark)], &format!("{what}: {how}: {got:?}"))?;
    let how = "no record, no mark moved, nothing kept for the number, and no answer more that waits";
    want((ends(b), records(b), waiting_from(b)) == stood, &format!("{what}: {how}"))
}

/// Gives `o` and wants it taken at the slot's sequence `seq`: a write
/// judged `Taken` with that version, a call judged `Call`; stamped with
/// it, the mark the ask's number, and no answer at once.
fn want_taken_at(b: &mut Bench, o: &Out<'_>, seq: u64, what: &str) -> Result<(), String> {
    o.give(b);
    let verdict = if o.call { Verdict::Call } else { Verdict::Taken(version(seq)) };
    let got = stamps(b);
    let how = format!("taken at sequence {seq}, the mark its number");
    want(got == [(verdict, Some(version(seq)), o.number)], &format!("{what}: {how}: {got:?}"))?;
    let got = now_from(b);
    want(got.is_empty(), &format!("{what}: no answer at once: {got:?}"))
}

/// A take, and `Ok` when it handed up exactly `calls`, in order, each with
/// its reply token and the term `term`.
fn want_up_out(b: &mut Bench, calls: &[Out<'_>], term: u64, what: &str) -> Result<(), String> {
    b.step(Input::Take);
    let got: Vec<(Reply, u64)> = b.fx.calls.iter().map(|c| (c.reply, c.term)).collect();
    let wanted: Vec<(Reply, u64)> = calls.iter().map(|c| (c.reply(), term)).collect();
    want(got == wanted, &format!("{what}: the take handed up {got:?}"))
}

/// The open batch sealed, appended as entry `index` of `term` and
/// committed: the answers the commit sent, and the batch, which the table
/// applies once it has read the commit's effects.
fn commit_from(b: &mut Bench, index: u64, term: u64) -> (Vec<From>, Vec<u8>) {
    let data = seal_open(b, index);
    b.step(Input::Appended { index, term });
    b.step(Input::Committed { index });
    (now_from(b), data)
}

/// E2 and E3, `retry` behind a live call: the rule (the kernel's design,
/// 2.5 step 4, `stream-numbers.16`). Writer 1 writes to `p`, number 1,
/// then calls on `p`, number 2, and the call is taken. Its write to `p`
/// numbered 3 is refused `retry`. So is its call on `p` numbered 3, and
/// no take hands that call up. A copy of the write is refused again, to
/// the copy's own token and copy number. Writer 2's write to `p` is
/// taken. A call on `p` in stream 9, which stands for a run's own stream,
/// a nested ask of the run (`stream-numbers.15`), is taken, and the next
/// take hands up the two calls taken, in the order taken. After the
/// commit of the first call's take record a copy of the write is refused
/// still. A hand-in of the first call that goes on, with a set of a row
/// of `p`, is taken in the own stream, and a copy of the write is refused
/// still. A hand-in with one more set ends the call, and the call's
/// answer waits for its records. The next copy of the write is now taken,
/// at the slot's next sequence, though the call's answer has not left;
/// and writer 1's call numbered 4 is taken. The commit sends the two
/// handed-in writes' answers, the write's, then the first call's with its
/// value. A loss answers `unknown` the two calls that still run, in the
/// order taken.
pub(super) fn retry_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let first = wrote(1, 1, P);
    want_taken_at(b, &first, 1, "writer 1's write to `p`")?;
    let call = asked(1, 2, P);
    want_taken_at(b, &call, 2, "writer 1's call on `p`")?;
    let write = wrote(1, 3, P);
    want_retry(b, &write, 2, "writer 1's next write to `p`, behind its live call")?;
    want_retry(b, &asked(1, 3, P), 2, "writer 1's next call on `p`, behind its live call")?;
    want_retry(b, &write.copy(1), 2, "a copy of the write")?;
    let other = wrote(2, 1, P);
    want_taken_at(b, &other, 3, "writer 2's write to `p`")?;
    let nested = asked(9, 1, P);
    want_taken_at(b, &nested, 4, "a call on `p` in the run's own stream")?;
    want_up_out(b, &[call, nested], 1, "the two calls taken go up in the order taken, and the call refused does not")?;
    let (got, e2) = commit_from(b, 2, 1);
    want(got == [first.done(1), other.done(3)], &format!("the commit answers the two writes: {got:?}"))?;
    apply(b, 2, 1, &e2);
    want_retry(b, &write.copy(2), 2, "a copy of the write, after the take record's commit")?;
    // The first call's handler writes to a row of `p`, and goes on.
    hand_in(b, call.reply(), &Turn::Goes, &[set("h", &[], Value::Int(1), 1)]);
    let got = stamps(b);
    let what = "the handed-in write is taken in the own stream, at the slot's next sequence";
    want(got == [(Verdict::Taken(version(5)), Some(version(5)), 5)], &format!("{what}: {got:?}"))?;
    want_retry(b, &write.copy(3), 2, "a copy of the write, while the handler goes on")?;
    // One more write, and the handler ends: the call's answer waits for
    // its records, and the run is live no more.
    let value = Value::Text(String::from("fin"));
    hand_in(b, call.reply(), &Turn::Ended(value.clone()), &[set("i", &[], Value::Int(2), 2)]);
    let got = stamps(b);
    want(got == [(Verdict::Taken(version(6)), Some(version(6)), 6)], &format!("the handler's last write: {got:?}"))?;
    want(now_from(b).is_empty(), "the end answers nothing yet: the call's answer waits for its records")?;
    let taken = write.copy(4);
    want_taken_at(b, &taken, 7, "the next copy of the write, once the handler ended, though the call's answer waits")?;
    let next = asked(1, 4, P);
    want_taken_at(b, &next, 8, "writer 1's next call on `p`")?;
    let (got, e3) = commit_from(b, 3, 1);
    let wanted = [call.handed_done(5), call.handed_done(6), taken.done(7), call.said(0)];
    let what = "the commit sends the two handed-in writes' answers, the write's, then the first call's";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1), (1, 2)], "`hands` names the two handed-in writes' answers")?;
    let got = ended(b);
    want(got == [(3, bytes(&value))], &format!("`ends` names the call's answer with its return value: {got:?}"))?;
    apply(b, 3, 1, &e3);
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [nested.said(UNKNOWN), next.said(UNKNOWN)];
    want(got == wanted, &format!("a loss answers `unknown` the two calls that still run, in the order taken: {got:?}"))
}

/// E2, `retry` behind a live call: which asks are behind (2.5, point 2).
/// Writer 1 calls on `p`. Its write to `twin`, another partition of
/// `p`'s slot, right after the call's number, is taken: two partitions
/// that share a slot. Its write to `far`, a partition of the other slot,
/// numbered in that slot, is taken. Its write to `p` is refused. Its call
/// on `twin` is taken, so two of its runs are live in one slot, and its
/// writes to `twin` and to `p` are both refused. Writer 2's write to
/// `twin` is taken. Writer 3 calls on the partition whose step is the
/// text of the one byte 5. Its write to the partition whose step is the
/// number 5, the same payload and so the same slot, is taken, and its
/// write to the text's partition is refused: a step's tag is part of a
/// partition's name. A hand-in with no change ends the call on `twin`
/// while its take record has not committed, so its answer waits: writer
/// 1's write to `twin` is taken now, and its write to `p` is refused
/// still. A loss answers `unknown` the writes that waited, then the three
/// calls, ended or not, in the order taken.
pub(super) fn retry_part_table(b: &mut Bench) -> Result<(), String> {
    let (twin, far) = (part_in(true), part_in(false));
    // The text of the one byte 5 and the number 5: one payload, so one
    // slot, which is `p`'s or the other. A sequence below is given for
    // each case.
    let (text, number) = (Step::Text("\u{5}"), Step::Number(5));
    let with_p = slot_of(&[5], 1) == slot_of(b"p", 1);
    let seq = |in_p: u64, in_far: u64| if with_p { in_p } else { in_far };
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let on_p = asked(1, 1, P);
    want_taken_at(b, &on_p, 1, "writer 1's call on `p`")?;
    let to_twin = wrote(1, 2, twin);
    want_taken_at(b, &to_twin, 2, "its write to another partition of the slot")?;
    let to_far = wrote(1, 1, far);
    want_taken_at(b, &to_far, 1, "its write to a partition of the other slot")?;
    want_retry(b, &wrote(1, 3, P), 2, "its write to `p`, behind its live call")?;
    let on_twin = asked(1, 3, twin);
    want_taken_at(b, &on_twin, 3, "its call on the other partition of the slot")?;
    want_retry(b, &wrote(1, 4, twin), 3, "its write to the second call's partition")?;
    want_retry(b, &wrote(1, 4, P), 3, "its write to the first call's partition")?;
    let second = wrote(2, 1, twin);
    want_taken_at(b, &second, 4, "writer 2's write to the second call's partition")?;
    let on_text = asked(3, 1, text);
    want_taken_at(b, &on_text, seq(5, 2), "writer 3's call on the text of the byte 5")?;
    let to_number = wrote(3, 2, number);
    want_taken_at(b, &to_number, seq(6, 3), "its write to the number 5: the same payload under another tag")?;
    want_retry(b, &wrote(3, 3, text), 2, "its write to the text of the byte 5")?;
    want_up_out(b, &[on_p, on_twin, on_text], 1, "the three calls go up")?;
    // The second call's handler ends with no change. Its take record has
    // not committed, so its answer waits; the run is live no more.
    hand_in(b, on_twin.reply(), &Turn::Ended(Value::Int(5)), &[]);
    want(now_from(b).is_empty() && stamps(b).is_empty(), "the end alone answers and judges nothing here")?;
    let after = wrote(1, 4, twin);
    want_taken_at(b, &after, seq(7, 5), "writer 1's write to the partition of the call that ended")?;
    want_retry(b, &wrote(1, 5, P), 4, "its write to `p`, whose call still runs")?;
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [
        to_twin.said(UNKNOWN),
        to_far.said(UNKNOWN),
        second.said(UNKNOWN),
        to_number.said(UNKNOWN),
        after.said(UNKNOWN),
        on_p.said(UNKNOWN),
        on_twin.said(UNKNOWN),
        on_text.said(UNKNOWN),
    ];
    let what =
        "a loss answers `unknown` the writes that waited, then the three calls, ended or not, in the order taken";
    want(got == wanted, &format!("{what}: {got:?}"))
}

/// E5, `retry` and a dropped batch: the run gone at a drop. Writer 1's
/// call on `p` has its take record in an entry appended and not
/// committed. Writer 2's call on `p` has its take record in the batch
/// sealed after it. A write of each writer to `p`, right after its call's
/// number, is refused. The drop of that batch answers writer 2's call
/// `unknown`, and no ask that was refused: none waited. Writer 1's write,
/// sent again, is refused still: its call's take record was appended, so
/// the run stays, live. Writer 2's write, sent again with the number
/// before it chained past the hole the call left (`stream-numbers.14`),
/// is taken, at the sequence the dropped take record had: the log end
/// was built again, and the run left.
pub(super) fn retry_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let stays = asked(1, 1, P);
    want_taken_at(b, &stays, 1, "writer 1's call on `p`")?;
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    let gone = asked(2, 1, P);
    want_taken_at(b, &gone, 2, "writer 2's call on `p`")?;
    let (w1, w2) = (wrote(1, 2, P), wrote(2, 2, P));
    want_retry(b, &w1, 1, "writer 1's write behind its call")?;
    want_retry(b, &w2, 1, "writer 2's write behind its call")?;
    let _ = seal_open(b, 4);
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let got = now_from(b);
    let what = "the drop answers writer 2's call `unknown`, and no ask that was refused";
    want(got == [gone.said(UNKNOWN)], &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    want_retry(
        b,
        &w1.copy(1),
        1,
        "writer 1's write, sent again: its call's take record was appended, so the run stays",
    )?;
    let what = "writer 2's write, sent again past the hole its call left, at the sequence the dropped take record had";
    want_taken_at(b, &w2.copy(1).before(0), 2, what)?;
    want_up_out(b, &[stays], 1, "the call that stays goes up, alone")
}

/// E9, `retry` and a loss: the run gone at a loss, and the term. Writer
/// 1's call on `p` has its take record in an entry appended and not
/// committed, and its write right after is refused. The loss answers the
/// call `unknown`. The copy gains again with that entry in its tail: the
/// fold puts the call's number at the mark and makes no run. The write,
/// sent again, is taken, though the take record has not committed in the
/// new term and no end ever came: a run is live only in the term that
/// took it. Writer 1's next call on `p` is taken in the new term, and its
/// write after that is refused: the rule holds there. A loss answers the
/// write `unknown`, then the new call.
pub(super) fn retry_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let call = asked(1, 1, P);
    want_taken_at(b, &call, 1, "writer 1's call on `p`")?;
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    let write = wrote(1, 2, P);
    want_retry(b, &write, 1, "its write behind the call")?;
    b.step(Input::Lost);
    let got = now_from(b);
    want(got == [call.said(UNKNOWN)], &format!("the loss answers the call `unknown`, and nothing else: {got:?}"))?;
    gain_on(b, 2, &[(2, 1, &e2)]);
    want(end_mark(b) == Some(1), "the gain folded the take record: the mark is the call's number")?;
    want_up_out(b, &[], 2, "the gain makes no run: the take after it hands up nothing")?;
    let again = write.copy(1);
    let what = "the write, sent again in the new term: no run is live there, though the take record has not committed";
    want_taken_at(b, &again, 2, what)?;
    let next = asked(1, 3, P);
    want_taken_at(b, &next, 3, "writer 1's next call on `p`, in the new term")?;
    want_retry(b, &wrote(1, 4, P), 3, "its write behind the new term's call")?;
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [again.said(UNKNOWN), next.said(UNKNOWN)];
    want(got == wanted, &format!("a loss answers the write `unknown`, then the new call: {got:?}"))
}
