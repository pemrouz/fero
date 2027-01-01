//! The hub's pure part (spec/SHELL.md 2.15): the merge of the threads'
//! gathers in pick 16's order (row 12's merge half), the take over the
//! merged list, the router and the splits of a call.

use kernel::hub::{self, merge, one_group, split_read, tag, tagged};
use kernel::hub::{Calls, Gathered, List, Routed, Router, Seat, Seats, FRONT};
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{end_message, ANSWER, ASK, END, LISTING, PING, SUB};
use wire::line::{NOTES_VERB, WORD_VERB};
use wire::step::{put_word, Word};
use wire::value::{put_value, Value};

const ID: [u8; 16] = [3; 16];
const OTHER_ID: [u8; 16] = [4; 16];

/// One item: its kind, its body's length and its body.
fn item(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// A kind 7 or 8 item of group `g` of `ID` with `entries`, appended to
/// `items`, each entry's start pushed to `cuts`.
fn notices(items: &mut Vec<u8>, cuts: &mut Vec<u64>, kind: u8, g: u16, entries: &[&[u8]]) {
    let at = items.len();
    let mut body = ID.to_vec();
    body.extend_from_slice(&g.to_le_bytes());
    let mut starts = Vec::new();
    for e in entries {
        starts.push(at + 5 + body.len());
        body.extend_from_slice(e);
    }
    items.extend_from_slice(&item(kind, &body));
    cuts.extend(starts.into_iter().map(|s| u64::try_from(s).unwrap()));
}

/// A kind 2 item: link 0 and a root call's `ASK`, ask number `ask`.
fn call(ask: u8) -> Vec<u8> {
    call_item(0, &call_ask(u64::from(ask), "orders", None))
}

/// Group 0's and group 1's gathers of resource 1, and the front's; group
/// 0's with a root call last when `with_call`.
fn gathers(with_call: bool) -> [(Vec<u8>, Vec<u64>); 3] {
    let (mut g0, mut c0) = (Vec::new(), Vec::new());
    g0.extend_from_slice(&item(3, b"lead-0"));
    notices(&mut g0, &mut c0, 7, 0, &[b"n0a", b"n0b"]);
    g0.extend_from_slice(&item(9, b"answer-0"));
    g0.extend_from_slice(&item(10, b"opened"));
    if with_call {
        g0.extend_from_slice(&call(7));
    }
    let (mut g1, mut c1) = (Vec::new(), Vec::new());
    g1.extend_from_slice(&item(3, b"lead-1"));
    notices(&mut g1, &mut c1, 8, 1, &[b"a1a"]);
    notices(&mut g1, &mut c1, 7, 1, &[b"n1a", b"n1b", b"n1c"]);
    g1.extend_from_slice(&item(12, b"point"));
    g1.extend_from_slice(&item(11, b"end"));
    g1.extend_from_slice(&item(17, b"dropped"));
    let front = item(9, b"answer-f");
    [(g0, c0), (g1, c1), (front, Vec::new())]
}

/// The items of `bytes` as (kind, body).
fn walk(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let len = usize::try_from(u32::from_le_bytes(bytes[at + 1..at + 5].try_into().unwrap())).unwrap();
        out.push((bytes[at], bytes[at + 5..at + 5 + len].to_vec()));
        at += 5 + len;
    }
    out
}

fn merged() -> (List, Calls) {
    merged_of(true)
}

/// The same as [`notices`], of the resource `id`.
fn notices_of(items: &mut Vec<u8>, cuts: &mut Vec<u64>, id: [u8; 16], g: u16, entries: &[&[u8]]) {
    let mut one = Vec::new();
    let mut starts = Vec::new();
    notices(&mut one, &mut starts, 7, g, entries);
    one[5..21].copy_from_slice(&id);
    let base = u64::try_from(items.len()).unwrap();
    items.extend_from_slice(&one);
    cuts.extend(starts.iter().map(|c| c + base));
}

/// The three gathers merged, group 0's root call among them when
/// `with_call`.
fn merged_of(with_call: bool) -> (List, Calls) {
    let g = gathers(with_call);
    let mut parts = [
        Gathered { thread: 2, from: Some((1, 1)), items: &g[1].0, cuts: &g[1].1 },
        Gathered { thread: 0, from: None, items: &g[2].0, cuts: &g[2].1 },
        Gathered { thread: 1, from: Some((1, 0)), items: &g[0].0, cuts: &g[0].1 },
    ];
    let mut list = List::default();
    let mut calls = Calls::new();
    merge(&mut parts, &mut list, &mut calls);
    (list, calls)
}

