//! Calls (DESIGN 2.5, 2.7; the leader-path page's E2, E5, E9 and E13), as
//! step D1 builds them, through the door:
//!
//! - a call's take: the take record in the open batch, byte for byte what
//!   `wire` writes for an outcome with no change; the stream's mark raised
//!   and `skipped` kept for the number, at the log end at once and applied
//!   after the apply, from rows on the leader and from bytes on a follower;
//!   no answer, no row and no notice; the call handed up at the next take,
//!   once;
//! - a copy of a taken call: a repeat, told `skipped` once the take record
//!   has committed and never before; no table of running calls holds it;
//! - a call that meets `gap`: refused at once, nothing logged or kept;
//! - a call's floor: noted with its number, so the answers kept below it
//!   go, at the log end at the take and applied after the apply;
//! - a loss: each running call answers `unknown` after the answers that
//!   waited, in the order taken, and none runs after; a gain folds a take
//!   record and makes no running call;
//! - a dropped batch: a call whose take record it held, or the open batch
//!   behind it, answers `unknown` and leaves, a copy of it that waited
//!   answers `unknown` too, a plain write's answer names the target, and a
//!   call whose take record was appended stays;
//! - with the `tally` feature, the running calls' room is used again;
//! - a root call and a call on a copy that leads in no term panic, and so
//!   does a call whose row steps were walked, before anything changes.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::{Answer, CallAsk, CallUp, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_write, Guard};
use wire::batch::read;
use wire::change::{put_steps, Step, Type};
use wire::record::{put_outcome_record, Body, Numbers, Outcome};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's codes a loss, a drop and the stream check give.
const UNKNOWN: u8 = 91;
const MOVED: u8 = 141;
const GAP: u8 = 144;

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

/// One ask of stream 1: a whole-row set of 7 on the row `["p", row]`, or
/// a call whose path is the row `row` of a partition of the call's own
/// ([`call_part`]). Its number, the number before, its floor and its
/// copy; the reply token holds `link` so two asks of one number are told
/// apart.
#[derive(Clone, Copy, Debug)]
struct A {
    call: bool,
    row: &'static str,
    number: u64,
    before: u64,
    floor: u64,
    copy: u64,
    link: u32,
}

fn set(row: &'static str, number: u64) -> A {
    A { call: false, row, number, before: number - 1, floor: 0, copy: 0, link: 3 }
}

fn call(row: &'static str, number: u64) -> A {
    A { call: true, ..set(row, number) }
}

impl A {
    fn copy(self, copy: u64) -> A {
        A { copy, link: 3 + u32::try_from(copy).unwrap(), ..self }
    }
    fn floor(self, floor: u64) -> A {
        A { floor, ..self }
    }
    fn reply(&self) -> Reply {
        Reply { link: self.link, tag: 4, ask: self.number, session: 1 }
    }
    /// The row key's steps, as SHAPES 5.1 writes one list.
    fn rows(&self) -> Vec<u8> {
        let part = if self.call { call_part(self.row) } else { String::from("p") };
        let mut out = Vec::new();
        put_steps(&mut out, &[Step::Text(&part), Step::Text(self.row)]);
        out
    }
}

/// The partition a test's call on `row` goes to: one of its own, in
/// `p`'s slot. While a call of a stream to a partition runs, a later ask
/// of that stream to that partition is refused `retry`
/// (`stream-numbers.16`), and every ask here is in stream 1. So each call
/// gets a partition no other ask of its test names; it shares `p`'s slot,
/// so the stream's numbers and the slot's sequences are what they would
/// be on `p`.
fn call_part(row: &str) -> String {
    let p = slot_of(b"p", 1);
    (0u32..)
        .map(|n| format!("{row}@{n}"))
        .find(|part| slot_of(part.as_bytes(), 1) == p)
        .expect("some partition falls in each slot")
}

/// An answer, as a test reads it: the ask's number, its copy, its code,
/// its version's sequence, and whether it is skipped.
type Said = (u64, u64, u8, Option<u64>, bool);

fn said(a: &Answer) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.skipped)
}

fn done(a: A, seq: u64) -> Said {
    (a.number, a.copy, 0, Some(seq), false)
}

fn skipped(a: A) -> Said {
    (a.number, a.copy, 0, None, true)
}

fn refused(a: A, code: u8) -> Said {
    (a.number, a.copy, code, None, false)
}

