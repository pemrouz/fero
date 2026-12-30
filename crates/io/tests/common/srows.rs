//! The rows that need one server's threads put together (spec/SHELL.md
//! 2.2): `dir-lease.7`'s bite and `input-recorder.5`'s (2.9).
//!
//! `a_long_step_on_the_kernel_thread_keeps_the_lease`: a first life writes
//! some 600,000 writes through `load`, in a few thousand entries, and
//! stops cleanly. A second life, on `FaultDisk` with this machine's
//! identity and the lease table's short lease, opens the resource with a
//! piece cap past the journal's size, so its restore is one piece and one
//! `Boot` step that applies every write, longer than a whole lease. While
//! that step runs, a starter in another pid namespace, which judges the
//! holder by its lease alone, takes the table. With `.7` on, the lease
//! thread touches the record through the step and the starter's take
//! waits, naming the holder, until the holder stops; off, only the kernel
//! thread's ticks touch it, none comes during the step, and the starter
//! takes the table from a live holder.
//!
//! `a_kernel_fault_leaves_its_input_last_on_the_tape`: a server of one on
//! loopback leads, `load` writes, and the test thread posts a fresh point
//! of resource 1,000, never opened, which Node panics on after its record
//! as the caller's fault. The kernel thread must halt `Fault` with that
//! text, step Node no more, and the life's tape files must end with that
//! call, whole, with no digest after it. With `.5` off the halt comes at
//! once, and the buffer that holds the call is never written.
//!
//! `a_quiet_cluster_loses_no_member_link` (2.2; `link-pings.1`, the
//! kernel's marker): three servers in one process, Node's and the links'
//! `ping_ms` at 20, both leaders on server 0. Once it leads, 3 s of
//! quiet, 15 silence periods: no link closes for silence and none is
//! dialled again, since only Node's pings keep the link between servers 1
//! and 2. Off, nothing pings it and it falls silent.
//!
//! Two rows under `group` (2.15):
//!
//! `a_long_step_on_a_group_thread_keeps_the_lease`: the lease row with
//! both lives under `group`. The writes are of one partition, so the
//! second life's restore is one long `Boot` step on that group's thread.
//! With `.7` on the starter's take waits; off, the front touches the
//! record only once every kernel thread has ticked since its last touch,
//! none of that thread's comes during the step, and the starter takes the
//! table.
//!
//! `the_journal_s_stop_halts_every_kernel_thread`: a server of one under
//! `group` whose journal's next flush fails: the journal's stop halts the
//! process once, `dir-condemned` (129), and every kernel thread ends.
//!
//! `a_short_disk_refuses_writes_on_every_group_thread_until_freed`: the
//! same server on a disk with room for no new spare, as `server.rs`'s
//! short-disk row (spec/HEAL.md 2.11): each group thread refuses writes
//! `disk-full`, counted by the group of each refused write, and no thread
//! halts; once space is freed every write is taken.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, RealDisk};
use ::io::journal;
use ::io::kthread::Call;
use ::io::links::{self, Close};
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;
use wire::tape::{kind, Event};

use super::fault::{FaultDisk, World};
use super::jr::Opened;
use super::server::{self, leads, load_while_turning, open, ports, turn_all, turn_until, Halts};
use super::{open_as, tape_files, who, who_ns2, Row, Scratch, DIALS};
use crate::check;

