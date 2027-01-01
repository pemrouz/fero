//! The ways a server answers a fresh read (spec/DISK.md 2.5), each asked
//! once another start has made a hold above the one that answers: the look
//! that begins after the ask fails, so none is answered. Another server may
//! have answered newer rows by then.
//!
//! With `dir-lease.8/read` off each row turns red (`plants.rs`).

use std::io::Write;
use std::net::TcpStream;

use ::io::kthread::Call;
use wire::code::{MOVED, RETRY};

use super::follow::shared;
use super::*;
use crate::common::client::{fresh_read, hello};
use crate::common::scratch::founded;

pub const FRESH_ROWS: &[(&str, Row)] = &[
    ("a_fresh_point_of_a_beaten_holder_is_not_reached", a_fresh_point_of_a_beaten_holder_is_not_reached),
    ("a_client_s_fresh_read_of_a_beaten_holder_is_sent_on", a_client_s_fresh_read_of_a_beaten_holder_is_sent_on),
    ("a_beaten_holder_answers_no_follower_s_point", a_beaten_holder_answers_no_follower_s_point),
    (
        "a_fresh_point_a_beaten_leader_is_asked_for_is_not_reached",
        a_fresh_point_a_beaten_leader_is_asked_for_is_not_reached,
    ),
    ("a_beaten_follower_s_voice_reaches_no_fresh_point", a_beaten_follower_s_voice_reaches_no_fresh_point),
];

/// The lease's thread of a server on `d`, held up in a touch, before it looks:
/// the answer's own look alone then finds a higher hold.
fn held_up(d: &FaultDisk) -> Result<Pause, String> {
    let touch = d.pause(&[Op::SetModified], "*");
    check!(touch.arrived(), "a server never touches its record");
    Ok(touch)
}

/// A fresh point of open `n` at `up`, as the app or a handler's `get` asks
/// it: whether it is reached, or nothing in 5 s.
pub(super) fn point(up: &Up, n: u64) -> Option<bool> {
    let _ = up.s.call(Call::Fresh { resource: n });
    let items = takes(&up.s, &mut Room::new(TAKE_ROOM), 5_000, |i| i.iter().any(|x| x.0 == 12));
    // The item's body: the point's number, then 0 for reached, 1 for not.
    items.into_iter().find(|x| x.0 == 12).and_then(|x| x.1.last().map(|end| *end == 0))
}

/// DISK 2.5: a fresh point waits for a look. A holds the table with
/// nothing to write; a hold is made above its own; a point asked after that
/// is not reached, since another server may have answered newer rows.
fn a_fresh_point_of_a_beaten_holder_is_not_reached() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let d = FaultDisk::new(who(41), &World::new());
    let a = start(r, &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    check!(point(&a, na) == Some(true), "a point of a table held is not reached");
    // Its own take of the table above that hold is held up.
    let _again = d.pause(&[Op::HardLink], "hold-3");
    let _touch = held_up(&d)?;
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    let after = point(&a, na);
    check!(after == Some(false), "a point asked under a higher hold was reached: {after:?}");
    check!(!leads(&a.s), "A, beaten, leads on");
    check!(a.stopped().is_empty(), "A stopped whole for one table: {:?}", a.stopped());
    Ok(())
}

/// The same of a client's `get({ fresh: true })`, its fresh `SUB` at the
/// group's leader: it is told where to ask next, and given no row.
fn a_client_s_fresh_read_of_a_beaten_holder_is_sent_on() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let d = FaultDisk::new(who(41), &World::new());
    let a = start(r, &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let id = founded(r, TABLE);
    let mut link = TcpStream::connect(&a.host).map_err(|e| format!("a client's link: {e}"))?;
    let up = link.set_read_timeout(Some(Duration::from_secs(5))).and_then(|()| link.write_all(&hello()));
    up.map_err(|e| format!("a client's link: {e}"))?;
    let held = fresh_read(&mut link, &id, 1, "r1");
    check!(held == Ok(None), "a fresh read of no row at the holder gave {held:?}");
    let _again = d.pause(&[Op::HardLink], "hold-3");
    let _touch = held_up(&d)?;
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    let after = fresh_read(&mut link, &id, 2, "r1");
    check!(matches!(after, Err(MOVED | RETRY)), "a fresh read asked under a higher hold gave {after:?}");
    check!(a.stopped().is_empty(), "A stopped whole for one table: {:?}", a.stopped());
    Ok(())
}

