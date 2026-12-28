//! The leader's seal at 1 MiB, at the door (`links.4`'s batch half;
//! spec/SHELL.md 2.6; SHAPES question 27):
//!
//! - an ask that does not fit what is left of an open batch that holds
//!   records stops the step at its place (`Effects::full`), nothing of it
//!   or after it judged; once the batch is sealed and placed, the asks
//!   from it on go into the next batch, and no sealed batch passes 2^20
//!   bytes;
//! - while the batch before waits for its place (a caller that steps its
//!   `Appended` later, as the runs beside the plain model do), an ask, a
//!   bare mark or a call that does not fit is refused `retry` at once,
//!   with no record and nothing of the door's state changed;
//! - the largest change a batch takes, 2^20 - 55 - 52 bytes, is taken;
//!   one byte more is refused `too-large`, with no record on a first send
//!   and its row steps logged on a resend, unless the row steps alone
//!   could never fit either; a call likewise, never logged;
//! - a hand-in is reckoned whole: one that fits an empty batch but not
//!   what is left stops before its first write; one that could never fit
//!   is judged write by write and stops before the first that does not
//!   fit, its outcome not read; while the batch before waits it is judged
//!   past the cap;
//! - a handed-in op is reckoned at its change and 8 bytes more
//!   (`writer-judging.8`), first by the hand-in's bytes and write by write
//!   past one batch; and an op whose ask could never fit any batch, judged
//!   while the batch before waits, is refused `too-large` by the check of
//!   its record.

use kernel::Input;
use wire::answer::LAPSED;
use wire::code::{BAD_KEY, CROSS_PARTITION, FIELD_TTL, NO_ROWS, RETRY, ROOM_TOO_LARGE, TOO_LARGE};
use wire::hand::Outcome;
use wire::value::Value;
use wire::{Keys, Reader};

mod common;
use common::ask::{add, ask, batch, enc, room, set, Ask, What};
use common::bench::{hand_in, head, refused, Bench, Said};

/// A sealed batch's cap.
const CAP: usize = 1 << 20;
/// The largest change a batch takes: the cap, less an empty batch's 55
/// bytes and a record's 52 past its body.
const LARGEST: usize = CAP - 55 - 52;
/// 400 KiB.
const KIB_400: usize = 400 << 10;

/// Writer 5's write numbered `number`: a whole-row set of `row` to `len`
/// bytes.
fn write(number: u64, row: &str, len: usize) -> Ask {
    set(row, &[], Value::Bytes(vec![7; len])).stream(5).numbered(number)
}

/// The same, sent again, with no number named before it.
fn resent(number: u64, row: &str, len: usize) -> Ask {
    write(number, row, len).copy(1).before(0)
}

/// Writer 7's call on a row of a name `len` bytes long.
fn call(number: u64, len: usize) -> Ask {
    ask(&"c".repeat(len), &[], What::Call).stream(7).numbered(number)
}

/// Change `n` of a hand-in: a set of `len` bytes to a row of its own.
fn plain(n: u64, len: usize) -> Ask {
    write(n, &format!("h{n}"), len)
}

/// Change `n` of a hand-in: an add of 1 to `row`.
fn plus(n: u64, row: &str) -> Ask {
    add(row, &[], Value::Int(1)).numbered(n)
}

/// How long to make a part of an ask, so that `size` of it is `want`.
fn sized(want: usize, size: impl Fn(usize) -> usize) -> usize {
    let mut n = want;
    loop {
        let got = size(n);
        if got == want {
            return n;
        }
        n = n + want - got;
    }
}

/// How many bytes the change of `a` is, and its row steps alone.
fn lengths(a: &Ask) -> (usize, usize) {
    let (item, mut keys) = (a.bytes(), Keys::new());
    let change = Reader::new(&item).ask_write(&mut keys).unwrap().change;
    (change.bytes().len(), change.rows().bytes().len())
}

