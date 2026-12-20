//! `retry` behind a live call (DESIGN 2.5 step 4, `stream-numbers.16`; the
//! leader-path page's E2, E3, E5 and E9), as step D3 builds it, through
//! the door:
//!
//! - an ask behind a live call, a write or a call, is refused `retry` at
//!   once, with every field of the answer and of the judgement, and
//!   changes nothing the door shows;
//! - a copy of it is judged afresh: refused again while the run is live,
//!   and judged by the steps below once it is not;
//! - the run is live until its handler ends, not until its answer leaves;
//! - which asks are behind: the same stream and the same partition. Not
//!   another stream; not another partition, of the same slot or of
//!   another; not a partition whose step shares the payload under another
//!   tag, or whose name is a part of the live one's, or longer;
//! - each run holds its own partition: when a run leaves, the others'
//!   names still read true, by each way a run leaves;
//! - a later run's name moves down when an earlier run leaves, by each
//!   way alone, while calls overlap round after round: the later run's
//!   partition still waits, the earlier's does not, and with the `tally`
//!   feature the names take no more room;
//! - a run gone at a loss or at a drop makes nothing wait, and a call
//!   taken under an earlier leader is never live;
//! - the stream check comes first: a repeat and a `gap` behind a live
//!   call are answered as such; and an ask slice 1 leaves out is refused
//!   `retry` first, and left out once the run has ended;
//! - a hand-in's write is never refused here, in the own stream or, with
//!   `stream-numbers.12` off, in its call's;
//! - with the `tally` feature, the judgements, and the room of the names,
//!   which is used again;
//! - with the `switch` feature, the rule switched off takes the ask.

use kernel::judge::LEFT_OUT;
use kernel::{Answer, CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, Guard};
use wire::change::{put_steps, Step, Type, STEP_MAX};
use wire::hand::{put_hand_in, put_number, Head, Outcome};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's codes these tests meet.
const UNKNOWN: u8 = 91;
const RETRY: u8 = 142;
const GAP: u8 = 144;

/// The partition most asks here are on.
const P: Step<'static> = Step::Text("p");

/// A step's payload, as the slot's hash reads it.
fn payload(part: Step<'_>) -> Vec<u8> {
    match part {
        Step::Text(t) => t.as_bytes().to_vec(),
        Step::Number(n) => {
            let mut out = Vec::new();
            wire::num::put_varint(&mut out, n);
            out
        }
    }
}

fn slot(part: Step<'_>) -> u16 {
    slot_of(&payload(part), 1)
}

/// Another partition of `p`'s slot, and one of the other slot.
fn twin() -> Step<'static> {
    ["q", "r", "s", "t", "u", "w"]
        .into_iter()
        .map(Step::Text)
        .find(|q| slot(*q) == slot(P))
        .expect("a second partition of p's slot")
}

fn far() -> Step<'static> {
    ["q", "r", "s", "t", "u", "w"]
        .into_iter()
        .map(Step::Text)
        .find(|q| slot(*q) != slot(P))
        .expect("a partition of the other slot")
}

/// One ask from outside: a whole-row set of 7, or a call, on the row
/// `[part, row]`, with its stream, its number, the number before and its
/// copy. Its reply token names the stream and the number in its ask
/// number and the copy in its link, so two asks are told apart.
#[derive(Clone, Copy, Debug)]
struct A {
    call: bool,
    stream: u64,
    number: u64,
    before: u64,
    copy: u64,
    part: Step<'static>,
    row: &'static str,
    count: u64,
}

/// Writer `stream`'s write numbered `number`, right after `number - 1`,
/// to the row `x` of `part`.
fn write(stream: u64, number: u64, part: Step<'static>) -> A {
    A { call: false, stream, number, before: number - 1, copy: 0, part, row: "x", count: 1 }
}

/// Writer `stream`'s call numbered `number`, right after `number - 1`, on
/// the row `c` of `part`.
fn call(stream: u64, number: u64, part: Step<'static>) -> A {
    A { call: true, row: "c", ..write(stream, number, part) }
}

impl A {
    fn copy(self, copy: u64) -> A {
        A { copy, ..self }
    }
    fn before(self, before: u64) -> A {
        A { before, ..self }
    }
    fn reply(&self) -> Reply {
        let link = 10 + u32::try_from(self.copy).unwrap();
        Reply { link, tag: 4, ask: self.stream * 100 + self.number, session: 9 }
    }
    /// The call's name, as a hand-in gives it: its token's link and ask
    /// number.
    fn name(&self) -> (u32, u64) {
        (self.reply().link, self.reply().ask)
    }
}

/// An answer, as a test reads it: the link and the ask number of its
/// reply token, its copy, its code and its version's sequence.
type Said = (u32, u64, u64, u8, Option<u64>);

fn said(a: &Answer) -> Said {
    (a.reply.link, a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()))
}

/// The answer `code` to `a`, with no version.
fn refused(a: A, code: u8) -> Said {
    (a.reply().link, a.reply().ask, a.copy, code, None)
}

/// Done at the version of sequence `seq`, to `a`.
fn done(a: A, seq: u64) -> Said {
    (a.reply().link, a.reply().ask, a.copy, 0, Some(seq))
}

/// The answer of `a`, a call, by `code`: to the copy taken.
fn ended(a: A, code: u8) -> Said {
    refused(a, code)
}

