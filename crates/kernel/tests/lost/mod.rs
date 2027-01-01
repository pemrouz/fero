//! A table lost to another server start (spec/DISK.md 2.6), its groups on
//! threads of their own: what `tests/nodes/lost.rs` cannot show on one Node.

use common::{saves, NO_ROWS};
use kernel::opens::{KEEP, WRITE};
use wire::code::DISK_FULL;

use super::*;

const LOST: Hand<'_> = Hand::Holder { resource: ORDERS_NO, address: "10.0.0.2:4000" };

/// The home thread of a table founded here, its first entry in its log and,
/// if `applied`, applied, so it asked to keep the id; then the table lost.
fn founder_lost(applied: bool) -> T {
    let key = (id(ORDERS), 0);
    let (mut home, mut other) = (T::new(1), two().1);
    let open =
        Hand::Open { resource: ORDERS_NO, group: 0, id: id(ORDERS), founds: true, name: ORDERS, options: IN_GROUPS };
    home.form(&open);
    let (p, term) = (home.peers.helper(), home.view(key).term);
    let (from, me) = (home.peers.id(p), home.peers.me_id());
    home.by_peer(p, &peers::timeout_now(key, from, me, term));
    home.durable();
    home.by_peer(p, &peers::voted(key, from, me, term + 1));
    home.durable();
    home.ack_to(ORDERS, 0, if applied { 2 } else { 1 });
    let kept: Vec<u8> = home.out.stores.iter().map(|a| a.form).collect();
    assert_eq!(kept, if applied { vec![KEEP] } else { vec![] }, "its first entry applied asks to keep");
    other.gain(ORDERS, 1);
    other.gather();
    for (_, body) in other.handed() {
        home.hand(&body);
    }
    home.form(&LOST);
    assert_eq!(home.out.stores[0].form, WRITE, "asked for again");
    home
}

/// Founded here and lost before the store said its id is kept (spec/DISK.md
/// 2.6), its first entry applied or not yet, then held again with the id
/// another server start kept: the open waited for that word alone, so the
/// home thread's next gather gives kind 10, and the restore is asked.
#[test]
fn an_open_founded_here_and_kept_by_another_start_is_answered_once_held_again() {
    for applied in [true, false] {
        let mut home = founder_lost(applied);
        assert!(!kinds(&home.gather().0).contains(&OPENED), "the open waits for the id kept");
        home.step(NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) });
        assert_eq!(home.out.restores.len(), 1, "held again, its log is read");
        assert!(kinds(&home.gather().0).contains(&OPENED));
    }
}

/// The answer to the founder's own keep can come after the loss: `io` marked
/// the id kept, then lost the table, and a loss passes the store's answers.
/// It reads as the answer to the ask made since, so the restore is asked too
/// early. That ask is judged by the table as it stands: `io`'s reader says
/// it is not held here, which is the loss told again. No copy starts, the
/// table is asked for once more, and it comes back once it is held.
#[test]
fn a_keep_answered_before_the_loss_and_read_after_it_starts_no_copy() {
    let kept = || NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) };
    let mut home = founder_lost(true);
    home.step(kept());
    assert_eq!(home.out.restores.len(), 1, "read as the new ask's answer");
    home.form(&LOST);
    assert_eq!(home.out.stores.iter().map(|a| a.form).collect::<Vec<_>>(), [WRITE], "asked for once more");
    let group = tape::Group { resource: id(ORDERS), group: 0 };
    home.step(NodeIn::Boot { group, first: 1, last: 0, end: Ends::Last, rows: &[] });
    assert_eq!((home.node.copies().count(), home.node.held(&id(ORDERS))), (0, None));
    // Both asks made since are answered once `io` holds it: one restore.
    home.step(kept());
    assert_eq!(home.out.restores.len(), 1, "held again, its log is read");
    home.step(kept());
    assert_eq!(home.out.restores.len(), 0, "the later answer says nothing new");
}

