//! How a call whose method acts alone leaves the runs: by its end, by a
//! drop and by a loss (DESIGN 2.4, 2.5, 2.7; the leader-path page's E5, E6
//! and E9), through the door. What a question is told is `tests/step.rs`.
//!
//! - the records of an end: in the slot leader's stream, each numbered by
//!   the slot's sequence with its floor that number, byte for byte what
//!   `wire` writes; a gain folds them; and an ask from outside in that
//!   stream is left out (`stream-numbers.12`);
//! - the answers: at the commit of what the end was judged on, in the
//!   order the calls were taken, each with its value; a done answer says
//!   where its step wrote (spec/METHODS.md pick 20);
//! - which calls a take hands up while others end;
//! - a drop and a loss: a call whose newest record went is `unknown`, with
//!   no value; an end on an entry appended waits for that entry's commit
//!   and no earlier one;
//! - two running calls with one link and one ask number, the caller's
//!   fault, panics;
//! - with the `tally` feature, the room of the values kept for ends that
//!   wait, which is used again.

use kernel::judge::FORBIDDEN;
use kernel::EndItem;
use wire::batch::read;
use wire::code::{GAP, MOVED, UNKNOWN};
use wire::record::{put_change_record, Body, Numbers};
use wire::slot::slot_of;
use wire::step::said;
use wire::value::Value;
use wire::{Keys, Reader, Version};

mod common;
use common::ask::{add, ask, set, v, Ask, What, P};
use common::bench::{Bench, Said, FIRST};
use common::panic_text;

/// A call's token: its link and its ask's number.
type Call = (u32, u64);

/// A stream at the log end: its mark, and each number it keeps an answer
/// for, with the answer's code and version.
type StreamEnd = (u64, Vec<(u64, u8, Option<Version>)>);

const NOTHING: Value = Value::Undefined;

/// The partition a test's call on `row` goes to: one of its own, in `P`'s
/// slot. While a call of a stream to a partition runs, a later ask of that
/// stream to that partition is refused `retry` (`stream-numbers.16`), and
/// every call and plain write here is in stream 1.
fn call_part(row: &str) -> String {
    let mut own = (0u32..).map(|n| format!("{row}@{n}"));
    own.find(|part| slot_of(part.as_bytes(), 1) == slot()).expect("some partition falls in each slot")
}

/// The slot of `P`, and of every partition here but where a test says so.
fn slot() -> u16 {
    slot_of(P.as_bytes(), 1)
}

/// Refused by `code`: the call `call`, or the plain write with that token.
fn refused((link, ask): Call, code: u8) -> Said {
    Said { link, ..common::bench::refused(ask, code) }
}

/// The plain write with this token, done at sequence `seq`.
fn done(token: Call, seq: u64) -> Said {
    Said { version: Some(seq), ..refused(token, 0) }
}

/// The answer of the call named `call`.
fn ended(call: Call, value: &Value) -> Said {
    refused(call, 0).with(value)
}

fn unknown(call: Call) -> Said {
    refused(call, UNKNOWN)
}

/// Each record of a sealed batch: its sequence, its stream, its number and
/// its floor, and whether it holds a change.
fn records(data: &[u8]) -> Vec<(u64, u64, u64, u64, bool)> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).expect("a sealed batch reads strictly");
    let of = |seq, n: Numbers, change| (seq, n.stream, n.number, n.floor, change);
    batch
        .records()
        .map(|r| match r.body {
            Body::Change { numbers, .. } => of(r.seq, numbers, true),
            Body::Outcome { numbers, .. } => of(r.seq, numbers, false),
            other => panic!("a record no test here makes: {other:?}"),
        })
        .collect()
}

impl Bench {
    /// A call on `row` of a partition of its own, in stream 1 with its next
    /// number, on link `link`: its token.
    fn call_on(&mut self, link: u32, row: &str) -> Call {
        let token = (link, self.next);
        assert!(self.call_as(token, row).is_empty(), "the call is taken, and its take answers nothing");
        token
    }

    /// The same, `token` its token: the answers at once.
    fn call_as(&mut self, token: Call, row: &str) -> Vec<Said> {
        let number = self.next;
        self.next += 1;
        let a = ask(row, &[], What::Call).part(&*call_part(row)).stream(1).numbered(number);
        self.judge(&Ask { token: Some(token), ..a })
    }

    /// A call taken, its take record through, and the call handed up.
    fn running(&mut self, row: &str) -> Call {
        let call = self.call_on(3, row);
        self.through();
        assert_eq!(self.take(), [call], "the call goes up");
        call
    }

