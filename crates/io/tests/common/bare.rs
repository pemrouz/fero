//! Real `bare` processes on loopback, for `three.rs` and `recorder.rs`
//! (spec/SHELL.md 2.2; 2.9): a process and its lines, `load` on a thread,
//! and a dir booted and read back as each group's log.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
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
use kernel::{Row, RowBody};

use super::server::ports;

pub const BARE: &str = env!("CARGO_BIN_EXE_bare");
pub const PROJECT: &str = "shop";
pub const NAME: &str = "orders";

/// The longest any wait of a round takes.
pub const WAIT: Duration = Duration::from_secs(30);

/// A small seeded source (xorshift64*).
pub struct Draw(u64);

impl Draw {
    pub fn new(seed: u64) -> Draw {
        Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n.max(1)
    }
}

/// One `bare` process: its lines as it prints them, and its error
/// stream's, which are also printed.
pub struct Proc {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub lines: Arc<Mutex<Vec<String>>>,
    errs: Arc<Mutex<Vec<String>>>,
}

impl Proc {
    pub fn start(dir: &Path, hosts: &[String], me: usize, env: &[(&str, &str)]) -> Proc {
        let mut c = Command::new(BARE);
        c.arg(dir).arg(hosts.join(",")).arg(me.to_string());
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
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
        let err = child.stderr.take().unwrap();
        let errs = Arc::new(Mutex::new(Vec::new()));
        let e = Arc::clone(&errs);
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = writeln!(std::io::stderr(), "{line}");
                e.lock().unwrap_or_else(PoisonError::into_inner).push(line);
            }
        });
        let stdin = child.stdin.take();
        Proc { child, stdin, lines, errs }
    }

    /// A server started, and waited for until it says `up`. The port may
    /// be its last life's, and a socket of another test may have taken it
    /// since: such a start is tried again, on the same port.
    ///
    /// # Panics
    /// With its error stream, when it is not up in `WAIT`.
    pub fn start_up(dir: &Path, hosts: &[String], me: usize, env: &[(&str, &str)]) -> Proc {
        let end = Instant::now() + WAIT;
        loop {
            let mut p = Proc::start(dir, hosts, me, env);
            until(|| p.up() || matches!(p.child.try_wait(), Ok(Some(_))));
            if p.up() {
                return p;
            }
            // Its last lines may still be on their way here, and a taken
            // port is not asked for in a tight loop.
            thread::sleep(Duration::from_millis(200));
            assert!(
                p.port_taken() && Instant::now() < end,
                "server {me} is not up, on {hosts:?}; its error stream: {:#?}",
                p.errs()
            );
        }
    }

    /// Whether its start failed on a port that is taken.
    fn port_taken(&self) -> bool {
        self.errs().iter().any(|l| l.contains("Address already in use"))
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What it wrote on its error stream so far.
    pub fn errs(&self) -> Vec<String> {
        self.errs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn up(&self) -> bool {
        self.lines().iter().any(|l| l.starts_with("up "))
    }

    /// The term group 0 is led in here, if this copy leads it.
    pub fn leads0(&self) -> Option<u64> {
        let lines = self.lines();
        let last = lines.iter().rev().find(|l| l.starts_with("lead 0 ") || l.starts_with("follow 0 "))?;
        let term = last.rsplit(' ').next()?.parse().ok()?;
        last.starts_with("lead").then_some(term)
    }

    /// Writes `line` on the server's standard input.
    pub fn tell(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("the input is open");
        writeln!(stdin, "{line}").expect("bare reads its input");
        stdin.flush().unwrap();
    }

    /// Whether this copy's last word on group `g` is that it leads it.
    pub fn leads(&self, g: u8) -> bool {
        let (lead, follow) = (format!("lead {g} "), format!("follow {g} "));
        self.lines()
            .iter()
            .rev()
            .find(|l| l.starts_with(&lead) || l.starts_with(&follow))
            .is_some_and(|l| l.starts_with("lead"))
    }

    /// Each group row's `<group>:<voters>/<learners>:<role>`, from a
    /// `voters` line asked now; none when it does not come in `WAIT`.
    pub fn voters(&mut self) -> Option<Vec<String>> {
        let seen = self.lines().len();
        self.tell("voters");
        let mut got = None;
        until(|| {
            let lines = self.lines();
            got = lines[seen..]
                .iter()
                .find_map(|l| l.strip_prefix("voters"))
                .map(|v| v.split_whitespace().map(String::from).collect());
            got.is_some()
        });
        got
    }

    /// Whether each group this server holds has `voters` voters and no
    /// learner (spec/HEAL.md 2.4), as a `voters` line asked now says.
    pub fn grown(&mut self, voters: usize) -> bool {
        let full = format!(":{voters}/0");
        self.voters().is_some_and(|v| !v.is_empty() && v.iter().all(|g| counts(g).ends_with(&full)))
    }

    /// Whether this server holds `groups` copies and leads each, as a
    /// `voters` line asked now says.
    pub fn leads_all(&mut self, groups: usize) -> bool {
        self.voters().is_some_and(|v| v.len() == groups && v.iter().all(|g| g.ends_with(":lead")))
    }

    /// The last `at` line: applied and commit of group 0, then of group 1.
    pub fn at(&self) -> [u64; 4] {
        let lines = self.lines();
        let Some(last) = lines.iter().rev().find(|l| l.starts_with("at ")) else { return [0; 4] };
        let n: Vec<u64> = last.split(' ').skip(1).filter_map(|x| x.parse().ok()).collect();
        [n[0], n[1], n[2], n[3]]
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// The clean stop: the standard input ends, and the process ends well,
    /// its record released and no block counted (5.5).
    ///
    /// # Panics
    /// With what it said last, when it does not.
    pub fn stop(mut self) {
        drop(self.stdin.take());
        let end = Instant::now() + WAIT;
        let mut status = None;
        while status.is_none() && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
            status = self.child.try_wait().ok().flatten();
        }
        // Its last lines may still be on their way here.
        thread::sleep(Duration::from_millis(50));
        let lines = self.lines();
        let clean = lines.iter().any(|l| l.starts_with("stopped true blocks 0 "));
        let last = &lines[lines.len().saturating_sub(4)..];
        assert!(clean && status.is_some_and(|s| s.success()), "no clean stop: {status:?}, after {last:#?}");
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.kill();
        }
    }
}

