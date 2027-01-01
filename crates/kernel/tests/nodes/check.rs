//! N-check (spec/RULES.md 3, "How it runs"): the writes of a resource whose
//! open said `check`, through Node.
//!
//! - A write is not judged when it comes: its rows, before and after, go up
//!   as kind 16, once its resource's kind 10 has, and the check's word lets
//!   it land or refuses it, the reason with it. Several go up as one look and
//!   land as one batch.
//! - One that would change nothing is judged at once, in its place in the
//!   queue.
//! - A word on a log end that moved counts for nothing: the writes are
//!   looked at again, on the rows as they are then.
//! - A call waits behind a write of its own stream alone; a deriver's marked
//!   write never waits.
//! - A copy that leads no more sends on what waits; a close drops it. The
//!   word of a look that is gone is dropped too.
//! - A long look goes up in parts, and writes that do not fit the open batch
//!   seal it first.
//! - The faults: a word that does not read, and one of more writes than its
//!   look has.

use wire::change::put_steps;
use wire::code::{RULE, RULE_THREW};
use wire::line::{item, WORD_VERB};
use wire::num::{put_u16, put_u32};
use wire::step::{flag, put_question, put_word, End as Ends, Word};
use wire::value::Part;
use wire::Reader;

use super::call::{call, call_on};
use super::*;

/// Call 8's options with `check`, for rows in groups.
fn options() -> Vec<u8> {
    let mut out = Vec::new();
    put_value(
        &mut out,
        &Value::Object(vec![("rows".into(), Value::Text("grouped".into())), ("check".into(), Value::Bool(true))]),
    );
    out
}

/// `NAME` open as resource 1 with a check, its kind 10 taken, this copy
/// leading group 0, a client on link 1.
fn checked() -> T {
    checked_with(&OPTS)
}

fn checked_with(opts: &NodeOpts<'_>) -> T {
    let mut t = T::made(opts);
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &options() }));
    t.gain(0, 1);
    t.client(1);
    t.take(1 << 20);
    t
}

/// A row a look says: none, its value, or the row the pair before left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum R {
    No,
    Is(i32),
    Left,
}

/// The int a value's bytes hold.
fn read(r: &mut Reader<'_>) -> i32 {
    match wire::value::part(r.value(&mut Keys::new()).unwrap()) {
        Ok(Part::Int(n)) => n,
        v => panic!("a look said {v:?}"),
    }
}

/// A look's pairs: for each write, each of its rows before and after.
type Pairs = Vec<Vec<(R, R)>>;

fn pairs(said: &[u8]) -> Pairs {
    let (mut r, mut out, mut one) = (Reader::new(said), Vec::new(), Vec::new());
    while !r.is_done() {
        if r.steps().unwrap().left() == 0 {
            out.push(core::mem::take(&mut one));
            continue;
        }
        let mut row = || match r.u8().unwrap() {
            0 => R::No,
            2 => R::Is(read(&mut r)),
            3 => R::Left,
            n => panic!("a row of kind {n}"),
        };
        one.push((row(), row()));
    }
    assert!(one.is_empty(), "a write's pairs end");
    out
}

/// How many writes a look says rows of.
fn writes_of(said: &[u8]) -> u64 {
    let (mut r, mut n) = (Reader::new(said), 0);
    while !r.is_done() {
        if r.steps().unwrap().left() == 0 {
            n += 1;
            continue;
        }
        for _ in 0..2 {
            if r.u8().unwrap() == 2 {
                r.value(&mut Keys::new()).unwrap();
            }
        }
    }
    n
}

/// A kind 16 item: its slot, its look's number, whether a part follows, and
/// its bytes.
fn part_of(body: &[u8]) -> (u16, u64, bool, Vec<u8>) {
    let mut r = Reader::new(body);
    assert_eq!(r.varint().unwrap(), 1, "the resource's number");
    let (slot, look, more) = (r.u16().unwrap(), r.varint().unwrap(), r.u8().unwrap());
    assert!(more < 2);
    (slot, look, more == 1, r.rest().to_vec())
}