/// The rows on one server's threads, or on three servers' in one process.
pub const SERVER_ROWS: &[(&str, Row)] = &[
    ("a_long_step_on_the_kernel_thread_keeps_the_lease", a_long_step_on_the_kernel_thread_keeps_the_lease),
    ("a_kernel_fault_leaves_its_input_last_on_the_tape", a_kernel_fault_leaves_its_input_last_on_the_tape),
    ("a_quiet_cluster_loses_no_member_link", a_quiet_cluster_loses_no_member_link),
    ("a_long_step_on_a_group_thread_keeps_the_lease", a_long_step_on_a_group_thread_keeps_the_lease),
    ("the_journal_s_stop_halts_every_kernel_thread", the_journal_s_stop_halts_every_kernel_thread),
    (
        "a_short_disk_refuses_writes_on_every_group_thread_until_freed",
        a_short_disk_refuses_writes_on_every_group_thread_until_freed,
    ),
    ("a_start_that_fails_after_its_open_lets_the_dir_go", a_start_that_fails_after_its_open_lets_the_dir_go),
    ("starts_on_a_taken_port_leave_no_segment", starts_on_a_taken_port_leave_no_segment),
];

/// A start refused once it holds the dir, its port taken by another
/// socket, in a process that lives on. The dir is let go: the same start
/// goes through once the port is free, not refused `dir-held` by the very
/// process that asks.
fn a_start_that_fails_after_its_open_lets_the_dir_go() -> Result<(), String> {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let taken = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let hosts = [taken.local_addr().map_err(|e| e.to_string())?.to_string()];
    let start = || Server::start(Opts { lease: DIALS, ..server::opts(&dir, &hosts, 0, &halts) });
    check!(start().is_err(), "a server started on a port another socket holds");
    drop(taken);
    let s = start().map_err(|e| format!("the port is free, and the start: {e}"))?;
    check!(s.stop(), "the server stopped with a panic, or its lock was not its own");
    Ok(())
}

/// An app that tries its start again until the port is free: each try is a
/// life of its own, and none leaves its first segment behind, 64 MiB of the
/// disk a try.
fn starts_on_a_taken_port_leave_no_segment() -> Result<(), String> {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let taken = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let hosts = [taken.local_addr().map_err(|e| e.to_string())?.to_string()];
    for _ in 0..3 {
        let r = Server::start(Opts { lease: DIALS, ..server::opts(&dir, &hosts, 0, &halts) });
        check!(r.is_err_and(|e| e.to_string().contains("in use")), "a start on a port another socket holds");
    }
    let mut left = Vec::new();
    for life in std::fs::read_dir(dir.path()).map_err(|e| e.to_string())?.flatten().filter(|e| e.path().is_dir()) {
        for f in std::fs::read_dir(life.path()).map_err(|e| e.to_string())?.flatten() {
            let bytes = f.metadata().map_err(|e| e.to_string())?.len();
            if bytes > 1 << 20 {
                left.push((f.file_name(), bytes));
            }
        }
    }
    check!(left.is_empty(), "3 starts that failed left {left:?}");
    Ok(())
}

/// The writes the first life makes: about half a second of `Boot` step on
/// the cloud box, past the lease's 300 ms.
const WRITES: u64 = 600_000;

/// A server of one on `dir` and `disk`, with a short lease and `piece` the
/// most a restore's piece holds, its groups on one kernel thread.
fn opts(dir: &Scratch, hosts: &[String], disk: Arc<dyn Disk>, piece: u64, halts: &Halts) -> Opts {
    Opts {
        disk,
        lease: DIALS,
        journal: journal::Dials { piece, ..journal::Dials::SHELL },
        threads: Threads::One,
        ..server::opts(dir, hosts, 0, halts)
    }
}

/// Server `me` of `hosts` on `dir` and the real disk, with `raft`'s and
/// `links`' dials, the test thread its main.
pub fn member_opts(
    dir: &Scratch,
    hosts: &[String],
    me: usize,
    raft: kernel::Dials,
    links: links::Dials,
    halts: &Halts,
) -> Opts {
    Opts { me, raft, links, ..opts(dir, hosts, Arc::new(RealDisk), journal::Dials::SHELL.piece, halts) }
}

/// The links' counts of every server: closes for silence, dials.
fn silent_and_dials(servers: &[&Server]) -> (u64, u64) {
    servers.iter().filter_map(|s| s.links()).fold((0, 0), |(c, d), l| (c + l.closes(Close::Silent), d + l.dials()))
}

