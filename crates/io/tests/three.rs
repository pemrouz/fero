//! Three `bare` processes on loopback (spec/SHELL.md 5.2; 2.2), each with
//! its own dir, and `load` in this process.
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
//!
//! `two_servers_restarted_with_the_third_down_elect` (HEAL 2.1, the
//! table's rows): three servers that heard each other are killed, and two
//! of them boot again with the third down: they elect a leader of group 0,
//! since each kept the others' disk ids, and their node records give them
//! back.
//!
//! `three_servers_started_one_by_one_grow_each_group_to_three_voters`
//! (HEAL 2.4): a server started alone founds both groups, and as the
//! second and the third start, each group grows to three voters and no
//! learner on each server, as call 4 says.
//!
//! `two_of_three_hosts_rest_at_one_voter_and_grow_at_the_third` (HEAL
//! 2.5, "Counting machines"): with the second of three hosts started each
//! group rests at one voter and a learner, the third host counted though
//! it has no row, and grows to three voters at the third, never through
//! two.
//!
//! `a_server_alone_leads_both_groups_before_an_election_timeout` (HEAL
//! 2.4, "The config"): a copy whose config names itself the only voter
//! stands at once, so a lone server leads group 0 and then group 1, made
//! at group 0's first entry, sooner than the shortest election timeout.
//!
//! `a_lone_founder_hands_both_groups_to_the_switch_once_they_grow` (HEAL
//! 2.4, "The config"; SHELL 5.5): a server started alone leads both groups
//! before it knows its peers; once the others start, both leaders go to
//! the server `FERO_BARE_LEAD` names.
//!
//! `bare_s_threads_switch_picks_where_the_groups_run_and_meters_each`:
//! `FERO_BARE_THREADS` (spec/SHELL.md 2.15), its node records and its
//! meter lines under `group` and under `one`.

//!
//! `a_fresh_read_after_an_acked_write_holds_it_on_three_servers` (`get.3`,
//! spec/READS.md picks 2 to 5, R4): at the group's leader; at another copy
//! an `END` names the leader.

mod common;

use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::load::{self, Load};
use common::bare::{
    boot_dir, cluster_up, cluster_up_on, counts, group0, load_on, logs, tokens, until, Draw, Proc, NAME, PROJECT, WAIT,
};
use common::client::{answer_to, hello, int, part, sealed, write, Frames};
use common::server::ports;
use common::Scratch;
use kernel::RowBody;
use wire::change::Step;
use wire::flow::{ONE_READ, STATE};
use wire::Keys;

/// The dirs' paths, as `cluster_up` takes them.
fn paths(dirs: &[Scratch]) -> Vec<&std::path::Path> {
    dirs.iter().map(Scratch::path).collect()
}

#[test]
fn three_servers_started_one_by_one_grow_each_group_to_three_voters() {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let hosts = ports(3);
    let mut procs: Vec<Proc> = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        procs.push(Proc::start_up(dir.path(), &hosts, me, &[]));
        if me == 0 {
            assert!(until(|| procs[0].leads(0) && procs[0].leads(1)), "the first server leads both groups");
            assert_eq!(
                procs[0].voters().as_deref(),
                Some(&["0:1/0:lead", "1:1/0:lead"].map(String::from)[..]),
                "alone, one voter"
            );
        }
    }
    let mut last = Vec::new();
    let grown = until(|| {
        last = procs.iter_mut().map(|p| p.voters().unwrap_or_default()).collect();
        last.iter().all(|v| v.iter().map(|g| counts(g)).eq(["0:3/0", "1:3/0"]))
    });
    assert!(grown, "each group three voters on each server: {last:?}");
    for p in procs {
        p.stop();
    }
}

