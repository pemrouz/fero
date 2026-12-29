//! A frame read into its parts (`wire::parts`): each message's verb, flags
//! and legal body where it lies, an ask's kind and stream; the verbs a
//! server takes from each kind of peer and no other; the caps and the Raft
//! bound its caller gives; and an ask in a form with one meaning written
//! again in its legal form, only when the caller asks. A frame with any
//! byte changed reads or is refused, and never panics.

use wire::answer::{put_answer, Answer};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{put_change, Step, Type};
use wire::flow::{self, begin_snap, end_snap, put_credit, put_end, put_sub};
use wire::frame::{self, begin, end_message, seal, ASK, CAP, CREDIT, DELTA, LISTING, PING};
use wire::link::{put_hello, put_ping, Hello, Ping, Role};
use wire::link_heal::{self, Link};
use wire::num::put_u32;
use wire::parts::{read, Body, Limits, Parts};
use wire::raft::{self, AppendHead, Head as RaftHead, Kind, Vote};
use wire::raft_heal::{self, Head as HealHead, Quiet, Verb};
use wire::record::{put_change_record, Numbers};
use wire::tape::Group as RaftGroup;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused, Version};

const RES: [u8; 16] = [7; 16];

const LIMITS: Limits = Limits { version: frame::VERSION, frame: CAP, batch: 1 << 20, bound: raft::MOST, again: true };

/// An ask: a write of one item, a call, or a hint, in `stream`.
fn an_ask(kind: AskKind, stream: u64, count: u64) -> Vec<u8> {
    // A root call and a hint carry no number; a hint names its resource
    // by its check alone.
    let write = matches!(kind, AskKind::Write);
    let hint = matches!(kind, AskKind::Hint);
    let head = AskHead {
        ask: 3,
        kind,
        resource: if hint { [0; 16] } else { RES },
        check: if hint { Some(Check { name: "orders", version: 1, incarnation: 0 }) } else { None },
        stream,
        number: if write { 4 } else { 0 },
        floor: if write { 2 } else { 0 },
        copy: 0,
        call_id: if hint { 0 } else { 7 },
        time_left: 5000,
        before: if write { 3 } else { 0 },
        stage: 0,
        path: NO_PATH,
        count,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    match kind {
        AskKind::Write if count > 0 => {
            put_ask_write(
                &mut m,
                Type::Update,
                &[Step::Text("u1")],
                &[Step::Text("a")],
                None,
                Some(&[5, 10]),
                Guard::None,
            );
        }
        AskKind::Call => {
            let mut arg = Vec::new();
            put_value(&mut arg, &Value::Int(3));
            put_call(&mut m, "add", &arg);
        }
        _ => {}
    }
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A message's bytes: `verb`, `flags`, then `body`, its length made right.
fn msg(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![verb, flags];
    put_u32(&mut m, u32::try_from(body.len()).unwrap());
    m.extend_from_slice(body);
    m
}

/// A frame of `messages`, sealed with `version`.
fn frame_of(messages: &[Vec<u8>], version: u8) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    for m in messages {
        f.extend_from_slice(m);
    }
    seal(&mut f, version, &[]).unwrap();
    f
}

/// What any peer may send: a ping, a write, a call in stream 0, a hint, a
/// subscription and its end.
fn from_anyone() -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut m = Vec::new();
    put_ping(&mut m, Ping::at(1_700_000_000_000)).unwrap();
    all.push(core::mem::take(&mut m));
    all.push(an_ask(AskKind::Write, 9, 1));
    all.push(an_ask(AskKind::Call, 0, 0));
    all.push(an_ask(AskKind::Hint, 0, 0));
    put_sub(&mut m, 1, &RES, flow::WHOLE, flow::STATE, 0, &[(3, Version::new(0, 7).unwrap())], None).unwrap();
    all.push(core::mem::take(&mut m));
    put_end(&mut m, 1, wire::code::END, None, None).unwrap();
    all.push(core::mem::take(&mut m));
    all
}

/// A sealed batch of one record, `pad` bytes of value long.
fn a_batch(term: u64, pad: usize) -> Vec<u8> {
    let mut value = Vec::new();
    put_value(&mut value, &Value::Text("x".repeat(pad)));
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&value));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut b = Vec::new();
    wire::batch::begin(&mut b);
    put_change_record(&mut b, 5, &Numbers { stream: 9, number: 3, floor: 2 }, &c);
    let head = wire::batch::Head { resource: RES, group: 1, term, base: 5, time: 1_700_000_000_000 };
    wire::batch::seal(&mut b, &head, 1).unwrap();
    b
}

fn raft_head(term: u64) -> RaftHead {
    RaftHead { group: RaftGroup { resource: RES, group: 1 }, incarnation: 0, from: 0x1111, to: 0x2222, term }
}

