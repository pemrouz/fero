//! A session's lapse in a group (DESIGN 6, stage L; V5-54), as step L1
//! builds it, through the door:
//!
//! - a fed session's first attempt past its repeats ends it: a record of
//!   the refusal outcome with code 60 and the attempt's numbers, logged on
//!   a first send too, its answer `lapsed` once the record commits;
//! - every later attempt of the session not taken before the end, a later
//!   copy of the end's own attempt, one numbered below it and never taken,
//!   and one past a missing number among them, is `lapsed`, with no
//!   record, never `gap` and never `done`, its answer resting on the log
//!   end (`client-sessions.9`); a copy of an attempt taken before the end
//!   is a repeat and keeps its answer;
//! - a call of a fed session is ended as a write is, its answer that of a
//!   copy of a call;
//! - another session, and a deriver reader's stream, pass by;
//! - a copy that applies the end, from its bytes or from its tail rows,
//!   or replays it, refuses the session once it leads, fed or not; a gain
//!   folds an end still in the tail; a loss and a drop forget an end that
//!   never committed.
//!
//! No world of the simulator feeds a lapse, so `client-sessions.5` and
//! `.9` are each held here with their switch off (DESIGN 4.3), by a copy
//! of this binary. A step with nothing fed allocates nothing: gate 12's
//! `tests/alloc.rs` judges its asks through the check.

use kernel::{EndItem, Input};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::answer::LAPSED;
use wire::batch::read;
use wire::code::{NO_LEADER, UNKNOWN};
use wire::record::{put_outcome_record, Body, Numbers, Outcome, MARK_STREAM};
use wire::value::Value;
use wire::{Keys, Reader};

mod common;
use common::ask::{ask, other_part, Ask, What};
use common::bench::{Bench, Said};

/// The session the tests lapse, another, and a deriver reader's stream
/// with the session's low bits.
const S: u64 = 1;
const OTHER: u64 = 2;
const READER: u64 = MARK_STREAM | S;

/// A leader of term 1. The judge reads no batch still held here, so none
/// is lent to it, and one that began to would panic.
fn lead() -> Bench {
    Bench { door: false, ..Bench::lead(1) }
}

/// A follower, its judge lent no batch as [`lead`]'s is not.
fn follower() -> Bench {
    Bench { door: false, ..Bench::follower() }
}

/// One attempt: a whole-row set of 7 on `["p", row]`, numbered `number`.
fn set(row: &str, number: u64) -> Ask {
    ask(row, &[], What::Set(Value::Int(7))).stream(S).numbered(number)
}

fn call(row: &str, number: u64) -> Ask {
    Ask { what: What::Call, ..set(row, number) }
}

fn lapsed(a: &Ask) -> Said {
    a.refused(LAPSED)
}

impl Bench {
    fn feed(&mut self, session: u64) {
        self.step(Input::Lapsed { session });
        assert!(self.fx.answers.is_empty(), "a feed answers nothing");
    }

    /// The session's mark at the log end, if it has one.
    fn mark(&self, stream: u64) -> Option<u64> {
        let mut found = None;
        self.g.log_end(&self.c, &mut |e| {
            if let EndItem::Mark { stream: s, mark, .. } = e {
                if s == stream {
                    found = Some(mark);
                }
            }
        });
        found
    }
}

/// The one record of a sealed batch, read strictly: its numbers, its row
/// and its outcome; and its bytes are those `wire` writes for them.
fn the_end(data: &[u8], a: &Ask) {
    let batch = read(data, &mut Keys::new()).expect("the batch reads strictly");
    assert_eq!(batch.count(), 1);
    let rec = batch.records().next().unwrap();
    let rows = a.rows();
    let steps = Reader::new(&rows).steps().unwrap();
    let numbers = Numbers { stream: a.stream, number: a.number.unwrap(), floor: 0 };
    let mut want = Vec::new();
    put_outcome_record(&mut want, rec.seq, &numbers, &steps, Outcome::Refusal(LAPSED));
    assert_eq!(rec.bytes, want, "the end is the refusal outcome with code 60");
    assert!(
        matches!(rec.body, Body::Outcome { outcome: Outcome::Refusal(LAPSED), numbers: n, .. } if n == numbers),
        "{:?}",
        rec.body
    );
}