/// The write numbered `number` to `row` whose change is `want` bytes.
fn write_of(number: u64, row: &str, want: usize) -> Ask {
    write(number, row, sized(want, |n| lengths(&write(number, row, n)).0))
}

/// A row name whose write's row steps are `want` bytes.
fn row_steps(want: usize) -> String {
    "r".repeat(sized(want, |n| lengths(&write(1, &"r".repeat(n), 9)).1))
}

/// A row name whose add's change is `want` bytes.
fn op_row(want: usize) -> String {
    "o".repeat(sized(want, |n| lengths(&plus(1, &"o".repeat(n))).0))
}

/// A copy that leads, of asks that read no batch held.
fn lead() -> Bench {
    Bench { door: false, ..Bench::lead(1) }
}

/// The same with call 1 taken, its batch sealed and placed: the open batch
/// is empty.
fn called() -> Bench {
    let mut t = lead();
    assert_eq!(t.judge(&call(1, 1)), []);
    t.sealed();
    t.place();
    t
}

impl Bench {
    /// The asks, through the door in one step: the answers at once.
    fn given(&mut self, asks: &[Ask]) -> Vec<Said> {
        self.asks(asks);
        self.now()
    }

    /// A hand-in of call 1 with `changes`: the call goes on, or `ends`.
    fn hand(&mut self, changes: &[Ask], ends: bool) {
        let one = enc(&Value::Int(1));
        let outcome = if ends { Outcome::Ended(&one) } else { Outcome::Goes };
        self.step(Input::HandIn(&hand_in(&head(call(1, 1).name()), outcome, false, changes)));
    }

    /// The open batch sealed, left to wait for its place: it holds a
    /// record, and no more than the cap.
    fn sealed(&mut self) {
        let len = self.seal().len();
        assert!(len > 0 && len <= CAP, "a sealed batch of {len} bytes");
    }

    /// What an empty batch would leave of the cap, less the open one's
    /// bytes.
    fn left(&self) -> usize {
        CAP - (self.g.open().0.len() + 55)
    }
}

#[test]
fn an_ask_that_does_not_fit_stops_the_step_at_its_place() {
    let mut t = lead();
    let asks = [write(1, "a", KIB_400), write(2, "b", KIB_400), write(3, "c", KIB_400), write(4, "d", 9)];
    assert_eq!(t.given(&asks), []);
    assert_eq!(t.fx.full, Some(2), "the third does not fit what the first two left");
    assert_eq!(t.count(), 2, "nothing of the third or after it is judged");
    t.sealed();
    t.place();
    assert_eq!(t.given(&asks[2..]), []);
    assert_eq!(t.fx.full, None);
    assert_eq!(t.count(), 2, "the third and the fourth, in the next batch");
    t.sealed();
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
        let mut t = lead();
        assert_eq!(t.judge(&write(1, "a", 1000)), []);
        assert_eq!(t.count(), 1);
        t
    };
    let edge = probe().left() - 52;
    for (past, full) in [(0, false), (1, true), (-1, false)] {
        let mut t = probe();
        let want = edge.checked_add_signed(past).unwrap();
        assert_eq!(t.judge(&write_of(2, "b", want)), [], "change of {want} bytes, edge {edge}");
        assert_eq!(t.fx.full, full.then_some(0), "change of {want} bytes, edge {edge}");
        assert_eq!(t.count(), if full { 1 } else { 2 }, "change of {want} bytes");
        if !full {
            t.sealed();
        }
    }
}

