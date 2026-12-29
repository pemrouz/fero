//! The opens' and the idle reading's server, beside io's other helpers
//! and taken whole by the addon's timed reading too
//! (`crates/node/tests/idle.rs`): a server started under the test's
//! dials, a client link that counts its answers, the stand-in main
//! thread's turns, and the process's time on a processor.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::Loop;
use ::io::meter::Meter;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Dials, Threads};
use wire::answer::DONE;
use wire::ask::{AskHead, AskKind, Check, Guard, NO_PATH};
use wire::frame::{self, ANSWER, CAP};
use wire::value::Value;
use wire::Keys;

use super::client::{head, hello, part, sealed, write_under, Frames};
use super::server::{self, open, Halts};
use super::{Scratch, DIALS};

/// A line of the reading, on the error stream.
pub fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn threads() -> Threads {
    match env("IO_THREADS").as_deref() {
        Some("one") => Threads::One,
        Some("shared") => Threads::shared(),
        _ => Threads::Group,
    }
}

pub fn start(dir: &Scratch, hosts: &[String], me: usize, threads: Threads, halts: &Halts) -> Server {
    start_metered(dir, hosts, me, threads, halts, None)
}

/// The same, with the meter given (spec/SHELL.md 5.5).
pub fn start_metered(
    dir: &Scratch,
    hosts: &[String],
    me: usize,
    threads: Threads,
    halts: &Halts,
    meter: Option<Arc<Meter>>,
) -> Server {
    let age_ns = if env("IO_AGE").as_deref() == Some("off") { u64::MAX } else { Dials::SHELL.age_ns };
    let spin_ns = env("IO_SPIN_NS").and_then(|v| v.parse().ok()).unwrap_or(Loop::SHELL.spin_ns);
    Server::start(Opts {
        lease: DIALS,
        run: Loop { spin_ns, ..Loop::SHELL },
        tape: Dials { age_ns, ..Dials::SHELL },
        threads,
        meter,
        ..server::opts(dir, hosts, me, halts)
    })
    .unwrap()
}

/// One client link: each answer's code by its ask number.
pub struct Client {
    sock: TcpStream,
    pub answers: Arc<Mutex<BTreeMap<u64, u8>>>,
}

impl Client {
    pub fn new(host: &str) -> Client {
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
    pub fn write(&mut self, name: &str, ask: u64, g: u16) {
        let mut m = Vec::new();
        let head = AskHead {
            check: Some(Check { name, version: 1, incarnation: 0 }),
            time_left: 60_000,
            ..head(ask, AskKind::Write, 100 + u64::from(g), 1, NO_PATH, 1)
        };
        write_under(&mut m, &head, &[&part(g), "r"], Some(&Value::Int(1)), Guard::None);
        self.sock.write_all(&sealed(&m)).unwrap();
    }

    pub fn done(&self) -> usize {
        self.answers.lock().unwrap().values().filter(|&&c| c == DONE).count()
    }

    pub fn answered(&self) -> usize {
        self.answers.lock().unwrap().len()
    }
}

/// The stand-in main thread's turns until `what` holds or `until` passes.
pub fn turn_until(s: &Server, room: &mut Room, until: Instant, what: impl Fn() -> bool) -> bool {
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
pub fn open_and_answer(s: &Server, hosts: &[String], room: &mut Room, n: u64, until: Instant) -> Result<f64, String> {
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

/// The process's time on a processor so far, in clock ticks (100 a
/// second), from `/proc/self/stat`'s fields 14 and 15.
pub fn cpu_ticks() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap();
    let after = &s[s.rfind(')').unwrap() + 2..];
    let f: Vec<&str> = after.split(' ').collect();
    // Field 3 is `after`'s first: utime is field 14, stime 15.
    f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
}