#[test]
fn a_fed_sessions_first_send_ends_it_logged_with_its_answer_at_the_commit() {
    let mut t = lead();
    t.feed(S);
    let a = set("x", 1);
    assert_eq!(t.judge(&a), [], "the answer waits for the end's commit");
    assert_eq!(t.waiting(), [lapsed(&a)]);
    assert_eq!(t.count(), 1, "a first send's end is logged");
    assert!(matches!(t.mark(S), None | Some(0)), "the end raises no mark");
    // The judgement names the mark as it stands (found at L1's review).
    #[cfg(feature = "tally")]
    assert_eq!(t.fx.judged.iter().map(|j| j.mark).collect::<Vec<_>>(), [0]);
    let data = t.seal();
    the_end(&data, &a);
    t.place();
    assert_eq!(t.commit(1), [lapsed(&a)]);
    t.apply(1);
    assert!(matches!(t.mark(S), None | Some(0)), "the apply raises no mark");
}

/// The row both bites run: every kind of later attempt is `lapsed`, and
/// rests on the log end until the end commits.
#[test]
fn every_later_attempt_is_lapsed_never_gap_or_done_and_waits_for_the_end() {
    let mut t = lead();
    let first = set("x", 1);
    assert_eq!(t.judge(&first), []);
    let i = t.append();
    assert_eq!(t.commit(i), [first.done(1)]);
    t.apply(i);
    t.feed(S);
    // Number 3 says 2 came before it, but the mark is 1: past a missing
    // number, it ends the session, never `gap`.
    let end = set("x", 3).before(2);
    assert_eq!(t.judge(&end), []);
    assert_eq!(t.count(), 1);
    let later = [end.copy(1), set("y", 2), set("x", 4).before(3), set("x", 9).before(5)];
    for a in &later {
        assert_eq!(t.judge(a), [], "{a:?} waits for the end");
    }
    assert_eq!(t.count(), 1, "no attempt after the end is logged");
    // A copy of the attempt taken before the feed is a repeat: its kept
    // answer.
    assert_eq!(t.judge(&first.copy(1)), [first.copy(1).done(1)]);
    let mut want = vec![lapsed(&end)];
    want.extend(later.iter().map(lapsed));
    assert_eq!(t.waiting(), want);
    let i = t.append();
    assert_eq!(t.commit(i), want, "each goes with the end's commit, in the order judged");
    t.apply(i);
    // With the end committed, a later attempt goes at once.
    let last = set("x", 10).before(9);
    assert_eq!(t.judge(&last), [lapsed(&last)]);
    assert_eq!((t.count(), t.waiting()), (0, vec![]));
}

#[test]
fn a_call_of_a_fed_session_is_ended_as_a_write_is() {
    let mut t = lead();
    t.feed(S);
    let c = call("a", 1);
    assert_eq!(t.judge(&c), []);
    assert_eq!(t.waiting(), [lapsed(&c)]);
    let data = t.seal();
    the_end(&data, &c);
    t.place();
    assert_eq!(t.commit(1), [lapsed(&c)]);
    assert!(t.take().is_empty(), "no call goes up");
    // A later call is refused with no record.
    let next = call("b", 2);
    assert_eq!(t.judge(&next), [lapsed(&next)]);
}

