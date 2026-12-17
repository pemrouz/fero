//! The rows that need one server's threads put together (spec/SHELL.md
//! 2.2, "As built at H6"): `dir-lease.7`'s bite.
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

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, RealDisk};
use ::io::kthread::{Call, Loop};
use ::io::load::{self, Load};
use ::io::server::{Opts, Server};
use ::io::{journal, links};

use super::fault::{FaultDisk, World};
use super::{held_off, open_with, shown, who, who_ns2, Row, Scratch, DIALS};
use crate::check;

/// The rows on one server's threads.
pub const SERVER_ROWS: &[(&str, Row)] =
    &[("a_long_step_on_the_kernel_thread_keeps_the_lease", a_long_step_on_the_kernel_thread_keeps_the_lease)];

/// The writes the first life makes: about half a second of `Boot` step on
/// the cloud box, past the lease's 300 ms.
const WRITES: u64 = 600_000;

type Halts = Arc<Mutex<Vec<String>>>;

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
        wake: Some(thread::current()),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
    }
}

/// Turns until `what` holds or `ms` pass: whether it did.
fn turn_until(s: &Server, buf: &mut Vec<u8>, ms: u64, what: impl Fn(&Server) -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let _ = s.turn(buf, None);
        if what(s) {
            return true;
        }
        thread::park_timeout(Duration::from_millis(5));
    }
    false
}

fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

fn a_long_step_on_the_kernel_thread_keeps_the_lease() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = vec![TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()];
    let halts: Halts = Arc::default();
    let mut buf = vec![0; 64 << 20];
    // The first life: the writes, in entries of many writes each.
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), 1 << 20, &halts)).map_err(|e| e.to_string())?;
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    check!(turn_until(&s, &mut buf, 10_000, leads), "the first life leads");
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x1ea5e);
    o.window = 256;
    o.rows = 100_000;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(WRITES, &st, true));
    check!(turn_until(&s, &mut buf, 60_000, |_| writer.is_finished()), "the writes end");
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
    let caught = turn_until(&s, &mut buf, 30_000, |s| s.stats().applied[0].load(Ordering::Acquire) >= applied);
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
