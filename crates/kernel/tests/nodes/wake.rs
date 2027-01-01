//! N-wake: a wake when an item waits and the main thread has taken since the
//! last; none at a take; the take's items in order, whole; a read and a
//! listen as of the last take, a pass over a partition or a whole resource;
//! and the calls' caller's faults, each a panic after its record.
//!
//! `r08` to `r18`: the wake on a notice and on an open, a loss's item, reads
//! and listens on group 1, a read that just fits.

use super::*;

/// N7 (`main-wake.1`): a wake only once the main thread has taken.
#[test]
fn n_wake_once_the_main_thread_has_taken_since_the_last() {
    // An open holds both groups, applied at 0, in its step:
    // its kind 10 wakes the main thread.
    let mut t = T::cluster();
    assert!(t.out.wake, "the open's item wakes the main thread");
    t.tick(1);
    assert!(!t.out.wake, "no wake again before a take");
    assert_eq!(items(&t.take(1 << 16)).iter().map(|i| i.0).collect::<Vec<_>>(), [10]);
    assert_eq!(t.take(1 << 16), [], "nothing new");
    t.tick(2);
    assert!(!t.out.wake, "no item, no wake");
    assert_eq!(t.open("other"), 2);
    assert!(t.out.wake, "a take came since the last wake");
    t.done();
}

/// N7 (`main-wake.1`): an open ready at a wake stays owed to the take,
/// though a commit comes before its apply in between: group 1's leader
/// appends and commits its own entry, and the durable mark has not come.
#[test]
fn n_wake_an_open_ready_at_a_wake_answers_at_the_take_though_a_commit_comes_first() {
    let mut t = T::cluster();
    assert!(t.out.wake, "the open's item wakes the main thread");
    let key = T::key(1);
    t.heartbeat(key, 1, 1);
    let (from, me) = (t.peers.id(1), t.peers.me_id());
    t.by_peer(1, &peers::append(key, (from, me, 1), (0, 0), 1, Kind::Entries, None, &[(1, None)]));
    assert_eq!(t.view(key).commit, 1, "committed, its apply waiting for the durable mark");
    let kinds: Vec<u8> = items(&t.take(1 << 16)).iter().map(|i| i.0).collect();
    assert!(kinds.contains(&10), "the take the wake owes gives the open: {kinds:?}");
    t.done();
}

/// One notice a row (spec/SURFACE.md 5.15): a window whose rows were all
/// made and removed hands up no notice, so it owes the main thread nothing
/// and Node wakes it for nothing (`main-wake.1`); a row made and removed
/// beside one that stays wakes it for the one that stays.
#[test]
fn n_wake_a_window_of_rows_made_and_removed_wakes_nothing() {
    let mut t = applied();
    t.take(1 << 16);
    // A row made and removed in one batch.
    assert_eq!(t.send(1, &[W { row: "s", ..w(1, 0, 2) }, W { row: "s", remove: true, ..w(2, 0, 3) }]), []);
    t.commits(0);
    assert!(!t.out.wake, "a window of a row made and removed wakes nothing");
    assert_eq!(items(&t.take(1 << 16)), [], "and its take gives nothing");
    // The same, beside a write to the row that stays: one notice, its wake.
    let (made, gone) = (W { row: "s", ..w(3, 0, 4) }, W { row: "s", remove: true, ..w(4, 0, 5) });
    assert_eq!(t.send(1, &[made, gone, W { value: 2, ..w(5, 0, 6) }]), []);
    t.commits(0);
    assert!(t.out.wake, "the row that stays wakes the main thread");
    assert_eq!(items(&t.take(1 << 16)).iter().map(|i| i.0).collect::<Vec<_>>(), [7], "one notice item");
    t.done();
}

