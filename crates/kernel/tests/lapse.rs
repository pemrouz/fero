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

extern crate alloc;

use kernel::{Answer, CallAsk, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply};
use wire::answer::LAPSED;
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::batch::read;
use wire::change::{put_steps, Step, Type};
use wire::record::{put_outcome_record, Body, Numbers, Outcome, HAS_MARK, MARK_STREAM};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;

const OPTS: GroupOpts =
    GroupOpts { resource: [7; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's codes a loss and a drop give.
const UNKNOWN: u8 = 91;
const NO_LEADER: u8 = 140;

/// The session the tests lapse, another, and a deriver reader's stream
/// with the session's low bits.
const S: u64 = 1;
const OTHER: u64 = 2;
const READER: u64 = MARK_STREAM | S;

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_LAPSE_TEST_OFF";

/// Every rule on, then, in a copy of this binary, the one its caller names
/// off.
fn group(o: &GroupOpts) -> Group {
    let g = common::group(o);
    #[cfg(feature = "switch")]
    if let Some(id) = std::env::var_os(OFF) {
        rule::switch_off(id.to_str().unwrap());
    }
    g
}

/// One attempt: a whole-row set of 7 on `[part, row]`, or a call on that
/// path; its stream, number, number before and copy. `marked`: a deriver's
/// marked write, bit 6 of its kind byte set.
#[derive(Clone, Copy, Debug)]
struct A {
    call: bool,
    marked: bool,
    part: &'static str,
    row: &'static str,
    stream: u64,
    number: u64,
    before: u64,
    copy: u64,
}

fn set(row: &'static str, number: u64) -> A {
    A { call: false, marked: false, part: "p", row, stream: S, number, before: number - 1, copy: 0 }
}

fn call(row: &'static str, number: u64) -> A {
    A { call: true, ..set(row, number) }
}

impl A {
    fn copy(self, copy: u64) -> A {
        A { copy, ..self }
    }
    fn before(self, before: u64) -> A {
        A { before, ..self }
    }
    fn stream(self, stream: u64) -> A {
        A { stream, ..self }
    }
    fn marked(self) -> A {
        A { marked: true, ..self }
    }
    fn part(self, part: &'static str) -> A {
        A { part, ..self }
    }
    fn reply(&self) -> Reply {
        Reply { link: 3, tag: 4, ask: self.number, session: 1 }
    }
    fn rows(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_steps(&mut out, &[Step::Text(self.part), Step::Text(self.row)]);
        out
    }
}

/// An answer, as a test reads it: the ask's number, its copy, its code and
/// whether it has a version.
type Said = (u64, u64, u8, bool);

fn said(a: &Answer) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.is_some())
}

fn lapsed(a: A) -> Said {
    (a.number, a.copy, LAPSED, false)
}

fn done(a: A) -> Said {
    (a.number, a.copy, 0, true)
}

/// One group on one copy, and every entry in its log.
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

    /// A copy that leads in term 1, with nothing to fold.
    fn new() -> T {
        let mut t = T::follower();
        t.gain(1, &[]);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    fn feed(&mut self, session: u64) {
        self.step(Input::Lapsed { session });
        assert!(self.fx.answers.is_empty(), "a feed answers nothing");
    }

    /// Gives `a` through the door: the answers that went at once.
    fn judge(&mut self, a: A) -> Vec<Said> {
        if !a.call {
            return self.judge_all(&[a]);
        }
        let rows = a.rows();
        let ask = CallAsk {
            reply: a.reply(),
            stream: a.stream,
            number: a.number,
            floor: 0,
            copy: a.copy,
            before: a.before,
            rows: Reader::new(&rows).steps().unwrap(),
        };
        self.step(Input::Call(ask));
        self.now()
    }

    /// Gives the writes `asks` through the door in one step: the answers
    /// that went at once.
    fn judge_all(&mut self, asks: &[A]) -> Vec<Said> {
        let mut value = Vec::new();
        put_value(&mut value, &Value::Int(7));
        let all: Vec<Vec<u8>> = asks
            .iter()
            .map(|a| {
                let mut bytes = Vec::new();
                let rows = [Step::Text(a.part), Step::Text(a.row)];
                put_ask_write(&mut bytes, Type::Update, &rows, &[], None, Some(&value), Guard::None);
                if a.marked {
                    bytes[0] |= HAS_MARK;
                }
                bytes
            })
            .collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&all)
            .map(|(a, bytes)| {
                let write = Reader::new(bytes).ask_write(&mut keys).unwrap();
                let parts = AskParts {
                    stream: a.stream,
                    number: a.number,
                    floor: 0,
                    copy: a.copy,
                    before: a.before,
                    count: 1,
                    item: Item::Write(write),
                };
                kernel::Ask { reply: a.reply(), parts }
            })
            .collect();
        self.step(Input::Asks(&list));
        self.now()
    }

    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a)));
        out
    }

    fn records(&self) -> u32 {
        self.g.open().1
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

    /// The open batch sealed: its bytes.
    fn seal(&mut self) -> Vec<u8> {
        self.step(Input::Seal { clock: 1 });
        core::mem::take(&mut self.fx.batch)
    }

    /// The open batch sealed and appended as the next entry: its index.
    fn seal_append(&mut self) -> u64 {
        let data = self.seal();
        assert!(!data.is_empty(), "a test seals a batch that holds records");
        let index = self.log.last().map_or(1, |e| e.0 + 1);
        let term = self.term.expect("a copy that appends leads");
        self.step(Input::Appended { index, term });
        self.log.push((index, term, data));
        index
    }

    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.step(Input::Committed { index });
        self.now()
    }

    /// Entry `index` of `log` applied here.
    fn apply_from(&mut self, log: &[(u64, u64, Vec<u8>)], index: u64) {
        let (i, term, data) = log.iter().find(|e| e.0 == index).unwrap().clone();
        self.step(Input::Apply(Entry { index: i, term, data: &data }));
        if !self.log.iter().any(|e| e.0 == i) {
            self.log.push((i, term, data));
        }
    }

    fn apply(&mut self, index: u64) {
        let log = self.log.clone();
        self.apply_from(&log, index);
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
}