    /// A plain set of 7 on `["p", row]`, in stream 1 with its next number,
    /// on link 1: its token.
    fn plain(&mut self, row: &str) -> Call {
        let token = (1, self.next);
        self.next += 1;
        assert!(self.outside(1, token.1, token.1 - 1, token.1, row).is_empty());
        token
    }

    /// A plain set of 7 on `["p", row]`, in `stream` with `number` and the
    /// number before `before`, on link 1 as ask `ask`: the answers at once.
    fn outside(&mut self, stream: u64, number: u64, before: u64, ask: u64, row: &str) -> Vec<Said> {
        let a = set(row, &[], Value::Int(7)).stream(stream).numbered(number).before(before);
        self.judge(&Ask { token: Some((1, ask)), ..a })
    }

    /// The end of the step of `call` with `value`, after a set of 1 on each
    /// of `rows` of the call's own partition: the answers at once.
    fn over(&mut self, (call, row): (Call, &str), value: &Value, rows: &[&str]) -> Vec<Said> {
        let part = call_part(row);
        let writes: Vec<Ask> = rows.iter().map(|r| set(r, &[], Value::Int(1)).part(&*part)).collect();
        self.end_as(call, 0, value, &writes)
    }

    /// Where each call the last step answered says its step wrote: a slot
    /// and a sequence each; none, when the answer says nothing.
    fn places(&self) -> Vec<Option<Vec<(u16, u64)>>> {
        let at = |s: kernel::Span| &self.fx.results[s.at as usize..(s.at + s.len) as usize];
        let read = |b: &[u8]| Reader::new(b).places().unwrap().map(|(slot, at)| (slot, at.seq())).collect();
        self.fx.ends.iter().map(|e| (e.places.len > 0).then(|| read(at(e.places)))).collect()
    }

    /// The slot leader's stream at the log end.
    fn own(&self) -> StreamEnd {
        let (mut mark, mut kept) = (0, Vec::new());
        self.g.log_end(&self.c, &mut |e| match e {
            EndItem::Mark { slot: s, stream: 0, mark: m } if s == u32::from(slot()) => mark = m,
            EndItem::Kept { slot: s, stream: 0, number, code, version, .. } if s == u32::from(slot()) => {
                kept.push((number, code, version));
            }
            _ => {}
        });
        kept.sort_unstable();
        (mark, kept)
    }
}

#[test]
fn an_ends_records_are_in_the_slot_leaders_stream_numbered_by_their_sequences() {
    let mut t = Bench::lead(2);
    let c = t.running("y");
    let writes = [set("a", &[], Value::Int(1)), add("a", &[], Value::Int(2))].map(|w| w.part(&*call_part("y")));
    assert!(t.end_as(c, 0, &NOTHING, &writes).is_empty());
    assert_eq!(t.waiting(), [], "none of its writes has an answer of its own");
    let data = t.seal();
    assert_eq!(records(&data), [(2, 0, 2, 2, true), (3, 0, 3, 3, true)]);
    let first = {
        let ask = writes[0].bytes();
        let mut keys = Keys::new();
        let write = Reader::new(&ask).ask_write(&mut keys).expect("a test's write reads strictly");
        let mut out = Vec::new();
        put_change_record(&mut out, 2, &Numbers { stream: 0, number: 2, floor: 2 }, &write.change);
        out
    };
    let mut keys = Keys::new();
    let logged = read(&data, &mut keys).unwrap().records().next().unwrap().bytes.to_vec();
    assert_eq!(logged, first, "byte for byte");
    // Its stream keeps the answer of the last one alone, and a gain folds
    // the same.
    t.place();
    let own = (3, vec![(3, 0, Some(v(3)))]);
    assert_eq!(t.own(), own);
    t.lose();
    t.gain(3);
    assert_eq!(t.own(), own);
}