#[test]
fn two_of_three_hosts_rest_at_one_voter_and_grow_at_the_third() {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let hosts = ports(3);
    let mut procs = vec![Proc::start_up(dirs[0].path(), &hosts, 0, &[])];
    assert!(until(|| procs[0].leads(0) && procs[0].leads(1)), "the first server leads both groups");
    procs.push(Proc::start_up(dirs[1].path(), &hosts, 1, &[]));
    // Each count the first server says, as group:voters/learners.
    let mut seen = std::collections::BTreeSet::new();
    let mut look = |p: &mut Proc| -> Vec<String> {
        let v: Vec<String> = p.voters().unwrap_or_default().iter().map(|g| counts(g).to_owned()).collect();
        seen.extend(v.iter().cloned());
        v
    };
    assert!(until(|| look(&mut procs[0]) == ["0:1/1", "1:1/1"]), "one voter and a learner: {seen:?}");
    let rest = Instant::now() + Duration::from_secs(2);
    while Instant::now() < rest {
        look(&mut procs[0]);
        thread::sleep(Duration::from_millis(20));
    }
    procs.push(Proc::start_up(dirs[2].path(), &hosts, 2, &[]));
    assert!(until(|| look(&mut procs[0]) == ["0:3/0", "1:3/0"]), "three voters: {seen:?}");
    assert!(seen.iter().all(|c| !c.contains(":2/")), "never two voters: {seen:?}");
    for p in procs {
        p.stop();
    }
}

#[test]
fn a_lone_founder_hands_both_groups_to_the_switch_once_they_grow() {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let hosts = ports(3);
    let env = [("FERO_BARE_LEAD", "1")];
    let mut procs = vec![Proc::start_up(dirs[0].path(), &hosts, 0, &env)];
    assert!(until(|| procs[0].leads(0) && procs[0].leads(1)), "the first server leads both groups alone");
    procs.extend((1..3).map(|me| Proc::start_up(dirs[me].path(), &hosts, me, &env)));
    let handed = until(|| procs[1].leads(0) && procs[1].leads(1));
    assert!(handed, "server 1 leads both groups: {:?}", procs[0].lines());
    for p in procs {
        p.stop();
    }
}

/// The shortest election timeout `bare` draws: 10 Raft ticks of 50 ms.
const ELECTION: Duration = Duration::from_millis(500);

#[test]
fn a_server_alone_leads_both_groups_before_an_election_timeout() {
    let dirs: Vec<Scratch> = Scratch::cluster(1);
    let hosts = ports(1);
    // Each life is timed from its start: the founding one, then a restart
    // on the same dir, whose copies come back naming it alone.
    for life in ["founds", "restarts"] {
        let at = Instant::now();
        let p = Proc::start(dirs[0].path(), &hosts, 0, &[]);
        let end = at + WAIT;
        while !(p.leads(0) && p.leads(1)) && Instant::now() < end {
            thread::sleep(Duration::from_millis(2));
        }
        let took = at.elapsed();
        assert!(p.leads(0) && p.leads(1), "a lone server that {life} leads both groups: {:?}", p.lines());
        assert!(took < ELECTION, "a lone server that {life} leads both groups in {took:?}, not within {ELECTION:?}");
        p.stop();
    }
}

