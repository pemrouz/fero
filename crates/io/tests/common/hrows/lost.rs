//! Rows of a table lost while the server runs on (spec/DISK.md 2.6): what
//! was asked of its log before the loss, and what its readers are told.

use std::cell::Cell;

use super::*;

pub const LOST_ROWS: &[(&str, Row)] =
    &[("a_read_back_asked_before_a_loss_stops_no_server", a_read_back_asked_before_a_loss_stops_no_server)];

/// How a server loses its table.
#[derive(Clone, Copy, Debug)]
enum Loss {
    /// A hold above its own, and its own take of the table again held up.
    Beaten,
    /// The table's folder deleted, and made anew by its own take.
    Deleted,
}

/// DISK 2.6: a leader reads entries back from its log for a server that is
/// far behind. The table is lost after it asked and before the reader came
/// to the ask: the answer has nothing in it while the table is lost, and
/// the table taken again after its folder was deleted holds no such entry.
/// The copy that asked is gone either way, so the server runs on.
fn a_read_back_asked_before_a_loss_stops_no_server() -> Result<(), String> {
    for loss in [Loss::Beaten, Loss::Deleted] {
        read_back_across(loss).map_err(|e| format!("{loss:?}: {e}"))?;
    }
    Ok(())
}

/// Server `me` of three, each with a root and a disk of its own, server 0
/// leading, with room in memory for few of the log's entries.
fn member(dirs: &[Scratch], disk: &Arc<FaultDisk>, hosts: &[String], me: usize) -> Result<Up, String> {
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
    open(&s, TABLE);
    open(&s, OTHER);
    let pid = 41 + u32::try_from(me).map_err(|e| e.to_string())?;
    Ok(Up { s, disk: Arc::clone(disk), host: hosts[me].clone(), pid, halts })
}

fn read_back_across(loss: Loss) -> Result<(), String> {
    let (world, hosts) = (World::new(), ports(3));
    let dirs = Scratch::cluster(3);
    let disks: Vec<Arc<FaultDisk>> = [41, 42, 43].map(|pid| FaultDisk::new(who(pid), &world)).into();
    let mut ups = Vec::new();
    for (me, disk) in disks.iter().enumerate() {
        ups.push(member(&dirs, disk, &hosts, me)?);
    }
    let all: Vec<&Up> = ups.iter().collect();
    check!(turn(&all, 20_000, || leads(&all[0].s)), "server 0 never leads both groups");
    check!(ups.pop().is_some_and(Up::stop), "server 2's stop is not clean");
    let two: Vec<&Up> = ups.iter().collect();
    for table in [TABLE, OTHER] {
        let mut o = load::Opts::new("shop", &hosts[..1], table, FIRST);
        (o.window, o.bytes, o.rows) = (64, 1_000, 500);
        let writer = thread::spawn(move || Load::new(o).run(1_000, &AtomicBool::new(false), true).map(|_| ()));
        check!(turn(&two, 30_000, || writer.is_finished()), "the writes never end");
        writer.join().map_err(|_| "the load panicked")?.map_err(|e| format!("the load: {e}"))?;
    }
    // Server 2's own pin holds what it needs in memory a while after its
    // stop; past it, that is read back: one table's ask is read, held up at
    // its first file, and the other's waits behind it.
    let _ = turn(&two, 1_500, || false);
    let r = dirs[0].path();
    let word = hold_word(r, TABLE, 0, 1)?;
    let stats = Arc::clone(ups[0].s.stats());
    let backs = || stats.backs.load(Ordering::Acquire);
    let before = backs();
    let read = disks[0].pause(&[Op::OpenRead], &format!("{word}-*"));
    ups.push(member(&dirs, &disks[2], &hosts, 2)?);
    let all: Vec<&Up> = ups.iter().collect();
    check!(turn(&all, 10_000, || backs() >= before + 2), "the leader reads no entry back for each table");
    check!(read.arrived(), "the reader reads nothing");
    let mut again = Vec::new();
    for table in [TABLE, OTHER] {
        match loss {
            Loss::Beaten => {
                again.push(disks[0].pause(&[Op::HardLink], "hold-3"));
                plant_hold(r, table, 0, 2, NOBODY)?;
            }
            Loss::Deleted => {
                fs::remove_dir_all(r.join("data").join(table)).map_err(|e| format!("{table}'s folder: {e}"))?;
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
        Loss::Deleted => [TABLE, OTHER].iter().all(|t| top(r, t, 1) == Some(1)),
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