fn a_quiet_cluster_loses_no_member_link() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let raft =
        kernel::Dials { ping_ms: 20, transfer: Some((kernel::Dials::EVERY_GROUP, 0)), ..kernel::Dials::default() };
    let links = links::Dials { ping_ms: 20, ..links::Dials::default() };
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        started.push(Server::start(member_opts(dir, &hosts, me, raft, links, &halts)).map_err(|e| e.to_string())?);
    }
    let servers: Vec<&Server> = started.iter().collect();
    for s in &servers {
        open(s, "orders");
    }
    let mut room = Room::new(1 << 20);
    let linked = || servers.iter().all(|s| s.links().is_some_and(|l| l.held().iter().sum::<usize>() == 2));
    check!(turn_all(&servers, &mut room, 30_000, || leads(servers[0]) && linked()), "server 0 leads, all linked");
    let (silent, dials) = silent_and_dials(&servers);
    let _ = turn_all(&servers, &mut room, 3_000, || false);
    let (silent2, dials2) = silent_and_dials(&servers);
    check!(silent2 == silent, "{} links closed for silence in 3 s of quiet", silent2 - silent);
    check!(dials2 == dials, "{} dials in 3 s of quiet", dials2 - dials);
    check!(leads(servers[0]), "server 0 still leads both groups");
    let h = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    check!(h.is_empty(), "a server stopped: {h:?}");
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    Ok(())
}