fn bytes(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

/// A hand-in of the call `call`: `sets` whole-row sets on rows of `part`,
/// numbered in the run from `first`, and whether the handler ends.
fn hand_bytes(call: A, first: u64, part: Step<'static>, sets: &[&str], ends: bool) -> Vec<u8> {
    let (link, ask) = call.name();
    let head = Head { resource: OPTS.resource, group: OPTS.group, link, ask };
    let value = bytes(&Value::Int(1));
    let outcome = if ends { Outcome::Ended(&value) } else { Outcome::Goes };
    let mut out = Vec::new();
    put_hand_in(&mut out, &head, outcome, u64::try_from(sets.len()).unwrap());
    for (row, number) in sets.iter().zip(first..) {
        put_number(&mut out, number);
        put_ask_write(&mut out, Type::Update, &[part, Step::Text(row)], &[], None, Some(&value), Guard::None);
    }
    out
}

/// One group on one copy, and every entry it appended.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    term: Option<u64>,
    log: Vec<(u64, u64, Vec<u8>)>,
}

impl T {
    /// A new copy that leads in `term`, with nothing to fold.
    fn new(term: u64) -> T {
        let mut t = T { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), term: None, log: Vec::new() };
        t.gain(term, &[]);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// Gives one ask through the door, a write by `Asks` and a call by
    /// `Call`: the answers that go at once.
    fn ask(&mut self, a: A) -> Vec<Said> {
        if a.call {
            let mut rows = Vec::new();
            put_steps(&mut rows, &[a.part, Step::Text(a.row)]);
            let rows = Reader::new(&rows).steps().expect("a test's row key reads strictly");
            let ask = CallAsk {
                reply: a.reply(),
                stream: a.stream,
                number: a.number,
                floor: 0,
                copy: a.copy,
                before: a.before,
                rows,
            };
            self.step(Input::Call(ask));
            return self.now();
        }
        let value = bytes(&Value::Int(7));
        let mut item = Vec::new();
        put_ask_write(&mut item, Type::Update, &[a.part, Step::Text(a.row)], &[], None, Some(&value), Guard::None);
        let mut keys = Keys::new();
        let write = Reader::new(&item).ask_write(&mut keys).expect("a test's write reads strictly");
        let parts = wire::ask::AskParts {
            stream: a.stream,
            number: a.number,
            floor: 0,
            copy: a.copy,
            before: a.before,
            count: a.count,
            item: wire::ask::Item::Write(write),
        };
        self.step(Input::Asks(&[kernel::Ask { reply: a.reply(), parts }]));
        self.now()
    }

    /// The ask, which must be taken: a write waits for its record, and a
    /// call's take answers nothing.
    fn taken(&mut self, a: A) {
        let before = self.g.open().1;
        assert_eq!(self.ask(a), [], "{a:?} is taken, and answers nothing yet");
        assert_eq!(self.g.open().1, before + 1, "{a:?} leaves one record");
    }

    /// The ask, which must be refused `retry`, at once, leaving the door's
    /// whole state as it was, and with the tally the running calls' room.
    fn behind(&mut self, a: A) {
        let stood = self.stand();
        #[cfg(feature = "tally")]
        let room = self.g.room().calls;
        assert_eq!(self.ask(a), [refused(a, RETRY)], "{a:?} is behind a live call");
        assert_eq!(self.stand(), stood, "{a:?}, refused, changes nothing");
        #[cfg(feature = "tally")]
        assert_eq!(self.g.room().calls, room, "{a:?}, refused, takes no room of the running calls");
        #[cfg(feature = "tally")]
        assert_eq!(self.judged(), [(kernel::Verdict::Retry, None, self.mark_of(a))], "{a:?} is judged retry");
    }

    /// The log-end mark of the ask's stream in its partition's slot, 0 when
    /// the stream has none.
    #[cfg(feature = "tally")]
    fn mark_of(&self, a: A) -> u64 {
        let mut mark = 0;
        self.g.log_end(&self.c, &mut |e| {
            if let kernel::EndItem::Mark { slot: at, stream, mark: m } = e {
                if at == u32::from(slot(a.part)) && stream == a.stream {
                    mark = m;
                }
            }
        });
        mark
    }

    /// A hand-in of `call`, with whole-row sets on `sets` of `part`
    /// numbered from `first`: the answers at once.
    fn hand(&mut self, call: A, first: u64, part: Step<'static>, sets: &[&str], ends: bool) -> Vec<Said> {
        let bytes = hand_bytes(call, first, part, sets, ends);
        self.step(Input::HandIn(&bytes));
        self.now()
    }

    /// The handler of `call` ends, with no change.
    fn end(&mut self, call: A) -> Vec<Said> {
        self.hand(call, 1, P, &[], true)
    }

    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// The open batch sealed and appended as the next entry: its index.
    fn seal_append(&mut self) -> u64 {
        self.step(Input::Seal { clock: 50 });
        let data = core::mem::take(&mut self.fx.batch);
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

    /// The open batch sealed, appended, committed and applied: the answers
    /// its commit sent.
    fn through(&mut self) -> Vec<Said> {
        let index = self.seal_append();
        let sent = self.commit(index);
        let (i, term, data) = self.log.last().unwrap().clone();
        self.step(Input::Apply(Entry { index: i, term, data: &data }));
        sent
    }

    /// The entries past what the copy applied, as a gain or a drop takes
    /// them.
    fn tail(&self) -> Vec<(u64, u64, Vec<u8>)> {
        let applied = self.g.applied();
        self.log.iter().filter(|e| e.0 > applied).cloned().collect()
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

    /// The open batch sealed, and Raft drops it: the answers.
    fn seal_drop(&mut self) -> Vec<Said> {
        self.step(Input::Seal { clock: 50 });
        assert!(!self.fx.batch.is_empty(), "a test drops a batch that holds records");
        let tail = self.tail();
        let tail: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target: Some(2), tail: &tail }, &mut self.fx);
        self.now()
    }

