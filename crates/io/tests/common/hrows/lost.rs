//! Rows of a table lost while the server runs on (spec/DISK.md 2.6): what
//! was asked of its log before the loss, and what its readers are told.

use std::cell::Cell;

use ::io::kthread::Call;
use wire::code::{MOVED, NO_LEADER, RETRY};

use super::*;
use crate::common::client::{self, Client};

pub const LOST_ROWS: &[(&str, Row)] = &[
    ("a_read_back_asked_before_a_loss_stops_no_server", a_read_back_asked_before_a_loss_stops_no_server),
    (
        "a_table_lost_while_closed_is_taken_again_before_it_answers",
        a_table_lost_while_closed_is_taken_again_before_it_answers,
    ),
    ("a_slow_create_of_one_table_loses_no_other", a_slow_create_of_one_table_loses_no_other),
    ("a_table_another_start_holds_is_known_and_waits_alone", a_table_another_start_holds_is_known_and_waits_alone),
    ("an_id_s_write_into_a_deleted_folder_stops_no_server", an_id_s_write_into_a_deleted_folder_stops_no_server),
    ("a_voter_whose_note_and_folder_went_forgets_nothing", a_voter_whose_note_and_folder_went_forgets_nothing),
    ("a_table_begun_by_a_server_alone_is_not_begun_again", a_table_begun_by_a_server_alone_is_not_begun_again),
];

/// How a server loses its table.
#[derive(Clone, Copy, Debug)]
enum Loss {
    /// A hold above its own, and its own take of the table again held up.
    Beaten,
    /// The table's folder deleted, and its own take of it refused.
    Deleted,
}

/// DISK 2.6: a leader reads entries back from its log for a server that is
/// far behind. The table is lost after it asked and before the reader came
/// to the ask: the answer has nothing in it while the table is lost, or
/// broken once its folder was deleted. The copy that asked is gone either
/// way, so the server runs on.
fn a_read_back_asked_before_a_loss_stops_no_server() -> Result<(), String> {
    for loss in [Loss::Beaten, Loss::Deleted] {
        read_back_across(loss).map_err(|e| format!("{loss:?}: {e}"))?;
    }
    Ok(())
}

/// Server `me` of three, each with a root and a disk of its own, server 0
/// leading, with room in memory for few of the log's entries. It opens
/// `tables`.
pub(super) fn member(
    dirs: &[Scratch],
    disk: &Arc<FaultDisk>,
    hosts: &[String],
    me: usize,
    tables: &[&str],
) -> Result<Up, String> {
    let halts: Halts = Arc::default();
    let h = Arc::clone(&halts);
    let raft = kernel::Dials {
        memory_cap: 16 << 10,
        transfer: Some((kernel::Dials::EVERY_GROUP, 0)),
        ..kernel::Dials::default()
    };
    let o = Opts {
        disk: Arc::clone(disk) as Arc<dyn Disk>,
        lease: DIALS,
        raft,
        threads: Threads::One,
        wake: Some(kthread::unpark(thread::current())),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        ..Opts::new("shop".into(), hosts.to_vec(), me, dirs[me].path().to_path_buf())
    };
    let s = Server::start(o).map_err(|e| format!("server {me}: {e}"))?;
    for table in tables {
        open(&s, table);
    }
    let pid = 41 + u32::try_from(me).map_err(|e| e.to_string())?;
    Ok(Up { s, disk: Arc::clone(disk), host: hosts[me].clone(), pid, halts })
}

/// Whether `up` leads each group of its `n` tables, each grown to three
/// voters (call 4's group rows, which end with the voters, the learners and
/// whom another server of the folder holds the group for, none here).
pub(super) fn leads_all(up: &Up, n: usize) -> bool {
    let a = up.s.call(Call::Health(Room::new(1 << 16)));
    let room = a.room.expect("call 4 lends its room back");
    let mut r = wire::Reader::new(room.filled(a.line));
    let mut led = 0;
    while let (Ok(kind), Ok(len)) = (r.u8(), r.varint()) {
        let Ok(body) = r.take(len) else { break };
        led += usize::from(kind == wire::line::health::GROUP && body.get(18) == Some(&1) && body.ends_with(&[3, 0, 0]));
    }
    led == 2 * n
}