impl T {
    /// The looks a take gives: each its number and its pairs, all of the
    /// slot of group 0's partition.
    fn looks(&mut self) -> Vec<(u64, Pairs)> {
        let of = |(kind, body): (u8, Vec<u8>)| {
            (kind == item::CHECK).then(|| {
                let (at, look, more, said) = part_of(&body);
                assert_eq!((at, more), (slot(&part(0)), false));
                (look, pairs(&said))
            })
        };
        items(&self.take(1 << 20)).into_iter().filter_map(of).collect()
    }

    /// The word on look `look` of group 0's partition, and what it sent.
    fn word(&mut self, look: u64, taken: u64, refused: Option<(u8, &str)>) -> Vec<Sent> {
        self.step(NodeIn::Line(LineCall::HandIn(&word(look, taken, refused))));
        assert_eq!(self.out.line, 1, "the entry is taken");
        self.sent()
    }
}

/// A word's entry in call 1. The row it refuses matters to a batch alone.
fn word(look: u64, taken: u64, refused: Option<(u8, &str)>) -> Vec<u8> {
    let (mut b, mut row) = (Vec::new(), Vec::new());
    put_steps(&mut row, &[Step::Text("r")]);
    let refused = refused.map(|(code, why)| (code, Reader::new(&row).steps().unwrap(), why));
    put_word(&mut b, &Word { resource: 1, slot: slot(&part(0)), look, taken, refused });
    said(&b)
}

/// `body` as a word's entry.
fn said(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_u32(&mut out, 0);
    out.extend_from_slice(&[WORD_VERB, 0]);
    put_u32(&mut out, u32::try_from(body.len()).unwrap());
    out.extend_from_slice(body);
    out
}

/// The write `ask` number `number` of stream `stream`, to the int `value`.
fn set(ask: u64, stream: u64, number: u64, value: i32) -> W {
    W { stream, value, ..w(ask, 0, number).plain() }
}

/// The reason of each answer the last step sent.
fn reasons(t: &T) -> Vec<Option<String>> {
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for (_, f) in &t.out.frames {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
            out.push(wire::answer::answer(m.flags, m.body, &mut keys).unwrap().reason.map(String::from));
        }
    }
    out
}

#[test]
fn n_check_a_write_waits_for_the_word_and_then_lands() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    assert_eq!(t.proposed(), [], "nothing is logged before its check");
    assert!(t.out.wake, "a look waits: the main thread is woken");
    assert_eq!(t.looks(), [(1, vec![vec![(R::No, R::Is(7))]])]);
    assert_eq!(t.looks(), [], "a look goes up once");
    assert_eq!(t.word(1, 1, None), []);
    assert_eq!(t.proposed().len(), 1);
    assert_eq!(t.commits(0), [a(1, 1, DONE).version(1).sent()]);
    // The next one sees the row that one left.
    assert_eq!(t.send(1, &[set(2, 5, 2, 8)]), []);
    assert_eq!(t.looks(), [(2, vec![vec![(R::Is(7), R::Is(8))]])]);
    t.done();
}

#[test]
fn n_check_a_refused_write_is_answered_with_the_checks_reason_and_the_next_goes_on() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7), set(2, 5, 2, 8), set(3, 6, 1, 9)]), []);
    let all = vec![vec![(R::No, R::Is(7))], vec![(R::Left, R::Is(8))], vec![(R::Left, R::Is(9))]];
    assert_eq!(t.looks(), [(1, all)]);
    // The first lands, the second is refused, and the third is looked at
    // again: its row is not as it was shown.
    assert_eq!(t.word(1, 1, Some((RULE, "too much"))), [], "a refusal waits for the row it was judged on");
    assert_eq!(t.looks(), [(2, vec![vec![(R::Is(7), R::Is(9))]])]);
    assert_eq!(t.commits(0), [a(1, 1, DONE).version(1).sent(), a(1, 2, RULE).sent()]);
    assert_eq!(reasons(&t), [None, Some("too much".into())]);
    assert_eq!(t.word(2, 0, Some((RULE_THREW, "no such field"))), [a(1, 3, RULE_THREW).sent()]);
    assert_eq!(reasons(&t), [Some("no such field".into())]);
    // A first send's refusal leaves nothing in the log, so its resend is
    // checked again. That one's is logged by its code: a third is told the
    // code, with no check and no reason.
    assert_eq!(t.proposed(), []);
    let copy = |ask, copy| W { copy, ..set(ask, 5, 2, 8) };
    assert_eq!(t.send(1, &[copy(4, 1)]), []);
    assert_eq!(t.looks(), [(3, vec![vec![(R::Is(7), R::Is(8))]])]);
    t.word(3, 0, Some((RULE, "too much")));
    assert_eq!(t.commits(0), [a(1, 4, RULE).sent()]);
    assert_eq!(t.send(1, &[copy(5, 2)]), [a(1, 5, RULE).sent()]);
    assert_eq!((reasons(&t), t.looks()), (vec![None], vec![]));
    t.done();
}