fn a_long_step_on_the_kernel_thread_keeps_the_lease() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = vec![TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()];
    let halts: Halts = Arc::default();
    // The first life: the writes, in entries of many writes each.
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts)).map_err(|e| e.to_string())?;
    open(&s, "orders");
    check!(turn_until(&s, 10_000, leads), "the first life leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x1ea5e);
    o.window = 256;
    o.rows = 100_000;
    load_while_turning(&[&s], o, WRITES, 60_000)?;
    let applied = s.stats().applied[0].load(Ordering::Acquire);
    check!(s.stop(), "the first life stops cleanly");

    // The second life, judged by its lease from another pid namespace.
    let world = World::new();
    let mine = FaultDisk::new(who(41), &world);
    let disk: Arc<dyn Disk> = Arc::clone(&mine) as Arc<dyn Disk>;
    let s = Server::start(opts(&dir, &hosts, disk, 1 << 40, &halts)).map_err(|e| e.to_string())?;
    let stats = Arc::clone(s.stats());
    open(&s, "orders");
    // The restore's one step runs once the steps stop moving for 30 ms.
    let (mut last, mut since) = (stats.steps.load(Ordering::Acquire), Instant::now());
    let end = Instant::now() + Duration::from_secs(30);
    while since.elapsed() < Duration::from_millis(30) || stats.restores.load(Ordering::Acquire) == 0 {
        check!(Instant::now() < end, "no long step came");
        let now = stats.steps.load(Ordering::Acquire);
        if now != last {
            (last, since) = (now, Instant::now());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let starter = FaultDisk::new(who_ns2(42), &world);
    let take = WaitingTake::start(&starter, &dir, &hosts[0])?;
    let still = stats.steps.load(Ordering::Acquire) == last;
    if take.took() {
        drop(s);
        return Err("the starter took the table from a live holder, whose kernel thread was in a long step".into());
    }
    let caught = turn_until(&s, 30_000, |s| s.stats().applied[0].load(Ordering::Acquire) >= applied);
    drop(s);
    take.ends()?;
    check!(still, "the starter's judgement outlasted the step: no bite here");
    check!(caught, "the second life restored what the first applied");
    let h = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    check!(h.is_empty(), "the server stopped: {h:?}");
    Ok(())
}

fn a_long_step_on_a_group_thread_keeps_the_lease() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = vec![TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()];
    let halts: Halts = Arc::default();
    let group = |o: Opts| Opts { threads: Threads::Group, ..o };
    // The first life: the writes, all in one partition, so one group.
    let s = Server::start(group(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts))).map_err(|e| e.to_string())?;
    open(&s, "orders");
    check!(turn_until(&s, 10_000, leads), "the first life leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x1ea5e);
    o.window = 256;
    o.rows = 100_000;
    load_while_turning(&[&s], o, WRITES, 60_000)?;
    let applied: Vec<u64> = s.stats().applied.iter().map(|a| a.load(Ordering::Acquire)).collect();
    check!(s.stop(), "the first life stops cleanly");

    // The second life, judged by its lease from another pid namespace.
    let world = World::new();
    let mine = FaultDisk::new(who(41), &world);
    let disk: Arc<dyn Disk> = Arc::clone(&mine) as Arc<dyn Disk>;
    let s = Server::start(group(opts(&dir, &hosts, disk, 1 << 40, &halts))).map_err(|e| e.to_string())?;
    open(&s, "orders");
    let views = s.views();
    check!(views.len() == 3, "{} kernel threads, not 3", views.len());
    // The restore's one step: a group's thread that asked a restore and
    // whose steps stop moving for 30 ms.
    let mut last: Vec<(u64, Instant)> =
        views.iter().map(|v| (v.stats.steps.load(Ordering::Acquire), Instant::now())).collect();
    let end = Instant::now() + Duration::from_secs(30);
    let long = loop {
        check!(Instant::now() < end, "no long step came");
        let found = views.iter().zip(&mut last).position(|(v, (steps, since))| {
            let now = v.stats.steps.load(Ordering::Acquire);
            if now != *steps {
                (*steps, *since) = (now, Instant::now());
            }
            v.thread != 0
                && v.stats.restores.load(Ordering::Acquire) > 0
                && since.elapsed() >= Duration::from_millis(30)
        });
        if let Some(k) = found {
            break k;
        }
        thread::sleep(Duration::from_millis(1));
    };
    let starter = FaultDisk::new(who_ns2(42), &world);
    let take = WaitingTake::start(&starter, &dir, &hosts[0])?;
    let still = views[long].stats.steps.load(Ordering::Acquire) == last[long].0;
    if take.took() {
        drop(s);
        return Err("the starter took the table from a live holder, whose group's thread was in a long step".into());
    }
    let caught = turn_until(&s, 30_000, |s| {
        s.stats().applied.iter().zip(&applied).all(|(a, &b)| a.load(Ordering::Acquire) >= b)
    });
    drop(s);
    take.ends()?;
    check!(still, "the starter's judgement outlasted the step: no bite here");
    check!(caught, "the second life restored what the first applied");
    let h = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    check!(h.is_empty(), "the server stopped: {h:?}");
    Ok(())
}

/// A starter's take of `orders` on a thread of its own: it judges the
/// holder by its record, and waits while that one is live.
struct WaitingTake {
    waited: Arc<AtomicBool>,
    thread: thread::JoinHandle<Result<(), String>>,
}

impl WaitingTake {
    /// The take by a start on `disk`, once it judged: it waits, naming
    /// the holder, or it took.
    fn start(disk: &Arc<FaultDisk>, dir: &Scratch, address: &str) -> Result<WaitingTake, String> {
        let (life, _) = open_as(disk, dir, address).map_err(|e| format!("the starter's open: {e}"))?;
        let d: Arc<dyn Disk> = Arc::clone(disk) as Arc<dyn Disk>;
        let o = Opened::new(life, d, dir.path().to_path_buf(), 1);
        let waited = Arc::new(AtomicBool::new(false));
        let w = Arc::clone(&waited);
        let thread = thread::spawn(move || {
            let told = |holder: Option<&str>| {
                if holder.is_some() {
                    w.store(true, Ordering::Release);
                }
            };
            o.takes.take("orders", &|| o.own_from(), &told).map(|_| ()).map_err(|e| format!("the starter's take: {e}"))
        });
        let take = WaitingTake { waited, thread };
        let end = Instant::now() + Duration::from_secs(30);
        while !take.waited.load(Ordering::Acquire) && !take.thread.is_finished() {
            check!(Instant::now() < end, "the starter neither waited nor took in 30 s");
            thread::sleep(Duration::from_millis(1));
        }
        Ok(take)
    }

    /// Whether it took the table, not waiting first.
    fn took(&self) -> bool {
        self.thread.is_finished() && !self.waited.load(Ordering::Acquire)
    }

    /// Its end once the holder stopped: the table taken.
    fn ends(self) -> Result<(), String> {
        self.thread.join().map_err(|_| String::from("the starter's take panicked"))?
    }
}

/// A server of one under `group` on `d`, with `orders` open and both its
/// groups led here, on a tiny segment and with the tape off, so the
/// disk's room is the journal's.
fn group_server(d: &Arc<FaultDisk>, dir: &Scratch, hosts: &[String], halts: &Halts) -> Result<Server, String> {
    let disk: Arc<dyn Disk> = Arc::clone(d) as Arc<dyn Disk>;
    let tiny = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..journal::Dials::SHELL };
    let o = Opts {
        threads: Threads::Group,
        journal: tiny,
        tape_off: true,
        ..opts(dir, hosts, disk, journal::Dials::SHELL.piece, halts)
    };
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open(&s, "orders");
    check!(turn_until(&s, 10_000, leads), "this server leads both groups");
    check!(s.views().len() == 3, "{} kernel threads, not 3", s.views().len());
    Ok(s)
}