/// A kept answer, as a view gives it: its number, its code, its version
/// and its entry's index.
type KeptRow = (u64, u8, Option<Version>, u64);

/// One group on one copy, and every entry it appended or was given.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    term: Option<u64>,
    log: Vec<(u64, u64, Vec<u8>)>,
}

impl T {
    fn follower() -> T {
        T { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), term: None, log: Vec::new() }
    }

    /// A new copy that leads in `term`, with nothing to fold.
    fn new(term: u64) -> T {
        let mut t = T::follower();
        t.gain(term, &[]);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// Gives one ask through the door, a write by `Asks` and a call by
    /// `Call`: the answers that go at once.
    fn judge(&mut self, a: A) -> Vec<Said> {
        let rows = a.rows();
        if a.call {
            let rows = Reader::new(&rows).steps().expect("a test's row key reads strictly");
            let ask = CallAsk {
                reply: a.reply(),
                stream: 1,
                number: a.number,
                floor: a.floor,
                copy: a.copy,
                before: a.before,
                rows,
            };
            self.step(Input::Call(ask));
            return self.now();
        }
        let mut value = Vec::new();
        put_value(&mut value, &Value::Int(7));
        let mut bytes = Vec::new();
        put_ask_write(
            &mut bytes,
            Type::Update,
            &[Step::Text("p"), Step::Text(a.row)],
            &[],
            None,
            Some(&value),
            Guard::None,
        );
        let mut keys = Keys::new();
        let write = Reader::new(&bytes).ask_write(&mut keys).expect("a test's write reads strictly");
        let parts = wire::ask::AskParts {
            stream: 1,
            number: a.number,
            floor: a.floor,
            copy: a.copy,
            before: a.before,
            count: 1,
            item: wire::ask::Item::Write(write),
        };
        self.step(Input::Asks(&[kernel::Ask { reply: a.reply(), parts }]));
        self.now()
    }

    /// What the last step judged, when the tally is built: the verdict,
    /// the sequence it was stamped with, and the mark.
    #[cfg(feature = "tally")]
    fn judged(&self) -> Vec<(kernel::Verdict, Option<u64>, u64)> {
        self.fx.judged.iter().map(|j| (j.verdict, j.stamped.map(|v| v.seq()), j.mark)).collect()
    }

    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// Every answer waiting on the tail.
    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a)));
        out
    }

    /// The open batch sealed: its bytes, or none when it held no record.
    fn seal(&mut self) -> Vec<u8> {
        self.step(Input::Seal { clock: 50 });
        core::mem::take(&mut self.fx.batch)
    }

    /// The open batch sealed and appended as the next entry.
    fn seal_append(&mut self) {
        let data = self.seal();
        assert!(!data.is_empty(), "a test seals a batch that holds records");
        let index = self.log.last().map_or(1, |e| e.0 + 1);
        let term = self.term.expect("a copy that appends leads");
        self.step(Input::Appended { index, term });
        self.log.push((index, term, data));
    }

    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.step(Input::Committed { index });
        self.now()
    }

    /// The entry at `index` applied: the notices it made.
    fn apply(&mut self, index: u64) -> u32 {
        let (i, term, data) = self.log.iter().find(|e| e.0 == index).expect("an entry the test holds").clone();
        self.step(Input::Apply(Entry { index: i, term, data: &data }));
        self.fx.made
    }

    fn gain(&mut self, term: u64, tail: &[(u64, u64, Vec<u8>)]) {
        let tail: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Gained { term, tail: &tail }, &mut self.fx);
        self.term = Some(term);
    }

    fn lose(&mut self) -> Vec<Said> {
        self.step(Input::Lost);
        self.term = None;
        self.now()
    }

    /// Raft dropped the batch just sealed, a transfer naming `target`.
    fn drop_batch(&mut self, target: u32) -> Vec<(Said, Option<u32>)> {
        let applied = self.g.applied();
        let tail: Vec<Entry<'_>> =
            self.log.iter().filter(|e| e.0 > applied).map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target: Some(target), tail: &tail }, &mut self.fx);
        self.fx.answers.iter().map(|a| (said(a), a.server)).collect()
    }

    /// A take: the calls it hands up, each as its ask's number, the link
    /// of its reply token and the term.
    fn take(&mut self) -> Vec<(u64, u32, u64)> {
        self.step(Input::Take);
        self.fx.calls.iter().map(|c: &CallUp| (c.reply.ask, c.reply.link, c.term)).collect()
    }

    /// Stream 1's mark and the numbers it keeps an answer for, at the log
    /// end: each number with its code, its version and its entry's index.
    fn end(&self) -> (u64, Vec<KeptRow>) {
        let (mut mark, mut kept) = (0, Vec::new());
        self.g.log_end(&self.c, &mut |e| match e {
            EndItem::Mark { stream: 1, mark: m, .. } => mark = m,
            EndItem::Kept { stream: 1, number, code, version, index, .. } => kept.push((number, code, version, index)),
            _ => {}
        });
        kept.sort_unstable();
        (mark, kept)
    }

    /// The same, applied.
    fn table(&self) -> (u64, Vec<KeptRow>) {
        let (mut mark, mut kept) = (0, Vec::new());
        self.g.table(&mut |e| match e {
            TableItem::Mark { stream: 1, mark: m, .. } => mark = m,
            TableItem::Kept { stream: 1, number, code, version, index, .. } => {
                kept.push((number, code, version, index))
            }
            _ => {}
        });
        kept.sort_unstable();
        (mark, kept)
    }

    /// How many rows the copy holds, applied.
    fn rows(&self) -> u32 {
        let mut n = 0;
        self.g.rows(&self.c, &mut |_, _, _| n += 1);
        n
    }
}

