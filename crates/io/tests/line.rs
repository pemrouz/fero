//! The addon's safe half (spec/SHELL.md 2.8, "As built at H8"): the
//! settings read strictly, and one real server driven through `step` as
//! the addon drives it, each call's input in SHAPES 10.1's bytes, under
//! `group` (2.15, as built at HT5, pick 6).
//!
//! - (19) `the_wake_is_released_after_every_kernel_thread`: group 0's
//!   thread held through the stop by the test's gap, a call waiting on its
//!   inbox; let go during the stop, it steps the call and wakes the main
//!   thread; the wake's release comes after that, never before.
//! - (10) and (12), through the addon's line: `orders` opened again in a
//!   second life is told in one kind 10 with both groups' rows and no
//!   kind 2 before it; a listen's notices of both groups, taken through a
//!   small buffer, come once each.
//!
//! One process holds one take room, so the tests that start a shell take
//! turns.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use io::kthread::Stats;
use io::line::{Buf, Pins, Refusal, Settings, Shell, TAKE_ROOM};
use io::split::{self, StepTimes};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{begin, end_message, seal, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::num::put_varint;
use wire::tape::{kind, put_body, Event};
use wire::value::{put_value, Value};

/// One shell at a time in this process: it holds the take room.
fn one_shell() -> MutexGuard<'static, ()> {
    static SHELLS: Mutex<()> = Mutex::new(());
    SHELLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// No release to see.
fn no_let_go() -> Box<dyn FnOnce() + Send> {
    Box::new(|| {})
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("io-line-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn port() -> String {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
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
    assert_eq!(s, Settings { project: "shop".into(), hosts: vec!["127.0.0.1:1".into()], me: 0, dir });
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
/// read, the refusals before an input, and a stop that frees the dir.
#[test]
fn a_shell_opens_takes_reads_health_and_stops() {
    let _one = one_shell();
    let dir = scratch("one");
    let host = port();
    let wakes = Arc::new(AtomicU64::new(0));
    let w = Arc::clone(&wakes);
    let s = Settings::read(&settings(good(&dir, &host))).unwrap();
    let mut shell = Shell::start(
        s.clone(),
        Box::new(move || {
            w.fetch_add(1, Ordering::Relaxed);
        }),
        no_let_go(),
    )
    .unwrap();
    assert!(shell.server().grouped(), "the addon runs a kernel thread a group");
    let (ptr, len) = shell.take_room();
    assert_eq!(len, TAKE_ROOM);
    assert_eq!(shell.step(14, &open_input("orders"), Buf::None), Ok(1));
    // Takes in place until kind 10 comes.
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
    // The read room grows to the largest size asked, and a later call into
    // a smaller buffer asks only that buffer's size, so Node fills only
    // what the caller can hold (H8's review, plant B: the ask dropped).
    let mut big = vec![0u8; 64 * 1024];
    let n = usize::try_from(shell.step(16, &varint(64 * 1024), Buf::Own(&mut big)).unwrap()).unwrap();
    let all = rows(&big[..n]);
    assert!(n > 8 && all.len() == 3, "the journal row and both groups' rows: {n} bytes, {all:?}");
    let mut small = [0xeeu8; 8];
    let m = usize::try_from(shell.step(16, &varint(8), Buf::Own(&mut small)).unwrap()).unwrap();
    assert!(m <= 8, "{m} bytes filled in a buffer of 8");
    assert_eq!(rows(&small[..m]), all[..1], "only the journal row fits in 8 bytes");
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
    assert!(wakes.load(Ordering::Relaxed) > 0, "the kernel thread called the wake");
    // One server for a Node process: a second shell beside it is refused
    // before its server starts, on any dir.
    let beside = scratch("beside");
    let other = Settings::read(&settings(good(&beside, &port()))).unwrap();
    let e = Shell::start(other, Box::new(|| {}), no_let_go()).unwrap_err();
    assert!(e.to_string().contains("holds the take room"), "{e}");
    let _ = fs::remove_dir_all(&beside);
    assert!(shell.stop(), "the lock released its own record");
    // The dir is free again: a second life starts on it, and takes into the
    // process's one take room, where the first life's was (pick 4; H8's
    // review, fix 2): a restart makes no second room.
    let mut again = Shell::start(s, Box::new(|| {}), no_let_go()).unwrap();
    assert!(again.first_chain() > 1, "boot read the first life's rows");
    assert_eq!(again.take_room(), (ptr, len), "the second life's take room is the first's");
    assert_eq!(io::line::take_room_place(), Some((ptr.addr(), len)));
    assert!(again.stop());
    let _ = fs::remove_dir_all(&dir);
}

/// A test build's switches (spec/SHELL.md 5.5, "The rows on the addon"):
/// all off in a build without the feature `pins`; and the report's lines,
/// as `bare` says them, which the pins' runner reads.
#[test]
fn the_pins_switches_are_off_without_their_feature_and_the_report_reads() {
    #[cfg(not(feature = "pins"))]
    assert_eq!(Pins::read(), Ok(Pins::default()), "no switch without the feature");
    let stats = Stats::default();
    stats.wakes.store(3, Ordering::Release);
    stats.steps.store(9, Ordering::Release);
    stats.flow[0].store(5, Ordering::Release);
    stats.flow[1].store(4, Ordering::Release);
    let t = StepTimes::default();
    let (tick, line) = (split::ALL[5], split::ALL[6]);
    assert_eq!((split::NAMES[5], split::NAMES[6]), ("tick", "line"));
    t.add(tick, 1_200);
    t.add(line, 30_000);
    // Summed over the kernel threads: a group thread's counts add in.
    let other = Stats::default();
    other.flow[1].store(1, Ordering::Release);
    let stats = [Arc::new(stats), Arc::new(other)];
    let lines = Pins::report(&stats, Some(&t), 7, true);
    for want in [
        "steps tick 1 1500 1500 1500",
        "steps line 1 30500 30500 30500",
        "steps all 2 1500 30500 30500",
        "step-buckets 2:1 60:1",
        "wakes 3 steps 9",
        "flow 5 5 0",
        "stopped true blocks 0 pauses 0/0/0/0 tape-lost 7",
    ] {
        assert!(lines.iter().any(|l| l == want), "{want} in {lines:?}");
    }
    assert_eq!(lines.last().map(String::as_str), Some("stopped true blocks 0 pauses 0/0/0/0 tape-lost 7"));
    let untimed = Pins::report(&stats, None, 0, false);
    assert!(untimed.iter().all(|l| !l.starts_with("step")), "no step lines when steps were not timed");
}

fn hello() -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    let h = Hello {
        project: "shop",
        version: VERSION,
        lowest: VERSION,
        role: Role::Client,
        member: [0; 16],
        nonce: [6; 16],
    };
    put_hello(&mut f, &h).unwrap();
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

fn sealed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(messages);
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// The codes of the next `n` answers the client reads, in 20 s.
fn answers(c: &mut TcpStream, n: usize) -> Vec<u8> {
    use std::io::Read;
    c.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let (mut inb, mut out, mut buf) = (Vec::new(), Vec::new(), [0u8; 65536]);
    while out.len() < n && Instant::now() < end {
        if let Ok(got) = c.read(&mut buf) {
            inb.extend_from_slice(&buf[..got]);
        }
        while inb.len() >= 12 {
            let len = usize::try_from(u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]])).unwrap();
            if inb.len() < 12 + len {
                break;
            }
            let f: Vec<u8> = inb.drain(..12 + len).collect();
            for m in wire::frame::read(&f, wire::frame::CAP).unwrap().messages() {
                if m.verb == wire::frame::ANSWER {
                    out.push(wire::answer::answer(m.flags, m.body, &mut wire::Keys::new()).unwrap().code);
                }
            }
        }
    }
    out
}

