//! The leader's seal at 1 MiB, at the door (`links.4`'s batch half;
//! spec/SHELL.md 2.6, "Before H4c's switch"; SHAPES question 27):
//!
//! - an ask that does not fit what is left of an open batch that holds
//!   records stops the step at its place (`Effects::full`), nothing of it
//!   or after it judged; once the batch is sealed and placed, the asks
//!   from it on go into the next batch, and no sealed batch passes 2^20
//!   bytes;
//! - while the batch before waits for its place (a caller that steps its
//!   `Appended` later, as the leader-path world's kernel path does), an
//!   ask, a bare mark or a call that does not fit is refused `retry` at
//!   once, with no record and nothing of the door's state changed;
//! - the largest change a batch takes, 2^20 - 55 - 52 bytes, is taken;
//!   one byte more is refused `too-large`, with no record on a first send
//!   and its row steps logged on a resend, unless the row steps alone
//!   could never fit either; a call likewise, never logged;
//! - a hand-in is reckoned whole: one that fits an empty batch but not
//!   what is left stops before its first write; one that could never fit
//!   is judged write by write and stops before the first that does not
//!   fit, its outcome not read; while the batch before waits it is judged
//!   past the cap;
//! - since A2's review, a handed-in op is reckoned at its change and 8
//!   bytes more (`writer-judging.8`), first by the hand-in's bytes and
//!   write by write past one batch; and an op whose ask could never fit
//!   any batch, judged while the batch before waits, is refused
//!   `too-large` by the check of its record.

use kernel::{Answer, CallAsk, Chunks, Effects, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_write, Guard};
use wire::change::{put_steps, Step, Type};
use wire::hand::{put_hand_in, put_number, Head, Outcome};
use wire::op::Op;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 0, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// `too-large` (SHAPES 11.7).
const TOO_LARGE: u8 = 11;
/// `retry`.
const RETRY: u8 = 142;
/// A sealed batch's cap.
const CAP: usize = 1 << 20;
/// The largest change a batch takes: the cap, less an empty batch's 55
/// bytes and a record's 52 past its body.
const LARGEST: usize = CAP - 55 - 52;
/// 400 KiB.
const KIB_400: usize = 400 << 10;

/// The partition every row here is in.
const P: Step<'static> = Step::Text("p");

/// A write's change bytes to row `row`: a whole-row set to bytes of
/// `len` bytes.
fn change(row: &str, len: usize) -> Vec<u8> {
    let mut item = Vec::new();
    put_ask_write(&mut item, Type::Update, &[P, Step::Text(row)], &[], None, Some(&bytes(len)), Guard::None);
    item
}

/// The value bytes of `len` bytes.
fn bytes(len: usize) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Bytes(vec![7; len]));
    v
}

/// The bytes length to give a write to row `row` so that its change is
/// `want` bytes.
fn sized(row: &str, want: usize) -> usize {
    let mut keys = Keys::new();
    let mut len = want;
    loop {
        let item = change(row, len);
        let w = Reader::new(&item).ask_write(&mut keys).unwrap();
        let got = w.change.bytes().len();
        if got == want {
            return len;
        }
        len = len + want - got;
    }
}

/// A write of `len` bytes to `row`, of writer `stream`.
#[derive(Clone, Copy, Debug)]
struct A {
    stream: u64,
    number: u64,
    copy: u64,
    row: &'static str,
    len: usize,
}

/// Writer 5's write numbered `number`, of `len` bytes, to `row`.
fn write(number: u64, row: &'static str, len: usize) -> A {
    A { stream: 5, number, copy: 0, row, len }
}

impl A {
    fn reply(&self) -> Reply {
        Reply { link: 10 + u32::try_from(self.copy).unwrap(), tag: 4, ask: self.number, session: 9 }
    }
}

/// An answer: its ask number, its copy and its code.
fn said(a: &Answer) -> (u64, u64, u8) {
    (a.reply.ask, a.copy, a.code)
}

/// One group on one copy that leads in term 1.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    next: u64,
    /// The sealed batch that waits for its place, if any.
    unplaced: Option<u64>,
}

