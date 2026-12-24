//! Two timed readings of a server's kernel threads under `group`
//! (spec/SHELL.md 2.15). Readings, never bars of their own: every number
//! they print is provisional (V5-41).
//!
//! `opens_answer_in_time`: one server alone, `IO_OPENS` resources (1,000)
//! opened one after another under `IO_THREADS` (`group`), then a write on
//! each group of each answered `done` over one client link. It prints the
//! time at 50, 100, 200, 250, 500 and 1,000 opens, the time until every
//! write was answered, and the line items the hub handed the kernel
//! threads for each open, the first open's and the last's (under `group`).
//! `IO_THREADS` may be `one` or `shared` too (spec/SHELL.md 2.15, T the
//! processors). `IO_SPIN_NS` sets the loop's spin. It gives up after `IO_OPENS_MS`
//! (120,000) and says how far it came.
//!
//! `idle_cpu`: one server alone, `IO_IDLE` resources (4, 50 and 100) open
//! and each group answering a write, then the process's time on a
//! processor over 10 s with nothing sent, as a share of one processor.
//! `IO_IDLE_HOSTS=3` runs three servers in the process, each with every
//! resource open, so Raft's heartbeats reach every group's thread, and
//! reads them together; `IO_AGE=off` gives no tape buffer by its age (the
//! same part).
//!
//! Ignored in the suite: run each alone, under the box's timing lock, with
//! `cargo test --release -p io --test opens -- --ignored --nocapture`.

mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::Loop;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Dials, Threads};
use common::client::{head, hello, part, sealed, write_under, Frames};
use common::server::{self, open, ports, Halts};
use common::{Scratch, DIALS};
use kernel::resource_id;
use wire::answer::DONE;
use wire::ask::{AskHead, AskKind, Guard, NO_PATH};
use wire::frame::{self, ANSWER, CAP};
use wire::value::Value;
use wire::Keys;

/// A line of the reading, on the error stream.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn threads() -> Threads {
    match env("IO_THREADS").as_deref() {
        Some("one") => Threads::One,
        Some("shared") => Threads::shared(),
        _ => Threads::Group,
    }
}

fn start(dir: &Scratch, hosts: &[String], me: usize, threads: Threads, halts: &Halts) -> Server {
    let age_ns = if env("IO_AGE").as_deref() == Some("off") { u64::MAX } else { Dials::SHELL.age_ns };
    let spin_ns = env("IO_SPIN_NS").and_then(|v| v.parse().ok()).unwrap_or(Loop::SHELL.spin_ns);
    Server::start(Opts {
        lease: DIALS,
        run: Loop { spin_ns, ..Loop::SHELL },
        tape: Dials { age_ns, ..Dials::SHELL },
        threads,
        ..server::opts(dir, hosts, me, halts)
    })
    .unwrap()
}

/// One client link: each answer's code by its ask number.
struct Client {
    sock: TcpStream,
    answers: Arc<Mutex<BTreeMap<u64, u8>>>,
}

impl Client {
    fn new(host: &str) -> Client {
        let mut sock = TcpStream::connect(host).unwrap();
        sock.set_nodelay(true).unwrap();
        sock.write_all(&hello()).unwrap();
        let answers = Arc::new(Mutex::new(BTreeMap::new()));
        let a = Arc::clone(&answers);
        let mut r = sock.try_clone().unwrap();
        thread::spawn(move || {
            let mut inb = Frames::default();
            while inb.more(&mut r).unwrap_or(false) {
                while let Some(f) = inb.whole() {
                    let Ok(read) = frame::read(&f, CAP) else { return };
                    for m in read.messages().filter(|m| m.verb == ANSWER) {
                        let x = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                        a.lock().unwrap().insert(x.ask, x.code);
                    }
                }
            }
        });
        Client { sock, answers }
    }

    /// A write of `[<group g's partition>, "r"]` in resource `name`, ask
    /// `ask`, the first of its stream.
    fn write(&mut self, name: &str, ask: u64, g: u16) {
        let mut m = Vec::new();
        let head = AskHead {
            resource: resource_id("shop", name),
            time_left: 60_000,
            ..head(ask, AskKind::Write, 100 + u64::from(g), 1, NO_PATH, 1)
        };
        write_under(&mut m, &head, &[&part(g), "r"], Some(&Value::Int(1)), Guard::None);
        self.sock.write_all(&sealed(&m)).unwrap();
    }

    fn done(&self) -> usize {
        self.answers.lock().unwrap().values().filter(|&&c| c == DONE).count()
    }

    fn answered(&self) -> usize {
        self.answers.lock().unwrap().len()
    }
}

/// The stand-in main thread's turns until `what` holds or `until` passes.
fn turn_until(s: &Server, room: &mut Room, until: Instant, what: impl Fn() -> bool) -> bool {
    while Instant::now() < until {
        if s.woke() {
            let _ = s.turn(room);
        }
        if what() {
            return true;
        }
        thread::park_timeout(Duration::from_millis(2));
    }
    false
}