/// A load of `writes` writes over both groups of `orders`.
fn spread(hosts: &[String], writes: u64, bytes: usize) -> (Load, u64) {
    let mut l = load::Opts::new("shop", hosts, "orders", 0x5eed);
    l.window = 256;
    l.rows = 64;
    l.spread = true;
    l.bytes = bytes;
    (Load::new(l), writes)
}

fn the_journal_s_stop_halts_every_kernel_thread() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let s = group_server(&d, &dir, &hosts, &halts)?;
    let mut room = Room::new(64 << 10);
    d.fail_flush("*-spare-*");
    let (mut load, writes) = spread(&hosts, 200_000, 0);
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || load.run(writes, &sp, true).is_ok());
    // A turn on a server whose kernel threads have ended panics.
    let end = Instant::now() + Duration::from_secs(60);
    while halts.lock().unwrap_or_else(PoisonError::into_inner).is_empty() && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.turn(&mut room)));
        }
    }
    stop.store(true, Ordering::Release);
    // The writer waits for answers a halted server never gives: it is left
    // to end with the test.
    drop(writer);
    let end = Instant::now() + Duration::from_secs(15);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    let ended = s.ended();
    let seen = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    drop(s);
    check!(!seen.is_empty(), "the server never halted: the failed flush was not the limit");
    check!(seen.len() == 1, "one halt for the process, not {}: {seen:?}", seen.len());
    check!(seen[0].contains("dir-condemned") && seen[0].contains("129"), "halts: {seen:?}");
    check!(ended, "a kernel thread went on after the journal's stop");
    Ok(())
}