#[test]
fn n_check_what_would_change_nothing_is_judged_at_once_in_its_place() {
    let mut t = checked();
    // A gap, a condition that fails, then a write the check sees.
    let bad = W { guard: G::Version(5), ..set(2, 6, 1, 1) };
    let sent = t.send(1, &[set(1, 5, 3, 1), bad, set(3, 7, 1, 4)]);
    let conflict = A { current: Some(0), ..a(1, 2, CONFLICT) };
    assert_eq!(sent, [a(1, 1, GAP).sent(), conflict.sent()]);
    assert_eq!(t.looks(), [(1, vec![vec![(R::No, R::Is(4))]])]);
    // A gap behind it waits for its place, and is judged when it has it.
    assert_eq!(t.send(1, &[set(4, 7, 3, 1)]), []);
    t.word(1, 1, None);
    let mut sent = t.sent();
    sent.extend(t.commits(0));
    assert_eq!(sent, [a(1, 4, GAP).sent(), a(1, 3, DONE).version(1).sent()]);
    t.done();
}

#[test]
fn n_check_a_word_on_a_log_end_that_moved_counts_for_nothing() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    assert_eq!(t.looks(), [(1, vec![vec![(R::No, R::Is(7))]])]);
    // A method's step on the row lands first: a call never waits behind
    // another stream's write.
    assert_eq!(t.messages(1, &call_on(2, 0, 6, 1)), []);
    let taken = items(&t.take(1 << 16));
    assert_eq!(taken.iter().map(|i| i.0).collect::<Vec<_>>(), [item::CALL]);
    let link = u32::from_le_bytes(taken[0].1[..4].try_into().unwrap());
    let mut b = Vec::new();
    let value = &mut Vec::new();
    put_value(value, &Value::Null);
    put_question(&mut b, (link, 2), flag::FIRST, Some(&Ends { code: DONE, value }), 1);
    let (p, mut v) = (part(0), Vec::new());
    put_value(&mut v, &Value::Int(100));
    put_ask_write(&mut b, Type::Update, &[Step::Text(&p), Step::Text("r")], &[], None, Some(&v), Guard::None);
    let mut room = [0; 64];
    t.step(NodeIn::Line(LineCall::Step { resource: 1, group: 0, asks: &b, buf: &mut room }));
    assert_eq!(t.proposed().len(), 1, "the step landed");
    // The word says yes to a row that is there no more.
    assert_eq!(t.word(1, 1, None), []);
    assert_eq!(t.proposed(), [], "nothing lands on a row its check never saw");
    assert_eq!(t.looks(), [(2, vec![vec![(R::Is(100), R::Is(7))]])]);
    // The first look's word, come twice, is for a look that is gone.
    assert_eq!(t.word(1, 1, None), []);
    assert_eq!((t.proposed(), t.looks()), (vec![], vec![]));
    t.word(2, 1, None);
    assert_eq!(t.proposed().len(), 1);
    t.done();
}

/// Each rule of a checked write, switched off, turns its test red.
#[cfg(feature = "switch")]
#[test]
fn n_check_each_rule_switched_off_bites() {
    for (id, test) in [
        ("app-judging.1", "nodes::check::n_check_a_word_on_a_log_end_that_moved_counts_for_nothing"),
        ("app-judging.2", "nodes::check::n_check_a_write_waits_for_the_word_and_then_lands"),
    ] {
        bites(id, test);
    }
}

