//! The timed reading of spec/SHELL.md 2.3 and 2.5: a small flush's time
//! beside a segment being made. A reading, never a bar: every number it
//! prints is provisional (V5-41) until the laptop's PERF-08 reads it (5.5).
//!
//! Its frame, fixed on the page before any run: one journal thread on
//! `RealDisk` with the shell's dials (segments of 64 MiB), in a folder
//! under the system's temporary folder; 10,000 rounds of one entry row of
//! a 100-byte batch each, each marked "flush", one at a time (the next sent
//! once the last mark came), the time from the send to its mark in 1 µs
//! buckets; A with the maker idle (its spare made before the run), B with
//! spares made back to back beside it (each made at full size, flushed with
//! its folder, and removed); three runs of each, A B A B A B; the p50, the
//! p99 and the largest of each run, and the median of the three.
//!
//! Ignored in the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test flush_time -- --ignored --nocapture`.
//!
//! The second reading (2.5, the look at the lock; 7.2, a paused holder):
//! the look the journal thread makes after each flush and before its mark,
//! one `stat` of `lock`, timed beside the lease thread. 100,000 looks a
//! run, one after another, each timed in nanoseconds; A beside the shell's
//! lease thread (a touch each second), B beside one that touches each
//! millisecond (a lease of 10 ms), so a touch of the same file often runs
//! as the look does; three runs of each, A B A B A B; the p50, the p99 and
//! the largest of each run, and the median of the three.

mod common;

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot;
use ::io::dir::{self, Files};
use ::io::disk::RealDisk;
use ::io::journal::{Buffer, Dials, Journal, Said};
use ::io::lease;
use common::jr::{batch, chain_of, GA};
use common::Scratch;
use kernel::{Row, RowBody};

/// Rounds a run.
const ROUNDS: usize = 10_000;

/// One run: each round's time from its send to its mark, in whole µs,
/// sorted.
fn run(j: &Journal, next: &mut u64, index: &mut u64) -> Vec<u64> {
    let mut times = Vec::with_capacity(ROUNDS);
    for _ in 0..ROUNDS {
        let chain = *next;
        let body = RowBody::Entry { index: *index, term: 1, batch: batch(GA, *index * 3 - 2, 3, 100, 7) };
        let rows = vec![Row { chain, group: GA, body }];
        let t = Instant::now();
        j.send(Buffer { thread: 0, rows, flush: true, room: 0 }).unwrap();
        loop {
            match j.said() {
                Some(Said::Mark(m)) if chain_of(&m) >= chain => break,
                Some(Said::Mark(_)) => {}
                Some(Said::Stop(s)) => panic!("the journal stopped: {s:?}"),
                Some(Said::Free(_)) => {}
                None => thread::yield_now(),
            }
        }
        times.push(u64::try_from(t.elapsed().as_micros()).unwrap());
        *next += 1;
        *index += 1;
    }
    times.sort_unstable();
    times
}

/// The p50, the p99 and the largest of a sorted run.
fn read(times: &[u64]) -> (u64, u64, u64) {
    let at = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    (at(50), at(99), *times.last().unwrap())
}