#[test]
fn three_servers_keep_counting_through_twenty_kills() {
    let seed: u64 = std::env::var("IO_THREE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut draw = Draw::new(seed);
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let (hosts, mut procs) = cluster_up(&paths(&dirs), |_| Vec::new());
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
        procs[k] = Proc::start_up(dirs[k].path(), &hosts, k, &[]);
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
    procs.into_iter().for_each(Proc::stop);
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
    let g0 = group0(dirs[0].path());
    let lowest = logs.iter().map(|l| l[&g0].1).min().unwrap();
    let held = tokens(stream, logs[0][&g0].0.range(..=lowest).map(|(_, (_, b))| b.as_slice()));
    let twice: Vec<_> = held.iter().filter(|(_, c)| **c > 1).collect();
    assert!(twice.is_empty(), "seed {seed}: writes held twice: {twice:?}");
    let lost: Vec<u64> = done.iter().map(|d| d.0).filter(|n| !held.contains_key(n)).collect();
    assert!(lost.is_empty(), "seed {seed}: answered writes not held: {lost:?}");
    assert!(done.len() > 200, "seed {seed}: only {} writes answered", done.len());
}

/// Three servers on a 200 ms flush, killed together once `answers` writes
/// are answered, with the plant on if `plant`: for each server, how many
/// times its rows hold the last write answered.
///
/// The duty is a majority of three, so the plant goes on only once each
/// group has grown to three voters (HEAL 2.4), each server started again
/// with it: a learner catching up reads old entries back from the
/// leader's journal, and with the mark posted early that read can name
/// rows not yet on disk.
fn kill_all_after(answers: u64, plant: bool) -> Vec<u64> {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let env = vec![("FERO_BARE_FLUSH_MS", "200")];
    let (hosts, mut procs) = cluster_up(&paths(&dirs), |_| env.clone());
    if plant {
        let planted = [env.as_slice(), &[("FERO_BARE_EARLY", "1")]].concat();
        for p in &mut procs {
            p.kill();
        }
        procs = (0..3).map(|i| Proc::start(dirs[i].path(), &hosts, i, &planted)).collect();
        assert!(until(|| procs.iter().all(Proc::up)), "the three up again, planted");
        let up = until(|| procs.iter_mut().all(|p| p.grown(3)));
        assert!(up, "each group holds three voters again: {:?}", procs.iter().map(Proc::errs).collect::<Vec<_>>());
    }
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

/// `FERO_BARE_LEAD` (spec/SHELL.md 5.5, "The server pins"): both groups'
/// leaders go to the server it names, whichever copies won the elections;
/// two targets, so chance alone passes one in some 80 runs. With
/// `FERO_BARE_ASKS`, the leader times each write a client sends it after
/// `time`, and prints the count before its `stopped` line.
#[test]
fn both_leaders_go_to_the_server_the_switch_names() {
    for k in [1usize, 2] {
        let dirs: Vec<Scratch> = Scratch::cluster(3);
        let lead = k.to_string();
        let env = [("FERO_BARE_LEAD", lead.as_str()), ("FERO_BARE_ASKS", "1")];
        let (hosts, mut procs) = cluster_up(&paths(&dirs), |_| env.to_vec());
        assert!(until(|| procs[k].leads(0) && procs[k].leads(1)), "server {k} leads both groups");
        let others = (0..3).filter(|&i| i != k);
        assert!(until(|| others.clone().all(|i| !procs[i].leads(0) && !procs[i].leads(1))), "no other leads");
        // Who leads, as each server has said so far: a change during the
        // writes sends some to another server, untimed here.
        let said = |procs: &[Proc]| -> Vec<usize> {
            procs
                .iter()
                .map(|p| p.lines().iter().filter(|l| l.starts_with("lead ") || l.starts_with("follow ")).count())
                .collect()
        };
        let before = said(&procs);
        procs[k].tell("time");
        // The count has started only once bare says so (SHELL 5.5): a
        // write sent before that may go untimed.
        assert!(until(|| procs[k].lines().iter().any(|l| l == "timing")), "the timing's start, said");
        let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x7173 + k as u64);
        o.first = k;
        o.window = 1;
        let mut l = Load::new(o);
        l.run(100, &AtomicBool::new(false), true).unwrap();
        assert_eq!(l.done().len(), 100);
        let calm = said(&procs) == before;
        let outs: Vec<_> = procs.iter().map(|p| Arc::clone(&p.lines)).collect();
        for p in procs {
            p.stop();
        }
        let out = |i: usize| outs[i].lock().unwrap_or_else(PoisonError::into_inner).clone();
        let at = |lines: &[String], head: &str| lines.iter().position(|l| l.starts_with(head));
        let mine = out(k);
        let a = at(&mine, "asks ").expect("the leader prints its asks");
        let timed: u64 = mine[a].split(' ').nth(1).and_then(|n| n.parse().ok()).unwrap();
        assert_eq!(at(&mine, "ask-buckets"), Some(a + 1));
        let refused: u64 =
            mine.get(a + 2).and_then(|l| l.strip_prefix("ask-refused ")).and_then(|n| n.parse().ok()).unwrap();
        if calm && refused == 0 {
            assert_eq!(timed, 100, "each write timed once");
        } else {
            // A busy box moved a leader: the writes it sent elsewhere are
            // not timed here.
            assert!((1..=100).contains(&timed), "{timed} timed, {refused} refused");
        }
        assert!(at(&mine, "stopped ") > Some(a), "the asks before the stop");
        for i in (0..3).filter(|&i| i != k) {
            let theirs = out(i);
            let a = at(&theirs, "asks ").expect("each prints its asks");
            assert!(theirs[a].starts_with("asks 0 "), "no time started there: {}", theirs[a]);
        }
    }
}

/// bare's input is read in small pieces (`FERO_BARE_ASKS`'s `time` line):
/// 256 MiB with no line end leaves its memory far below that, and the
/// input's end still stops it cleanly.
#[test]
fn bare_reads_input_with_no_line_end_in_little_room() {
    let hosts = ports(1);
    let dir = Scratch::new();
    let mut p = Proc::start_up(dir.path(), &hosts, 0, &[("FERO_BARE_ASKS", "1")]);
    let zeros = vec![0u8; 1 << 20];
    let stdin = p.stdin.as_mut().unwrap();
    for _ in 0..256 {
        stdin.write_all(&zeros).unwrap();
    }
    stdin.flush().unwrap();
    // The pipe holds at most some 64 KiB, so bare has read nearly all.
    let status = std::fs::read_to_string(format!("/proc/{}/status", p.child.id())).unwrap();
    let rss: u64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches(" kB").trim().parse().ok())
        .unwrap();
    assert!(rss < 128 << 10, "bare holds {rss} kB after 256 MiB of input");
    p.stop();
}