    /// A take: the calls it hands up, each by its name.
    fn take(&mut self) -> Vec<(u32, u64)> {
        self.step(Input::Take);
        self.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect()
    }

    /// Everything the door shows of the group's state: the whole log end,
    /// the applied tables and rows, the open batch's bytes and count, and
    /// each answer that waits.
    fn stand(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("end {e:?}")));
        self.g.table(&mut |t| out.push(format!("table {t:?}")));
        self.g.rows(&self.c, &mut |k, v, val| out.push(format!("row {k:?} {v:?} {val:?}")));
        out.sort_unstable();
        let (open, count) = self.g.open();
        out.push(format!("open {count} {open:?}"));
        self.g.waiting_hands(&mut |a, hand| out.push(format!("waits {a:?} {hand}")));
        out.push(format!("applied {}", self.g.applied()));
        out
    }

    /// What the last step judged, when the tally is built: the verdict,
    /// the sequence it was stamped with, and the mark.
    #[cfg(feature = "tally")]
    fn judged(&self) -> Vec<(kernel::Verdict, Option<u64>, u64)> {
        self.fx.judged.iter().map(|j| (j.verdict, j.stamped.map(|v| v.seq()), j.mark)).collect()
    }
}

/// Set in a copy of this test binary that a test below runs, to the last
/// part of the rule id the copy switches off.
const COPY: &str = "KERNEL_RUN_STREAM_TEST_COPY";

/// In a copy of this binary, what the copy was given.
fn copy_of() -> Option<String> {
    std::env::var(COPY).ok()
}

/// In a copy of this binary, the rule the copy names goes off. A test
/// calls it after it made its group, since making one switches every rule
/// on.
fn switch_in_copy() {
    #[cfg(feature = "switch")]
    match copy_of().as_deref() {
        Some("16") => rule::switch_off("stream-numbers.16"),
        Some("12") => rule::switch_off("stream-numbers.12"),
        _ => {}
    }
}

/// Runs the test `name` alone in a copy of this binary with the rule
/// `id` names off: whether it passed, and what it printed.
#[cfg(feature = "switch")]
fn in_copy(name: &str, id: &str) -> (bool, String) {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--test-threads", "1"])
        .env(COPY, id)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success() && text.contains(" 1 passed;"), text)
}

#[test]
fn an_ask_behind_a_live_call_is_refused_retry_at_once_and_changes_nothing() {
    let mut t = T::new(2);
    switch_in_copy();
    // Writer 1 writes to p, then calls on p: the call is taken and runs.
    t.taken(write(1, 1, P));
    let running = call(1, 2, P);
    t.taken(running);
    let stood = t.stand();
    // Its next write to p: `retry`, at once, with nothing but the code.
    let w = write(1, 3, P);
    assert_eq!(t.ask(w), [refused(w, RETRY)], "stream-numbers.16: a write behind a live call is refused retry");
    let a = t.fx.answers[0];
    let want =
        Answer { reply: w.reply(), copy: 0, code: RETRY, version: None, current: None, skipped: false, server: None };
    assert_eq!(format!("{a:?}"), format!("{want:?}"), "the whole answer: the ask's token and copy, and the code alone");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Retry, None, 2)], "judged retry, no stamp, the mark as it stands");
    assert_eq!(t.stand(), stood, "the refused write changes nothing");
    // Its next call on p: the same, and no run is made.
    let c = call(1, 3, P);
    assert_eq!(t.ask(c), [refused(c, RETRY)], "a call behind a live call is refused retry");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Retry, None, 2)]);
    assert_eq!(t.stand(), stood, "the refused call changes nothing");
    assert_eq!(t.take(), [running.name()], "the take hands up the call that runs, and not the one refused");
    // Nothing of either waits: the commit answers the first write alone,
    // and a loss the one call that runs.
    assert_eq!(t.through(), [done(write(1, 1, P), 1)]);
    assert_eq!(t.lose(), [ended(running, UNKNOWN)], "one call runs: the refused call made no run");
}

#[cfg(feature = "switch")]
#[test]
fn stream_numbers_16_switched_off_takes_the_ask_behind_a_live_call() {
    // Gate 10 (DESIGN 5.4): the test above, in a copy of this binary with
    // the rule off, goes red where the write must be refused.
    if copy_of().is_some() {
        return;
    }
    let name = "an_ask_behind_a_live_call_is_refused_retry_at_once_and_changes_nothing";
    let (passed, text) = in_copy(name, "16");
    let bite = "stream-numbers.16: a write behind a live call is refused retry";
    assert!(!passed && text.contains(" 1 failed;") && text.contains(bite), "the copy with the rule off:\n{text}");
}

#[test]
fn a_copy_of_a_refused_ask_is_judged_afresh() {
    let mut t = T::new(2);
    let running = call(1, 1, P);
    t.taken(running);
    assert_eq!(t.through(), [], "the take record commits, and answers nothing");
    assert_eq!(t.take(), [running.name()]);
    let (w, c) = (write(1, 2, P), call(1, 2, P));
    // Each copy is refused again, to its own token and copy number, and
    // nothing is kept for the number.
    for copy in [0, 1, 7] {
        t.behind(w.copy(copy));
        t.behind(c.copy(copy));
    }
    // The handler ends, its take record long committed: the call is
    // answered and leaves. The next copy is judged by the steps below.
    assert_eq!(t.end(running), [ended(running, 0)]);
    t.taken(w.copy(8));
    // The number is now at the mark: a copy of the call that shared it is
    // a repeat of the write, which waits for the write's record.
    assert_eq!(t.ask(c.copy(8)), [], "a repeat: its answer waits");
    #[cfg(feature = "tally")]
    assert_eq!(t.judged(), [(kernel::Verdict::Repeat, None, 2)]);
}