#[test]
fn row_12_the_merge_lays_every_kind_out_in_pick_16_s_order_both_groups_side_by_side() {
    let (list, calls) = merged();
    let kinds: Vec<(u8, Vec<u8>)> = walk(&list.items);
    let names: Vec<(u8, &[u8])> =
        kinds.iter().map(|(k, b)| (*k, if *k == 7 || *k == 8 { &b[16..18] } else { &b[..] })).collect();
    let want: Vec<(u8, &[u8])> = vec![
        (3, b"lead-0"),
        (3, b"lead-1"),
        (7, &[0, 0]),
        (8, &[1, 0]),
        (7, &[1, 0]),
        (9, b"answer-f"),
        (9, b"answer-0"),
        (12, b"point"),
        (11, b"end"),
        (10, b"opened"),
        (17, b"dropped"),
    ];
    assert_eq!(&names[..want.len()], &want[..], "the merged list is in pick 16's order");
    assert_eq!(names.len(), want.len() + 1);
    assert_eq!(kinds.last().unwrap().0, 2);
    // Each kind 7 and 8 entry's start, carried along: the entries read
    // back from the merged list as they went in.
    let mut entries = Vec::new();
    for &c in &list.cuts {
        let at = usize::try_from(c).unwrap();
        entries.push(list.items[at..at + 3].to_vec());
    }
    let want: Vec<&[u8]> = vec![b"n0a", b"n0b", b"a1a", b"n1a", b"n1b", b"n1c"];
    assert_eq!(entries, want);
    // The root call laid out is kept by its link and ask number, with its
    // thread and its resource.
    assert_eq!(calls.get(&(0, 7)), Some(&(1, 1)));
}

/// Two resources, each with both groups, and
/// the front, given in no order: within each kind the parts go by
/// resource number, then group, the front first.
#[test]
fn row_12_the_merge_orders_two_resources_parts_by_number_then_group() {
    let lead = |name: &[u8]| item(3, name);
    let parts_of = |n: u64, g: u16| -> Vec<u8> {
        let name = format!("lead-{n}-{g}");
        [lead(name.as_bytes()), item(9, format!("answer-{n}-{g}").as_bytes())].concat()
    };
    let (a, b, c, d) = (parts_of(2, 1), parts_of(1, 1), parts_of(2, 0), parts_of(1, 0));
    let f = item(9, b"answer-f");
    let mut parts = [
        Gathered { thread: 4, from: Some((2, 1)), items: &a, cuts: &[] },
        Gathered { thread: 2, from: Some((1, 1)), items: &b, cuts: &[] },
        Gathered { thread: 0, from: None, items: &f, cuts: &[] },
        Gathered { thread: 3, from: Some((2, 0)), items: &c, cuts: &[] },
        Gathered { thread: 1, from: Some((1, 0)), items: &d, cuts: &[] },
    ];
    let mut list = List::default();
    merge(&mut parts, &mut list, &mut Calls::new());
    let got: Vec<String> = walk(&list.items).into_iter().map(|(_, b)| String::from_utf8(b).unwrap()).collect();
    let want = [
        "lead-1-0",
        "lead-1-1",
        "lead-2-0",
        "lead-2-1",
        "answer-f",
        "answer-1-0",
        "answer-1-1",
        "answer-2-0",
        "answer-2-1",
    ];
    assert_eq!(got, want, "by kind, then resource number, then group");
}