/// RT1's switch on `bare` (spec/SHELL.md 5.5): `FERO_BARE_TAPE=off` runs
/// a server that answers writes and leaves no tape event in its dir; any
/// other value is refused before the server starts.
#[test]
fn bare_runs_with_its_tape_off_and_refuses_another_value() {
    let hosts = ports(1);
    let dir = Scratch::new();
    let mut bad = Proc::start(dir.path(), &hosts, 0, &[("FERO_BARE_TAPE", "on")]);
    let status = bad.child.wait().unwrap();
    assert_eq!(status.code(), Some(2), "another value is refused");
    assert!(until(|| bad.errs().iter().any(|l| l.contains("FERO_BARE_TAPE"))), "{:?}", bad.errs());
    let p = Proc::start_up(dir.path(), &hosts, 0, &[("FERO_BARE_TAPE", "off")]);
    assert!(until(|| p.leads(0) && p.leads(1)), "it leads both groups");
    let mut l = Load::new(load::Opts::new(PROJECT, &hosts, NAME, 0x7470));
    l.run(20, &AtomicBool::new(false), true).unwrap();
    assert_eq!(l.done().len(), 20, "each write answered");
    p.stop();
    let mut events = 0;
    let mut files = 0;
    let mut folders = vec![dir.path().to_path_buf()];
    while let Some(f) = folders.pop() {
        for e in std::fs::read_dir(&f).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("tape-")) {
                files += 1;
                events += wire::tape::read(&std::fs::read(&path).unwrap()).unwrap().events.len();
            }
        }
    }
    assert_eq!(events, 0, "no tape event in {files} tape files");
}