#[test]
fn a_calls_take_logs_the_take_record_raises_the_mark_and_goes_up_at_the_next_take() {
    let mut t = T::new(2);
    let (w, c) = (set("a", 1), call("a", 2));
    assert!(t.judge(w).is_empty());
    // The take answers nothing, and nothing waits for the call on the tail.
    assert!(t.judge(c).is_empty(), "a call's take makes no answer");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Call, Some(2), 2)], "stamped with the take record's version");
    assert_eq!(t.waiting(), [done(w, 1)], "only the write's answer waits");
    // The mark is the call's number at once, and its kept answer has no
    // version: `skipped`.
    let (mark, kept) = t.end();
    assert_eq!(mark, 2);
    assert_eq!(kept.iter().map(|k| (k.0, k.1, k.2)).collect::<Vec<_>>(), [(1, 0, Some(v(1))), (2, 0, None)]);
    // The take record, byte for byte: record kind 1, the slot's next
    // sequence, the call's numbers, its path's row steps and outcome 3.
    let data = t.seal();
    let batch = read(&data, &mut Keys::new()).expect("the batch reads strictly");
    assert_eq!(batch.count(), 2);
    let rec = batch.records().nth(1).expect("the take record");
    let rows = c.rows();
    let steps = Reader::new(&rows).steps().unwrap();
    let mut want = Vec::new();
    put_outcome_record(&mut want, 2, &Numbers { stream: 1, number: 2, floor: 0 }, &steps, Outcome::CallTaken);
    assert_eq!(rec.bytes, want, "the take record is the bytes wire writes");
    assert_eq!(rec.seq, 2);
    assert!(
        matches!(rec.body, Body::Outcome { outcome: Outcome::CallTaken, row, numbers, .. }
            if row == steps && numbers == Numbers { stream: 1, number: 2, floor: 0 }),
        "{:?}",
        rec.body
    );
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 1, term });
    t.log.push((1, term, data));
    // The call goes up at the next take, once, with its token and the term.
    assert_eq!(t.take(), [(2, 3, 2)]);
    assert!(t.take().is_empty(), "a call goes up once");
    // Its commit and its apply answer the write alone; the apply, from the
    // leader's own rows, writes one row and makes one notice, the write's.
    assert_eq!(t.commit(1), [done(w, 1)]);
    assert_eq!(t.apply(1), 1, "a take record makes no notice");
    assert_eq!(t.rows(), 1, "a take record writes no row");
    assert_eq!(t.table(), (2, vec![(1, 0, Some(v(1)), 1), (2, 0, None, 1)]), "the applied mark, and `skipped` kept");
    // The writer's next write, to another partition of the slot, names the
    // call's number before, and is taken with the slot's next sequence.
    let next = set("a", 3);
    assert!(t.judge(next).is_empty());
    assert_eq!(t.waiting(), [done(next, 3)]);
}