/// S3 (spec/SHELL.md 2.15): two threads that each hold one group of each
/// of two resources, crossed. Each resource's notices lie side by side,
/// group 0's first, each entry's start carried along, though no thread's
/// part holds both. Red with kinds 7 and 8 laid out part by part.
#[test]
fn s3_a_resource_s_notices_lie_side_by_side_when_threads_hold_groups_of_two() {
    let (mut a, mut ca) = (Vec::new(), Vec::new());
    notices_of(&mut a, &mut ca, ID, 0, &[b"o0a", b"o0b"]);
    notices_of(&mut a, &mut ca, OTHER_ID, 1, &[b"c1a"]);
    a.extend_from_slice(&item(9, b"answer-a"));
    let (mut b, mut cb) = (Vec::new(), Vec::new());
    notices_of(&mut b, &mut cb, ID, 1, &[b"o1a"]);
    notices_of(&mut b, &mut cb, OTHER_ID, 0, &[b"c0a", b"c0b"]);
    b.extend_from_slice(&item(9, b"answer-b"));
    let mut parts = [
        Gathered { thread: 2, from: Some((1, 1)), items: &b, cuts: &cb },
        Gathered { thread: 1, from: Some((1, 0)), items: &a, cuts: &ca },
    ];
    let mut list = List::default();
    merge(&mut parts, &mut list, &mut Calls::new());
    let got: Vec<(u8, u8, u8)> =
        walk(&list.items).iter().filter(|(k, _)| *k == 7).map(|(k, b)| (*k, b[0], b[16])).collect();
    assert_eq!(got, [(7, 3, 0), (7, 3, 1), (7, 4, 0), (7, 4, 1)], "resource by resource, group by group");
    let entries: Vec<&[u8]> = list
        .cuts
        .iter()
        .map(|&c| {
            let at = usize::try_from(c).unwrap();
            &list.items[at..at + 3]
        })
        .collect();
    let want: [&[u8]; 6] = [b"o0a", b"o0b", b"o1a", b"c0a", b"c0b", b"c1a"];
    assert_eq!(entries, want, "each entry's start, rising with the items");
}

/// S4 (spec/SHELL.md 2.15): a thread that holds groups of two resources
/// gives a root call of each. The hub keeps each under the resource its
/// own `ASK` names, so a close of one leaves the other's end its way. Red
/// with a call's resource read from the part it came in.
#[test]
fn s4_a_close_leaves_the_root_calls_of_the_thread_s_other_resource() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    r.open(2, OTHER_ID, "carts", [3, 4]);
    let items = [call_item(1, &call_ask(5, "orders", None)), call_item(1, &call_ask(6, "carts", None))].concat();
    let mut parts = [Gathered { thread: 3, from: Some((1, 0)), items: &items, cuts: &[] }];
    r.merge(&mut parts, &mut List::default());
    r.close(1);
    let mut to = |ask| r.split_hand_in(&root_end(1, ask)).keys().copied().collect::<Vec<_>>();
    assert_eq!(to(6), [3], "`carts`' call still ends on its thread");
    assert_eq!(to(5), [FRONT], "`orders`' went with its close");
}

#[test]
fn row_12_the_take_fills_the_room_with_kind_13_and_loses_nothing() {
    let (mut list, _) = merged_of(false);
    // Every room from the least a notice's entry needs up: the takes, kind
    // 13 between them and parts joined again, give back the list; with the
    // root call last, from the least it needs.
    for (with_call, room) in [(false, 31usize), (false, 32), (false, 40), (false, 64), (true, 70), (true, 1000)] {
        let (mut l, _) = merged_of(with_call);
        let whole = walk(&l.items);
        let mut got: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut takes = 0;
        loop {
            let mut buf = vec![0; room];
            let n = usize::try_from(hub::take(&mut l, &mut buf)).unwrap();
            assert!(n > 0 && n <= room, "a take fills its room and never gives nothing while items are left");
            takes += 1;
            let mut items = walk(&buf[..n]);
            let more = items.last().is_some_and(|i| i.0 == 13);
            if more {
                assert_eq!(items.pop().unwrap().1, Vec::<u8>::new(), "kind 13 has no body");
                assert!(!items.is_empty(), "kind 13 never comes alone");
            }
            for (k, b) in items {
                match got.last_mut() {
                    // A part of a resource's notices: its group again, then
                    // the next entries.
                    Some((lk, lb)) if (k == 7 || k == 8) && *lk == k && lb[..18] == b[..18] && joined(&whole, lb) => {
                        lb.extend_from_slice(&b[18..]);
                    }
                    _ => got.push((k, b)),
                }
            }
            if !more {
                break;
            }
            assert!(takes < 100);
        }
        assert!(l.is_empty(), "the last take hands the list's last item, with no kind 13");
        assert_eq!(got, whole, "room {room}: nothing is lost and nothing comes twice");
    }
    // A room the first entry does not fit is the caller's fault.
    let mut buf = vec![0; 8];
    assert!(std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| hub::take(&mut list, &mut buf))).is_err());
}

/// Whether `part`, a kind 7 or 8 item's body taken so far, is shorter than
/// the whole item of its kind and group: a later part joins it.
fn joined(whole: &[(u8, Vec<u8>)], part: &[u8]) -> bool {
    whole.iter().any(|(_, b)| b.len() > part.len() && b.starts_with(part))
}

