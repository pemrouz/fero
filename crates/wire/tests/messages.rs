//! The link messages (SHAPES 7.1 to 7.6), read strictly: a corpus of good
//! messages reads, and each read message written again gives its bytes
//! back, so a message has one legal form; each refusal is by name and
//! leaves nothing half read; and seeded mutations of the corpus are read
//! strictly, refused by name or read in their one legal form. A frame of
//! the corpus reads back each message; `tests/frame.rs` checks the frame
//! itself.

mod draw;
mod link_common;

use draw::Rng;
use link_common::again;
use wire::answer::{
    self, put_answer, put_check_answer, put_granted, Answer, Grant, Group, Member, Run as LayoutRun, Shape,
};
use wire::ask::{
    self, begin_ask, put_ask_mark, put_ask_marked_write, put_ask_write, put_call, AskHead, AskKind, AskParts, Check,
    Guard, Item, NO_PATH,
};
use wire::change::{put_change, put_key, Step, Type};
use wire::crc::crc32;
use wire::cursor::{put_slots, Place};
use wire::flow::{
    self, begin_delta, begin_snap, end_snap, put_credit, put_cut_row, put_end, put_piece, put_row, put_run, put_sub,
    put_whole, At, Places, Start, Until, CUT, FIRST, LAST, PIECE,
};
use wire::frame::{self, begin, end_message, seal, ANSWER, ASK, CAP, CREDIT, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::{put_hello, put_ping, Hello, Ping, Role};
use wire::num::{put_u32, put_varint};
use wire::raft::{self, AppendHead, Appended, Data, Head as RaftHead, Kind, TimeoutNow, Vote, Voted};
use wire::record::{put_change_record, put_mark_record, Numbers, MARK_STREAM};
use wire::rows::{Change, Conf, MemberChange};
use wire::tape::Group as RaftGroup;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused, Version};

const RES: [u8; 16] = [7; 16];
const DERIVER: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

/// A place in a group's log.
fn entry(epoch: u32, index: u64, count: u64) -> Place {
    Place { at: v(epoch, index), count }
}

fn value(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// A write's ask: one item, no path.
fn ask_head(kind: AskKind, count: u64) -> AskHead<'static> {
    AskHead {
        ask: 3,
        kind,
        resource: RES,
        check: None,
        stream: 9,
        number: 4,
        floor: 2,
        copy: 0,
        // A hint carries 0; every other ask its attempt's count, from 1.
        call_id: if matches!(kind, AskKind::Hint) { 0 } else { 7 },
        time_left: 5000,
        before: 3,
        stage: 0,
        path: NO_PATH,
        count,
    }
}