/// The one record of a sealed batch, read strictly: its numbers, its row
/// and its outcome; and its bytes are those `wire` writes for them.
fn the_end(data: &[u8], a: A) {
    let batch = read(data, &mut Keys::new()).expect("the batch reads strictly");
    assert_eq!(batch.count(), 1);
    let rec = batch.records().next().unwrap();
    let rows = a.rows();
    let steps = Reader::new(&rows).steps().unwrap();
    let numbers = Numbers { stream: a.stream, number: a.number, floor: 0 };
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
    let mut t = T::new();
    t.feed(S);
    let a = set("x", 1);
    assert_eq!(t.judge(a), [], "the answer waits for the end's commit");
    assert_eq!(t.waiting(), [lapsed(a)]);
    assert_eq!(t.records(), 1, "a first send's end is logged");
    assert!(matches!(t.mark(S), None | Some(0)), "the end raises no mark");
    // The judgement names the mark as it stands (found at L1's review).
    #[cfg(feature = "tally")]
    assert_eq!(t.fx.judged.iter().map(|j| j.mark).collect::<Vec<_>>(), [0]);
    let data = t.seal();
    the_end(&data, a);
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 1, term });
    t.log.push((1, term, data));
    assert_eq!(t.commit(1), [lapsed(a)]);
    t.apply(1);
    assert!(matches!(t.mark(S), None | Some(0)), "the apply raises no mark");
}

/// The row both bites run: every kind of later attempt is `lapsed`, and
/// rests on the log end until the end commits.
#[test]
fn every_later_attempt_is_lapsed_never_gap_or_done_and_waits_for_the_end() {
    let mut t = T::new();
    let first = set("x", 1);
    assert_eq!(t.judge(first), []);
    let i = t.seal_append();
    assert_eq!(t.commit(i), [done(first)]);
    t.apply(i);
    t.feed(S);
    // Number 3 says 2 came before it, but the mark is 1: past a missing
    // number, it ends the session, never `gap`.
    let end = set("x", 3).before(2);
    assert_eq!(t.judge(end), []);
    assert_eq!(t.records(), 1);
    let later = [end.copy(1), set("y", 2), set("x", 4).before(3), set("x", 9).before(5)];
    for a in later {
        assert_eq!(t.judge(a), [], "{a:?} waits for the end");
    }
    assert_eq!(t.records(), 1, "no attempt after the end is logged");
    // A copy of the attempt taken before the feed is a repeat: its kept
    // answer.
    assert_eq!(t.judge(first.copy(1)), [done(first.copy(1))]);
    let mut want = vec![lapsed(end)];
    want.extend(later.iter().map(|&a| lapsed(a)));
    assert_eq!(t.waiting(), want);
    let i = t.seal_append();
    assert_eq!(t.commit(i), want, "each goes with the end's commit, in the order judged");
    t.apply(i);
    // With the end committed, a later attempt goes at once.
    let last = set("x", 10).before(9);
    assert_eq!(t.judge(last), [lapsed(last)]);
    assert_eq!((t.records(), t.waiting()), (0, vec![]));
}

