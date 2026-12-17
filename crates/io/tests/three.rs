//! Three `bare` processes on loopback (spec/SHELL.md 5.2; 2.2, "As built
//! at H6"), each with its own dir, and `load` in this process.
//!
//! `three_servers_keep_counting_through_twenty_kills`: in each of 20
//! rounds the leader of group 0 is killed with `SIGKILL` at a seeded
//! moment after the round's first answer; the two left must answer writes
//! again; the killed server boots again on its dir and its applied index
//! must reach the commit the round ended at. At the end each server stops
//! cleanly, and the test opens each dir and boots it: each group's entries
//! up to the lowest commit are the same on the three, and each write
//! `load` was answered for is in group 0's entries exactly once.
//! `IO_THREE_SEED` picks the seed (1).
//!
//! `the_one_duty_holds_and_its_plant_loses_a_write` (section 4: an answer
//! only after its rows' flush): three servers on a disk whose every flush
//! takes 200 ms are killed all at once just after an answer, and booted.
//! Without the plant the write is kept on a majority; with the plant
//! (`Durable` as the rows go out) a write answered while its rows waited
//! for the next round is on no server.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::bare::{boot_dir, group0, load_on, logs, ports, tokens, until, Draw, Proc, LEASE, WAIT};
use common::Scratch;
use kernel::RowBody;

#[test]
fn three_servers_keep_counting_through_twenty_kills() {
    let seed: u64 = std::env::var("IO_THREE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut draw = Draw::new(seed);
    let hosts = ports(3);
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut procs: Vec<Proc> = (0..3).map(|i| Proc::start(dirs[i].path(), &hosts, i, LEASE)).collect();
    assert!(until(|| procs.iter().all(Proc::up)), "the three are up");
    let l = load_on(&hosts, 8, 0x7e57_0000 + seed, true);
    for round in 0..20 {
        let base = l.answered();
        assert!(until(|| l.answered() > base), "seed {seed} round {round}: no first answer");
        thread::sleep(Duration::from_millis(draw.below(150)));
        let mut leader = None;
        assert!(
            until(|| {
                leader = (0..3).filter_map(|i| procs[i].leads0().map(|t| (t, i))).max().map(|(_, i)| i);
                leader.is_some()
            }),
            "seed {seed} round {round}: no leader of group 0"
        );
        let k = leader.unwrap();
        procs[k].kill();
        let killed_at = l.answered();
        assert!(until(|| l.answered() >= killed_at + 20), "seed {seed} round {round}: the two left answer no write");
        // The round's commit, as a server left that leads group 0 knows it.
        let mut commit = 0;
        assert!(
            until(|| {
                let live = (0..3).filter(|&i| i != k);
                commit = live.filter(|&i| procs[i].leads0().is_some()).map(|i| procs[i].at()[1]).max().unwrap_or(0);
                commit > 0
            }),
            "seed {seed} round {round}: no commit read"
        );
        procs[k] = Proc::start(dirs[k].path(), &hosts, k, LEASE);
        assert!(until(|| procs[k].up()), "seed {seed} round {round}: server {k} is not up");
        assert!(
            until(|| procs[k].at()[0] >= commit),
            "seed {seed} round {round}: server {k} applied {} of {commit}",
            procs[k].at()[0]
        );
    }
    let stream = l.stream;
    let done = l.end();
    // Every copy applies all there is, then each stops cleanly.
    assert!(
        until(|| {
            let at: Vec<[u64; 4]> = procs.iter().map(Proc::at).collect();
            at.iter().all(|a| a[0] == a[1] && a[2] == a[3] && a[0] == at[0][0] && a[2] == at[0][2])
        }),
        "seed {seed}: the three do not settle: {:?}",
        procs.iter().map(Proc::at).collect::<Vec<_>>()
    );
    for (i, p) in procs.into_iter().enumerate() {
        assert!(p.stop(), "seed {seed}: server {i} did not stop cleanly");
    }
    let logs: Vec<_> = (0..3).map(|i| logs(&boot_dir(dirs[i].path(), &hosts, i))).collect();
    for (g, (_, _)) in &logs[0] {
        let lowest = logs.iter().map(|l| l.get(g).map_or(0, |x| x.1)).min().unwrap();
        let first: Vec<_> = logs[0][g].0.range(..=lowest).collect();
        for (i, l) in logs.iter().enumerate().skip(1) {
            let theirs: Vec<_> = l[g].0.range(..=lowest).collect();
            assert!(first == theirs, "seed {seed}: group {} differs on server {i} up to {lowest}", g.1);
        }
        assert_eq!(u64::try_from(first.len()).unwrap(), lowest, "seed {seed}: group {} has a hole", g.1);
    }
    let g0 = group0();
    let lowest = logs.iter().map(|l| l[&g0].1).min().unwrap();
    let held = tokens(stream, logs[0][&g0].0.range(..=lowest).map(|(_, (_, b))| b.as_slice()));
    let twice: Vec<_> = held.iter().filter(|(_, c)| **c > 1).collect();
    assert!(twice.is_empty(), "seed {seed}: writes held twice: {twice:?}");
    let lost: Vec<u64> = done.iter().map(|d| d.0).filter(|n| !held.contains_key(n)).collect();
    assert!(lost.is_empty(), "seed {seed}: answered writes not held: {lost:?}");
    assert!(done.len() > 200, "seed {seed}: only {} writes answered", done.len());
}

/// Three servers on a 200 ms flush, `env` set on each, killed together
/// once `answers` writes are answered: for each server, how many times
/// its rows hold the last write answered.
fn kill_all_after(answers: u64, plant: bool) -> Vec<u64> {
    let hosts = ports(3);
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut env = vec![("FERO_BARE_FLUSH_MS", "200")];
    if plant {
        env.push(("FERO_BARE_EARLY", "1"));
    }
    let mut procs: Vec<Proc> = (0..3).map(|i| Proc::start(dirs[i].path(), &hosts, i, &env)).collect();
    assert!(until(|| procs.iter().all(Proc::up)), "the three are up");
    assert!(until(|| procs.iter().any(|p| p.leads0().is_some())), "a leader of group 0");
    let l = load_on(&hosts, 1, 0xd07e, false);
    let shown = Arc::clone(&l.shown);
    let end = Instant::now() + WAIT;
    while shown.answered.load(Ordering::Acquire) < answers && Instant::now() < end {
        std::hint::spin_loop();
    }
    for p in &mut procs {
        p.kill();
    }
    let stream = l.stream;
    l.stop.store(true, Ordering::Release);
    let done = l.thread.join().unwrap().unwrap_or_default();
    let last = done.iter().map(|d| d.0).max().expect("a write answered");
    (0..3)
        .map(|i| {
            let rows = boot_dir(dirs[i].path(), &hosts, i);
            let batches = rows.iter().filter_map(|r| match &r.body {
                RowBody::Entry { batch, .. } => Some(batch.as_slice()),
                _ => None,
            });
            tokens(stream, batches).get(&last).copied().unwrap_or(0)
        })
        .collect()
}

#[test]
fn the_one_duty_holds_and_its_plant_loses_a_write() {
    let kept = kill_all_after(1, false);
    assert!(kept.iter().filter(|&&c| c > 0).count() >= 2, "without the plant the write is kept: {kept:?}");
    let planted = kill_all_after(4, true);
    assert_eq!(planted, [0, 0, 0], "with the plant the write is gone");
}