/// How many times a cluster's start is tried when a port it was given is
/// taken before the servers bind it.
const TRIES: usize = 5;

/// `dirs.len()` servers of one cluster, started on ports free now, each
/// with its own `env`, and waited for until each says `up`. `ports` frees
/// its sockets before the servers bind them, so a socket of another test
/// can take one between; a start that fails with `Address already in use`
/// is tried again on fresh ports, emptied dirs and an emptied store, at
/// most `TRIES` times in all: a dir keeps its groups' configs, whose voters
/// are the peers of the last addresses (spec/HEAL.md 2.4, "The config"),
/// and the store the ids the last servers founded (2.3). Then it waits
/// until each group has grown to as many voters as there are servers.
/// When a wait ends short, each one's error stream is in the panic.
pub fn cluster_up<'a>(dirs: &[&Path], env: impl Fn(usize) -> Vec<(&'a str, &'a str)>) -> (Vec<String>, Vec<Proc>) {
    cluster_up_on(dirs, env, ports)
}

/// [`cluster_up`], the ports it starts on given by `fresh`: a view for the
/// row that gives a taken one first.
pub fn cluster_up_on<'a>(
    dirs: &[&Path],
    env: impl Fn(usize) -> Vec<(&'a str, &'a str)>,
    mut fresh: impl FnMut(usize) -> Vec<String>,
) -> (Vec<String>, Vec<Proc>) {
    let taken = |ps: &[Proc]| ps.iter().any(Proc::port_taken);
    for attempt in 1..=TRIES {
        if attempt > 1 {
            for d in dirs {
                std::fs::remove_dir_all(d).and_then(|()| std::fs::create_dir_all(d)).expect("a dir emptied");
                let _ = std::fs::remove_dir_all(d.parent().unwrap_or(d).join("objects"));
            }
        }
        let hosts = fresh(dirs.len());
        let mut procs: Vec<Proc> = dirs.iter().enumerate().map(|(i, d)| Proc::start(d, &hosts, i, &env(i))).collect();
        until(|| procs.iter().all(Proc::up) || taken(&procs));
        if procs.iter().all(Proc::up) {
            // Each group is founded on one server and grows (HEAL 2.4): the
            // rows start from all of them voting.
            let n = dirs.len();
            if !until(|| procs.iter_mut().all(|p| p.grown(n))) {
                let said: Vec<_> = procs.iter_mut().map(|p| (p.voters(), p.errs())).collect();
                panic!("each group grows to {n} voters: {said:?}");
            }
            return (hosts, procs);
        }
        if !taken(&procs) || attempt == TRIES {
            let errs: Vec<Vec<String>> = procs.iter().map(Proc::errs).collect();
            panic!(
                "the {} are not up (try {attempt} of {TRIES}), on {hosts:?}; their error streams: {errs:?}",
                dirs.len()
            );
        }
    }
    unreachable!("the last try returns or panics")
}