#[test]
fn a_call_of_a_fed_session_is_ended_as_a_write_is() {
    let mut t = T::new();
    t.feed(S);
    let c = call("a", 1);
    assert_eq!(t.judge(c), []);
    assert_eq!(t.waiting(), [lapsed(c)]);
    let data = t.seal();
    the_end(&data, c);
    let term = t.term.unwrap();
    t.step(Input::Appended { index: 1, term });
    t.log.push((1, term, data));
    assert_eq!(t.commit(1), [lapsed(c)]);
    t.step(Input::Take);
    assert!(t.fx.calls.is_empty(), "no call goes up");
    // A later call is refused with no record.
    let next = call("b", 2);
    assert_eq!(t.judge(next), [lapsed(next)]);
}

#[test]
fn another_session_and_a_deriver_readers_stream_pass_by() {
    let mut t = T::new();
    t.feed(S);
    let other = set("x", 1).stream(OTHER);
    assert_eq!(t.judge(other), []);
    assert_eq!(t.waiting(), [done(other)], "another session's write is taken");
    let i = t.seal_append();
    assert_eq!(t.commit(i), [done(other)]);
    t.apply(i);
    // A deriver's marked write, in a reader's stream with the session's
    // low bits: no lease binds it, so it is taken.
    let reader = set("r", 5 * 256 + 1).stream(READER).marked().before(0);
    assert_eq!(t.judge(reader), []);
    assert_eq!((t.records(), t.waiting()), (1, vec![done(reader)]));
}

#[test]
#[should_panic(expected = "a deriver reader's, which has no lease")]
fn a_feed_of_a_deriver_readers_stream_panics() {
    let mut t = T::new();
    t.feed(READER);
}

/// The slot leader's own stream, in which a handler's writes go, has no
/// lease either (L1's pick 2; found at L1's review).
#[test]
#[should_panic(expected = "the slot leader's own, which has no lease")]
fn a_feed_of_the_slot_leaders_own_stream_panics() {
    let mut t = T::new();
    t.feed(0);
}

/// A session's streams in every slot of the group are one session (L1's
/// pick 2): an end in one slot ends its attempts in the other.
#[test]
fn an_end_in_one_slot_ends_the_session_in_every_slot() {
    let home = slot_of(b"p", 1);
    let far = ["q", "r", "s", "t", "u", "v"].into_iter().find(|p| slot_of(p.as_bytes(), 1) != home).unwrap();
    let mut t = T::new();
    t.feed(S);
    let end = set("x", 1);
    assert_eq!(t.judge(end), []);
    let there = set("x", 2).part(far);
    assert_eq!(t.judge(there), []);
    assert_eq!((t.records(), t.waiting()), (1, vec![lapsed(end), lapsed(there)]), "no second end in the other slot");
}

/// Several asks in one step are judged as if one at a time: the end, then
/// another session's take, then a later attempt of the ended session.
#[test]
fn asks_in_one_step_meet_the_check_in_order() {
    let mut t = T::new();
    t.feed(S);
    let (end, other, later) = (set("x", 1), set("x", 1).stream(OTHER), set("y", 2));
    assert_eq!(t.judge_all(&[end, other, later]), []);
    assert_eq!(t.records(), 2, "the end and the other session's take");
    let want = vec![lapsed(end), done(other), lapsed(later)];
    assert_eq!(t.waiting(), want);
    let i = t.seal_append();
    assert_eq!(t.commit(i), want);
}

/// A drop folds the tail again: an end in an earlier batch, appended and
/// not committed, is found again, so no second end is logged.
#[test]
fn a_drop_folds_an_end_in_an_earlier_batch_again() {
    let mut t = T::new();
    t.feed(S);
    let end = set("x", 1);
    t.judge(end);
    let i = t.seal_append();
    let other = set("x", 1).stream(OTHER);
    t.judge(other);
    t.seal();
    let tail = t.log.clone();
    let entries: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
    t.step(Input::Dropped { target: None, tail: &entries });
    assert_eq!(t.now(), [(1, 0, NO_LEADER, false)], "the other session's take went with its batch");
    let later = set("x", 2);
    assert_eq!(t.judge(later), []);
    assert_eq!((t.records(), t.waiting()), (0, vec![lapsed(end), lapsed(later)]));
    assert_eq!(t.commit(i), [lapsed(end), lapsed(later)]);
}