#[test]
fn a_follower_applies_a_take_record_from_its_bytes() {
    let mut l = T::new(2);
    let _ = l.judge(set("a", 1));
    let _ = l.judge(call("a", 2));
    l.seal_append();
    let mut f = T::follower();
    f.log = l.log.clone();
    assert_eq!(f.apply(1), 1, "the write's notice alone");
    assert_eq!(f.rows(), 1);
    assert_eq!(f.table(), (2, vec![(1, 0, Some(v(1)), 1), (2, 0, None, 1)]));
    assert!(f.take().is_empty(), "a follower took no call");
}

#[test]
fn a_copy_of_a_taken_call_is_a_repeat_told_skipped_once_the_take_record_commits() {
    let mut t = T::new(2);
    let c = call("a", 1);
    assert!(t.judge(c).is_empty());
    // A copy while the take record is in the open batch: a repeat, which
    // waits. No second record, and no second call to hand up.
    let copy = c.copy(1);
    assert!(t.judge(copy).is_empty(), "nothing before the take record commits");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Repeat, None, 1)]);
    assert_eq!(t.g.open().1, 1, "the copy logs no record");
    assert_eq!(t.waiting(), [skipped(copy)]);
    t.seal_append();
    // A copy once the batch is appended waits on the same record.
    let again = c.copy(2);
    assert!(t.judge(again).is_empty());
    assert_eq!(t.take(), [(1, 3, 2)], "the call goes up once, as the copy taken");
    assert!(t.commit(0).is_empty(), "a commit below the take record answers nothing");
    // The commit of the take record answers each copy `skipped`, in the
    // order judged, and the copy taken nothing.
    assert_eq!(t.commit(1), [skipped(copy), skipped(again)]);
    // A copy after the commit is told at once.
    let late = c.copy(3);
    assert_eq!(t.judge(late), [skipped(late)]);
    assert!(t.take().is_empty());
    assert_eq!(t.apply(1), 0);
    assert_eq!(t.judge(late), [skipped(late)], "and after the apply");
}

#[test]
fn a_call_that_meets_gap_is_refused_at_once_and_nothing_is_kept() {
    let mut t = T::new(2);
    let _ = t.judge(set("a", 1));
    // Number 3 names 2 before, and the mark is 1.
    let c = call("a", 3);
    assert_eq!(t.judge(c), [refused(c, GAP)]);
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Gap, None, 1)]);
    assert_eq!(t.end().0, 1, "the mark does not move");
    assert_eq!(t.g.open().1, 1, "no take record");
    assert!(t.take().is_empty(), "no call to hand up");
    assert_eq!(t.lose(), [refused(set("a", 1), UNKNOWN)], "and none runs");
}

#[test]
fn a_call_for_a_slot_the_log_does_not_hold_open_is_moved_at_once_and_none_runs() {
    // `slot-table.1`, held without a switch, as a write's (`tests/judge.rs`;
    // DESIGN 2.5 step 0). Of two slots the group holds only the one the
    // calls' partitions do not hash to.
    let mine = u32::from(slot_of(b"p", 1));
    let mut t = T { g: group(&GroupOpts { held: (1 - mine, 1), ..OPTS }), ..T::follower() };
    t.gain(2, &[]);
    let end = t.end();
    for c in [call("a", 1), call("b", 2).copy(1)] {
        assert_eq!(t.judge(c), [refused(c, MOVED)], "moved goes at once, on every copy");
        assert!(t.fx.answers.iter().all(|a| a.server.is_none()), "the group names no server");
        #[cfg(feature = "tally")]
        assert_eq!(t.judged(), [(kernel::Verdict::Moved, None, 0)]);
    }
    assert_eq!((t.end(), t.g.open().1, t.waiting()), (end, 0, vec![]), "no take record, and the stream is not found");
    assert!(t.take().is_empty(), "no call to hand up");
    assert_eq!(t.lose(), [], "and none runs");
    // A group that holds the slot takes the same call.
    let mut k = T { g: group(&GroupOpts { held: (mine, 1), ..OPTS }), ..T::follower() };
    k.gain(2, &[]);
    assert_eq!((k.judge(call("a", 1)), k.g.open().1), (vec![], 1));
}

