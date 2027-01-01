//! A group given by a live holder to another server of its root (spec/DISK.md
//! 2.14): the one with fewer groups asks for it, the holder lets it go once
//! nothing of it is under way, and no write is lost or cut off, whoever stops
//! on the way.

use wire::answer::DONE;
use wire::code::{MOVED, NO_LEADER, RETRY};

use super::super::client::{self, Client};
use super::super::scratch::founded;
use super::follow::{codes, each, held, rows, settled, OWN, TABLES};
use super::fresh::point;
use super::sweeps::held_by_the_next;
use super::*;

pub const GIVE_ROWS: &[(&str, Row)] = &[
    ("a_group_moves_to_a_new_server_under_load", a_group_moves_to_a_new_server_under_load),
    ("new_servers_have_their_share_and_no_more", new_servers_have_their_share_and_no_more),
    ("a_group_given_comes_back_while_its_asker_hangs", a_group_given_comes_back_while_its_asker_hangs),
    ("asks_wait_for_a_group_s_next_holder_and_no_longer", || asks_wait(false)),
    ("asks_wait_for_a_next_holder_whose_follower_saw_its_hold_first", || asks_wait(true)),
    ("a_group_that_does_not_read_breaks_alone", a_group_that_does_not_read_breaks_alone),
    ("a_table_whose_id_does_not_read_is_broken_whole", a_table_whose_id_does_not_read_is_broken_whole),
    (
        "a_server_killed_as_a_group_moves_loses_no_answered_write",
        a_server_killed_as_a_group_moves_loses_no_answered_write,
    ),
];

/// A server as it ships, that asks for a group once the servers have been the
/// same for `settle` ms.
fn evens(root: &Path, disk: &Arc<FaultDisk>, pid: u32, settle: u64) -> Result<Up, String> {
    let lease = Dials { settle_ns: settle * 1_000_000, ..DIALS };
    let dials = (lease, journal::Dials::SHELL, Threads::Shared(2));
    start_at(root, disk, pid, (&ports(1), 0), dials, thread::current())
}

/// One server holds a table under load. A second opens it, asks for one of its
/// two groups and gets it, with every row. Nothing either app or a client
/// asked of the group meanwhile is cut off: each copy of a write is answered
/// `done`, or by a code that says it never ran. Then the two are even, and
/// nothing moves.
fn a_group_moves_to_a_new_server_under_load() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
    let a = evens(r, &da, 41, 50)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let b = evens(r, &FaultDisk::after(&da, who(42)), 42, 50)?;
    let w = Writer::among(&[a.host.clone(), b.host.clone()], TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 50), "the first server answers {} of 50 writes", w.count());
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb)), "the second server's open waits");
    let (id, moved) = (founded(r, TABLE), || b.leads(1) && !a.leads(1));
    let (mut k, mut said, end) = (0, Vec::new(), Instant::now() + Duration::from_secs(10));
    let mut after = 0;
    while after < 8 {
        check!(Instant::now() < end, "the group never moves: {:?}", held_of(r));
        after += u64::from(moved());
        k += 1;
        for (u, stream) in [(&a, OWN), (&b, OWN + 1)] {
            let codes = codes(u, id, (stream, 1), k, 5_000);
            check!(codes.last() == Some(&DONE), "write {k} of a server's app is answered {codes:?}");
            said.extend(codes);
        }
        turn(&[&a, &b], 1, || false);
    }
    let unrun = [DONE, RETRY, MOVED, NO_LEADER];
    check!(said.iter().all(|c| unrun.contains(c)), "an ask was cut off as the group moved: {said:?}");
    let so_far = w.count();
    check!(turn(&[&a, &b], 10_000, || w.count() >= so_far + 50), "the writes stand still after the move");
    turn(&[&a, &b], 200, || false);
    check!(held_of(r) == (Some(1), Some(2)) && a.leads(0), "a group moved on: {:?}", held_of(r));
    let answered = [(FIRST, w.end()), (OWN, (1..=k).collect()), (OWN + 1, (1..=k).collect())];
    settled(&[(&a, na), (&b, nb)])?;
    check!(a.stop() && b.stop(), "a stop is not clean");
    kept(r, TABLE, &answered)
}

/// The highest hold of each group of `TABLE`.
fn held_of(r: &Path) -> (Option<u64>, Option<u64>) {
    (top(r, TABLE, 0), top(r, TABLE, 1))
}