/// An `ASK` write of `["<p>", "r"]` on ask `ask`, its check naming `name`.
fn ask_write(ask: u64, name: &str, p: &str) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Write,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream: 5,
        number: 1,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(1));
    put_ask_write(&mut out, Type::Update, &[Step::Text(p), Step::Text("r")], &[], None, Some(&v), Guard::None);
    end_message(&mut out, at, 0).unwrap();
    out
}

/// A partition whose slot falls in group `g`'s half.
fn part(g: u16) -> String {
    (b'a'..=b'z')
        .map(|c| String::from(char::from(c)))
        .find(|p| wire::slot::part_group(p.as_bytes()) == g)
        .expect("a letter for each half")
}

/// A `SUB` body: sub `sub` of group `g` of `id`, a whole resource in state
/// mode from now.
fn sub(sub: u8, id: [u8; 16], g: u16) -> Vec<u8> {
    let mut b = vec![sub];
    b.extend_from_slice(&id);
    b.extend_from_slice(&[1, 1]);
    b.extend_from_slice(&g.to_le_bytes());
    b.push(0);
    wire::flow::sub(0, &b).expect("a row's SUB reads");
    b
}

#[test]
fn the_router_names_each_message_s_thread() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    let (w0, w1) = (ask_write(1, "orders", &part(0)), ask_write(2, "orders", &part(1)));
    assert_eq!(r.route(9, ASK, w0[1], &w0[6..]), Routed::To(3), "a write by its slot's group");
    assert_eq!(r.route(9, ASK, w1[1], &w1[6..]), Routed::To(4));
    let none = ask_write(3, "carts", &part(0));
    assert_eq!(r.route(9, ASK, none[1], &none[6..]), Routed::To(FRONT), "no open resource: the front");
    assert_eq!(r.route(9, PING, 0, &[]), Routed::To(FRONT), "a client's question");
    let mut answer = Vec::new();
    wire::num::put_varint(&mut answer, tag(4, 9));
    r.up(7, true);
    assert_eq!(r.route(7, PING, 0, &[]), Routed::Every, "a member's clock");
    assert_eq!(r.route(7, ANSWER, 0, &answer), Routed::To(4), "a forward's answer by its tag");
    assert_eq!(tagged(tag(4, 9)), 4);
    assert_eq!(tag(4, 9), 4 * (1 << 40) + 9);
    // A SUB by its group; its END to the same thread; one for no sub it
    // knows to the front.
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 1)), Routed::To(4));
    assert_eq!(r.route(9, SUB, 0, &sub(6, OTHER_ID, 0)), Routed::To(FRONT));
    // The same number again on the link for the other group: form 9 first.
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 0)), Routed::Again { held: 4, to: 3 });
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(3));
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(FRONT));
    // The same number on another link is its own.
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 0)), Routed::To(3));
    assert_eq!(r.route(8, SUB, 0, &sub(5, ID, 1)), Routed::To(4));
    // A Raft verb by the group its first 18 bytes name.
    let mut verb = ID.to_vec();
    verb.extend_from_slice(&1u16.to_le_bytes());
    assert_eq!(r.route(9, 0x10, 0, &verb), Routed::To(4));
    verb[16] = 2;
    assert_eq!(r.route(9, 0x10, 0, &verb), Routed::To(FRONT));
    // A hint goes to the home thread, group 0's.
    let h = hint(4, "orders");
    assert_eq!(r.route(9, ASK, h[1], &h[6..]), Routed::To(3), "a hint to the home thread");
    // A close takes the resource out of the table.
    r.close(1);
    assert_eq!(r.route(9, ASK, w0[1], &w0[6..]), Routed::To(FRONT));
    assert_eq!(r.route(9, ASK, h[1], &h[6..]), Routed::To(FRONT));
}