#[test]
fn a_calls_floor_drops_the_answers_kept_below_it() {
    let mut t = T::new(2);
    // A write, then a call of the same writer whose floor is past the
    // write's number: the writer needs the write's answer no more.
    let (w, c) = (set("a", 1), call("a", 2).floor(2));
    let _ = t.judge(w);
    assert_eq!(t.end(), (1, vec![(1, 0, Some(v(1)), 0)]), "the write's answer is kept at the log end");
    let _ = t.judge(c);
    // The take notes the call's floor with its number: at the log end the
    // write's answer goes (`stream-numbers.9`), and the call's stays.
    assert_eq!(t.end(), (2, vec![(2, 0, None, 0)]), "the call's floor drops the answer kept below it");
    // The take record holds the floor, so the apply drops that answer too,
    // from the leader's rows and from a follower's bytes.
    t.seal_append();
    assert_eq!(t.commit(1), [done(w, 1)]);
    let _ = t.apply(1);
    assert_eq!(t.table(), (2, vec![(2, 0, None, 1)]), "applied from the leader's rows");
    let mut f = T::follower();
    f.log = t.log.clone();
    let _ = f.apply(1);
    assert_eq!(f.table(), (2, vec![(2, 0, None, 1)]), "applied from a follower's bytes");
}

#[test]
fn a_loss_answers_each_running_call_unknown_in_the_order_taken_and_none_runs_after() {
    let mut t = T::new(2);
    let (first, w, second) = (call("a", 1), set("b", 2), call("c", 3));
    let _ = t.judge(first);
    t.seal_append();
    assert_eq!(t.take(), [(1, 3, 2)], "the first call went up before the loss");
    let _ = t.judge(w);
    let _ = t.judge(second);
    let copy = second.copy(1);
    let _ = t.judge(copy);
    // The answers that waited go first, in the order judged; then each
    // running call, in the order taken, whether it went up or not.
    assert_eq!(
        t.lose(),
        [refused(w, UNKNOWN), refused(copy, UNKNOWN), refused(first, UNKNOWN), refused(second, UNKNOWN)]
    );
    // The gain folds the take record of entry 1 and makes no running call.
    let tail = t.log.clone();
    t.gain(3, &tail);
    assert!(t.take().is_empty(), "a folded take record hands up no call");
    assert_eq!(t.end().0, 1, "the fold put the first call's number at the mark");
    // A copy of the first call is a repeat still, told `skipped` once the
    // take record commits; the second call's take record went with the
    // loss, so its number is free.
    let late = first.copy(2);
    assert!(t.judge(late).is_empty());
    assert_eq!(t.commit(1), [skipped(late)]);
    assert!(t.lose().is_empty(), "no call ran in the new term");
}

#[test]
fn a_dropped_batch_answers_its_calls_unknown_and_they_leave() {
    let mut t = T::new(2);
    // Entry 1 holds the take record of a call that stays.
    let stays = call("a", 1);
    let _ = t.judge(stays);
    t.seal_append();
    // The batch that will be dropped: a write, and a call's take record.
    let (w, gone) = (set("b", 2), call("c", 3));
    let _ = t.judge(w);
    let _ = t.judge(gone);
    let dropped = t.seal();
    assert!(!dropped.is_empty());
    // Judged after the seal: a copy of that call, which rests on the take
    // record in the batch sealed, and a call whose take record is in the
    // open batch behind it.
    let copy = gone.copy(1);
    let _ = t.judge(copy);
    let behind = call("d", 4);
    let _ = t.judge(behind);
    // The write is refused with the transfer's target; the call's copy and
    // the two calls answer `unknown`, which names no server.
    assert_eq!(
        t.drop_batch(7),
        [
            (refused(w, MOVED), Some(7)),
            (refused(copy, UNKNOWN), None),
            (refused(gone, UNKNOWN), None),
            (refused(behind, UNKNOWN), None),
        ]
    );
    // They left: the take hands up the call whose take record was
    // appended, and no other.
    assert_eq!(t.take(), [(1, 3, 2)]);
    // The log end is built again without the batch, so the mark is the
    // first call's number and the next is free: the same call sent again is
    // taken, and goes up.
    assert_eq!(t.end().0, 1);
    let sent_again = call("c", 2);
    assert!(t.judge(sent_again).is_empty());
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Call, Some(2), 2)]);
    assert_eq!(t.take(), [(2, 3, 2)]);
    // A loss answers the two that run, and not the two that left.
    assert_eq!(t.lose(), [refused(stays, UNKNOWN), refused(sent_again, UNKNOWN)]);
}