#[test]
fn a_follower_that_applies_the_end_refuses_once_it_leads() {
    let mut a = T::new();
    a.feed(S);
    // Past a missing number 1.
    let end = set("x", 2).before(1);
    a.judge(end);
    let i = a.seal_append();
    a.commit(i);
    // The follower was fed too; the end applies from its bytes.
    let mut b = T::follower();
    b.feed(S);
    b.apply_from(&a.log, i);
    b.gain(2, &[]);
    // The number below the end's, never taken: no mark was raised.
    let below = set("y", 1);
    let next = set("x", 3).before(2);
    assert_eq!(b.judge(below), [lapsed(below)], "ended: no second end");
    assert_eq!(b.judge(next), [lapsed(next)]);
    assert_eq!(b.records(), 0);
    // The leader's own apply, from its tail rows, holds through a loss.
    a.apply(i);
    a.lose();
    a.gain(2, &[]);
    assert_eq!(a.judge(below), [lapsed(below)]);
    assert_eq!(a.judge(next), [lapsed(next)]);
    assert_eq!(a.records(), 0);
}

#[test]
fn a_replay_ends_it_again_with_no_feed() {
    let mut a = T::new();
    let first = set("x", 1);
    a.judge(first);
    let i = a.seal_append();
    a.commit(i);
    a.feed(S);
    // Past a missing number 2.
    let end = set("x", 3).before(2);
    a.judge(end);
    let j = a.seal_append();
    a.commit(j);
    // A fresh copy replays the log, as a server back from a crash does,
    // before Node feeds it again.
    let mut r = T::follower();
    r.commit(j);
    r.apply_from(&a.log, i);
    r.apply_from(&a.log, j);
    r.gain(2, &[]);
    assert_eq!(r.mark(S), Some(1), "the take's mark; the end raises none");
    assert_eq!(r.judge(first.copy(1)), [done(first.copy(1))], "the take before the end keeps its answer");
    let below = set("y", 2);
    assert_eq!(r.judge(below), [lapsed(below)], "below the end's number, never taken");
    let later = set("x", 4).before(3);
    assert_eq!(r.judge(later), [lapsed(later)]);
    let again = end.copy(1);
    assert_eq!(r.judge(again), [lapsed(again)], "the end's own attempt again");
}

#[test]
fn a_gain_folds_an_end_still_in_the_tail() {
    let mut a = T::new();
    a.feed(S);
    // Past a missing number 1.
    let end = set("x", 2).before(1);
    a.judge(end);
    let i = a.seal_append();
    // Not committed. A copy never fed gains with the end in its tail.
    let mut b = T::follower();
    b.gain(2, &a.log);
    // Below the end's number and never taken: no mark was folded.
    let below = set("y", 1);
    assert_eq!(b.judge(below), [], "it rests on the end's entry");
    assert_eq!((b.records(), b.waiting()), (0, vec![lapsed(below)]));
    assert_eq!(b.commit(i), [lapsed(below)]);
}

/// The loss half cannot tell the loss's reset from the next gain's, which
/// empties the log end's layer too: it holds the two together.
#[test]
fn a_loss_and_a_drop_forget_an_end_that_never_committed() {
    let mut t = T::new();
    t.feed(S);
    let end = set("x", 1);
    t.judge(end);
    assert_eq!(t.lose(), [(1, 0, UNKNOWN, false)]);
    t.gain(2, &[]);
    // The end went with the open batch: the session ends again, here by a
    // call, whose answer is a copy of a call's: `unknown` at a drop.
    let c = call("a", 2);
    assert_eq!(t.judge(c), []);
    assert_eq!(t.records(), 1, "a second end is logged");
    t.seal();
    t.step(Input::Dropped { target: None, tail: &[] });
    assert_eq!(t.now(), [(2, 0, UNKNOWN, false)]);
    // The drop forgot it too: a write ends it again, its answer
    // `no-leader` at the next drop.
    let again = end.copy(1);
    assert_eq!(t.judge(again), []);
    assert_eq!(t.records(), 1, "the session ends again after the drop");
    t.seal();
    t.step(Input::Dropped { target: None, tail: &[] });
    assert_eq!(t.now(), [(1, 1, NO_LEADER, false)]);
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

/// Runs `test` in a copy of this binary with `id` switched off, and wants
/// it to fail.
#[cfg(feature = "switch")]
fn bites(id: &str, test: &str) {
    if std::env::var_os(OFF).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--test-threads", "1"])
        .env(OFF, id)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 1 failed;"), "the copy with {id} off:\n{text}");
}