/// A partition of `orders` whose slot is in group `g`.
fn part(g: u16) -> String {
    (0..).map(|i| format!("p{i}")).find(|p| u16::from(wire::slot::slot_of(p.as_bytes(), 4095) >= 2048) == g).unwrap()
}

fn head(ask: u64, kind: AskKind, stream: u64, number: u64, path: &[u8], count: u64) -> AskHead<'_> {
    AskHead {
        ask,
        kind,
        resource: kernel::resource_id("shop", "orders"),
        check: None,
        stream,
        number,
        floor: number.min(1),
        copy: 0,
        call_id: ask,
        time_left: 5_000,
        before: number.saturating_sub(1),
        stage: 0,
        path,
        count,
    }
}

/// A write of `[<group g's partition>, r<ask>]`, number 1 of stream
/// `100 + ask`.
fn write_message(m: &mut Vec<u8>, ask: u64, g: u16) {
    let at = begin_ask(m, &head(ask, AskKind::Write, 100 + ask, 1, NO_PATH, 1));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(1));
    let (p, r) = (part(g), format!("r{ask}"));
    put_ask_write(m, Type::Update, &[Step::Text(&p), Step::Text(&r)], &[], None, Some(&v), Guard::None);
    end_message(m, at, 0).unwrap();
}