#[test]
fn n_wake_a_take_hands_its_items_in_order_and_whole() {
    let mut t = applied();
    let got = items(&t.take(1 << 16));
    let gained = |g: u16| [group_bytes(g), vec![1, 1]].concat();
    // One notice, with no bytes: nothing listens. Then the open's item:
    // its number, its id, the two runs, its one row, and that its rows
    // are in groups.
    // Flags 0, an update (SHAPES 5.1's change type 0), and row 0.
    let notice = [group_bytes(0), vec![0, 0], position(1)].concat();
    let runs = [&[2u8][..], &[0, 0, 0x80, 0x10, 0, 0, 0, 0, 0, 0], &[0, 8, 0x80, 0x10, 1, 0, 0, 0, 0, 0]].concat();
    let opened = [vec![1], id().to_vec(), runs, vec![1], vec![2]].concat();
    assert_eq!(got, [(3, gained(0)), (3, gained(1)), (7, notice.clone()), (10, opened.clone())]);
    // The same items, through a buffer that holds one at a time: each
    // but the last with kind 13's five bytes after it, so a take ends
    // with kind 13 when items remain, and a take without it left nothing
    // behind (SHAPES 10.3, kind 13).
    let mut t = applied();
    let lens: Vec<usize> = got.iter().map(|i| i.1.len() + 5).collect();
    let last = got.len() - 1;
    for (n, item) in got.iter().enumerate() {
        if n < last {
            let one = t.take(lens[n] + 5);
            assert_eq!(items(&one), [item.clone(), (13, vec![])]);
        } else {
            let one = t.take(lens[n]);
            assert_eq!(items(&one), core::slice::from_ref(item));
        }
    }
    assert_eq!(t.take(64), []);
    // Two items with room for both but not kind 13 after the second:
    // the take keeps room for kind 13 and stops after one, so kind 13
    // never comes alone.
    let mut t = applied();
    let one = t.take(lens[0] + lens[1] + 4);
    assert_eq!(items(&one), [got[0].clone(), (13, vec![])]);
    // The rest, with room for every item: no kind 13.
    let rest = t.take(1 << 16);
    assert_eq!(items(&rest), got[1..]);
    assert_eq!(t.take(64), []);
    // A buffer that cannot hold the next item, though empty, is the
    // caller's fault, after its record.
    let mut t = applied();
    let mut small = [0u8; 8];
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Take(&mut small)), &mut t.tape, &mut t.out)
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: 8 })));
    // So is one that holds the first item whole but not kind 13 after
    // it, when items remain: kind 13 alone would say "more" for ever.
    let mut t = applied();
    let mut tight = vec![0u8; lens[0] + 4];
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Take(&mut tight)), &mut t.tape, &mut t.out)
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    let room = u64::try_from(lens[0] + 4).unwrap();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: r }) if *r == room));
    t.done();
}

/// Takes into `room` bytes until a take ends without kind 13 (SHAPES
/// 10.7): each take's items, kind 13 left out. Each take fills at most
/// `room`, and kind 13 comes only at a take's end.
fn turn(t: &mut T, room: usize) -> Vec<Vec<(u8, Vec<u8>)>> {
    let mut takes = Vec::new();
    loop {
        let got = t.take(room);
        assert!(got.len() <= room);
        let mut got = items(&got);
        let more = got.last().is_some_and(|i| i.0 == 13);
        if more {
            got.pop();
        }
        assert!(got.iter().all(|i| i.0 != 13), "kind 13 only at a take's end");
        takes.push(got);
        if !more {
            return takes;
        }
        assert!(takes.len() < 1_000, "a turn that never ends");
    }
}

/// Where each entry of a kind 7 or kind 8 item's body ends, counted after
/// its group, read on their own from SHAPES 10.3 and 10.6: a notice is its
/// flags, its row, its version, its bytes when `listened` and flag bits 3
/// and 5 are clear, and with bit 2 the row before or 0; a kind 8 row is
/// its number, then 1, a version and bytes, or 0.
fn entry_ends(kind: u8, listened: bool, body: &[u8]) -> Vec<usize> {
    let entries = &body[18..];
    let mut r = wire::Reader::new(entries);
    let mut ends = Vec::new();
    while !r.is_done() {
        if kind == 7 {
            let flags = r.u8().unwrap();
            r.varint().unwrap();
            r.position().unwrap();
            if listened && flags & (Notice::SAME | Notice::GONE) == 0 {
                r.skip_value().unwrap();
            }
            if flags & Notice::BEFORE != 0 {
                if r.rest()[0] == 0 {
                    r.u8().unwrap();
                } else {
                    r.skip_value().unwrap();
                }
            }
        } else {
            r.varint().unwrap();
            if r.u8().unwrap() == 1 {
                r.position().unwrap();
                r.skip_value().unwrap();
            }
        }
        ends.push(entries.len() - r.rest().len());
    }
    ends
}

/// Each take of `takes` gives one item of `kind` for group 0, a part of
/// `whole`, the only item there is, whose entries end at `ends`: the most
/// whole entries that fit `room` with kind 13's 5 bytes after them, or the
/// rest whole once it fits (spec/SHELL.md 2.8).
fn greedy_parts(takes: &[Vec<(u8, Vec<u8>)>], kind: u8, whole: &[u8], ends: &[usize], room: usize) {
    let (g0, entries) = whole.split_at(18);
    assert_eq!(g0, group_bytes(0));
    let mut want = Vec::new();
    let mut at = 0;
    while at < entries.len() {
        let to = if 5 + 18 + entries.len() - at <= room {
            entries.len()
        } else {
            *ends.iter().filter(|&&e| e > at && 5 + 18 + e - at + 5 <= room).max().expect("a first entry that fits")
        };
        want.push(vec![(kind, [g0, &entries[at..to]].concat())]);
        at = to;
    }
    assert_eq!(takes, want, "room {room}");
}

/// Rows `a` to `l` of group 0's partition.
const ROWS: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];

/// 24 rows of group 0's partition, `r` not among them, for 24 notices (one
/// a row a take, spec/SURFACE.md 5.15).
const ROWS24: [&str; 24] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "s", "t", "u", "v", "w", "x",
    "y",
];

/// A cluster that has taken `applied()`'s items, then listens from the
/// next take, and has taken that.
fn listening() -> T {
    let mut t = applied();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.take(1 << 16);
    t
}