/// Every good message of the corpus, each its whole bytes.
fn corpus() -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut m = Vec::new();
    let hello = Hello::client("shop", 1, [5; 16]);
    put_hello(&mut m, &hello).unwrap();
    all.push(core::mem::take(&mut m));
    put_hello(&mut m, &Hello { role: Role::Member, member: [9; 16], ..hello }).unwrap();
    all.push(core::mem::take(&mut m));
    put_ping(&mut m, Ping::at(1_700_000_000_000)).unwrap();
    all.push(core::mem::take(&mut m));
    put_ping(&mut m, Ping { draining: true, retiring: true, ..Ping::at(1) }).unwrap();
    all.push(core::mem::take(&mut m));

    // A write with a version guard, the resource check riding it.
    let at = begin_ask(
        &mut m,
        &AskHead { check: Some(Check { name: "orders", version: 1, incarnation: 0 }), ..ask_head(AskKind::Write, 1) },
    );
    put_ask_write(
        &mut m,
        Type::Update,
        &[Step::Text("u1")],
        &[Step::Text("a")],
        None,
        Some(&[0x05, 0x0a]),
        Guard::Version(v(0, 4)),
    );
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    // A deriver's marked write and bare mark.
    let at = begin_ask(
        &mut m,
        &AskHead { stream: DERIVER, number: 76801, floor: 76801, before: 0, ..ask_head(AskKind::Write, 1) },
    );
    put_ask_marked_write(&mut m, Type::Update, &[Step::Text("o:u1")], &[], None, Some(&[0x05, 0x0a]), Guard::None);
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_ask(
        &mut m,
        &AskHead { stream: DERIVER, number: 77055, floor: 76801, before: 76801, ..ask_head(AskKind::Write, 1) },
    );
    put_ask_mark(&mut m, 9);
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    // A path call, its call id the top of its range, and a root call.
    let mut path = Vec::new();
    put_key(&mut path, &[Step::Text("u1")], &[Step::Text("cart")]);
    let at = begin_ask(&mut m, &AskHead { path: &path, call_id: u64::MAX, ..ask_head(AskKind::Call, 0) });
    put_call(&mut m, "add", &value(&Value::Int(3)));
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_ask(&mut m, &AskHead { number: 0, floor: 0, before: 0, ..ask_head(AskKind::Call, 0) });
    put_call(&mut m, "ping", &value(&Value::Null));
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    // A hint.
    let at = begin_ask(
        &mut m,
        &AskHead {
            resource: [0; 16],
            check: Some(Check { name: "orders", version: 1, incarnation: 0 }),
            number: 0,
            floor: 0,
            before: 0,
            ..ask_head(AskKind::Hint, 0)
        },
    );
    end_message(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));

    // Answers: done with a version, skipped, a call's result, and each
    // refusal that carries a field, and a hint's answer with the layout.
    let done = Answer { version: Some(v(0, 77)), ..Answer::of(3, 0) };
    put_answer(&mut m, &done).unwrap();
    all.push(core::mem::take(&mut m));
    put_answer(&mut m, &Answer { version: None, skipped: true, ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    let result = value(&Value::Text("ok".into()));
    put_answer(&mut m, &Answer { version: None, result: Some(&result), ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    put_answer(
        &mut m,
        &Answer { version: None, code: 141, retry_after: Some(0), moved_to: Some("10.0.0.2:7000"), ..done },
    )
    .unwrap();
    all.push(core::mem::take(&mut m));
    put_answer(&mut m, &Answer { version: None, code: 50, current: Some(v(0, 80)), ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    put_answer(&mut m, &Answer { version: None, code: 52, reason: Some("too many"), ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    put_answer(&mut m, &Answer { version: None, code: 75, retry_after: Some(250), ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    let members = [
        Member { peer: 1, id: [1; 16], address: "10.0.0.1:7000" },
        Member { peer: 2, id: [2; 16], address: "10.0.0.2:7000" },
    ];
    let groups = [
        Group { number: 0, incarnation: 0, members: &members, leader: 1 },
        Group { number: 1, incarnation: 0, members: &members[..1], leader: 255 },
    ];
    let layout = [LayoutRun { first: 0, len: 2048, group: 0 }, LayoutRun { first: 2048, len: 2048, group: 1 }];
    let mut check = Vec::new();
    put_check_answer(&mut check, &RES, (1, 0), &layout, &groups, Shape::Grouped);
    let check = Reader::new(&check).check_answer().unwrap();
    put_answer(&mut m, &Answer { version: None, check: Some(check), ..done }).unwrap();
    all.push(core::mem::take(&mut m));

    // Subscriptions: from a place in the group's log, from now, a one-time
    // read, a log read.
    put_whole(&mut m, 1, &RES, 0, entry(1, 7, 0)).unwrap();
    all.push(core::mem::take(&mut m));
    put_sub(&mut m, 2, &RES, flow::WHOLE, flow::STATE, 1, &[], None).unwrap();
    all.push(core::mem::take(&mut m));
    put_sub(&mut m, 3, &RES, flow::ONE_READ, flow::STATE, 0, &[], Some(&[Step::Text("u1")])).unwrap();
    all.push(core::mem::take(&mut m));
    put_sub(&mut m, 7, &RES, flow::ONE_READ, flow::STATE, 0, &[], Some(&[Step::Text("u1"), Step::Text("m1")])).unwrap();
    all.push(core::mem::take(&mut m));
    put_sub(&mut m, 4, &RES, flow::WHOLE, flow::LOG, 0, &[(7, v(0, 300))], None).unwrap();
    all.push(core::mem::take(&mut m));
    // A partition's link, from its slot and from now: "eu" is slot 655.
    put_sub(&mut m, 5, &RES, flow::PARTITION, flow::STATE, 0, &[(655, v(0, 12))], Some(&[Step::Text("eu")])).unwrap();
    all.push(core::mem::take(&mut m));
    put_sub(&mut m, 6, &RES, flow::PARTITION, flow::STATE, 0, &[], Some(&[Step::Text("eu")])).unwrap();
    all.push(core::mem::take(&mut m));
    // Log reads over a link (spec/LOG.md pick 1): each start and each end,
    // on the root, a partition, a row of two steps and a field.
    let eu = [Step::Text("eu")];
    let row = [Step::Text("eu"), Step::Number(7)];
    let name = [Step::Text("name")];
    let place = [(655, v(0, 12))];
    type From<'a> = At<Places<'a>>;
    type Read<'a> = (From<'a>, (&'a [Step<'a>], &'a [Step<'a>]), Start, Until<From<'a>>);
    let now: From<'_> = At::Slots(&[]);
    let reads: [Read<'_>; 9] = [
        (now, (&[], &[]), Start::Place, Until::Never),
        (At::Entry(entry(0, 300, 2)), (&[], &[]), Start::Place, Until::Place(now)),
        (now, (&[], &[]), Start::Earliest, Until::Place(At::Entry(entry(0, 0, 0)))),
        (now, (&[], &[]), Start::Time(1_767_000_000_000), Until::Time(1_767_000_360_000)),
        (now, (&eu, &[]), Start::Version(v(0, 12)), Until::Version(v(1, 3))),
        (At::Slots(&place), (&row, &name), Start::Back(5), Until::Never),
        (now, (&eu, &name), Start::Back(1_000), Until::Place(now)),
        (At::Entry(entry(0, 300, 0)), (&row, &name), Start::Place, Until::Place(At::Entry(entry(0, 301, 4)))),
        (now, (&eu, &[]), Start::Earliest, Until::Place(At::Slots(&place))),
    ];
    for (n, (cursor, lens, start, end)) in (7..).zip(reads) {
        flow::put_log_read(&mut m, n, &RES, 0, cursor, lens, start, end).unwrap();
        all.push(core::mem::take(&mut m));
    }

    // Pictures: one part, and a first and a last part. A picture's place
    // is its rows' slots at their versions: "u1" is slot 2,035 and "u2"
    // slot 2,470 (FNV-1a 64, low 12 bits).
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text("u1")]);
    let mut key2 = Vec::new();
    wire::change::put_steps(&mut key2, &[Step::Text("u2")]);
    let row = value(&Value::Object(vec![("a".into(), Value::Int(1))]));
    let at = begin_snap(&mut m, 1, FIRST | LAST, None, &[(2035, v(0, 7))]);
    put_row(&mut m, &key, v(0, 7), &row);
    end_snap(&mut m, at, 1).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_snap(&mut m, 1, FIRST, None, &[]);
    put_row(&mut m, &key, v(0, 7), &row);
    put_row(&mut m, &key2, v(1, 3), &value(&Value::Null));
    end_snap(&mut m, at, 2).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_snap(&mut m, 1, LAST, None, &[(2035, v(0, 7)), (2470, v(1, 3))]);
    end_snap(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    // A row cut across three parts (question 27): its head and first piece,
    // a piece alone, then its last piece before a whole row.
    let big = value(&Value::Text("abcdefghij".into()));
    let mut key3 = Vec::new();
    wire::change::put_steps(&mut key3, &[Step::Text("u3")]);
    let whole = wire::num::len64(&big);
    let at = begin_snap(&mut m, 1, FIRST | CUT, None, &[]);
    put_row(&mut m, &key, v(0, 7), &row);
    put_cut_row(&mut m, &key3, v(0, 9), whole, &big[..5]);
    end_snap(&mut m, at, 2).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_snap(&mut m, 1, CUT | PIECE, None, &[]);
    put_piece(&mut m, &big[5..9]);
    end_snap(&mut m, at, 0).unwrap();
    all.push(core::mem::take(&mut m));
    let at = begin_snap(&mut m, 1, LAST | PIECE, None, &[(2035, v(0, 7))]);
    put_piece(&mut m, &big[9..]);
    put_row(&mut m, &key2, v(1, 3), &value(&Value::Null));
    end_snap(&mut m, at, 1).unwrap();
    all.push(core::mem::take(&mut m));

    // A whole resource's picture: its entry, then the slots written to, or none.
    for place in [&[][..], &[(2035, v(0, 7))]] {
        let at = begin_snap(&mut m, 1, FIRST | LAST, Some(v(0, 300)), place);
        end_snap(&mut m, at, 0).unwrap();
        all.push(core::mem::take(&mut m));
    }

    // A DELTA of two runs: a change, then a deriver's bare mark; a
    // partition's, then a whole resource's, each run with its index.
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&[0x05, 0x0a]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut recs = Vec::new();
    put_change_record(&mut recs, 7, &Numbers { stream: 9, number: 4, floor: 2 }, &c);
    let split = recs.len();
    put_mark_record(&mut recs, 8, &Numbers { stream: DERIVER, number: 77055, floor: 76801 }, 9);
    // The slots touched are the records' own: the mark's output slot 9 at
    // sequence 8, and "u1"'s slot 2,035 at sequence 7.
    for whole in [false, true] {
        let at = begin_delta(&mut m, 1, whole, &[(9, v(0, 8)), (2035, v(0, 7))], 2);
        put_run(&mut m, 1_700_000_000_000, 1, whole.then_some(300));
        m.extend_from_slice(&recs[..split]);
        put_run(&mut m, 12, 1, whole.then_some(2));
        m.extend_from_slice(&recs[split..]);
        end_message(&mut m, at, 0).unwrap();
        let sent = Reader::new(&m).message().unwrap();
        let d = flow::delta(sent.flags, sent.body, &mut Keys::new()).unwrap();
        let of = d.runs.map(|r| r.index).collect::<Vec<_>>();
        assert_eq!((d.whole, of), (whole, if whole { vec![300, 302] } else { vec![0, 0] }));
        all.push(core::mem::take(&mut m));
    }

    // Ends: a plain end, moved, expired.
    put_end(&mut m, 1, wire::code::END, None, None).unwrap();
    all.push(core::mem::take(&mut m));
    put_end(&mut m, 1, flow::MOVED, Some("10.0.0.3:7000"), None).unwrap();
    all.push(core::mem::take(&mut m));
    put_end(&mut m, 1, flow::EXPIRED, None, Some(At::Slots(&[(3, v(0, 2))]))).unwrap();
    all.push(core::mem::take(&mut m));
    put_end(&mut m, 1, flow::EXPIRED, None, Some(At::Entry(entry(0, 300, 0)))).unwrap();
    all.push(core::mem::take(&mut m));
    all.extend(raft_corpus());
    // A disk short and a stop drained (SHAPES 7.3 field 2, bits 2 and 3).
    put_ping(&mut m, Ping { full: true, drained: true, ..Ping::at(2) }).unwrap();
    all.push(core::mem::take(&mut m));
    // A write's answers with their group's grant (SHAPES 7.5 field 14,
    // V5-99): done at the most, a conflict at 1, a check's answer at 300.
    let done = Answer { version: Some(v(0, 12)), ..Answer::of(9, 0) };
    put_granted(&mut m, &done, Some(&Grant::new(512))).unwrap();
    all.push(core::mem::take(&mut m));
    put_granted(&mut m, &Answer { version: None, code: 50, current: Some(v(0, 80)), ..done }, Some(&Grant::new(1)))
        .unwrap();
    all.push(core::mem::take(&mut m));
    let mut check = Vec::new();
    put_check_answer(
        &mut check,
        &RES,
        (1, 0),
        &[LayoutRun { first: 0, len: 4096, group: 0 }],
        &groups[..1],
        Shape::Rows,
    );
    let check = Reader::new(&check).check_answer().unwrap();
    put_granted(&mut m, &Answer { version: None, check: Some(check), ..done }, Some(&Grant::new(300))).unwrap();
    all.push(core::mem::take(&mut m));
    // A call's done answer, its result and where its run wrote (SHAPES 7.5
    // field 15; spec/METHODS.md pick 20).
    let mut places = Vec::new();
    put_slots(&mut places, &[(0, v(0, 12)), (4095, v(2, 1 << 40))]);
    put_answer(&mut m, &Answer { version: None, result: Some(&[2]), places: Some(&places), ..done }).unwrap();
    all.push(core::mem::take(&mut m));
    // A link's window, then a free of 0 bytes and one of many (SHAPES 7.6).
    put_credit(&mut m, 0, 2 << 20).unwrap();
    all.push(core::mem::take(&mut m));
    put_credit(&mut m, 0, 0).unwrap();
    all.push(core::mem::take(&mut m));
    put_credit(&mut m, 0, u64::MAX).unwrap();
    all.push(core::mem::take(&mut m));
    // A log reader's own (spec/LOG.md pick 8).
    put_credit(&mut m, 9, 1 << 20).unwrap();
    all.push(core::mem::take(&mut m));
    all
}

/// A Raft message's common fields.
fn raft_head(term: u64) -> RaftHead {
    RaftHead { group: RaftGroup { resource: RES, group: 1 }, incarnation: 0, from: 0x1111, to: 0x2222, term }
}

/// A sealed batch of one record, the bytes an `APPEND` carries whole.
fn a_batch(term: u64) -> Vec<u8> {
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&[0x05, 0x0a]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut b = Vec::new();
    wire::batch::begin(&mut b);
    put_change_record(&mut b, 5, &Numbers { stream: 9, number: 3, floor: 2 }, &c);
    let head = wire::batch::Head { resource: RES, group: 1, term, base: 5, time: 1_700_000_000_000 };
    wire::batch::seal(&mut b, &head, 1).unwrap();
    b
}

/// The Raft verbs of slice 1 (SHAPES 7.4), each form and flag.
fn raft_corpus() -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut m = Vec::new();
    for (pre, transfer) in [(false, false), (true, false), (false, true), (true, true)] {
        raft::put_vote(&mut m, &Vote { head: raft_head(5), last_term: 4, last_index: 300, pre, transfer }).unwrap();
        all.push(core::mem::take(&mut m));
        raft::put_voted(&mut m, &Voted { head: raft_head(5), pre, refused: transfer }).unwrap();
        all.push(core::mem::take(&mut m));
    }
    // Entries: a batch, Raft's own empty entry, another batch, a member
    // change; none; a heartbeat with a context and without; a read index
    // with its context.
    let (one, two) = (a_batch(5), a_batch(6));
    let fields =
        AppendHead { head: raft_head(6), prev_term: 5, prev_index: 70, commit: 69, kind: Kind::Entries, context: None };
    let at = raft::begin_append(&mut m, &fields, 4);
    raft::put_entry(&mut m, 5, Data::Batch(&one));
    raft::put_entry(&mut m, 6, Data::Empty);
    raft::put_entry(&mut m, 6, Data::Batch(&two));
    raft::put_entry(&mut m, 6, Data::Member(Conf::Simple(MemberChange { change: Change::Learner, peer: 0x3333 })));
    raft::end_append(&mut m, at, &fields).unwrap();
    all.push(core::mem::take(&mut m));
    let at = raft::begin_append(&mut m, &fields, 0);
    raft::end_append(&mut m, at, &fields).unwrap();
    all.push(core::mem::take(&mut m));
    for (kind, context) in
        [(Kind::Heartbeat, Some(&[1u8, 2, 3][..])), (Kind::Heartbeat, None), (Kind::ReadIndex, Some(&[0; 16][..]))]
    {
        let f = AppendHead { kind, context, prev_term: 0, prev_index: 0, ..fields };
        let at = raft::begin_append(&mut m, &f, 0);
        raft::end_append(&mut m, at, &f).unwrap();
        all.push(core::mem::take(&mut m));
    }
    let answer = Appended {
        head: raft_head(6),
        index: 73,
        hint_index: 0,
        hint_term: 0,
        kind: Kind::Entries,
        refused: false,
        context: None,
        unhealthy: false,
    };
    for a in [
        answer,
        Appended { unhealthy: true, ..answer },
        Appended { refused: true, index: 70, hint_index: 65, hint_term: 4, ..answer },
        Appended { kind: Kind::Heartbeat, index: 0, context: Some(&[1, 2, 3]), ..answer },
        Appended { kind: Kind::Heartbeat, index: 0, ..answer },
        Appended { kind: Kind::ReadIndex, index: 69, context: Some(&[0; 16]), ..answer },
    ] {
        raft::put_appended(&mut m, &a).unwrap();
        all.push(core::mem::take(&mut m));
    }
    for hand_back in [false, true] {
        raft::put_timeout_now(&mut m, &TimeoutNow { head: raft_head(6), hand_back }).unwrap();
        all.push(core::mem::take(&mut m));
    }
    // An incarnation of two bytes.
    let head = RaftHead { incarnation: 300, ..raft_head(6) };
    raft::put_voted(&mut m, &Voted { head, pre: false, refused: false }).unwrap();
    all.push(core::mem::take(&mut m));
    // At the bound: every term and index 2^62 - 1.
    let most = raft::MOST;
    raft::put_vote(
        &mut m,
        &Vote { head: raft_head(most), last_term: most, last_index: most, pre: false, transfer: false },
    )
    .unwrap();
    all.push(core::mem::take(&mut m));
    let top = AppendHead { head: raft_head(most), prev_term: most, prev_index: most - 1, commit: most, ..fields };
    let at = raft::begin_append(&mut m, &top, 1);
    raft::put_entry(&mut m, most, Data::Empty);
    raft::end_append(&mut m, at, &top).unwrap();
    all.push(core::mem::take(&mut m));
    all
}

#[test]
fn every_message_of_the_corpus_reads_and_writes_back_to_its_bytes() {
    for bytes in corpus() {
        assert_eq!(again(&bytes), Ok(bytes.clone()), "{bytes:02x?}");
    }
}

/// A changed message with its length field made right again.
fn fixed(mut m: Vec<u8>) -> Vec<u8> {
    let len = u32::try_from(m.len() - 6).unwrap();
    m[2..6].copy_from_slice(&len.to_le_bytes());
    m
}

/// Each message's body with one byte changed: the read refuses it by name,
/// or reads it in its one legal form.
#[test]
fn every_message_of_the_corpus_refuses_or_reads_each_byte_changed() {
    let (mut read, mut refused) = (0u32, 0u32);
    for bytes in corpus() {
        for i in 6..bytes.len() {
            for to in [0x00, 0x01, 0x02, 0x7f, 0x80, 0xff, bytes[i] ^ 0x40, bytes[i].wrapping_add(1)] {
                let mut bad = bytes.clone();
                bad[i] = to;
                match again(&bad) {
                    Ok(back) => {
                        assert_eq!(back, bad, "{bad:02x?} read in another form");
                        read += 1;
                    }
                    Err(_) => refused += 1,
                }
            }
        }
    }
    assert!(read > 500 && refused > 2_000, "{read} read, {refused} refused");
}

#[test]
fn seeded_cuts_and_insertions_are_read_strictly() {
    let corpus = corpus();
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut read, mut refused) = (0u32, 0u32);
    for _ in 0..40_000 {
        let mut bad = corpus[rng.index(corpus.len())].clone();
        let i = 6 + rng.index(bad.len() - 6);
        match rng.index(3) {
            0 => bad.truncate(i),
            1 => bad.insert(i, [0x00, 0x01, 0x05, 0x80, 0xff][rng.index(5)]),
            _ => {
                let n = rng.index(4) + 1;
                for _ in 0..n {
                    let j = 6 + rng.index(bad.len() - 6);
                    bad[j] = u8::try_from(rng.next() & 0xff).unwrap();
                }
            }
        }
        let bad = fixed(bad);
        match again(&bad) {
            Ok(back) => {
                assert_eq!(back, bad, "{bad:02x?} read in another form");
                read += 1;
            }
            Err(_) => refused += 1,
        }
    }
    assert!(read > 200 && refused > 10_000, "{read} read, {refused} refused");
}

/// Huge whole numbers put in at every place of every message, in place of
/// one or two bytes or beside them: a byte change or a cut never makes a
/// varint of ten bytes, and a count or a length near 2^64 is where a sum
/// overflows. Each is refused by name or read in its one legal form; none
/// panics.
#[test]
fn huge_numbers_anywhere_are_read_strictly() {
    let (mut read, mut refused) = (0u32, 0u32);
    for bytes in corpus() {
        for i in 6..bytes.len() {
            for n in [u64::MAX, u64::MAX - 100, 1 << 63, 1 << 53, 1 << 32, 1 << 16, 4097] {
                let mut huge = Vec::new();
                put_varint(&mut huge, n);
                for cut in 0..3 {
                    let mut bad = bytes.clone();
                    let end = (i + cut).min(bad.len());
                    bad.splice(i..end, huge.iter().copied());
                    match again(&fixed(bad.clone())) {
                        Ok(back) => {
                            assert_eq!(back, fixed(bad), "read in another form");
                            read += 1;
                        }
                        Err(_) => refused += 1,
                    }
                }
            }
        }
    }
    assert!(read > 100 && refused > 10_000, "{read} read, {refused} refused");
}

/// A layout run's length near 2^64, or a first slot past 4,095, is refused
/// by name: the sum of the first slot and the length is never made. Each
/// layout is one run, or a run of slots 0 to 2,047 then the run tried.
#[test]
fn a_layout_run_of_any_length_is_refused_not_a_panic() {
    let tried = [
        (4095u16, u64::MAX - 100),
        (0, u64::MAX),
        (1, u64::MAX),
        (2048, u64::MAX - 100),
        (4096, 1),
        (u16::MAX, u64::MAX),
    ];
    for (first, len) in tried.into_iter().chain([(2048, 2048)]) {
        for lead in [false, true] {
            // Fields 1 to 3, then field 12: the resource, version 1,
            // incarnation 0, the runs, groups 0 and 1 of no member, then
            // its shape, 0.
            let mut b = vec![3, 0, 0];
            b.extend_from_slice(&RES);
            b.extend_from_slice(&[1, 0, if lead { 2 } else { 1 }]);
            if lead {
                b.extend_from_slice(&[0, 0, 0x80, 0x10, 0, 0, 0, 0, 0, 0]);
            }
            b.extend_from_slice(&first.to_le_bytes());
            put_varint(&mut b, len);
            b.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
            b.extend_from_slice(&[2, 0, 0, 0, 0, 255, 1, 0, 0, 0, 255, 0]);
            let got = again(&msg(ANSWER, answer::HAS_CHECK, &b));
            if lead && (first, len) == (2048, 2048) {
                // The legal layout these bytes are drawn from.
                assert!(got.is_ok());
            } else {
                assert_eq!(got, Err(Refused::BadLayout), "first {first}, length {len}, lead {lead}");
            }
        }
    }
}

/// An `ANSWER` reads with code 0 or each of the 72 codes SHAPES 11.7
/// names, each with the fields its code calls for, and with no other code.
#[test]
fn an_answer_takes_each_code_eleven_seven_names_and_no_other() {
    // 11.7's blocks, as the page lists them, name by name.
    let names: [&[u8]; 7] = [
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26],
        &[50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60],
        &[70, 71, 72, 73, 74, 75],
        &[90, 91, 92, 93],
        &[100, 101, 102, 103, 104, 105, 106, 107, 108, 109],
        &[120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132],
        &[140, 141, 142, 143, 144, 145, 146, 147],
    ];
    assert_eq!(names.iter().map(|b| b.len()).sum::<usize>(), 78);
    for code in 0..=u8::MAX {
        let named = code == 0 || names.iter().any(|b| b.contains(&code));
        assert_eq!(wire::code::is_named(code), named, "code {code}");
        let mut m = Vec::new();
        let a = Answer::of(3, code);
        put_answer(&mut m, &a).unwrap();
        let got = again(&m);
        if named {
            assert_eq!(got, Ok(m), "code {code}");
        } else {
            assert_eq!(got, Err(Refused::BadCode), "code {code}");
        }
    }
}

/// Field 14's two bytes, put directly, are `put_varint`'s for every grant
/// from 1 to 16,384, the first that takes three, and each reads back.
#[test]
fn a_grant_is_put_as_put_varint_puts_it() {
    let a = Answer::of(3, 0);
    let mut bare = Vec::new();
    put_answer(&mut bare, &a).unwrap();
    for g in 1..=16_384 {
        let mut m = Vec::new();
        put_granted(&mut m, &a, Some(&Grant::new(g))).unwrap();
        let mut want = bare[6..].to_vec();
        put_varint(&mut want, g);
        assert_eq!(&m[6..], &want[..], "grant {g}");
        let msg = Reader::new(&m).message().unwrap();
        assert_eq!(msg.flags, answer::HAS_GRANT, "grant {g}");
        assert_eq!(answer::granted(msg.flags, msg.body, &mut Keys::new()), Ok((a, Some(g))), "grant {g}");
    }
}

/// An object with the key `a` twice, and its twin with `a` and `b`.
const TWICE: [u8; 8] = [0x08, 2, 1, b'a', 0x01, 1, b'a', 0x01];
const A_AND_B: [u8; 8] = [0x08, 2, 1, b'a', 0x01, 1, b'b', 0x01];

/// A key twice in an object is refused by name in each message that holds
/// a value: a call's argument, an answer's result, a picture's row and a
/// `DELTA`'s record. Each is drawn first with keys `a` and `b`, which
/// reads, so the refusal is the key twice alone.
#[test]
fn a_key_twice_is_refused_in_each_message_that_holds_a_value() {
    let call = |arg: &[u8]| {
        let mut m = Vec::new();
        let mut path = Vec::new();
        put_key(&mut path, &[Step::Text("u1")], &[]);
        let at = begin_ask(&mut m, &AskHead { path: &path, ..ask_head(AskKind::Call, 0) });
        put_call(&mut m, "add", arg);
        end_message(&mut m, at, 0).unwrap();
        m
    };
    let result = |value: &[u8]| {
        let mut m = Vec::new();
        let a = Answer { result: Some(value), ..Answer::of(3, 0) };
        put_answer(&mut m, &a).unwrap();
        m
    };
    let row = |value: &[u8]| {
        let mut m = Vec::new();
        let mut key = Vec::new();
        wire::change::put_steps(&mut key, &[Step::Text("u1")]);
        let at = begin_snap(&mut m, 1, FIRST, None, &[]);
        put_row(&mut m, &key, v(0, 7), value);
        end_snap(&mut m, at, 1).unwrap();
        m
    };
    // A record's change is read before it is written, so the twice form is
    // made from the good one's bytes: `b` becomes `a`. A DELTA's records
    // are not a batch, so no checksum of their own changes.
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[], None, Some(&A_AND_B));
    let c = Reader::new(&change).change(Type::Insert, false, &mut Keys::new()).unwrap();
    let mut recs = Vec::new();
    put_change_record(&mut recs, 7, &Numbers { stream: 9, number: 4, floor: 2 }, &c);
    let mut delta = Vec::new();
    let at = begin_delta(&mut delta, 1, false, &[(2035, v(0, 7))], 1);
    put_run(&mut delta, 0, 1, None);
    delta.extend_from_slice(&recs);
    end_message(&mut delta, at, 0).unwrap();
    let twice_delta = {
        let at = delta.windows(A_AND_B.len()).position(|w| w == A_AND_B).unwrap();
        let mut d = delta.clone();
        d[at + 6] = b'a';
        assert_eq!(d[at..at + 8], TWICE);
        d
    };
    for (good, bad) in [
        (call(&A_AND_B), call(&TWICE)),
        (result(&A_AND_B), result(&TWICE)),
        (row(&A_AND_B), row(&TWICE)),
        (delta, twice_delta),
    ] {
        assert_eq!(again(&good), Ok(good.clone()));
        assert_eq!(again(&bad), Err(Refused::DuplicateKey), "{bad:02x?}");
    }
}

/// An ask's parts, the fields the judge reads, are the ask's own for a
/// write, whose item is a write or a bare mark, and there are none for a
/// call or a hint.
#[test]
fn an_asks_parts_are_its_fields_for_a_write_alone() {
    let read = |bytes: &[u8], each: &mut dyn FnMut(ask::Ask<'_>)| {
        let msg = Reader::new(bytes).message().unwrap();
        assert_eq!(msg.verb, ASK);
        each(ask::ask(msg.flags, msg.body, &mut Keys::new()).unwrap());
    };
    let (mut asks, mut marks) = (0, 0);
    for bytes in corpus().iter().filter(|m| m[0] == ASK) {
        read(bytes, &mut |a| {
            asks += 1;
            match a.item {
                Some(item) => {
                    let want = AskParts {
                        stream: a.stream,
                        number: a.number,
                        floor: a.floor,
                        copy: a.copy,
                        before: a.before,
                        count: a.count,
                        item,
                    };
                    assert_eq!(a.parts(), Some(want));
                    marks += usize::from(matches!(item, Item::Mark(_)));
                }
                None => assert_eq!(a.parts(), None),
            }
        });
    }
    assert!(asks >= 6 && marks >= 1, "{asks} asks, {marks} bare marks");
}

/// A refused read of a message's head, or of a resource check's answer,
/// leaves the reader where it was: each byte of the corpus changed three
/// ways, and each cut.
#[test]
fn a_refused_message_or_check_answer_leaves_the_reader_where_it_was() {
    let unmoved = |bytes: &[u8], read: &dyn Fn(&mut Reader<'_>) -> bool| {
        let mut r = Reader::new(bytes);
        if !read(&mut r) {
            assert!(core::ptr::eq(r.rest(), bytes), "{bytes:02x?}");
        }
    };
    let message = |r: &mut Reader<'_>| r.message().is_ok();
    let check = |r: &mut Reader<'_>| r.check_answer().is_ok();
    let mut checks = 0;
    for bytes in corpus() {
        // A check's answer starts after the answer's fields 1 to 3 and
        // 11, four bytes in the corpus, past the message's head of six.
        let has_check = bytes[0] == ANSWER && bytes[1] & answer::HAS_CHECK != 0;
        checks += u32::from(has_check);
        for i in 0..bytes.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut bad = bytes.clone();
                bad[i] ^= mask;
                unmoved(&bad, &message);
                if has_check && i >= 10 {
                    unmoved(&bad[10..], &check);
                }
            }
            unmoved(&bytes[..i], &message);
            if has_check && i >= 10 {
                unmoved(&bytes[10..i], &check);
            }
        }
    }
    assert!(checks >= 1);
}