#[test]
fn a_run_is_live_until_its_handler_ends_and_not_until_its_answer_leaves() {
    let mut t = T::new(2);
    let running = call(1, 1, P);
    t.taken(running);
    let w = write(1, 2, P);
    t.behind(w);
    // The take record commits, the call goes up, its handler hands in a
    // write and goes on: live through each.
    assert_eq!(t.through(), []);
    t.behind(w.copy(1));
    assert_eq!(t.take(), [running.name()]);
    t.behind(w.copy(2));
    assert_eq!(t.hand(running, 1, P, &["h"], false), [], "the handed-in write waits for its record");
    t.behind(w.copy(3));
    // The handler ends with one more write, so the call's answer waits
    // for that record: the run is not live from here.
    assert_eq!(t.hand(running, 2, P, &["i"], true), [], "the end waits for the run's records");
    t.taken(w.copy(4));
    // The commit sends the handed-in writes' answers, the write's, then
    // the call's.
    let sent = t.through();
    assert_eq!(sent.len(), 4);
    assert_eq!(sent[2..], [done(w.copy(4), 4), ended(running, 0)]);
}

#[test]
fn another_writer_and_another_partition_are_not_behind() {
    let mut t = T::new(2);
    let (twin, far) = (twin(), far());
    assert!(slot(twin) == slot(P) && slot(far) != slot(P) && twin != P);
    t.taken(call(1, 1, P));
    // Another writer to the partition.
    t.taken(write(2, 1, P));
    t.taken(call(3, 1, P));
    // The writer to another partition of the slot, which shares the
    // stream's numbers, and to a partition of the other slot.
    t.taken(write(1, 2, twin));
    t.taken(write(1, 1, far));
    t.taken(call(1, 2, far));
    // Still behind on its own partition; and now on the other slot's too.
    t.behind(write(1, 3, P));
    t.behind(call(1, 3, P));
    t.behind(write(1, 3, far));
    // A row of the partition is the partition: another row is behind.
    t.behind(A { row: "another-row", ..write(1, 3, P) });
}

#[test]
fn a_partition_is_named_by_its_steps_tag_and_all_of_its_payload() {
    // The text of the one byte 5 and the number 5 share a payload, and so
    // a slot and the stream's numbers there: they are two partitions.
    let (text, number) = (Step::Text("\u{5}"), Step::Number(5));
    assert_eq!(payload(text), payload(number));
    let mut t = T::new(2);
    t.taken(call(1, 1, text));
    t.taken(write(1, 2, number));
    t.behind(write(1, 3, text));
    t.taken(call(1, 3, number));
    t.behind(write(1, 4, number));
    // The same for the smallest and the largest number of one byte, the
    // only numbers whose bytes are a text's.
    for (stream, n) in (2..).zip([0u8, 127]) {
        let as_text: &'static str = Box::leak(char::from(n).to_string().into_boxed_str());
        let (text, number) = (Step::Text(as_text), Step::Number(u64::from(n)));
        assert_eq!(payload(text), payload(number));
        let mut t = T::new(2);
        t.taken(call(stream, 1, number));
        t.taken(write(stream, 2, text));
        t.behind(write(stream, 3, number));
    }
    // The largest number a step holds, of eight bytes, and one that
    // differs from it in the last byte alone.
    let (big, near) = (Step::Number(STEP_MAX), Step::Number(STEP_MAX ^ (1 << 52)));
    assert_eq!(payload(big)[..7], payload(near)[..7]);
    let mut t = T::new(2);
    t.taken(call(1, 1, big));
    let same_slot = slot(big) == slot(near);
    t.taken(write(1, if same_slot { 2 } else { 1 }, near));
    t.behind(write(1, if same_slot { 3 } else { 2 }, big));
    // A name that starts another, in each order; the empty name; and a
    // long name that differs in its last byte. Each writer has a stream
    // of its own here, since the names fall in either slot.
    let long = "p".repeat(300);
    let long_a: &'static str = Box::leak(format!("{long}a").into_boxed_str());
    let long_b: &'static str = Box::leak(format!("{long}b").into_boxed_str());
    let pairs = [("ab", "abc"), ("abc", "ab"), ("", "a"), ("a", ""), (long_a, long_b)];
    for (stream, (live, other)) in (1..).zip(pairs) {
        let mut t = T::new(2);
        t.taken(call(stream, 1, Step::Text(live)));
        // The other name: taken, unless it falls in the other slot, where
        // the stream starts at 1 again.
        let same_slot = slot(Step::Text(live)) == slot(Step::Text(other));
        t.taken(write(stream, if same_slot { 2 } else { 1 }, Step::Text(other)));
        let next = if same_slot { 3 } else { 2 };
        t.behind(write(stream, next, Step::Text(live)));
    }
}

