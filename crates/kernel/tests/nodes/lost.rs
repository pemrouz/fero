//! N-lost (spec/DISK.md 2.6): form 15 for a table open here says another
//! server start holds its folder. Its copies close before the mark of the
//! flush the look followed, so what waited is never answered `done`; its
//! clients are sent on; and the same step asks the store thread for it.

use kernel::opens::{StoreAsk, KEEP, WRITE};
use kernel::saves::Save;
use kernel::Group;
use wire::tape::Hand;

use super::subs::{reader, whole};
use super::*;

const B: &str = "10.0.0.2:4000";
const C: &str = "10.0.0.3:4000";

/// [`applied`], one more write to group 0 logged and not answered, and the
/// table then lost to the server at `holder`: what the loss sent.
pub(super) fn lost(holder: &str) -> (T, Vec<Sent>) {
    let mut t = applied();
    assert_eq!(t.send(1, &[w(1, 0, 2)]), []);
    t.take(1 << 16);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: holder }));
    let sent = t.sent();
    (t, sent)
}

/// Ask `ask` of link 1 sent on to the holder at `to`, after an early
/// ask's wait.
fn moved(ask: u64, to: &str) -> Sent {
    A { retry: Some(kernel::EARLY_MS), ..a(1, ask, MOVED) }.to(to).hints(NONE).sent()
}

/// The answer to the restore asked: rows of group 0, then hard states of
/// group 1 that say nothing, to the chain number it names.
fn restored(t: &mut T, bodies: Vec<RowBody>) {
    let (of, last) = (t.out.restores[0].named(), t.out.restores[0].last);
    let mut rows: Vec<Row> = (1..=last)
        .map(|chain| {
            let group = tape::Group { resource: id(), group: 1 };
            Row { chain, group, body: RowBody::Hard { term: 1, vote: 0, commit: 0 } }
        })
        .collect();
    for (row, body) in rows.iter_mut().zip(bodies) {
        row.group.group = 0;
        row.body = body;
    }
    t.step(NodeIn::Boot { group: of, first: 1, last, end: Ends::Last, rows: &rows });
}

/// Group 0's entries as this server start logged them.
fn logged(t: &T) -> Vec<RowBody> {
    let of = |r: &&Row| r.group.group == 0 && matches!(r.body, RowBody::Entry { .. });
    t.peers.journal.values().filter(of).map(|r| r.body.clone()).collect()
}

/// The `END`s in the last step's frames on `link`: each one's sub number,
/// its code and where it sends the client.
pub(super) fn ends(t: &T, link: u32) -> Vec<(u64, u8, Option<String>)> {
    let mut got = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|(l, _)| *l == link) {
        let read = frame::read(f, frame::CAP).unwrap();
        for m in read.messages().filter(|m| m.verb == END) {
            let e = wire::flow::end(m.flags, m.body).unwrap();
            got.push((e.sub, e.code, e.moved_to.map(String::from)));
        }
    }
    got
}

/// The last entry group 0 of `NAME` applied.
fn at(t: &T) -> u64 {
    t.node.group(1, 0).map(|(g, _): (&Group, _)| g.applied()).unwrap()
}

/// The write that waited is `unknown`, and the mark of its flush, which
/// comes next, answers nothing. The rows stay readable, and an ask is told
/// `moved` to the holder; a holder named later, or none, is told from then
/// on. The table beside it leads on.
#[test]
fn n_lost_a_lost_table_answers_nothing_more_and_sends_its_clients_on() {
    let (mut t, sent) = lost(B);
    // Group 0 closes first: group 1's leader goes from the hint next.
    assert_eq!(sent, [a(1, 1, UNKNOWN).hints([255, 2]).sent()]);
    assert!(t.out.wake, "the main thread hears it leads no more");
    t.durable();
    assert_eq!(t.sent(), []);
    assert_eq!(at(&t), 2, "its rows stay as they stood");
    assert_eq!(t.send(1, &[w(2, 0, 3), w(3, 1, 3)]), [moved(2, B), moved(3, B)]);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    assert_eq!(t.send(1, &[w(4, 0, 3)]), [a(1, 4, NO_LEADER).hints(NONE).sent()]);
    t.done();
}