/// The first part of a resource's notices (2.8, "A resource's notices told
/// in parts"): a take whose first item, a group's kind 7, does not fit
/// gives an item of the same kind and group with the most whole notices
/// that fit with kind 13 after them, then kind 13; the rest is the next
/// item, cut again while it does not fit. Joined, the parts are the item
/// a take with room gives. Here 24 records on 24 rows, while something
/// listens, so the notices carry their bytes and their bytes before (the
/// byte 0: each row is made in the take), and differ in length. Red before
/// the cut: the first take panicked.
#[test]
fn n_wake_a_group_s_notices_past_the_room_are_told_in_parts() {
    let make = || {
        let mut t = listening();
        let ws: Vec<W> = (1..=24u64)
            .map(|k| W {
                row: ROWS24[usize::try_from(k - 1).unwrap()],
                value: i32::try_from(k * k * 997).unwrap(),
                ..w(k, 0, k + 1)
            })
            .collect();
        assert_eq!(t.send(1, &ws), []);
        t.commit_all();
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [7]);
    let whole = &whole[0].1;
    let ends = entry_ends(7, true, whole);
    assert_eq!((ends.len(), ends.last().copied()), (24, Some(whole.len() - 18)), "24 notices, read to the end");
    for (room, least) in [(64, 6), (100, 3), (151, 2)] {
        let mut t = make();
        let takes = turn(&mut t, room);
        assert!(takes.len() >= least, "room {room}: cut in {} takes", takes.len());
        greedy_parts(&takes, 7, whole, &ends, room);
        assert_eq!(t.take(64), [], "nothing left");
    }
    // A room that holds it whole: one take, as before.
    let mut t = make();
    assert_eq!(turn(&mut t, whole.len() + 5), [vec![(7, whole.clone())]]);
}

/// A kind 8 item is told in parts as kind 7's: each part the group and
/// whole rows, each row once, in row number order across the parts. Here
/// listening goes off and on between two takes, and twelve rows written
/// before are written again. Red before the cut: the first take panicked.
#[test]
fn n_wake_a_kind_8_item_past_the_room_is_told_in_parts() {
    let make = || {
        let mut t = listening();
        let first: Vec<W> =
            (1..=12u64).map(|k| W { row: ROWS[usize::try_from(k - 1).unwrap()], ..w(k, 0, k + 1) }).collect();
        assert_eq!(t.send(1, &first), []);
        t.commit_all();
        t.take(1 << 16);
        t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: false, fields: &[0] }));
        t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
        let again: Vec<W> = (13..=24u64)
            .map(|k| W { row: ROWS[usize::try_from(k - 13).unwrap()], value: 7, ..w(k, 0, k + 1) })
            .collect();
        assert_eq!(t.send(1, &again), []);
        t.commit_all();
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [8]);
    let whole = &whole[0].1;
    let ends = entry_ends(8, true, whole);
    assert_eq!((ends.len(), ends.last().copied()), (12, Some(whole.len() - 18)), "12 rows, read to the end");
    for (room, least) in [(48, 4), (90, 2)] {
        let mut t = make();
        let takes = turn(&mut t, room);
        assert!(takes.len() >= least, "room {room}: cut in {} takes", takes.len());
        greedy_parts(&takes, 8, whole, &ends, room);
    }
}

/// A part takes the take's first item only: an item that fits a take on
/// its own still goes whole into the next take, and items after a part
/// come after it. A notice that does not fit with the item's head, its
/// group and kind 13 after it stays the caller's fault, after its record;
/// so does a first item of another kind, as before.
#[test]
fn n_wake_only_a_first_item_is_cut_and_one_notice_too_big_is_the_caller_s_fault() {
    // Group 1's loss (kind 3), group 0's 24 notices, then group 1's one:
    // the first take gives the loss alone, as group 0's notices do not
    // fit after it, and they are cut only once they come first; group 1's
    // item, which fits, comes whole after their last part.
    let make = || {
        let mut t = listening();
        let ws: Vec<W> =
            (1..=24u64).map(|k| W { row: ROWS24[usize::try_from(k - 1).unwrap()], ..w(k, 0, k + 1) }).collect();
        assert_eq!(t.send(1, &ws), []);
        t.commit_all();
        assert_eq!(t.send(1, &[w(25, 1, 1)]), []);
        t.commit_all();
        assert_eq!(t.lose(1), []);
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [3, 7, 7]);
    let room = whole[0].1.len() + 5 + whole[2].1.len() + 5 + 5;
    assert!(whole[1].1.len() + 5 > room, "group 0's notices do not fit whole");
    let mut t = make();
    let takes = turn(&mut t, room);
    assert_eq!(takes[0], [whole[0].clone()], "the loss alone: the notices after it wait, whole");
    let flat: Vec<(u8, Vec<u8>)> = takes[1..].concat();
    assert_eq!(flat.last(), Some(&whole[2]), "group 1's item whole, after group 0's last part");
    // Group 0's parts: each the group and whole notices, joined as they
    // were.
    let ends = entry_ends(7, true, &whole[1].1);
    let g0 = group_bytes(0);
    let mut joined = g0.clone();
    for (k, body) in &flat[..flat.len() - 1] {
        assert!(*k == 7 && body.starts_with(&g0) && body.len() > 18);
        joined.extend_from_slice(&body[18..]);
        assert!(ends.contains(&(joined.len() - 18)), "a part ends at a notice's end");
    }
    assert!(flat.len() > 2);
    assert_eq!(joined, whole[1].1);
    // One notice of a row of 300 bytes, with its bytes before, into a
    // room of 200: the caller's fault, after its record.
    let mut t = listening();
    assert_eq!(t.send(1, &[W { bytes: true, pad: 300, ..w(1, 0, 2) }]), []);
    t.commit_all();
    let mut buf = vec![0; 200];
    let (said, _) = fault(&mut t, NodeIn::Line(LineCall::Take(&mut buf)));
    assert!(said.contains("caller's fault") && said.contains("its first entry"), "{said}");
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: 200 })), "{events:?}");
}