/// Three calls of writer 1 ran on `parts`, numbered 1 to 3, and the one
/// on `parts[gone]` left: the writer's next ask is behind on each of the
/// other two, and then taken on the one whose run left.
fn stays_and_gone(t: &mut T, parts: &[Step<'static>; 3], gone: usize) {
    for (k, part) in parts.iter().enumerate() {
        if k != gone {
            t.behind(write(1, 4, *part));
            t.behind(call(1, 4, *part));
        }
    }
    t.taken(write(1, 4, parts[gone]));
    // The stream's mark moved; the two that stay still hold theirs.
    for (k, part) in parts.iter().enumerate() {
        if k != gone {
            t.behind(write(1, 5, *part));
        }
    }
}

#[test]
fn each_run_holds_its_own_partition_when_another_leaves() {
    // Three calls of one writer run on three partitions of one slot, with
    // names of three lengths. Each way a run leaves, the two that stay
    // still make their own partitions wait, and the one gone does not.
    let pick = |stem: &str| {
        (0u32..)
            .map(|n| Step::Text(Box::leak(format!("{stem}{n}").into_boxed_str())))
            .find(|part| slot(*part) == slot(P))
            .expect("some name falls in each slot")
    };
    let parts = [pick("k"), pick("kk-two"), pick("kkk-three-long")];
    assert!(parts[0] != parts[1] && parts[1] != parts[2]);
    for leaves in 0..3 {
        // By its end, its take record committed: answered at once.
        let mut t = T::new(2);
        let calls = [call(1, 1, parts[0]), call(1, 2, parts[1]), call(1, 3, parts[2])];
        for c in calls {
            t.taken(c);
        }
        assert_eq!(t.through(), []);
        assert_eq!(t.end(calls[leaves]), [ended(calls[leaves], 0)]);
        stays_and_gone(&mut t, &parts, leaves);
        // By a commit that answers its end, which waited.
        let mut t = T::new(2);
        for c in calls {
            t.taken(c);
        }
        assert_eq!(t.end(calls[leaves]), [], "the end waits for the take record");
        assert_eq!(t.through(), [ended(calls[leaves], 0)]);
        stays_and_gone(&mut t, &parts, leaves);
        // By a drop of the batch that holds its take record: the calls
        // before it were appended and stay, and it and those after go.
        let mut t = T::new(2);
        for c in &calls[..leaves] {
            t.taken(*c);
        }
        if leaves > 0 {
            t.seal_append();
        }
        for c in &calls[leaves..] {
            t.taken(*c);
        }
        let gone: Vec<Said> = calls[leaves..].iter().map(|c| ended(*c, UNKNOWN)).collect();
        assert_eq!(t.seal_drop(), gone);
        let next = u64::try_from(leaves).unwrap() + 1;
        for (k, part) in parts.iter().enumerate() {
            if k < leaves {
                t.behind(write(1, next, *part));
            }
        }
        // The first partition whose run went takes the writer's next
        // number; the mark moved, so the others are asked no more here.
        t.taken(write(1, next, parts[leaves]));
    }
}

#[test]
fn a_run_gone_at_a_loss_makes_nothing_wait_and_a_call_of_an_earlier_term_is_not_live() {
    let mut t = T::new(2);
    let running = call(1, 1, P);
    t.taken(running);
    t.seal_append();
    let w = write(1, 2, P);
    t.behind(w);
    // The loss answers the call; the retry left nothing to answer.
    assert_eq!(t.lose(), [ended(running, UNKNOWN)]);
    // The copy gains again with the take record in its tail: the fold
    // puts the call's number at the mark and makes no run. The take
    // record has not committed in this term, and no end ever came.
    let tail = t.tail();
    t.gain(3, &tail);
    assert!(t.take().is_empty(), "no call runs in the new term");
    t.taken(w.copy(1));
    // The rule holds in the new term: a call taken there is live there.
    let again = call(1, 3, P);
    t.taken(again);
    t.behind(write(1, 4, P));
    assert_eq!(t.lose(), [refused(w.copy(1), UNKNOWN), ended(again, UNKNOWN)]);
}

#[test]
fn a_run_gone_at_a_drop_makes_nothing_wait_and_one_that_stays_does() {
    let mut t = T::new(2);
    // Writer 1's call is in an entry appended; writer 2's is in the batch
    // sealed after it, which Raft drops.
    let stays = call(1, 1, P);
    t.taken(stays);
    t.seal_append();
    let gone = call(2, 1, P);
    t.taken(gone);
    let (w1, w2) = (write(1, 2, P), write(2, 2, P));
    t.behind(w1);
    t.behind(w2);
    assert_eq!(t.seal_drop(), [ended(gone, UNKNOWN)], "the drop answers the call, and no ask that was refused");
    // Writer 1's run stays, live. Writer 2's left, and its call's number
    // is a hole: its write names the number before the call's
    // (`stream-numbers.14`), and is taken.
    t.behind(w1.copy(1));
    t.taken(w2.copy(1).before(0));
    assert_eq!(t.take(), [stays.name()]);
}

#[test]
fn a_repeat_and_a_gap_are_answered_before_the_check_for_a_live_run() {
    let mut t = T::new(2);
    let first = write(1, 1, P);
    t.taken(first);
    assert_eq!(t.through(), [done(first, 1)]);
    t.taken(call(1, 2, P));
    // A copy of the write, at or below the mark: its kept answer.
    assert_eq!(t.ask(first.copy(1)), [done(first.copy(1), 1)], "a repeat, not retry");
    // A number whose number before is above the mark: `gap`.
    let far_on = write(1, 5, P);
    assert_eq!(t.ask(far_on), [refused(far_on, GAP)], "a gap, not retry");
    // Right after the mark: behind the call.
    t.behind(write(1, 3, P));
}

#[test]
fn an_ask_slice_1_leaves_out_is_refused_retry_first_and_left_out_once_the_run_ended() {
    let mut t = T::new(2);
    let running = call(1, 1, P);
    t.taken(running);
    assert_eq!(t.through(), []);
    // An ask of two items, which slice 1 leaves out.
    let two = A { count: 2, ..write(1, 2, P) };
    t.behind(two);
    assert_eq!(t.end(running), [ended(running, 0)]);
    assert_eq!(t.ask(two.copy(1)), [refused(two.copy(1), LEFT_OUT)]);
}

#[test]
fn a_hand_ins_write_is_never_refused_behind_a_live_call() {
    // Writer 1 has two calls that run: one on a partition of the other
    // slot, taken first, and one on p. The handler of the call on p
    // writes to the other call's partition, and to its own. Neither write
    // is refused: a hand-in's write is the run's own. In the own stream
    // no run could match. With `stream-numbers.12` off the write goes in
    // its call's stream under its call's number, which is past that
    // stream's mark in the other slot, and the other call is live there:
    // only the check passing over a hand-in's write keeps it from
    // `retry`. A copy of this binary runs this test so (below).
    let mut t = T::new(2);
    switch_in_copy();
    let far = far();
    let other = call(1, 1, far);
    t.taken(other);
    t.taken(write(1, 1, P));
    t.taken(write(1, 2, P));
    let running = call(1, 3, P);
    t.taken(running);
    assert_eq!(t.through(), [done(write(1, 1, P), 1), done(write(1, 2, P), 2)]);
    assert_eq!(t.take(), [other.name(), running.name()]);
    let records = t.g.open().1;
    assert_eq!(t.hand(running, 1, far, &["h"], false), [], "the write to the other call's partition is not refused");
    assert_eq!(t.g.open().1, records + 1, "it is taken, and leaves its record");
    #[cfg(feature = "tally")]
    assert!(matches!(t.judged()[..], [(kernel::Verdict::Taken(_), Some(2), _)]), "{:?}", t.judged());
    // From outside, the writer's own asks to both partitions are behind.
    // In the copy the handed-in write took the call's number, 3, in the
    // other slot, so the writer's next number there is 4, not 2.
    t.behind(write(1, 4, P));
    let next = if copy_of().as_deref() == Some("12") { 4 } else { 2 };
    t.behind(write(1, next, far));
}

#[cfg(feature = "switch")]
#[test]
fn a_hand_ins_write_in_its_calls_stream_is_not_refused_either() {
    // The test above, in a copy of this binary with `stream-numbers.12`
    // off, still passes: the handed-in write is in writer 1's stream, to
    // a partition where a call of writer 1 is live, and is taken.
    if copy_of().is_some() {
        return;
    }
    let (passed, text) = in_copy("a_hand_ins_write_is_never_refused_behind_a_live_call", "12");
    assert!(passed, "the copy with stream-numbers.12 off:\n{text}");
}

/// How the older of two overlapping runs leaves the running calls.
#[derive(Clone, Copy, Debug)]
enum Leaves {
    /// Its handler ends with every record of its run committed: the call
    /// is answered in the step of that hand-in (`Calls::leave`).
    End,
    /// Its handler ends in the hand-in that hands in a write, so the end
    /// waits: the commit of that write answers it (`Calls::committed`).
    Commit,
    /// Its handler hands in a write and goes on, and the batch that holds
    /// that write is dropped: its newest record went (`Calls::dropped`).
    Drop,
}

/// Calls overlap for 60 rounds: each is taken while the call of the round
/// before still runs, in a stream of its own, on one of five partitions
/// whose names differ in length and in every byte, so a name read at a
/// wrong place in the names' buffer is another name. In each round the
/// older run leaves by `way`, and by no other, while the newer stays.
/// Then the newer run's writer is behind on the newer run's partition,
/// and the older run's writer is taken on the older's.
///
/// With the `tally` feature the running calls' room after each round past
/// the tenth is the room after the tenth: when the older run leaves, the
/// newer run's name moves down to the buffer's start (`Calls::close_up`).
/// A name left where it was still reads true, so no answer says whether
/// it moved; but then, with a later run always there, the names never
/// close up and their buffer grows by a name a call (DESIGN 2.5). Each
/// way runs alone, so no other way's close-up hides a name one way left.
fn a_later_runs_name_moves_down(way: Leaves) {
    let parts: Vec<Step<'static>> = [11usize, 23, 37, 49, 61]
        .into_iter()
        .zip('a'..)
        .map(|(len, letter)| Step::Text(Box::leak(letter.to_string().repeat(len).into_boxed_str())))
        .collect();
    let mut t = T::new(2);
    let mut older: Option<(A, Step<'static>)> = None;
    #[cfg(feature = "tally")]
    let mut room = 0;
    for round in 0..60u64 {
        let part = parts[usize::try_from(round).unwrap() % parts.len()];
        // The call is number 1 of its stream, and its writer's next ask
        // number 2.
        let newer = call(10 + round, 1, part);
        t.taken(newer);
        if let Some((old, old_part)) = older {
            match way {
                Leaves::End => {
                    // The newer call's take record commits; the older's
                    // did a round ago, and its handler handed in nothing.
                    t.through();
                    assert_eq!(t.end(old), [ended(old, 0)], "round {round}: the end is answered at once");
                }
                Leaves::Commit => {
                    assert_eq!(t.hand(old, 1, old_part, &["h"], true), [], "round {round}: the write and the end wait");
                    assert_eq!(t.through().last(), Some(&ended(old, 0)), "round {round}: the commit answers the call");
                }
                Leaves::Drop => {
                    // Every record so far commits, the older call's take
                    // record among them. Then its handler's write is alone
                    // in the batch dropped: the write is `unknown`, then
                    // its call.
                    t.through();
                    assert_eq!(t.hand(old, 1, old_part, &["h"], false), [], "round {round}: the write waits");
                    assert_eq!(t.seal_drop(), [ended(old, UNKNOWN); 2], "round {round}: the write, then its call");
                }
            }
            // The newer run stays, live, and its name reads true where it
            // sits now. The older run left: its partition waits no more.
            t.behind(write(newer.stream, 2, part));
            t.taken(write(old.stream, 2, old_part));
        }
        assert_eq!(t.take(), [newer.name()], "round {round}: the newer call goes up, once");
        older = Some((newer, part));
        #[cfg(feature = "tally")]
        {
            let now = t.g.room().calls;
            if round == 9 {
                room = now;
                assert!(room > 0, "the running calls hold room");
            }
            assert!(round <= 9 || now == room, "round {round}: the names' room grew from {room} to {now}, {way:?}");
        }
    }
}

#[test]
fn a_later_runs_name_moves_down_when_an_earlier_run_ends_at_once() {
    a_later_runs_name_moves_down(Leaves::End);
}

#[test]
fn a_later_runs_name_moves_down_when_a_commit_answers_an_earlier_run() {
    a_later_runs_name_moves_down(Leaves::Commit);
}

#[test]
fn a_later_runs_name_moves_down_when_a_drop_takes_an_earlier_run() {
    a_later_runs_name_moves_down(Leaves::Drop);
}

#[cfg(feature = "tally")]
#[test]
fn the_room_of_the_running_calls_names_is_used_again() {
    // Rounds of calls on partitions with names of many lengths. The calls
    // of a round leave one of four ways: each ended in the step of its
    // hand-in, in an order that moves with the round; each ended while its
    // take record has not committed, and answered by the commit; the batch
    // of their take records dropped; and a loss, with a gain after. The
    // first four rounds take each way once. Then each way has nine rounds
    // in a row, alone, so that no other way's leaving hides a name it
    // kept. From the fourth round on the running calls' room is the same,
    // round after round: a name's room is given back each way.
    let names: Vec<&'static str> = (1..=24).map(|n| &*Box::leak("n".repeat(n * 5).into_boxed_str())).collect();
    let mut term = 2;
    let mut t = T::new(term);
    let mut numbers = [0u64; 2];
    let mut room = 0;
    for round in 0..40usize {
        let stood = numbers;
        let mut calls = Vec::new();
        for (k, name) in names.iter().enumerate() {
            let part = Step::Text(name);
            let n = &mut numbers[usize::from(slot(part))];
            *n += 1;
            // One stream a partition, so no call is behind another; the
            // numbers are a slot's, shared by its streams here, so each
            // names 0 as the number before.
            let c = call(1 + u64::try_from(k).unwrap(), *n, part).before(0);
            t.taken(c);
            calls.push(c);
        }
        // The order the calls end in: from a place that moves with the
        // round, in steps of 7, which shares no factor with their count.
        let order: Vec<A> = (0..calls.len()).map(|k| calls[(k * 7 + round) % calls.len()]).collect();
        let way = if round < 4 { round } else { (round - 4) / 9 };
        match way {
            0 => {
                assert_eq!(t.through(), []);
                assert_eq!(t.take().len(), calls.len());
                for c in order {
                    assert_eq!(t.end(c), [ended(c, 0)]);
                }
            }
            1 => {
                for c in order {
                    assert_eq!(t.end(c), [], "the end waits for the take record");
                }
                let sent: Vec<Said> = calls.iter().map(|c| ended(*c, 0)).collect();
                assert_eq!(t.through(), sent, "the commit answers each call, in the order taken");
            }
            2 => {
                let gone: Vec<Said> = calls.iter().map(|c| ended(*c, UNKNOWN)).collect();
                assert_eq!(t.seal_drop(), gone);
                numbers = stood;
            }
            _ => {
                let gone: Vec<Said> = calls.iter().map(|c| ended(*c, UNKNOWN)).collect();
                assert_eq!(t.lose(), gone);
                term += 1;
                let tail = t.tail();
                t.gain(term, &tail);
                numbers = stood;
            }
        }
        if round == 3 {
            room = t.g.room().calls;
            assert!(room > 0, "the running calls hold room");
        }
        if round > 3 {
            assert_eq!(t.g.room().calls, room, "round {round}: the same calls again take no more room");
        }
    }
}

/// CP11 (DESIGN 2.5, "The running calls at once"; 5.5): what the running
/// calls' list costs, read by its counts, inside `calls.rs`, with the bounds
/// written before the first run. `n` calls of stream 7 run, each on a
/// partition of its own; then each of the card's three rows is counted
/// alone, a leave both ways. A pin read by its counts: no bar on time.
#[cfg(feature = "tally")]
mod cp11 {
    use super::*;
    use kernel::tally::CallList;

    /// The running calls' stream.
    const RUNS: u64 = 7;
    /// Asks a row of asks judges, in one step.
    const ASKS: u64 = 64;

    fn part(name: String) -> Step<'static> {
        Step::Text(String::leak(name))
    }

    fn less(a: CallList, b: CallList) -> CallList {
        CallList {
            walked: a.walked - b.walked,
            names: a.names - b.names,
            compared: a.compared - b.compared,
            names_moved: a.names_moved - b.names_moved,
            moved: a.moved - b.moved,
        }
    }

    /// A copy that leads, with `n` calls of [`RUNS`] taken and through,
    /// all running: the copy and the calls, oldest first.
    fn running(n: u64) -> (T, Vec<A>) {
        let mut t = T::new(1);
        // Stream numbers run in each slot: a call names no number before
        // its own, since the one before may be in the other slot.
        let calls: Vec<A> = (0..n).map(|i| call(RUNS, i + 1, part(format!("c{i}"))).before(0)).collect();
        for c in &calls {
            t.taken(*c);
            assert_eq!(t.through(), [], "a take answers nothing");
        }
        (t, calls)
    }

    /// The asks judged in one step, sealed, appended, committed and
    /// applied: none refused, all done. What the list cost.
    fn judged(t: &mut T, asks: &[A]) -> CallList {
        let value = bytes(&Value::Int(7));
        let items: Vec<Vec<u8>> = asks
            .iter()
            .map(|a| {
                let mut item = Vec::new();
                put_ask_write(
                    &mut item,
                    Type::Update,
                    &[a.part, Step::Text(a.row)],
                    &[],
                    None,
                    Some(&value),
                    Guard::None,
                );
                item
            })
            .collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&items)
            .map(|(a, item)| {
                let write = Reader::new(item).ask_write(&mut keys).expect("a test's write reads strictly");
                // Stream numbers run in each slot, and a writer's asks are
                // on partitions of both: each names no number before it.
                let parts = wire::ask::AskParts {
                    stream: a.stream,
                    number: a.number,
                    floor: a.number,
                    copy: 0,
                    before: 0,
                    count: 1,
                    item: wire::ask::Item::Write(write),
                };
                kernel::Ask { reply: a.reply(), parts }
            })
            .collect();
        let before = t.g.tally().call_list;
        t.step(Input::Asks(&list));
        assert_eq!(t.now(), [], "no ask is refused at once");
        let sent = t.through();
        assert_eq!(sent.len(), asks.len(), "every ask is done at the commit");
        assert!(sent.iter().all(|s| s.3 == 0), "every ask is done");
        less(t.g.tally().call_list, before)
    }

    /// One more call of [`RUNS`] taken and through, then the handler of
    /// `leaves` ended, `None` for the new call's: what the list cost.
    fn leave(t: &mut T, calls: &[A], leaves: Option<usize>) -> CallList {
        let n = u64::try_from(calls.len()).unwrap();
        let more = call(RUNS, n + 1, part(format!("c{n}"))).before(0);
        let before = t.g.tally().call_list;
        t.taken(more);
        assert_eq!(t.through(), []);
        let who = leaves.map_or(more, |i| calls[i]);
        assert_eq!(t.end(who), [ended(who, 0)], "the end is answered at once");
        less(t.g.tally().call_list, before)
    }

    /// A count, a whole row's, within `most` times `per`.
    fn within(what: &str, n: u64, got: u64, per: u64, most: u64) {
        assert!(got <= per * most, "{what} at {n} running calls: {got}, more than {per} times {most}");
    }

    /// D's cut (DESIGN 2.5, "The running calls at once"): an ask reads its
    /// partition's name only when a run of its own stream is live. With 8
    /// calls of stream 7 running, 64 asks from other writers read no name,
    /// and 64 from stream 7 read one each; the answers are the same.
    #[test]
    fn an_ask_reads_its_partitions_name_only_when_its_own_stream_runs_a_call() {
        let (mut t, _) = running(8);
        let asks: Vec<A> = (0..ASKS).map(|k| write(100 + k % 8, k / 8 + 1, part(format!("p{k}")))).collect();
        assert_eq!(judged(&mut t, &asks).names, 0, "another stream's asks read no name");
        let (mut t, _) = running(8);
        let asks: Vec<A> = (0..ASKS).map(|k| write(RUNS, 9 + k, part(format!("p{k}")))).collect();
        assert_eq!(judged(&mut t, &asks).names, ASKS, "the running calls' own stream's asks read theirs");
    }

    #[test]
    fn what_the_running_calls_list_costs_stays_within_its_bounds() {
        for n in [1u64, 8, 64, 256] {
            // 1: an ask from a stream with no running call.
            let (mut t, _) = running(n);
            let asks: Vec<A> = (0..ASKS).map(|k| write(100 + k % 8, k / 8 + 1, part(format!("p{k}")))).collect();
            let one = judged(&mut t, &asks);
            within("row 1, walked", n, one.walked, ASKS, n);
            within("row 1, names", n, one.names, ASKS, 1);
            within("row 1, compared", n, one.compared, ASKS, 0);
            within("row 1, names moved", n, one.names_moved, ASKS, 0);
            within("row 1, moved", n, one.moved, ASKS, 0);
            assert!(one.walked >= ASKS * n, "row 1 at {n}: the walk is counted");
            // 2: an ask from the running calls' own stream.
            let (mut t, _) = running(n);
            let asks: Vec<A> = (0..ASKS).map(|k| write(RUNS, n + 1 + k, part(format!("p{k}")))).collect();
            let two = judged(&mut t, &asks);
            within("row 2, walked", n, two.walked, ASKS, n + 1);
            within("row 2, names", n, two.names, ASKS, 1);
            within("row 2, compared", n, two.compared, ASKS, n);
            within("row 2, names moved", n, two.names_moved, ASKS, 0);
            within("row 2, moved", n, two.moved, ASKS, 0);
            assert!(two.compared >= ASKS * n, "row 2 at {n}: the names compared are counted");
            // 3: a leave, the others staying: the newest leaves.
            let (mut t, calls) = running(n);
            let newest = leave(&mut t, &calls, None);
            within("row 3 newest, walked", n, newest.walked, 1, 3 * n + 2);
            within("row 3 newest, names", n, newest.names, 1, 1);
            within("row 3 newest, compared", n, newest.compared, 1, n);
            within("row 3 newest, names moved", n, newest.names_moved, 1, n);
            within("row 3 newest, moved", n, newest.moved, 1, 0);
            assert!(newest.names_moved >= n, "row 3 at {n}: the names moved are counted");
            // 3: the oldest leaves, so every other run moves down a place.
            let (mut t, calls) = running(n);
            let oldest = leave(&mut t, &calls, Some(0));
            within("row 3 oldest, walked", n, oldest.walked, 1, 2 * n + 2);
            within("row 3 oldest, names", n, oldest.names, 1, 1);
            within("row 3 oldest, compared", n, oldest.compared, 1, n);
            within("row 3 oldest, names moved", n, oldest.names_moved, 1, n);
            within("row 3 oldest, moved", n, oldest.moved, 1, n);
            assert!(oldest.names_moved >= n, "row 3 at {n}: the names moved are counted");
        }
    }
}