fn read_back_across(loss: Loss) -> Result<(), String> {
    let (world, hosts) = (World::new(), ports(3));
    let dirs = Scratch::cluster(3);
    let disks: Vec<Arc<FaultDisk>> = [41, 42, 43].map(|pid| FaultDisk::new(who(pid), &world)).into();
    let mut ups = Vec::new();
    for (me, disk) in disks.iter().enumerate() {
        ups.push(member(&dirs, disk, &hosts, me, &[TABLE, OTHER])?);
    }
    let all: Vec<&Up> = ups.iter().collect();
    check!(turn(&all, 20_000, || leads_all(all[0], 2)), "server 0 never leads both tables");
    // The entry that ends a group's growth follows the count of its voters
    // (HEAL 2.4): with its founder stopped before that, it has no leader.
    let _ = turn(&all, 300, || false);
    let r = dirs[0].path();
    let word = hold_word(r, TABLE, 0, 1)?;
    let stats = Arc::clone(ups[0].s.stats());
    let backs = || stats.backs.load(Ordering::Acquire);
    // Server 2 misses writes to both tables, and server 0 feeds it once it is
    // back. A busy machine can hold server 0 up so long that server 1 leads
    // then and feeds it: it goes and comes back again.
    let mut read = None;
    for seed in 0..5 {
        check!(ups.pop().is_some_and(Up::stop), "server 2's stop is not clean");
        let two: Vec<&Up> = ups.iter().collect();
        for table in [TABLE, OTHER] {
            let mut o = load::Opts::new("shop", &hosts[..1], table, FIRST + seed);
            (o.window, o.bytes, o.rows) = (64, 1_000, 500);
            let writer = thread::spawn(move || Load::new(o).run(1_000, &AtomicBool::new(false), true).map(|_| ()));
            check!(turn(&two, 30_000, || writer.is_finished()), "the writes never end");
            writer.join().map_err(|_| "the load panicked")?.map_err(|e| format!("the load: {e}"))?;
        }
        // Server 2's own pin holds what it needs in memory a while after its
        // stop; past it, that is read back: one table's ask is read, held up
        // at its first file, and the other's waits behind it.
        let _ = turn(&two, 1_500, || false);
        check!(turn(&two, 10_000, || leads_all(two[0], 2)), "server 0 leads no more");
        let before = backs();
        let held = disks[0].pause(&[Op::OpenRead], &format!("{word}-*"));
        ups.push(member(&dirs, &disks[2], &hosts, 2, &[TABLE, OTHER])?);
        let all: Vec<&Up> = ups.iter().collect();
        if turn(&all, 10_000, || backs() >= before + 2) {
            read = Some(held);
            break;
        }
    }
    let read = read.ok_or("the leader reads no entry back for each table")?;
    check!(read.arrived(), "the reader reads nothing");
    let all: Vec<&Up> = ups.iter().collect();
    let mut again = Vec::new();
    for table in [TABLE, OTHER] {
        match loss {
            Loss::Beaten => {
                again.push(disks[0].pause(&[Op::HardLink], "hold-3"));
                plant_hold(r, table, 0, 2, NOBODY)?;
            }
            Loss::Deleted => {
                rm_all(&r.join("data").join(table)).map_err(|e| format!("{table}'s folder: {e}"))?;
            }
        }
    }
    let writers = [TABLE, OTHER].map(|t| Writer::new(&hosts[0], t, 0xb1, 0));
    let came = [const { Cell::new(false) }; 2];
    let anew = || match loss {
        Loss::Beaten => {
            again.iter().zip(&came).for_each(|(p, came)| came.set(came.get() || p.try_arrived()));
            came.iter().all(Cell::get)
        }
        Loss::Deleted => [TABLE, OTHER].iter().all(|t| all[0].s.why(t).is_some_and(|w| w.starts_with("broken"))),
    };
    check!(turn(&all, 5_000, || !leads(&all[0].s)), "server 0 leads on with its table lost");
    check!(turn(&all, 5_000, anew), "server 0 never takes both tables again");
    let _ = turn(&all, 200, || false);
    read.go();
    let _ = turn(&all, 1_000, || false);
    let _ = writers.map(Writer::end);
    again.iter().for_each(Pause::go);
    let _ = turn(&all, 500, || false);
    check!(all[0].stopped().is_empty(), "the server stopped for an old read-back: {:?}", all[0].stopped());
    Ok(())
}

