//! `parked <threads> <members> <ms> <secs>`: the floor beside FRAME.md's row
//! 5. That many threads, each parked and woken once for each of the other
//! members' pings, one a member every `ms`, and doing nothing else: what a
//! thread a group would still cost once its quiet groups stop ticking. It
//! prints `parked <threads> <share of a processor, in millionths> rss <bytes>
//! for <threads> threads`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn cpu_ticks() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").expect("parked: /proc/self/stat");
    let v: Vec<&str> = s.rsplit(')').next().unwrap_or("").split_whitespace().collect();
    v[11].parse::<u64>().expect("parked: utime") + v[12].parse::<u64>().expect("parked: stime")
}

fn rss() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").expect("parked: /proc/self/statm");
    s.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()).expect("parked: resident pages") * 4096
}

fn main() {
    let a: Vec<u64> = std::env::args().skip(1).map(|v| v.parse().expect("parked: numbers")).collect();
    let [n, members, ms, secs] = a[..] else { panic!("usage: parked <threads> <members> <ms> <secs>") };
    let before = rss();
    let woken = Arc::new(AtomicU64::new(0));
    let ts: Vec<thread::Thread> = (0..n)
        .map(|_| {
            let w = Arc::clone(&woken);
            let t = thread::Builder::new().spawn(move || loop {
                thread::park();
                w.fetch_add(1, Ordering::Relaxed);
            });
            t.expect("parked: a thread").thread().clone()
        })
        .collect();
    let every = Duration::from_millis(ms) / u32::try_from(members.max(1)).expect("parked: members");
    let mut next = Instant::now() + Duration::from_secs(1);
    let (mut c0, mut from) = (0, Instant::now());
    let end = next + Duration::from_secs(secs);
    let mut first = true;
    while next < end {
        thread::sleep(next.saturating_duration_since(Instant::now()));
        if first {
            (c0, from, first) = (cpu_ticks(), Instant::now(), false);
        }
        if members > 0 {
            ts.iter().for_each(thread::Thread::unpark);
        }
        next += every;
    }
    let us = (cpu_ticks() - c0) * 10_000;
    println!(
        "parked {n} {} rss {} for {n} threads, woken {} times",
        us * 1_000_000 / u64::try_from(from.elapsed().as_micros()).unwrap_or(u64::MAX),
        rss() - before,
        woken.load(Ordering::Relaxed)
    );
}
