//! A server's kernel threads under `group` (spec/SHELL.md 2.15): one
//! timed reading, ignored in the suite, and one test with a bar.
//!
//! `opens_answer_in_time`, a reading, never a bar of its own: every
//! number it prints is provisional (V5-41). One server alone, `IO_OPENS`
//! resources (1,000) opened one after another under `IO_THREADS`
//! (`group`), then a write on each group of each answered `done` over one
//! client link. It prints the time at 50, 100, 200, 250, 500 and 1,000
//! opens, the time until every write was answered, and the line items the
//! hub handed the kernel threads for each open, the first open's and the
//! last's (under `group`). `IO_THREADS` may be `one` or `shared` too
//! (spec/SHELL.md 2.15, T the processors). `IO_SPIN_NS` sets the loop's
//! spin. It gives up after `IO_OPENS_MS` (120,000) and says how far it
//! came. Run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test opens -- --ignored --nocapture`.
//!
//! `three_servers_opening_one_name_found_it_once`: spec/HEAL.md 2.3's
//! store, one for the three dirs, through `io`.
//!
//! `a_kernel_thread_of_quiet_groups_parks_past_its_tick`: the bar of
//! spec/HEAL.md 2.9's park. PERF-12's reading is the addon's
//! (`crates/node/tests/idle.rs`), so it runs the kernel as it ships.

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ::io::room::Room;
use ::io::server::Server;
use ::io::tape::Threads;
use common::open::{env, open_and_answer, say, start, threads, turn_until};
use common::server::{open, ports, Halts};
use common::Scratch;

#[test]
#[ignore = "a timed reading: run it alone under the box's timing lock"]
fn opens_answer_in_time() {
    let n: u64 = env("IO_OPENS").and_then(|v| v.parse().ok()).unwrap_or(1_000);
    let ms: u64 = env("IO_OPENS_MS").and_then(|v| v.parse().ok()).unwrap_or(120_000);
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let threads = threads();
    let s = start(&dir, &hosts, 0, threads, &halts);
    let mut room = Room::new(1 << 20);
    let until = Instant::now() + Duration::from_millis(ms);
    let r = open_and_answer(&s, &hosts, &mut room, n, until);
    say(&format!("threads {threads:?}, {} kernel threads", s.views().len()));
    let views = s.views();
    let items: Vec<u64> = views.iter().map(|v| v.stats.passes.load(Ordering::Relaxed)).collect();
    say(&format!("passes summed: {}", items.iter().sum::<u64>()));
    if let Err(e) = &r {
        say(e);
    }
    drop(s);
    assert!(r.is_ok());
}

/// A kernel thread whose copies are all quiet parks past its 5 ms tick
/// (spec/HEAL.md 2.9, "A thread's turns and its park"): three servers in
/// one process, `r1` open on each; once its groups are quiet, each kernel
/// thread of the first ticks far fewer than 200 times a second, even with
/// each `PING` that comes stepping a `Tick` first.
#[test]
fn a_kernel_thread_of_quiet_groups_parks_past_its_tick() {
    let (dirs, halts) = (<[Scratch; 3]>::try_from(Scratch::cluster(3)).unwrap(), Halts::default());
    let hosts = ports(3);
    let mut all: Vec<Server> = (0..3).map(|me| start(&dirs[me], &hosts, me, Threads::Group, &halts)).collect();
    let s = all.remove(0);
    let mut room = Room::new(1 << 20);
    for other in &all {
        let n = open(other, "r1");
        // Placed at the take after its id is named (spec/HEAL.md 2.3).
        let placed =
            turn_until(other, &mut room, Instant::now() + Duration::from_secs(20), || other.seats(n).is_some());
        assert!(placed, "`r1` is placed");
    }
    open_and_answer(&s, &hosts, &mut room, 1, Instant::now() + Duration::from_secs(60)).unwrap();
    let _ = turn_until(&s, &mut room, Instant::now() + Duration::from_secs(3), || false);
    let ticks = || -> Vec<u64> { s.views().iter().map(|v| v.stats.ticks.load(Ordering::Acquire)).collect() };
    let before = ticks();
    let t0 = Instant::now();
    let _ = turn_until(&s, &mut room, t0 + Duration::from_secs(1), || false);
    let after = ticks();
    let ms = u64::try_from(t0.elapsed().as_millis()).unwrap();
    for (n, (b, a)) in before.iter().zip(&after).enumerate() {
        assert!((a - b) * 10 < ms, "kernel thread {n} ticked {} times in {ms} ms", a - b);
    }
    assert!(halts.lock().unwrap().is_empty());
}

/// Three servers in one process open one name at once, each dir beside
/// one store: every server's open answers with the id the store holds, so
/// one founded it and the others kept its id (spec/HEAL.md 2.3; `one-id`,
/// 5.1).
#[test]
fn three_servers_opening_one_name_found_it_once() {
    let (dirs, halts) = (<[Scratch; 3]>::try_from(Scratch::cluster(3)).unwrap(), Halts::default());
    let hosts = ports(3);
    let all: Vec<Server> = (0..3).map(|me| start(&dirs[me], &hosts, me, Threads::Group, &halts)).collect();
    let numbers: Vec<u64> = all.iter().map(|s| open(s, "orders")).collect();
    let mut rooms: Vec<Room> = (0..3).map(|_| Room::new(1 << 20)).collect();
    let end = Instant::now() + Duration::from_secs(30);
    while !all.iter().zip(&numbers).all(|(s, &n)| s.is_open(n)) {
        assert!(Instant::now() < end, "each open answers");
        for (s, room) in all.iter().zip(&mut rooms) {
            if s.woke() {
                let _ = s.turn(room);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let id = common::scratch::founded(dirs[0].path(), "shop", "orders");
    for (k, s) in all.iter().enumerate() {
        assert_eq!(s.opened_id("orders"), Some(id), "server {k} opens with the stored id");
    }
    for s in all {
        assert!(s.stop(), "a clean stop");
    }
    assert!(halts.lock().unwrap().is_empty());
}
