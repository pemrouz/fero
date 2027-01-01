//! Followers (spec/DISK.md 2.13): a server whose app opened a table that
//! another server of its root holds keeps the table's rows a moment behind
//! the holder, and takes it with them once the holder is gone.

use ::io::kthread::Call;
use wire::answer::DONE;
use wire::ask::{AskHead, AskKind, Guard, NO_PATH};
use wire::value::Value;

use super::super::client::{head, part, write_under};
use super::super::scratch::founded;
use super::fresh::point;
use super::*;

pub const FOLLOW_ROWS: &[(&str, Row)] = &[
    ("a_follower_has_each_row_and_takes_the_table_with_them", a_follower_has_each_row_and_takes_the_table_with_them),
    ("a_table_founded_after_its_follower_began_is_followed", a_table_founded_after_its_follower_began_is_followed),
    (
        "followers_have_the_groups_between_them_once_the_holder_dies",
        followers_have_the_groups_between_them_once_the_holder_dies,
    ),
    (
        "an_open_in_the_middle_of_a_take_is_answered_once_it_is_done",
        an_open_in_the_middle_of_a_take_is_answered_once_it_is_done,
    ),
];

/// A server as it ships: its groups on two shared threads.
pub(super) fn shared(root: &Path, disk: &Arc<FaultDisk>, pid: u32) -> Result<Up, String> {
    saving(root, disk, pid, journal::Dials::SHELL.save)
}

/// The same, a group's rows saved every `save` bytes it logs.
fn saving(root: &Path, disk: &Arc<FaultDisk>, pid: u32, save: u64) -> Result<Up, String> {
    let dials = journal::Dials { save, ..journal::Dials::SHELL };
    start_on(root, disk, pid, (dials, Threads::Shared(2)), thread::current())
}

/// The rows of resource `n` as `u`'s app reads them, all of them.
fn rows(u: &Up, n: u64) -> Vec<u8> {
    let a = u.s.call(Call::Read { resource: n, form: 3, operands: vec![0, 0], room: Room::new(4 << 20) });
    a.room.map(|r| r.filled(a.line).to_vec()).unwrap_or_default()
}

/// The number of them.
fn count(u: &Up, n: u64) -> u64 {
    let a = u.s.call(Call::Read { resource: n, form: 4, operands: Vec::new(), room: Room::new(64) });
    a.room.and_then(|r| wire::Reader::new(r.filled(a.line)).varint().ok()).unwrap_or(0)
}

/// The rows of the table each of `ups` has open, once all have the same and
/// they stand still: a load that stopped may leave writes on their way.
fn settled(ups: &[(&Up, u64)]) -> Result<Vec<u8>, String> {
    let of: Vec<&Up> = ups.iter().map(|u| u.0).collect();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let had: Vec<_> = ups.iter().map(|(u, n)| rows(u, *n)).collect();
        let moved = turn(&of, 100, || ups.iter().zip(&had).any(|((u, n), had)| rows(u, *n) != *had));
        if !moved && had.iter().all(|r| *r == had[0]) {
            return Ok(had.into_iter().next().unwrap_or_default());
        }
        let counts: Vec<_> = ups.iter().map(|(u, n)| count(u, *n)).collect();
        check!(Instant::now() < end, "the servers have {counts:?} rows, not the same ones");
    }
}

/// The stream of the follower's own writes.
const OWN: u64 = 0xc3;

/// The ask number and the code of an own ask's answer, as a take gives it.
fn answered((kind, body): &(u8, Vec<u8>)) -> Option<(u64, u8)> {
    let mut r = wire::Reader::new(body);
    let mut read = || {
        let ask = (r.u32()?, r.varint()?).1;
        let flags = (r.u8()?, r.u8()?).1;
        let len = r.u32()?;
        let said = wire::answer::answer(flags, r.take(len.into())?, &mut wire::Keys::new())?;
        Ok::<_, wire::Refused>((ask, said.code))
    };
    (*kind == 9).then(|| read().ok()).flatten()
}