#[test]
fn while_the_batch_before_waits_an_ask_that_does_not_fit_is_refused_retry() {
    let mut t = lead();
    assert_eq!(t.judge(&write(1, "a", KIB_400)), []);
    t.sealed();
    // The batch before waits: an empty open batch takes any ask that fits
    // a batch at all.
    assert_eq!(t.given(&[write(2, "b", KIB_400), write(3, "c", KIB_400)]), []);
    assert_eq!(t.count(), 2);
    let before = t.g.open().0.to_vec();
    let other = write(1, "e", 9).stream(6);
    assert_eq!(t.given(&[write(4, "d", KIB_400), other]), [refused(4, RETRY)], "the small one fits");
    assert_eq!(t.fx.full, None, "nothing to seal while the batch before waits");
    assert_eq!(t.count(), 3, "no record for the one refused");
    assert_eq!(&t.g.open().0[..before.len()], &before[..], "the records before are as they were");
    // A call that does not fit is refused `retry` too.
    let mut t2 = lead();
    assert_eq!(t2.judge(&write(1, "a", 9)), []);
    t2.sealed();
    assert_eq!(t2.judge(&write(2, "b", CAP - 4096)), []);
    assert_eq!(t2.judge(&call(3, 8192)), [refused(3, RETRY)]);
    assert_eq!(t2.count(), 1);
    // Once the batch before has its place, the asks may stop the step.
    t.place();
    assert_eq!(t.judge(&write(4, "d", KIB_400)), []);
    assert_eq!(t.fx.full, Some(0));
}

#[test]
fn the_largest_change_is_taken_and_one_byte_more_is_too_large() {
    let mut t = lead();
    assert_eq!(t.judge(&write_of(1, "a", LARGEST)), []);
    assert_eq!(t.count(), 1, "taken");
    t.sealed();
    t.place();
    // Committed, so a first send's refusal rests on no batch and goes at
    // once.
    t.commit(1);
    let large = |number, row| write_of(number, row, LARGEST + 1);
    assert_eq!(t.judge(&large(2, "b")), [refused(2, TOO_LARGE)], "a first send's: no record");
    assert_eq!(t.count(), 0);
    // A resend's refusal is logged, its record the row steps alone.
    assert_eq!(t.judge(&large(3, "b").copy(1).before(0)), []);
    assert_eq!(t.count(), 1, "the refusal's record");
    // While the open batch holds records it stops the step first.
    assert_eq!(t.judge(&large(4, "c")), []);
    assert_eq!(t.fx.full, Some(0));
}

/// The edge of a resend's too-large refusal that is logged: when its row
/// steps alone fill an empty batch exactly (2^20 - 55 - 52 bytes) its
/// record still fits, so it is logged; one byte more and it could never
/// fit, so it is not.
#[test]
fn a_too_large_resend_is_logged_up_to_the_row_steps_that_fill_an_empty_batch() {
    let mut t = lead();
    let row = row_steps(LARGEST);
    assert_eq!(t.judge(&resent(1, &row, 9)), [], "its refusal waits for its record's batch");
    assert_eq!(t.count(), 1, "logged: its record is the row steps alone");
    t.sealed();
    let mut t = lead();
    let row = row_steps(LARGEST + 1);
    assert_eq!(t.judge(&resent(1, &row, 9)), [refused(1, TOO_LARGE).copy(1)], "answered at once");
    assert_eq!(t.count(), 0, "never logged");
}

#[test]
fn a_too_large_refusal_whose_row_steps_could_never_fit_is_never_logged() {
    let mut t = lead();
    let row = "r".repeat(CAP);
    assert_eq!(t.judge(&resent(1, &row, 9)), [refused(1, TOO_LARGE).copy(1)], "a resend's too");
    assert_eq!(t.count(), 0);
    assert_eq!(t.judge(&write(1, &row, 9).copy(2)), [refused(1, TOO_LARGE).copy(2)], "judged and refused again");
    // A call's record is its row steps: never logged, and no mark moves.
    assert_eq!(t.judge(&call(1, CAP)), [refused(1, TOO_LARGE)]);
    assert_eq!(t.count(), 0);
    assert_eq!(t.judge(&call(1, 4096)), [], "a call that fits is taken");
    assert_eq!(t.count(), 1);
}

