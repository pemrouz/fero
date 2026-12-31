//! N-step (SHAPES 10.1 call 10; spec/STEPS.md 1): a method that acts alone
//! through Node.
//!
//! - The questions of one call go in order to one group, what is said to
//!   each one after another; an end's records are the group's batch and its
//!   answer goes at the commit, with its value and where it wrote.
//! - What does not fit the caller's buffer: each look past the room kept for
//!   it is told its size, and every end keeps what is said to it.
//! - A question that does not fit the open batch goes after that one's seal,
//!   in the same call, and those behind it after it.
//! - The faults: questions that do not read, a group the resource has not, a
//!   resource not open, a buffer too small for what is said to an end.

use wire::num::put_varint;
use wire::step::{flag, put_look, put_question, said, End as Ends};

use super::call::call_on;
use super::*;

const FIRST: u8 = flag::FIRST;
const BEHIND: u8 = flag::BEHIND;

/// The key of the row the calls are on, in group 0.
fn row() -> Vec<u8> {
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&part(0)), Step::Text("r")]);
    key
}

/// A set of that row to `value`.
fn set(value: &Value) -> Vec<u8> {
    let (mut v, mut b) = (Vec::new(), Vec::new());
    put_value(&mut v, value);
    put_ask_write(&mut b, Type::Update, &[Step::Text(&part(0)), Step::Text("r")], &[], None, Some(&v), Guard::None);
    b
}

/// A look at that row by call `ask` of link 9, its writes so far `writes`.
fn look(ask: u64, flags: u8, writes: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    put_question(&mut b, (9, ask), flags, None, writes.len() as u64);
    b.extend(writes.concat());
    put_varint(&mut b, 1);
    put_look(&mut b, false, &row());
    b
}

/// The end of that call with the int `n`.
fn end(ask: u64, flags: u8, n: i32, writes: &[Vec<u8>]) -> Vec<u8> {
    let (mut value, mut b) = (Vec::new(), Vec::new());
    put_value(&mut value, &Value::Int(n));
    put_question(&mut b, (9, ask), flags, Some(&Ends { code: DONE, value: &value }), writes.len() as u64);
    b.extend(writes.concat());
    b
}

fn value(v: &Value) -> Vec<u8> {
    let mut b = Vec::new();
    put_value(&mut b, v);
    b
}

/// What is said of the row at `seq` holding `v`.
fn held(seq: u64, v: &Value) -> Vec<u8> {
    [vec![said::ROW], position(seq), value(v)].concat()
}

impl T {
    /// Call 10 of these questions on group 0, into a buffer of `room`.
    fn ask10(&mut self, asks: &[Vec<u8>], room: usize) -> Vec<u8> {
        let mut buf = vec![0xee; room];
        self.step(NodeIn::Line(LineCall::Step { resource: 1, group: 0, asks: &asks.concat(), buf: &mut buf }));
        let filled = usize::try_from(self.out.line).unwrap();
        assert!(buf[filled..].iter().all(|b| *b == 0xee), "nothing past the bytes it says it filled");
        buf.truncate(filled);
        buf
    }
}

/// A leader of group 0 with `calls` calls taken on that row, each in a stream
/// of its own, up from a take.
fn called(calls: u64) -> T {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(9);
    for ask in 0..calls {
        t.messages(9, &call_on(ask, 0, 20 + ask, 1));
        t.commits(0);
    }
    t.take(1 << 16);
    t
}

const STANDS: &[u8] = &[said::STANDS];
/// What is said to a write with no op.
const NONE: &[u8] = &[0x02];

#[test]
fn n_step_questions_go_in_order_and_an_end_is_answered_at_its_commit() {
    let mut t = called(2);
    let one = set(&Value::Int(1));
    // The first step ends; the second reads what it wrote, behind it.
    let words = t.ask10(&[end(0, FIRST, 7, &[one]), look(1, FIRST | BEHIND, &[])], 64);
    assert_eq!(words, [STANDS, NONE, STANDS, &held(3, &Value::Int(1))].concat());
    let batch = t.proposed();
    assert_eq!((batch.len(), batch[0].0), (1, 0), "the step's write is the group's batch");
    let sent = t.commits(0);
    assert_eq!(sent.len(), 1, "the call that ended is answered at the commit: {sent:?}");
    // The step behind it ends, and one of a call that ended is late.
    let words = t.ask10(&[end(1, 0, 8, &[]), end(0, 0, 9, &[])], 64);
    assert_eq!(words, [said::STANDS, said::LATE]);
    assert_eq!(t.sent().len(), 1, "it wrote nothing, and all it read has committed: its answer goes at once");
    t.done();
}

#[test]
fn n_step_a_look_that_does_not_fit_is_told_its_size_and_an_end_keeps_its_words() {
    let mut t = called(3);
    let long = Value::Bytes(vec![7; 400]);
    let first = t.ask10(&[end(0, FIRST, 7, &[set(&long)])], 64);
    assert_eq!(first, [STANDS, NONE].concat());
    let row = held(4, &long);
    let asks = [look(1, FIRST, &[]), end(1, 0, 8, &[set(&Value::Int(2))]), look(2, FIRST, &[])];
    let now = held(5, &Value::Int(2));
    let whole = [STANDS, &row, STANDS, NONE, STANDS, &now].concat();
    let mut short = vec![said::SHORT];
    put_varint(&mut short, 1 + row.len() as u64);
    let words = t.ask10(&asks, whole.len() - 1);
    assert_eq!(words, [&short[..], STANDS, NONE, STANDS, &now].concat(), "only the look that is long is short");
    // Asked again with its room, it stands; the end before it stood too.
    let words = t.ask10(&[look(2, 0, &[]), look(1, 0, &[])], 64);
    assert_eq!(words, [STANDS, &now, &[said::LATE]].concat());
}

#[test]
fn n_step_a_question_past_the_open_batchs_room_goes_after_its_seal_in_the_same_call() {
    let mut t = called(3);
    let big = |n: u8| set(&Value::Bytes(vec![n; 600_000]));
    let words = t.ask10(&[end(0, FIRST, 7, &[big(1)]), end(1, FIRST | BEHIND, 8, &[big(2)])], 64);
    assert_eq!(words, [STANDS, NONE, STANDS, NONE].concat());
    assert_eq!(t.proposed().len(), 2, "a batch each");
    let sent = [t.commits(0), t.commits(0)].concat();
    assert_eq!(sent.len(), 2, "each is answered: {sent:?}");
    let words = t.ask10(&[look(2, FIRST, &[])], 700_000);
    assert_eq!(words, [STANDS, &held(5, &Value::Bytes(vec![2; 600_000]))].concat());
}

#[test]
fn n_step_the_callers_faults_panic() {
    let bad = |asks: Vec<u8>, group: u16, resource: u64, room: usize| {
        let mut t = called(1);
        let mut buf = vec![0; room];
        fault(&mut t, NodeIn::Line(LineCall::Step { resource, group, asks: &asks, buf: &mut buf })).0
    };
    let good = || end(0, FIRST, 7, &[]);
    let mut cut = good();
    cut.pop();
    for (asks, group, resource, room, says) in [
        (cut, 0, 1, 64, "whose questions do not read is the caller's fault"),
        (good(), 0, 9, 64, "a call 10 names an open resource"),
        (good(), 2, 1, 64, "out of bounds"),
        (good(), 0, 1, 0, "a call 10's buffer holds what is said to each end"),
    ] {
        let why = bad(asks, group, resource, room);
        assert!(why.contains(says), "{why}, not {says:?}");
    }
}
