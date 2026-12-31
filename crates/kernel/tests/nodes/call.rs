//! N-call (server/DESIGN.md 2.9): a method's call through Node.
//!
//! - A path call at the leader is taken and handed up once as kind 2, the
//!   link and the whole `ASK`, after its resource's kind 10; a run's hand-ins
//!   in call 1, each write answered as kind 9 with its number in the run, and
//!   the call's end on its link at its commit, with its value or its reason;
//!   a late hand-in's writes `unknown`; no leader known, refused at once; a
//!   loss before the take, `unknown` and no kind 2; a write before a call in
//!   one frame judged first; a call forwarded once with its path and method,
//!   its end relayed back; an own ask and a hand-in in one call 1; and the
//!   hand-in's faults, each a panic after its record.
//! - A root call is taken at once on any server, and its end of group "none"
//!   is answered at once; an own call of the line is taken at its leader and
//!   handed up on local link 0 with bit 31.
//! - A table lost (spec/DISK.md 2.6), or one its server says it waits for:
//!   each call it runs is `unknown`, a root call too, and one that comes
//!   after a loss is told `moved`.

use super::*;
use kernel::Threads;
use wire::tape::Hand;

/// A path call of method `m`, its argument the int 7, on
/// `["<a partition of group g>", "r"]`: ask `ask` on its link, number
/// `number` in stream 5, with a check that passes. The whole `ASK` message.
pub(super) fn call(ask: u64, g: u16, number: u64) -> Vec<u8> {
    call_on(ask, g, 5, number)
}

/// A call as [`call`], on stream `stream`.
fn call_on(ask: u64, g: u16, stream: u64, number: u64) -> Vec<u8> {
    call_in(NAME, ask, g, stream, number)
}

/// A call as [`call_on`], of resource `name`.
fn call_in(name: &'static str, ask: u64, g: u16, stream: u64, number: u64) -> Vec<u8> {
    let p = part(g);
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&p), Step::Text("r")], &[]);
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream,
        number,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: number - 1,
        stage: 0,
        path: &path,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(&mut out, "m", &v);
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("a row's call reads strictly");
    out
}

/// One hand-in for the call of `link` and `ask` in group `g`: `outcome`,
/// then each of `numbers` a whole-row set of `["<a partition of g>",
/// "h<n>"]` to the int n.
fn hand_in(g: u16, link: u32, ask: u64, outcome: Outcome<'_>, numbers: &[u64]) -> Vec<u8> {
    hand_in_of(id(), g, link, ask, outcome, numbers)
}

/// A hand-in as [`hand_in`], of the resource of id `resource`.
fn hand_in_of(resource: [u8; 16], g: u16, link: u32, ask: u64, outcome: Outcome<'_>, numbers: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    let head = Head { resource, group: g, link, ask };
    put_hand_in(&mut b, &head, outcome, u64::try_from(numbers.len()).unwrap());
    let p = part(g);
    for &n in numbers {
        put_number(&mut b, n);
        let row = format!("h{n}");
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
        put_ask_write(&mut b, Type::Update, &[Step::Text(&p), Step::Text(&row)], &[], None, Some(&v), Guard::None);
    }
    b
}

/// A hand-in's entry in call 1: local link 0, verb 0, flags 0, its length,
/// then its bytes.
fn hand_entry(bytes: &[u8]) -> Vec<u8> {
    let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    [&0u32.to_le_bytes()[..], &[0, 0], &len, bytes].concat()
}

/// An int's value bytes.
fn int(n: i32) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(n));
    v
}

/// A text's value bytes.
fn text(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Text(s.into()));
    v
}

/// An item a take gave, as the main thread reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Up {
    /// Kind 2: the link, then the whole `ASK` message.
    Call(u32, Vec<u8>),
    /// Kind 9 of a handed-in write: the call's link and ask number, the
    /// write's number in the run, and its answer.
    Hand(u32, u64, u64, A),
    /// Kind 9 of an own ask: number 0.
    Own(A),
    /// Any other kind.
    Kind(u8),
}

