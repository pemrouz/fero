//! N-shape (spec/GROUPED.md, G2; `resource-shape.1`): what rows a resource
//! holds is its log's word, not this server's open's.
//!
//! - H1: a founder's word is its open's; its kind 10 and its checks'
//!   answers say it.
//! - H2: a copy that founded nothing gives no kind 10 before it applies the
//!   first entry, fed or restored. Its open's word another, then until the
//!   main thread closes it an ask is told `no-leader`, though it leads, and
//!   a subscription ends `retry`. With the same word it goes on as any.
//! - H3: under `Threads::Group`, the thread of group 1 hears it by form 26.
//! - H4: at a leader and where another leads, each write and call of the
//!   wrong length is `bad-path`, a batch by any of its writes: no record,
//!   nothing forwarded. A root call, a bare mark and a hint name no row.

use super::methods::opened as held_open;
use super::opener::{answer, first_entry_of, follower_of, founder_of};
use super::subs::whole;
use super::*;
use kernel::opens::KEEP;
use kernel::Threads;
use wire::ask::put_ask_room_write;
use wire::code::{BAD_PATH, NO_LEADER, RETRY};
use wire::tape::Hand;

/// The options of an open of rows, of a stream and of rows in groups, each
/// at the number its word goes by.
pub(super) const WORDS: [&[u8]; 3] = [&[8, 0], NO_ROWS, IN_GROUPS];

/// The word each kind 10 of the next take says, its last byte.
pub(super) fn opened(t: &mut T) -> Vec<u8> {
    items(&t.take(1 << 16)).iter().filter(|i| i.0 == 10).map(|i| *i.1.last().unwrap()).collect()
}

/// The code of each answer the last step sent on `link`, with the word its
/// check's answer says.
fn told(t: &T, link: u32) -> Vec<(u8, Option<u8>)> {
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|f| f.0 == link) {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
            let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
            out.push((a.code, a.check.map(|c| c.shape as u8)));
        }
    }
    out
}

#[test]
fn h1_a_founder_s_word_is_its_open_s() {
    for (word, options) in (0u8..).zip(WORDS) {
        let (mut t, n, x) = founder_of([7; 16], options);
        t.elect((x, 0), 1);
        t.ack((x, 0));
        answer(&mut t, n, KEEP, x);
        assert_eq!(opened(&mut t), [word]);
        t.client(1);
        t.frame(1, &framed(&hint(3).bytes(), 1));
        assert_eq!(told(&t, 1), [(DONE, Some(word))]);
        t.done();
    }
}

#[test]
fn h2_a_copy_opened_with_another_word_serves_nothing_and_says_the_log_s() {
    for (log, founds) in (0u8..).zip(WORDS) {
        let (x, first) = first_entry_of(founds);
        for (own, options) in (0u8..).zip(WORDS) {
            for restored in [false, true] {
                let what = format!("log {log}, open {own}, restored {restored}");
                let mut t = follower_of(x, options);
                let key = (x, 0);
                t.heartbeat(key, 1, 1);
                t.client(1);
                assert_eq!(opened(&mut t), [], "{what}: it knows no word yet");
                t.feed(key, 1, &[&[], &first], true);
                if restored {
                    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
                    t.open_as(NAME, options);
                    t.restore();
                    t.heartbeat(key, 1, 1);
                }
                let differs = log != own;
                assert_eq!(opened(&mut t), [log], "{what}");
                t.elect(key, 2);
                t.frame(1, &framed(&hint(3).bytes(), 1));
                let code = if differs { NO_LEADER } else { DONE };
                assert_eq!(told(&t, 1), [(code, Some(log))], "{what}: the log's word either way");
                let mut sub = whole(9, 0);
                let at = sub.windows(16).position(|b| b == id()).unwrap();
                sub[at..at + 16].copy_from_slice(&x);
                t.frame(1, &framed(&sub, 1));
                let ends = t.out.frames.iter().any(|(_, f)| {
                    frame::read(f, frame::CAP)
                        .unwrap()
                        .messages()
                        .any(|m| m.verb == END && wire::flow::end(m.flags, m.body).unwrap().code == RETRY)
                });
                assert!(!differs || ends, "{what}: no row of it is served");
                t.done();
            }
        }
    }
}