/// DISK 2.6: a table lost while no copy of it is open here has no copy to
/// tell. Opened again, it is lost first and taken again: no copy starts on
/// a folder this server does not hold, which would answer under another's
/// hold, with an empty log.
fn a_table_lost_while_closed_is_taken_again_before_it_answers() -> Result<(), String> {
    for threads in [Threads::One, Threads::Group] {
        lost_while_closed(threads).map_err(|e| format!("{threads:?}: {e}"))?;
    }
    Ok(())
}

fn lost_while_closed(threads: Threads) -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let d = FaultDisk::new(who(41), &world);
    let a = start_on(r, &d, 41, (journal::Dials::SHELL, threads), thread::current())?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "the server answers {} of 10 writes", w.count());
    // Closed with a flush of its lines held up; the look after it finds a
    // hold above, of a start with no record.
    let flush = d.pause(&[Op::SyncData], &format!("{}-*", hold_word(r, TABLE, 0, 1)?));
    check!(turn(&[&a], 2_000, || flush.try_arrived()), "the journal never came to a flush");
    let _ = a.s.call(Call::Close { resource: na });
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    flush.go();
    let first = w.end();
    let _ = turn(&[&a], 200, || false);
    let again = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(again)), "the table opened again is never held: {:?}", a.stopped());
    check!(top(r, TABLE, 0) == Some(3), "it is led under hold-{:?}, not its own hold-3", top(r, TABLE, 0));
    let w = Writer::new(&a.host, TABLE, 0xb1, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "the server answers {} of 10 writes after", w.count());
    let after = w.end();
    check!(a.stop(), "the server's stop is not clean");
    kept(r, TABLE, &[(FIRST, first), (0xb1, after)])
}

/// DISK 2.9 and 2.10: the start after one that was killed on a machine
/// where only its lease judges it, and so looks live a while yet, knows its
/// table: a client that asks before the app's open is told `retry`, never
/// that no such table is here. The open waits, and says who holds it;
/// another table's open goes on beside it; and the table is held once the
/// lease is judged.
fn a_table_another_start_holds_is_known_and_waits_alone() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let a = start(r, &FaultDisk::new(who_ns2(41), &world), 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "A answers {} of 10 writes", w.count());
    let (word, at) = (hold_word(r, TABLE, 0, 1)?, a.host.clone());
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let mut c = Client::new(&b.host);
    let code = |c: &mut Client, ask: u64| {
        let mut m = Vec::new();
        client::write(&mut m, ask, 1, 0);
        c.send(&client::sealed(&m));
        let _ = turn(&[&a, &b], 2_000, || !c.codes(ask).is_empty());
        c.codes(ask)
    };
    let before = code(&mut c, 1);
    check!(before == [RETRY], "a client that asks before the open is told {before:?}");
    let (nb, no) = (open(&b.s, TABLE), open(&b.s, OTHER));
    check!(turn(&[&a, &b], 5_000, || b.s.is_open(no)), "the other table's open waits too");
    let record = r.join("data").join("#log").join(&word);
    let who = format!("held\n{at}\n{}\n{}", who_ns2(41).host.unwrap_or_default(), record.display());
    check!(b.s.why(TABLE) == Some(who.clone()), "B says {:?}, not {who:?}", b.s.why(TABLE));
    // Until the reader has found A's hold, as for a group with no leader.
    let held = (2..).map(|ask| code(&mut c, ask)).find(|told| told != &[NO_LEADER]);
    check!(held == Some(vec![MOVED]), "a client that asks while A holds the table is told {held:?}");
    let answered = w.end();
    a.die(&world);
    check!(turn(&[&b], 10_000, || b.holds(nb)), "B never holds the table: {:?}", b.stopped());
    check!(b.s.why(TABLE).is_none(), "a table held says {:?}", b.s.why(TABLE));
    check!(b.stop(), "B's stop is not clean");
    kept(r, TABLE, &[(FIRST, answered)])
}