/// A call's end as it went on a link: its link, ask, code, value and
/// reason.
#[derive(Clone, Debug, PartialEq, Eq)]
struct End {
    link: u32,
    ask: u64,
    code: u8,
    result: Option<Vec<u8>>,
    reason: Option<String>,
    /// Where its run wrote: each slot, with its last sequence there.
    places: Option<Vec<(u16, u64)>>,
}

impl End {
    fn wrote(self, places: &[(u16, u64)]) -> End {
        End { places: Some(places.to_vec()), ..self }
    }
}

impl T {
    /// One call 1 of `b`: the count Node took.
    fn line1(&mut self, b: &[u8]) -> u64 {
        self.step(NodeIn::Line(LineCall::HandIn(b)));
        self.out.line
    }

    /// A take that hands the kind 10: both groups of `NAME` are held and
    /// applied from their open, and the main thread knows the resource.
    fn held(&mut self) {
        assert!(items(&self.take(1 << 16)).iter().any(|i| i.0 == 10));
    }

    /// A take's items, as the main thread reads them, notices (kind 7)
    /// passed over: these rows read calls and answers.
    fn ups(&mut self) -> Vec<Up> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (kind, body) in items(&self.take(1 << 16)).into_iter().filter(|i| i.0 != 7) {
            let mut r = wire::Reader::new(&body);
            match kind {
                2 => {
                    let link = r.u32().unwrap();
                    out.push(Up::Call(link, body[4..].to_vec()));
                }
                9 => {
                    let link = r.u32().unwrap();
                    let ask = r.varint().unwrap();
                    let number = r.varint().unwrap();
                    assert_eq!(r.u8().unwrap(), ANSWER);
                    let flags = r.u8().unwrap();
                    let len = r.u32().unwrap();
                    let a = read_a(link, flags, r.take(u64::from(len)).unwrap(), &mut keys);
                    assert!(r.is_done(), "the message ends the item");
                    assert_eq!(a.ask, ask, "the item's ask number is its answer's");
                    out.push(if number == 0 { Up::Own(a) } else { Up::Hand(link, ask, number, a) });
                }
                k => out.push(Up::Kind(k)),
            }
        }
        out
    }

    /// The last step's `ANSWER`s, each with its value and its reason.
    fn ends(&self) -> Vec<End> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (link, f) in &self.out.frames {
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                out.push(End {
                    link: *link,
                    ask: a.ask,
                    code: a.code,
                    result: a.result.map(<[u8]>::to_vec),
                    reason: a.reason.map(String::from),
                    places: a.places.map(|p| {
                        let slots = wire::Reader::new(p).places().unwrap();
                        slots.map(|(slot, at)| (slot, at.seq())).collect()
                    }),
                });
            }
        }
        out
    }

    /// The last step's one batch, of group `g`, committed: the answers
    /// that commit sent.
    fn place(&mut self, g: u16) -> Vec<End> {
        let batch = self.proposed();
        assert_eq!(batch.len(), 1, "one batch proposed");
        assert_eq!(batch[0].0, g);
        self.ack(T::key(g));
        self.ends()
    }
}

/// A call's end, done, with its value.
fn ended(link: u32, ask: u64, value: Vec<u8>) -> End {
    End { link, ask, code: DONE, result: Some(value), reason: None, places: None }
}

#[test]
fn n_call_at_the_leader_goes_up_once_as_kind_2_and_ends_at_its_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let c = call(0, 0, 1);
    assert_eq!(t.messages(9, &c), [], "a call taken is answered at its end, not at once");
    assert!(t.out.wake, "a call taken waits for a take: the main thread is woken");
    // Its take record is the group's batch.
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(9, c.clone())], "the link, then the whole ASK message");
    assert_eq!(t.ups(), [], "a call goes up once");
    // The run's hand-in: outcome 1, the value 8, and one write.
    let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
    assert_eq!(t.line1(&hand_entry(&h)), 1);
    assert_eq!(t.ends(), [], "nothing answers before the commit");
    let end = ended(9, 0, int(8)).wrote(&[(slot(&part(0)), 2)]);
    assert_eq!(t.place(0), [end], "the call's end at the commit, with its value and where its run wrote");
    assert_eq!(t.ups(), [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2))], "the write's answer, numbered, on no link");
    t.done();
}