/// Six groups on one server: two more servers come, and have two each, after
/// four moves, or five where one of them comes late. Five is the most: a group
/// only moves to a server with at least two fewer, and no way from 6 0 0 to
/// 2 2 2 by such moves is longer than 5 1 0, 4 2 0, 3 3 0, 3 2 1, 2 2 2.
/// Nothing moves from then on. One that opens no table is asked for nothing,
/// and its place in the order holds up nobody: the next server has its share.
fn new_servers_have_their_share_and_no_more() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let (r, first) = (root.path(), FaultDisk::new(who(41), &world));
    let up = |pid: u32, tables: &[&str]| -> Result<(Up, Vec<u64>), String> {
        let disk = if pid == 41 { Arc::clone(&first) } else { FaultDisk::after(&first, who(pid)) };
        let u = evens(r, &disk, pid, 50)?;
        let opens = tables.iter().map(|t| open(&u.s, t)).collect();
        Ok((u, opens))
    };
    let (a, na) = up(41, &TABLES)?;
    check!(turn(&[&a], 10_000, || na.iter().all(|n| a.s.is_open(*n))), "the first server never has the tables");
    let (idle, _) = up(44, &[])?;
    let (b, _) = up(42, &TABLES)?;
    let (c, _) = up(43, &TABLES)?;
    let all = [&a, &b, &c, &idle];
    check!(turn(&all, 10_000, || each(r) == [0, 2, 2, 2]), "they hold {:?}", each(r));
    let moves = || held(r).map(|holds| holds.iter().map(|(n, _)| n - 1).sum::<u64>());
    let even = moves()?;
    check!((4..=5).contains(&even), "{even} moves");
    turn(&all, 300, || false);
    check!(each(r) == [0, 2, 2, 2] && moves()? == even, "a group moved on, for {:?}", each(r));
    for u in [b, c, idle, a] {
        check!(u.stop(), "a stop is not clean");
    }
    Ok(())
}

/// The asker hangs between the group let go and its own take: the last holder
/// takes the group back, with every row. However long the asker hangs, it asks
/// for no other group. Once it goes on it follows, as before, and asks for the
/// table's other group, which it holds then.
fn a_group_given_comes_back_while_its_asker_hangs() -> Result<(), String> {
    // Longer than the last holder waits for the asker.
    const SETTLE: u64 = 500;
    let (root, world) = (Scratch::new(), World::new());
    let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
    let a = evens(r, &da, 41, SETTLE)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 50), "the first server answers {} of 50 writes", w.count());
    let answered = w.end();
    let db = FaultDisk::after(&da, who(42));
    let hangs = db.pause(&[Op::HardLink], "hold-2");
    let b = evens(r, &db, 42, SETTLE)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb)), "the second server's open waits");
    let had = settled(&[(&a, na), (&b, nb)])?;
    let back = || held_of(r).1 == Some(2) && a.leads(1);
    check!(turn(&[&a, &b], 5_000, back), "the last holder does not take the group back: {:?}", held_of(r));
    check!(hangs.arrived() && !b.leads(1), "the asker never took the group");
    turn(&[&a, &b], 3 * SETTLE, || false);
    check!(held_of(r) == (Some(1), Some(2)), "one that hangs asks for more: {:?}", held_of(r));
    hangs.go();
    check!(turn(&[&a, &b], 5_000, || b.leads(0) && a.leads(1)), "the asker never asks again: {:?}", held_of(r));
    check!(settled(&[(&a, na), (&b, nb)])? == had, "the rows changed as the group moved");
    check!(rows(&b, nb) == had && a.stop() && b.stop(), "a stop is not clean");
    kept(r, TABLE, &[(FIRST, answered)])
}

/// The asker holds the group and has yet to lead it: its last holder sends a
/// client there, and the asker sends it nowhere, or it would go round between
/// the two. A fresh point of the last holder's app, asked then, is reached as
/// soon as the asker leads. With `seen` the asker's own follower looks at the
/// hold it read under, and sees it fell, before the take that made the new one
/// says so: on a busy computer one take in fifteen.
fn asks_wait(seen: bool) -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
    let a = evens(r, &da, 41, 50)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let db = FaultDisk::after(&da, who(42));
    let holds = db.pause(&[Op::RemoveFile], "1/hold-1");
    let made = seen.then(|| db.pause(&[Op::RemoveFile], "1/hold-2-*.new"));
    let b = evens(r, &db, 42, 50)?;
    let nb = open(&b.s, TABLE);
    if let Some(made) = made {
        check!(turn(&[&a, &b], 5_000, || made.try_arrived()), "the second server never makes a hold");
        turn(&[&a, &b], 200, || false);
        made.go();
    }
    check!(turn(&[&a, &b], 5_000, || holds.try_arrived()), "the second server never takes a group");
    for (u, want) in [(&a, MOVED), (&b, RETRY)] {
        let mut c = Client::new(&u.host);
        let mut told = |ask: u64| {
            let mut m = Vec::new();
            client::write(&mut m, ask, 1, 1);
            c.send(&client::sealed(&m));
            turn(&[&a, &b], 1_000, || !c.codes(ask).is_empty());
            c.codes(ask)
        };
        // Each hears of the take a moment after it, on a busy computer some
        // hundred asks later.
        let from = Instant::now();
        let over = || from.elapsed() > Duration::from_secs(5);
        let said = (1..).map(&mut told).find(|said| *said == [want] || over()).unwrap_or_default();
        check!(said == [want], "{} tells a client {said:?}, not {want}", u.host);
    }
    let asked = Instant::now();
    let reached = thread::scope(|s| {
        s.spawn(move || {
            thread::sleep(Duration::from_millis(200));
            holds.go();
        });
        point(&a, na)
    });
    let took = asked.elapsed();
    check!(reached == Some(true) && took < Duration::from_millis(700), "a fresh point: {reached:?} after {took:?}");
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb) && b.leads(1)), "the second server never leads");
    check!(a.stop() && b.stop(), "a stop is not clean");
    Ok(())
}