/// Every other final refusal of a resend is held to the same edge
/// (`links.4`): one whose row steps alone could never fit a batch is
/// answered and never logged, whatever its code, so no sealed batch passes
/// the cap. A follower closes the link on a longer one (spec/SHELL.md 2.7).
#[test]
fn a_resends_refusal_whose_row_steps_could_never_fit_is_never_logged_whatever_its_code() {
    let long = "r".repeat(CAP);
    let one = || Value::Int(1);
    let asks = [
        (set(&long, &["__proto__"], one()), BAD_KEY),
        (set(&long, &["a"], one()).ttl(9), FIELD_TTL),
        (batch(&[set("a", &[], one()).part(&*long), set("a", &[], one())]), CROSS_PARTITION),
        (room(None).part(&*long), ROOM_TOO_LARGE),
    ];
    for (a, code) in asks {
        let mut t = lead();
        let a = a.again(1, 1);
        assert_eq!(t.judge(&a), [a.refused(code)], "answered at once");
        assert_eq!(t.count(), 0, "code {code}: never logged");
    }
    // The same in a group that keeps no rows.
    let mut t = lead();
    t.g.keep_rows(false);
    let a = ask(&long, &[], What::Remove).again(1, 1);
    assert_eq!(t.judge(&a), [a.refused(NO_ROWS)], "answered at once");
    assert_eq!(t.count(), 0, "never logged");
}

/// A lapsed session's attempt whose row steps alone could never fit a
/// batch, a write or a call, does not end the session: its end's record
/// would pass the cap (`links.4`). It is `too-large`, as from any session,
/// and the next attempt that fits ends it (`client-sessions.5`).
#[test]
fn a_lapsed_sessions_attempt_whose_row_steps_could_never_fit_logs_no_end() {
    for large in [write(1, &"r".repeat(CAP), 9), call(1, CAP).stream(5)] {
        let mut t = lead();
        t.step(Input::Lapsed { session: 5 });
        assert_eq!(t.judge(&large), [large.refused(TOO_LARGE)], "answered at once");
        assert_eq!(t.count(), 0, "never logged");
        assert_eq!(t.judge(&write(2, "a", 9)), [], "the end waits for its commit");
        assert_eq!(t.waiting(), [refused(2, LAPSED)]);
        t.sealed();
        // With a batch ahead that waits for its commit, so does its answer.
        let mut t = lead();
        t.step(Input::Lapsed { session: 5 });
        assert_eq!(t.judge(&write(1, "b", 9).stream(6)), []);
        t.sealed();
        t.place();
        assert_eq!(t.judge(&large), [], "it rests on the log end");
        assert!(t.waiting().contains(&large.refused(TOO_LARGE)));
        assert_eq!(t.count(), 0, "never logged");
    }
}

/// A deriver's marked write's refusal is logged on a first send too
/// (`srchi-marks.6`), and is held to the same edge (`links.4`).
#[test]
fn a_marked_writes_refusal_whose_row_steps_could_never_fit_is_never_logged() {
    for (row, records) in [("r".repeat(CAP), 0), ("r".into(), 1)] {
        let mut t = lead();
        let a = set(&row, &["__proto__"], Value::Int(1)).derived(1);
        let now = t.judge(&a);
        assert_eq!(t.count(), records, "a row key of {} bytes", row.len());
        assert_eq!(now, if records == 0 { vec![a.refused(BAD_KEY)] } else { vec![] });
        if records != 0 {
            t.sealed();
        }
    }
}