/// An `APPEND` of one entry carrying `batch`.
fn an_append(batch: &[u8]) -> Vec<u8> {
    let fields =
        AppendHead { head: raft_head(6), prev_term: 5, prev_index: 70, commit: 69, kind: Kind::Entries, context: None };
    let mut m = Vec::new();
    let at = raft::begin_append(&mut m, &fields, 1);
    raft::put_entry(&mut m, 5, raft::Data::Batch(batch));
    raft::end_append(&mut m, at, &fields).unwrap();
    m
}

/// A vote at `term`.
fn a_vote(term: u64) -> Vec<u8> {
    let mut m = Vec::new();
    raft::put_vote(&mut m, &Vote { head: raft_head(term), last_term: 4, last_index: 300, pre: false, transfer: false })
        .unwrap();
    m
}

/// What only a member may send: an answer, a vote, an append and a `QUIET`.
fn from_a_member() -> Vec<Vec<u8>> {
    let mut answer = Vec::new();
    let done = Answer {
        ask: 3,
        stage: 0,
        code: 0,
        version: Some(Version::new(0, 77).unwrap()),
        skipped: false,
        retry_after: None,
        moved_to: None,
        current: None,
        reason: None,
        result: None,
        methods: 0,
        check: None,
        home: None,
    };
    put_answer(&mut answer, &done).unwrap();
    vec![answer, a_vote(5), an_append(&a_batch(5, 10)), a_quiet(5)]
}

/// A `QUIET` "quiet at 300" in `term` (spec/HEAL.md 2.9).
fn a_quiet(term: u64) -> Vec<u8> {
    let head = HealHead { group: RaftGroup { resource: RES, group: 1 }, incarnation: 0, from: 1, to: 2, term };
    let mut m = Vec::new();
    raft_heal::put(&mut m, &raft_heal::Message { head, verb: Verb::Quiet(Quiet::At(300)) }).unwrap();
    m
}

fn read_as(f: &[u8], role: Role, limits: &Limits) -> Result<Parts, Refused> {
    let mut p = Parts::default();
    read(f, role, limits, &mut Keys::new(), &mut Vec::new(), &mut p)?;
    Ok(p)
}

#[test]
fn each_message_is_a_part_its_body_where_it_lies() {
    let messages = from_anyone();
    let f = frame_of(&messages, frame::VERSION);
    for role in [Role::Client, Role::Member] {
        let p = read_as(&f, role, &LIMITS).unwrap();
        assert_eq!(p.messages.len(), messages.len());
        assert!(p.again.is_empty());
        for (m, part) in messages.iter().zip(&p.messages) {
            assert_eq!((part.verb, part.flags), (m[0], m[1]));
            assert!(matches!(part.body, Body::Frame { .. }));
            assert_eq!(p.body(&f, part), &m[6..]);
        }
        let asks: Vec<_> = p.messages.iter().map(|m| m.ask).collect();
        assert_eq!(
            asks,
            [None, Some((AskKind::Write, 9)), Some((AskKind::Call, 0)), Some((AskKind::Hint, 0)), None, None]
        );
        // Each ask's number (field 1), for its link's rising calls; 0 for
        // any other verb.
        let numbers: Vec<_> = p.messages.iter().map(|m| m.number).collect();
        assert_eq!(numbers, [0, 3, 3, 3, 0, 0]);
    }
    // Read twice, the same parts: a replay gets what the link thread got.
    assert_eq!(read_as(&f, Role::Client, &LIMITS), read_as(&f, Role::Client, &LIMITS));
}

#[test]
fn a_member_may_send_answers_and_raft_verbs_and_a_client_may_not() {
    for m in from_a_member() {
        let f = frame_of(core::slice::from_ref(&m), frame::VERSION);
        let p = read_as(&f, Role::Member, &LIMITS).unwrap();
        assert_eq!(p.body(&f, &p.messages[0]), &m[6..]);
        assert_eq!(read_as(&f, Role::Client, &LIMITS), Err(Refused::BadVerb));
    }
}

