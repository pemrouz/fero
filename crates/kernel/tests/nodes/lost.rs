//! N-lost (spec/DISK.md 2.6): form 15 for a table open here says another
//! server start holds its folder. Its copies close before the mark of the
//! flush the look followed, so what waited is never answered `done`; its
//! clients are sent on; and the same step asks the store thread for it.

use kernel::opens::{StoreAsk, KEEP, WRITE};
use kernel::Group;
use wire::tape::Hand;

use super::subs::whole;
use super::*;

const B: &str = "10.0.0.2:4000";
const C: &str = "10.0.0.3:4000";

/// [`applied`], one more write to group 0 logged and not answered, and the
/// table then lost to the server at `holder`: what the loss sent.
fn lost(holder: &str) -> (T, Vec<Sent>) {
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
    let last = t.out.restores[0].last;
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
    t.step(NodeIn::Boot { first: 1, last, end: true, rows: &rows });
}

/// Group 0's entries as this server start logged them.
fn logged(t: &T) -> Vec<RowBody> {
    let of = |r: &&Row| r.group.group == 0 && matches!(r.body, RowBody::Entry { .. });
    t.peers.journal.values().filter(of).map(|r| r.body.clone()).collect()
}

/// The last entry group 0 of `NAME` applied.
fn at(t: &T) -> u64 {
    t.node.group(1, 0).map(|(g, _): (&Group, _)| g.applied()).unwrap()
}

/// The write that waited is `unknown`, and the mark of its flush, which
/// comes next, answers nothing. The rows stay readable, and an ask is told
/// `moved` to the holder; a holder named later, or none, is told from then
/// on. A `SUB` ends `retry`. The table beside it leads on.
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
    t.client(3);
    t.frame(3, &framed(&whole(1, 0), 1));
    let ended = t.out.frames.iter().any(|(l, f)| *l == 3 && f.contains(&RETRY));
    assert!(ended, "a SUB of a lost table ends retry");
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
    let ask = StoreAsk { resource: 1, form: WRITE, name: NAME.into(), id: id() };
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