/// Write `k` of `u`'s app, a row of its own, to `TABLE`, whose id is `id`,
/// handed in again until it is answered `done`: whether it is by `ms`.
fn own(u: &Up, id: [u8; 16], (stream, g): (u64, u16), k: u64, ms: u64) -> bool {
    let (mut room, end) = (Room::new(TAKE_ROOM), Instant::now() + Duration::from_millis(ms));
    let mut copy = 0;
    while Instant::now() < end {
        let ask = k << 16 | copy;
        let h = head(ask, AskKind::Write, stream, k, NO_PATH, 1);
        let mut m = 0u32.to_le_bytes().to_vec();
        let value = Value::Text(load::token(stream, k));
        write_under(
            &mut m,
            &AskHead { resource: id, check: None, copy, ..h },
            &[&part(g), &format!("own-{k}")],
            Some(&value),
            Guard::None,
        );
        let _ = u.s.call(Call::HandIn(m));
        let mine = |i: &(u8, Vec<u8>)| answered(i).filter(|a| a.0 == ask);
        let got = takes(&u.s, &mut room, ms, |got| got.iter().any(|i| mine(i).is_some()));
        if got.iter().find_map(mine).is_some_and(|a| a.1 == DONE) {
            return true;
        }
        copy += 1;
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// DISK 2.13: the second server's open is answered while the first holds the
/// table, its app reads each row the first wrote, before the open and after,
/// its writes are the holder's to answer, a fresh read after each has it, and
/// it holds the table with all of them once the first dies.
fn a_follower_has_each_row_and_takes_the_table_with_them() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let da = FaultDisk::new(who(41), &world);
    let a = shared(root.path(), &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 50), "the first server answers {} of 50 writes", w.count());
    let b = shared(root.path(), &FaultDisk::after(&da, who(42)), 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb)), "the second server's open waits though it can follow");
    check!(top(root.path(), TABLE, 0) == Some(1), "the follower made a hold: {:?}", holds(root.path(), TABLE, 0));
    let why = b.s.why(TABLE).unwrap_or_default();
    check!(why.starts_with(&format!("followed\n{}\n", a.host)), "the table is not said to be followed: {why:?}");
    let so_far = w.count();
    check!(turn(&[&a, &b], 10_000, || w.count() >= so_far + 50), "the holder stands still");
    let answered = w.end();
    settled(&[(&a, na), (&b, nb)])?;
    check!(count(&b, nb) > 0, "no row to follow");
    let (id, had) = (founded(root.path(), "shop", TABLE), count(&b, nb));
    for k in 1..=8 {
        check!(own(&b, id, (OWN, 0), k, 5_000), "the holder does not answer the follower's write {k}");
        let (reached, now) = (point(&b, nb), count(&b, nb));
        check!(reached == Some(true), "a point of the follower's own app, asked after write {k}: {reached:?}");
        check!(now == had + k, "{now} rows at a point reached after write {k}, not {}", had + k);
    }
    check!(top(root.path(), TABLE, 0) == Some(1), "a write made the follower take the table");
    let had = settled(&[(&a, na), (&b, nb)])?;
    check!(count(&b, nb) > 8, "a follower's own writes do not come back to it");
    a.die(&world);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "the follower never takes the table once its holder died");
    check!(rows(&b, nb) == had, "the rows changed with the take");
    check!(own(&b, id, (OWN, 0), 9, 5_000), "it holds the table and does not answer its own write");
    let w = Writer::new(&b.host, TABLE, 0xb2, 0);
    check!(turn(&[&b], 10_000, || w.count() >= 20), "the new holder answers {} of 20 writes", w.count());
    let more = w.end();
    check!(b.stop(), "the second server's stop is not clean");
    kept(root.path(), TABLE, &[(FIRST, answered), (OWN, (1..=9).collect()), (0xb2, more)])
}

/// Two servers begin on a root with no table in it, so neither's boot reads
/// an id there. One founds the table, and the other follows it.
fn a_table_founded_after_its_follower_began_is_followed() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let da = FaultDisk::new(who(41), &world);
    let a = shared(root.path(), &da, 41)?;
    let b = shared(root.path(), &FaultDisk::after(&da, who(42)), 42)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a, &b], 10_000, || a.holds(na)), "the first server never holds the table");
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb) || !b.stopped().is_empty()), "the second server's open waits");
    check!(b.stopped().is_empty(), "the second server stopped: {:?}", b.stopped());
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a, &b], 10_000, || w.count() >= 20), "the first server answers {} of 20 writes", w.count());
    let answered = w.end();
    settled(&[(&a, na), (&b, nb)])?;
    check!(count(&b, nb) > 0, "no row to follow");
    check!(a.stop() && b.stop(), "a stop is not clean");
    kept(root.path(), TABLE, &[(FIRST, answered)])
}