/// A directory's link (spec/HEAL.md 2.13; SHAPES 7.3): a server takes a
/// `PING` and a `LISTING` from a directory, and nothing else; and a
/// directory's verbs from a member or a client alone, never.
#[test]
fn a_directory_sends_pings_and_listings_and_nothing_else() {
    let mut listing = Vec::new();
    link_heal::put_listing_addresses(&mut listing, 7, &["10.0.0.7:47101"]).unwrap();
    let f = frame_of(&[from_anyone()[0].clone(), listing.clone()], frame::VERSION);
    let p = read_as(&f, Role::Directory, &LIMITS).unwrap();
    assert_eq!(p.messages.iter().map(|m| m.verb).collect::<Vec<_>>(), [PING, LISTING]);
    assert_eq!(p.body(&f, &p.messages[1]), &listing[6..]);
    for m in from_anyone().into_iter().skip(1).chain(from_a_member()) {
        let f = frame_of(&[m], frame::VERSION);
        assert_eq!(read_as(&f, Role::Directory, &LIMITS), Err(Refused::BadVerb));
    }
    let announce = |m: &Link<'_>| {
        let mut out = Vec::new();
        link_heal::put(&mut out, m).unwrap();
        out
    };
    let theirs = [
        listing,
        announce(&Link::AnnounceResource { name: "orders", id: [6; 16], address: "10.0.0.7:47101" }),
        announce(&Link::WithdrawResource("orders")),
        announce(&Link::LookupResource { number: 1, name: "orders" }),
    ];
    for m in theirs {
        let f = frame_of(core::slice::from_ref(&m), frame::VERSION);
        for role in [Role::Client, Role::Member] {
            assert_eq!(read_as(&f, role, &LIMITS), Err(Refused::BadVerb), "verb {:#04x}", m[0]);
        }
        if m[0] != LISTING {
            assert_eq!(read_as(&f, Role::Directory, &LIMITS), Err(Refused::BadVerb), "verb {:#04x}", m[0]);
        }
    }
    // A listing that does not read is refused as its reader refuses it.
    let mut bad = Vec::new();
    link_heal::put_listing_addresses(&mut bad, 7, &[]).unwrap();
    bad[1] = 0;
    bad.push(0);
    let n = u32::from_le_bytes(bad[2..6].try_into().unwrap()) + 1;
    bad[2..6].copy_from_slice(&n.to_le_bytes());
    assert_eq!(read_as(&frame_of(&[bad], frame::VERSION), Role::Directory, &LIMITS), Err(Refused::Trailing));
}

/// A `CREDIT` (SHAPES 7.6; spec/SURFACE.md 5.19 pick 1): a client paces
/// its own link, so a server takes one from a client alone, sub 0 for the
/// link and any other for a log reader of it (spec/LOG.md pick 8).
#[test]
fn a_credit_comes_from_a_client_alone_and_names_the_link() {
    let mut window = Vec::new();
    put_credit(&mut window, 0, 2 << 20).unwrap();
    let mut free = Vec::new();
    put_credit(&mut free, 0, 0).unwrap();
    let f = frame_of(&[window.clone(), from_anyone()[0].clone(), free], frame::VERSION);
    let p = read_as(&f, Role::Client, &LIMITS).unwrap();
    assert_eq!(p.messages.iter().map(|m| m.verb).collect::<Vec<_>>(), [CREDIT, PING, CREDIT]);
    assert_eq!(p.body(&f, &p.messages[0]), &window[6..]);
    for role in [Role::Member, Role::Directory] {
        assert_eq!(read_as(&f, role, &LIMITS), Err(Refused::BadVerb));
    }
    // A log reader's own reads as a link's does; a flag does not decode
    // (`links.3`).
    let mut sub = Vec::new();
    put_credit(&mut sub, 1, 64).unwrap();
    let f = frame_of(&[sub.clone()], frame::VERSION);
    let p = read_as(&f, Role::Client, &LIMITS).unwrap();
    assert_eq!(p.body(&f, &p.messages[0]), &sub[6..]);
    assert_eq!(read_as(&f, Role::Member, &LIMITS), Err(Refused::BadVerb));
    let flagged = msg(CREDIT, 1, &[0, 64]);
    assert_eq!(read_as(&frame_of(&[flagged], frame::VERSION), Role::Client, &LIMITS), Err(Refused::BadFlags));
}

#[test]
fn a_hello_a_picture_or_a_delta_is_never_taken() {
    let mut hello = Vec::new();
    let h = Hello::member("shop", 1, [9; 16], [0; 16], [5; 16]);
    put_hello(&mut hello, &h).unwrap();
    let mut snap = Vec::new();
    let at = begin_snap(&mut snap, 1, false, true, &[]);
    end_snap(&mut snap, at, 0).unwrap();
    for m in [hello, snap, msg(DELTA, 0, &[0])] {
        let f = frame_of(&[from_anyone()[0].clone(), m], frame::VERSION);
        for role in [Role::Client, Role::Member, Role::Directory] {
            assert_eq!(read_as(&f, role, &LIMITS), Err(Refused::BadVerb));
        }
    }
}

