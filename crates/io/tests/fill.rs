//! A server long away is given its leader's saved rows (spec/DISK.md 2.15):
//! three real servers on real sockets, one of them away while the others
//! save, on the real disk or a `FaultDisk`.

mod common;

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::disk::{Disk, Hooked, RealDisk};
use ::io::line::TAKE_ROOM;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;

use common::fault::{FaultDisk, Keep, Op, World};
use common::fills::{stands, Three, AWAY};
use common::server::{leads, open, opts, ports, turn_all};
use common::who;
use wire::raft_heal::CHUNK_MOST;

/// Sleeps `ms`.
fn nap(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

fn a_server_long_away_is_given_the_saved_rows(threads: Threads) {
    let t = Three::away(threads, 64 << 20);
    let third = t.roots[AWAY].began(Arc::new(RealDisk)).unwrap();
    assert!(t.caught_up(&third, 20_000), "{:?} behind {:?}", stands(&third), stands(&t.here[0]));
    t.saved_later();
    let root = t.holds_after(third);
    assert!(root.came(2) >= 2, "{} files of saved rows came for two groups", root.came(2));
}

#[test]
fn a_server_long_away_is_given_the_saved_rows_under_one() {
    a_server_long_away_is_given_the_saved_rows(Threads::One);
}

#[test]
fn a_server_long_away_is_given_the_saved_rows_under_group() {
    a_server_long_away_is_given_the_saved_rows(Threads::Group);
}

#[test]
fn a_server_long_away_is_given_the_saved_rows_under_shared() {
    a_server_long_away_is_given_the_saved_rows(Threads::Shared(2));
}

/// The third dies, or its power goes, at a call of the disk as saved rows
/// come, and starts again: it is given them again, or has them.
#[test]
fn a_server_that_ends_as_saved_rows_come_gets_them_after() {
    for (cut, op, name) in [
        (false, Op::WriteAllAt, "rows/came-*.new"),
        (false, Op::SyncAll, "rows/came-*.new"),
        (true, Op::Rename, "rows/came-*.new"),
        (true, Op::SyncDir, "rows"),
        (false, Op::Rename, "start-*.new"),
        (true, Op::Rename, "start-*.new"),
    ] {
        let at = format!("{op:?} {name}, {}", if cut { "its power cut" } else { "killed" });
        let t = Three::away(Threads::Shared(2), 64 << 20);
        let world = World::new();
        let d = FaultDisk::new(who(41), &world);
        d.track();
        // Its own take writes a `start` of each group before any comes.
        let third = t.roots[AWAY].began(Arc::clone(&d) as Arc<dyn Disk>).unwrap();
        if cut {
            d.cut_at(op, name, Keep::Nothing);
        } else {
            d.crash_at(op, name);
        }
        let _ = t.caught_up(&third, 10_000);
        assert!(d.down(), "{at}: no such call");
        drop(third);
        world.kill(41);
        t.roots[0].halts.lock().unwrap().clear();
        let d = FaultDisk::after(&d, who(42));
        let third = t.roots[AWAY].began(Arc::clone(&d) as Arc<dyn Disk>).unwrap();
        assert!(t.caught_up(&third, 20_000), "{at}: {:?} behind {:?}", stands(&third), stands(&t.here[0]));
        t.saved_later();
        let sides: Vec<String> = (0..2).flat_map(|g| t.roots[AWAY].files(g)).filter(|n| n.ends_with(".new")).collect();
        assert!(sides.is_empty(), "{at}: {sides:?} left");
        t.holds_after(third);
    }
}

/// A disk that refuses the rows that come, or their name once they are here
/// whole, leaves the copy as it was; it is given them again, and has them
/// once the disk takes them.
#[test]
fn saved_rows_a_disk_refuses_come_again() {
    for call in [Op::WriteAllAt, Op::Rename] {
        let t = Three::away(Threads::Shared(2), 64 << 20);
        let (full, refused) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU64::new(0)));
        let (f, n) = (Arc::clone(&full), Arc::clone(&refused));
        let hook = move |op, path: &Path| {
            let came = path.file_name().is_some_and(|p| p.to_string_lossy().starts_with("came-"));
            if came && op == call && f.load(Ordering::Acquire) {
                n.fetch_add(1, Ordering::AcqRel);
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            Ok(())
        };
        let third = t.roots[AWAY].began(Arc::new(Hooked { hook, free: None })).unwrap();
        let all: Vec<&Server> = t.here.iter().chain([&third]).collect();
        let many = || refused.load(Ordering::Acquire) >= 4;
        assert!(turn_all(&all, &mut Room::new(TAKE_ROOM), 20_000, many), "{call:?}: {refused:?} refused");
        assert!(third.why("orders").is_none(), "{call:?}: {:?}", third.why("orders"));
        full.store(false, Ordering::Release);
        assert!(t.caught_up(&third, 20_000), "{call:?}: {:?} behind {:?}", stands(&third), stands(&t.here[0]));
        t.saved_later();
        t.holds_after(third);
    }
}