impl T {
    fn new() -> T {
        let mut t = T { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), next: 1, unplaced: None };
        t.g.step(&mut t.c, Input::Gained { term: 1, tail: &[] }, &mut t.fx);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// The asks, through the door in one step: the answers at once.
    fn asks(&mut self, asks: &[A]) -> Vec<(u64, u64, u8)> {
        let items: Vec<Vec<u8>> = asks.iter().map(|a| change(a.row, a.len)).collect();
        let mut keys = Keys::new();
        let mut given = Vec::new();
        for (a, item) in asks.iter().zip(&items) {
            let write = Reader::new(item).ask_write(&mut keys).unwrap();
            let parts = wire::ask::AskParts {
                stream: a.stream,
                number: a.number,
                floor: 0,
                copy: a.copy,
                before: if a.copy == 0 { a.number - 1 } else { 0 },
                count: 1,
                item: wire::ask::Item::Write(write),
            };
            given.push(kernel::Ask { reply: a.reply(), parts });
        }
        self.step(Input::Asks(&given));
        self.now()
    }

    /// Writer 7's call on `[p, c...]`, whose row step holds `len` bytes.
    fn call(&mut self, number: u64, len: usize) -> Vec<(u64, u64, u8)> {
        let name = "c".repeat(len);
        let mut rows = Vec::new();
        put_steps(&mut rows, &[P, Step::Text(&name)]);
        let rows = Reader::new(&rows).steps().unwrap();
        let a = A { stream: 7, number, copy: 0, row: "c", len };
        let ask = CallAsk { reply: a.reply(), stream: 7, number, floor: 0, copy: 0, before: number - 1, rows };
        self.step(Input::Call(ask));
        self.now()
    }

    fn now(&self) -> Vec<(u64, u64, u8)> {
        self.fx.answers.iter().map(said).collect()
    }

    /// The records the open batch holds.
    fn open(&self) -> u32 {
        self.g.open().1
    }

    /// Seals the open batch: its length. It waits for its place.
    fn seal(&mut self) -> usize {
        self.step(Input::Seal { clock: 50 });
        let len = self.fx.batch.len();
        assert!(len > 0 && len <= CAP, "a sealed batch of {len} bytes");
        self.unplaced = Some(self.next);
        self.next += 1;
        len
    }

    /// The batch that waits takes its place.
    fn place(&mut self) {
        let index = self.unplaced.take().expect("a batch waits");
        self.step(Input::Appended { index, term: 1 });
    }
}

#[test]
fn an_ask_that_does_not_fit_stops_the_step_at_its_place() {
    let mut t = T::new();
    let asks = [write(1, "a", KIB_400), write(2, "b", KIB_400), write(3, "c", KIB_400), write(4, "d", 9)];
    assert_eq!(t.asks(&asks), []);
    assert_eq!(t.fx.full, Some(2), "the third does not fit what the first two left");
    assert_eq!(t.open(), 2, "nothing of the third or after it is judged");
    t.seal();
    t.place();
    assert_eq!(t.asks(&asks[2..]), []);
    assert_eq!(t.fx.full, None);
    assert_eq!(t.open(), 2, "the third and the fourth, in the next batch");
    t.seal();
}

/// The exact bound on a batch that holds records: what is left is the cap
/// less the open bytes, the head (51) and the checksum (4). An ask whose
/// change is that less a record's 52 fits; one byte more stops the step;
/// one byte under fits. (A `fit` that leaves the checksum out, or counts it
/// twice, moves the edge.)
#[test]
fn the_bound_on_a_batch_that_holds_records_is_exact() {
    // What the edge is, from a batch with one record of 1,000 bytes.
    let probe = || {
        let mut t = T::new();
        assert_eq!(t.asks(&[write(1, "a", 1000)]), []);
        assert_eq!(t.open(), 1);
        let left = CAP - (t.g.open().0.len() + 55);
        (t, left)
    };
    let (_, left) = probe();
    let edge = left - 52;
    for (past, full) in [(0, false), (1, true), (-1, false)] {
        let (mut t, _) = probe();
        let want = edge.checked_add_signed(past).unwrap();
        let len = sized("b", want);
        assert_eq!(t.asks(&[write(2, "b", len)]), [], "change of {want} bytes, edge {edge}");
        assert_eq!(t.fx.full, full.then_some(0), "change of {want} bytes, edge {edge}");
        assert_eq!(t.open(), if full { 1 } else { 2 }, "change of {want} bytes");
        if !full {
            assert!(t.seal() <= CAP);
        }
    }
}