#[test]
fn n_call_a_run_s_hand_ins_a_throw_and_a_late_hand_in() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &call(0, 1, 1)), []);
    assert_eq!(t.place(1), []);
    assert_eq!(t.ups().len(), 1);
    // A yield: outcome 0 and two writes, answered at their commit.
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, Outcome::Goes, &[1, 2]))), 1);
    assert_eq!(t.place(1), []);
    let hands = [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2)), Up::Hand(9, 0, 2, a(9, 0, DONE).version(3))];
    assert_eq!(t.ups(), hands);
    // A throw: `threw`, its reason a text, with the write made since.
    let threw = Outcome::Refused { code: 56, reason: &text("boom") };
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, threw, &[3]))), 1);
    let end = End { link: 9, ask: 0, code: 56, result: None, reason: Some("boom".into()), places: None };
    assert_eq!(t.place(1), [end]);
    assert_eq!(t.ups(), [Up::Hand(9, 0, 3, a(9, 0, DONE).version(4))]);
    // A hand-in for the call, ended: late, each change `unknown` at once.
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, Outcome::Goes, &[4]))), 1);
    assert_eq!(t.proposed(), []);
    assert_eq!(t.ups(), [Up::Hand(9, 0, 4, a(9, 0, UNKNOWN))]);
    t.done();
}