/// DISK 2.6 and 2.9: the table's folder is deleted while the store thread
/// writes its id there. That write fails, and a look says why: the table is
/// lost, not the disk. It is taken again, and the open goes on.
fn an_id_s_write_into_a_deleted_folder_stops_no_server() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let d = FaultDisk::new(who(41), &world);
    let a = start(r, &d, 41)?;
    // Each group's `start` is written by the take, then again with the id.
    let mut write = d.pause(&[Op::Rename], "start-*.new");
    let na = open(&a.s, TABLE);
    for k in 1..=2 {
        check!(turn(&[&a], 5_000, || write.try_arrived()), "the take writes {} start files, not 2", k - 1);
        let next = d.pause(&[Op::Rename], "start-*.new");
        std::mem::replace(&mut write, next).go();
    }
    check!(turn(&[&a], 5_000, || write.try_arrived()), "the id is never written");
    rm_all(&r.join("data").join(TABLE)).map_err(|e| e.to_string())?;
    write.go();
    check!(turn(&[&a], 10_000, || a.holds(na)), "the open never ends: {:?}", a.stopped());
    check!(a.stop(), "the server's stop is not clean");
    Ok(())
}

/// DISK 2.5, `dir-lease.7`: a server judged by its touch holds `orders`, and
/// its create of `stock` waits on a flush for far longer than its lease. Its
/// record is touched all the while, so the server that waits for `orders` does
/// not get it.
fn a_slow_create_of_one_table_loses_no_other() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let da = FaultDisk::new(who_ns2(41), &world);
    let a = start(r, &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds orders");
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.s.why(TABLE).is_some()), "B does not wait for orders");
    // Its group 0's `start` is written by the take, then again with the id.
    let writes = || da.pause(&[Op::SyncAll], &format!("{OTHER}/0/start-*"));
    let take = writes();
    let _ = open(&a.s, OTHER);
    check!(turn(&[&a, &b], 5_000, || take.try_arrived()), "stock is never taken");
    let slow = writes();
    take.go();
    check!(turn(&[&a, &b], 5_000, || slow.try_arrived()), "stock is never created");
    let lost = turn(&[&a, &b], 2_000, || b.s.is_open(nb));
    slow.go();
    check!(!lost, "B took orders from A while A's create of stock waited on the disk");
    check!(turn(&[&a, &b], 5_000, || a.holds(na)), "A leads orders no more");
    Ok(())
}