#[test]
fn another_session_and_a_deriver_readers_stream_pass_by() {
    let mut t = lead();
    t.feed(S);
    let other = set("x", 1).stream(OTHER);
    assert_eq!(t.judge(&other), []);
    assert_eq!(t.waiting(), [other.done(1)], "another session's write is taken");
    let i = t.append();
    assert_eq!(t.commit(i), [other.done(1)]);
    t.apply(i);
    // A deriver's marked write, in a reader's stream with the session's
    // low bits: no lease binds it, so it is taken.
    let reader = set("r", 5 * 256 + 1).stream(READER).marked().before(0);
    assert_eq!(t.judge(&reader), []);
    assert_eq!((t.count(), t.waiting()), (1, vec![reader.done(2)]));
}

#[test]
#[should_panic(expected = "a deriver reader's, which has no lease")]
fn a_feed_of_a_deriver_readers_stream_panics() {
    let mut t = lead();
    t.feed(READER);
}

/// The slot leader's own stream, in which a handler's writes go, has no
/// lease either (L1's pick 2; found at L1's review).
#[test]
#[should_panic(expected = "the slot leader's own, which has no lease")]
fn a_feed_of_the_slot_leaders_own_stream_panics() {
    let mut t = lead();
    t.feed(0);
}

/// A session's streams in every slot of the group are one session (L1's
/// pick 2): an end in one slot ends its attempts in the other.
#[test]
fn an_end_in_one_slot_ends_the_session_in_every_slot() {
    let mut t = lead();
    t.feed(S);
    let end = set("x", 1);
    assert_eq!(t.judge(&end), []);
    let there = set("x", 2).part(other_part());
    assert_eq!(t.judge(&there), []);
    assert_eq!((t.count(), t.waiting()), (1, vec![lapsed(&end), lapsed(&there)]), "no second end in the other slot");
}

/// Several asks in one step are judged as if one at a time: the end, then
/// another session's take, then a later attempt of the ended session.
#[test]
fn asks_in_one_step_meet_the_check_in_order() {
    let mut t = lead();
    t.feed(S);
    let (end, other, later) = (set("x", 1), set("x", 1).stream(OTHER), set("y", 2));
    t.asks(&[end.clone(), other.clone(), later.clone()]);
    assert_eq!(t.now(), []);
    assert_eq!(t.count(), 2, "the end and the other session's take");
    let want = vec![lapsed(&end), other.done(2), lapsed(&later)];
    assert_eq!(t.waiting(), want);
    let i = t.append();
    assert_eq!(t.commit(i), want);
}

/// A drop folds the tail again: an end in an earlier batch, appended and
/// not committed, is found again, so no second end is logged.
#[test]
fn a_drop_folds_an_end_in_an_earlier_batch_again() {
    let mut t = lead();
    t.feed(S);
    let end = set("x", 1);
    t.judge(&end);
    let i = t.append();
    let other = set("x", 1).stream(OTHER);
    t.judge(&other);
    t.seal();
    assert_eq!(t.drop_batch(None), [other.refused(NO_LEADER)], "the other session's take went with its batch");
    let later = set("x", 2);
    assert_eq!(t.judge(&later), []);
    assert_eq!((t.count(), t.waiting()), (0, vec![lapsed(&end), lapsed(&later)]));
    assert_eq!(t.commit(i), [lapsed(&end), lapsed(&later)]);
}

#[test]
fn a_follower_that_applies_the_end_refuses_once_it_leads() {
    let mut a = lead();
    a.feed(S);
    // Past a missing number 1.
    let end = set("x", 2).before(1);
    a.judge(&end);
    let i = a.append();
    a.commit(i);
    // The follower was fed too; the end applies from its bytes.
    let mut b = follower();
    b.feed(S);
    b.log = a.log.clone();
    b.apply(i);
    b.gain(2);
    // The number below the end's, never taken: no mark was raised.
    let below = set("y", 1);
    let next = set("x", 3).before(2);
    assert_eq!(b.judge(&below), [lapsed(&below)], "ended: no second end");
    assert_eq!(b.judge(&next), [lapsed(&next)]);
    assert_eq!(b.count(), 0);
    // The leader's own apply, from its tail rows, holds through a loss.
    a.apply(i);
    a.lose();
    a.gain(2);
    assert_eq!(a.judge(&below), [lapsed(&below)]);
    assert_eq!(a.judge(&next), [lapsed(&next)]);
    assert_eq!(a.count(), 0);
}