/// DISK 2.6: a client that only reads the table is sent on too, since its
/// rows here stand still: each `SUB` its link holds of either group ends
/// `moved` to the holder, once, and so does one that comes while the table
/// is lost. With no holder known, or this server's own address, the ones
/// held wait and a new one ends `retry`; a holder named later sends them
/// all on. The app's own reader stays, and gets what comes once the table
/// is held again.
#[test]
fn n_lost_a_lost_table_s_readers_are_sent_to_its_holder() {
    let to = |sub: u64, to: &str| (sub, MOVED, Some(String::from(to)));
    let mut t = applied();
    t.client(3);
    t.frame(3, &framed(&[whole(1, 0), whole(2, 1)].concat(), 1));
    t.call3(&reader(1, &[]));
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: B }));
    assert_eq!(ends(&t, 3), [to(1, B), to(2, B)]);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    assert_eq!(ends(&t, 3), [], "one ended is told nothing more");
    t.frame(3, &framed(&whole(3, 0), 1));
    assert_eq!(ends(&t, 3), [to(3, C)]);
    assert!(items(&t.take(1 << 16)).iter().all(|i| i.0 != 11), "the app's own reader stays");
    t.done();
    for address in ["", MEMBERS[0].address] {
        let mut t = applied();
        t.client(3);
        t.frame(3, &framed(&whole(1, 0), 1));
        t.step(NodeIn::Hand(Hand::Holder { resource: 1, address }));
        assert_eq!(ends(&t, 3), [], "one held waits: {address:?}");
        t.frame(3, &framed(&whole(2, 0), 1));
        assert_eq!(ends(&t, 3), [(2, RETRY, None)], "{address:?}");
        t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: B }));
        assert_eq!(ends(&t, 3), [to(1, B)], "{address:?}");
        t.done();
    }
}

/// A reader of the log below the ring, of a lost table (spec/LOG.md pick
/// 5): one on a link ends `moved` too, and its feed goes. The app's own
/// keeps its feed, which names no read while the folder is another
/// server's, and goes on from its place once the folder is held again.
#[test]
fn n_lost_a_lost_table_s_log_is_not_read() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, s) = (part(0), slot(&part(0)));
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    let mut read = Vec::new();
    let (start, never) = (wire::flow::Start::Earliest, wire::flow::Until::Never);
    let from = wire::flow::At::Slots(&[][..]);
    wire::flow::put_log_read(&mut read, 5, &id(), 0, from, (&[], &[]), start, never).unwrap();
    t.frame(3, &framed(&read, 1));
    t.call3(&reader(1, &[(s, 0)]));
    let feeds = |t: &T| t.node.feeds().map(|f| (f.link, f.sub)).collect::<Vec<_>>();
    assert_eq!(feeds(&t), [(0, 1), (3, 5)]);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: B }));
    assert_eq!(ends(&t, 3), [(5, MOVED, Some(String::from(B)))]);
    assert_eq!(feeds(&t), [], "its log is another server's");
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: id() });
    assert_eq!(feeds(&t), [(0, 1)], "held again: the app's own reader goes on");
    t.done();
}

/// The open the app was given still stands: the step that loses the table
/// asks the store thread for it once, as a first open does, with no open of
/// its name; asks go to whoever `io` says holds it. Once `io` holds it, its
/// log comes back with what the other server committed: what was applied
/// here is not applied again, and the rest is.
#[test]
fn n_lost_a_lost_table_is_asked_for_and_comes_back_where_it_stood() {
    let (mut t, _) = lost(B);
    let ask = StoreAsk { resource: 1, form: WRITE, name: NAME.into(), id: id(), group: None };
    assert_eq!(t.stores, [ask], "one ask, in the step of the loss");
    t.stores.clear();
    assert_eq!(t.out.restores, [], "nothing is read before the folder is held");
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    assert_eq!((t.open(NAME), &t.stores[..]), (1, &[][..]), "a holder named later, or an open, asks nothing more");
    assert_eq!(t.send(1, &[w(5, 0, 3)]), [moved(5, C)]);
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: id() });
    assert_eq!(t.out.restores.len(), 1);
    // The other server committed the write that waited here, and one entry
    // of its own. Group 1 comes back to where it had applied too.
    let mut rows = logged(&t);
    rows.push(RowBody::Entry { index: 4, term: 2, batch: Vec::new() });
    rows.push(RowBody::Hard { term: 2, vote: 0, commit: 4 });
    restored(&mut t, rows);
    assert_eq!(at(&t), 4);
    assert_eq!(t.send(1, &[w(6, 0, 3)]), [a(1, 6, NO_LEADER).hints(NONE).sent()], "held again, no leader yet");
    t.gain(0, 3);
    assert_eq!(t.send(1, &[w(7, 0, 3)]), []);
    assert_eq!(t.commits(0).len(), 1);
    t.done();
}