/// DISK 2.9: a server alone in its `hosts` begins a table and answers writes.
/// Then two more stand in `hosts` with it: the three have one table, every
/// row in it. Where the two came first and began the table without the first,
/// that one does not start, and says why.
fn a_table_begun_by_a_server_alone_is_not_begun_again() -> Result<(), String> {
    for late in [false, true] {
        let (world, hosts, dirs) = (World::new(), ports(3), Scratch::cluster(3));
        let server = |hosts: &[String], me: usize, pid: u32| {
            member(&dirs, &FaultDisk::new(who(pid), &world), hosts, me, &[TABLE])
        };
        let alone = server(&hosts[..1], 0, 41)?;
        check!(turn(&[&alone], 10_000, || leads(&alone.s)), "the server alone never leads the table");
        let w = Writer::new(&hosts[0], TABLE, FIRST, 0);
        check!(turn(&[&alone], 15_000, || w.count() >= 30), "it answers {} of 30 writes", w.count());
        let answered = [(FIRST, w.end())];
        check!(alone.stop(), "its stop is not clean");
        if late {
            let (one, two) = (server(&hosts, 1, 42)?, server(&hosts, 2, 43)?);
            check!(turn(&[&one, &two], 20_000, || leads(&one.s) || leads(&two.s)), "the two never begin the table");
            let why = server(&hosts, 0, 44).err().unwrap_or_default();
            let (root, theirs) = (dirs[0].path().display(), why.split(' ').find(|w| w.contains("/objects/id-")));
            let says = format!(
                "the table orders was begun twice, once in {root} by a server alone in its hosts, and once by the \
                 other servers of this hosts list: {} names theirs. The rows of one are not in the other. Start \
                 this server with only its own address in hosts to read what it has, or give it an empty dir to \
                 join the others",
                theirs.unwrap_or_default()
            );
            check!(why.ends_with(&says), "the first starts beside another table: {why:?}");
        } else {
            let (zero, one, two) = (server(&hosts, 0, 44)?, server(&hosts, 1, 42)?, server(&hosts, 2, 43)?);
            check!(turn(&[&zero, &one, &two], 20_000, || leads_all(&zero, 1)), "the three never share the table");
            kept(dirs[0].path(), TABLE, &answered)?;
        }
    }
    Ok(())
}

/// DISK 2.3: of three servers one is stopped, one is killed, and the last
/// one's note and table folder are deleted under it, its log still there: it
/// begins no copy anew, and says the table is broken. The stopped one comes
/// back. No majority of the two knows the answered writes, so none leads
/// until the killed one is back, and then with all of them.
fn a_voter_whose_note_and_folder_went_forgets_nothing() -> Result<(), String> {
    let (world, hosts, dirs) = (World::new(), ports(3), Scratch::cluster(3));
    let server = |me: usize, pid: u32| member(&dirs, &FaultDisk::new(who(pid), &world), &hosts, me, &[TABLE]);
    let (zero, one, two) = (server(0, 41)?, server(1, 42)?, server(2, 43)?);
    check!(turn(&[&zero, &one, &two], 20_000, || leads_all(&zero, 1)), "server 0 never leads the table");
    let _ = turn(&[&zero, &one, &two], 300, || false);
    check!(two.stop(), "server 2's stop is not clean");
    let w = Writer::new(&hosts[0], TABLE, FIRST, 0);
    check!(turn(&[&zero, &one], 15_000, || w.count() >= 30), "server 0 answers {} of 30 writes", w.count());
    let answered = [(FIRST, w.end())];
    zero.die(&world);
    let data = dirs[1].path().join("data");
    for gone in ["#held", TABLE] {
        rm_all(&data.join(gone)).map_err(|e| format!("{gone}: {e}"))?;
    }
    let broken = || one.s.why(TABLE).is_some_and(|w| w.starts_with("broken\njournal-unreadable\n"));
    check!(
        turn(&[&one], 5_000, broken),
        "server 1 says {:?}, its folder made: {}",
        one.s.why(TABLE),
        data.join(TABLE).exists()
    );
    let two = server(2, 53)?;
    check!(!turn(&[&one, &two], 3_000, || leads(&one.s) || leads(&two.s)), "one leads on less than was answered");
    let zero = server(0, 51)?;
    check!(turn(&[&zero, &one, &two], 20_000, || leads(&zero.s)), "server 0 does not lead once it is back");
    kept(dirs[0].path(), TABLE, &answered)
}