/// Two followers, which begin on the holder's saved rows. Once it dies each
/// takes one of its groups and goes on following the other (DISK 2.14), with
/// every row: each answers its own app's writes of both groups, sent on for
/// the one it does not hold, and the rest of the table with them. Then one
/// dies in its turn, and the last holds both.
fn followers_have_the_groups_between_them_once_the_holder_dies() -> Result<(), String> {
    const SAVE: u64 = 64 << 10;
    let (root, world) = (Scratch::new(), World::new());
    let da = FaultDisk::new(who(41), &world);
    let a = saving(root.path(), &da, 41, SAVE)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 1_000);
    let saved = || (0..2).all(|g| fs::read_dir(group(root.path(), TABLE, g).join("rows")).is_ok_and(|d| d.count() > 0));
    check!(turn(&[&a], 20_000, saved), "no rows saved after {} writes", w.count());
    let (db, dc) = (FaultDisk::after(&da, who(42)), FaultDisk::after(&da, who(43)));
    let (b, c) = (saving(root.path(), &db, 42, SAVE)?, saving(root.path(), &dc, 43, SAVE)?);
    let (nb, nc) = (open(&b.s, TABLE), open(&c.s, TABLE));
    let so_far = w.count();
    check!(turn(&[&a, &b, &c], 10_000, || w.count() >= so_far + 50), "the holder stands still");
    let mut answered = vec![(FIRST, w.end())];
    let had = settled(&[(&a, na), (&b, nb), (&c, nc)])?;
    // B comes to group 0 as C takes it, and C to group 1 as B does.
    let (at_0, at_1) = (db.pause(&[Op::HardLink], "0/hold-*"), dc.pause(&[Op::HardLink], "1/hold-*"));
    a.die(&world);
    check!(at_0.arrived() && at_1.arrived(), "a follower does not take the free groups");
    at_0.go();
    check!(turn(&[&b, &c], 5_000, || b.leads(1)), "B does not take the group that is left");
    at_1.go();
    let between = || b.leads(1) && !b.leads(0) && c.leads(0) && !c.leads(1);
    check!(turn(&[&b, &c], 5_000, between), "the followers do not have the groups between them");
    check!(rows(&b, nb) == had && rows(&c, nc) == had, "the rows changed as the holder died");
    let id = founded(root.path(), "shop", TABLE);
    for (u, g, stream) in [(&b, 0, OWN), (&b, 1, OWN + 1), (&c, 0, OWN + 2), (&c, 1, OWN + 3)] {
        check!((1..=8).all(|k| own(u, id, (stream, g), k, 5_000)), "an own write of group {g} is not answered");
        answered.push((stream, (1..=8).collect()));
    }
    let w = Writer::among(&[b.host.clone(), c.host.clone()], TABLE, 0xb2, 0);
    check!(turn(&[&b, &c], 10_000, || w.count() >= 20), "they answer {} of 20 writes", w.count());
    answered.push((0xb2, w.end()));
    let had = settled(&[(&b, nb), (&c, nc)])?;
    check!(between(), "a group has two holders");
    c.die(&world);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "the last server never takes what is left");
    check!(rows(&b, nb) == had, "the rows changed with the last take");
    check!(b.stop(), "the last server's stop is not clean");
    kept(root.path(), TABLE, &answered)
}

/// The second server's open comes when the first's take wrote group 0's
/// `start` and not yet group 1's: there is nothing to follow yet and nothing
/// will say that there is, so the follower looks again by itself.
fn an_open_in_the_middle_of_a_take_is_answered_once_it_is_done() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let first = FaultDisk::new(who(41), &world);
    let a = shared(root.path(), &first, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    check!(a.stop(), "the first server's stop is not clean");
    let da = FaultDisk::after(&first, who(42));
    let a = shared(root.path(), &da, 42)?;
    let between = da.pause(&[Op::Rename], "1/start-*.new");
    let na = open(&a.s, TABLE);
    check!(between.arrived(), "the take writes no start of group 1");
    let b = shared(root.path(), &FaultDisk::after(&da, who(43)), 43)?;
    let nb = open(&b.s, TABLE);
    check!(!turn(&[&b], 300, || b.s.is_open(nb)), "an open is answered with nothing to follow");
    between.go();
    check!(turn(&[&a, &b], 5_000, || a.holds(na)), "the take does not go on");
    check!(turn(&[&a, &b], 3_000, || b.s.is_open(nb)), "the second server's open waits though it can follow");
    Ok(())
}