/// A reason that is not a text goes as an empty text; a code with no
/// reason field carries none.
#[test]
fn n_call_a_reason_that_is_no_text() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    for (ask, code, reason, said) in
        [(0, 56, int(3), Some("")), (1, 22, text("a, b"), Some("a, b")), (2, 4, text("m"), None)]
    {
        assert_eq!(t.messages(9, &call(ask, 0, ask + 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        let refused = Outcome::Refused { code, reason: &reason };
        assert_eq!(t.line1(&hand_entry(&hand_in(0, 9, ask, refused, &[]))), 1);
        // An end that logs nothing waits for the take record alone, which
        // committed: it goes in the hand-in's own step.
        let end = End { link: 9, ask, code, result: None, reason: said.map(String::from), places: None };
        assert_eq!(t.ends(), [end]);
        assert_eq!(t.proposed(), []);
    }
    t.done();
}

/// A client's ask numbers on a link rise (SHAPES 7.5 field 1). A call that
/// repeats the number of an earlier call on its link, on the stream of the
/// first or on another, breaks the link's rule: the link closes `bad-shape`
/// as for any bad frame, and the call goes nowhere.
#[test]
fn n_call_a_repeated_or_falling_ask_number_closes_the_link() {
    for (second, why) in [
        (call(0, 0, 2), "the same ask number, the same stream"),
        (call_on(0, 0, 6, 1), "the same ask number, another stream"),
    ] {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.held();
        t.client(9);
        assert_eq!(t.messages(9, &call(0, 0, 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        assert_eq!(t.frame(9, &framed(&second, 1)), [(9, BAD_SHAPE)], "{why}");
        assert_eq!(t.proposed(), [], "{why}: no call was taken");
        // The first call runs on, its link gone: its end goes nowhere, its
        // write's answer goes up, and nothing panics.
        let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
        assert_eq!(t.line1(&hand_entry(&h)), 1);
        assert_eq!(t.place(0), [], "{why}");
        assert_eq!(t.ups().len(), 1, "{why}: the write's answer");
        // A lower number falls too, on a link that is up.
        t.client(10);
        assert_eq!(t.messages(10, &call_on(3, 0, 7, 1)), []);
        assert_eq!(t.frame(10, &framed(&call_on(2, 0, 7, 2), 1)), [(10, BAD_SHAPE)], "{why}: a falling number");
        t.done();
    }
}

/// Plain writes keep nothing by link and ask number, so a repeated number
/// is no hole: each is judged by its stream and answered by its number.
#[test]
fn n_a_write_that_repeats_an_ask_number_is_judged_and_answered_as_any_write() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let mut other = w(0, 0, 1);
    other.stream = 6;
    assert_eq!(t.messages(9, &w(0, 0, 1).bytes()), []);
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    assert_eq!(t.messages(9, &other.bytes()), []);
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    t.done();
}

/// A close ends the runs of its resource: the kind 9 a hand-in's commit
/// queued for a write of one goes with it, and one of another resource stays.
#[test]
fn n_call_a_close_drops_the_queued_kind_9_of_its_resource_s_runs() {
    for close in [false, true] {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.held();
        t.client(9);
        assert_eq!(t.messages(9, &call(0, 0, 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
        assert_eq!(t.line1(&hand_entry(&h)), 1);
        assert_eq!(t.place(0), [ended(9, 0, int(8)).wrote(&[(slot(&part(0)), 2)])]);
        // The write's kind 9 is queued, not taken yet.
        if close {
            t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
            assert_eq!(t.ups(), [], "a closed resource's run gets no kind 9");
        } else {
            assert_eq!(t.ups(), [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2))]);
        }
        t.done();
    }
}

#[test]
fn n_call_with_no_leader_is_refused_and_a_loss_before_the_take_sends_no_kind_2() {
    let mut t = T::cluster();
    t.held();
    t.client(9);
    let none = t.messages(9, &call(0, 0, 1));
    assert_eq!(none, [a(9, 0, NO_LEADER).hints(NONE).sent()], "no leader known: refused at once");
    t.gain(0, 1);
    assert_eq!(t.messages(9, &call(1, 0, 1)), []);
    assert_eq!(t.lose(0), [a(9, 1, UNKNOWN).hints(NONE).sent()]);
    assert_eq!(t.ups(), [Up::Kind(3), Up::Kind(3)], "the gain and the loss, and no call");
    t.done();
}

#[test]
fn n_call_a_write_before_a_call_in_one_frame_is_judged_first() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let both = [w(0, 0, 1).bytes(), call(1, 0, 2)].concat();
    assert_eq!(t.messages(9, &both), [], "no gap: the write came first and is judged first");
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    assert_eq!(t.ups().len(), 1, "the call goes up");
    t.done();
}

/// A write's done answer on `link`, with field 12, as a row reads it.
fn ended_write(link: u32, ask: u64, seq: u64) -> End {
    let _ = seq;
    End { link, ask, code: DONE, result: None, reason: None, places: None }
}

/// A call goes up after its resource's kind 10. The open's
/// kind 10 waits from the open, and a call needs a copy that leads, so a
/// take gives the kind 10 first, then the call; a call that waits for its
/// kind 10 is a root call's, on a reopen before its restore (the rows of
/// root calls below).
#[test]
fn n_call_goes_up_after_its_resource_s_kind_10() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(9);
    let c = call(0, 0, 1);
    assert_eq!(t.messages(9, &c), []);
    assert_eq!(t.ups(), [Up::Kind(3), Up::Kind(10), Up::Call(9, c)], "kind 10 before kind 2");
    t.done();
}

#[test]
fn n_call_forwarded_once_with_its_path_and_method_and_its_end_relayed_back() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(9);
    assert_eq!(t.tick(5), []);
    let c = call(4, 0, 2);
    t.messages(9, &c);
    let (link, f) = t.out.frames[0].clone();
    assert_eq!(link, 2);
    let read = frame::read(&f, frame::CAP).unwrap();
    let m = read.messages().next().unwrap();
    let mut keys = Keys::new();
    let q = wire::ask::ask(m.flags, m.body, &mut keys).unwrap();
    let mine = wire::ask::ask(c[1], &c[6..], &mut keys).unwrap();
    assert_eq!((q.kind, q.ask, q.resource, q.check.is_none()), (AskKind::Call, 0, id(), true));
    assert_eq!((q.rows.bytes(), q.path.bytes()), (mine.rows.bytes(), mine.path.bytes()), "its path as it came");
    assert_eq!(q.call, mine.call, "its method and argument as they came");
    assert_eq!((q.stream, q.number, q.before, q.call_id), (5, 2, 1, 1));
    // The leader's end, with its value, back under the client's ask number.
    let mut places = Vec::new();
    wire::cursor::put_slots(&mut places, &[(3, Version::new(0, 12).unwrap())]);
    let said = wire::answer::Answer { result: Some(&int(8)), places: Some(&places), ..answer_said(0, DONE) };
    let mut msg = Vec::new();
    wire::answer::put_answer(&mut msg, &said).unwrap();
    t.messages(2, &msg);
    assert_eq!(t.ends(), [ended(9, 4, int(8)).wrote(&[(3, 12)])]);
    t.done();
}

/// An `ANSWER` of `code` to `ask`, every other field empty.
fn answer_said(ask: u64, code: u8) -> wire::answer::Answer<'static> {
    wire::answer::Answer::of(ask, code)
}

#[test]
fn n_call_an_own_ask_and_a_hand_in_in_one_call_1() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &call(0, 0, 1)), []);
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups().len(), 1);
    let b = [
        entry(0, &W { stream: 6, ..w(3, 0, 1).plain() }),
        hand_entry(&hand_in(0, 9, 0, Outcome::Ended(&int(1)), &[1])),
    ]
    .concat();
    assert_eq!(t.line1(&b), 2, "an own ask and a hand-in, each counted");
    assert_eq!(t.place(0), [ended(9, 0, int(1)).wrote(&[(slot(&part(0)), 3)])]);
    let got = t.ups();
    assert_eq!(got.len(), 2);
    assert!(got.contains(&Up::Own(a(0, 3, DONE).version(2))), "{got:?}");
    assert!(got.contains(&Up::Hand(9, 0, 1, a(9, 0, DONE).version(3))), "{got:?}");
    t.done();
}

