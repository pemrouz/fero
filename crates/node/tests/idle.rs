//! PERF-12's reading (spec/HEAL.md 5.3), beside the addon so the kernel
//! runs as it ships: this crate's tests bring neither the kernel's `tally`
//! nor the rules' `switch`, which `io`'s own tests turn on (through `sim`
//! and its plants). Its server, client and turns are `io`'s test helpers,
//! taken whole.
//!
//! `idle_cpu`: one server alone, `IO_IDLE` resources (4, 50 and 100) open
//! and each group answering a write, then the process's time on a
//! processor over 10 s with nothing sent, as a share of one processor, and
//! that share over the servers, a server's. `IO_IDLE_HOSTS=3` runs three
//! servers in the process, each with every resource open, so Raft's
//! heartbeats reach every group's thread, and reads them together;
//! `IO_THREADS` and `IO_AGE` as `io`'s `tests/opens.rs` has them. It
//! prints the first server's kernel threads' ticks and parks in the span.
//! `IO_IDLE_METER=1` puts the meter on the first server and prints its
//! `Tick` steps in the span and their time each, where the quiet copies'
//! looks run; read it under `IO_THREADS=one`, where one thread writes
//! each count, and not for the share, which the meter's clock reads add
//! to.
//!
//! Ignored in the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p node --test idle -- --ignored --nocapture`.
//! Only `-p node` keeps the kernel's features off: a whole-workspace
//! build turns them on for every crate.

#![allow(dead_code)]

#[path = "../../io/tests/common/client.rs"]
mod client;
#[path = "../../io/tests/common/open.rs"]
mod open;
#[path = "../../io/tests/common/scratch.rs"]
mod scratch;
#[path = "../../io/tests/common/server.rs"]
mod server;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::io::meter::Meter;
use ::io::room::Room;
use ::io::server::Server;
use ::io::steps::Input;
use open::{cpu_ticks, env, open_and_answer, say, start_metered, threads, turn_until};
use scratch::{Scratch, DIALS};
use server::{open, ports, Halts};

#[test]
#[ignore = "a timed reading: run it alone under the box's timing lock"]
fn idle_cpu() {
    let ns: Vec<u64> =
        env("IO_IDLE").map_or_else(|| vec![4, 50, 100], |v| v.split(',').map(|x| x.parse().unwrap()).collect());
    let threads = threads();
    for n in ns {
        let (dirs, halts) = ([Scratch::new(), Scratch::new(), Scratch::new()], Halts::default());
        let hosts = ports(env("IO_IDLE_HOSTS").map_or(1, |v| v.parse().unwrap()));
        let meter = env("IO_IDLE_METER").map(|_| Arc::new(Meter::default()));
        let mut all: Vec<Server> = (0..hosts.len())
            .map(|me| start_metered(&dirs[me], &hosts, me, threads, &halts, meter.clone().filter(|_| me == 0)))
            .collect();
        let s = all.remove(0);
        let mut room = Room::new(1 << 20);
        let until = Instant::now() + Duration::from_secs(120);
        for (other, i) in all.iter().flat_map(|o| (1..=n).map(move |i| (o, i))) {
            open(other, &format!("r{i}"));
        }
        open_and_answer(&s, &hosts, &mut room, n, until).unwrap();
        for other in &all {
            let _ = turn_until(other, &mut room, Instant::now() + Duration::from_millis(500), || false);
        }
        let _ = turn_until(&s, &mut room, Instant::now() + Duration::from_secs(2), || false);
        let ticks = AtomicU64::new(cpu_ticks());
        // Each kernel thread's ticks and parks of the first server.
        let counts = || -> Vec<(u64, u64)> {
            s.views()
                .iter()
                .map(|v| (v.stats.ticks.load(Ordering::Acquire), v.stats.parks.load(Ordering::Acquire)))
                .collect()
        };
        let before = counts();
        let tick = Input::Tick as usize;
        let looks =
            || meter.as_ref().map(|m| (m.steps[tick].load(Ordering::Relaxed), m.step_ns[tick].load(Ordering::Relaxed)));
        let looks_before = looks();
        let t0 = Instant::now();
        let _ = turn_until(&s, &mut room, t0 + Duration::from_secs(10), || false);
        let used = cpu_ticks() - ticks.load(Ordering::Relaxed);
        let wall = t0.elapsed().as_secs_f64();
        let each: Vec<(u64, u64)> = counts().iter().zip(&before).map(|(a, b)| (a.0 - b.0, a.1 - b.1)).collect();
        #[allow(clippy::cast_precision_loss)]
        let share = used as f64 / 100.0 / wall * 100.0;
        #[allow(clippy::cast_precision_loss)]
        let a_server = share / hosts.len() as f64;
        say(&format!(
            "idle {threads:?} n={n}, {} servers: {share:.1} % of a processor over {wall:.1} s, {a_server:.1} % a server ({} kernel threads a server; the first's ticks and parks each: {each:?})",
            hosts.len(),
            s.views().len()
        ));
        if let (Some((n0, ns0)), Some((n1, ns1))) = (looks_before, looks()) {
            #[allow(clippy::cast_precision_loss)]
            let each = (ns1 - ns0) as f64 / (n1 - n0).max(1) as f64 / 1_000.0;
            say(&format!("  the first server's Tick steps in the span: {}, {each:.1} µs each (metered)", n1 - n0));
        }
        assert!(halts.lock().unwrap().is_empty());
        drop((s, all));
    }
}