#[test]
fn an_ask_from_outside_in_the_slot_leaders_stream_is_left_out_and_a_step_still_writes() {
    let mut t = Bench::lead(2);
    let c = t.running("y");
    assert_eq!(t.own(), (0, vec![]), "no step yet: stream 0 holds nothing");
    // Numbered far above the slot's sequence, which is 1.
    let stands = (t.end(), t.rows(), t.open());
    assert_eq!(t.outside(0, 100, 0, 900, "z"), [refused((1, 900), FORBIDDEN)]);
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Refused(FORBIDDEN), None, 0)], "no stamp, and mark 0: no state is read");
    assert_eq!((t.end(), t.rows(), t.open()), stands);
    assert!(t.waiting().is_empty());
    // A step's write takes the slot's next sequence, 2.
    assert!(t.over((c, "y"), &NOTHING, &["a"]).is_empty());
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Taken(v(2)), Some(2), 2)]);
    assert_eq!(t.through(), [ended(c, &NOTHING)]);
    assert_eq!(t.own(), (2, vec![(2, 0, Some(v(2)))]));
    // At that record's number, with no number before and with the one before
    // it, the ask is not told the record's answer; and right after the mark
    // it takes no record's place in the stream.
    let stands = (t.end(), t.rows());
    for (ask, number, before) in [(901, 2, 0), (902, 2, 1), (903, 3, 2)] {
        assert_eq!(t.outside(0, number, before, ask, "z"), [refused((1, ask), FORBIDDEN)]);
    }
    // A call in it starts no run.
    let call = ask("z", &[], What::Call).stream(0).numbered(3);
    assert_eq!(t.judge(&Ask { token: Some((1, 904)), ..call }), [refused((1, 904), FORBIDDEN)]);
    assert!(t.take().is_empty(), "no call goes up");
    assert_eq!(t.ends((1, 904), FIRST, &[]), [said::LATE]);
    assert_eq!((t.end(), t.rows(), t.count()), (stands.0, stands.1, 0));
    let d = t.running("w");
    assert!(t.over((d, "w"), &NOTHING, &["b"]).is_empty());
    assert_eq!(records(&t.seal()), [(4, 0, 4, 4, true)]);
    // Among a step's asks, the others are judged in their order, each
    // answered in its place: a gap in stream 1, the own stream's, then
    // stream 1's first write.
    let mut t = Bench::lead(2);
    let asks = [("a", 1, 2, 13), ("b", 0, 1, 11), ("c", 1, 1, 12)].map(|(row, stream, number, ask)| {
        let a = set(row, &[], Value::Int(7)).stream(stream).numbered(number);
        Ask { token: Some((1, ask)), ..a }
    });
    t.asks(&asks);
    assert_eq!(t.now(), [refused((1, 13), GAP), refused((1, 11), FORBIDDEN)], "the gap, then the ask left out");
    assert_eq!(t.waiting(), [done((1, 12), 1)], "and the third is taken");
}

#[test]
fn two_ends_leave_at_their_commit_in_the_order_taken() {
    let mut t = Bench::lead(2);
    // A's take record is placed and not committed; B's and C's are in the
    // open batch.
    let a = t.call_on(3, "a");
    assert_eq!(t.append(), 1);
    let (b, c) = (t.call_on(4, "b"), t.call_on(5, "c"));
    assert_eq!(t.take(), [a, b, c]);
    let int = Value::Int;
    assert!(t.over((c, "c"), &int(3), &[]).is_empty());
    assert!(t.over((a, "a"), &int(1), &[]).is_empty());
    assert_eq!(t.ends(a, FIRST, &[]), [said::LATE], "it has ended");
    assert!(t.waiting().is_empty(), "an end that waits is no write's answer");
    assert_eq!(t.append(), 2);
    assert!(t.commit(1).is_empty(), "A's end was judged on the batch after");
    assert_eq!(t.commit(2), [ended(a, &int(1)), ended(c, &int(3))]);
    assert_eq!(t.over((b, "b"), &int(2), &[]), [ended(b, &int(2))], "nothing waits: at once");
    assert!(t.commit(2).is_empty(), "once");
}

/// The place an answer names is its slot's last sequence of the step.
#[test]
fn a_done_answer_says_where_its_step_wrote() {
    let mut t = Bench::lead(2);
    let c = t.running("y");
    t.over((c, "y"), &NOTHING, &["a", "b"]);
    t.through();
    // The answers went with the commit, before the apply.
    let d = t.running("z");
    t.over((d, "z"), &NOTHING, &["a"]);
    let index = t.append();
    assert_eq!(t.commit(index), [ended(d, &NOTHING)]);
    assert_eq!(t.places(), [Some(vec![(slot(), 5)])], "two takes and three sets");
    t.apply(index);
    // The next has the room used again, and says nothing: it wrote nothing.
    // Nor does a refusal, nor a call after one that a drop ended.
    let e = t.running("x");
    assert_eq!(t.over((e, "x"), &NOTHING, &[]).len(), 1);
    assert_eq!(t.places(), [None]);
    let f = t.running("w");
    let reason = Value::Text("no".into());
    assert_eq!(t.end_as(f, 52, &reason, &[]), [Said { code: 52, ..ended(f, &reason) }]);
    assert_eq!(t.places(), [None]);
    let g = t.running("v");
    t.over((g, "v"), &NOTHING, &["a"]);
    t.seal();
    assert_eq!(t.drop_batch(None), [unknown(g)]);
    let h = t.running("u");
    t.over((h, "u"), &NOTHING, &[]);
    assert_eq!(t.places(), [None]);
}