/// A `voters` row's `<group>:<voters>/<learners>`, its role left out.
pub fn counts(row: &str) -> &str {
    row.rsplit_once(':').map_or(row, |(c, _)| c)
}

/// Waits until `what` holds, at most `WAIT`: whether it did.
pub fn until(mut what: impl FnMut() -> bool) -> bool {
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
pub struct Running {
    pub stop: Arc<AtomicBool>,
    pub shown: Arc<Shown>,
    pub stream: u64,
    pub thread: thread::JoinHandle<Result<Vec<(u64, bool)>, String>>,
}

pub fn load_on(hosts: &[String], window: usize, stream: u64, drain: bool) -> Running {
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
    pub fn answered(&self) -> u64 {
        self.shown.answered.load(Ordering::Acquire)
    }

    pub fn end(self) -> Vec<(u64, bool)> {
        self.stop.store(true, Ordering::Release);
        self.thread.join().unwrap().unwrap()
    }
}

/// A dir opened and booted as server `me` of `hosts`: its rows.
pub fn boot_dir(dir: &Path, hosts: &[String], me: usize) -> Vec<Row> {
    let refs: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let name = Cluster::new(PROJECT, &refs, me).unwrap().mine().name;
    let o = DirOpts { project: PROJECT.into(), name, dials: lease::Dials::SHELL };
    let quiet: OnLost = Box::new(|_| {});
    let opened = dir::open(Arc::new(RealDisk), dir, &o, quiet).unwrap();
    let b = boot::boot(&opened.retired, opened.life.member(), journal::Dials::SHELL.piece).unwrap();
    let rows = b.pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect();
    assert!(opened.life.release().unwrap());
    rows
}

/// A group, as a key: its resource and its number.
pub type Key = ([u8; 16], u16);

/// A group's log: each index's term and batch; and its highest commit.
pub type Log = (BTreeMap<u64, (u64, Vec<u8>)>, u64);

/// Each group's log as the rows leave it, with its highest commit.
pub fn logs(rows: &[Row]) -> BTreeMap<Key, Log> {
    let mut out: BTreeMap<Key, Log> = BTreeMap::new();
    for r in rows {
        let (log, commit) = out.entry((r.group.resource, r.group.group)).or_default();
        match &r.body {
            RowBody::Entry { index, term, batch } => {
                log.insert(*index, (*term, batch.clone()));
            }
            RowBody::Member { index, term, .. } => {
                log.insert(*index, (*term, Vec::new()));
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
pub fn tokens<'a>(stream: u64, batches: impl Iterator<Item = &'a [u8]>) -> BTreeMap<u64, u64> {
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

/// Group 0 of `orders`, by the id the store beside `dir` holds (HEAL 2.3).
pub fn group0(dir: &Path) -> Key {
    (super::scratch::founded(dir, PROJECT, NAME), 0)
}