#[test]
fn while_the_batch_before_waits_an_ask_that_does_not_fit_is_refused_retry() {
    let mut t = T::new();
    assert_eq!(t.asks(&[write(1, "a", KIB_400)]), []);
    t.seal();
    // The batch before waits: an empty open batch takes any ask that fits
    // a batch at all.
    assert_eq!(t.asks(&[write(2, "b", KIB_400), write(3, "c", KIB_400)]), []);
    assert_eq!(t.open(), 2);
    let before = (t.g.open().0.to_vec(), t.open());
    let other = A { stream: 6, ..write(1, "e", 9) };
    assert_eq!(t.asks(&[write(4, "d", KIB_400), other]), [(4, 0, RETRY)], "the small one fits");
    assert_eq!(t.fx.full, None, "nothing to seal while the batch before waits");
    assert_eq!(t.open(), 3, "no record for the one refused");
    assert_eq!(&t.g.open().0[..before.0.len()], &before.0[..], "the records before are as they were");
    // A call that does not fit is refused `retry` too.
    let mut t2 = T::new();
    assert_eq!(t2.asks(&[write(1, "a", 9)]), []);
    t2.seal();
    assert_eq!(t2.asks(&[write(2, "b", CAP - 4096)]), []);
    assert_eq!(t2.call(3, 8192), [(3, 0, RETRY)]);
    assert_eq!(t2.open(), 1);
    // Once the batch before has its place, the asks may stop the step.
    t.place();
    assert_eq!(t.asks(&[write(4, "d", KIB_400)]), []);
    assert_eq!(t.fx.full, Some(0));
}

#[test]
fn the_largest_change_is_taken_and_one_byte_more_is_too_large() {
    let mut t = T::new();
    let len = sized("a", LARGEST);
    assert_eq!(t.asks(&[write(1, "a", len)]), []);
    assert_eq!(t.open(), 1, "taken");
    assert!(t.seal() <= CAP);
    t.place();
    // Committed, so a first send's refusal rests on no batch and goes at
    // once.
    t.step(Input::Committed { index: 1 });
    let len = sized("b", LARGEST + 1);
    assert_eq!(t.asks(&[write(2, "b", len)]), [(2, 0, TOO_LARGE)], "a first send's: no record");
    assert_eq!(t.open(), 0);
    // A resend's refusal is logged, its record the row steps alone.
    assert_eq!(t.asks(&[A { copy: 1, ..write(3, "b", len) }]), []);
    assert_eq!(t.open(), 1, "the refusal's record");
    // While the open batch holds records it stops the step first.
    assert_eq!(t.asks(&[write(4, "c", len)]), []);
    assert_eq!(t.fx.full, Some(0));
}

/// A row name, kept for the run, whose write's row steps are `want` bytes.
fn row_steps(want: usize) -> &'static str {
    let mut keys = Keys::new();
    let mut n = want;
    loop {
        let name: &'static str = Box::leak("r".repeat(n).into_boxed_str());
        let item = change(name, 9);
        let got = Reader::new(&item).ask_write(&mut keys).unwrap().change.rows().bytes().len();
        if got == want {
            return name;
        }
        n = n + want - got;
    }
}

/// The edge of a resend's too-large refusal that is logged: when its row
/// steps alone fill an empty batch exactly (2^20 - 55 - 52 bytes) its
/// record still fits, so it is logged; one byte more and it could never
/// fit, so it is not.
#[test]
fn a_too_large_resend_is_logged_up_to_the_row_steps_that_fill_an_empty_batch() {
    let mut t = T::new();
    let row = row_steps(LARGEST);
    assert_eq!(t.asks(&[A { copy: 1, ..write(1, row, 9) }]), [], "its refusal waits for its record's batch");
    assert_eq!(t.open(), 1, "logged: its record is the row steps alone");
    assert!(t.seal() <= CAP);
    let mut t = T::new();
    let row = row_steps(LARGEST + 1);
    assert_eq!(t.asks(&[A { copy: 1, ..write(1, row, 9) }]), [(1, 1, TOO_LARGE)], "answered at once");
    assert_eq!(t.open(), 0, "never logged");
}

#[test]
fn a_too_large_refusal_whose_row_steps_could_never_fit_is_never_logged() {
    let mut t = T::new();
    let row: &'static str = Box::leak("r".repeat(CAP).into_boxed_str());
    assert_eq!(t.asks(&[A { copy: 1, ..write(1, row, 9) }]), [(1, 1, TOO_LARGE)], "a resend's too");
    assert_eq!(t.open(), 0);
    assert_eq!(t.asks(&[A { copy: 2, ..write(1, row, 9) }]), [(1, 2, TOO_LARGE)], "judged and refused again");
    // A call's record is its row steps: never logged, and no mark moves.
    assert_eq!(t.call(1, CAP), [(1, 0, TOO_LARGE)]);
    assert_eq!(t.open(), 0);
    assert_eq!(t.call(1, 4096), [], "a call that fits is taken");
    assert_eq!(t.open(), 1);
}

