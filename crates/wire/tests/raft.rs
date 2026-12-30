//! The Raft verbs (SHAPES 7.4): each refusal by name, the bound on every
//! term and index (`links.7`'s check, its bound the caller's), and the walk
//! of an `APPEND`'s entries. The corpus of `tests/messages.rs` holds each
//! verb's good forms and runs the seeded changes over them; the golden
//! files `raft-*` are read by `tests/golden_link.rs`.

use wire::frame::{begin_message, end_message, APPEND, APPENDED, ASK, TIMEOUT_NOW, VOTE, VOTED};
use wire::num::{put_u64, put_varint};
use wire::raft::{self, AppendHead, Appended, Data, Head, Kind, Raft, TimeoutNow, Vote, Voted, MOST};
use wire::rows::{Change, Conf, MemberChange};
use wire::tape::Group;
use wire::Refused;

/// 2^62, the first term or index a peer's frame may not carry.
const PAST: u64 = MOST + 1;

fn head(term: u64) -> Head {
    Head { group: Group { resource: [4; 16], group: 1 }, incarnation: 0, from: 7, to: 8, term }
}

/// A message's body, as the frame's walk gives it.
fn body(m: &[u8]) -> &[u8] {
    &m[6..]
}

fn vote(term: u64, last_term: u64, last_index: u64) -> Vec<u8> {
    let mut m = Vec::new();
    raft::put_vote(&mut m, &Vote { head: head(term), last_term, last_index, pre: false, transfer: false }).unwrap();
    m
}

fn fields(term: u64, prev_term: u64, prev_index: u64, commit: u64) -> AppendHead<'static> {
    AppendHead { head: head(term), prev_term, prev_index, commit, kind: Kind::Entries, context: None }
}

/// An `APPEND` of `fields` and `entries`, each a term and what it holds.
fn append(f: &AppendHead<'_>, entries: &[(u64, Data<'_>)]) -> Vec<u8> {
    let mut m = Vec::new();
    let at = raft::begin_append(&mut m, f, u64::try_from(entries.len()).unwrap());
    for (term, data) in entries {
        raft::put_entry(&mut m, *term, *data);
    }
    raft::end_append(&mut m, at, f).unwrap();
    m
}

fn appended(term: u64, index: u64, hint_index: u64, hint_term: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let a = Appended {
        head: head(term),
        index,
        hint_index,
        hint_term,
        kind: Kind::Entries,
        refused: false,
        context: None,
        unhealthy: false,
    };
    raft::put_appended(&mut m, &a).unwrap();
    m
}

/// A batch-like run of `len` bytes, its first four its length.
fn batch(len: u32) -> Vec<u8> {
    let mut b = len.to_le_bytes().to_vec();
    b.resize(usize::try_from(len).unwrap(), 0x5a);
    b
}

/// Reads `m` whole under the bound `most`.
fn read(m: &[u8], most: u64) -> Result<(), Refused> {
    raft::read(m[0], m[1], body(m), most).map(|_| ())
}