/// A save under way as the table is lost ends there: its cut never saw what
/// the group applies once the table is held again.
#[test]
fn n_lost_a_save_under_way_ends_with_the_table() {
    let mut t = applied();
    let save = |t: &mut T, begins| {
        t.step(NodeIn::Save { group: tape::Group { resource: id(), group: 0 }, begins });
        t.out.save.take().expect("a save's step answers")
    };
    assert!(matches!(save(&mut t, true), Save::Head(_)));
    t.durable();
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: B }));
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: id() });
    let mut rows = logged(&t);
    rows.push(RowBody::Hard { term: 1, vote: 0, commit: 2 });
    restored(&mut t, rows);
    assert_eq!(at(&t), 2, "held again");
    assert_eq!(save(&mut t, false), Save::Gone);
}

/// The app hears of it as of an open that waits (kind 15): the loss and
/// each naming after it are one item, the table's number and the wall time
/// of the loss, whether a server holds the table or, with no address, it is
/// broken (spec/DISK.md 2.3, 2.10). Until `io` holds it, a restore of its id
/// is one of no table held here.
#[test]
fn n_lost_a_lost_table_that_waits_says_what_for() {
    let waits = |t: &mut T| -> Vec<Vec<u8>> {
        let took = t.take(1 << 16);
        items(&took).into_iter().filter(|i| i.0 == wire::line::item::WAITS).map(|i| i.1).collect()
    };
    let mut t = applied();
    t.tick(40);
    assert_eq!(t.node.held(&id()), Some(1));
    let mut said = vec![1];
    wire::num::put_varint(&mut said, 1_700_000_000_040);
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    assert_eq!((waits(&mut t), t.node.held(&id())), (vec![said.clone()], None), "the loss itself");
    t.tick(90);
    for address in [B, C, ""] {
        t.step(NodeIn::Hand(Hand::Holder { resource: 1, address }));
        assert!(t.out.wake, "{address:?}");
        assert_eq!(waits(&mut t), [&said[..]], "{address:?}");
    }
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: id() });
    assert_eq!(t.node.held(&id()), Some(1), "its restore is asked");
    t.done();
}

/// Lost again before its rows came back: nothing of the first try starts,
/// and it is asked for again.
#[test]
fn n_lost_a_table_lost_again_before_its_restore_ends_starts_no_copy() {
    let (mut t, _) = lost(B);
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: id() });
    let asked = t.out.restores.clone();
    t.stores.clear();
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    assert_eq!(t.stores.len(), 1);
    t.out.restores = asked;
    let rows = logged(&t);
    restored(&mut t, rows);
    assert_eq!(t.node.copies().count(), 0);
    assert_eq!(t.send(1, &[w(5, 0, 3)]), [moved(5, C)]);
    t.done();
}

/// A folder deleted and made anew holds less than was applied here, or is
/// another table's: no copy starts on it.
#[test]
fn n_lost_a_log_that_ends_below_what_was_applied_starts_no_copy() {
    let (mut t, _) = lost("");
    t.step(NodeIn::Store { resource: 1, form: KEEP, id: [9; 16] });
    assert_eq!(t.out.restores, [], "another table's folder");
    t.step(NodeIn::Store { resource: 1, form: WRITE, id: id() });
    restored(&mut t, Vec::new());
    assert_eq!((t.node.copies().count(), at(&t)), (0, 2));
    assert_eq!(t.send(1, &[w(5, 0, 3)]), [a(1, 5, NO_LEADER).hints(NONE).sent()]);
    t.done();
}
