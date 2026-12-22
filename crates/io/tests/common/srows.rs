//! The rows that need one server's threads put together (spec/SHELL.md
//! 2.2, "As built at H6"): `dir-lease.7`'s bite, and since H7
//! `input-recorder.5`'s (2.9, "As built at H7").
//!
//! `a_long_step_on_the_kernel_thread_keeps_the_lease`: a first life writes
//! some 600,000 writes through `load`, in a few thousand entries, and
//! stops cleanly. A second life, on `FaultDisk` with this machine's
//! identity and the lease table's short lease, opens the resource with a
//! piece cap past the journal's size, so its restore is one piece and one
//! `Boot` step that applies every write, longer than a whole lease. While
//! that step runs, a starter in another pid namespace, which judges the
//! holder by its lease alone, opens the dir. With `.7` on, the lease
//! thread touches the lock through the step and the starter is refused
//! `dir-held`; off, only the kernel thread's ticks touch it, none comes
//! during the step, and the starter takes the dir.
//!
//! `a_kernel_fault_leaves_its_input_last_on_the_tape`: a server of one on
//! loopback leads, `load` writes, and the test thread posts a fresh point
//! of resource 1,000, never opened, which Node panics on after its record
//! as the caller's fault. The kernel thread must halt `Fault` with that
//! text, step Node no more, and the life's tape files must end with that
//! call, whole, with no digest after it. With `.5` off the halt comes at
//! once, and the buffer that holds the call is never written.
//!
//! `a_quiet_cluster_loses_no_member_link` (2.2, "H6's review fixes";
//! `link-pings.1`, the kernel's marker): three servers in one process,
//! Node's and the links' `ping_ms` at 20, both leaders on server 0. Once
//! it leads, 3 s of quiet, 15 silence periods: no link closes for silence
//! and none is dialled again, since only Node's pings keep the link
//! between servers 1 and 2. Off, nothing pings it and it falls silent.
//!
//! Two rows under `group` (2.15, HT4's review fixes, pick 7):
//!
//! `a_long_step_on_a_group_thread_keeps_the_lease`: the lease row with
//! both lives under `group`. The writes are of one partition, so the
//! second life's restore is one long `Boot` step on that group's thread.
//! With `.7` on the starter is refused `dir-held`; off, the front touches
//! the lease only once every kernel thread has ticked since its last
//! touch, none of that thread's comes during the step, and the starter
//! takes the dir.
//!
//! `the_journal_s_stop_halts_every_kernel_thread`: a server of one under
//! `group`, on a disk with room for no spare, as `server.rs`'s full-disk
//! row: the journal's stop halts the process once, `disk-full` (71), and
//! every kernel thread ends.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, RealDisk};
use ::io::journal;
use ::io::kthread::{Call, Loop};
use ::io::links::{self, Close};
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use wire::tape::{kind, Event};

use super::fault::{FaultDisk, World};
use super::{held_off, open_with, shown, who, who_ns2, Row, Scratch, DIALS};
use crate::check;

/// The rows on one server's threads, or on three servers' in one process.
pub const SERVER_ROWS: &[(&str, Row)] = &[
    ("a_long_step_on_the_kernel_thread_keeps_the_lease", a_long_step_on_the_kernel_thread_keeps_the_lease),
    ("a_kernel_fault_leaves_its_input_last_on_the_tape", a_kernel_fault_leaves_its_input_last_on_the_tape),
    ("a_quiet_cluster_loses_no_member_link", a_quiet_cluster_loses_no_member_link),
    ("a_long_step_on_a_group_thread_keeps_the_lease", a_long_step_on_a_group_thread_keeps_the_lease),
    ("the_journal_s_stop_halts_every_kernel_thread", the_journal_s_stop_halts_every_kernel_thread),
];

/// The writes the first life makes: about half a second of `Boot` step on
/// the cloud box, past the lease's 300 ms.
const WRITES: u64 = 600_000;

pub type Halts = Arc<Mutex<Vec<String>>>;

fn opts(dir: &Scratch, hosts: &[String], disk: Arc<dyn Disk>, piece: u64, halts: &Halts) -> Opts {
    let h = Arc::clone(halts);
    let l = Arc::clone(halts);
    Opts {
        project: "shop".into(),
        hosts: hosts.to_vec(),
        me: 0,
        dir: dir.path().to_path_buf(),
        disk,
        lease: DIALS,
        journal: journal::Dials { piece, ..journal::Dials::SHELL },
        links: links::Dials::default(),
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        run: Loop::SHELL,
        tape: ::io::tape::Dials::SHELL,
        wake: Some(::io::kthread::unpark(thread::current())),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
        threads: ::io::tape::Threads::One,
        session_ms: ::io::server::SESSION_MS,
    }
}