#[test]
fn every_term_and_index_past_the_bound_is_refused() {
    let b = batch(55);
    let past = [
        vote(PAST, 1, 1),
        vote(1, PAST, 1),
        vote(1, 1, PAST),
        append(&fields(PAST, 1, 1, 1), &[]),
        append(&fields(1, PAST, 1, 1), &[]),
        append(&fields(1, 1, PAST, 1), &[]),
        append(&fields(1, 1, 1, PAST), &[]),
        // An entry's term, and an entry's index: the previous index plus
        // its place.
        append(&fields(1, 1, 1, 1), &[(1, Data::Empty), (PAST, Data::Batch(&b))]),
        append(&fields(1, 1, MOST, 1), &[(1, Data::Empty)]),
        append(&fields(1, 1, MOST - 1, 1), &[(1, Data::Empty), (1, Data::Batch(&b))]),
        appended(PAST, 1, 1, 1),
        appended(1, PAST, 1, 1),
        appended(1, 1, PAST, 1),
        appended(1, 1, 1, PAST),
        {
            let mut m = Vec::new();
            raft::put_voted(&mut m, &Voted { head: head(PAST), pre: true, refused: false }).unwrap();
            m
        },
        {
            let mut m = Vec::new();
            raft::put_timeout_now(&mut m, &TimeoutNow { head: head(PAST), hand_back: false }).unwrap();
            m
        },
    ];
    for m in &past {
        assert_eq!(read(m, MOST), Err(Refused::RaftTooBig), "{m:02x?}");
        // With no bound, the off form of `links.7`'s marker, each reads.
        assert_eq!(read(m, u64::MAX), Ok(()), "{m:02x?}");
    }
    // At the bound, each reads.
    let at = [
        vote(MOST, MOST, MOST),
        append(&fields(MOST, MOST, MOST - 2, MOST), &[(MOST, Data::Empty), (MOST, Data::Batch(&b))]),
        appended(MOST, MOST, MOST, MOST),
    ];
    for m in &at {
        assert_eq!(read(m, MOST), Ok(()), "{m:02x?}");
    }
    // An entry's index past 2^64 is refused whatever the bound.
    let wraps = append(&fields(1, 1, u64::MAX, 1), &[(1, Data::Empty)]);
    assert_eq!(read(&wraps, u64::MAX), Err(Refused::RaftTooBig));
    // A smaller bound is a bound too.
    assert_eq!(read(&vote(11, 1, 1), 10), Err(Refused::RaftTooBig));
    assert_eq!(read(&vote(10, 1, 1), 10), Ok(()));
}

/// A message of `verb` with `flags` and the body `b`, its length made.
fn msg(verb: u8, flags: u8, b: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    let at = begin_message(&mut m, verb, flags);
    m.extend_from_slice(b);
    end_message(&mut m, at, 0).unwrap();
    m
}