/// Call 1's faults: a hand-in naming a resource not open, group 2, and flags
/// that are not 0; a hand-in of group "none" for a call Node does not keep,
/// and one that does not read. Each panics after its record, the input whole
/// as the step's one event.
#[test]
fn n_call_a_hand_in_s_faults_panic_after_their_record() {
    let other = {
        let mut b = hand_in(0, 9, 0, Outcome::Goes, &[]);
        b[..16].copy_from_slice(&[7; 16]);
        b
    };
    let two = {
        let mut b = hand_in(0, 9, 0, Outcome::Goes, &[]);
        b[16] = 2;
        b
    };
    let none = root_end(9, 0, Outcome::Ended(&int(1)));
    let goes = root_end(9, 0, Outcome::Goes);
    let mut flagged = hand_entry(&hand_in(0, 9, 0, Outcome::Goes, &[]));
    flagged[5] = 1;
    let rows: [(Vec<u8>, &str); 5] = [
        (hand_entry(&other), "a resource not open"),
        (hand_entry(&two), "group 2"),
        (hand_entry(&none), "which Node does not keep"),
        (hand_entry(&goes), "does not read"),
        (flagged, "flags 0x1"),
    ];
    for (n, (bad, says)) in rows.iter().enumerate() {
        let mut t = T::cluster();
        let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::HandIn(bad)));
        assert!(said.contains(says), "row {n}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::HandIn(bad));
        assert_eq!(grew, want, "row {n}: the step's one event is the hand-in, whole");
    }
}

/// Node's name for local link 0: bit 31 set.
const LOCAL: u32 = 1 << 31;