/// A hand-in of the call taken as number `call`, its writes to rows `h<n>`
/// numbered from `first`, each of `len` bytes, ending with the int 1 when
/// `ends`.
fn hand(call: u64, first: u64, lens: &[usize], ends: bool) -> Vec<u8> {
    let head = Head { resource: OPTS.resource, group: OPTS.group, link: 10, ask: call };
    let one = {
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        v
    };
    let outcome = if ends { Outcome::Ended(&one) } else { Outcome::Goes };
    let mut out = Vec::new();
    put_hand_in(&mut out, &head, outcome, u64::try_from(lens.len()).unwrap());
    for (n, len) in (first..).zip(lens) {
        put_number(&mut out, n);
        let row = format!("h{n}");
        put_ask_write(&mut out, Type::Update, &[P, Step::Text(&row)], &[], None, Some(&bytes(*len)), Guard::None);
    }
    out
}

#[test]
fn a_hand_in_is_reckoned_whole_and_one_past_any_batch_stops_before_a_write() {
    let mut t = T::new();
    assert_eq!(t.call(1, 1), []);
    t.seal();
    t.place();
    // Two writes that fit an empty batch, not what one write leaves.
    assert_eq!(t.asks(&[write(1, "a", KIB_400)]), []);
    t.step(Input::HandIn(&hand(1, 1, &[KIB_400, KIB_400], false)));
    assert_eq!(t.fx.full, Some(0), "it stops before its first write");
    assert_eq!(t.open(), 1);
    t.seal();
    t.place();
    t.step(Input::HandIn(&hand(1, 1, &[KIB_400, KIB_400], false)));
    assert_eq!(t.fx.full, None);
    assert_eq!(t.open(), 2, "both, in one batch");
    t.seal();
    t.place();
    // Three that could never fit one batch: judged write by write, it
    // stops before the third, its end not read.
    t.step(Input::HandIn(&hand(1, 3, &[KIB_400, KIB_400, KIB_400], true)));
    assert_eq!(t.fx.full, Some(2));
    assert_eq!(t.open(), 2);
    assert!(t.fx.ends.is_empty(), "the end comes with the last writes");
    t.seal();
    t.place();
    t.step(Input::HandIn(&hand(1, 5, &[KIB_400], true)));
    assert_eq!(t.fx.full, None);
    assert_eq!(t.open(), 1);
    t.seal();
}

#[test]
fn while_the_batch_before_waits_a_hand_in_is_judged_past_the_cap() {
    let mut t = T::new();
    assert_eq!(t.call(1, 1), []);
    t.seal();
    t.place();
    assert_eq!(t.asks(&[write(1, "a", KIB_400)]), []);
    t.seal();
    assert_eq!(t.asks(&[write(2, "b", KIB_400)]), []);
    t.step(Input::HandIn(&hand(1, 1, &[KIB_400, KIB_400], false)));
    assert_eq!(t.fx.full, None, "the main thread is never told to hand in again");
    assert_eq!(t.open(), 3, "past the cap");
    assert!(t.g.open().0.len() > CAP);
}

/// A write of a hand-in: a whole-row set of `len` bytes to its own row, or
/// an add of 1 to the row named.
#[derive(Clone, Copy, Debug)]
enum HW {
    Plain(usize),
    Add(&'static str),
}

/// A hand-in of the call taken as number `call`, its writes numbered from
/// `first`, its outcome `Goes`.
fn hand_of(call: u64, first: u64, writes: &[HW]) -> Vec<u8> {
    let head = Head { resource: OPTS.resource, group: OPTS.group, link: 10, ask: call };
    let mut out = Vec::new();
    put_hand_in(&mut out, &head, Outcome::Goes, u64::try_from(writes.len()).unwrap());
    for (n, w) in (first..).zip(writes) {
        put_number(&mut out, n);
        match *w {
            HW::Plain(len) => {
                let row = format!("h{n}");
                put_ask_write(
                    &mut out,
                    Type::Update,
                    &[P, Step::Text(&row)],
                    &[],
                    None,
                    Some(&bytes(len)),
                    Guard::None,
                );
            }
            HW::Add(row) => put_op(&mut out, row),
        }
    }
    out
}

/// An add of 1 to `row`, as an ask's write holds it.
fn put_op(out: &mut Vec<u8>, row: &str) {
    let mut one = Vec::new();
    put_value(&mut one, &Value::Int(1));
    put_ask_op_write(out, false, &[P, Step::Text(row)], &[], &one, Guard::None, Op::Add);
}

/// A row name, kept for the run, whose add's change is `want` bytes.
fn op_row(want: usize) -> &'static str {
    let mut keys = Keys::new();
    let mut n = want;
    loop {
        let name: &'static str = Box::leak("o".repeat(n).into_boxed_str());
        let mut item = Vec::new();
        put_op(&mut item, name);
        let got = Reader::new(&item).ask_write(&mut keys).unwrap().change.bytes().len();
        if got == want {
            return name;
        }
        n = n + want - got;
    }
}