/// Each of two servers holds one group of a table, and a third follows both.
/// One dies, and the `start` it leaves does not read: its group is broken for
/// the others, and the table's other group goes on, held by the one that had
/// it and then by the third.
fn a_group_that_does_not_read_breaks_alone() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
    let a = evens(r, &da, 41, 50)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let b = evens(r, &FaultDisk::after(&da, who(42)), 42, 50)?;
    open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.leads(1) && a.leads(0)), "no group moves: {:?}", held_of(r));
    let c = evens(r, &FaultDisk::after(&da, who(43)), 43, 50)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&a, &b, &c], 5_000, || c.s.is_open(nc)), "the third server's open waits");
    let start = format!("start-2-{}", hold_word(r, TABLE, 1, 2)?);
    fs::write(group(r, TABLE, 1).join(start), "no start").map_err(|e| e.to_string())?;
    b.die(&world);
    let broken = |u: &Up| u.s.why(TABLE).is_some_and(|why| why.starts_with("broken\njournal-unreadable\n"));
    check!(turn(&[&a, &c], 5_000, || broken(&c)), "the third server finds nothing broken: {:?}", c.s.why(TABLE));
    check!(a.leads(0), "the first server lost the group it holds");
    check!(a.stop(), "a stop is not clean");
    check!(turn(&[&c], 5_000, || c.leads(0)), "the group that reads is nobody's: {:?}", held_of(r));
    check!(broken(&c) && c.stopped().is_empty() && c.stop(), "a stop is not clean");
    Ok(())
}

/// A server dies, and the `start` that keeps its table's id, group 0's, does
/// not read: neither group can be taken, so the next server's open is told
/// that the table is broken, at its first try.
fn a_table_whose_id_does_not_read_is_broken_whole() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
    let a = evens(r, &da, 41, 50)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let start = format!("start-1-{}", hold_word(r, TABLE, 0, 1)?);
    a.die(&world);
    fs::write(group(r, TABLE, 0).join(start), "no start").map_err(|e| e.to_string())?;
    let b = evens(r, &FaultDisk::after(&da, who(42)), 42, 50)?;
    open(&b.s, TABLE);
    let broken = || b.s.why(TABLE).is_some_and(|why| why.starts_with("broken\njournal-unreadable\n"));
    check!(turn(&[&b], 5_000, broken), "the next server's open waits: {:?}", b.s.why(TABLE));
    let names = fs::read_dir(group(r, TABLE, 0)).map_err(|e| e.to_string())?.flatten();
    let holds = names.filter(|f| f.file_name().to_string_lossy().starts_with("hold-")).count();
    check!(holds <= 3, "it took group 0 again and again: {holds} holds");
    check!(b.stopped().is_empty() && b.stop(), "a stop is not clean");
    Ok(())
}

/// Either server killed at a call of its disk while the group moves between
/// them, under load: the other holds the table with every answered write, and
/// so does the next start.
fn a_server_killed_as_a_group_moves_loses_no_answered_write() -> Result<(), String> {
    let jobs: Vec<(bool, u64)> = (0..480).step_by(23).flat_map(|k| [(true, k), (false, k)]).collect();
    super::each(&jobs, |&(holder, k)| {
        let (root, world) = (Scratch::new(), World::new());
        let (r, da) = (root.path(), FaultDisk::new(who(41), &world));
        let db = FaultDisk::after(&da, who(42));
        let a = evens(r, &da, 41, 50)?;
        let na = open(&a.s, TABLE);
        check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
        let b = evens(r, &db, 42, 50)?;
        let w = Writer::among(&[a.host.clone(), b.host.clone()], TABLE, FIRST, 0);
        let nb = open(&b.s, TABLE);
        check!(turn(&[&a, &b], 10_000, || b.s.is_open(nb) && w.count() >= 5), "the table is not open on both");
        let (d, goes, stays, n) = if holder { (&da, a, b, nb) } else { (&db, b, a, na) };
        d.crash_at_call(d.calls() + k);
        turn(&[&goes, &stays], 5_000, || d.down());
        goes.die(&world);
        check!(turn(&[&stays], 5_000, || stays.holds(n)), "the one left does not hold the table: {:?}", held_of(r));
        let so_far = w.count();
        check!(turn(&[&stays], 10_000, || w.count() >= so_far + 5), "the one left answers nothing");
        let answered = w.end();
        stays.die(&world);
        held_by_the_next(r, &da, &[(FIRST, answered)])
    })
}