#[test]
fn n_check_a_call_waits_behind_a_write_of_its_own_stream_alone_and_a_marked_write_never() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    assert_eq!(t.messages(1, &call(2, 0, 2)), [], "no gap is judged ahead of its turn");
    let marked = W { marked: true, row: "s", ..set(3, 8, 1, 1) };
    assert_eq!(t.send(1, &[marked]), []);
    assert_eq!(t.proposed().len(), 1, "a deriver's write is not checked");
    let taken: Vec<u8> = items(&t.take(1 << 16)).iter().map(|i| i.0).filter(|k| *k != 3).collect();
    assert_eq!(taken, [item::CHECK]);
    // The marked write moved the slot's end, so the write is looked at
    // again; its word lets it land and the call go up.
    t.word(1, 1, None);
    assert_eq!(t.looks(), [(2, vec![vec![(R::No, R::Is(7))]])]);
    t.word(2, 1, None);
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == item::CALL).count(), 1);
    t.done();
}

#[test]
fn n_check_a_copy_that_leads_no_more_sends_on_what_waits() {
    // No leader known: refused.
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7), set(2, 5, 2, 8)]), []);
    assert_eq!(t.looks().len(), 1);
    assert_eq!(t.lose(0), [a(1, 1, NO_LEADER).sent(), a(1, 2, NO_LEADER).sent()]);
    assert_eq!(t.word(1, 2, None), [], "the word of a look that is gone is dropped");
    // Another leads: a write that comes to a follower is not checked there.
    t.member(2, PEER);
    t.heartbeat(T::key(0), 1, 2);
    assert_eq!(t.send(1, &[W { copy: 1, ..set(3, 5, 1, 7) }]).len(), 1, "forwarded");
    assert_eq!(t.looks(), []);
    t.done();
}

#[test]
fn n_check_a_close_drops_what_waits() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == item::CHECK).count(), 0);
    assert_eq!(t.word(1, 1, None), []);
    t.done();
}

#[test]
fn n_check_a_look_waits_for_its_resources_opened_item() {
    let mut t = T::new();
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &options() }));
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    let kinds: Vec<u8> = items(&t.take(1 << 16)).iter().map(|i| i.0).collect();
    let at = |k| kinds.iter().position(|x| *x == k);
    assert!(at(item::OPENED).is_some_and(|o| at(item::CHECK).is_none_or(|c| o < c)), "{kinds:?}");
    t.done();
}

/// A look of about 1.5 MB, one row of it: six parts.
#[test]
fn n_check_a_long_look_goes_up_in_parts() {
    let mut t = checked();
    let long = W { bytes: true, pad: 700 << 10, ..set(1, 5, 1, 0) };
    assert_eq!(t.send(1, core::slice::from_ref(&long)), []);
    let mut buf = Vec::new();
    let (mut more, mut parts) = (true, 0);
    for (kind, body) in items(&t.take(4 << 20)) {
        if kind == item::CHECK {
            assert!(more, "nothing follows the last part");
            let (at, look, next, said) = part_of(&body);
            assert_eq!((at, look), (slot(&part(0)), 1));
            assert!(said.len() <= 256 << 10);
            (more, parts) = (next, parts + 1);
            buf.extend(said);
        }
    }
    assert_eq!((more, parts), (false, 3));
    let mut want = vec![0, 2];
    put_value(&mut want, &Value::Bytes(vec![7; 700 << 10]));
    want.push(0);
    let mut r = Reader::new(&buf);
    assert_eq!(r.steps().map(|k| k.left()), Ok(2), "its row's key");
    assert!(r.rest() == want, "the parts are the look");
    t.done();
}

/// A word behind a deriver's write in one hand-in, which leaves the open
/// batch no room for the write it lets land: that batch seals first. When
/// Raft drops it, the slot's log end is not the one the look read, so the
/// write is looked at again.
#[test]
fn n_check_a_write_that_does_not_fit_the_open_batch_goes_in_the_next() {
    let half = |ask, stream, number| W { bytes: true, pad: 600_000, ..set(ask, stream, number, 0) };
    for drops in [false, true] {
        let consensus = kernel::Dials { uncommitted: if drops { 1 } else { 1 << 30 }, ..peers::DIALS };
        let mut t = checked_with(&NodeOpts { consensus, ..OPTS });
        assert_eq!(t.send(1, &[half(1, 5, 1)]), []);
        t.take(4 << 20);
        if drops {
            assert_eq!(t.send(1, &[W { marked: true, row: "s", ..set(2, 9, 1, 0) }]), []);
        }
        let other = part_at(slot(&part(0)) ^ 2);
        let mut hand = entry(0, &W { marked: true, part: other, ..half(1, 10, 1) });
        hand.extend(word(1, 1, None));
        t.step(NodeIn::Line(LineCall::HandIn(&hand)));
        assert_eq!(t.proposed().len(), if drops { 0 } else { 2 }, "each batch holds one of them");
        let last = |i: &(u8, Vec<u8>)| i.0 == item::CHECK && !part_of(&i.1).2;
        let looks = items(&t.take(4 << 20)).into_iter().filter(last).count();
        assert_eq!(looks, usize::from(drops));
        t.commits(0);
        if drops {
            t.word(2, 1, None);
            assert_eq!(t.proposed().len(), 1, "it lands once Raft takes a batch again");
            t.commits(0);
        }
        assert_eq!(t.send(1, &[W { copy: 1, ..half(3, 5, 1) }]).len(), 1, "its repeat is answered: it landed");
        t.done();
    }
}