/// A read's operands: a count, then each key as a row-key list.
fn keys(list: &[&str]) -> Vec<u8> {
    let mut b = vec![u8::try_from(list.len()).unwrap()];
    for p in list {
        wire::change::put_steps(&mut b, &[Step::Text(p), Step::Text("r")]);
    }
    b
}

impl T {
    /// Call 6 on resource 1, in `form`, into 256 bytes: what it filled.
    pub(super) fn read(&mut self, form: u8, operands: &[u8]) -> Vec<u8> {
        let mut buf = vec![0; 256];
        self.step(NodeIn::Line(LineCall::Read { resource: 1, form, operands, buf: &mut buf }));
        buf.truncate(usize::try_from(self.out.line).unwrap());
        buf
    }
}

#[test]
fn n_wake_reads_are_as_of_the_last_take_and_a_listen_brings_bytes() {
    let mut t = applied();
    let (p, q) = (part(0), part(1));
    // Before a take, the row was not there yet.
    assert_eq!(t.read(1, &keys(&[&p, &q])), [0, 0]);
    t.take(1 << 16);
    let mut value = Vec::new();
    put_value(&mut value, &Value::Int(1));
    let row = [vec![1, 0], position(1), value.clone()].concat();
    assert_eq!(t.read(1, &keys(&[&p, &q])), [row, vec![0]].concat());
    // By number: row 0 is that row; row 7 names no place.
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&p), Step::Text("r")]);
    assert_eq!(t.read(2, &[2, 0, 7]), [key, vec![1], position(1), value.clone(), vec![0]].concat());
    // A read that does not fit fills nothing.
    let mut tiny = [0u8; 2];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 1, operands: &keys(&[&p]), buf: &mut tiny }));
    assert_eq!(t.out.line, 0);
    // A listen: the next take switches, so the write after it carries its
    // bytes.
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    assert_eq!(t.out.line, 0);
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }]), []);
    t.commits(0);
    let mut two = Vec::new();
    put_value(&mut two, &Value::Int(2));
    // The row's first notice in the take has bit 2, and after its bytes
    // the row as the last take left it (SHAPES 10.6 field 5).
    let notice = [group_bytes(0), vec![Notice::BEFORE, 0], position(2), two, value].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notice)]);
    t.done();
}

/// S6's kernel half (crates/kernel/DESIGN.md 6): while something listens,
/// a row's notice in a take, one a row (spec/SURFACE.md 5.15), has bit 2
/// and, after its bytes, the row as the last take left it, or the byte 0
/// for a row made in the take; it comes at its first record's place, with
/// its last record's version and bytes. A take after listening went off
/// and came back gives one kind 8 item in place of the group's notices:
/// each row they named, once, in row number order, with the version and
/// bytes of the last take, or 0 for no row (SHAPES 10.3, 10.6). The take
/// after it gives notices again.
#[test]
fn n_wake_a_row_s_first_notice_brings_its_bytes_before_and_listening_off_and_on_reads_again() {
    let mut t = applied();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    assert!(items(&t.take(1 << 16)).iter().all(|i| i.0 != 8), "nothing changed in the window: no kind 8");
    let int = |n: i32| {
        let mut b = Vec::new();
        put_value(&mut b, &Value::Int(n));
        b
    };
    let g0 = group_bytes(0);
    // Row 0 is there as of the last take; row "s", row 1, is made.
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }, W { row: "s", value: 3, ..w(2, 0, 3) }]), []);
    t.commit_all();
    assert_eq!(t.send(1, &[W { value: 4, ..w(3, 0, 4) }]), []);
    t.commit_all();
    let b = Notice::BEFORE;
    let notices = [&g0[..], &[b, 0], &position(4), &int(4), &int(1), &[b, 1], &position(3), &int(3), &[0]].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notices)]);
    // Off and on again between two takes: some of the window's records
    // may have been applied while nothing listened.
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: false, fields: &[0] }));
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    let made = W { row: "t", value: 7, ..w(4, 0, 5) };
    assert_eq!(t.send(1, &[made, W { row: "s", value: 6, ..w(5, 0, 6) }, W { value: 5, ..w(6, 0, 7) }]), []);
    t.commit_all();
    let again = [&g0[..], &[0, 1], &position(4), &int(4), &[1, 1], &position(3), &int(3), &[2, 0]].concat();
    assert_eq!(items(&t.take(1 << 16)), [(8, again)], "rows 0 to 2, each once, as the last take left them");
    assert_eq!(t.send(1, &[W { value: 8, ..w(7, 0, 8) }]), []);
    t.commit_all();
    let notice = [&g0[..], &[b, 0], &position(8), &int(8), &int(5)].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notice)], "notices again, from the rows as the kind 8 take left them");
    t.done();
}

