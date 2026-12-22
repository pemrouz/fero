//! Two timed readings of a server's kernel threads under `group`
//! (spec/SHELL.md 2.15, "HT4's second fix round: the picks", items 2 and
//! 3). Readings, never bars of their own: every number they print is
//! provisional (V5-41).
//!
//! `opens_answer_in_time`: one server alone, `IO_OPENS` resources (1,000)
//! opened one after another under `IO_THREADS` (`group`), then a write on
//! each group of each answered `done` over one client link. It prints the
//! time at 50, 100, 200, 250, 500 and 1,000 opens, the time until every
//! write was answered, and the line items the hub handed the kernel
//! threads for each open, the first open's and the last's (under `group`).
//! `IO_THREADS` may be `one` or `shared` too (spec/SHARED.md, T the
//! processors). `IO_SPIN_NS` sets the loop's spin. It gives up after `IO_OPENS_MS`
//! (120,000) and says how far it came.
//!
//! `idle_cpu`: one server alone, `IO_IDLE` resources (4, 50 and 100) open
//! and each group answering a write, then the process's time on a
//! processor over 10 s with nothing sent, as a share of one processor.
//! `IO_IDLE_HOSTS=3` runs three servers in the process, each with every
//! resource open, so Raft's heartbeats reach every group's thread, and
//! reads them together; `IO_AGE=off` gives no tape buffer by its age (the
//! same part, "As built at HT6: the picks", 14).
//!
//! Ignored in the suite: run each alone, under the box's timing lock, with
//! `cargo test --release -p io --test opens -- --ignored --nocapture`.

mod common;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::journal;
use ::io::kthread::{Call, Loop};
use ::io::links;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;
use common::srows::{ports, Halts};
use common::{Scratch, DIALS};
use kernel::resource_id;
use wire::answer::DONE;
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::value::{put_value, Value};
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
    let h = Arc::clone(halts);
    let l = Arc::clone(halts);
    let age_ns = if env("IO_AGE").as_deref() == Some("off") { u64::MAX } else { ::io::tape::Dials::SHELL.age_ns };
    let spin_ns = env("IO_SPIN_NS").and_then(|v| v.parse().ok()).unwrap_or(Loop::SHELL.spin_ns);
    Server::start(Opts {
        project: "shop".into(),
        hosts: hosts.to_vec(),
        me,
        dir: dir.path().to_path_buf(),
        disk: Arc::new(RealDisk),
        lease: DIALS,
        journal: journal::Dials::SHELL,
        links: links::Dials::default(),
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        run: Loop { spin_ns, ..Loop::SHELL },
        tape: ::io::tape::Dials { age_ns, ..::io::tape::Dials::SHELL },
        wake: Some(::io::kthread::unpark(thread::current())),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
        threads,
    })
    .unwrap()
}

/// A partition whose slot is in group `g`.
fn part(g: u16) -> String {
    (0..).map(|i| format!("p{i}")).find(|p| u16::from(wire::slot::slot_of(p.as_bytes(), 4095) >= 2048) == g).unwrap()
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
        let mut f = Vec::new();
        begin(&mut f);
        let h = Hello {
            project: "shop",
            version: VERSION,
            lowest: VERSION,
            role: Role::Client,
            member: [0; 16],
            nonce: [7; 16],
        };
        put_hello(&mut f, &h).unwrap();
        seal(&mut f, VERSION, &[]).unwrap();
        sock.write_all(&f).unwrap();
        let answers = Arc::new(Mutex::new(BTreeMap::new()));
        let a = Arc::clone(&answers);
        let mut r = sock.try_clone().unwrap();
        thread::spawn(move || {
            let mut inb = Vec::new();
            let mut buf = [0u8; 65536];
            loop {
                while inb.len() >= 12 {
                    let len = usize::try_from(u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]])).unwrap();
                    if inb.len() < 12 + len {
                        break;
                    }
                    let f: Vec<u8> = inb.drain(..12 + len).collect();
                    let Ok(read) = frame::read(&f, CAP) else { return };
                    for m in read.messages().filter(|m| m.verb == ANSWER) {
                        let x = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                        a.lock().unwrap().insert(x.ask, x.code);
                    }
                }
                match r.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(got) => inb.extend_from_slice(&buf[..got]),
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
            ask,
            kind: AskKind::Write,
            resource: resource_id("shop", name),
            check: None,
            stream: 100 + u64::from(g),
            number: 1,
            floor: 1,
            copy: 0,
            call_id: ask,
            time_left: 60_000,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let at = begin_ask(&mut m, &head);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        let p = part(g);
        put_ask_write(&mut m, Type::Update, &[Step::Text(&p), Step::Text("r")], &[], None, Some(&v), Guard::None);
        end_message(&mut m, at, 0).unwrap();
        let mut f = Vec::new();
        begin(&mut f);
        f.extend_from_slice(&m);
        seal(&mut f, VERSION, &[]).unwrap();
        self.sock.write_all(&f).unwrap();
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
            let _ = s.turn(room, None);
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
        let _ = s.call(Call::Open { name: format!("r{i}"), options: vec![8, 0] });
        // The hub's line items for the first open and the last.
        if let (true, Some(b), Some(a)) = (i == 1 || i == n, before, s.given()) {
            items.push((i, a - b));
        }
        if marks.contains(&i) || i == n {
            line.push_str(&format!(" {i} at {:.2} s;", t0.elapsed().as_secs_f64()));
        }
        // The main thread takes now and then, as a server's would.
        if s.woke() {
            let _ = s.turn(room, None);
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
            let _ = other.call(Call::Open { name: format!("r{i}"), options: vec![8, 0] });
        }
        open_and_answer(&s, &hosts, &mut room, n, until).unwrap();
        for other in &all {
            let _ = turn_until(other, &mut room, Instant::now() + Duration::from_millis(500), || false);
        }
        let _ = turn_until(&s, &mut room, Instant::now() + Duration::from_secs(2), || false);
        let ticks = AtomicU64::new(cpu_ticks());
        let t0 = Instant::now();
        let _ = turn_until(&s, &mut room, t0 + Duration::from_secs(10), || false);
        let used = cpu_ticks() - ticks.load(Ordering::Relaxed);
        let wall = t0.elapsed().as_secs_f64();
        #[allow(clippy::cast_precision_loss)]
        let share = used as f64 / 100.0 / wall * 100.0;
        say(&format!(
            "idle {threads:?} n={n}, {} servers: {share:.1} % of a processor over {wall:.1} s ({} kernel threads a server)",
            hosts.len(),
            s.views().len()
        ));
        assert!(halts.lock().unwrap().is_empty());
        drop((s, all));
    }
}