/// A call of method `m` on `[<group g's partition>, r]`.
fn call_message(m: &mut Vec<u8>, ask: u64, g: u16) {
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&part(g)), Step::Text("r")], &[]);
    let at = begin_ask(m, &head(ask, AskKind::Call, 200 + u64::from(g), 1, &path, 0));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(m, "m", &v);
    end_message(m, at, 0).unwrap();
}

/// A shell under `group` on `dir`, `orders` opened and taken until its
/// kind 10, then call 4 until both groups lead: every item taken.
fn led(shell: &mut Shell) -> Vec<(u8, Vec<u8>)> {
    assert_eq!(shell.step(kind::OPEN, &open_input("orders"), Buf::None), Ok(1));
    let end = Instant::now() + Duration::from_secs(20);
    let mut taken = Vec::new();
    let mut buf = vec![0u8; 4096];
    loop {
        assert!(Instant::now() < end, "no leader in 20 s");
        let n = shell.step(kind::TAKE, &varint(4096), Buf::Own(&mut buf)).unwrap();
        taken.extend(items(&buf[..usize::try_from(n).unwrap()]));
        let n = shell.step(kind::HEALTH, &varint(4096), Buf::Own(&mut buf)).unwrap();
        let r = rows(&buf[..usize::try_from(n).unwrap()]);
        let leads = r.iter().filter(|x| x.0 == 1 && x.1[18] == 1).count();
        if leads == 2 && taken.iter().any(|i| i.0 == 10) {
            return taken;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Row 19 (spec/SHELL.md 2.15, as built at HT5, pick 6): the wake is let
/// go only once every kernel thread has ended. Group 0's thread is held
/// through the stop by the test's gap, a call waiting on its inbox; let go
/// 300 ms into the stop, it steps the call, whose kind 2 wakes the main
/// thread. Red with the release before the server's stop: that wake comes
/// after it.
#[test]
fn the_wake_is_released_after_every_kernel_thread() {
    let _one = one_shell();
    let dir = scratch("wake");
    let host = port();
    let (wakes, late, released) =
        (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let (w, l, r) = (Arc::clone(&wakes), Arc::clone(&late), Arc::clone(&released));
    let wake = Box::new(move || {
        if r.load(Ordering::SeqCst) {
            l.fetch_add(1, Ordering::SeqCst);
        }
        w.fetch_add(1, Ordering::SeqCst);
    });
    let gone = Arc::clone(&released);
    let let_go = Box::new(move || gone.store(true, Ordering::SeqCst));
    let s = Settings::read(&settings(good(&dir, &host))).unwrap();
    let mut shell = Shell::start(s, wake, let_go).unwrap();
    let _ = led(&mut shell);
    let views = shell.server().views();
    assert_eq!(views.len(), 3, "the front and a thread a group");
    let held = Arc::clone(&views[1].stats);
    held.gap.store(3, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while held.gap.load(Ordering::Acquire) != 4 {
        assert!(Instant::now() < end, "group 0's thread never held");
        thread::sleep(Duration::from_millis(1));
    }
    let mut c = TcpStream::connect(&host).unwrap();
    c.write_all(&hello()).unwrap();
    let mut m = Vec::new();
    call_message(&mut m, 1, 0);
    c.write_all(&sealed(&m)).unwrap();
    thread::sleep(Duration::from_millis(200));
    // Takes, so the hook may wake the main thread again.
    let mut buf = vec![0u8; 4096];
    for _ in 0..3 {
        let _ = shell.step(kind::TAKE, &varint(4096), Buf::Own(&mut buf)).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    let before = wakes.load(Ordering::SeqCst);
    let h = Arc::clone(&held);
    let go = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        h.gap.store(0, Ordering::Release);
    });
    assert!(shell.stop(), "the lock released its own record");
    go.join().unwrap();
    assert!(released.load(Ordering::SeqCst), "the wake was let go");
    assert!(wakes.load(Ordering::SeqCst) > before, "no wake during the stop: the row sees nothing");
    assert_eq!(late.load(Ordering::SeqCst), 0, "a kernel thread woke the main thread after the wake's release");
    drop(c);
    let _ = fs::remove_dir_all(&dir);
}

/// Rows 10 and 12 through the addon's line: a write in each group in a
/// first life; in the second, `orders`' open is told in one kind 10 that
/// counts both groups' rows, with no kind 2 before it; then, listening,
/// two writes more, one a group, whose notices, waiting for one take into
/// a buffer of 40 bytes that holds one of them, come once each, both
/// groups'. Red with group 1's half of the count left out, with one
/// thread's gathered items dropped, and with a take that drops what did
/// not fit its room.
#[test]
fn the_addon_s_line_tells_an_open_once_and_a_take_loses_nothing() {
    let _one = one_shell();
    let dir = scratch("rows");
    let host = port();
    let s = Settings::read(&settings(good(&dir, &host))).unwrap();
    let mut shell = Shell::start(s.clone(), Box::new(|| {}), no_let_go()).unwrap();
    let _ = led(&mut shell);
    let mut c = TcpStream::connect(&host).unwrap();
    c.write_all(&hello()).unwrap();
    let mut m = Vec::new();
    write_message(&mut m, 1, 0);
    write_message(&mut m, 2, 1);
    c.write_all(&sealed(&m)).unwrap();
    assert_eq!(answers(&mut c, 2), [0, 0], "both writes done");
    // Both rows are in once call 6's count, form 4, says 2: the count of
    // both groups' rows as of the last take.
    let end = Instant::now() + Duration::from_secs(20);
    let count = |shell: &mut Shell| {
        let mut read = [0u8; 64];
        let mut q = varint(1);
        q.extend(varint(64));
        q.push(4);
        let n = shell.step(kind::READ, &q, Buf::Own(&mut read)).unwrap();
        wire::Reader::new(&read[..usize::try_from(n).unwrap()]).varint().unwrap()
    };
    // The count is as of the last take.
    let mut buf = vec![0u8; 4096];
    while count(&mut shell) < 2 {
        assert!(Instant::now() < end, "the two rows never counted");
        let _ = shell.step(kind::TAKE, &varint(4096), Buf::Own(&mut buf)).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    drop(c);
    assert!(shell.stop());
    let mut shell = Shell::start(s, Box::new(|| {}), no_let_go()).unwrap();
    let taken = led(&mut shell);
    let tens: Vec<usize> = taken.iter().enumerate().filter(|(_, i)| i.0 == 10).map(|(n, _)| n).collect();
    assert_eq!(tens.len(), 1, "one kind 10 for the open: {taken:?}");
    assert!(taken[..tens[0]].iter().all(|i| i.0 != 2), "a kind 2 before the kind 10");
    let body = &taken[tens[0]].1;
    assert_eq!(body.last(), Some(&2), "the kind 10 counts both groups' rows: {body:?}");
    // Row 12: whole rows listened to, then a write a group.
    let mut input = Vec::new();
    put_body(&mut input, &Event::Listen { resource: 1, on: true, fields: &[0] });
    assert_eq!(shell.step(kind::LISTEN, &input, Buf::None), Ok(0));
    let mut c = TcpStream::connect(&host).unwrap();
    c.write_all(&hello()).unwrap();
    let mut m = Vec::new();
    write_message(&mut m, 3, 0);
    write_message(&mut m, 4, 1);
    c.write_all(&sealed(&m)).unwrap();
    assert_eq!(answers(&mut c, 2), [0, 0], "both writes done");
    // Both groups' notices wait for one take, into a room that holds one
    // group's item and kind 13 but not both items (each 25 bytes here):
    // the other is the next take's, not lost.
    thread::sleep(Duration::from_millis(200));
    // Each group's notices (kind 7, or kind 8 for rows to read again),
    // by the group their body names after the resource id.
    let mut told = Vec::new();
    let mut small = [0u8; 40];
    while count(&mut shell) < 4 || told.len() < 2 {
        assert!(Instant::now() < end + Duration::from_secs(20), "the notices never came: {told:?}");
        let n = shell.step(kind::TAKE, &varint(40), Buf::Own(&mut small)).unwrap();
        for i in items(&small[..usize::try_from(n).unwrap()]) {
            if matches!(i.0, 7 | 8) {
                told.push(u16::from_le_bytes([i.1[16], i.1[17]]));
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    told.sort_unstable();
    assert_eq!(told, [0, 1], "one item of notices a group, none lost or twice");
    drop(c);
    assert!(shell.stop());
    let _ = fs::remove_dir_all(&dir);
}