/// A pass's operands (call 6, form 3): the cursor, then 1 and the
/// partition `p` as a row-key list of one step.
fn pass(cursor: u64, p: &str) -> Vec<u8> {
    let mut b = Vec::new();
    wire::num::put_varint(&mut b, cursor);
    b.push(1);
    wire::change::put_steps(&mut b, &[Step::Text(p)]);
    b
}

/// Row `row` of partition `p`'s key, as a row-key list.
fn row_key(p: &str, row: &str) -> Vec<u8> {
    let mut b = Vec::new();
    wire::change::put_steps(&mut b, &[Step::Text(p), Step::Text(row)]);
    b
}

/// The partitions of group 0's half, in letter order.
fn parts_0() -> Vec<String> {
    (b'a'..=b'z').map(|c| String::from(char::from(c))).filter(|p| wire::slot::part_group(p.as_bytes()) == 0).collect()
}

impl T {
    /// Commits and applies each batch the last step proposed, as this
    /// copy leads each group.
    fn commit_all(&mut self) {
        self.apply_all(&self.proposed());
    }

    /// Commits and applies `batches`, each a group's, as this copy leads
    /// each group: every entry of its group up to them.
    fn apply_all(&mut self, batches: &[(u16, Vec<u8>)]) {
        let mut groups: Vec<u16> = batches.iter().map(|b| b.0).collect();
        groups.dedup();
        for g in groups {
            self.ack(T::key(g));
        }
    }

    /// Call 6 on resource 1, in form 3, into `room` bytes: what it filled.
    fn pass_in(&mut self, operands: &[u8], room: usize) -> Vec<u8> {
        let mut buf = vec![0; room];
        self.step(NodeIn::Line(LineCall::Read { resource: 1, form: 3, operands, buf: &mut buf }));
        buf.truncate(usize::try_from(self.out.line).unwrap());
        buf
    }
}

/// Call 6's form 3 over one partition (server/derive/DESIGN.md 1.2): the
/// partition's rows alone, each 1, its key, then as form 1 gives it, from
/// its group, in the order places were given, as of the last take; then 0
/// and the place to go on from, 0 once done. A room gives as many whole
/// rows as fit with the longest end, 6 bytes; a room that holds not even
/// the first fills nothing.
#[test]
fn n_wake_a_pass_gives_one_partition_s_rows_and_where_to_go_on() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let halves = parts_0();
    let (p, q, none, z) = (halves[0].clone(), halves[1].clone(), halves[2].clone(), part(1));
    // Each write on a stream of its own, so none waits on another.
    let at = |part: &str, row: &'static str, ask: u64| W { part: part.into(), row, stream: 5 + ask, ..w(ask, 0, 1) };
    let asks = [at(&p, "a", 0), at(&q, "r", 1), at(&p, "b", 2), at(&z, "r", 3), at(&p, "c", 4)];
    assert_eq!(t.send(1, &asks), []);
    t.commit_all();
    // Before a take, no row was there yet.
    assert_eq!(t.read(3, &pass(0, &p)), [0, 0]);
    t.take(1 << 16);
    // Each row as form 1 reads it by key, after a 1 and its key.
    let by_key = |t: &mut T, part: &str, row: &str| {
        let got = t.read(1, &[vec![1], row_key(part, row)].concat());
        assert_eq!(got[0], 1, "{part}/{row} is there");
        [vec![1], row_key(part, row), got[1..].to_vec()].concat()
    };
    let rows: Vec<Vec<u8>> = ["a", "b", "c"].iter().map(|r| by_key(&mut t, &p, r)).collect();
    let z_row = by_key(&mut t, &z, "r");
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), vec![0, 0]].concat());
    // A partition of group 1's half is read from group 1.
    assert_eq!(t.read(3, &pass(0, &z)), [z_row, vec![0, 0]].concat());
    // A partition with no row, and a cursor past every place, or past a
    // `u32`, end the pass at once.
    assert_eq!(t.read(3, &pass(0, &none)), [0, 0]);
    assert_eq!(t.read(3, &pass(1000, &p)), [0, 0]);
    assert_eq!(t.read(3, &pass(1 << 40, &p)), [0, 0]);
    // A room that holds one row and the longest end: each pass gives one
    // row, then the place of the next row of the partition, past `q`'s;
    // the last gives 0. Places count from 0 in the order given: a, q, b, c.
    let len = rows[0].len();
    assert!(rows.iter().all(|r| r.len() == len));
    let mut cursor = 0;
    for (n, (row, next)) in rows.iter().zip([2u8, 3, 0]).enumerate() {
        let got = t.pass_in(&pass(cursor, &p), len + 6);
        assert_eq!(got, [row.clone(), vec![0, next]].concat(), "pass {n}");
        cursor = u64::from(next);
    }
    // A room a byte short of the first row and the longest end fills
    // nothing, though the row alone would fit.
    assert_eq!(t.pass_in(&pass(0, &p), len + 5), []);
    // As of the last take: a row written, committed and applied since is
    // not in the pass until the next take.
    assert_eq!(t.send(1, &[at(&p, "d", 5)]), []);
    t.commit_all();
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), vec![0, 0]].concat());
    t.take(1 << 16);
    let d = by_key(&mut t, &p, "d");
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), d, vec![0, 0]].concat());
    t.done();
}