#[test]
fn each_refusal_is_named() {
    let plain = append(&fields(3, 2, 10, 9), &[]);
    let beat_body = body(&plain).to_vec();
    let mut cases: Vec<(Vec<u8>, Refused)> = vec![
        // Not a Raft verb.
        (msg(ASK, 0, &beat_body), Refused::BadVerb),
        // A flag the verb does not name: VOTE's bit 2, APPEND's bit 1
        // (built second), APPENDED's bit 2 (built second) and bit 6,
        // TIMEOUT-NOW's bit 1.
        (msg(VOTE, 4, body(&vote(1, 1, 1))), Refused::BadFlags),
        (msg(VOTED, 0x80, &body(&vote(1, 1, 1))[..43]), Refused::BadFlags),
        (msg(APPEND, 2, &beat_body), Refused::BadFlags),
        (msg(APPENDED, 4, body(&appended(1, 1, 1, 1))), Refused::BadFlags),
        (msg(APPENDED, 0x40, body(&appended(1, 1, 1, 1))), Refused::BadFlags),
        (msg(TIMEOUT_NOW, 2, &body(&vote(1, 1, 1))[..43]), Refused::BadFlags),
        // A heartbeat that asks a read index; a context on entries.
        (msg(APPEND, raft::HEARTBEAT | raft::READ_INDEX, &beat_body), Refused::BadFlags),
    ];
    let mut with_context = beat_body.clone();
    with_context.extend_from_slice(&[1, 9]);
    cases.push((msg(APPEND, raft::CONTEXT, &with_context), Refused::BadFlags));
    // A context of no byte.
    let mut empty_context = beat_body.clone();
    empty_context.push(0);
    cases.push((msg(APPEND, raft::HEARTBEAT | raft::CONTEXT, &empty_context), Refused::BadFlags));
    // APPENDED: both kinds; refused on a heartbeat's or a read index's
    // answer; a context on a plain answer; a context of no byte.
    let ans = body(&appended(1, 1, 1, 1)).to_vec();
    let mut ans_context = ans.clone();
    ans_context.extend_from_slice(&[1, 9]);
    let mut ans_empty = ans.clone();
    ans_empty.push(0);
    cases.push((msg(APPENDED, raft::HEARTBEAT_ANSWER | raft::READ_INDEX, &ans), Refused::BadFlags));
    cases.push((msg(APPENDED, raft::REFUSED | raft::HEARTBEAT_ANSWER, &ans), Refused::BadFlags));
    cases.push((msg(APPENDED, raft::REFUSED | raft::READ_INDEX, &ans), Refused::BadFlags));
    cases.push((msg(APPENDED, raft::CONTEXT, &ans_context), Refused::BadFlags));
    cases.push((msg(APPENDED, raft::READ_INDEX | raft::CONTEXT, &ans_empty), Refused::BadFlags));
    // A heartbeat or a read index with an entry.
    let one = append(&fields(3, 2, 10, 9), &[(3, Data::Empty)]);
    cases.push((msg(APPEND, raft::HEARTBEAT, body(&one)), Refused::BadCount));
    cases.push((msg(APPEND, raft::READ_INDEX, body(&one)), Refused::BadCount));
    // An entry's type other than 0 to 3; a member change of etcd's
    // update (2), or of a kind past learner (4); a joint change of one
    // change, or of a change that is not to a voter, or with no count.
    let mut ty = body(&one).to_vec();
    *ty.last_mut().unwrap() = 4;
    cases.push((msg(APPEND, 0, &ty), Refused::BadCode));
    *ty.last_mut().unwrap() = 3;
    cases.push((msg(APPEND, 0, &ty), Refused::PastEnd));
    let joint = append(&fields(3, 2, 10, 9), &[(3, Data::Member(Conf::Enter([5, 6])))]);
    for (at, byte) in [(19, 1), (18, 3), (9, 1)] {
        let mut b = body(&joint).to_vec();
        let at = b.len() - at;
        b[at] = byte;
        cases.push((msg(APPEND, 0, &b), Refused::BadCode));
    }
    let change = Conf::Simple(MemberChange { change: Change::Voter, peer: 5 });
    let member = append(&fields(3, 2, 10, 9), &[(3, Data::Member(change))]);
    for kind in [2, 4] {
        let mut b = body(&member).to_vec();
        let at = b.len() - 9;
        b[at] = kind;
        cases.push((msg(APPEND, 0, &b), Refused::BadCode));
    }
    // An incarnation in a long form.
    let mut inc = beat_body[..18].to_vec();
    inc.extend_from_slice(&[0x80, 0x00]);
    inc.extend_from_slice(&beat_body[19..]);
    cases.push((msg(APPEND, 0, &inc), Refused::LongVarint));
    // A batch shorter than an empty one, by its length; one past the body.
    let short = append(&fields(3, 2, 10, 9), &[(3, Data::Batch(&batch(54)))]);
    cases.push((short, Refused::BadLength));
    let good = append(&fields(3, 2, 10, 9), &[(3, Data::Batch(&batch(60)))]);
    let mut long = body(&good).to_vec();
    let len_at = 67 + 1 + 9;
    long[len_at..len_at + 4].copy_from_slice(&61u32.to_le_bytes());
    cases.push((msg(APPEND, 0, &long), Refused::PastEnd));
    // The count in a long form, and a count past the entries there are.
    let mut count = beat_body[..67].to_vec();
    count.extend_from_slice(&[0x80, 0x00]);
    cases.push((msg(APPEND, 0, &count), Refused::LongVarint));
    let mut more = beat_body[..67].to_vec();
    put_varint(&mut more, 2);
    put_u64(&mut more, 3);
    more.push(0);
    cases.push((msg(APPEND, 0, &more), Refused::PastEnd));
    // Bytes after the last field; bytes that end before it.
    for m in [vote(1, 1, 1), appended(1, 1, 1, 1), plain.clone()] {
        let mut b = body(&m).to_vec();
        b.push(0);
        cases.push((msg(m[0], m[1], &b), Refused::Trailing));
        b.truncate(b.len() - 2);
        cases.push((msg(m[0], m[1], &b), Refused::PastEnd));
    }
    for (m, why) in cases {
        assert_eq!(read(&m, MOST), Err(why), "{m:02x?}");
    }
}