/// The disk of the server they go to is stuck: of a file larger than what it
/// may be owed, no more goes than that, and the rest once the disk goes on.
#[test]
fn saved_rows_go_no_further_than_the_other_disk_allows() {
    const OWED: u64 = 4 << 20;
    let reads = Arc::new(AtomicU64::new(0));
    let n = Arc::clone(&reads);
    let hook = move |op, path: &Path| {
        let saved = path.parent().is_some_and(|p| p.ends_with("rows"));
        n.fetch_add(u64::from(saved && op == Op::ReadAt), Ordering::AcqRel);
        Ok(())
    };
    // Two files of 6 MB each, and three times as much logged after the third went.
    let t = Three::away_after(Threads::Shared(2), 64 << 20, (1600, 5000), Arc::new(Hooked { hook, free: None }));
    let sizes = [0, 1].map(|g| {
        let name = t.roots[0].newest(g).saved.map(|s| ::io::saves::name(&s)).unwrap();
        t.roots[0].folder(g).join("rows").join(name).metadata().unwrap().len()
    });
    assert!(sizes.iter().all(|s| *s > OWED + (1 << 20)), "files of {sizes:?} bytes");
    reads.store(0, Ordering::Release);
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let stuck = d.pause(&[Op::SyncData], "rows/came-*.new");
    let third = t.roots[AWAY].began(Arc::clone(&d) as Arc<dyn Disk>).unwrap();
    let all: Vec<&Server> = t.here.iter().chain([&third]).collect();
    assert!(turn_all(&all, &mut Room::new(TAKE_ROOM), 20_000, || stuck.try_arrived()), "no flush of a file");
    let _ = turn_all(&all, &mut Room::new(TAKE_ROOM), 1_500, || false);
    // A read a chunk, and a first chunk's head.
    let (read, owed) = (reads.load(Ordering::Acquire), 2 * (OWED / CHUNK_MOST + 2));
    assert!(read > owed / 4 && read <= owed, "{read} reads of files of {sizes:?} bytes, and {owed} at most");
    stuck.go();
    assert!(t.caught_up(&third, 30_000), "{:?} behind {:?}", stands(&third), stands(&t.here[0]));
    t.saved_later();
    t.holds_after(third);
}

/// The rows that came have no change but the last of each row, and the lines
/// the third had from before them lack those between: its log begins after
/// them, in this life of its server and in the next.
#[test]
fn the_log_of_a_copy_replaced_begins_after_the_rows_that_came() {
    let mut t = Three::away(Threads::Shared(2), 64 << 20);
    let mut third = t.roots[AWAY].began(Arc::new(RealDisk)).unwrap();
    for life in 0..2 {
        assert!(t.caught_up(&third, 20_000), "{:?} behind {:?}", stands(&third), stands(&t.here[0]));
        let all: Vec<&Server> = t.here.iter().chain([&third]).collect();
        // Past another save of the third's, whose file is its own.
        t.last = (0x30 + life, t.roots[0].wrote(&all, 0x30 + life, 400));
        assert!(t.caught_up(&third, 20_000), "{:?} behind {:?}", stands(&third), stands(&t.here[0]));
        t.log_begins_after_rows_that_came(&all, &t.roots[0].hosts[AWAY], 0);
        assert!(third.stop());
        third = t.roots[AWAY].began(Arc::new(RealDisk)).unwrap();
    }
    t.holds_after(third);
}