/// DESIGN 5.2's fixed tests of an end before any take, and of one answered
/// at a commit while a newer call waits for its take: each call not yet
/// handed up that still runs goes up, once, and no other.
#[test]
fn an_end_leaves_only_the_calls_not_yet_handed_up_to_go_up() {
    let mut t = Bench::lead(2);
    let int = Value::Int;
    // Answered before any take, it is not handed up; one that waits still
    // runs, so it is.
    let a = t.call_on(3, "a");
    assert!(t.through().is_empty());
    assert_eq!(t.over((a, "a"), &int(5), &[]), [ended(a, &int(5))]);
    assert!(t.take().is_empty());
    let b = t.call_on(3, "b");
    assert!(t.over((b, "b"), &int(6), &[]).is_empty(), "it waits for the take record");
    assert_eq!(t.take(), [b]);
    assert!(t.take().is_empty(), "once");
    assert_eq!(t.through(), [ended(b, &int(6))]);
    // One handed up ends at once, and at a commit, while a newer one waits
    // for its take.
    let (c, d) = (t.running("c"), t.running("d"));
    assert!(t.over((c, "c"), &int(7), &["x"]).is_empty());
    let e = t.call_on(3, "e");
    assert_eq!(t.through(), [ended(c, &int(7))]);
    assert_eq!(t.over((d, "d"), &int(8), &[]), [ended(d, &int(8))]);
    assert_eq!(t.take(), [e]);
    // Of two taken into one batch, either ends: the other alone goes up.
    let mut left = vec![unknown(e)];
    for (first, rows) in [(true, ["f", "g"]), (false, ["h", "i"])] {
        let calls = rows.map(|row| t.call_on(3, row));
        let (gone, stays) = if first { (0, 1) } else { (1, 0) };
        assert!(t.over((calls[gone], rows[gone]), &int(9), &[]).is_empty());
        assert_eq!(t.through(), [ended(calls[gone], &int(9))]);
        assert_eq!(t.take(), [calls[stays]]);
        assert!(t.take().is_empty(), "once");
        left.push(unknown(calls[stays]));
    }
    assert_eq!(t.lose(), left, "those that run on, in the order taken");
}

#[test]
fn a_drop_ends_each_call_whose_newest_record_went_and_an_end_placed_waits_for_its_commit() {
    let mut t = Bench::lead(2);
    let rows = ["a", "b", "c", "d"];
    let [a, b, c, d] = rows.map(|row| t.call_on(3, row));
    assert!(t.through().is_empty());
    assert_eq!(t.take(), [a, b, c, d]);
    // Entry 2 holds a plain write, and entry 3 A's: both placed.
    let first = t.plain("m");
    assert_eq!(t.append(), 2);
    assert!(t.over((a, "a"), &Value::Int(1), &["a"]).is_empty());
    assert_eq!(t.append(), 3);
    // The batch that will be dropped holds a plain write and B's; C's end,
    // behind it, wrote nothing, but may have read what goes.
    let second = t.plain("n");
    assert!(t.over((b, "b"), &Value::Int(2), &["b"]).is_empty());
    let dropped = t.seal();
    assert_eq!(records(&dropped), [(7, 1, second.1, 0, true), (8, 0, 8, 8, true)]);
    assert!(t.over((c, "c"), &Value::Int(3), &[]).is_empty());
    // The plain write may go to the target. A call may not, since its
    // handler ran here: it is `unknown`, with no value.
    let moved = Said { server: Some(2), ..refused(second, MOVED) };
    assert_eq!(t.drop_batch(Some(2)), [moved, unknown(b), unknown(c)]);
    assert!(t.fx.ends.is_empty());
    for gone in [b, c] {
        assert_eq!(t.ends(gone, FIRST, &[]), [said::LATE]);
    }
    assert!(t.take().is_empty());
    assert_eq!(t.commit(2), [done(first, 5)], "entry 2's commit does not reach A's record");
    assert_eq!(t.commit(3), [ended(a, &Value::Int(1))]);
    // D's newest record is its take's, which committed: it runs on. Its
    // write takes the sequence the dropped one had.
    assert!(t.over((d, "d"), &Value::Int(4), &["d"]).is_empty());
    assert_eq!(records(&t.seal()), [(7, 0, 7, 7, true)]);
}