#[test]
fn the_version_the_caps_and_the_bound_are_the_callers() {
    let f = frame_of(&from_anyone(), 2);
    assert_eq!(read_as(&f, Role::Client, &LIMITS), Err(Refused::BadCode));
    let f = frame_of(&from_anyone(), frame::VERSION);
    let body = u32::try_from(f.len() - 12).unwrap();
    assert!(read_as(&f, Role::Client, &Limits { frame: body, ..LIMITS }).is_ok());
    assert_eq!(read_as(&f, Role::Client, &Limits { frame: body - 1, ..LIMITS }), Err(Refused::TooBig));
    // A batch's cap is read from the batch's own length.
    let batch = a_batch(5, 100);
    let len = u64::try_from(batch.len()).unwrap();
    let f = frame_of(&[an_append(&batch)], frame::VERSION);
    assert!(read_as(&f, Role::Member, &Limits { batch: len, ..LIMITS }).is_ok());
    assert_eq!(read_as(&f, Role::Member, &Limits { batch: len - 1, ..LIMITS }), Err(Refused::TooBig));
    // The message's own faults come before the cap: that APPEND with a
    // byte after its last field is Trailing, its batch past the cap or not.
    let mut long = an_append(&batch);
    long.push(0);
    let n = u32::from_le_bytes(long[2..6].try_into().unwrap()) + 1;
    long[2..6].copy_from_slice(&n.to_le_bytes());
    let f = frame_of(&[long], frame::VERSION);
    for cap in [len, len - 1] {
        assert_eq!(read_as(&f, Role::Member, &Limits { batch: cap, ..LIMITS }), Err(Refused::Trailing), "{cap}");
    }
    // The bound: a term at it reads, one past it is refused.
    let f = frame_of(&[a_vote(raft::MOST)], frame::VERSION);
    assert!(read_as(&f, Role::Member, &LIMITS).is_ok());
    assert_eq!(read_as(&f, Role::Member, &Limits { bound: raft::MOST - 1, ..LIMITS }), Err(Refused::RaftTooBig));
}

#[test]
fn a_write_of_no_item_is_refused() {
    // The kernel's open point (count 0): the link's read refuses it.
    let f = frame_of(&[an_ask(AskKind::Write, 9, 0)], frame::VERSION);
    assert_eq!(read_as(&f, Role::Client, &LIMITS), Err(Refused::BadCount));
}

#[test]
fn an_ask_in_a_long_form_is_written_again_only_when_asked() {
    let legal = an_ask(AskKind::Write, 9, 1);
    // Field 1, the ask's number 3, in two bytes.
    let mut body = vec![0x83, 0x00];
    body.extend_from_slice(&legal[7..]);
    let long = msg(ASK, legal[1], &body);
    let messages = [from_anyone()[0].clone(), long.clone(), legal.clone()];
    let f = frame_of(&messages, frame::VERSION);
    let p = read_as(&f, Role::Client, &LIMITS).unwrap();
    assert!(matches!(p.messages[1].body, Body::Again { at: 0, .. }));
    assert_eq!(p.again, &legal[6..]);
    assert_eq!(p.body(&f, &p.messages[1]), &legal[6..]);
    assert_eq!(p.messages[1].ask, Some((AskKind::Write, 9)));
    assert_eq!(p.messages[1].number, 3);
    assert_eq!(p.body(&f, &p.messages[2]), &legal[6..]);
    assert!(matches!(p.messages[2].body, Body::Frame { .. }));
    assert_eq!(read_as(&f, Role::Client, &Limits { again: false, ..LIMITS }), Err(Refused::LongVarint));
    // A ping in a long form is no ask, and is refused either way.
    let mut ping = from_anyone()[0].clone();
    ping.push(0);
    let ping = msg(PING, ping[1], &ping[6..]);
    assert!(read_as(&frame_of(&[ping], frame::VERSION), Role::Client, &LIMITS).is_err());
}

#[test]
fn any_byte_changed_reads_or_is_refused_never_a_panic() {
    let mut messages = from_anyone();
    messages.extend(from_a_member());
    let f = frame_of(&messages, frame::VERSION);
    let mut p = Parts::default();
    let (mut keys, mut room) = (Keys::new(), Vec::new());
    let mut read_ok = 0;
    for i in 0..f.len() {
        for x in [0x01, 0x80, 0xff] {
            let mut g = f.clone();
            g[i] ^= x;
            // Past the header, seal again so the checksum holds and the
            // change reaches the messages' reads.
            if i >= 12 {
                g[8..12].fill(0);
                if seal(&mut g, frame::VERSION, &[]).is_err() {
                    continue;
                }
            }
            for role in [Role::Client, Role::Member] {
                if read(&g, role, &LIMITS, &mut keys, &mut room, &mut p).is_ok() {
                    read_ok += 1;
                    for part in &p.messages {
                        let _ = p.body(&g, part);
                    }
                }
            }
        }
    }
    assert!(read_ok > 0);
}