/// A cluster whose first server is given a port that is taken (a socket
/// of another test, between the ports being freed and the server binding)
/// says `Address already in use` and is started again on fresh ports, and
/// the three come up. Red with one try only, where the start is left to
/// fail: the harness's own bound.
#[test]
fn a_start_on_a_taken_port_is_tried_again_on_fresh_ports() {
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = held.local_addr().unwrap().to_string();
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let mut first = true;
    let tries = std::cell::Cell::new(0);
    let (hosts, procs) = cluster_up_on(
        &paths(&dirs),
        |_| Vec::new(),
        |n| {
            tries.set(tries.get() + 1);
            let mut hosts = ports(n);
            if std::mem::take(&mut first) {
                hosts[0] = taken.clone();
            }
            hosts
        },
    );
    assert_eq!(tries.get(), 2, "the first start met the taken port, the second came up");
    assert!(!hosts.contains(&taken));
    assert!(procs.iter().all(Proc::up));
    drop(held);
}

/// The same for a server started again on the port it had: it cannot move,
/// so its start is tried until the port is free.
#[test]
fn a_restart_that_meets_a_taken_port_is_tried_until_it_is_free() {
    // A port another test took since it was found free is not this one's.
    let found = std::iter::repeat_with(|| ports(1));
    let bound = |h: Vec<String>| std::net::TcpListener::bind(&h[0]).ok().map(|l| (h, l));
    let (dir, (hosts, held)) = (Scratch::new(), found.take(10).find_map(bound).expect("a free port"));
    let start = Instant::now();
    let free = Duration::from_secs(1);
    let holder = thread::spawn(move || {
        thread::sleep(free);
        drop(held);
    });
    let p = Proc::start_up(dir.path(), &hosts, 0, &[]);
    assert!(start.elapsed() >= free, "it came up on a port that was taken");
    holder.join().unwrap();
    p.stop();
}

#[test]
fn two_servers_restarted_with_the_third_down_elect() {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let (hosts, mut procs) = cluster_up(&paths(&dirs), |_| Vec::new());
    assert!(until(|| procs.iter().any(|p| p.leads0().is_some())), "a leader of group 0");
    assert!(until(|| procs.iter().all(|p| p.at()[1] > 0)), "each copy of group 0 hears its leader");
    thread::sleep(Duration::from_secs(1));
    for p in &mut procs {
        p.kill();
    }
    let two: Vec<Proc> = (0..2).map(|i| Proc::start_up(dirs[i].path(), &hosts, i, &[])).collect();
    assert!(until(|| two.iter().any(|p| p.leads0().is_some())), "the two elect no leader of group 0");
    for (i, d) in dirs.iter().take(2).enumerate() {
        let nodes = files_under(d.path(), "node-2-0");
        let text = std::fs::read_to_string(&nodes.first().expect("a node record").1).unwrap();
        let disks = text.split(' ').find_map(|f| f.strip_prefix("disks=")).expect("disks=");
        let each: Vec<&str> = disks.split(',').collect();
        assert_eq!(each.len(), 3, "server {i}: {disks}");
        for (k, x) in each.iter().enumerate() {
            let kept = x.len() == 32 && x.bytes().all(|b| b.is_ascii_hexdigit());
            assert!(if k == i { *x == "-" } else { kept }, "server {i}: host {k} is {x}");
        }
    }
    drop(two);
}

/// Every file under `dir` whose name starts with `head`, by name.
fn files_under(dir: &std::path::Path, head: &str) -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(f) = folders.pop() {
        for e in std::fs::read_dir(&f).unwrap() {
            let path = e.unwrap().path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            if path.is_dir() {
                folders.push(path);
            } else if name.starts_with(head) {
                out.push((name, path));
            }
        }
    }
    out.sort();
    out
}

/// A field `name=<n>` of a meter line, if the line has it.
fn field(line: &str, name: &str) -> Option<u64> {
    line.split(' ').find_map(|f| f.strip_prefix(name).and_then(|v| v.strip_prefix('='))).and_then(|v| v.parse().ok())
}