/// A root call of method `m`, its argument the int 7, of resource `name`:
/// ask `ask` on its link, in stream `stream` with number 0, with a check
/// that passes, and a path of no step. The whole `ASK` message.
pub(super) fn root_call(ask: u64, name: &'static str, stream: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream,
        number: 0,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    put_call(&mut out, "m", &int(7));
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("a root call reads strictly");
    out
}

/// A root call's end: one hand-in of group "none" for the call `ask` on
/// `link`, with no change.
fn root_end(link: u32, ask: u64, outcome: Outcome<'_>) -> Vec<u8> {
    let mut b = Vec::new();
    put_hand_in(&mut b, &Head::of_no_group(link, ask), outcome, 0);
    b
}

/// An own ask's entry in call 1: local link 0, then the whole message.
fn own_entry(message: &[u8]) -> Vec<u8> {
    [&0u32.to_le_bytes()[..], message].concat()
}

#[test]
fn n_call_a_root_call_is_taken_at_once_and_its_end_answered_at_once() {
    let mut t = T::reopened();
    t.client(9);
    // This copy leads nothing, and the resource is not held yet: its
    // restore has not come.
    let c = root_call(0, NAME, 5);
    assert_eq!(t.messages(9, &c), [], "taken, with no group and no leader: no answer until its end");
    assert!(!t.out.wake, "nothing to hand up before its resource's kind 10");
    assert_eq!(t.proposed(), [], "no group logs it");
    t.restore();
    assert!(t.out.wake, "the kind 10 and the call wait: the main thread is woken");
    assert_eq!(t.ups(), [Up::Kind(10), Up::Call(9, c)], "after its kind 10, the link and the whole ASK message");
    assert_eq!(t.ups(), [], "a root call goes up once");
    // Its end, of group "none": answered at once, done, with the value and
    // field 12, since its check was owed.
    assert_eq!(t.line1(&hand_entry(&root_end(9, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.ends(), [ended(9, 0, int(8))]);
    assert_eq!(t.sent(), [a(9, 0, DONE).hints(NONE).sent()], "with field 12");
    assert_eq!(t.proposed(), [], "no group logs its end");
    // One more, its end saying where the run's own asks wrote: the answer
    // says so too.
    assert_eq!(t.messages(9, &root_call(1, NAME, 5)), []);
    assert_eq!(t.ups().len(), 1);
    let (mut b, mut places) = (Vec::new(), Vec::new());
    wire::cursor::put_slots(&mut places, &[(3, Version::new(0, 12).unwrap())]);
    put_hand_in_as(&mut b, &Head::of_no_group(9, 1), Outcome::Ended(&int(8)), Some(&places), false, 0);
    assert_eq!(t.line1(&hand_entry(&b)), 1);
    assert_eq!(t.ends(), [ended(9, 1, int(8)).wrote(&[(3, 12)])]);
    // A third ends with a throw: `threw` and its reason.
    assert_eq!(t.messages(9, &root_call(2, NAME, 5)), []);
    assert!(t.out.wake, "a root call taken wakes the main thread once its kind 10 has gone");
    assert_eq!(t.ups().len(), 1);
    let threw = text("boom");
    assert_eq!(t.line1(&hand_entry(&root_end(9, 2, Outcome::Refused { code: THREW, reason: &threw }))), 1);
    assert_eq!(
        t.ends(),
        [End { link: 9, ask: 2, code: THREW, result: None, reason: Some("boom".into()), places: None }]
    );
    t.done();
}

/// A root call whose handler refuses `disk-full` (spec/HEAL.md 2.11): its
/// answer, written where an answer becomes a message (`route.rs`'s
/// `said`), names a retry-after of 1,000 ms in field 6.
#[test]
fn n_call_a_root_call_refused_disk_full_names_a_wait_of_a_second() {
    let mut t = T::reopened();
    t.client(9);
    assert_eq!(t.messages(9, &root_call(0, NAME, 5)), []);
    let full = text("full");
    assert_eq!(t.line1(&hand_entry(&root_end(9, 0, Outcome::Refused { code: code::DISK_FULL, reason: &full }))), 1);
    assert_eq!(t.sent(), [A { retry: Some(1_000), ..a(9, 0, code::DISK_FULL).hints(NONE) }.sent()]);
    t.restore();
    assert_eq!(t.ups(), [Up::Kind(10)], "the open, and no call");
    t.done();
}

/// A root call answered while it waits for its resource's kind 10 goes up
/// no more: its end took it out of the calls Node holds.
#[test]
fn n_call_a_root_call_answered_while_it_waits_for_its_kind_10_goes_up_no_more() {
    let mut t = T::reopened();
    t.client(9);
    assert_eq!(t.messages(9, &root_call(0, NAME, 5)), []);
    assert_eq!(t.ups(), [], "taken, and waiting for the kind 10");
    assert_eq!(t.line1(&hand_entry(&root_end(9, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.ends(), [ended(9, 0, int(8))], "its end answers it");
    t.restore();
    assert_eq!(t.ups(), [Up::Kind(10)], "the open, and no call");
    t.done();
}

#[test]
fn n_call_an_own_call_goes_up_on_local_link_0_with_bit_31_and_ends_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    // A root call of the line, a handler's call on its root lens: taken at
    // once, up with Node's name for the local link, ended as kind 9.
    let root = root_call(0, NAME, 6);
    assert_eq!(t.line1(&own_entry(&root)), 1);
    assert_eq!(t.ups(), [Up::Call(LOCAL, root)]);
    assert_eq!(t.line1(&hand_entry(&root_end(LOCAL, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.out.frames, [], "an own ask's answer goes on no link");
    assert_eq!(t.ups(), [Up::Own(a(0, 0, DONE).hints(ME_0))], "number 0, on local link 0, with field 12");
    // A path call of the line, at the leader of its group.
    let c = call_on(1, 0, 6, 1);
    assert_eq!(t.line1(&own_entry(&c)), 1);
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(LOCAL, c)]);
    // Its run's hand-in names that link: its write's answer comes up on it
    // with its number, and the call's end as an own ask's, number 0.
    assert_eq!(t.line1(&hand_entry(&hand_in(0, LOCAL, 1, Outcome::Ended(&int(9)), &[1]))), 1);
    assert_eq!(t.place(0), [], "nothing on a link");
    assert_eq!(t.ups(), [Up::Hand(LOCAL, 1, 1, a(LOCAL, 1, DONE).version(2)), Up::Own(a(0, 1, DONE).hints(ME_0))]);
    t.done();
}

#[test]
fn n_call_a_close_drops_a_root_call_kept() {
    let mut t = T::cluster();
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &root_call(0, NAME, 5)), []);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.sent(), [], "dropped with no answer");
    assert_eq!(t.ups(), [], "and it never goes up");
    // Its end now names a call Node does not keep: the caller's fault.
    let end = hand_entry(&root_end(9, 0, Outcome::Ended(&int(1))));
    let (said, _) = fault(&mut t, NodeIn::Line(LineCall::HandIn(&end)));
    assert!(said.contains("which Node does not keep"), "{said}");
}

/// DISK 2.6: another server start took the table. Each call it runs here is
/// `unknown` at once: a row's, a root call its handler runs, one that no
/// take handed up, which goes up no more, and one of the server's own line.
/// The kind 15 tells the main thread to end their runs, and an end already
/// on its way is dropped. A call, a root call or a plain write that comes
/// after goes to the holder, which has the methods too.
#[test]
fn n_call_a_lost_table_s_calls_are_unknown_and_later_ones_are_sent_on() {
    let unknown = |ask| End { link: 9, ask, code: UNKNOWN, result: None, reason: None, places: None };
    let mut t = methods::opened(Threads::One, &methods::options("m"));
    t.gain(0, 1);
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &[call(0, 0, 1), root_call(1, NAME, 6)].concat()), []);
    assert_eq!(t.place(0), []);
    assert_eq!(t.line1(&own_entry(&root_call(0, NAME, 7))), 1);
    assert_eq!(t.ups().len(), 3, "each is run here");
    assert_eq!(t.messages(9, &root_call(2, NAME, 6)), []);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "10.0.0.2:4000" }));
    assert_eq!(t.ends(), [0, 1, 2].map(unknown));
    assert_eq!(t.ups(), [Up::Kind(3), Up::Own(a(0, 0, UNKNOWN).hints(NONE)), Up::Kind(15)]);
    assert_eq!(t.line1(&hand_entry(&root_end(9, 1, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.out.frames, [], "answered once");
    let moved = |ask| A { retry: Some(kernel::EARLY_MS), ..a(9, ask, MOVED) }.to("10.0.0.2:4000").hints(NONE).sent();
    let sent = t.messages(9, &[call(3, 0, 2), root_call(4, NAME, 6)].concat());
    assert_eq!(sent, [moved(3), moved(4)]);
    assert_eq!(t.send(9, &[w(5, 0, 3)]), [moved(5)]);
    t.done();
}

/// The ask-number check is per link: a second link's call may carry a number
/// at or below the first link's; its link stays up and its call is taken.
#[test]
fn n_call_ask_numbers_rise_per_link_not_across_links() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    for link in [9, 10, 11] {
        t.client(link);
    }
    let (first, below, same) = (call(5, 0, 1), call_on(3, 0, 6, 1), call_on(5, 0, 7, 1));
    assert_eq!(t.messages(9, &first), []);
    assert_eq!(t.place(0), []);
    assert_eq!(t.messages(10, &below), [], "a number below the first link's: the link stays up");
    assert_eq!(t.place(0), []);
    assert_eq!(t.messages(11, &same), [], "the first link's own number: the link stays up");
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(9, first), Up::Call(10, below), Up::Call(11, same)], "each call taken");
    t.done();
}