/// An `END`, then a `SUB` of its number (spec/SHELL.md 2.15): for another
/// thread the `SUB` waits for the old thread's form 9, behind the `END`,
/// as one of a live number does; for the same thread it waits for nothing.
/// A link keeps its last [`hub::ENDED_KEPT`] ended numbers, and none past
/// its down.
#[test]
fn an_end_then_a_sub_of_its_number_waits_for_form_9() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 1)), Routed::To(4));
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(4));
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 0)), Routed::Again { held: 4, to: 3 }, "behind the END");
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 0)), Routed::To(3), "form 9 back: the frame routed again");
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(3));
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 0)), Routed::To(3), "the same thread: no wait");
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(3));
    assert_eq!(r.route(9, END, 0, &[5, 0x2b]), Routed::To(FRONT), "an END of an ended number");
    // Another link's ended number is its own.
    assert_eq!(r.route(8, SUB, 0, &sub(5, ID, 1)), Routed::To(4));
    // Past ENDED_KEPT the oldest goes, and it alone.
    let kept = u8::try_from(hub::ENDED_KEPT).unwrap();
    for n in 0..=kept {
        assert_eq!(r.route(7, SUB, 0, &sub(n, ID, 1)), Routed::To(4));
        assert_eq!(r.route(7, END, 0, &[n, 0x2b]), Routed::To(4));
    }
    assert_eq!(r.route(7, SUB, 0, &sub(0, ID, 0)), Routed::To(3), "the oldest, kept no more");
    assert_eq!(r.route(7, SUB, 0, &sub(1, ID, 0)), Routed::Again { held: 4, to: 3 }, "the oldest kept");
    assert_eq!(r.route(7, SUB, 0, &sub(kept, ID, 0)), Routed::Again { held: 4, to: 3 }, "the last kept");
    // A link's down forgets its ended numbers.
    r.down(9);
    assert_eq!(r.route(9, SUB, 0, &sub(5, ID, 1)), Routed::To(4));
}

/// A hint `ASK` on ask `ask`, its check naming `name`.
fn hint(ask: u64, name: &str) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Hint,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream: 5,
        number: 0,
        floor: 0,
        copy: 0,
        call_id: 0,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut wire::Keys::new()).expect("a hint reads strictly");
    out
}

#[test]
fn call_1_splits_by_entry_in_the_buffer_s_order() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    let entry = |verb: u8, flags: u8, body: &[u8]| {
        let mut e = 0u32.to_le_bytes().to_vec();
        e.extend_from_slice(&[verb, flags]);
        e.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        e.extend_from_slice(body);
        e
    };
    let (w0, w1) = (ask_write(1, "orders", &part(0)), ask_write(2, "orders", &part(1)));
    // The end of a root call no thread here holds goes to the front.
    let (a, b, c) = (entry(ASK, w0[1], &w0[6..]), entry(ASK, w1[1], &w1[6..]), root_end(9, 9));
    // The notes, for the tape alone, go to no thread, and Node reads none of them.
    let notes = entry(NOTES_VERB, 0, &[0xff; 40]);
    let buf: Vec<u8> = [a.clone(), b.clone(), notes.clone(), c.clone(), a.clone()].concat();
    let split = r.split_hand_in(&buf);
    assert!(r.split_hand_in(&notes).is_empty());
    // A check's word goes to its slot's thread; one of a resource that is not
    // open to the front.
    for (resource, g, thread) in [(1, 0, 3), (1, 1, 4), (2, 0, FRONT)] {
        let mut body = Vec::new();
        let slot = wire::slot::slot_of(part(g).as_bytes(), 4095);
        put_word(&mut body, &Word { resource, slot, look: 1, taken: 1, refused: None });
        let word = entry(WORD_VERB, 0, &body);
        assert_eq!(r.split_hand_in(&word).into_iter().collect::<Vec<_>>(), [(thread, word)]);
    }
    assert_eq!(split.len(), 3);
    assert_eq!((&split[&3], &split[&4], &split[&FRONT]), (&[a.clone(), a].concat(), &b, &c));
}

#[test]
fn row_2_call_6_splits_form_1_by_slot_and_form_2_by_its_lowest_bit() {
    // Form 2: numbers 2p + g, one past 2^32 among them, each to its group.
    let mut ops = Vec::new();
    wire::num::put_varint(&mut ops, 4);
    for n in [6u64, 7, (1 << 32) - 3, 0] {
        wire::num::put_varint(&mut ops, n);
    }
    let s = split_read(2, &ops).unwrap();
    assert_eq!(s.order, [0, 1, 1, 0]);
    let read = |b: &[u8]| {
        let mut r = wire::Reader::new(b);
        (0..r.varint().unwrap()).map(|_| r.varint().unwrap()).collect::<Vec<u64>>()
    };
    assert_eq!(read(&s.groups[0]), [6, 0]);
    assert_eq!(read(&s.groups[1]), [7, (1 << 32) - 3]);
    assert!(split_read(3, &[]).is_none());
    // Entries of one group go whole to its thread, unsplit; those of both,
    // none, and another form's do not.
    let ops = |ns: &[u64]| {
        let mut b = Vec::new();
        wire::num::put_varint(&mut b, ns.len() as u64);
        ns.iter().for_each(|&n| wire::num::put_varint(&mut b, n));
        b
    };
    assert_eq!(one_group(2, &ops(&[6, 0])), Some(0));
    assert_eq!(one_group(2, &ops(&[7])), Some(1));
    assert_eq!((one_group(2, &ops(&[6, 7])), one_group(2, &ops(&[7, 6, 7]))), (None, None));
    assert_eq!((one_group(2, &ops(&[])), one_group(4, &[])), (None, None));
    let key = |g: u16| {
        let mut b = vec![1];
        wire::change::put_steps(&mut b, &[Step::Text(&part(g)), Step::Text("r")]);
        b
    };
    assert_eq!((one_group(1, &key(0)), one_group(1, &key(1))), (Some(0), Some(1)));
}