/// `n` resources opened, then a write on each group of each answered: the
/// opens' times at each mark, and the time until every write was answered.
/// None when `until` passed first, with how far it came.
fn open_and_answer(s: &Server, hosts: &[String], room: &mut Room, n: u64, until: Instant) -> Result<f64, String> {
    let t0 = Instant::now();
    let mut line = format!("opens n={n}:");
    let marks = [50, 100, 200, 250, 500, 1_000];
    let mut items = Vec::new();
    for i in 1..=n {
        if Instant::now() >= until {
            return Err(format!("{line} gave up at open {i}"));
        }
        let before = s.given();
        open(s, &format!("r{i}"));
        // The hub's line items for the first open and the last.
        if let (true, Some(b), Some(a)) = (i == 1 || i == n, before, s.given()) {
            items.push((i, a - b));
        }
        if marks.contains(&i) || i == n {
            line.push_str(&format!(" {i} at {:.2} s;", t0.elapsed().as_secs_f64()));
        }
        // The main thread takes now and then, as a server's would.
        if s.woke() {
            let _ = s.turn(room);
        }
    }
    let opened = t0.elapsed().as_secs_f64();
    for (i, k) in &items {
        say(&format!("open {i}: {k} line items from the hub"));
    }
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    for i in 1..=n {
        for g in [0, 1] {
            ask += 1;
            c.write(&format!("r{i}"), ask, g);
        }
    }
    let want = usize::try_from(2 * n).unwrap();
    // A write sent before its groups elect is told `no-leader`; it is
    // sent again, every 100 ms, until every one is `done`.
    let mut retries = 0;
    loop {
        let round = (Instant::now() + Duration::from_millis(100)).min(until);
        let _ = turn_until(s, room, round, || c.done() == want);
        if c.done() == want || Instant::now() >= until {
            break;
        }
        retries += 1;
        let codes: Vec<(u64, u8)> = c.answers.lock().unwrap().iter().map(|(&a, &k)| (a, k)).collect();
        c.answers.lock().unwrap().retain(|_, k| *k == DONE);
        for (a, _) in codes.into_iter().filter(|&(_, k)| k != DONE) {
            let (i, g) = ((a - 1) / 2 + 1, u16::try_from((a - 1) % 2).unwrap());
            c.write(&format!("r{i}"), a, g);
        }
    }
    if c.done() < want {
        let codes: Vec<u8> = c.answers.lock().unwrap().values().copied().collect();
        return Err(format!(
            "{line} opened in {opened:.2} s; {} of {want} writes done when it gave up, {} answered: {:?}",
            c.done(),
            c.answered(),
            &codes[..codes.len().min(10)]
        ));
    }
    let answered = t0.elapsed().as_secs_f64();
    say(&format!("{line} opened in {opened:.2} s; every write done at {answered:.2} s ({retries} rounds of 100 ms)"));
    Ok(answered)
}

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

/// The process's time on a processor so far, in clock ticks (100 a
/// second), from `/proc/self/stat`'s fields 14 and 15.
fn cpu_ticks() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap();
    let after = &s[s.rfind(')').unwrap() + 2..];
    let f: Vec<&str> = after.split(' ').collect();
    // Field 3 is `after`'s first: utime is field 14, stime 15.
    f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
}

/// A kernel thread whose copies are all quiet parks past its 5 ms tick
/// (spec/HEAL.md 2.9, "A thread's turns and its park"): three servers in
/// one process, `r1` open on each; once its groups are quiet, each kernel
/// thread of the first ticks far fewer than 200 times a second, even with
/// each `PING` that comes stepping a `Tick` first.
#[test]
fn a_kernel_thread_of_quiet_groups_parks_past_its_tick() {
    let (dirs, halts) = ([Scratch::new(), Scratch::new(), Scratch::new()], Halts::default());
    let hosts = ports(3);
    let mut all: Vec<Server> = (0..3).map(|me| start(&dirs[me], &hosts, me, Threads::Group, &halts)).collect();
    let s = all.remove(0);
    let mut room = Room::new(1 << 20);
    for other in &all {
        open(other, "r1");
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

#[test]
#[ignore = "a timed reading: run it alone under the box's timing lock"]
fn idle_cpu() {
    let ns: Vec<u64> =
        env("IO_IDLE").map_or_else(|| vec![4, 50, 100], |v| v.split(',').map(|x| x.parse().unwrap()).collect());
    let threads = threads();
    for n in ns {
        let (dirs, halts) = ([Scratch::new(), Scratch::new(), Scratch::new()], Halts::default());
        let hosts = ports(env("IO_IDLE_HOSTS").map_or(1, |v| v.parse().unwrap()));
        let mut all: Vec<Server> = (0..hosts.len()).map(|me| start(&dirs[me], &hosts, me, threads, &halts)).collect();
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
        let t0 = Instant::now();
        let _ = turn_until(&s, &mut room, t0 + Duration::from_secs(10), || false);
        let used = cpu_ticks() - ticks.load(Ordering::Relaxed);
        let wall = t0.elapsed().as_secs_f64();
        let each: Vec<(u64, u64)> = counts().iter().zip(&before).map(|(a, b)| (a.0 - b.0, a.1 - b.1)).collect();
        #[allow(clippy::cast_precision_loss)]
        let share = used as f64 / 100.0 / wall * 100.0;
        say(&format!(
            "idle {threads:?} n={n}, {} servers: {share:.1} % of a processor over {wall:.1} s ({} kernel threads a server; the first's ticks and parks each: {each:?})",
            hosts.len(),
            s.views().len()
        ));
        assert!(halts.lock().unwrap().is_empty());
        drop((s, all));
    }
}