/// A second server on the third's root follows a group there as saved rows
/// replace the third's copy of it, with no write after: it has them too, and
/// so has the copy it takes once the third stops. Or its follower is held up
/// from before the rows have their name until it has taken the group.
fn a_server_that_follows_a_copy_replaced_has_the_rows_that_came(late: bool) {
    let mut t = Three::away(Threads::Shared(2), 64 << 20);
    assert!(t.here.drain(..).all(Server::stop));
    let (root, own) = (&t.roots[AWAY], ports(1));
    let (named, stuck) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    // Ten seconds at most, so that a red row ends.
    let waits = |on: &Arc<AtomicBool>, until: bool| {
        let on = Arc::clone(on);
        move || (0..5_000).take_while(|_| on.load(Ordering::Acquire) != until).for_each(|_| nap(2))
    };
    let (names, goes) = (waits(&named, true), waits(&stuck, false));
    let hook = move |op, path: &Path| {
        if op == Op::Rename && path.file_name().is_some_and(|p| p.to_string_lossy().starts_with("came-")) {
            names();
        }
        Ok(())
    };
    let (mut room, old) = (Room::new(TAKE_ROOM), root.newest(0).word);
    let third = root.began(Arc::new(Hooked { hook, free: None })).unwrap();
    assert!(turn_all(&[&third], &mut room, 10_000, || (0..2).all(|g| root.newest(g).word != old)), "it takes both");
    let word = root.newest(0).word;
    let hook = move |_, _: &Path| {
        if thread::current().name() == Some("fero-reader") {
            goes();
        }
        Ok(())
    };
    let o = opts(&root.dir, &own, 0, &root.halts);
    let o =
        Opts { lease: common::DIALS, threads: Threads::Shared(2), disk: Arc::new(Hooked { hook, free: None }), ..o };
    let other = Server::start(o).unwrap();
    open(&other, "orders");
    let follows = || stands(&other).iter().all(|g| g.1 > 0);
    assert!(turn_all(&[&third, &other], &mut room, 10_000, follows), "{:?}", stands(&other));
    t.here = t.roots[..AWAY].iter().map(|r| r.began(Arc::new(RealDisk)).unwrap()).collect();
    let all: Vec<&Server> = t.here.iter().chain([&third, &other]).collect();
    // A group of the third's whose copy was replaced, as server `s` has it.
    let came = |g: u16| root.newest(g).word == word && root.files(g).iter().any(|n| n.starts_with("came-"));
    let has = |s: &Server| {
        let (lead, now) = (stands(all[0]), stands(s));
        (0..2).find(|&g| leads(all[0]) && came(g) && now[usize::from(g)].1 >= lead[usize::from(g)].0)
    };
    assert!(!turn_all(&all, &mut room, 1_000, || has(&third).is_some()), "the rows have a name");
    stuck.store(late, Ordering::Release);
    named.store(true, Ordering::Release);
    let on = if late { &third } else { &other };
    assert!(turn_all(&all, &mut room, 10_000, || has(on).is_some()), "{:?}, on {:?}", stands(&other), stands(&third));
    let g = has(on).unwrap();
    if !late {
        t.log_begins_after_rows_that_came(&all, &own[0], g);
    }
    let least = stands(&third)[usize::from(g)].1;
    assert!(third.stop());
    let all: Vec<&Server> = t.here.iter().chain([&other]).collect();
    let took = || root.newest(g).word != word || other.why("orders").is_some();
    assert!(turn_all(&all, &mut room, 10_000, took), "it takes nothing");
    stuck.store(false, Ordering::Release);
    let has = || stands(&other)[usize::from(g)].1 >= least || other.why("orders").is_some();
    assert!(turn_all(&all, &mut room, 10_000, has), "{:?} behind {least}", stands(&other));
    assert!(other.why("orders").is_none(), "{:?}", other.why("orders"));
    assert!(other.stop());
    let third = root.began(Arc::new(RealDisk)).unwrap();
    t.holds_after(third);
}

#[test]
fn a_server_that_follows_has_the_rows_that_replace_a_copy() {
    a_server_that_follows_a_copy_replaced_has_the_rows_that_came(false);
}

#[test]
fn a_server_that_takes_a_copy_replaced_as_it_followed_has_the_rows_that_came() {
    a_server_that_follows_a_copy_replaced_has_the_rows_that_came(true);
}

#[test]
fn a_file_for_a_hold_that_fell_is_told_it_did_not_come() {
    common::fills::a_file_for_a_hold_that_fell_is_told_it_did_not_come().unwrap();
}

#[test]
fn each_limit_of_a_send_holds() {
    let red = rule::plants::red(common::fills::FILL_ROWS.iter().copied());
    assert!(red.is_empty(), "{red:#?}");
}