#[test]
fn an_append_s_entries_are_walked_with_their_index_and_what_they_hold() {
    let (one, two) = (batch(55), batch(80));
    let change = Conf::Simple(MemberChange { change: Change::Learner, peer: 0x0102_0304 });
    let f = AppendHead { context: None, ..fields(9, 8, 100, 99) };
    let m = append(&f, &[(8, Data::Batch(&one)), (9, Data::Empty), (9, Data::Member(change)), (9, Data::Batch(&two))]);
    let Ok(Raft::Append(a)) = raft::read(m[0], m[1], body(&m), MOST) else { panic!("it reads") };
    assert_eq!(a.fields, f);
    assert_eq!(a.count(), 4);
    let entries: Vec<_> = a.entries().map(|e| (e.index, e.term, e.data)).collect();
    let want = [
        (101, 8, Data::Batch(&one)),
        (102, 9, Data::Empty),
        (103, 9, Data::Member(change)),
        (104, 9, Data::Batch(&two)),
    ];
    assert_eq!(entries, want);
    // A batch is a slice of the body, not a copy.
    let range = m.as_ptr_range();
    for (_, _, d) in &entries {
        if let Some(b) = d.batch() {
            assert!(range.contains(&b.as_ptr()));
        }
    }
    assert_eq!(raft::read(m[0], m[1], body(&m), MOST).map(|r| *r.head()), Ok(f.head));
}

#[test]
fn each_form_reads_back_what_was_written() {
    let ctx: &[u8] = &[1, 2, 3];
    let vote = Vote { head: head(4), last_term: 3, last_index: 70, pre: true, transfer: true };
    let mut m = Vec::new();
    raft::put_vote(&mut m, &vote).unwrap();
    assert_eq!(raft::read(m[0], m[1], body(&m), MOST), Ok(Raft::Vote(vote)));
    let voted = Voted { head: head(4), pre: false, refused: true };
    m.clear();
    raft::put_voted(&mut m, &voted).unwrap();
    assert_eq!(raft::read(m[0], m[1], body(&m), MOST), Ok(Raft::Voted(voted)));
    for (kind, refused, context, unhealthy) in [
        (Kind::Entries, true, None, false),
        (Kind::Entries, true, None, true),
        (Kind::Heartbeat, false, Some(ctx), true),
        (Kind::ReadIndex, false, Some(ctx), false),
        (Kind::ReadIndex, false, None, true),
    ] {
        let a = Appended { head: head(4), index: 9, hint_index: 8, hint_term: 2, kind, refused, context, unhealthy };
        m.clear();
        raft::put_appended(&mut m, &a).unwrap();
        assert_eq!(raft::read(m[0], m[1], body(&m), MOST), Ok(Raft::Appended(a)));
    }
    for (kind, context) in [(Kind::Heartbeat, Some(ctx)), (Kind::ReadIndex, Some(ctx)), (Kind::Heartbeat, None)] {
        let f = AppendHead { kind, context, ..fields(4, 0, 0, 9) };
        let m = append(&f, &[]);
        let Ok(Raft::Append(a)) = raft::read(m[0], m[1], body(&m), MOST) else { panic!("it reads") };
        assert_eq!((a.fields, a.count()), (f, 0));
    }
    for hand_back in [false, true] {
        let t = TimeoutNow { head: Head { incarnation: 1 << 40, ..head(4) }, hand_back };
        m.clear();
        raft::put_timeout_now(&mut m, &t).unwrap();
        assert_eq!(raft::read(m[0], m[1], body(&m), MOST), Ok(Raft::TimeoutNow(t)));
    }
    assert!(raft::is_raft(VOTE) && raft::is_raft(TIMEOUT_NOW) && !raft::is_raft(0x14) && !raft::is_raft(ASK));
}