/// A call `ASK` of method `m` on ask `ask`, its check naming `name`: a
/// root call with no row key for `g` of `None`, else a path call on
/// `["<a partition of g>", "r"]`.
fn call_ask(ask: u64, name: &str, g: Option<u16>) -> Vec<u8> {
    let mut path = Vec::new();
    match g {
        Some(g) => wire::change::put_key(&mut path, &[Step::Text(&part(g)), Step::Text("r")], &[]),
        None => path.extend_from_slice(NO_PATH),
    }
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream: 5,
        number: u64::from(g.is_some()),
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: &path,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    wire::ask::put_call(&mut out, "m", &v);
    end_message(&mut out, at, 0).unwrap();
    out
}

/// A kind 2 item: link `link`, then the whole `ASK` message `ask`.
fn call_item(link: u32, ask: &[u8]) -> Vec<u8> {
    let mut body = link.to_le_bytes().to_vec();
    body.extend_from_slice(ask);
    item(2, &body)
}

/// Thread `thread`, which holds group `g` of resource `number`, gathered
/// `items`, merged by the router's hub.
fn gathered(r: &mut Router, thread: u64, number: u64, g: u16, items: &[u8]) {
    let mut parts = [Gathered { thread, from: Some((number, g)), items, cuts: &[] }];
    merge(&mut parts, &mut List::default(), &mut r.calls);
}

/// Call 1's entry of local link 0: the end of root call `ask` on `link`, its
/// value 7.
fn root_end(link: u32, ask: u64) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    let mut body = Vec::new();
    wire::step::put_root_end(&mut body, (link, ask), &wire::step::End { code: 0, value: &v }, None);
    let mut e = 0u32.to_le_bytes().to_vec();
    e.extend_from_slice(&[0, 0]);
    e.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    e.extend_from_slice(&body);
    e
}

/// The hub keeps only root calls, and a
/// link's leave at its down, so a stale pair never sends a root call's
/// end to a thread that holds no such call, when a path call
/// is laid out later on a link number used again.
#[test]
fn the_hub_keeps_root_calls_alone_and_drops_a_link_s_at_its_down() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    r.open(2, OTHER_ID, "carts", [5, 6]);
    // A root call of `orders`, link 1 ask 5, from its home thread.
    gathered(&mut r, 3, 1, 0, &call_item(1, &call_ask(5, "orders", None)));
    // Link 1 goes down; a link numbered 1 again brings a path call of
    // `carts`' group 1, ask 5.
    r.down(1);
    gathered(&mut r, 6, 2, 1, &call_item(1, &call_ask(5, "carts", Some(1))));
    // The first root call's end goes to the front, never to thread 6.
    let split = r.split_hand_in(&root_end(1, 5));
    assert_eq!(split.keys().copied().collect::<Vec<_>>(), [FRONT], "a stale pair names no thread");
    // A path call is never kept: its step ends in call 10, which names its
    // group.
    for ask in 10..20 {
        gathered(&mut r, 4, 1, 1, &call_item(2, &call_ask(ask, "orders", Some(1))));
    }
    assert!(r.calls.is_empty(), "no path call is kept: {:?}", r.calls);
    // A root call's end goes to its thread, once.
    gathered(&mut r, 5, 2, 0, &call_item(2, &call_ask(30, "carts", None)));
    assert_eq!(r.split_hand_in(&root_end(2, 30)).keys().copied().collect::<Vec<_>>(), [5]);
    assert_eq!(r.split_hand_in(&root_end(2, 30)).keys().copied().collect::<Vec<_>>(), [FRONT]);
    // A close drops its resource's root calls.
    gathered(&mut r, 5, 2, 0, &call_item(2, &call_ask(31, "carts", None)));
    r.close(2);
    assert!(r.calls.is_empty(), "a close drops its root calls");
}