/// A close takes the queued kind 9 of its own runs alone: a second
/// resource's run's kind 9 and an own ask's, queued before and after the
/// one it drops, stay, in their order.
#[test]
fn n_call_a_close_keeps_another_resource_s_queued_kind_9_and_an_own_ask_s_in_order() {
    const OTHER: &str = "totals";
    let other = name_hash("shop", OTHER);
    let mut t = T::cluster();
    assert_eq!(t.open(OTHER), 2);
    for r in [id(), other] {
        t.elect((r, 0), 1);
    }
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == 10).count(), 2);
    let commit = |t: &mut T, resource: [u8; 16]| t.ack((resource, 0));
    t.client(9);
    // A call of each resource, each taken at its group 0.
    let (mine, theirs) = (call(0, 0, 1), call_in(OTHER, 1, 0, 6, 1));
    assert_eq!(t.messages(9, &[&mine[..], &theirs].concat()), []);
    commit(&mut t, id());
    commit(&mut t, other);
    assert_eq!(t.ups(), [Up::Call(9, mine), Up::Call(9, theirs)]);
    // Queued in this order: the second resource's run's write, the first's,
    // then an own write to the second resource.
    assert_eq!(t.line1(&hand_entry(&hand_in_of(other, 0, 9, 1, Outcome::Goes, &[1]))), 1);
    commit(&mut t, other);
    assert_eq!(t.line1(&hand_entry(&hand_in(0, 9, 0, Outcome::Goes, &[1]))), 1);
    commit(&mut t, id());
    // With no check: field 3 names the resource, and no field 12 comes back.
    let own = W { check: None, resource: other, stream: 7, ..w(3, 0, 1) };
    assert_eq!(t.line1(&entry(0, &own)), 1);
    commit(&mut t, other);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    let got = t.ups();
    assert_eq!(got.len(), 2, "the closed resource's run's kind 9 goes, and only it: {got:?}");
    assert!(matches!(got[0], Up::Hand(9, 1, 1, _)), "the second resource's run's first: {got:?}");
    assert!(matches!(&got[1], Up::Own(x) if x.ask == 3 && x.code == DONE), "then the own ask's: {got:?}");
    t.done();
}