/// Call 6's form 3 over the whole resource and form 4 (SHAPES 10.1; the
/// kernel's DESIGN 6): every row there as of the last take, group 0's
/// places in the order given, then group 1's, each as a pass over one
/// partition gives it; a cursor names a place by its index in its group's
/// order, plus 2^32 for group 1, and one of group 2 or past ends the pass
/// at once. The count is the rows there as of the last take, both groups'.
#[test]
fn n_wake_a_pass_over_the_whole_resource_and_a_count() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let halves = parts_0();
    let (p, q, z) = (halves[0].clone(), halves[1].clone(), part(1));
    let at = |part: &str, row: &'static str, ask: u64| W { part: part.into(), row, stream: 5 + ask, ..w(ask, 0, 1) };
    let asks = [at(&p, "a", 0), at(&q, "r", 1), at(&p, "b", 2), at(&z, "r", 3)];
    assert_eq!(t.send(1, &asks), []);
    t.commit_all();
    let count = |t: &mut T| wire::Reader::new(&t.read(4, &[])).varint().unwrap();
    let whole = |cursor: u64| {
        let mut b = Vec::new();
        wire::num::put_varint(&mut b, cursor);
        b.push(0);
        b
    };
    // Before a take, no row was there yet.
    assert_eq!((t.read(3, &whole(0)), count(&mut t)), (vec![0, 0], 0));
    t.take(1 << 16);
    assert_eq!(count(&mut t), 4);
    let by_key = |t: &mut T, part: &str, row: &str| {
        let got = t.read(1, &[vec![1], row_key(part, row)].concat());
        assert_eq!(got[0], 1, "{part}/{row} is there");
        [vec![1], row_key(part, row), got[1..].to_vec()].concat()
    };
    // Group 0's places in the order given, a, q's r, b; then group 1's.
    let rows = [by_key(&mut t, &p, "a"), by_key(&mut t, &q, "r"), by_key(&mut t, &p, "b"), by_key(&mut t, &z, "r")];
    assert_eq!(t.read(3, &whole(0)), [rows.concat(), vec![0, 0]].concat());
    // A room that holds one row and the longest end: each pass gives one
    // row, then its cursor; group 1's first place is 2^32.
    let room = rows.iter().map(Vec::len).max().unwrap() + 6;
    let mut cursor = 0;
    for (n, (row, next)) in rows.iter().zip([1, 2, 1 << 32, 0]).enumerate() {
        let got = t.pass_in(&whole(cursor), room);
        let mut end = vec![0];
        wire::num::put_varint(&mut end, next);
        assert_eq!(got, [row.clone(), end].concat(), "pass {n}");
        cursor = next;
    }
    // A place past its group's places goes on at the next group's first;
    // a group past the resource's ends the pass at once.
    assert_eq!(t.read(3, &whole(1000)), [rows[3].clone(), vec![0, 0]].concat());
    assert_eq!(t.read(3, &whole((1 << 32) + 1)), [0, 0]);
    assert_eq!(t.read(3, &whole(2 << 32)), [0, 0]);
    // A room that holds not even the first row fills nothing.
    assert_eq!(t.pass_in(&whole(0), rows[0].len() + 5), []);
    // As of the last take: a row made since counts from the next take.
    assert_eq!(t.send(1, &[at(&q, "s", 4)]), []);
    t.commit_all();
    assert_eq!(count(&mut t), 4);
    t.take(1 << 16);
    assert_eq!(count(&mut t), 5);
    // A row the open window holds changed reads as the last take left it,
    // in a pass over the whole resource as by key: its saved copy, with
    // its version and bytes, until the next take.
    let s = by_key(&mut t, &q, "s");
    let whole_pass = |t: &mut T| t.read(3, &whole(0));
    let before = [rows[0].clone(), rows[1].clone(), rows[2].clone(), s, rows[3].clone(), vec![0, 0]].concat();
    assert_eq!(whole_pass(&mut t), before);
    assert_eq!(t.send(1, &[W { value: 9, ..at(&p, "a", 5) }]), []);
    t.commit_all();
    assert_eq!(whole_pass(&mut t), before, "row a was changed since the take, and reads as then");
    assert_eq!(count(&mut t), 5);
    t.take(1 << 16);
    let after = whole_pass(&mut t);
    assert_eq!(after.len(), before.len());
    assert_ne!(after, before, "the next take shows row a changed");
    assert_eq!(after[after.len() - 2..], [0, 0]);
    t.done();
}