#[test]
fn a_call_not_yet_handed_up_whose_batch_drops_never_goes_up() {
    let mut t = T::new(2);
    let (kept, gone) = (call("a", 1), call("b", 2));
    let _ = t.judge(kept);
    t.seal_append();
    // A copy of the call that stays waits on its take record, appended.
    let copy = kept.copy(1);
    let _ = t.judge(copy);
    let _ = t.judge(gone);
    let _ = t.seal();
    assert_eq!(t.drop_batch(7), [(refused(gone, UNKNOWN), None)]);
    assert_eq!(t.waiting(), [skipped(copy)], "the copy waits through the drop");
    assert_eq!(t.take(), [(1, 3, 2)], "the call that stays goes up; the one that left does not");
    // The commit of its take record answers the copy `skipped`, and the
    // call itself nothing: its answer is its run's, which a hand-in ends.
    assert_eq!(t.commit(1), [skipped(copy)]);
    assert_eq!(t.lose(), [refused(kept, UNKNOWN)]);
}

#[cfg(feature = "tally")]
#[test]
fn the_running_calls_room_is_used_again() {
    let mut t = T::new(2);
    let mut room = 0;
    // Each call is on a row, and so a partition, of its own: forty calls
    // of one stream run at once.
    let rows: Vec<&'static str> = (1..=40).map(|n| &*Box::leak(format!("a{n}").into_boxed_str())).collect();
    for term in 2..6 {
        for (row, n) in rows.iter().zip(1..) {
            let _ = t.judge(call(row, n));
        }
        assert_eq!(t.take().len(), 40);
        if term == 2 {
            room = t.g.room().calls;
            assert!(room > 0, "the running calls hold room");
        }
        assert_eq!(t.g.room().calls, room, "term {term}: the same calls again take no more room");
        assert_eq!(t.lose().len(), 40);
        t.gain(term + 1, &[]);
    }
    assert_eq!(t.g.tally().calls_taken, 160);
}

#[test]
fn a_root_call_and_a_call_on_a_copy_that_leads_in_no_term_panic() {
    let text = |r: std::thread::Result<()>| {
        let p = r.expect_err("it panics");
        p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string())).unwrap()
    };
    let mut none = Vec::new();
    put_steps(&mut none, &[]);
    let root = CallAsk {
        reply: Reply::default(),
        stream: 1,
        number: 1,
        floor: 0,
        copy: 0,
        before: 0,
        rows: Reader::new(&none).steps().unwrap(),
    };
    let mut t = T::new(2);
    let why = text(catch_unwind(AssertUnwindSafe(|| t.step(Input::Call(root)))));
    assert!(why.contains("a root call"), "{why}");
    let rows = call("a", 1).rows();
    let ask = CallAsk { rows: Reader::new(&rows).steps().unwrap(), ..root };
    let mut f = T::follower();
    let why = text(catch_unwind(AssertUnwindSafe(|| f.step(Input::Call(ask)))));
    assert!(why.contains("leads in no term"), "{why}");
}

#[test]
fn a_call_whose_row_steps_were_walked_panics_and_changes_nothing() {
    // The judge reads a call's slot and its partition's name from the next
    // step of its row steps (`CallAsk.rows`). So the list must not have
    // been walked: walked by one step, the row would be read as the
    // partition, and the call taken on the wrong one, with no fault shown.
    // The door panics on a walked list, before anything changes. It says
    // so by name also when no step is left, where the root call's panic
    // would mislead.
    let text = |r: std::thread::Result<()>| {
        let p = r.expect_err("it panics");
        p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string())).unwrap()
    };
    let c = call("a", 1);
    let rows = c.rows();
    let whole = Reader::new(&rows).steps().unwrap();
    assert_eq!(whole.left(), 2, "the partition, then the row");
    let ask = CallAsk { reply: c.reply(), stream: 1, number: 1, floor: 0, copy: 0, before: 0, rows: whole };
    let mut t = T::new(2);
    for by in 1..=2 {
        let mut walked = whole;
        for _ in 0..by {
            walked.next();
        }
        let walked = CallAsk { rows: walked, ..ask };
        let why = text(catch_unwind(AssertUnwindSafe(|| t.step(Input::Call(walked)))));
        assert!(why.contains("not yet walked"), "walked by {by}: {why}");
        assert_eq!((t.g.open().1, t.end().0), (0, 0), "walked by {by}: no record, and no mark");
        assert!(t.take().is_empty(), "walked by {by}: no call runs");
    }
    // The same call with its list whole is taken.
    assert!(t.judge(c).is_empty());
    assert_eq!((t.g.open().1, t.end().0), (1, 1), "the take record, and the call's number at the mark");
    assert_eq!(t.take(), [(1, 3, 2)]);
}