/// A member's `ANSWER` goes by its tag only on
/// a member link and only to a thread the table names; one on a client
/// link, or naming no thread of the table, goes to the front.
#[test]
fn an_answer_goes_by_its_tag_only_on_a_member_link_to_a_thread_the_table_names() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    let answer = |ask: u64| {
        let mut a = Vec::new();
        wire::num::put_varint(&mut a, ask);
        a
    };
    // Link 9 is a client's: an answer there is the front's to take.
    assert_eq!(r.route(9, ANSWER, 0, &answer(tag(4, 1))), Routed::To(FRONT), "a client link's answer");
    // Thread 7 holds nothing in the table.
    assert_eq!(r.route(9, ANSWER, 0, &answer(tag(7, 1))), Routed::To(FRONT), "a thread the table does not name");
    assert_eq!(r.route(9, ANSWER, 0, &answer(u64::MAX)), Routed::To(FRONT), "a number past every thread");
    // A member link: by its tag, to a thread of the table.
    r.up(2, true);
    r.up(9, false);
    assert_eq!(r.route(2, ANSWER, 0, &answer(tag(4, 1))), Routed::To(4));
    assert_eq!(r.route(2, ANSWER, 0, &answer(tag(7, 1))), Routed::To(FRONT));
    assert_eq!(r.route(9, ANSWER, 0, &answer(tag(4, 1))), Routed::To(FRONT));
    // Its thread's resource closed, or the link down: the front.
    r.close(1);
    assert_eq!(r.route(2, ANSWER, 0, &answer(tag(4, 1))), Routed::To(FRONT));
    r.open(2, ID, "orders", [3, 4]);
    r.down(2);
    assert_eq!(r.route(2, ANSWER, 0, &answer(tag(4, 1))), Routed::To(FRONT));
}

/// The open groups each thread holds, the app's and the system's, from the
/// names open and their seats, counted apart from the placer.
fn counted(threads: u64, open: &[(String, [u64; 2])]) -> Vec<[u64; 2]> {
    let mut held = vec![[0, 0]; usize::try_from(threads).unwrap()];
    for (name, seats) in open {
        for t in seats {
            held[usize::try_from(*t - 1).unwrap()][usize::from(name.starts_with('#'))] += 1;
        }
    }
    held
}

/// S1 (spec/SHELL.md 2.15), only opens: whatever the limit and the names,
/// no resource has both groups on one thread, no more threads are made
/// than the limit, each is said to be made once and in order, and the
/// counts of each kind differ by at most one between threads. Red with
/// group 1 allowed on group 0's thread.
#[test]
fn s1_groups_are_spread_evenly_and_never_two_of_one_resource_together() {
    for most in 2..=9u64 {
        for seed in 0..200u64 {
            let mut seats = Seats::new(Some(most));
            let mut open: Vec<(String, [u64; 2])> = Vec::new();
            let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
            for n in 0..40u64 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let name = if x.is_multiple_of(5) { format!("#s{n}") } else { format!("r{n}") };
                let made = seats.made();
                let Seat { threads, made: new } = seats.open(n, &name);
                assert_ne!(threads[0], threads[1], "{name} at T = {most}");
                let news = new.iter().filter(|&&m| m).count();
                assert_eq!(seats.made(), made + u64::try_from(news).unwrap());
                let mut next = made;
                for (t, m) in threads.iter().zip(new) {
                    next += u64::from(m);
                    assert!((1..=most).contains(t) && (!m || *t == next), "{name} on {t}, made {m}, at T = {most}");
                }
                open.push((name, threads));
                assert_eq!(seats.made(), most.min(2 * (n + 1)), "a new thread while there are fewer than T");
                let held = counted(seats.made(), &open);
                for kind in 0..2 {
                    let (low, high) = (held.iter().map(|h| h[kind]).min(), held.iter().map(|h| h[kind]).max());
                    assert!(high.unwrap() - low.unwrap() <= 1, "kind {kind} at T = {most}: {held:?}");
                }
                for (t, h) in (1u64..).zip(&held) {
                    assert_eq!(seats.held(t), h[0] + h[1]);
                }
            }
        }
    }
}