#[test]
fn a_replay_ends_it_again_with_no_feed() {
    let mut a = lead();
    let first = set("x", 1);
    a.judge(&first);
    let i = a.append();
    a.commit(i);
    a.feed(S);
    // Past a missing number 2.
    let end = set("x", 3).before(2);
    a.judge(&end);
    let j = a.append();
    a.commit(j);
    // A fresh copy replays the log, as a server back from a crash does,
    // before Node feeds it again.
    let mut r = follower();
    r.commit(j);
    r.log = a.log.clone();
    r.apply(i);
    r.apply(j);
    r.gain(2);
    assert_eq!(r.mark(S), Some(1), "the take's mark; the end raises none");
    assert_eq!(r.judge(&first.copy(1)), [first.copy(1).done(1)], "the take before the end keeps its answer");
    let below = set("y", 2);
    assert_eq!(r.judge(&below), [lapsed(&below)], "below the end's number, never taken");
    let later = set("x", 4).before(3);
    assert_eq!(r.judge(&later), [lapsed(&later)]);
    let again = end.copy(1);
    assert_eq!(r.judge(&again), [lapsed(&again)], "the end's own attempt again");
}

#[test]
fn a_gain_folds_an_end_still_in_the_tail() {
    let mut a = lead();
    a.feed(S);
    // Past a missing number 1.
    let end = set("x", 2).before(1);
    a.judge(&end);
    let i = a.append();
    // Not committed. A copy never fed gains with the end in its tail.
    let mut b = follower();
    b.log = a.log.clone();
    b.gain(2);
    // Below the end's number and never taken: no mark was folded.
    let below = set("y", 1);
    assert_eq!(b.judge(&below), [], "it rests on the end's entry");
    assert_eq!((b.count(), b.waiting()), (0, vec![lapsed(&below)]));
    assert_eq!(b.commit(i), [lapsed(&below)]);
}

/// The loss half cannot tell the loss's reset from the next gain's, which
/// empties the log end's layer too: it holds the two together.
#[test]
fn a_loss_and_a_drop_forget_an_end_that_never_committed() {
    let mut t = lead();
    t.feed(S);
    let end = set("x", 1);
    t.judge(&end);
    assert_eq!(t.lose(), [end.refused(UNKNOWN)]);
    t.gain(2);
    // The end went with the open batch: the session ends again, here by a
    // call, whose answer is a copy of a call's: `unknown` at a drop.
    let c = call("a", 2);
    assert_eq!(t.judge(&c), []);
    assert_eq!(t.count(), 1, "a second end is logged");
    t.seal();
    assert_eq!(t.drop_batch(None), [c.refused(UNKNOWN)]);
    // The drop forgot it too: a write ends it again, its answer
    // `no-leader` at the next drop.
    let again = end.copy(1);
    assert_eq!(t.judge(&again), []);
    assert_eq!(t.count(), 1, "the session ends again after the drop");
    t.seal();
    assert_eq!(t.drop_batch(None), [again.refused(NO_LEADER)]);
}

/// Off, the check is gone: the attempt past a missing number is `gap`.
#[cfg(feature = "switch")]
#[test]
fn client_sessions_5_off_bites() {
    bites("client-sessions.5", "every_later_attempt_is_lapsed_never_gap_or_done_and_waits_for_the_end");
    bites("client-sessions.5", "a_fed_sessions_first_send_ends_it_logged_with_its_answer_at_the_commit");
}

/// Off, an ended session's attempt is answered at once, before the end
/// has committed.
#[cfg(feature = "switch")]
#[test]
fn client_sessions_9_off_bites() {
    bites("client-sessions.9", "every_later_attempt_is_lapsed_never_gap_or_done_and_waits_for_the_end");
}