/// Call 6's form 5 (server/derive/DESIGN.md 2.4): each stream of one name
/// part with an applied mark, group 0's then group 1's, as its output slot,
/// the stream and the mark; committed marks only (`srchi-marks.14`), as
/// they stand at the call, with no take since. Another name part's
/// streams, and a plain stream with the name part's bits, are not read.
#[test]
fn n_wake_a_marks_read_gives_a_name_part_s_streams_as_they_stand() {
    const H: u64 = 0x2a;
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    // A deriver's numbers are q * 256 + w (server/derive/DESIGN.md 2.4):
    // record 1's first write, and record 1's bare mark, w = 255.
    let first = |ask: u64, number: u64| W { before: 0, ..w(ask, 0, number) };
    let asks = [
        W { marked: true, stream: H << 12 | 3, ..first(0, 256) },
        W { mark: true, slot: 4095, check: None, resource: id(), stream: H << 12 | 9, ..first(1, 511) },
        W { marked: true, stream: (H + 1) << 12 | 3, ..first(2, 256) },
        W { stream: H << 12 | 4, ..w(3, 0, 1) },
    ];
    assert_eq!(t.send(1, &asks), []);
    let name = H.to_le_bytes();
    let batches = t.proposed();
    assert_eq!(t.read(5, &name), [], "nothing committed yet");
    t.apply_all(&batches);
    let mut want = Vec::new();
    wire::num::put_u16(&mut want, wire::slot::slot_of(part(0).as_bytes(), 4095));
    wire::num::put_u64(&mut want, 1 << 63 | H << 12 | 3);
    wire::num::put_varint(&mut want, 256);
    wire::num::put_u16(&mut want, 4095);
    wire::num::put_u64(&mut want, 1 << 63 | H << 12 | 9);
    wire::num::put_varint(&mut want, 511);
    assert_eq!(t.read(5, &name), want);
    // A room too small for them fills nothing (server/derive/DESIGN.md 7.2
    // item 7: the same as a name part with none).
    let mut small = vec![0; want.len() - 1];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 5, operands: &name, buf: &mut small }));
    assert_eq!(t.out.line, 0);
    t.done();
}

/// DESIGN 2.2, "The key index's hash, keyed": each group Node makes
/// hashes its key index by its own key, made from the life's key (`index_key`), the
/// resource's id and the group's number; another life's key makes others.
#[test]
fn each_group_node_makes_hashes_by_a_key_from_the_lifes_key() {
    let life = kernel::index::Key::new([0x5e; 16]);
    let mut t = T::made(&NodeOpts { index_key: life, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    for g in 0..2 {
        let (group, _) = t.node.group(1, g).unwrap();
        assert_eq!(group.opts().key, life.group(&id(), g), "group {g}");
        assert_ne!(group.opts().key, OPTS.index_key.group(&id(), g), "group {g} under another life's key");
    }
}

#[test]
fn n_wake_an_open_gives_one_number_a_name_and_a_close_forgets_it() {
    let mut t = T::cluster();
    assert_eq!(t.open(NAME), 1, "the same name, the same number");
    assert_eq!(t.open("other"), 2);
    assert_eq!((t.node.resource(NAME, 0), t.node.resource("none", 0)), (Some(1), None));
    let (g, _) = t.node.group(1, 1).unwrap();
    assert_eq!((g.opts().resource, g.opts().slots, g.opts().held), (id(), 4096, (2048, 2048)));
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert!(t.node.resource(NAME, 0).is_none() && t.node.group(1, 0).is_none());
    assert_eq!(t.open(NAME), 3, "a number is never used again");
    // A close of a resource not open and a listen to one are the
    // caller's faults; the rows after this one hold the rest.
    for bad in [
        NodeIn::Line(LineCall::Close { resource: 1 }),
        NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }),
    ] {
        let r = catch_unwind(AssertUnwindSafe(|| t.node.step(bad, &mut t.tape, &mut t.out)));
        assert!(r.is_err());
    }
    t.done();
}

