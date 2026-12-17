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

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot;
use ::io::dir::{self, Opts as DirOpts};
use ::io::disk::RealDisk;
use ::io::journal;
use ::io::lease::{self, OnLost};
use ::io::load::{self, Load, Shown};
use ::io::names::Cluster;
use common::Scratch;
use kernel::{Row, RowBody};

const BARE: &str = env!("CARGO_BIN_EXE_bare");
const PROJECT: &str = "shop";
const NAME: &str = "orders";

/// A lease of 300 ms, the lease table's: a server started again after a
/// kill waits out the rest of the dead holder's lease (`dir-lease.6`),
/// up to 10 s with the shell's dials.
const LEASE: &[(&str, &str)] = &[("FERO_BARE_LEASE_MS", "300")];

/// The longest any wait of a round takes.
const WAIT: Duration = Duration::from_secs(30);

/// A small seeded source (xorshift64*).
struct Draw(u64);

impl Draw {
    fn new(seed: u64) -> Draw {
        Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n.max(1)
    }
}

/// One `bare` process: its lines as it prints them.
struct Proc {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Proc {
    fn start(dir: &Path, hosts: &[String], me: usize, env: &[(&str, &str)]) -> Proc {
        let mut c = Command::new(BARE);
        c.arg(dir).arg(hosts.join(",")).arg(me.to_string());
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.spawn().expect("bare starts");
        let out = child.stdout.take().unwrap();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let l = Arc::clone(&lines);
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                l.lock().unwrap_or_else(PoisonError::into_inner).push(line);
            }
        });
        let stdin = child.stdin.take();
        Proc { child, stdin, lines }
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn up(&self) -> bool {
        self.lines().iter().any(|l| l.starts_with("up "))
    }

    /// The term group 0 is led in here, if this copy leads it.
    fn leads0(&self) -> Option<u64> {
        let lines = self.lines();
        let last = lines.iter().rev().find(|l| l.starts_with("lead 0 ") || l.starts_with("follow 0 "))?;
        let term = last.rsplit(' ').next()?.parse().ok()?;
        last.starts_with("lead").then_some(term)
    }

    /// Writes `line` on the server's standard input.
    fn tell(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("the input is open");
        writeln!(stdin, "{line}").expect("bare reads its input");
        stdin.flush().unwrap();
    }

    /// Whether this copy's last word on group `g` is that it leads it.
    fn leads(&self, g: u8) -> bool {
        let (lead, follow) = (format!("lead {g} "), format!("follow {g} "));
        self.lines()
            .iter()
            .rev()
            .find(|l| l.starts_with(&lead) || l.starts_with(&follow))
            .is_some_and(|l| l.starts_with("lead"))
    }

    /// The last `at` line: applied and commit of group 0, then of group 1.
    fn at(&self) -> [u64; 4] {
        let lines = self.lines();
        let Some(last) = lines.iter().rev().find(|l| l.starts_with("at ")) else { return [0; 4] };
        let n: Vec<u64> = last.split(' ').skip(1).filter_map(|x| x.parse().ok()).collect();
        [n[0], n[1], n[2], n[3]]
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// The clean stop: the standard input ends; whether it ended well,
    /// released its record and counted no block.
    fn stop(mut self) -> bool {
        drop(self.stdin.take());
        let end = Instant::now() + WAIT;
        while Instant::now() < end {
            if let Ok(Some(status)) = self.child.try_wait() {
                thread::sleep(Duration::from_millis(50));
                // A clean stop that released its record, with no block
                // counted (5.5).
                return status.success() && self.lines().iter().any(|l| l.starts_with("stopped true blocks 0 "));
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.kill();
        }
    }
}

/// `n` ports free on loopback now.
fn ports(n: usize) -> Vec<String> {
    let held: Vec<TcpListener> = (0..n).map(|_| TcpListener::bind("127.0.0.1:0").unwrap()).collect();
    held.iter().map(|l| l.local_addr().unwrap().to_string()).collect()
}

/// Waits until `what` holds, at most `WAIT`: whether it did.
fn until(mut what: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if what() {
            return true;
        }
        thread::sleep(Duration::from_millis(2));
    }
    false
}

/// A running `load` on its own thread.
struct Running {
    stop: Arc<AtomicBool>,
    shown: Arc<Shown>,
    stream: u64,
    thread: thread::JoinHandle<Result<Vec<(u64, bool)>, String>>,
}

fn load_on(hosts: &[String], window: usize, stream: u64, drain: bool) -> Running {
    let mut o = load::Opts::new(PROJECT, hosts, NAME, stream);
    o.window = window;
    // 1,000 writes a second: the rounds time kills, not a full journal.
    o.rate = 1_000;
    let mut l = Load::new(o);
    let stop = Arc::new(AtomicBool::new(false));
    let shown = l.shown();
    let st = Arc::clone(&stop);
    let thread = thread::spawn(move || l.run(u64::MAX, &st, drain).map(|()| l.done().to_vec()));
    Running { stop, shown, stream, thread }
}

