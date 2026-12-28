//! A take under several threads (spec/SHELL.md 2.15): how the hub merges
//! the threads' gathers (row 12), and, for the take made ahead
//! (spec/ROWSTORE.md part 2, `row-store.3`), what a thread's reads give
//! between its gather and the hub's form 25.

use super::*;

/// Row 12's merge half: two threads' gathers, merged by the hub, are one
/// list in pick 16's order with the resource's two groups' leaderships
/// and notices side by side (group 0's first), before kind 10; taken in
/// small rooms, every item comes out whole and in that order, with kind
/// 13 after each room but the last.
#[test]
fn row_12_two_threads_gathers_merge_in_pick_16_s_order() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b], shared: false };
    w.ts[0].gain(ORDERS, 0);
    w.ts[1].gain(ORDERS, 1);
    w.carry();
    for (i, g) in [(0usize, 0u16), (1, 1)] {
        let t = &mut w.ts[i];
        t.client(LINK);
        let p = part(g);
        let mut m = Vec::new();
        for k in 1..=3 {
            m.extend_from_slice(&write(k, ORDERS, &[&p, &format!("r{k}")], 5, k));
        }
        t.send(LINK, &m);
        t.commit(ORDERS, g);
    }
    let (ia, ca) = w.ts[0].gather();
    let (ib, cb) = w.ts[1].gather();
    assert_eq!(kinds(&ia), [LEADERSHIP, NOTICES, OPENED]);
    assert_eq!(kinds(&ib), [LEADERSHIP, NOTICES]);
    let mut parts = [
        Gathered { thread: 2, from: Some((ORDERS_NO, 1)), items: &ib, cuts: &cb },
        Gathered { thread: 1, from: Some((ORDERS_NO, 0)), items: &ia, cuts: &ca },
    ];
    let mut list = List::default();
    let mut calls = Calls::new();
    merge(&mut parts, &mut list, &mut calls);
    let merged = list.items.clone();
    assert_eq!(kinds(&merged), [LEADERSHIP, LEADERSHIP, NOTICES, NOTICES, OPENED], "by kind, both groups side by side");
    let groups: Vec<u16> = items(&merged)
        .iter()
        .filter(|i| i.0 == NOTICES)
        .map(|i| u16::from_le_bytes(i.1[16..18].try_into().unwrap()))
        .collect();
    assert_eq!(groups, [0, 1], "group 0's notices first");
    // Taken in rooms too small for the whole list: nothing lost, the
    // notices cut at their entries' starts.
    let mut got = Vec::new();
    let mut takes = 0;
    while !list.is_empty() {
        let mut buf = vec![0; 64];
        let n = hub::take(&mut list, &mut buf);
        let room = &buf[..usize::try_from(n).unwrap()];
        let k = kinds(room);
        assert!(k.iter().all(|&x| x != MORE) || (k.last() == Some(&MORE) && !list.is_empty()), "kind 13 last: {k:?}");
        got.extend(items(room).into_iter().filter(|i| i.0 != MORE));
        takes += 1;
    }
    assert!(takes > 2, "the rooms are small: {takes} takes");
    let entries = |v: &[(u8, Vec<u8>)]| -> Vec<(u8, Vec<u8>)> {
        // A notices item given in parts: each part its group and entries.
        let mut out: Vec<(u8, Vec<u8>)> = Vec::new();
        for (k, body) in v {
            match out.last_mut() {
                Some((lk, lb)) if *k == NOTICES && *lk == NOTICES && lb[..18] == body[..18] => {
                    lb.extend_from_slice(&body[18..]);
                }
                _ => out.push((*k, body.clone())),
            }
        }
        out
    };
    assert_eq!(entries(&got), entries(&items(&merged)), "every item whole, in the merged order");
    for t in &w.ts {
        t.done();
    }
}