/// N-wake's caller's faults (finding S6): a read of a resource not open, a
/// read whose operands do not read, a read of no form from 1 to 5, a pass
/// over a partition of more than one step, and a marks read of a name part
/// past 51 bits. Each panics after its record, the input whole as the
/// step's one event. A read whose operands or form the tape's reader
/// refuses leaves a tape that does not read: the line checks each call
/// with that reader before the step, so only a caller past the line meets
/// it (spec/RECORDER.md 2.1).
#[test]
fn n_wake_the_caller_s_faults_panic_after_their_record() {
    let (p, q) = (part(0), part(1));
    let mut pass = vec![0, 1];
    wire::change::put_steps(&mut pass, &[Step::Text(&p), Step::Text("r")]);
    let mark = (1u64 << 51).to_le_bytes().to_vec();
    // The resource, the form, the operands, what the panic says, and
    // whether the tape still reads.
    let reads: [(u64, u8, Vec<u8>, &str, bool); 9] = [
        (9, 1, keys(&[&p]), "a read of a resource not open", true),
        (9, 2, vec![1, 0], "a read of a resource not open", true),
        (1, 1, vec![1], "operands that do not read", false),
        (1, 1, [keys(&[&p, &q]), vec![0]].concat(), "operands that do not read", false),
        (1, 2, vec![2, 0], "operands that do not read", false),
        (1, 6, vec![0], "a read in form 6", false),
        (1, 0, vec![0], "a read in form 0", false),
        (1, 3, pass, "a pass over a partition of 2 steps", true),
        (1, 5, mark, "past 51 bits", false),
    ];
    for (resource, form, operands, says, reads) in reads {
        let mut t = applied();
        let mut buf = vec![0; 256];
        let call = LineCall::Read { resource, form, operands: &operands, buf: &mut buf };
        let (said, grew) = fault(&mut t, NodeIn::Line(call));
        assert!(said.contains(says), "form {form}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::Read { resource, room: 256, form, operands: &operands });
        assert_eq!(grew, want, "form {form}: the step's one event is the read, whole");
        assert_eq!(tape::read(&t.tape.buf).is_ok(), reads, "form {form}");
    }
}

#[cfg(feature = "switch")]
#[test]
fn n7_main_wake_1_off_bites() {
    bites("main-wake.1", "nodes::wake::n_wake_once_the_main_thread_has_taken_since_the_last");
}

#[test]
fn r09_a_loss_queues_its_kind_3_item_with_the_term_it_led_in() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.take(1 << 16);
    // The loss comes in term 2; its item names term 1.
    t.lose(0);
    assert!(t.out.wake);
    assert_eq!(items(&t.take(1 << 16)), [(3, [group_bytes(0), vec![0, 1]].concat())]);
    t.done();
}

/// Both groups led in term 1, a write applied in each.
fn both() -> T {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1), W { stream: 6, ..w(1, 1, 1) }]), []);
    let batches = t.proposed();
    assert_eq!(batches.iter().map(|b| b.0).collect::<Vec<_>>(), [0, 1]);
    t.apply_all(&batches);
    t
}

#[test]
fn r10_a_row_of_group_1_counts_and_reads_by_key_and_by_number() {
    let mut t = both();
    let got = items(&t.take(1 << 16));
    let opened = got.iter().find(|i| i.0 == 10).expect("a kind 10 item");
    assert_eq!(*opened.1.last().unwrap(), 2, "the open's item counts both rows");
    let one = t.read(1, &keys(&[&part(1)]));
    assert_eq!(one.first(), Some(&1), "group 1's row by key");
    let row = wire::Reader::new(&one[1..]).varint().unwrap();
    let mut ops = vec![1u8];
    wire::num::put_varint(&mut ops, row);
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&part(1)), Step::Text("r")]);
    let mut value = Vec::new();
    put_value(&mut value, &Value::Int(1));
    assert_eq!(t.read(2, &ops), [key, vec![1], position(1), value].concat(), "group 1's row by number");
    t.done();
}

#[test]
fn r11_a_read_that_just_fits_fills_its_buffer() {
    let mut t = applied();
    t.take(1 << 16);
    let ops = keys(&[&part(0)]);
    let full = t.read(1, &ops);
    assert!(full.len() > 1);
    let mut exact = vec![0u8; full.len()];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 1, operands: &ops, buf: &mut exact }));
    assert_eq!(t.out.line, u64::try_from(full.len()).unwrap());
    assert_eq!(exact, full);
    t.done();
}

#[test]
fn r13_a_resource_held_and_applied_alone_wakes_the_main_thread() {
    // The open holds both groups, applied at 0, in its step.
    let mut t = T::cluster();
    assert!(t.out.wake, "both groups held and applied");
    assert_eq!(items(&t.take(1 << 16)).iter().map(|i| i.0).collect::<Vec<_>>(), [10]);
    t.done();
}

#[test]
fn r18_a_listen_switches_both_groups() {
    let mut t = both();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, stream: 6, ..w(2, 1, 2) }]), []);
    t.commits(1);
    let mut two = Vec::new();
    put_value(&mut two, &Value::Int(2));
    let got = items(&t.take(1 << 16));
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].0, &got[0].1[..18]), (7, &group_bytes(1)[..]));
    let mut one = Vec::new();
    put_value(&mut one, &Value::Int(1));
    assert!(
        got[0].1.ends_with(&[two, one].concat()),
        "group 1's notice carries its bytes, then the row as the last take left it"
    );
    t.done();
}