#[test]
fn a_loss_ends_each_call_with_no_value_in_the_order_taken() {
    let mut t = Bench::lead(2);
    let (a, b) = (t.running("a"), t.running("b"));
    assert!(t.over((b, "b"), &Value::Int(2), &["b"]).is_empty());
    assert_eq!(t.append(), 3);
    let c = t.call_on(3, "c");
    assert_eq!(t.lose(), [unknown(a), unknown(b), unknown(c)]);
    assert!(t.fx.ends.is_empty(), "a call that is `unknown` has no value");
    // The next gain folds entry 3: the slot leader's stream is at the
    // folded record's number, and a new step's write goes past it.
    t.gain(3);
    assert_eq!(t.own(), (3, vec![(3, 0, Some(v(3)))]));
    t.next = 3;
    let d = t.call_on(3, "d");
    assert!(t.over((d, "d"), &NOTHING, &["d"]).is_empty());
    assert_eq!(records(&t.seal()), [(4, 1, 3, 0, false), (5, 0, 5, 5, true)]);
}

#[test]
fn a_call_taken_with_a_running_calls_link_and_ask_number_panics() {
    let mut t = Bench::lead(2);
    let c = t.call_on(3, "y");
    let text = panic_text(|| drop(t.call_as(c, "z"))).expect("two running calls with one name");
    assert!(
        text.contains("a call is taken on link 3 with ask number 1") && text.contains("a running call has both"),
        "{text}"
    );
    assert_eq!(t.count(), 1, "only the first call's take record");
    // Another link with the same ask number, and the same link with another
    // ask number, are other calls.
    t.next = 2;
    assert!(t.call_as((4, c.1), "z").is_empty());
    assert!(t.call_as((c.0, 7), "w").is_empty());
    assert_eq!(t.take(), [c, (4, 1), (3, 7)]);
    // Once the first has left, its two numbers are free again.
    assert!(t.over((c, "y"), &Value::Int(1), &[]).is_empty());
    assert_eq!(t.through(), [ended(c, &Value::Int(1))]);
    assert!(t.call_as(c, "v").is_empty());
    assert_eq!(t.take(), [c]);
}

/// A value kept for an end that waits leaves by its commit, by a loss and
/// by a drop. Each must give the value's buffer back. One not given back
/// keeps its room, so the room right after shows nothing; the next value
/// kept then takes a new buffer. So each way is made again and again, and
/// the calls' room is the same after every round, of one way and of the
/// three in turn.
#[cfg(feature = "tally")]
#[test]
fn a_kept_values_buffer_comes_back_whichever_way_its_call_leaves() {
    const ROUNDS: u64 = 12;
    let value = Value::Text("x".repeat(100));
    for ways in [&[0][..], &[1], &[2], &[0, 1, 2]] {
        let mut t = Bench::lead(2);
        let mut rooms = Vec::new();
        for (round, way) in (3..3 + ROUNDS).zip(ways.iter().cycle()) {
            let calls = [t.call_on(3, "a"), t.call_on(3, "b")];
            for (call, row) in calls.into_iter().zip(["a", "b"]) {
                assert!(t.over((call, row), &value, &[]).is_empty(), "the end waits for the take record");
            }
            match way {
                0 => assert_eq!(t.through(), calls.map(|c| ended(c, &value))),
                1 => {
                    assert_eq!(t.lose(), calls.map(unknown));
                    // The take records went, so their numbers are free.
                    t.next -= 2;
                    t.gain(round);
                }
                _ => {
                    assert!(!t.seal().is_empty());
                    assert_eq!(t.drop_batch(Some(2)), calls.map(unknown));
                    t.next -= 2;
                }
            }
            rooms.push(t.g.room().calls);
        }
        assert!(rooms[0] > 0, "{ways:?}: a value was kept");
        assert!(rooms.iter().all(|r| *r == rooms[0]), "{ways:?}: not the same room each round: {rooms:?}");
    }
}

/// `stream-numbers.12` switched off turns the tests of the own stream red.
#[cfg(feature = "switch")]
#[test]
fn the_slot_leaders_own_stream_switched_off_bites() {
    for test in [
        "an_ends_records_are_in_the_slot_leaders_stream_numbered_by_their_sequences",
        "an_ask_from_outside_in_the_slot_leaders_stream_is_left_out_and_a_step_still_writes",
    ] {
        rule::copy::bites("stream-numbers.12", test);
    }
}