/// `bare`'s switch (spec/SHELL.md 2.15): `FERO_BARE_THREADS` picks where
/// the groups run, `shared` when unset, and any other value is refused
/// before the server starts. Under `shared` and `group` a `node-1-<k>`
/// record a kernel thread says which, and the meter prints a line a
/// kernel thread, each naming its thread and group, with its `records=`
/// and its `asks=`, a frame's part counting the asks in it;
/// the journal's counts and the applied indexes are on the front's
/// (thread 0's) alone, and the groups' records are on their own threads.
/// Under `one` there is one record and one line, with no `thread=`.
#[test]
fn bare_s_threads_switch_picks_where_the_groups_run_and_meters_each() {
    let hosts = ports(1);
    let dir = Scratch::new();
    let mut bad = Proc::start(dir.path(), &hosts, 0, &[("FERO_BARE_THREADS", "two")]);
    let status = bad.child.wait().unwrap();
    assert_eq!(status.code(), Some(2), "another value is refused");
    assert!(until(|| bad.errs().iter().any(|l| l.contains("FERO_BARE_THREADS"))), "{:?}", bad.errs());
    for (threads, lines) in [(None, 3), (Some("group"), 3), (Some("one"), 1)] {
        let hosts = ports(1);
        let dir = Scratch::new();
        let mut env = vec![("FERO_BARE_METER", "1")];
        if let Some(t) = threads {
            env.push(("FERO_BARE_THREADS", t));
        }
        let mut p = Proc::start_up(dir.path(), &hosts, 0, &env);
        assert!(until(|| p.leads(0) && p.leads(1)), "it leads both groups");
        // Rows in partitions of their own land in both groups, so a frame
        // of 8 asks is mostly split between the group threads.
        let o = load::Opts { rows: 16, spread: true, ..load::Opts::new(PROJECT, &hosts, NAME, 0x7468) };
        let mut l = Load::new(o);
        l.run(40, &AtomicBool::new(false), true).unwrap();
        assert_eq!(l.done().len(), 40, "each write answered");
        // A thread's counts are as its last tick saw them: the meter is
        // read again until the writes' records are on it.
        let meters = |p: &Proc| p.lines().into_iter().filter(|l| l.starts_with("meter ")).collect::<Vec<_>>();
        let mut m = Vec::new();
        let mut records = 0;
        for read in 1..=50 {
            p.tell("meter");
            assert!(until(|| meters(&p).len() == lines * read), "{threads:?}: {:?}", meters(&p));
            m = meters(&p).split_off(lines * (read - 1));
            records = m.iter().map(|l| field(l, "records").expect("records=")).sum();
            if records >= 40 {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(records >= 40, "{threads:?}: {records} records for 40 writes: {m:?}");
        // Each write is an ask a kernel thread counts, whether its frame
        // came whole or in parts (kind 25).
        let asks: u64 = m.iter().map(|l| field(l, "asks").expect("asks=")).sum();
        assert!(asks >= 40, "{threads:?}: {asks} asks for 40 writes: {m:?}");
        let nodes = files_under(dir.path(), "node-1-");
        let names: Vec<&str> = nodes.iter().map(|n| n.0.as_str()).collect();
        if lines == 1 {
            assert!(!m[0].contains("thread="), "{m:?}");
            assert!(field(&m[0], "jrows").is_some() && field(&m[0], "applied0").is_some(), "{m:?}");
            assert_eq!(names, ["node-1-0"]);
        } else {
            for (k, l) in m.iter().enumerate() {
                assert!(l.starts_with(&format!("meter thread={k} group=")), "{l}");
                let front = k == 0;
                assert_eq!(l.starts_with("meter thread=0 group=none "), front, "{l}");
                assert_eq!(field(l, "jrows").is_some(), front, "the journal's counts: {l}");
                assert_eq!(field(l, "applied0").is_some(), front, "the applied indexes: {l}");
                assert!(!front || field(l, "records") == Some(0), "the front holds no group: {l}");
            }
            assert!(m[1].contains(":0 ") && m[2].contains(":1 "), "{m:?}");
            assert_eq!(names, ["node-1-0", "node-1-1", "node-1-2"]);
        }
        let want = format!(" threads={} ", threads.unwrap_or("shared"));
        for (name, path) in &nodes {
            let text = std::fs::read_to_string(path).unwrap();
            assert!(text.lines().next().is_some_and(|f| f.contains(&want)), "{name}: {text}");
        }
        p.stop();
    }
}

/// A fresh one-time read of group 0's partition on `s`, sub `sub`: the value
/// of its row `row` once the picture is whole, or the code of its `END`.
fn fresh_read(s: &mut TcpStream, id: &[u8; 16], sub: u64, row: &str) -> Result<Option<Vec<u8>>, u8> {
    let (mut m, p) = (Vec::new(), part(0));
    wire::flow::put_sub(&mut m, sub, id, ONE_READ, STATE, 0, &[], Some(&[Step::Text(&p)])).unwrap();
    // A message's second byte is its flags.
    m[1] = wire::flow::FRESH;
    s.write_all(&sealed(&m)).unwrap();
    let mut want = Vec::new();
    wire::change::put_key(&mut want, &[Step::Text(&p), Step::Text(row)], &[]);
    let (mut inb, mut keys, mut held) = (Frames::default(), Keys::new(), None);
    loop {
        while let Some(f) = inb.whole() {
            for m in wire::frame::read(&f, wire::frame::CAP).unwrap().messages() {
                if m.verb == wire::frame::END {
                    return Err(wire::flow::end(m.flags, m.body).unwrap().code);
                }
                if m.verb == wire::frame::SNAP {
                    let p = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    assert_eq!(p.sub, sub);
                    let found = p.rows.filter(|r| want.starts_with(r.key.bytes())).last();
                    held = found.map(|r| r.value.to_vec()).or(held);
                    if p.last {
                        return Ok(held);
                    }
                }
            }
        }
        assert!(inb.more(s).expect("an answer in time"), "the link ended before read {sub}'s answer");
    }
}

/// Each write acked, then read fresh on another link of its leader's: the
/// read holds it, whether the groups have threads of their own or the
/// server has one. At a server that does not lead, the read ends `moved`.
#[test]
fn a_fresh_read_after_an_acked_write_holds_it_on_three_servers() {
    for threads in [None, Some("one")] {
        let dirs: Vec<Scratch> = Scratch::cluster(3);
        let env = |_| threads.map(|t| ("FERO_BARE_THREADS", t)).into_iter().collect();
        let (hosts, procs) = cluster_up(&paths(&dirs), env);
        let mut lead = None;
        assert!(
            until(|| {
                lead = (0..3).find(|&i| procs[i].leads(0));
                lead.is_some()
            }),
            "{threads:?}: a leader of group 0"
        );
        let (k, id) = (lead.unwrap(), common::scratch::founded(dirs[0].path(), "shop", "orders"));
        let link = |i: usize| {
            let mut s = TcpStream::connect(&hosts[i]).unwrap();
            s.set_nodelay(true).unwrap();
            s.set_read_timeout(Some(WAIT)).unwrap();
            s.write_all(&hello()).unwrap();
            s
        };
        let (mut writer, mut reader, mut other) = (link(k), link(k), link((k + 1) % 3));
        for n in 1..=100 {
            let mut m = Vec::new();
            write(&mut m, n, n, 0);
            writer.write_all(&sealed(&m)).unwrap();
            assert_eq!(answer_to(&mut writer, n), Some(wire::code::DONE), "{threads:?}: write {n}");
            let mut held = Vec::new();
            wire::value::put_value(&mut held, &int(n));
            let row = format!("r{n}");
            assert_eq!(fresh_read(&mut reader, &id, n, &row), Ok(Some(held)), "{threads:?}: read {n}");
            if n == 1 {
                assert_eq!(fresh_read(&mut other, &id, n, &row), Err(wire::code::MOVED), "{threads:?}: a follower");
            }
        }
        procs.into_iter().for_each(Proc::stop);
    }
}