#[test]
fn a_hand_in_is_reckoned_whole_and_one_past_any_batch_stops_before_a_write() {
    let mut t = called();
    // Two writes that fit an empty batch, not what one write leaves.
    assert_eq!(t.judge(&write(1, "a", KIB_400)), []);
    t.hand(&[plain(1, KIB_400), plain(2, KIB_400)], false);
    assert_eq!(t.fx.full, Some(0), "it stops before its first write");
    assert_eq!(t.count(), 1);
    t.sealed();
    t.place();
    t.hand(&[plain(1, KIB_400), plain(2, KIB_400)], false);
    assert_eq!(t.fx.full, None);
    assert_eq!(t.count(), 2, "both, in one batch");
    t.sealed();
    t.place();
    // Three that could never fit one batch: judged write by write, it
    // stops before the third, its end not read.
    t.hand(&[plain(3, KIB_400), plain(4, KIB_400), plain(5, KIB_400)], true);
    assert_eq!(t.fx.full, Some(2));
    assert_eq!(t.count(), 2);
    assert!(t.fx.ends.is_empty(), "the end comes with the last writes");
    t.sealed();
    t.place();
    t.hand(&[plain(5, KIB_400)], true);
    assert_eq!(t.fx.full, None);
    assert_eq!(t.count(), 1);
    t.sealed();
}

#[test]
fn while_the_batch_before_waits_a_hand_in_is_judged_past_the_cap() {
    let mut t = called();
    assert_eq!(t.judge(&write(1, "a", KIB_400)), []);
    t.sealed();
    assert_eq!(t.judge(&write(2, "b", KIB_400)), []);
    t.hand(&[plain(1, KIB_400), plain(2, KIB_400)], false);
    assert_eq!(t.fx.full, None, "the main thread is never told to hand in again");
    assert_eq!(t.count(), 3, "past the cap");
    assert!(t.g.open().0.len() > CAP);
}

/// A handed-in op is reckoned at its change and 8 bytes more, the most its
/// result adds over its operand (`writer-judging.8`; spec/SURFACE.md 5.6,
/// pick 9), first by the hand-in's bytes: from a batch with one
/// record, an op whose change is what is left less a record's 52 and 8
/// is taken, and one byte more stops the hand-in before it.
#[test]
fn a_handed_in_op_is_reckoned_at_its_change_and_8_bytes_more() {
    let probe = || {
        let mut t = called();
        assert_eq!(t.judge(&write(1, "a", 1000)), []);
        t
    };
    let left = probe().left();
    for (past, full) in [(0, false), (1, true)] {
        let mut t = probe();
        let want = left - 52 - 8 + past;
        t.hand(&[plus(1, &op_row(want))], false);
        assert_eq!(t.fx.full, full.then_some(0), "an op's change of {want} bytes, {left} left");
        assert_eq!(t.count(), if full { 1 } else { 2 }, "an op's change of {want} bytes");
        if !full {
            t.sealed();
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
        t.hand(&[plain(1, first)], false);
        assert_eq!(t.count(), 1);
        t.left()
    };
    for (past, full) in [(0, false), (1, true)] {
        let mut t = called();
        let want = left - 52 - 8 + past;
        t.hand(&[plain(1, first), plus(2, &op_row(want))], false);
        assert_eq!(t.fx.full, full.then_some(1), "an op's change of {want} bytes, {left} left");
        assert_eq!(t.count(), if full { 1 } else { 2 }, "an op's change of {want} bytes");
        if !full {
            t.sealed();
        }
    }
}

/// While the batch before waits, a hand-in is judged past the cap (SHELL
/// 2.6), so an op whose ask could never fit any batch reaches the judge;
/// the check of its record after the result (`writer-judging.8`) refuses
/// it `too-large`, and it leaves no record.
#[test]
fn while_the_batch_before_waits_a_handed_in_op_past_any_batch_is_too_large() {
    let mut t = called();
    assert_eq!(t.judge(&write(1, "a", 9)), []);
    t.sealed();
    assert_eq!(t.judge(&write(2, "b", 9)), []);
    let row = "r".repeat(CAP);
    t.hand(&[plus(1, &row)], false);
    assert_eq!(t.count(), 1, "no record");
    let mut codes = Vec::new();
    t.g.waiting_hands(&mut |a, number| {
        if number != 0 {
            codes.push((number, a.code));
        }
    });
    assert_eq!(codes, [(1, TOO_LARGE)], "refused, its answer waiting on the open batch");
}
