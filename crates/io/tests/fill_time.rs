//! The timed readings of saved rows sent to another computer (spec/DISK.md
//! 2.15; HEAL 5.3, "The byte rate's run"): readings, never bars, provisional
//! (V5-41).
//!
//! Its frame: three servers as they ship, in this one process, each on a root
//! of its own under the system's temporary folder; one table, whose rows, of
//! 1,000 bytes in a partition each, two of them wrote before the third first
//! starts. The third is given the rows its leader saved, of both groups, and
//! then the log after them. One client writes other rows of the table, one
//! write after another, each from its ask to its answer: for two seconds
//! before the third starts, and until the third has applied what the first
//! knows is committed, which is the time it takes to catch up.
//!
//! Each size of table runs at four byte rates (`links.bulk`), the last one
//! past what a link can carry, three times in turn.
//!
//! Ignored in the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test fill_time -- --ignored --nocapture`.

mod common;

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::line::TAKE_ROOM;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::Server;
use ::io::tape::Threads;

use common::fills::stands;
use common::root::Root;
use common::server::{halted, leads, turn_all};

const MIB: u64 = 1 << 20;

/// The bytes of a row's value.
const BYTES: usize = 1_000;

/// The time the third took to catch up, and the client's writes, in µs,
/// before it started and as it caught up.
struct Run {
    took: Duration,
    writes: [Vec<u128>; 2],
}

fn run(rows: u64, bulk: u64) -> Run {
    let mut roots = Root::cluster(3, Threads::Shared(2), (rows * BYTES as u64 / 8).max(MIB / 2));
    for r in &mut roots {
        (r.lead, r.bulk) = (Some(0), bulk);
    }
    let began = |i: usize| roots[i].began(Arc::new(RealDisk)).unwrap();
    let mut room = Room::new(TAKE_ROOM);
    // Alone until it leads: of two that start together either may found.
    let first = began(0);
    assert!(turn_all(&[&first], &mut room, 30_000, || leads(&first)), "the first leads");
    let here = [first, began(1)];
    let both: Vec<&Server> = here.iter().collect();
    let o = load::Opts { rows, bytes: BYTES, spread: true, ..load::Opts::new("shop", &roots[0].hosts, "orders", 1) };
    let mut fill = Load::new(load::Opts { window: 256, ..o.clone() });
    let filled = thread::spawn(move || fill.run(rows * 2, &AtomicBool::new(false), true));
    assert!(turn_all(&both, &mut room, 300_000, || filled.is_finished()), "the rows are written");
    filled.join().unwrap().unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let (over, mut one) = (Arc::clone(&stop), Load::new(load::Opts { window: 1, rows: 16, stream: 2, ..o }));
    let writer = thread::spawn(move || {
        let mut times = Vec::new();
        while !over.load(Ordering::Acquire) {
            let t = Instant::now();
            one.run(times.len() as u64 + 1, &over, true).unwrap();
            times.push((t, t.elapsed().as_micros()));
        }
        times
    });
    let alone = Instant::now();
    turn_all(&both, &mut room, 2_000, || alone.elapsed() >= Duration::from_secs(2));
    let begun = Instant::now();
    let third = began(2);
    let all: Vec<&Server> = here.iter().chain([&third]).collect();
    let caught = || {
        let (lead, behind) = (stands(all[0]), stands(all[2]));
        (0..2).all(|g| behind[g].1 >= lead[g].0)
    };
    assert!(turn_all(&all, &mut room, 120_000, caught), "{:?} behind {:?}", stands(all[2]), stands(all[0]));
    let took = begun.elapsed();
    stop.store(true, Ordering::Release);
    assert!(turn_all(&all, &mut room, 10_000, || writer.is_finished()));
    let times = writer.join().unwrap();
    for g in 0..2 {
        assert!(roots[2].newest(g).saved.is_some(), "group {g} came by its log");
    }
    assert!(here.into_iter().chain([third]).all(Server::stop) && halted(&roots[0].halts).is_empty());
    let of = |from: Instant, to: Instant| times.iter().filter(|w| from <= w.0 && w.0 < to).map(|w| w.1).collect();
    Run { took, writes: [of(alone + Duration::from_millis(500), begun), of(begun, begun + took)] }
}

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn a_far_copy_is_given_saved_rows_beside_live_writes() {
    for rows in [4_000, 64_000] {
        let rates = [(16 * MIB, "16 MiB/s"), (64 * MIB, "64 MiB/s"), (256 * MIB, "256 MiB/s"), (1 << 40, "no rate")];
        let mut runs = rates.map(|_| Vec::new());
        for _ in 0..3 {
            for (r, (bulk, _)) in runs.iter_mut().zip(rates) {
                r.push(run(rows, bulk));
            }
        }
        for (r, (_, name)) in runs.iter().zip(rates) {
            let took: Vec<u128> = r.iter().map(|r| r.took.as_millis()).collect();
            let shown = [0, 1].map(|k| {
                let mut w: Vec<u128> = r.iter().flat_map(|r| r.writes[k].iter().copied()).collect();
                w.sort_unstable();
                let at = |p: usize| w.get(((w.len() * p).div_ceil(100)).max(1) - 1).copied().unwrap_or(0);
                format!("p50 {}, p99 {}, longest {} us of {}", at(50), at(99), at(100), w.len())
            });
            let [before, beside] = shown;
            let _ = writeln!(
                std::io::stderr(),
                "{rows} rows of {BYTES} bytes, {name}: caught up in {took:?} ms; a write before {before}; beside {beside}"
            );
        }
    }
}