/// As many writes as one batch holds are looked at and land in one, however
/// little is left of it: the room they need is counted as the look found it.
#[test]
fn n_check_a_look_that_fills_a_batch_lands_whole() {
    let mut t = checked();
    let asks: Vec<W> = (1..=250).map(|n| W { bytes: true, pad: 5_000, ..set(n, 5, n, 0) }).collect();
    assert_eq!(t.send(1, &asks), []);
    let mut landed = 0;
    for look in 1.. {
        let looks = items(&t.take(4 << 20)).into_iter().filter(|i| i.0 == item::CHECK);
        let said: Vec<u8> = looks.flat_map(|i| part_of(&i.1).3).collect();
        let count = writes_of(&said);
        landed += count;
        t.word(look, count, None);
        assert_eq!(t.proposed().len(), 1, "look {look}, of {count} writes, lands as one batch");
        if landed == 250 {
            break;
        }
    }
    t.commits(0);
    t.done();
}

/// Two writes to one row, looked at together, never land apart: when the
/// open batch holds the first and not the second, it seals before both. The
/// batch Raft drops then holds neither.
#[test]
fn n_check_the_writes_of_a_word_go_in_one_batch() {
    let consensus = kernel::Dials { uncommitted: 500_000, ..peers::DIALS };
    let mut t = checked_with(&NodeOpts { consensus, ..OPTS });
    let pad = |pad, w: W| W { bytes: true, pad, ..w };
    assert_eq!(t.send(1, &[pad(300_000, set(1, 5, 1, 0)), pad(300_000, set(2, 6, 1, 0))]), []);
    t.take(4 << 20);
    assert_eq!(t.send(1, &[W { marked: true, row: "s", part: part_at(slot(&part(0)) ^ 2), ..set(3, 9, 1, 0) }]), []);
    assert_eq!(t.proposed().len(), 1, "a batch not committed yet");
    let other = W { marked: true, part: part_at(slot(&part(0)) ^ 2), ..set(4, 10, 1, 0) };
    let mut hand = entry(0, &pad(500_000, other));
    hand.extend(word(1, 2, None));
    t.step(NodeIn::Line(LineCall::HandIn(&hand)));
    assert_eq!(t.proposed(), [], "the second write landed on a row its check never saw");
    t.done();
}

#[test]
fn n_check_a_word_that_does_not_read_or_says_too_much_is_the_callers_fault() {
    let mut t = checked();
    assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
    let bad = said(&[1, 0]);
    let (why, _) = fault(&mut t, NodeIn::Line(LineCall::HandIn(&bad)));
    assert!(why.contains("a check's word that does not read"), "{why}");
    for (taken, refused) in [(2, None), (1, Some((RULE, "")))] {
        let mut t = checked();
        assert_eq!(t.send(1, &[set(1, 5, 1, 7)]), []);
        let (why, _) = fault(&mut t, NodeIn::Line(LineCall::HandIn(&word(1, taken, refused))));
        assert!(why.contains("a check's word of 2 writes, of a look at 1"), "{why}");
    }
    let mut past = Vec::new();
    wire::num::put_varint(&mut past, 1);
    put_u16(&mut past, 4096);
    past.extend_from_slice(&[1, 0, 0]);
    let (why, _) = fault(&mut checked(), NodeIn::Line(LineCall::HandIn(&said(&past))));
    assert!(why.contains("a check's word that does not read"), "{why}");
}
