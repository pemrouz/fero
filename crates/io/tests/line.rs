//! The addon's safe half (spec/SHELL.md 2.8): the settings read strictly,
//! and one real server driven through `step` as the addon drives it, each
//! call's input in SHAPES 10.1's bytes.
#![cfg(target_os = "linux")]

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use io::hub::View;
use io::kthread::Stats;
use io::line::{Buf, Pins, Refusal, Settings, Shell, Tuning, TAKE_ROOM};
use io::steps::{self, StepTimes};
use io::tape::Threads;
use wire::num::put_varint;
use wire::value::{put_value, Value};

fn scratch(name: &str) -> PathBuf {
    // A folder of its own, so the store beside the dir (`objects`,
    // spec/HEAL.md 2.3) starts empty too.
    let root = std::env::temp_dir().join(format!("io-line-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dir = root.join("m0");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn port() -> String {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
}

/// Whether a caller's `HELLO` at `at` is answered with the directory's.
fn hosts_the_directory(at: &str) -> bool {
    use std::io::{Read, Write};
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if let Ok(mut s) = std::net::TcpStream::connect(at) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut f = Vec::new();
            wire::frame::begin(&mut f);
            let hello = wire::link::Hello::caller("shop", 1, [0; 16], [0; 16], [7; 16]);
            wire::link::put_hello(&mut f, &hello).unwrap();
            wire::frame::seal(&mut f, 1, &[]).unwrap();
            let mut head = [0; 12];
            if s.write_all(&f).is_ok() && s.read_exact(&mut head).is_ok() {
                let mut body = vec![0; u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize];
                let _ = s.read_exact(&mut body);
                let mut whole = head.to_vec();
                whole.extend_from_slice(&body);
                let read = wire::frame::read(&whole, wire::frame::CAP).unwrap();
                let first = read.messages().next().unwrap();
                return wire::link::hello(first.body).is_ok_and(|h| h.role == wire::link::Role::Directory);
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

fn settings(fields: Vec<(&str, Value)>) -> Vec<u8> {
    let mut b = Vec::new();
    put_value(&mut b, &Value::Object(fields.into_iter().map(|(k, v)| (String::from(k), v)).collect()));
    b
}

fn good(dir: &Path, host: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("project", text("shop")),
        ("hosts", Value::Array(vec![text(host)])),
        ("me", Value::Int(0)),
        ("dir", text(dir.to_str().unwrap())),
    ]
}

fn varint(n: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint(&mut b, n);
    b
}

/// Call 8's open input: 1, the name, the empty object.
fn open_input(name: &str) -> Vec<u8> {
    let mut b = vec![1];
    put_varint(&mut b, name.len() as u64);
    b.extend_from_slice(name.as_bytes());
    b.extend_from_slice(&[8, 0]);
    b
}

/// SHAPES 10.3's items: each kind and body.
fn items(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let kind = bytes[at];
        let len = u32::from_le_bytes(bytes[at + 1..at + 5].try_into().unwrap()) as usize;
        out.push((kind, bytes[at + 5..at + 5 + len].to_vec()));
        at += 5 + len;
    }
    out
}

/// Call 4's rows: each kind and body.
fn rows(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut r = wire::Reader::new(bytes);
    let mut out = Vec::new();
    while !r.is_done() {
        let kind = r.u8().unwrap();
        let len = r.varint().unwrap();
        out.push((kind, r.take(len).unwrap().to_vec()));
    }
    out
}

#[test]
fn the_settings_are_one_object_of_four_keys_each_of_its_type() {
    let dir = PathBuf::from("/srv/d");
    let s = Settings::read(&settings(good(&dir, "127.0.0.1:1"))).unwrap();
    let want = Settings {
        project: "shop".into(),
        hosts: vec!["127.0.0.1:1".into()],
        me: 0,
        dir,
        rendezvous: None,
        tuning: Tuning::default(),
    };
    assert_eq!(s, want);
    // `rendezvous`, one `ip:port`, as spec/SURFACE.md 5.7 gives it.
    let mut f = good(&PathBuf::from("/srv/d"), "127.0.0.1:1");
    f.push(("rendezvous", text("127.0.0.1:3376")));
    let s = Settings::read(&settings(f)).unwrap();
    assert_eq!(s, Settings { rendezvous: Some("127.0.0.1:3376".parse().unwrap()), ..want.clone() });
    // The keys that tune it, each an int in its range, as spec/CONFIG.md gives them.
    let mut f = good(&PathBuf::from("/srv/d"), "127.0.0.1:1");
    f.push(("deliver.wait.ms", Value::Int(0)));
    f.push(("link.threads", Value::Int(4)));
    f.push(("spin.us", Value::Int(1000)));
    f.push(("write.grant", Value::Int(512)));
    let s = Settings::read(&settings(f)).unwrap();
    let tuning = Tuning { wait_ms: Some(0), link_threads: Some(4), spin_us: Some(1000), grant: Some(512) };
    assert_eq!(s, Settings { tuning, ..want });
    // Each sets its dial, and only its own; no spin is no wake's window either.
    let shell = io::server::Opts::new("shop".into(), vec!["h".into()], 0, PathBuf::from("/srv/d"));
    let mut o = io::server::Opts::new("shop".into(), vec!["h".into()], 0, PathBuf::from("/srv/d"));
    tuning.set(&mut o);
    assert_eq!(
        (o.links.wait_ns, o.links.threads, o.run.spin_ns, o.run.after_wake_ns, o.raft.grant),
        (0, 4, 1_000_000, shell.run.after_wake_ns, 512)
    );
    assert_eq!(o.raft, kernel::Dials { grant: 512, ..shell.raft }, "the grant alone of Raft's dials");
    Tuning { spin_us: Some(0), ..Tuning::default() }.set(&mut o);
    assert_eq!((o.run.spin_ns, o.run.after_wake_ns), (0, 0));
    let mut o = io::server::Opts::new("shop".into(), vec!["h".into()], 0, PathBuf::from("/srv/d"));
    Tuning::default().set(&mut o);
    assert_eq!((o.links, o.run, o.raft), (shell.links, shell.run, shell.raft));
    let mut bad: Vec<Vec<u8>> = Vec::new();
    let with = |k: &str, v: Value| {
        let mut f = good(&PathBuf::from("/srv/d"), "127.0.0.1:1");
        f.retain(|(n, _)| *n != k);
        f.push((Box::leak(k.to_string().into_boxed_str()), v));
        settings(f)
    };
    bad.push(with("me", Value::Int(1)));
    bad.push(with("me", Value::Int(-1)));
    bad.push(with("me", text("0")));
    bad.push(with("hosts", Value::Array(vec![])));
    bad.push(with("hosts", Value::Array(vec![Value::Int(1)])));
    bad.push(with("project", Value::Null));
    bad.push(with("dir", Value::Int(3)));
    bad.push(with("listen", text("x")));
    bad.push(with("rendezvous", text("localhost:3376")));
    bad.push(with("rendezvous", Value::Int(3376)));
    bad.push(with("deliver.wait.ms", Value::Int(1001)));
    bad.push(with("deliver.wait.ms", Value::Int(-1)));
    bad.push(with("deliver.wait.ms", text("5")));
    bad.push(with("link.threads", Value::Int(3)));
    bad.push(with("link.threads", Value::Int(0)));
    bad.push(with("spin.us", Value::Int(1001)));
    bad.push(with("write.grant", Value::Int(0)));
    bad.push(with("write.grant", Value::Int(513)));
    bad.push(with("write.grant", text("5")));
    let mut short = good(&PathBuf::from("/srv/d"), "h");
    short.pop();
    bad.push(settings(short));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Array(vec![]));
    bad.push(v);
    let mut trailing = settings(good(&PathBuf::from("/srv/d"), "h"));
    trailing.push(1);
    bad.push(trailing);
    for b in bad {
        let r = Settings::read(&b).unwrap_err();
        assert_eq!((r.name, r.code), ("config", 120), "{r}");
    }
}

/// One server, driven as the addon drives it: an open, takes in place
/// and into a buffer of the caller's own, call 4 until both groups lead, a
/// read, the refusals before an input, and a stop that frees the dir. As
/// the product starts it, on shared threads (spec/SHELL.md 2.15), then on
/// two shared ones, on a thread a group and on one kernel thread, one
/// server after the other, since a process has one take room.
#[test]
fn a_shell_opens_takes_reads_health_and_stops() {
    for threads in [None, Some(Threads::Shared(2)), Some(Threads::Group), Some(Threads::One)] {
        drive(threads);
    }
}

/// A server on `threads`, or as the product starts one.
fn drive(threads: Option<Threads>) {
    let start = |s: Settings, wake| match threads {
        Some(t) => Shell::start_on(s, wake, t),
        None => Shell::start(s, wake),
    };
    let dir = scratch("one");
    let host = port();
    let wakes = Arc::new(AtomicU64::new(0));
    let w = Arc::clone(&wakes);
    // As the product starts it, with the box's `rendezvous` too, which it
    // hosts (spec/SURFACE.md 5.7).
    let mut f = good(&dir, &host);
    let rendezvous = port();
    if threads.is_none() {
        f.push(("rendezvous", text(&rendezvous)));
    }
    let s = Settings::read(&settings(f)).unwrap();
    let wake = Box::new(move || {
        w.fetch_add(1, Ordering::Relaxed);
    });
    let mut shell = start(s.clone(), wake).unwrap();
    let (ptr, len) = shell.take_room();
    assert_eq!(len, TAKE_ROOM);
    assert_eq!(shell.step(14, &open_input("orders"), Buf::None), Ok(1));
    // Takes in place until kind 10 comes.
    // No call is under way once it has answered (`hub::inside`): the
    // binary's panic hook aborts at any other panic of this thread.
    assert!(!io::hub::inside(), "inside the hub after an open");
    let end = Instant::now() + Duration::from_secs(20);
    let mut opened = false;
    while !opened {
        assert!(Instant::now() < end, "no kind 10 in 20 s");
        let n = shell.step(11, &varint(TAKE_ROOM as u64), Buf::Room).unwrap();
        opened = items(shell.taken(n)).iter().any(|i| i.0 == 10);
        if !opened {
            thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(shell.take_room(), (ptr, len), "the take room stays where it is");
    if threads.is_none() {
        assert!(hosts_the_directory(&rendezvous), "the server given a rendezvous hosts no directory there");
    }
    assert!(!io::hub::inside(), "inside the hub after a take");
    // Call 4 until both of `orders`' groups lead on this one voter.
    let mut buf = vec![0u8; 4096];
    loop {
        assert!(Instant::now() < end, "no leader in 20 s");
        let n = shell.step(16, &varint(4096), Buf::Own(&mut buf)).unwrap();
        let r = rows(&buf[..usize::try_from(n).unwrap()]);
        assert_eq!(r[0].0, 3, "the journal row first");
        let groups: Vec<&Vec<u8>> = r.iter().filter(|x| x.0 == 1).map(|x| &x.1).collect();
        assert_eq!(groups.len(), 2, "a row for each copy of `orders`");
        if groups.iter().all(|g| g[18] == 1) {
            // Its role, its term, then the leader it knows: itself, place 0, plus 1.
            assert!(groups.iter().all(|g| g[19] >= 1 && g[20] == 1));
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    // A call into a smaller buffer after one into a larger asks only that
    // buffer's size, so Node fills only what the caller can hold (plant B:
    // the ask dropped).
    let mut big = vec![0u8; 64 * 1024];
    let n = usize::try_from(shell.step(16, &varint(64 * 1024), Buf::Own(&mut big)).unwrap()).unwrap();
    let all = rows(&big[..n]);
    assert!(n > 8 && all.len() == 3, "the journal row and both groups' rows: {n} bytes, {all:?}");
    let mut small = [0xeeu8; 8];
    let m = usize::try_from(shell.step(16, &varint(8), Buf::Own(&mut small)).unwrap()).unwrap();
    assert!(m <= 8, "{m} bytes filled in a buffer of 8");
    // The journal's own mark may have moved between the two calls.
    let few = rows(&small[..m]);
    assert!(few.len() == 1 && few[0].0 == all[0].0, "only the journal row fits in 8 bytes: {few:?}");
    // A take into a buffer of the caller's own, copied out.
    let mut own = vec![0u8; 512];
    let n = shell.step(11, &varint(512), Buf::Own(&mut own)).unwrap();
    assert!(n <= 512);
    // Call 6's form 4, a count: none yet.
    let mut read = [0xeeu8; 64];
    let mut q = varint(1);
    q.extend(varint(64));
    q.push(4);
    assert_eq!(shell.step(13, &q, Buf::Own(&mut read)), Ok(1));
    assert_eq!(read[0], 0, "no row");
    assert_eq!(read[1], 0xee, "nothing past the bytes filled");
    // Refused before they are inputs.
    let refused = |r: Result<u64, Refusal>| assert!(r.is_err(), "{r:?}");
    refused(shell.step(15, &varint(64), Buf::Own(&mut [0u8; 64])));
    refused(shell.step(3, &[0; 16], Buf::None));
    refused(shell.step(11, &varint(64), Buf::None));
    refused(shell.step(11, &varint(64), Buf::Own(&mut [0u8; 65])));
    refused(shell.step(16, &varint(TAKE_ROOM as u64), Buf::Room));
    refused(shell.step(14, &open_input("x\u{0}"), Buf::Own(&mut [0u8; 1])));
    let mut after = varint(1);
    after.push(0);
    refused(shell.step(22, &after, Buf::None));
    assert!(wakes.load(Ordering::Relaxed) > 0, "a kernel thread called the wake");
    // One server for a Node process: a second shell beside it is refused
    // before its server starts, on any dir.
    let beside = scratch("beside");
    let other = Settings::read(&settings(good(&beside, &port()))).unwrap();
    let e = Shell::start(other, Box::new(|| {})).unwrap_err();
    assert!(e.to_string().contains("holds the take room"), "{e}");
    let _ = fs::remove_dir_all(beside.parent().unwrap());
    // No line of the stopped server is woken again: every thread that
    // could is joined.
    assert!(shell.stop(), "the lock released its own record");
    assert_eq!(Arc::strong_count(&wakes), 1, "nothing holds the wake after the stop");
    // What each kernel thread's node file in `runs/<time>/` says it ran.
    let folders = fs::read_dir(dir.join("runs")).unwrap().map(|f| f.unwrap().path());
    let ran: Vec<String> = folders
        .flat_map(|d| fs::read_dir(d).unwrap().map(|f| f.unwrap().path()))
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("node-"))
        .map(|p| fs::read_to_string(p).unwrap().lines().next().unwrap_or_default().to_string())
        .collect();
    let word = format!(" threads={}", threads.map_or("shared", Threads::word));
    let kernels = if threads == Some(Threads::One) { 1 } else { 3 };
    assert!(ran.len() == kernels && ran.iter().all(|r| r.contains(&word)), "{kernels} files with{word}: {ran:?}");
    // The dir is free again: a second life starts on it, and takes into the
    // process's one take room, where the first life's was: a restart makes
    // no second room.
    let mut again = start(s, Box::new(|| {})).unwrap();
    assert_eq!(again.first_chain(), 1, "a server start's own lines begin at chain 1");
    assert_eq!(again.take_room(), (ptr, len), "the second life's take room is the first's");
    assert_eq!(io::line::take_room_place(), Some((ptr.addr(), len)));
    // A name new here opens as soon as its id is found, and not when the
    // front next looks, which while it is idle is up to 200 ms later.
    let mut took: Vec<Duration> = (1..10)
        .map(|number| {
            thread::sleep(Duration::from_millis(20));
            let at = Instant::now();
            assert_eq!(again.step(14, &open_input(&format!("new{number}")), Buf::None), Ok(number));
            loop {
                let n = again.step(11, &varint(TAKE_ROOM as u64), Buf::Room).unwrap();
                if items(again.taken(n)).iter().any(|i| i.0 == 10 && i.1.starts_with(&varint(number))) {
                    break at.elapsed();
                }
                assert!(at.elapsed() < Duration::from_secs(20), "no kind 10 in 20 s");
                thread::sleep(Duration::from_millis(1));
            }
        })
        .collect();
    took.sort();
    assert!(took[4] < Duration::from_millis(40), "{threads:?}: opens of a new name took {took:?}");
    assert!(again.stop());
    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

/// A test build's dials (spec/SHELL.md 5.5, "The dials"):
/// `FERO_PINS_DIALS` read as `bare` reads its own, refused as `bare`
/// refuses it, and unset, no dial at all.
#[cfg(feature = "pins")]
#[test]
fn the_pins_dials_read_as_bare_s_and_unset_are_none() {
    use io::dials::Dials;
    let read = |v: Option<&str>| {
        let v = v.map(str::to_string);
        Pins::read_from(&move |name| if name == "FERO_PINS_DIALS" { v.clone() } else { None })
    };
    assert_eq!(read(None).unwrap().dials, None, "no switch, no dial");
    assert_eq!(read(None).unwrap(), Pins::default());
    let spun = Dials { spin_ns: 0, wake_ns: 0, ..Dials::shell() };
    assert_eq!(read(Some("spin=0,wake=0")).unwrap().dials, Some(spun));
    for bad in ["spin=x", "tick=5", "threads=3", "spin=1,spin=1", ""] {
        let e = read(Some(bad)).expect_err(bad);
        assert_eq!(e.code, 120, "{bad}: config");
    }
}

/// A test build's switches (spec/SHELL.md 5.5, "The rows on the addon"):
/// all off in a build without the feature `pins`; and the report's lines,
/// as `bare` says them, which the pins' runner reads.
#[test]
fn the_pins_switches_are_off_without_their_feature_and_the_report_reads() {
    #[cfg(not(feature = "pins"))]
    assert_eq!(Pins::read().unwrap(), Pins::default(), "no switch without the feature");
    // Two kernel threads, each count summed, each step in one table.
    let view = |thread: u64, steps: Option<StepTimes>| View {
        thread,
        group: "all".into(),
        stats: Arc::new(Stats::default()),
        meter: None,
        steps: steps.map(Arc::new),
    };
    let fill = |s: &Stats, n: [u64; 4]| {
        s.wakes.store(n[0], Ordering::Release);
        s.steps.store(n[1], Ordering::Release);
        s.flow[0].store(n[2], Ordering::Release);
        s.flow[1].store(n[3], Ordering::Release);
    };
    let (t, u) = (StepTimes::default(), StepTimes::default());
    let (tick, line) = (steps::ALL[5], steps::ALL[6]);
    assert_eq!((steps::NAMES[5], steps::NAMES[6]), ("tick", "line"));
    t.add(tick, 1_200);
    u.add(line, 30_000);
    let views = [view(0, Some(t)), view(1, Some(u))];
    fill(&views[0].stats, [2, 4, 5, 1]);
    fill(&views[1].stats, [1, 5, 0, 3]);
    let lines = Pins::report(&views, 7, true);
    for want in [
        "steps tick 1 1500 1500 1500",
        "steps line 1 30500 30500 30500",
        "steps all 2 1500 30500 30500",
        "step-buckets 2:1 60:1",
        "wakes 3 steps 9",
        "flow 5 4 0",
        "stopped true blocks 0 pauses 0/0/0/0 tape-lost 7",
    ] {
        assert!(lines.iter().any(|l| l == want), "{want} in {lines:?}");
    }
    assert_eq!(lines.last().map(String::as_str), Some("stopped true blocks 0 pauses 0/0/0/0 tape-lost 7"));
    let untimed = Pins::report(&[view(0, None)], 0, false);
    assert!(untimed.iter().all(|l| !l.starts_with("step")), "no step lines when steps were not timed");
}