/// A read between a take made ahead (form 12) and its form 25 answers as
/// of the take before, since the main thread has only its items; form 25
/// moves it to the take made ahead (spec/ROWSTORE.md part 2, row-store.3).
#[test]
fn a_read_before_form_25_is_as_of_the_take_before() {
    let (mut a, _) = two();
    a.gain(ORDERS, 0);
    a.client(LINK);
    let p = part(0);
    let read = |t: &mut T, row: &str| {
        let mut ops = Vec::new();
        wire::num::put_varint(&mut ops, 1);
        wire::change::put_steps(&mut ops, &[Step::Text(&p), Step::Text(row)]);
        let mut buf = vec![0; 1 << 12];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 1, operands: &ops, buf: &mut buf }));
        let mut at = vec![0; 64];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 4, operands: &[], buf: &mut at }));
        (buf[0] == 1, wire::Reader::new(&at[..usize::try_from(t.out.line).unwrap()]).varint().unwrap())
    };
    a.send(LINK, &write(1, ORDERS, &[&p, "r1"], 5, 1));
    a.commit(ORDERS, 0);
    a.gather();
    assert_eq!(read(&mut a, "r1"), (true, 1));
    a.send(LINK, &write(2, ORDERS, &[&p, "r2"], 5, 2));
    a.commit(ORDERS, 0);
    let (items, _) = a.ahead();
    assert_eq!(kinds(&items), [NOTICES], "the take made ahead gives r2's notice");
    assert_eq!(read(&mut a, "r2"), (false, 1), "before form 25: as of the take before");
    a.send(LINK, &write(3, ORDERS, &[&p, "r3"], 5, 3));
    a.commit(ORDERS, 0);
    assert_eq!(read(&mut a, "r3"), (false, 1), "a change after the take made ahead too");
    a.form(&Hand::Taken);
    assert_eq!((read(&mut a, "r2"), read(&mut a, "r3")), ((true, 2), (false, 2)), "form 25: as of the take made ahead");
    a.gather();
    assert_eq!(read(&mut a, "r3"), (true, 3));
    a.done();
}

/// A listener that comes across a lean take made ahead (spec/ROWSTORE.md
/// part 2, `row-store.3`): `data` began to listen after the thread made
/// its take with nothing listening, so its reads were as of the take
/// before. Form 25 keeps them so, wakes the main thread, and the next take
/// reads the lean take's row again (kind 8), after which reads move on.
#[test]
fn a_listener_that_comes_across_a_lean_take_made_ahead_hears_its_rows_again() {
    let (mut a, _) = two();
    a.gain(ORDERS, 0);
    a.client(LINK);
    let p = part(0);
    let read = |t: &mut T, row: &str| {
        let mut ops = Vec::new();
        wire::num::put_varint(&mut ops, 1);
        wire::change::put_steps(&mut ops, &[Step::Text(&p), Step::Text(row)]);
        let mut buf = vec![0; 1 << 12];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 1, operands: &ops, buf: &mut buf }));
        let mut at = vec![0; 64];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 4, operands: &[], buf: &mut at }));
        (buf[0] == 1, wire::Reader::new(&at[..usize::try_from(t.out.line).unwrap()]).varint().unwrap())
    };
    a.send(LINK, &write(1, ORDERS, &[&p, "r1"], 5, 1));
    a.commit(ORDERS, 0);
    a.gather();
    a.send(LINK, &write(2, ORDERS, &[&p, "r2"], 5, 2));
    a.commit(ORDERS, 0);
    let (items, _) = a.ahead();
    assert_eq!(kinds(&items), [NOTICES], "a lean take made ahead names r2");
    a.step(NodeIn::Line(LineCall::Listen { resource: ORDERS_NO, on: true, fields: &[0] }));
    assert_eq!(read(&mut a, "r2"), (false, 1), "data's first read: as of the take before");
    a.form(&Hand::Taken);
    assert!(a.out.wake, "form 25 wakes the main thread for the take it owes");
    assert_eq!(read(&mut a, "r2"), (false, 1), "after form 25 too: as data was last told");
    let (items, cuts) = a.gather();
    assert_eq!(kinds(&items), [AGAIN], "the next take reads r2 again");
    let again: Vec<u64> =
        cuts.iter().map(|&c| wire::Reader::new(&items[usize::try_from(c).unwrap()..]).varint().unwrap()).collect();
    assert_eq!(again.len(), 1, "r2 alone, once: {again:?}");
    assert_eq!(read(&mut a, "r2"), (true, 2), "then as that take left it");
    a.done();
}