/// A copy with a call taken, its batch sealed and placed: the open batch
/// is empty.
fn called() -> T {
    let mut t = T::new();
    assert_eq!(t.call(1, 1), []);
    t.seal();
    t.place();
    t
}

/// A handed-in op is reckoned at its change and 8 bytes more, the most its
/// result adds over its operand (`writer-judging.8`; spec/SURFACE.md 5.6,
/// A2's pick 9), first by the hand-in's bytes: from a batch with one
/// record, an op whose change is what is left less a record's 52 and 8
/// is taken, and one byte more stops the hand-in before it.
#[test]
fn a_handed_in_op_is_reckoned_at_its_change_and_8_bytes_more() {
    let probe = || {
        let mut t = called();
        assert_eq!(t.asks(&[write(1, "a", 1000)]), []);
        let left = CAP - (t.g.open().0.len() + 55);
        (t, left)
    };
    let (_, left) = probe();
    for (past, full) in [(0, false), (1, true)] {
        let (mut t, _) = probe();
        let want = left - 52 - 8 + past;
        t.step(Input::HandIn(&hand_of(1, 1, &[HW::Add(op_row(want))])));
        assert_eq!(t.fx.full, full.then_some(0), "an op's change of {want} bytes, {left} left");
        assert_eq!(t.open(), if full { 1 } else { 2 }, "an op's change of {want} bytes");
        if !full {
            assert!(t.seal() <= CAP);
        }
    }
}

/// A hand-in that could never fit one batch is judged write by write, and
/// an op among its writes is reckoned at its change and 8 bytes more: after
/// a plain write of 800 KiB, an op whose change is what is left less a
/// record's 52 and 8 is taken, and one byte more stops the hand-in before
/// it.
#[test]
fn a_handed_in_op_past_one_batch_stops_8_bytes_before_a_plain_write_would() {
    let first = 2 * KIB_400;
    let left = {
        let mut t = called();
        t.step(Input::HandIn(&hand_of(1, 1, &[HW::Plain(first)])));
        assert_eq!(t.open(), 1);
        CAP - (t.g.open().0.len() + 55)
    };
    for (past, full) in [(0, false), (1, true)] {
        let mut t = called();
        let want = left - 52 - 8 + past;
        t.step(Input::HandIn(&hand_of(1, 1, &[HW::Plain(first), HW::Add(op_row(want))])));
        assert_eq!(t.fx.full, full.then_some(1), "an op's change of {want} bytes, {left} left");
        assert_eq!(t.open(), if full { 1 } else { 2 }, "an op's change of {want} bytes");
        if !full {
            assert!(t.seal() <= CAP);
        }
    }
}

/// While the batch before waits, a hand-in is judged past the cap (SHELL
/// 2.6, item 5), so an op whose ask could never fit any batch reaches the
/// judge; the check of its record after the result (`writer-judging.8`)
/// refuses it `too-large`, and it leaves no record.
#[test]
fn while_the_batch_before_waits_a_handed_in_op_past_any_batch_is_too_large() {
    let mut t = called();
    assert_eq!(t.asks(&[write(1, "a", 9)]), []);
    t.seal();
    assert_eq!(t.asks(&[write(2, "b", 9)]), []);
    let row: &'static str = Box::leak("r".repeat(CAP).into_boxed_str());
    t.step(Input::HandIn(&hand_of(1, 1, &[HW::Add(row)])));
    assert_eq!(t.open(), 1, "no record");
    let mut codes = Vec::new();
    t.g.waiting_hands(&mut |a, number| {
        if number != 0 {
            codes.push((number, a.code));
        }
    });
    assert_eq!(codes, [(1, TOO_LARGE)], "refused, its answer waiting on the open batch");
}