/// Turns until `what` holds or `ms` pass: whether it did.
fn turn_until(s: &Server, room: &mut Room, ms: u64, what: impl Fn(&Server) -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        // A turn only after a wake, as the page's main thread (SHELL 2.2,
        // "H6's review fixes").
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = s.turn(room, None);
        }
        if what(s) {
            return true;
        }
    }
    false
}

fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

/// `n` ports free on loopback now.
pub fn ports(n: usize) -> Vec<String> {
    let held: Vec<TcpListener> = (0..n).map(|_| TcpListener::bind("127.0.0.1:0").unwrap()).collect();
    held.iter().map(|l| l.local_addr().unwrap().to_string()).collect()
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

/// The stand-in main thread of every server in `servers` at once: each
/// server that woke gets a turn, until `what` holds or `ms` pass. Whether
/// it held.
pub fn turn_all(servers: &[&Server], room: &mut Room, ms: u64, what: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        for s in servers {
            if s.woke() {
                let _ = s.turn(room, None);
            }
        }
        if what() {
            return true;
        }
        // Any server's wake unparks this thread; each one's count says
        // which.
        thread::park_timeout(Duration::from_millis(5));
    }
    false
}

/// The links' counts of every server: closes for silence, dials.
fn silent_and_dials(servers: &[&Server]) -> (u64, u64) {
    servers.iter().filter_map(|s| s.links()).fold((0, 0), |(c, d), l| (c + l.closes(Close::Silent), d + l.dials()))
}

fn a_quiet_cluster_loses_no_member_link() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let raft =
        kernel::Dials { ping_ms: 20, transfer: Some((kernel::Dials::EVERY_GROUP, 0)), ..kernel::Dials::default() };
    let links = links::Dials { ping_ms: 20, ..links::Dials::default() };
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        started.push(Server::start(member_opts(dir, &hosts, me, raft, links, &halts)).map_err(|e| e.to_string())?);
    }
    let servers: Vec<&Server> = started.iter().collect();
    for s in &servers {
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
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
    let mut room = Room::new(64 << 20);
    // The first life: the writes, in entries of many writes each.
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts)).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    check!(turn_until(&s, &mut room, 10_000, leads), "the first life leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x1ea5e);
    o.window = 256;
    o.rows = 100_000;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(WRITES, &st, true));
    check!(turn_until(&s, &mut room, 60_000, |_| writer.is_finished()), "the writes end");
    writer.join().unwrap()?;
    let applied = s.stats().applied[0].load(Ordering::Acquire);
    check!(s.stop(), "the first life stops cleanly");

    // The second life, judged by its lease from another pid namespace.
    let world = World::new();
    let mine = FaultDisk::new(who(41), &world);
    let disk: Arc<dyn Disk> = Arc::clone(&mine) as Arc<dyn Disk>;
    let s = Server::start(opts(&dir, &hosts, disk, 1 << 40, &halts)).map_err(|e| e.to_string())?;
    let stats = Arc::clone(s.stats());
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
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
    let r = open_with(&starter, &dir);
    let still = stats.steps.load(Ordering::Acquire) == last;
    let caught = turn_until(&s, &mut room, 30_000, |s| s.stats().applied[0].load(Ordering::Acquire) >= applied);
    drop(s);
    if let Ok((o, _)) = r {
        let _ = o.life.release();
        return Err("the starter took the dir from a live holder, whose kernel thread was in a long step".into());
    }
    check!(held_off(&r), "the starter was refused, not dir-held: {}", shown(&r));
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
    let mut room = Room::new(64 << 20);
    let group = |o: Opts| Opts { threads: ::io::tape::Threads::Group, ..o };
    // The first life: the writes, all in one partition, so one group.
    let s = Server::start(group(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts))).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    check!(turn_until(&s, &mut room, 10_000, leads), "the first life leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x1ea5e);
    o.window = 256;
    o.rows = 100_000;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(WRITES, &st, true));
    check!(turn_until(&s, &mut room, 60_000, |_| writer.is_finished()), "the writes end");
    writer.join().unwrap()?;
    let applied: Vec<u64> = s.stats().applied.iter().map(|a| a.load(Ordering::Acquire)).collect();
    check!(s.stop(), "the first life stops cleanly");

    // The second life, judged by its lease from another pid namespace.
    let world = World::new();
    let mine = FaultDisk::new(who(41), &world);
    let disk: Arc<dyn Disk> = Arc::clone(&mine) as Arc<dyn Disk>;
    let s = Server::start(group(opts(&dir, &hosts, disk, 1 << 40, &halts))).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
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
    let r = open_with(&starter, &dir);
    let still = views[long].stats.steps.load(Ordering::Acquire) == last[long].0;
    let caught = turn_until(&s, &mut room, 30_000, |s| {
        s.stats().applied.iter().zip(&applied).all(|(a, &b)| a.load(Ordering::Acquire) >= b)
    });
    drop(s);
    if let Ok((o, _)) = r {
        let _ = o.life.release();
        return Err("the starter took the dir from a live holder, whose group's thread was in a long step".into());
    }
    check!(held_off(&r), "the starter was refused, not dir-held: {}", shown(&r));
    check!(still, "the starter's judgement outlasted the step: no bite here");
    check!(caught, "the second life restored what the first applied");
    let h = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    check!(h.is_empty(), "the server stopped: {h:?}");
    Ok(())
}