/// A message's bytes: `verb`, `flags`, then `body`, its length made right.
fn msg(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![verb, flags];
    put_u32(&mut m, u32::try_from(body.len()).unwrap());
    m.extend_from_slice(body);
    m
}

/// Corpus message `n`, its body's bytes `from..to` replaced by `with`.
fn edit(n: usize, from: usize, to: usize, with: &[u8]) -> Vec<u8> {
    let m = &corpus()[n];
    let mut body = m[6..].to_vec();
    body.splice(from..to, with.iter().copied());
    msg(m[0], m[1], &body)
}

#[test]
fn each_refusal_is_named() {
    let c = corpus();
    let mut cases: Vec<(Vec<u8>, Refused)> = Vec::new();
    // The walk: a verb not listed, one not read yet, a flag not named, a
    // body past the end.
    cases.push((msg(0x09, 0, &[]), Refused::BadVerb));
    cases.push((msg(0x40, 0, &[]), Refused::BadVerb));
    for verb in [0x02, 0x04, 0x14, 0x17, 0x18] {
        cases.push((msg(verb, 0, &[]), Refused::VerbNotYet));
    }
    for (verb, flags) in [
        (HELLO, 1),
        (PING, 0x10),
        (ASK, 2),
        (ANSWER, 0x80),
        (SUB, 16),
        (SNAP, 32),
        (DELTA, 2),
        (END, 0x80),
        (CREDIT, 1),
        (frame::VOTE, 4),
        (frame::VOTED, 4),
        (frame::APPEND, 2),
        (frame::APPENDED, 4),
        (frame::APPENDED, 0x40),
        (frame::TIMEOUT_NOW, 2),
    ] {
        cases.push((msg(verb, flags, &[]), Refused::BadFlags));
    }
    let mut short = c[2].clone();
    short.pop();
    cases.push((short, Refused::PastEnd));
    // HELLO: a role of 4; a client's member id.
    cases.push((edit(0, 7, 8, &[4]), Refused::BadCode));
    cases.push((edit(0, 8, 9, &[1]), Refused::NotZero));
    // An ask of kind 3 or 4, and a stage past 2.
    let kind_at = 1;
    cases.push((edit(4, kind_at, kind_at + 1, &[3]), Refused::BadCode));
    cases.push((edit(4, kind_at, kind_at + 1, &[4]), Refused::BadCode));
    let mut late = Vec::new();
    let at = begin_ask(&mut late, &AskHead { stage: 3, ..ask_head(AskKind::Write, 1) });
    put_ask_write(&mut late, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut late, at, 0).unwrap();
    cases.push((late, Refused::BadCode));
    // A bare mark on a session's stream: bit 6 without bit 63.
    let mut bare = Vec::new();
    let at = begin_ask(&mut bare, &ask_head(AskKind::Write, 1));
    put_ask_mark(&mut bare, 9);
    end_message(&mut bare, at, 0).unwrap();
    cases.push((bare, Refused::BadMark));
    // A plain write on a deriver's stream.
    let mut plain = Vec::new();
    let at = begin_ask(&mut plain, &AskHead { stream: DERIVER, ..ask_head(AskKind::Write, 1) });
    put_ask_write(&mut plain, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut plain, at, 0).unwrap();
    cases.push((plain, Refused::BadMark));
    // A write of count 2; a call of count 1; a write with a path.
    let mut two = Vec::new();
    let at = begin_ask(&mut two, &ask_head(AskKind::Write, 2));
    put_ask_write(&mut two, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut two, at, 0).unwrap();
    cases.push((two, Refused::BadCount));
    let mut path = Vec::new();
    put_key(&mut path, &[Step::Text("u1")], &[]);
    let mut pathed = Vec::new();
    let at = begin_ask(&mut pathed, &AskHead { path: &path, ..ask_head(AskKind::Write, 1) });
    put_ask_write(&mut pathed, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut pathed, at, 0).unwrap();
    cases.push((pathed, Refused::NotZero));
    // A write's and a call's call id of 0: a count of attempts starts at 1
    // (SHAPES 7.5 field 19).
    let mut unnamed = Vec::new();
    let at = begin_ask(&mut unnamed, &AskHead { call_id: 0, ..ask_head(AskKind::Write, 1) });
    put_ask_write(&mut unnamed, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut unnamed, at, 0).unwrap();
    cases.push((unnamed, Refused::BadCount));
    let mut unnamed = Vec::new();
    let at = begin_ask(&mut unnamed, &AskHead { call_id: 0, ..ask_head(AskKind::Call, 0) });
    put_call(&mut unnamed, "ping", &value(&Value::Null));
    end_message(&mut unnamed, at, 0).unwrap();
    cases.push((unnamed, Refused::BadCount));
    // A deriver's marked write counts its attempts as any write does.
    let mut unnamed = Vec::new();
    let at = begin_ask(&mut unnamed, &AskHead { stream: DERIVER, call_id: 0, ..ask_head(AskKind::Write, 1) });
    put_ask_marked_write(&mut unnamed, Type::Remove, &[Step::Text("o:u1")], &[], None, None, Guard::None);
    end_message(&mut unnamed, at, 0).unwrap();
    cases.push((unnamed, Refused::BadCount));
    // The call id is checked with the count, before the path: a write with
    // a path, and a call with field steps and no row key.
    let mut unnamed = Vec::new();
    let at = begin_ask(&mut unnamed, &AskHead { call_id: 0, path: &path, ..ask_head(AskKind::Write, 1) });
    put_ask_write(&mut unnamed, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    end_message(&mut unnamed, at, 0).unwrap();
    cases.push((unnamed, Refused::BadCount));
    let mut no_row = Vec::new();
    put_key(&mut no_row, &[], &[Step::Text("cart")]);
    let mut unnamed = Vec::new();
    let at = begin_ask(&mut unnamed, &AskHead { call_id: 0, path: &no_row, ..ask_head(AskKind::Call, 0) });
    put_call(&mut unnamed, "add", &value(&Value::Null));
    end_message(&mut unnamed, at, 0).unwrap();
    cases.push((unnamed, Refused::BadCount));
    // A root call with a number; a call with field steps and no row key.
    let mut root = Vec::new();
    let at = begin_ask(&mut root, &AskHead { number: 1, floor: 0, before: 0, ..ask_head(AskKind::Call, 0) });
    put_call(&mut root, "ping", &value(&Value::Null));
    end_message(&mut root, at, 0).unwrap();
    cases.push((root, Refused::NotZero));
    let mut no_row = Vec::new();
    put_key(&mut no_row, &[], &[Step::Text("cart")]);
    let mut call = Vec::new();
    let at = begin_ask(&mut call, &AskHead { path: &no_row, ..ask_head(AskKind::Call, 0) });
    put_call(&mut call, "add", &value(&Value::Null));
    end_message(&mut call, at, 0).unwrap();
    cases.push((call, Refused::EmptyKey));
    // A hint without its check; one that names the id it had reads.
    let mut hint = Vec::new();
    let at = begin_ask(
        &mut hint,
        &AskHead { resource: [0; 16], number: 0, floor: 0, before: 0, ..ask_head(AskKind::Hint, 0) },
    );
    end_message(&mut hint, at, 0).unwrap();
    cases.push((hint, Refused::BadFlags));
    let mut hint = Vec::new();
    let check = Some(Check { name: "orders", version: 1, incarnation: 0 });
    let at = begin_ask(&mut hint, &AskHead { check, number: 0, floor: 0, before: 0, ..ask_head(AskKind::Hint, 0) });
    end_message(&mut hint, at, 0).unwrap();
    assert!(again(&hint).is_ok());
    // A hint is no attempt, so its call id is 0.
    let mut hint = Vec::new();
    let check = Some(Check { name: "orders", version: 1, incarnation: 0 });
    let at = begin_ask(
        &mut hint,
        &AskHead { resource: [0; 16], check, number: 0, floor: 0, before: 0, call_id: 1, ..ask_head(AskKind::Hint, 0) },
    );
    end_message(&mut hint, at, 0).unwrap();
    cases.push((hint, Refused::NotZero));
    // Stages 1 and 2 on each kind of ask, and on an answer: named, not
    // built, so they do not decode (SHAPES 11.6).
    for stage in [1, 2] {
        let mut early = Vec::new();
        let at = begin_ask(&mut early, &AskHead { stage, ..ask_head(AskKind::Write, 1) });
        put_ask_write(&mut early, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
        end_message(&mut early, at, 0).unwrap();
        cases.push((early, Refused::NotZero));
        let mut early = Vec::new();
        let at = begin_ask(&mut early, &AskHead { stream: DERIVER, stage, ..ask_head(AskKind::Write, 1) });
        put_ask_mark(&mut early, 9);
        end_message(&mut early, at, 0).unwrap();
        cases.push((early, Refused::NotZero));
        let mut early = Vec::new();
        let at = begin_ask(&mut early, &AskHead { path: &path, stage, ..ask_head(AskKind::Call, 0) });
        put_call(&mut early, "add", &value(&Value::Null));
        end_message(&mut early, at, 0).unwrap();
        cases.push((early, Refused::NotZero));
        let mut early = Vec::new();
        let at = begin_ask(
            &mut early,
            &AskHead { resource: [0; 16], check, number: 0, floor: 0, before: 0, stage, ..ask_head(AskKind::Hint, 0) },
        );
        end_message(&mut early, at, 0).unwrap();
        cases.push((early, Refused::NotZero));
        cases.push((msg(ANSWER, 0, &[3, stage, 0]), Refused::NotZero));
        cases.push((msg(ANSWER, 0, &[3, stage, 50, 0, 5]), Refused::NotZero));
    }
    // ANSWER: each flag that does not fit.
    let ans = |flags: u8, code: u8, rest: &[u8]| {
        let mut body = vec![3, 0, code];
        body.extend_from_slice(rest);
        msg(ANSWER, flags, &body)
    };
    cases.push((ans(answer::SKIPPED, 50, &[0, 0]), Refused::BadFlags));
    cases.push((ans(answer::HAS_VERSION | answer::SKIPPED, 0, &[0, 5]), Refused::BadFlags));
    // An op's done answer carries both a version and the value it made, so
    // the two bits together read.
    assert!(again(&ans(answer::HAS_VERSION | answer::HAS_RESULT, 0, &[0, 5, 1])).is_ok());
    // A refusal's bit 2 is the place of a batch's write refused, last, and
    // never a result: one not there, a short read; a byte past it, trailing.
    assert!(again(&ans(answer::HAS_RESULT, 50, &[0, 5, 1])).is_ok());
    assert!(again(&ans(answer::HAS_RESULT | answer::HAS_GRANT, 50, &[0, 5, 9, 1])).is_ok());
    cases.push((ans(answer::HAS_RESULT, 50, &[0, 5]), Refused::PastEnd));
    cases.push((ans(answer::HAS_RESULT, 50, &[0, 5, 1, 0]), Refused::Trailing));
    cases.push((ans(answer::HAS_RESULT, 50, &[0, 5, 0x80, 0]), Refused::LongVarint));
    cases.push((ans(answer::HAS_CHECK, answer::WRONG_CLUSTER, &[]), Refused::BadFlags));
    cases.push((msg(ANSWER, 0, &[3, 3, 0]), Refused::BadCode));
    // A grant of 0 admits no write (field 14); one not there, a short read;
    // a byte past it, trailing.
    cases.push((ans(answer::HAS_GRANT, 0, &[0]), Refused::BadCount));
    cases.push((ans(answer::HAS_GRANT | answer::HAS_VERSION, 0, &[0, 5, 0]), Refused::BadCount));
    cases.push((ans(answer::HAS_GRANT, 50, &[0, 5]), Refused::PastEnd));
    cases.push((ans(answer::HAS_GRANT, 0, &[1, 0]), Refused::Trailing));
    assert!(again(&ans(answer::HAS_GRANT, 50, &[0, 5, 1])).is_ok());
    // CREDIT: sub 0, the link's, or a log reader's own (spec/LOG.md pick
    // 8); its count, then nothing.
    assert!(again(&msg(CREDIT, 0, &[1, 0])).is_ok());
    assert!(again(&msg(CREDIT, 0, &[0x80, 0x01, 0x80, 0x80, 0x01])).is_ok());
    cases.push((msg(CREDIT, 0, &[0]), Refused::PastEnd));
    cases.push((msg(CREDIT, 0, &[0, 5, 0]), Refused::Trailing));
    cases.push((msg(CREDIT, 0, &[0x80, 0, 5]), Refused::LongVarint));
    // A check's answer: a slot version, a layout and a leader.
    // Each run is a first slot, a length, a group and a slot version; the
    // one group listed is group 0.
    let check_answer = |runs: &[(u16, u64, u16, u32)], leader: u8| {
        let mut b = vec![3, 0, 0];
        b.extend_from_slice(&RES);
        b.extend_from_slice(&[1, 0, u8::try_from(runs.len()).unwrap()]);
        for &(first, len, group, version) in runs {
            b.extend_from_slice(&first.to_le_bytes());
            put_varint(&mut b, len);
            b.extend_from_slice(&group.to_le_bytes());
            b.extend_from_slice(&version.to_le_bytes());
        }
        b.extend_from_slice(&[1, 0, 0, 0, 0, leader, 0]);
        msg(ANSWER, answer::HAS_CHECK, &b)
    };
    assert!(again(&check_answer(&[(0, 4096, 0, 0)], 255)).is_ok());
    cases.push((check_answer(&[(0, 4096, 0, 1)], 255), Refused::NotZero));
    for runs in [
        &[(0, 0, 0, 0)][..],
        &[],
        &[(1, 4095, 0, 0)],
        &[(0, 4095, 0, 0)],
        &[(0, 4097, 0, 0)],
        &[(0, 2049, 0, 0), (2048, 2048, 1, 0)],
        &[(2048, 2048, 0, 0), (0, 2048, 1, 0)],
        &[(0, 2048, 0, 0), (2048, 2048, 0, 0)],
        &[(0, 4096, 1, 0)],
    ] {
        cases.push((check_answer(runs, 255), Refused::BadLayout));
    }
    cases.push((check_answer(&[(0, 4096, 0, 0)], 0), Refused::BadCode));
    // Its shape: one of three, and there.
    let mut b = vec![3, 0, 0];
    b.extend_from_slice(&RES);
    b.extend_from_slice(&[1, 0, 1, 0, 0, 0x80, 0x20, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 255]);
    cases.push((msg(ANSWER, answer::HAS_CHECK, &b), Refused::PastEnd));
    for shape in 0..=3 {
        let mut b = b.clone();
        b.push(shape);
        let m = msg(ANSWER, answer::HAS_CHECK, &b);
        if shape < 3 {
            assert!(again(&m).is_ok());
        } else {
            cases.push((m, Refused::BadCode));
        }
    }
    // A group's members out of order, and one member twice: they strictly
    // rise by peer id, then by address, as the servers of one folder do.
    let members = |all: &[(u8, u8)]| {
        let mut b = vec![3, 0, 0];
        b.extend_from_slice(&RES);
        b.extend_from_slice(&[1, 0, 1, 0, 0, 0x80, 0x20, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&[1, 0, 0, 0, u8::try_from(all.len()).unwrap()]);
        for &(p, address) in all {
            b.extend_from_slice(&u64::from(p).to_le_bytes());
            b.extend_from_slice(&[p; 16]);
            b.extend_from_slice(&[1, address]);
        }
        b.extend_from_slice(&[255, 0]);
        msg(ANSWER, answer::HAS_CHECK, &b)
    };
    assert!(again(&members(&[(1, b'b'), (2, b'a')])).is_ok());
    assert!(again(&members(&[(1, b'a'), (1, b'b'), (2, b'a')])).is_ok());
    for bad in [[(2, b'a'), (1, b'b')], [(1, b'a'), (1, b'a')], [(1, b'b'), (1, b'a')]] {
        cases.push((members(&bad), Refused::BadLayout));
    }
    // SUB: a selector, a partition's link, a mode, a one-time read in log mode,
    // an empty key, a cursor out of order, a slot past 4,095, a count past
    // 4,096.
    let sub = |selector: u8, mode: u8, cursor: &[u8], key: &[u8]| {
        let mut b = vec![1];
        b.extend_from_slice(&RES);
        b.extend_from_slice(&[selector, mode, 0, 0]);
        b.extend_from_slice(cursor);
        b.extend_from_slice(key);
        msg(SUB, 0, &b)
    };
    assert!(again(&sub(1, 1, &[0], &[])).is_ok());
    // Flag bit 0, fresh (V5-107), beside a one-time read alone.
    let fresh = |mut m: Vec<u8>| {
        m[1] = flow::FRESH;
        m
    };
    assert!(again(&fresh(sub(3, 1, &[0], &[1, 1, 1, b'a']))).is_ok());
    // Flag bit 1, a place in the group's log (V5-110), beside a whole
    // link's, read whole, and a log read's from there alone. The whole link
    // takes no slot; the root's are now's floor.
    let at = |mut m: Vec<u8>| {
        m[1] = flow::SUB_AT;
        m
    };
    let slot = [1u8, 3, 0, 0, 1];
    for good in [
        sub(1, 1, &[1, 7, 0], &[]),
        sub(4, 2, &[0, 7, 2], &[0, 0, 0, 0]),
        sub(4, 2, &[0, 7, 2], &[1, 1, 1, b'a', 0, 0, 4, 0, 9, 1]),
    ] {
        assert!(again(&at(good)).is_ok());
    }
    cases.push((at(sub(1, 1, &[0, 7, 2], &[])), Refused::BadCount));
    cases.push((at(sub(4, 2, &[0, 0, 2], &[0, 0, 0, 0])), Refused::BadCount));
    cases.push((at(sub(1, 2, &[0, 7, 0], &[])), Refused::BadFlags));
    cases.push((at(sub(2, 1, &[0, 7, 0], &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((at(sub(3, 1, &[0, 7, 0], &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((at(sub(4, 2, &[0, 7, 0], &[1, 1, 1, b'a', 0, 1, 0])), Refused::BadCursor));
    cases.push((at(sub(4, 2, &[0, 7, 0], &[1, 1, 1, b'a', 0, 3, 5, 0])), Refused::BadCursor));
    cases.push((sub(1, 1, &slot, &[]), Refused::BadCursor));
    // Flag bit 2, the word (V5-116), beside a live link with a place alone.
    let word = |mut m: Vec<u8>| {
        m[1] |= flow::SUB_WORD;
        m
    };
    assert!(again(&word(at(sub(1, 1, &[1, 7, 0], &[])))).is_ok());
    assert!(again(&word(sub(2, 1, &slot, &[1, 1, 1, b'a']))).is_ok());
    cases.push((word(sub(1, 1, &[0], &[])), Refused::BadCursor));
    cases.push((word(sub(2, 1, &[0], &[1, 1, 1, b'a'])), Refused::BadCursor));
    cases.push((word(sub(1, 2, &slot, &[])), Refused::BadFlags));
    cases.push((word(sub(3, 1, &slot, &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((word(at(sub(4, 2, &[0, 7, 2], &[0, 0, 0, 0]))), Refused::BadFlags));
    // Flag bit 3, a past's (spec/PAST.md pick 9), beside a log read of one
    // partition alone.
    let past = |mut m: Vec<u8>| {
        m[1] |= flow::SUB_PAST;
        m
    };
    assert!(again(&past(sub(4, 2, &[0], &[1, 1, 1, b'a', 0, 3, 5, 0]))).is_ok());
    assert!(again(&past(at(sub(4, 2, &[0, 7, 2], &[1, 1, 1, b'a', 0, 0, 0])))).is_ok());
    cases.push((past(sub(4, 2, &[0], &[0, 0, 1, 0])), Refused::EmptyKey));
    cases.push((past(sub(4, 2, &[0], &[0, 0, 2, 0, 1, 0])), Refused::BadCode));
    cases.push((past(sub(1, 2, &slot, &[])), Refused::BadFlags));
    cases.push((past(sub(2, 1, &slot, &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((past(sub(3, 1, &slot, &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((fresh(sub(1, 1, &[0], &[])), Refused::BadFlags));
    cases.push((fresh(sub(1, 2, &[0], &[])), Refused::BadFlags));
    cases.push((fresh(sub(2, 1, &[0], &[1, 1, 1, b'a'])), Refused::BadFlags));
    cases.push((fresh(sub(4, 2, &[0], &[0, 0, 0, 0])), Refused::BadFlags));
    cases.push((sub(4, 1, &[0], &[]), Refused::BadCode));
    // A partition's link (V5-49 item 3): state mode, its key, its cursor
    // its one slot or none; its log read is not built, and a cursor of two
    // slots never fits.
    assert!(again(&sub(2, 1, &[0], &[1, 1, 1, b'a'])).is_ok());
    assert!(again(&sub(2, 1, &[1, 3, 0, 0, 1], &[1, 1, 1, b'a'])).is_ok());
    cases.push((sub(2, 2, &[0], &[1, 1, 1, b'a']), Refused::BadCode));
    cases.push((sub(2, 1, &[2, 3, 0, 0, 1, 9, 0, 0, 1], &[1, 1, 1, b'a']), Refused::BadCursor));
    cases.push((sub(2, 1, &[0], &[0]), Refused::EmptyKey));
    cases.push((sub(2, 1, &[0], &[2, 1, 1, b'a', 1, 1, b'b']), Refused::BadCount));
    // The writer writes what it is given: two slots on a partition's link
    // go out, and the reader refuses them.
    let mut two = Vec::new();
    put_sub(
        &mut two,
        5,
        &RES,
        flow::PARTITION,
        flow::STATE,
        0,
        &[(3, v(0, 1)), (9, v(0, 1))],
        Some(&[Step::Text("a")]),
    )
    .unwrap();
    assert_eq!(again(&two), Err(Refused::BadCursor));
    // The cursor is read and checked before the key.
    cases.push((sub(2, 1, &[2, 3, 0, 0, 1, 9, 0, 0, 1], &[2, 1, 1, b'a', 1, 1, b'b']), Refused::BadCursor));
    // Only a partition's link names one slot: a one-time read's cursor is
    // not limited.
    assert!(again(&sub(3, 1, &[2, 3, 0, 0, 1, 9, 0, 0, 1], &[1, 1, 1, b'a'])).is_ok());
    cases.push((sub(1, 3, &[0], &[]), Refused::BadCode));
    cases.push((sub(3, 2, &[0], &[1, 1, 1, b'a']), Refused::BadCode));
    cases.push((sub(3, 1, &[0], &[0]), Refused::EmptyKey));
    // A partition's key is one step; a one-time read's also two, a row of a room.
    assert!(again(&sub(3, 1, &[0], &[2, 1, 1, b'a', 1, 1, b'b'])).is_ok());
    cases.push((sub(2, 1, &[0], &[2, 1, 1, b'a', 1, 1, b'b']), Refused::BadCount));
    cases.push((sub(3, 1, &[0], &[3, 1, 1, b'a', 1, 1, b'b', 1, 1, b'c']), Refused::BadCount));
    cases.push((sub(1, 1, &[2, 9, 0, 0, 1, 3, 0, 0, 1], &[]), Refused::BadCursor));
    cases.push((sub(1, 1, &[2, 3, 0, 0, 1, 3, 0, 0, 1], &[]), Refused::BadCursor));
    cases.push((sub(1, 1, &[1, 0x00, 0x10, 0, 1], &[]), Refused::BadSlot));
    let mut many = Vec::new();
    put_varint(&mut many, 4097);
    cases.push((sub(1, 1, &many, &[]), Refused::BadCursor));
    // A log read over a link (selector 4, spec/LOG.md pick 1): log mode
    // alone; its lens, the root's (0, 0), a partition's, a row's of two
    // steps or a field's; each start and end. A version or a count back on
    // the root, a place beside a start that names its own, and codes past
    // those drawn do not decode.
    let (root, part, field) = (&[0u8, 0][..], &[1u8, 1, 1, b'a', 0][..], &[1u8, 1, 1, b'a', 1, 1, 1, b'n'][..]);
    let row = &[2u8, 1, 1, b'a', 1, 1, b'b', 0][..];
    let place = &[1u8, 3, 0, 0, 1][..];
    let log = |cursor: &[u8], lens: &[u8], start_end: &[u8]| sub(4, 2, cursor, &[lens, start_end].concat());
    for (cursor, lens, start_end) in [
        (&[0u8][..], root, &[0u8, 0][..]),
        (place, part, &[0, 1, 0]),
        (&[0], root, &[1, 4, 0, 9, 3]),
        (place, root, &[0, 0]),
        (&[0], root, &[1, 1, 1, 3, 0, 0, 9]),
        (&[0], part, &[1, 1, 1, 3, 0, 0, 9]),
        (&[0], root, &[4, 0x80, 0x01, 3, 0x81, 0x01]),
        (&[0], part, &[2, 0, 5, 2, 0, 9]),
        (place, part, &[3, 5, 0]),
        (&[0], field, &[3, 1, 1, 0]),
        (&[0], row, &[2, 0, 5, 3, 7]),
    ] {
        assert!(again(&log(cursor, lens, start_end)).is_ok(), "{lens:?} {start_end:?}");
    }
    cases.push((sub(4, 1, &[0], &[0, 0, 0, 0]), Refused::BadCode));
    cases.push((sub(5, 2, &[0], &[0, 0, 0, 0]), Refused::BadCode));
    cases.push((log(&[0], root, &[5, 0]), Refused::BadCode));
    cases.push((log(&[0], root, &[0, 5]), Refused::BadCode));
    cases.push((log(&[0], root, &[2, 0, 5, 0]), Refused::BadCode));
    cases.push((log(&[0], root, &[3, 5, 0]), Refused::BadCode));
    cases.push((log(&[0], root, &[0, 2, 0, 9]), Refused::BadCode));
    cases.push((log(place, part, &[1, 0]), Refused::BadCursor));
    cases.push((log(place, part, &[2, 0, 5, 0]), Refused::BadCursor));
    cases.push((log(place, part, &[4, 9, 0]), Refused::BadCursor));
    cases.push((log(&[0], part, &[3, 0, 0]), Refused::BadCount));
    cases.push((log(&[0], &[3, 1, 1, b'a', 1, 1, b'b', 1, 1, b'c', 0], &[0, 0]), Refused::BadCount));
    cases.push((log(&[0], &[0, 1, 1, 1, b'n'], &[0, 0]), Refused::EmptyKey));
    cases.push((log(&[0], part, &[0, 1, 2, 3, 0, 0, 9, 3, 0, 0, 9]), Refused::BadCursor));
    cases.push((log(&[0], part, &[0, 0, 0]), Refused::Trailing));
    cases.push((log(&[0], part, &[0]), Refused::PastEnd));
    // SNAP: a format of 2; a last part with no slot; a row's bytes that
    // hold two values.
    cases.push((msg(SNAP, 3, &[1, 2, 0, 1, 0, 0, 0, 0]), Refused::BadCode));
    cases.push((msg(SNAP, 3, &[1, 1, 0, 0, 0]), Refused::BadCursor));
    // A whole resource's entry goes with the last part alone.
    assert!(again(&msg(SNAP, 3 | flow::SNAP_AT, &[1, 1, 0, 0, 9, 0, 0, 0, 0, 0])).is_ok());
    cases.push((msg(SNAP, FIRST | flow::SNAP_AT, &[1, 1, 0, 0, 9, 0, 0, 0, 0, 0]), Refused::BadFlags));
    cases.push((msg(SNAP, 1, &[1, 1, 0, 1, 0, 0, 0, 1, 1, 1, b'a', 0, 1, 2, 1, 1]), Refused::Trailing));
    // A first part and a middle part of no row: only the last may hold
    // none.
    cases.push((msg(SNAP, 1, &[1, 1, 0, 0, 0, 0, 0]), Refused::BadCount));
    cases.push((msg(SNAP, 0, &[1, 1, 0, 0, 0, 0, 0]), Refused::BadCount));
    // The cut form (question 27): a piece in a first part, a cut in a last
    // part; a cut part of no row and no piece; a piece of no byte; a cut
    // row's first piece of no byte, or as long as its whole; a whole past
    // 64 MiB.
    let cut_row = |whole: &[u8], piece: &[u8]| {
        let mut b = vec![1, 1, 0, 1, 0, 0, 0, 1, 1, 1, b'a', 0, 7];
        b.extend_from_slice(whole);
        b.extend_from_slice(piece);
        b
    };
    cases.push((msg(SNAP, FIRST | PIECE, &[1, 1, 0, 0, 0, 0, 0, 1, 9]), Refused::BadFlags));
    cases.push((msg(SNAP, LAST | CUT, &[1, 1, 0, 1, 3, 0, 0, 0, 0, 0, 0]), Refused::BadFlags));
    cases.push((msg(SNAP, CUT, &[1, 1, 0, 0, 0, 0, 0]), Refused::BadCount));
    cases.push((msg(SNAP, PIECE, &[1, 1, 0, 0, 0, 0, 0, 0]), Refused::BadLength));
    cases.push((msg(SNAP, CUT, &cut_row(&[12], &[0])), Refused::BadLength));
    cases.push((msg(SNAP, CUT, &cut_row(&[2], &[2, 1, 1])), Refused::BadLength));
    cases.push((msg(SNAP, CUT, &cut_row(&[0x81, 0x80, 0x80, 0x20], &[1, 1])), Refused::TooBig));
    // A first piece's length decides it before its bytes are taken: one as
    // long as its whole is refused by name in a body that ends early.
    cases.push((msg(SNAP, CUT, &cut_row(&[2], &[2, 1])), Refused::BadLength));
    // A whole length past 64 MiB is refused as it is read, though the body
    // ends there; an empty leading piece before any row, though the rows
    // the count names are not there.
    cases.push((msg(SNAP, FIRST | CUT, &cut_row(&[0x81, 0x80, 0x80, 0x20], &[])), Refused::TooBig));
    cases.push((msg(SNAP, PIECE, &[1, 1, 0, 1, 0, 0, 0, 0]), Refused::BadLength));
    // DELTA: the word, no slot and no run; no slot touched; no run; a run
    // of no record; a record a reader must understand.
    assert!(again(&msg(DELTA, 0, &[1, 0, 0])).is_ok());
    assert!(again(&msg(DELTA, flow::DELTA_AT, &[1, 0, 0])).is_ok());
    cases.push((msg(DELTA, 0, &[1, 0, 1, 0, 0]), Refused::BadCursor));
    cases.push((msg(DELTA, 0, &[1, 1, 3, 0, 0, 1, 0]), Refused::BadCount));
    cases.push((msg(DELTA, 0, &[1, 1, 3, 0, 0, 1, 1, 0, 0]), Refused::BadCount));
    cases.push((msg(DELTA, 0, &[1, 1, 3, 0, 0, 1, 1, 0, 1, 2, 0x1c, 1]), Refused::MustUnderstand));
    // A whole resource's runs, each with its index: a step of 0, the first's
    // too, and one past a `u64`.
    let mut mark = Vec::new();
    put_mark_record(&mut mark, 7, &Numbers { stream: DERIVER, number: 77055, floor: 76801 }, 3);
    let run = |step: &[u8]| [&[5, 1][..], step, &mark].concat();
    let delta = |steps: [&[u8]; 2]| {
        msg(DELTA, flow::DELTA_AT, &[&[1, 1, 3, 0, 0, 1, 2], &run(steps[0])[..], &run(steps[1])].concat())
    };
    let most = [&[0xff; 9][..], &[1]].concat();
    assert!(again(&delta([&[7], &[1]])).is_ok());
    for steps in [[&[0][..], &[1]], [&[7], &[0]], [&most, &[1]]] {
        cases.push((delta(steps), Refused::BadCount));
    }
    // Record kind 3 is an expiry, a remove alone: an update of kind 3 is
    // not its form.
    cases.push((msg(DELTA, 0, &[1, 1, 3, 0, 0, 1, 1, 0, 1, 2, 0x0c, 1]), Refused::BadKind));
    // END: a code it does not name; expired with no slot.
    cases.push((msg(END, 0, &[1, 50]), Refused::BadCode));
    cases.push((msg(END, 0, &[1, flow::EXPIRED, 0]), Refused::BadCursor));
    assert!(again(&msg(END, flow::END_AT, &[1, flow::EXPIRED, 0, 9])).is_ok());
    cases.push((msg(END, flow::END_AT, &[1, flow::RETRY]), Refused::BadFlags));
    for (bytes, why) in cases {
        assert_eq!(again(&bytes), Err(why), "{bytes:02x?}");
    }
}

/// A frame of the corpus' messages, written whole.
fn whole_frame(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    for m in messages {
        f.extend_from_slice(m);
    }
    seal(&mut f, frame::VERSION, &[]).unwrap();
    f
}

#[test]
fn a_frame_reads_back_its_messages_and_each_reads() {
    let corpus = corpus();
    let f = whole_frame(&corpus);
    let read = frame::read(&f, CAP).unwrap();
    assert_eq!(read.head.version, 1);
    let mut n = 0;
    for (m, want) in read.messages().zip(&corpus) {
        let mut bytes = vec![m.verb, m.flags];
        put_u32(&mut bytes, u32::try_from(m.body.len()).unwrap());
        bytes.extend_from_slice(m.body);
        assert_eq!(&bytes, want);
        assert_eq!(again(&bytes), Ok(bytes.clone()));
        n += 1;
    }
    assert_eq!(n, corpus.len());
    // The header's checksum is the CRC of fields 1 to 4 and the body, the
    // batches an `APPEND` carries left out: each found where the corpus
    // put it, the CRC of its own last 4 bytes beside it.
    let mut covered = f[..8].to_vec();
    let mut at = 12;
    for b in [a_batch(5), a_batch(6)] {
        let place = at + f[at..].windows(b.len()).position(|w| w == b.as_slice()).unwrap();
        covered.extend_from_slice(&f[at..place]);
        at = place + b.len();
    }
    covered.extend_from_slice(&f[at..]);
    assert_eq!(u32::from_le_bytes(f[8..12].try_into().unwrap()), crc32(&covered));
    let mut whole = f[..8].to_vec();
    whole.extend_from_slice(&f[12..]);
    assert_ne!(crc32(&whole), crc32(&covered), "the corpus carries batches");
}

/// A batch (spec/SURFACE.md 5.8 pick 1; W1): an ask of count 2 or 3 reads
/// its first write as the item and the others' bytes beside it, which
/// `Write::more` walks in order and `put_item` writes back whole. A count
/// past the writes given, a marked write and a bare mark are refused.
#[test]
fn a_batch_reads_each_write_and_refuses_a_mark_or_a_short_count() {
    let lay = |count: u64, writes: &[(&str, Option<&[u8]>)], tail: &dyn Fn(&mut Vec<u8>)| {
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &ask_head(AskKind::Write, count));
        for (row, value) in writes {
            let ty = if value.is_some() { Type::Update } else { Type::Remove };
            put_ask_write(&mut m, ty, &[Step::Text(row)], &[], None, *value, Guard::None);
        }
        tail(&mut m);
        end_message(&mut m, at, 0).unwrap();
        m
    };
    let none = |_: &mut Vec<u8>| {};
    for n in [2u64, 3] {
        let writes: Vec<(&str, Option<&[u8]>)> =
            [("u1", Some(&[0x05, 0x02][..])), ("u2", None), ("u3", Some(&[0x01][..]))][..usize::try_from(n).unwrap()]
                .to_vec();
        let bytes = lay(n, &writes, &none);
        assert_eq!(again(&bytes), Ok(bytes.clone()), "a batch of {n} is written back whole");
        let msg = Reader::new(&bytes).message().unwrap();
        let a = ask::ask(msg.flags, msg.body, &mut Keys::new()).unwrap();
        assert_eq!(a.count, n);
        let Some(Item::Write(first)) = a.item else { panic!("a batch's item is its first write") };
        assert_eq!(first.change.rows().collect::<Vec<_>>(), [Step::Text("u1")]);
        let rest: Vec<_> = first.more().map(Result::unwrap).collect();
        assert_eq!(rest.len(), usize::try_from(n - 1).unwrap());
        for (w, (row, value)) in rest.iter().zip(&writes[1..]) {
            assert_eq!(w.change.rows().collect::<Vec<_>>(), [Step::Text(row)]);
            assert_eq!(w.change.value(), *value);
            assert!(w.next.is_empty(), "only the first write holds the others");
        }
        let parts: AskParts<'_> = a.parts().unwrap();
        assert_eq!(parts.count, n);
    }
    // One write: no later writes.
    let one = lay(1, &[("u1", None)], &none);
    let msg = Reader::new(&one).message().unwrap();
    let Some(Item::Write(w)) = ask::ask(msg.flags, msg.body, &mut Keys::new()).unwrap().item else { panic!() };
    assert!(w.next.is_empty() && w.more().next().is_none());
    // Count 3, two writes: short.
    assert_eq!(again(&lay(3, &[("u1", None), ("u2", None)], &none)), Err(Refused::BadCount));
    // A marked write and a bare mark after the first.
    let marked =
        |m: &mut Vec<u8>| put_ask_marked_write(m, Type::Remove, &[Step::Text("u2")], &[], None, None, Guard::None);
    assert_eq!(again(&lay(2, &[("u1", None)], &marked)), Err(Refused::BadMark));
    assert_eq!(again(&lay(2, &[("u1", None)], &|m: &mut Vec<u8>| put_ask_mark(m, 9))), Err(Refused::BadCount));
    // A bare mark as the first item of a batch.
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &ask_head(AskKind::Write, 2));
    put_ask_mark(&mut m, 9);
    put_ask_write(&mut m, Type::Remove, &[Step::Text("u2")], &[], None, None, Guard::None);
    end_message(&mut m, at, 0).unwrap();
    assert!(matches!(again(&m), Err(Refused::BadCount | Refused::BadMark)), "{:?}", again(&m));
}