/// The point of a server that follows the table is its holder's to answer
/// (2.13), who looks first too.
fn a_beaten_holder_answers_no_follower_s_point() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let da = FaultDisk::new(who(41), &world);
    let a = shared(r, &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let db = FaultDisk::after(&da, who(42));
    let b = shared(r, &db, 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(nb)), "B does not follow A");
    check!(turn(&[&a, &b], 5_000, || point(&b, nb) == Some(true)), "no point of B's is reached");
    let _held = [&da, &db].map(|d| d.pause(&[Op::HardLink], "hold-3"));
    let _touch = held_up(&da)?;
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    let after = point(&b, nb);
    check!(after == Some(false), "a point the holder, beaten, was asked for was reached: {after:?}");
    Ok(())
}

/// Three servers, each with a root of its own, server 0 leading: a point of
/// `TABLE` at server `asks` is reached, and not once a hold is made above
/// that of each of `beaten`.
fn three(asks: usize, beaten: &[usize]) -> Result<(), String> {
    let (world, hosts) = (World::new(), ports(3));
    let dirs = Scratch::cluster(3);
    let disks: Vec<Arc<FaultDisk>> = [41, 42, 43].map(|pid| FaultDisk::new(who(pid), &world)).into();
    let mut ups = Vec::new();
    for (me, disk) in disks.iter().enumerate() {
        ups.push(lost::member(&dirs, disk, &hosts, me, &[TABLE, OTHER])?);
    }
    let all: Vec<&Up> = ups.iter().collect();
    check!(turn(&all, 20_000, || lost::leads_all(all[0], 2)), "server 0 never leads both tables");
    // Each server's first open is `TABLE`'s.
    check!(turn(&all, 10_000, || all.iter().all(|u| u.s.is_open(1))), "a server never opens the table");
    let up = all[asks];
    check!(turn(&all, 10_000, || point(up, 1) == Some(true)), "no point at server {asks} is reached with all held");
    // Each look at group 1, which no lease's touch looks at, is held up:
    // answered at once, it would lose the table before a leader has the
    // voices its word waits for, whatever else its word waits for.
    let mut held = Vec::new();
    for &b in beaten {
        held.push(disks[b].pause(&[Op::HardLink], "hold-3"));
        held.push(disks[b].pause(&[Op::FileIdOf], "1/hold-*"));
        plant_hold(dirs[b].path(), TABLE, 1, 2, NOBODY)?;
    }
    let after = point(up, 1);
    check!(held.iter().skip(1).step_by(2).all(Pause::try_arrived), "a server beaten never looked");
    held.iter().for_each(Pause::go);
    check!(after == Some(false), "a point at server {asks} was reached, {beaten:?} beaten: {after:?}");
    check!(up.stopped().is_empty(), "server {asks} stopped: {:?}", up.stopped());
    Ok(())
}

/// A follower's point is answered by its leader's word (`raft-readindex`),
/// and the leader's look must stand behind that word.
fn a_fresh_point_a_beaten_leader_is_asked_for_is_not_reached() -> Result<(), String> {
    three(1, &[0])
}

/// A leader's point needs a majority's word that it leads yet, and a
/// follower speaks for its folder too: its look must stand behind its word.
fn a_beaten_follower_s_voice_reaches_no_fresh_point() -> Result<(), String> {
    three(0, &[1, 2])
}