/// A group this server made, whose first line no other server start found
/// when it took the table: the home entry that says who makes it applied
/// here before the loss, and applies no more. Held again, its log is read
/// empty, and the group is made again. Red on a build that makes a group at
/// that entry alone, which left it with no voter for good.
#[test]
fn a_group_whose_first_line_is_lost_with_the_table_is_made_again() {
    let mut t = T::with(2, kernel::Dials { held: true, members_vote: false, ..peers::DIALS });
    let me = t.peers.me_id();
    let key = key_of(ORDERS, 1);
    let empty = || NodeIn::Boot {
        group: tape::Group { resource: id(ORDERS), group: 1 },
        first: 1,
        last: 0,
        end: Ends::Last,
        rows: &[],
    };
    t.open(ORDERS_NO, 1, ORDERS);
    t.step(empty());
    t.form(&Hand::Records { resource: ORDERS_NO, index: 1, records: &founded_by(me) });
    assert!(t.peers.last(key).0 > 0, "made, and its first line not flushed");
    t.form(&LOST);
    t.step(NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) });
    assert_eq!(t.out.restores.len(), 1, "held again, its log is read");
    t.step(empty());
    for ms in [2, 60] {
        t.durable();
        t.tick(ms);
    }
    assert_eq!(t.node.stored_voters(ORDERS_NO, 1), Some(vec![me]), "made again, this server its voter");
    assert!(t.view(key).leads, "and it leads, its one voter");
}

/// A group lost before its save is loaded, or with part of it loaded, when
/// it is made again: it holds what the open and this life gave it either
/// way. A session's lapse, which Node feeds once, ends its writes; a table
/// opened to keep no rows keeps none; and on a full disk no write is taken.
#[test]
fn a_group_lost_in_the_middle_of_its_load_keeps_what_its_open_gave_it() {
    let (lapsed, live, p) = (session(0, 1), session(0, 2), part(0));
    let key = tape::Group { resource: id(ORDERS), group: 0 };
    let mut first = T::new(1);
    // A stream's row key is its partition alone.
    let ask = |t: &mut T, ask, who, number, rows| {
        let key = [&p[..], "r"];
        t.send(LINK, &write(ask, ORDERS, &key[..1 + usize::from(rows)], who, number));
        t.commit(ORDERS, 0);
        t.said()
    };
    first.form(&opened(true));
    first.gain(ORDERS, 0);
    first.client(LINK);
    assert_eq!(ask(&mut first, 1, lapsed, 1, true), [(LINK, 1, DONE)]);
    let save = saves::save(key, |i| {
        first.step(i);
        first.out.save.take().unwrap()
    });
    let save = save.expect("nothing waits").bytes;
    let runs = saves::runs(&save);
    let mut one = Vec::new();
    put_sessions(&mut one, &[lapsed]);
    for (loaded, rows, full) in
        [(0, true, false), (1, true, false), (0, true, true), (1, true, true), (0, false, false), (1, false, false)]
    {
        let what = format!("{loaded} runs loaded, rows {rows}, full {full}");
        let mut t = T::with(1, kernel::Dials { held: true, ..peers::DIALS });
        t.form(&opened(rows));
        t.form(&Hand::Lapses { lapsed: &one, waiting: &[0] });
        let free = if full { 0 } else { 1 << 40 };
        t.step(NodeIn::Free { free, written: 0, reserve: 1 << 20, threads: 1, room: 0 });
        let load = |t: &mut T, n| {
            for (part, at, bytes) in runs.iter().take(n) {
                t.step(NodeIn::Load { group: key, file: (1, 1, 1), part: *part, at: *at, bytes });
            }
        };
        let end = || NodeIn::Boot { group: key, first: 1, last: 0, end: Ends::Last, rows: &[] };
        load(&mut t, loaded);
        t.form(&LOST);
        t.step(end());
        t.step(NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) });
        assert_eq!(t.out.restores[0].applied, [0; 2], "{what}");
        load(&mut t, runs.len());
        t.step(end());
        assert_eq!(t.node.group(ORDERS_NO, 0).unwrap().0.keeps_rows(), rows, "{what}");
        t.gain(ORDERS, 0);
        t.client(LINK);
        let code = |code| if full { DISK_FULL } else { code };
        assert_eq!(ask(&mut t, 2, lapsed, 2, rows), [(LINK, 2, code(LAPSED))], "{what}");
        assert_eq!(ask(&mut t, 3, live, 1, rows), [(LINK, 3, code(DONE))], "{what}");
    }
}

/// Orders' home group opened, to keep its rows or none.
fn opened(rows: bool) -> Hand<'static> {
    let options: &[u8] = if rows { IN_GROUPS } else { NO_ROWS };
    Hand::Open { resource: ORDERS_NO, group: 0, id: id(ORDERS), founds: false, name: ORDERS, options }
}