#[test]
fn h3_the_thread_of_group_1_hears_the_word_from_the_home_thread() {
    let (_, first) = first_entry_of(IN_GROUPS);
    let batch = wire::batch::read(&first, &mut Keys::new()).unwrap();
    let records: Vec<u8> = batch.records().flat_map(|r| r.bytes.to_vec()).collect();
    for (own, options) in (0u8..).zip(WORDS) {
        let mut t = held_open(Threads::Group { thread: 1 }, options);
        t.client(1);
        t.gain(1, 1);
        t.step(NodeIn::Hand(Hand::Records { resource: 1, index: 1, records: &records }));
        t.send(1, &[hint(3), w(4, 1, 1)]);
        let want: &[_] = if own == 2 { &[(DONE, Some(2))] } else { &[(NO_LEADER, Some(2)); 2] };
        assert_eq!(told(&t, 1), want, "open {own}");
        t.done();
    }
}

/// An `ASK` of one write a row key in `keys`, a room write when `room`; or
/// a call at the one key. Each step is `part(0)` and then letters.
fn asked(ask: u64, call: bool, room: bool, keys: &[usize]) -> Vec<u8> {
    let p = part(0);
    let all = [Step::Text(&p), Step::Text("a"), Step::Text("b")];
    let mut path = Vec::new();
    let steps = if call { &all[..keys[0]] } else { &[][..] };
    wire::change::put_key(&mut path, steps, &[]);
    let root = call && keys[0] == 0;
    let head = AskHead {
        ask,
        kind: if call { AskKind::Call } else { AskKind::Write },
        resource: id(),
        check: None,
        stream: 5,
        number: if root { 0 } else { ask },
        floor: 0,
        copy: 0,
        call_id: ask,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: if call { &path } else { NO_PATH },
        count: if call { 0 } else { keys.len() as u64 },
    };
    let (mut out, mut v) = (Vec::new(), Vec::new());
    let at = begin_ask(&mut out, &head);
    put_value(&mut v, &if room { Value::Object(Vec::new()) } else { Value::Int(1) });
    if call {
        put_call(&mut out, "m", &v);
    } else {
        for &n in keys {
            let put = if room { put_ask_room_write } else { put_ask_write };
            put(&mut out, Type::Update, &all[..n], &[], None, Some(&v), Guard::None);
        }
    }
    end_message(&mut out, at, 0).unwrap();
    out
}

#[test]
fn h4_a_key_of_the_wrong_length_is_bad_path() {
    // Each ask, and the words it fits: rows, a stream, in groups.
    let asks: [(bool, bool, &[usize], [bool; 3]); 12] = [
        (false, false, &[1], [true, true, false]),
        (false, false, &[2], [false, false, true]),
        (false, false, &[3], [false, false, false]),
        (false, true, &[1], [false, false, true]),
        (false, false, &[1, 1], [true, true, false]),
        (false, false, &[2, 2], [false, false, true]),
        (false, false, &[2, 1], [false, false, false]),
        (false, false, &[1, 1, 2], [false, false, false]),
        (true, false, &[0], [true, true, true]),
        (true, false, &[1], [true, true, true]),
        (true, false, &[2], [false, false, true]),
        (true, false, &[3], [false, false, false]),
    ];
    for (word, options) in WORDS.into_iter().enumerate() {
        for (call, room, keys, fits) in asks {
            for led in [true, false] {
                let mut t = held_open(Threads::One, options);
                t.client(1);
                t.member(2, PEER);
                if led {
                    t.gain(0, 1);
                } else {
                    t.peer_leads(0);
                }
                let before = t.proposed().len();
                t.messages(1, &asked(3, call, room, keys));
                let refused = told(&t, 1).contains(&(BAD_PATH, None));
                assert_eq!(refused, !fits[word], "word {word}, call {call}, room {room}, steps {keys:?}, led {led}");
                if refused {
                    assert_eq!(t.proposed().len(), before, "no record");
                    assert!(t.out.frames.iter().all(|f| f.0 == 1), "nothing forwarded");
                }
                t.done();
            }
        }
        let mut t = held_open(Threads::One, options);
        t.client(1);
        t.gain(0, 1);
        t.send(1, &[W { mark: true, ..w(3, 0, 1).plain() }, hint(4)]);
        assert!(told(&t, 1).iter().all(|a| a.0 != BAD_PATH), "a mark and a hint name no row");
    }
}

#[cfg(feature = "switch")]
#[test]
fn resource_shape_1_off_bites() {
    for row in [
        "h2_a_copy_opened_with_another_word_serves_nothing_and_says_the_log_s",
        "h3_the_thread_of_group_1_hears_the_word_from_the_home_thread",
        "h4_a_key_of_the_wrong_length_is_bad_path",
    ] {
        bites("resource-shape.1", &format!("nodes::shape::{row}"));
    }
    bites("resource-shape.1", "nodes::follow::n_follow_the_word_is_the_holder_s");
}