/// Spares made back to back until `stop`: each at full size, flushed with
/// its folder, and removed.
fn maker(files: Files, size: u64, stop: Arc<AtomicBool>) -> thread::JoinHandle<u64> {
    thread::spawn(move || {
        let mut n = 0u64;
        while !stop.load(Ordering::Relaxed) {
            n += 1;
            let name = files.name(&format!("spare-{}", 1_000_000 + n));
            let d = files.disk();
            let h = files.create(&name).unwrap();
            d.reserve(&h, size).unwrap();
            d.sync_all(&h).unwrap();
            files.sync().unwrap();
            drop(h);
            d.remove_file(&files.folder().join(&name)).unwrap();
            files.sync().unwrap();
        }
        n
    })
}

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn a_small_flush_beside_a_segment_being_made() {
    let dir = Scratch::new();
    let opts = dir::Opts { project: "shop".into(), address: common::ADDRESS.into(), dials: lease::Dials::SHELL };
    let (on, _) = common::hook();
    let o = dir::open(Arc::new(RealDisk), dir.path(), &opts, on).unwrap();
    let b = boot::boot(&o.retired, o.life.member(), Dials::SHELL.piece).unwrap();
    let (mut next, mut index) = (b.start.next, 1);
    let j = Journal::start(o.life.files(), o.life.look(), b.start, Dials::SHELL).unwrap();
    // A first round, then time for the maker's spare to be made.
    let _ = run_one(&j, &mut next, &mut index);
    thread::sleep(Duration::from_secs(2));
    let spares = o.life.files().list().unwrap().iter().filter(|n| n.contains("-spare-")).count();
    assert_eq!(spares, 1, "the maker's spare is not made");

    let mut out = std::io::stderr();
    let mut reads: [Vec<(u64, u64, u64)>; 2] = [Vec::new(), Vec::new()];
    for k in 0..6 {
        let beside = k % 2 == 1;
        let stop = Arc::new(AtomicBool::new(false));
        let m = beside.then(|| maker(o.life.files(), Dials::SHELL.segment, Arc::clone(&stop)));
        let times = run(&j, &mut next, &mut index);
        stop.store(true, Ordering::Relaxed);
        let made = m.map_or(0, |m| m.join().unwrap());
        let (p50, p99, most) = read(&times);
        let which = if beside { 'B' } else { 'A' };
        let _ = writeln!(
            out,
            "{which} run {}: p50 {p50} us, p99 {p99} us, largest {most} us ({made} spares made beside)",
            k / 2 + 1
        );
        reads[usize::from(beside)].push((p50, p99, most));
    }
    for (which, r) in ['A', 'B'].iter().zip(&reads) {
        let median = |f: fn(&(u64, u64, u64)) -> u64| {
            let mut v: Vec<u64> = r.iter().map(f).collect();
            v.sort_unstable();
            v[1]
        };
        let _ = writeln!(
            out,
            "{which} median of three: p50 {} us, p99 {} us, largest {} us (provisional, V5-41)",
            median(|x| x.0),
            median(|x| x.1),
            median(|x| x.2)
        );
    }
    drop(j);
    assert!(o.life.release().unwrap());
}

/// Looks a run, for the look's reading.
const LOOKS: usize = 100_000;

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn a_look_at_the_lock_beside_the_lease_thread() {
    let fast = lease::Dials { lease_ns: 10_000_000, touch_ns: 1_000_000, poll_ns: 1_000_000 };
    let mut out = std::io::stderr();
    let mut reads: [Vec<(u64, u64, u64)>; 2] = [Vec::new(), Vec::new()];
    for k in 0..6 {
        let beside_fast = k % 2 == 1;
        let dir = Scratch::new();
        let dials = if beside_fast { fast } else { lease::Dials::SHELL };
        let opts = dir::Opts { project: "shop".into(), address: common::ADDRESS.into(), dials };
        let (on, lost) = common::hook();
        let o = dir::open(Arc::new(RealDisk), dir.path(), &opts, on).unwrap();
        let look = o.life.look();
        // The lease thread's first touches, before the run.
        thread::sleep(Duration::from_millis(50));
        let mut times = Vec::with_capacity(LOOKS);
        for _ in 0..LOOKS {
            let t = Instant::now();
            let held = look.holds();
            times.push(u64::try_from(t.elapsed().as_nanos()).unwrap());
            assert!(held, "the look lost the lock");
        }
        assert!(common::lost_of(&lost).is_none(), "the lease was lost during the run");
        times.sort_unstable();
        let (p50, p99, most) = read(&times);
        let which = if beside_fast { 'B' } else { 'A' };
        let _ = writeln!(out, "{which} run {}: p50 {p50} ns, p99 {p99} ns, largest {most} ns", k / 2 + 1);
        reads[usize::from(beside_fast)].push((p50, p99, most));
        assert!(o.life.release().unwrap());
    }
    for (which, r) in ['A', 'B'].iter().zip(&reads) {
        let median = |f: fn(&(u64, u64, u64)) -> u64| {
            let mut v: Vec<u64> = r.iter().map(f).collect();
            v.sort_unstable();
            v[1]
        };
        let _ = writeln!(
            out,
            "{which} median of three: p50 {} ns, p99 {} ns, largest {} ns (provisional, V5-41)",
            median(|x| x.0),
            median(|x| x.1),
            median(|x| x.2)
        );
    }
}

/// One round, untimed.
fn run_one(j: &Journal, next: &mut u64, index: &mut u64) -> u64 {
    let chain = *next;
    let body = RowBody::Entry { index: *index, term: 1, batch: batch(GA, *index * 3 - 2, 3, 100, 7) };
    j.send(Buffer { thread: 0, rows: vec![Row { chain, group: GA, body }], flush: true, room: 0 }).unwrap();
    let m = common::jr::mark(j, chain).unwrap();
    *next += 1;
    *index += 1;
    *m.last().unwrap()
}