impl Running {
    fn answered(&self) -> u64 {
        self.shown.answered.load(Ordering::Acquire)
    }

    fn end(self) -> Vec<(u64, bool)> {
        self.stop.store(true, Ordering::Release);
        self.thread.join().unwrap().unwrap()
    }
}

/// A dir opened and booted as server `me` of `hosts`: its rows.
fn boot_dir(dir: &Path, hosts: &[String], me: usize) -> Vec<Row> {
    let refs: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let peer = Cluster::new(PROJECT, &refs, me).unwrap().mine().peer;
    let o = DirOpts { project: PROJECT.into(), peer, dials: lease::Dials::SHELL };
    let quiet: OnLost = Box::new(|_| {});
    let opened = dir::open(Arc::new(RealDisk), dir, &o, quiet).unwrap();
    let b = boot::boot(&opened.retired, opened.life.member(), journal::Dials::SHELL.piece).unwrap();
    let rows = b.pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect();
    assert!(opened.life.release().unwrap());
    rows
}

/// A group, as a key: its resource and its number.
type Key = ([u8; 16], u16);

/// A group's log: each index's term and batch; and its highest commit.
type Log = (BTreeMap<u64, (u64, Vec<u8>)>, u64);

/// Each group's log as the rows leave it, with its highest commit.
fn logs(rows: &[Row]) -> BTreeMap<Key, Log> {
    let mut out: BTreeMap<Key, Log> = BTreeMap::new();
    for r in rows {
        let (log, commit) = out.entry((r.group.resource, r.group.group)).or_default();
        match &r.body {
            RowBody::Entry { index, term, batch } => {
                log.insert(*index, (*term, batch.clone()));
            }
            RowBody::Cut { from } => {
                let _ = log.split_off(from);
            }
            RowBody::Hard { commit: c, .. } => *commit = (*commit).max(*c),
        }
    }
    out
}

/// Each write's number in `stream` that `batches` hold, with its count.
fn tokens<'a>(stream: u64, batches: impl Iterator<Item = &'a [u8]>) -> BTreeMap<u64, u64> {
    let head = load::token(stream, 0);
    let prefix = &head.as_bytes()[..head.len() - 10];
    let mut out = BTreeMap::new();
    for b in batches {
        let mut at = 0;
        while let Some(i) = b[at..].windows(prefix.len()).position(|w| w == prefix) {
            let start = at + i + prefix.len();
            let digits = std::str::from_utf8(&b[start..(start + 10).min(b.len())]).unwrap_or("");
            if let Ok(n) = digits.parse::<u64>() {
                *out.entry(n).or_default() += 1;
            }
            at = start;
        }
    }
    out
}

fn group0() -> Key {
    (kernel::resource_id(PROJECT, NAME), 0)
}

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

/// `FERO_BARE_LEAD` (spec/SHELL.md 5.5, "The server pins"): both groups'
/// leaders go to the server it names, whichever copies won the elections;
/// two targets, so chance alone passes one in some 80 runs. With
/// `FERO_BARE_ASKS`, the leader times each write a client sends it after
/// `time`, and prints the count before its `stopped` line.
#[test]
fn both_leaders_go_to_the_server_the_switch_names() {
    for k in [1usize, 2] {
        let hosts = ports(3);
        let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
        let lead = k.to_string();
        let env = [("FERO_BARE_LEAD", lead.as_str()), ("FERO_BARE_ASKS", "1")];
        let mut procs: Vec<Proc> = (0..3).map(|i| Proc::start(dirs[i].path(), &hosts, i, &env)).collect();
        assert!(until(|| procs.iter().all(Proc::up)), "the three are up");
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
        let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x7173 + k as u64);
        o.first = k;
        o.window = 1;
        let mut l = Load::new(o);
        l.run(100, &AtomicBool::new(false), true).unwrap();
        assert_eq!(l.done().len(), 100);
        let calm = said(&procs) == before;
        let outs: Vec<_> = procs.iter().map(|p| Arc::clone(&p.lines)).collect();
        for p in procs {
            assert!(p.stop(), "a clean stop");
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
    let mut p = Proc::start(dir.path(), &hosts, 0, &[("FERO_BARE_ASKS", "1")]);
    assert!(until(|| p.up()), "up");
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
    assert!(p.stop(), "a clean stop");
}

#[test]
fn the_one_duty_holds_and_its_plant_loses_a_write() {
    let kept = kill_all_after(1, false);
    assert!(kept.iter().filter(|&&c| c > 0).count() >= 2, "without the plant the write is kept: {kept:?}");
    let planted = kill_all_after(4, true);
    assert_eq!(planted, [0, 0, 0], "with the plant the write is gone");
}