fn a_short_disk_refuses_writes_on_every_group_thread_until_freed() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let s = group_server(&d, &dir, &hosts, &halts)?;
    let mut room = Room::new(64 << 10);
    // From here no file may grow by more than a little: no new spare. The
    // writes, of both groups, hold more bytes than the disk.
    d.room(64 << 10);
    let (load, writes) = spread(&hosts, 12_000, 1000);
    let shown = load.shown();
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut load = load;
        load.run(writes, &sp, true)
    });
    let halted = || !halts.lock().unwrap_or_else(PoisonError::into_inner).is_empty();
    // Each group on a thread of its own: each thread refuses.
    let each = || shown.disk_full_by_group.iter().map(|n| n.load(Ordering::Relaxed)).collect::<Vec<_>>();
    let end = Instant::now() + Duration::from_secs(60);
    while (shown.disk_full.load(Ordering::Relaxed) < 3 || each().contains(&0)) && !halted() && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            s.turn(&mut room);
        }
    }
    let (refused, by) = (shown.disk_full.load(Ordering::Relaxed), each());
    check!(
        refused >= 3 && !by.contains(&0) && !halted(),
        "{refused} writes refused disk-full, by group {by:?}; halts: {:?}",
        halts.lock()
    );
    d.room(1 << 30);
    let end = Instant::now() + Duration::from_secs(60);
    while !writer.is_finished() && !halted() && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            s.turn(&mut room);
        }
    }
    stop.store(true, Ordering::Release);
    check!(!halted(), "halts: {:?}", halts.lock());
    check!(writer.is_finished(), "the writes were not all taken once space was freed");
    let ran = writer.join().map_err(|_| "the writer panicked".to_string())?;
    check!(ran.is_ok(), "the writer: {ran:?}");
    check!(shown.answered.load(Ordering::Relaxed) == writes, "{} answered", shown.answered.load(Ordering::Relaxed));
    drop(s);
    Ok(())
}

/// The fault's text: Node's panic on a fresh point of a resource not open
/// (server/DESIGN.md 2.13).
pub const FAULT: &str = "a fresh point of a resource not open is the caller's fault";

/// A start's tape files in its recording folder `runs`, joined in order:
/// each file's events after its header, the last one's torn end cut.
/// `None` when the start wrote no tape file.
pub fn tape_events(runs: &std::path::Path) -> Option<Vec<u8>> {
    let files = tape_files(runs);
    let mut events = Vec::new();
    for (_, bytes) in &files {
        events.extend_from_slice(wire::tape::read(bytes).ok()?.events);
    }
    (!files.is_empty()).then_some(events)
}

/// The last event of a tape's events, owned as its kind and, for a fresh
/// point, its resource.
pub fn last_event(events: &[u8]) -> Option<(u8, u64)> {
    let mut r = wire::Reader::new(events);
    let mut last = None;
    while !r.is_done() {
        let e = r.tape_event().ok()?;
        last = Some(match e {
            Event::Fresh { resource } => (kind::FRESH, resource),
            e => (e.kind(), 0),
        });
    }
    last
}

fn a_kernel_fault_leaves_its_input_last_on_the_tape() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = vec![TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts)).map_err(|e| e.to_string())?;
    open(&s, "orders");
    check!(turn_until(&s, 10_000, leads), "the server leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0xfa17);
    o.window = 64;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(1 << 40, &st, false));
    // Writes go on until the tape writer has some of the tape.
    let tape = Arc::clone(s.tape_counts());
    let wrote = turn_until(&s, 20_000, |_| tape.done.load(Ordering::Acquire) >= 4);
    // The plant, with no turn after it: a call the kernel thread never
    // takes would never be answered.
    s.post(Call::Fresh { resource: 1_000 });
    let end = Instant::now() + Duration::from_secs(20);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    let ended = s.ended();
    let steps = s.stats().steps.load(Ordering::Acquire);
    thread::sleep(Duration::from_millis(50));
    let still = s.stats().steps.load(Ordering::Acquire) == steps;
    stop.store(true, Ordering::Release);
    let _ = writer.join();
    let events = tape_events(s.runs());
    drop(s);
    check!(wrote, "the tape writer took no buffer while load wrote");
    check!(ended, "the kernel thread did not end at the fault");
    check!(still, "Node was stepped after its fault");
    let h = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    check!(h.len() == 1 && h[0].starts_with("Fault(") && h[0].contains(FAULT), "the halts: {h:?}");
    let events = events.ok_or("the life left no tape")?;
    let last = last_event(&events);
    check!(last == Some((kind::FRESH, 1_000)), "the tape's last event is {last:?}, not the fresh point of 1,000");
    Ok(())
}