/// S1, closes and reopens: a reopen goes back to its two threads whatever
/// came and went between, and makes none; a closed resource counts for
/// nothing, so the next one goes where it left room; and the same opens
/// and closes give the same threads. Red with a close that keeps its
/// count, with a reopen seated again, and with the homes not weighed.
#[test]
fn s1_a_reopen_goes_back_and_a_closed_group_leaves_its_room() {
    let mut seats = Seats::new(Some(4));
    assert_eq!(seats.open(1, "#sessions"), Seat { threads: [1, 2], made: [true, true] });
    assert_eq!(seats.open(2, "a"), Seat { threads: [3, 4], made: [true, true] });
    // The threads with no app's group, though each has as many groups; its
    // home goes to 2, since 1 has a group 0.
    assert_eq!(seats.open(3, "b"), Seat { threads: [2, 1], made: [false, false] });
    // All level by kind; 3 and 4 hold fewer in all, and 4 has no group 0.
    assert_eq!(seats.open(4, "c"), Seat { threads: [4, 3], made: [false, false] });
    seats.close(3);
    assert_eq!([seats.held(1), seats.held(2)], [1, 1], "#sessions' two");
    // b's room.
    assert_eq!(seats.open(5, "d"), Seat { threads: [2, 1], made: [false, false] });
    seats.close(2);
    // Seated again it would go to 3 and 4, which hold fewer.
    assert_eq!(seats.open(3, "b"), Seat { threads: [2, 1], made: [false, false] }, "back where it was");
    assert_eq!(seats.open(2, "a"), Seat { threads: [3, 4], made: [false, false] });
    seats.close(99);
    assert_eq!((1..=4).map(|t| seats.held(t)).collect::<Vec<_>>(), [3, 3, 2, 2]);
    assert_eq!(seats.held(FRONT), 0);
}

/// S1, the kinds apart: an app's resource goes where the fewest apps'
/// groups are, though the system's there make more groups in all. Red with
/// the fewest of all groups weighed first.
#[test]
fn s1_an_app_s_group_does_not_avoid_the_system_s() {
    let mut seats = Seats::new(Some(4));
    seats.open(1, "a");
    seats.open(2, "b");
    assert_eq!(seats.open(3, "#s").threads, [2, 1]);
    assert_eq!(seats.open(4, "#t").threads, [4, 3]);
    seats.close(2);
    assert_eq!(seats.open(5, "#u").threads, [3, 4]);
    seats.close(3);
    // Threads 1 and 2 hold `a` alone, 3 and 4 hold two of the system's.
    assert_eq!((1..=4).map(|t| seats.held(t)).collect::<Vec<_>>(), [1, 1, 2, 2]);
    assert_eq!(seats.open(6, "c").threads, [3, 4]);
}

/// S1, no limit: each group's first open makes its thread, group 0's then
/// group 1's, and a reopen makes none: `group` (spec/SHELL.md 2.15).
#[test]
fn s1_with_no_limit_each_group_has_a_thread_of_its_own() {
    let mut seats = Seats::new(None);
    for k in 0..100u64 {
        let name = format!("r{k}");
        let seat = Seat { threads: [2 * k + 1, 2 * k + 2], made: [true, true] };
        assert_eq!(seats.open(k, &name), seat);
        seats.close(k);
        assert_eq!(seats.open(100 + k, &name), Seat { made: [false, false], ..seat });
    }
    assert_eq!(seats.made(), 200);
}

/// A directory's `LISTING` (spec/HEAL.md 2.13, "Announcements") goes to
/// the thread its lookup number's tag names, while the table names it,
/// and to the front for any other; a `PING` on a directory link goes to
/// every thread.
#[test]
fn a_listing_goes_by_its_lookup_number_s_tag() {
    let mut r = Router::new();
    r.open(1, ID, "orders", [3, 4]);
    let link = kernel::DIRECTORY | 1;
    let listing = |number: u64| {
        let mut m = Vec::new();
        wire::link_heal::put_listing_addresses(&mut m, number, &[]).unwrap();
        m[6..].to_vec()
    };
    assert_eq!(r.route(link, LISTING, 0, &listing(tag(4, 1))), Routed::To(4));
    assert_eq!(r.route(link, LISTING, 0, &listing(tag(7, 1))), Routed::To(FRONT), "a thread the table does not name");
    assert_eq!(r.route(link, LISTING, 0, &listing(1)), Routed::To(FRONT), "a number that names the front");
    assert_eq!(r.route(link, LISTING, 0, &[]), Routed::To(FRONT), "a body with no number");
    assert_eq!(r.route(link, PING, 0, &[]), Routed::Every);
}