fn the_journal_s_stop_halts_every_kernel_thread() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let disk: Arc<dyn Disk> = Arc::clone(&d) as Arc<dyn Disk>;
    let tiny = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..journal::Dials::SHELL };
    // The tape off: the room is the journal's.
    let o = Opts {
        threads: ::io::tape::Threads::Group,
        journal: tiny,
        tape_off: true,
        ..opts(&dir, &hosts, disk, journal::Dials::SHELL.piece, &halts)
    };
    let s = Server::start(o).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    let mut room = Room::new(64 << 10);
    check!(turn_until(&s, &mut room, 10_000, leads), "this server leads both groups");
    check!(s.views().len() == 3, "{} kernel threads, not 3", s.views().len());
    // From here no file may grow by more than a little: the spare cannot
    // be made. The writes are of both groups.
    d.room(64 << 10);
    let mut l = load::Opts::new("shop", &hosts, "orders", 0x5eed);
    l.window = 256;
    l.rows = 64;
    l.spread = true;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(l).run(200_000, &sp, true).is_ok());
    // A turn on a server whose kernel threads have ended panics.
    let end = Instant::now() + Duration::from_secs(60);
    while halts.lock().unwrap_or_else(PoisonError::into_inner).is_empty() && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.turn(&mut room, None)));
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
    check!(!seen.is_empty(), "the server never halted: the disk's room was not the limit");
    check!(seen.len() == 1, "one halt for the process, not {}: {seen:?}", seen.len());
    check!(seen[0].contains("disk-full") && seen[0].contains("71"), "halts: {seen:?}");
    check!(ended, "a kernel thread went on after the journal's stop");
    Ok(())
}

/// The fault's text: Node's panic on a fresh point of a resource not open
/// (server/DESIGN.md 2.13).
pub const FAULT: &str = "a fresh point of a resource not open is the caller's fault";

/// A life's tape files, joined in order: each file's events after its
/// header, the last one's torn end cut. `None` when the life wrote no
/// tape file.
pub fn tape_events(folder: &std::path::Path, epoch: u64) -> Option<Vec<u8>> {
    let mut files: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| {
            let p = e.ok()?.path();
            let n = p.file_name()?.to_str()?.strip_prefix(&format!("tape-{epoch}-0-"))?.parse().ok()?;
            Some((n, p))
        })
        .collect();
    files.sort();
    let mut events = Vec::new();
    for (_, p) in &files {
        let bytes = std::fs::read(p).ok()?;
        events.extend_from_slice(wire::tape::read(&bytes).ok()?.events);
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
    let mut room = Room::new(1 << 20);
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts)).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    check!(turn_until(&s, &mut room, 10_000, leads), "the server leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0xfa17);
    o.window = 64;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(1 << 40, &st, false));
    // Writes go on until the tape writer has some of the tape.
    let tape = Arc::clone(s.tape_counts());
    let wrote = turn_until(&s, &mut room, 20_000, |_| tape.done.load(Ordering::Acquire) >= 4);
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
    let (folder, epoch) = (s.folder().to_path_buf(), s.epoch());
    let events = tape_events(&folder, epoch);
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
