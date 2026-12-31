//! One server's threads put together, in this process (spec/SHELL.md 2.2):
//! a cluster of one on loopback and the real disk.
//!
//! The test thread is the stand-in main thread: it opens `orders` and,
//! after each wake, takes until a take ends without kind 13
//! (`Server::turn`); it waits for a wake 5 ms at a time, never turning
//! without one (2.2). `load` writes over a real socket; a raw client makes
//! one call on a path, which the turn answers with a hand-in. Then the
//! server stops cleanly, a second life boots the dir, and its open
//! restores what the first life applied, through the reader's thread.
//! The counted blocks (5.5) are read in both lives (`few_blocks`). Each life's
//! clean stop leaves its tape whole, its last event a digest of every
//! input, and `node-<k>`, what its Node was made with (2.9).

mod common;

use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{slow_flush, Disk, RealDisk};
use ::io::kthread::{Call, Loop};
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Made;
use ::io::timing::AskTimes;
use ::io::{journal, links};
use common::client::{answer_to, call_in, hello_msg, sealed};
use common::fault::{FaultDisk, Op, World};
use common::server::{self, leads, led, led_within, load_while_turning, open, ports, turn_until, Halts};
use common::{tape_files, who, Scratch};
use kernel::found::{Dir, Held};
use wire::answer::DONE;

const PROJECT: &str = "shop";
const NAME: &str = "orders";

/// Server `me` of `hosts` on `dir`, with small journal files, its groups
/// on one kernel thread.
fn opts(dir: &Scratch, hosts: &[String], me: usize, halts: &Halts) -> Opts {
    Opts {
        journal: journal::Dials { segment: 16 << 20, margin: 6 << 20, ..journal::Dials::SHELL },
        threads: ::io::tape::Threads::One,
        ..server::opts(dir, hosts, me, halts)
    }
}

/// Its blocks (spec/SHELL.md 2.1): one at most. A send counts one when its
/// wake comes 10 ms late, and a machine with more threads ready than cores
/// can hold a sender that long between the two. A fault in the loop counts
/// one again at each such send; the pin of 0 is the bench's (5.5).
fn few_blocks(s: &Server) {
    let blocks = s.stats().blocks.load(Ordering::Acquire);
    assert!(blocks <= 1, "{blocks} blocks counted");
}

/// What a stopped start left in `runs`: its tape files' events joined,
/// checked whole and behind headers that name the start; its `node-0`.
fn tape_of(runs: &std::path::Path, word: u64, member: [u8; 16]) -> (Vec<u8>, Made) {
    let files = tape_files(runs);
    assert!(!files.is_empty(), "no tape file in {}", runs.display());
    let mut events = Vec::new();
    for (n, bytes) in &files {
        let read = wire::tape::read(bytes).unwrap();
        assert_eq!((read.header.epoch, read.header.member), (word, member), "tape-0-{n}'s header");
        assert_eq!(read.torn, 0, "a clean stop leaves no torn event");
        assert_eq!(*n, ::io::tape::events_in(&events), "a file named by its first event");
        events.extend_from_slice(read.events);
    }
    let made = Made::read(&RealDisk, runs, 0).unwrap();
    (events, made)
}

/// The tape's events, as (kind, inputs) for a digest and (kind, 0) for the
/// rest.
fn kinds(events: &[u8]) -> Vec<(u8, u64)> {
    let mut r = wire::Reader::new(events);
    let mut out = Vec::new();
    while !r.is_done() {
        match r.tape_event().unwrap() {
            wire::tape::Event::Digest { inputs, .. } => out.push((wire::tape::kind::DIGEST, inputs)),
            e => out.push((wire::tape::Event::kind(&e), 0)),
        }
    }
    out
}

/// A clean stop's tape: whole, and its last event a digest of every input.
fn clean_tape_at(runs: &std::path::Path, word: u64, member: [u8; 16], first: u64, hosts: &[String]) -> Made {
    let (events, made) = tape_of(runs, word, member);
    let kinds = kinds(&events);
    // A seal held is no input (kind 27, spec/SHELL.md 2.2).
    let inputs = kinds.iter().filter(|(k, _)| *k != wire::tape::kind::DIGEST && *k != wire::tape::kind::HELD).count();
    assert!(inputs > 0, "the tape holds no input");
    assert_eq!(kinds.last(), Some(&(wire::tape::kind::DIGEST, u64::try_from(inputs).unwrap())), "the last digest");
    assert_eq!((made.me, made.hosts.as_slice(), made.raft.first_chain), (0, hosts, first));
    assert_eq!((made.project.as_str(), made.every), (PROJECT, ::io::server::DIGEST_EVERY));
    assert!(made.raft.ping_idle);
    made
}

/// Each file and folder below `dir` that anyone but its owner may open.
fn open_to_others(dir: &std::path::Path) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        // A file the server took away since the listing is nobody's.
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.permissions().mode() & 0o077 != 0 {
            out.push(format!("{} {:o}", path.display(), meta.permissions().mode() & 0o777));
        }
        if meta.is_dir() {
            out.extend(open_to_others(&path));
        }
    }
    out
}

/// A raw client's call of a row in group 0, ask 1, in `stream`: its
/// `HELLO` and the `ASK`, in one frame.
fn call_frame(stream: u64) -> Vec<u8> {
    let mut m = hello_msg();
    call_in(&mut m, 1, (stream, 1), 0);
    sealed(&m)
}

/// A raw client's check of `orders` before the server has opened it: the
/// code that answers it, the server turning until it comes.
fn early_check(s: &Server, at: &str) -> Option<u8> {
    let mut m = hello_msg();
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[wire::change::Step::Text("p0"), wire::change::Step::Text("r")], &[]);
    let mut h = common::client::head(1, wire::ask::AskKind::Call, 78, 1, &path, 0);
    h.check = Some(wire::ask::Check { name: NAME, version: wire::frame::VERSION, incarnation: 0 });
    common::client::call_under(&mut m, &h);
    let mut c = TcpStream::connect(at).unwrap();
    c.write_all(&sealed(&m)).unwrap();
    let got = Arc::new(Mutex::new(None));
    let g = Arc::clone(&got);
    let reader = thread::spawn(move || *g.lock().unwrap() = Some(answer_to(&mut c, 1)));
    assert!(turn_until(s, 10_000, |_| got.lock().unwrap().is_some()), "the check is answered");
    reader.join().unwrap();
    let code = got.lock().unwrap().take().flatten();
    code
}

/// The room (2.8): one room goes through a turn's takes, more takes and a
/// read, its address and length the same each time, and each answer runs
/// from its first byte: a take's whole items, a count's one number.
#[test]
fn one_room_goes_through_takes_and_a_read() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let resource = open(&s, NAME);
    let mut room = Room::new(64 << 10);
    let (at, len) = (room.addr(), room.len());
    let same = |r: &Room| (r.addr(), r.len()) == (at, len);
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(100, &sp, true));
    let end = Instant::now() + Duration::from_secs(20);
    let mut items = 0;
    while !(leads(&s) && writer.is_finished()) && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            items += s.turn(&mut room).items;
            assert!(same(&room), "a turn's takes keep the room");
        }
    }
    writer.join().unwrap().unwrap();
    assert!(items > 0, "the turns took items");
    for _ in 0..3 {
        let a = s.call(Call::Take(room));
        room = a.room.expect("a take gives its room back");
        assert!(same(&room), "a take keeps the room");
        let b = room.filled(a.line);
        // Panics on an item cut short, so the items run whole from the room's first byte.
        server::items(b);
    }
    let a = s.call(Call::Read { resource, form: 4, operands: Vec::new(), room });
    room = a.room.expect("a read gives its room back");
    assert!(same(&room), "a read keeps the room");
    let mut r = wire::Reader::new(room.filled(a.line));
    let count = r.varint().expect("a count from the room's first byte");
    assert!(r.is_done() && count > 0, "the count is the answer's one number: {count}");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

#[test]
fn a_server_of_one_answers_writes_and_a_call_then_boots_again() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let number = open(&s, NAME);
    assert!(number > 0, "the open's number");
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");

    // `load`: 200 writes, 8 in flight.
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let done = load_while_turning(&[&s], o, 200, 20_000).unwrap();
    let mut numbers: Vec<u64> = done.iter().map(|d| d.0).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=200).collect::<Vec<_>>(), "each write answered once");
    assert!(done.iter().all(|d| !d.1), "none skipped: one server, no resend");

    // A call on a path: the turn hands in its end and one write.
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.write_all(&call_frame(77)).unwrap();
    let got = Arc::new(Mutex::new(None));
    let g = Arc::clone(&got);
    let reader = thread::spawn(move || {
        let code = answer_to(&mut c, 1);
        *g.lock().unwrap() = Some(code);
    });
    let answered = turn_until(&s, 10_000, |_| got.lock().unwrap().is_some());
    reader.join().unwrap();
    assert!(answered, "the call is answered");
    assert_eq!(*got.lock().unwrap(), Some(Some(DONE)), "the call ends done");

    // Writes taken in one step share a batch, so entries are fewer.
    let applied_all = |s: &Server| {
        let st = s.stats();
        st.applied[0].load(Ordering::Acquire) == st.commit[0].load(Ordering::Acquire)
    };
    assert!(turn_until(&s, 1_000, applied_all), "group 0 applies to its commit");
    let st = s.stats();
    let applied = st.applied[0].load(Ordering::Acquire);
    assert!(applied > 2, "group 0 applied the writes and the call's: {applied}");
    few_blocks(&s);
    assert!(st.parks.load(Ordering::Acquire) > 0, "the loop parked");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let (runs, word, member, first) = (s.runs().to_path_buf(), s.word(), s.member(), s.first_chain());
    assert!(s.stop(), "the clean stop releases its own record");
    let made = clean_tape_at(&runs, word, member, first, &hosts);

    // A second life: its own lines begin at chain 1, and the open's take
    // restores the copies from the first life's (spec/DISK.md 2.3).
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    assert_eq!(s.first_chain(), 1, "a server start's own chain numbers begin at 1");
    // Its front is made with the id the first life kept in the table's
    // `start`, so a check of the name before its open is answered `retry`
    // (spec/DISK.md 2.9, spec/HEAL.md 2.13). Boot reads no row, so what
    // the journal holds of the home group is told by the open's restore.
    let made2 = Made::read(&RealDisk, s.runs(), 0).unwrap();
    let kept = |i: &::io::tape::Id| i.name == NAME && matches!(i.dir, Dir::Id(_)) && i.home == Held::Nothing;
    assert!(made2.ids.iter().any(kept), "{:?}", made2.ids);
    assert_eq!(early_check(&s, &hosts[0]), Some(wire::code::RETRY), "a check before the open");
    open(&s, NAME);
    let caught = turn_until(&s, 10_000, |s| leads(s) && s.stats().applied[0].load(Ordering::Acquire) > applied);
    let st = s.stats();
    assert!(caught, "the second life applies past {applied}: {}", st.applied[0].load(Ordering::Acquire));
    assert!(st.restores.load(Ordering::Acquire) >= 1, "the open asked a restore");
    few_blocks(&s);
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    // The lock, both lives' folders and all in them: the rows, the seed and
    // the key are no other user's to read (spec/SHELL.md 2.4).
    assert_eq!(open_to_others(dir.path()), Vec::<String>::new(), "files other users may open");
    let (runs, word, member2, first) = (s.runs().to_path_buf(), s.word(), s.member(), s.first_chain());
    assert!(s.stop());
    assert_eq!(member2, member, "one dir, one member id");
    let again = clean_tape_at(&runs, word, member, first, &hosts);
    assert_ne!(again.seed, made.seed, "each life reads its own seed");
}

/// RT1's off form (spec/SHELL.md 5.5): with `tape_off` the server answers
/// as before, but its dir holds no tape event; `node-0` is still written.
#[test]
fn a_server_with_its_tape_off_answers_and_records_nothing() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.tape_off = true;
    let s = led(o);
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    assert_eq!(load_while_turning(&[&s], o, 50, 20_000).unwrap().len(), 50, "each write answered");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let runs = s.runs().to_path_buf();
    assert_eq!(s.tape_counts().lost.load(Ordering::Acquire), 0, "nothing let go");
    assert!(s.stop(), "a clean stop");
    let files = tape_files(&runs);
    let events: usize = files.iter().map(|(_, bytes)| wire::tape::read(bytes).unwrap().events.len()).sum();
    assert_eq!(events, 0, "no tape event with the tape off");
    let made = Made::read(&RealDisk, &runs, 0).unwrap();
    assert_eq!(made.project, PROJECT, "node-0 is still written");
}

/// The meter (spec/SHELL.md 5.5, "PERF-09's look"): with it on, the
/// kernel thread counts each write's frame, its asks, the steps by input
/// and their time, the rows and entries it hands the journal and the
/// entries applied, and the journal thread its rounds and flushes; the
/// server answers as without it.
#[test]
fn a_server_with_its_meter_on_counts_where_its_time_goes() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let m = Arc::new(::io::meter::Meter::default());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.meter = Some(Arc::clone(&m));
    let s = led(o);
    let r = |c: &std::sync::atomic::AtomicU64| c.load(Ordering::Relaxed);
    let (asks0, applied0) = (r(&m.asks), r(&m.applied));
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    assert_eq!(load_while_turning(&[&s], o, 50, 20_000).unwrap().len(), 50, "each write answered");
    assert!(turn_until(&s, 5_000, |_| r(&m.applied) > applied0), "the writes' entries applied");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let client = ::io::steps::Input::Client as usize;
    let line = ::io::steps::Input::Line as usize;
    assert_eq!(r(&m.asks) - asks0, 50, "each write's ask counted once");
    assert!(r(&m.frames) >= 1 && r(&m.steps[client]) >= r(&m.frames), "each client frame a client step");
    assert!(r(&m.step_ns[client]) > 0 && r(&m.effect_ns[client]) > 0, "a client step's time and its effects'");
    assert!(r(&m.steps[line]) >= 1, "the open and the takes are line steps");
    assert!(r(&m.entries) >= 1 && r(&m.entry_bytes) > 0 && r(&m.rows) >= r(&m.entries), "entries to the journal");
    assert!(r(&m.applying) >= 1 && r(&m.applied) >= r(&m.applying), "entries applied, in steps that applied");
    assert!(r(&m.sent) >= 1 && r(&m.tape) > 0 && r(&m.passes) >= 1, "frames out, the tape, the passes");
    assert!(r(&m.rounds) >= 1 && r(&m.flushes) >= 1 && r(&m.jrows) >= r(&m.entries), "the journal's rounds");
    assert!(r(&m.write_ns) > 0 && r(&m.flush_ns) > 0 && r(&m.jbytes) > 0, "its writes' and flushes' time");
    few_blocks(&s);
    assert!(s.stop(), "a clean stop");
}

/// The meter counts the entries applied of every resource the kernel
/// thread holds (spec/SHELL.md 2.15): under `one`, with two resources open
/// and writes to the one of the higher id alone, the entries applied rise
/// as the entries handed to the journal do. It read only the lowest id's
/// copies before, so 0.
#[test]
fn the_meter_counts_entries_of_every_resource() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let m = Arc::new(::io::meter::Meter::default());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.meter = Some(Arc::clone(&m));
    let s = Server::start(o).unwrap();
    let mut names = ["orders", "stock"];
    for n in names {
        open(&s, n);
    }
    assert!(turn_until(&s, 10_000, leads), "this server leads");
    names.sort_by_key(|n| common::scratch::founded(dir.path(), PROJECT, n));
    // The elections' entries applied before the count starts.
    let _ = turn_until(&s, 300, |_| false);
    let r = |c: &std::sync::atomic::AtomicU64| c.load(Ordering::Relaxed);
    let (entries0, applied0) = (r(&m.entries), r(&m.applied));
    let o = load::Opts::new(PROJECT, &hosts, names[1], 0x5eed);
    assert_eq!(load_while_turning(&[&s], o, 50, 20_000).unwrap().len(), 50, "each write answered");
    let rise = || (r(&m.entries) - entries0, r(&m.applied) - applied0);
    let settled = turn_until(&s, 5_000, |_| {
        let (entries, applied) = rise();
        entries > 0 && applied == entries
    });
    assert!(settled, "(entries, applied) since the count began: {:?}", rise());
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop(), "a clean stop");
}

/// The asks' timing (spec/SHELL.md 5.5, "The server pins"): nothing is
/// counted before it starts; after, each answered write is counted once,
/// matched by its link and ask number, in time no longer than the client
/// saw.
#[test]
fn each_ask_is_timed_once_from_its_read_to_its_answer() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let times = Arc::new(AskTimes::default());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.asks = Some(Arc::clone(&times));
    let s = led(o);
    let run = |s: &Server, writes: u64, window: usize, stream: u64| {
        let mut o = load::Opts::new(PROJECT, &hosts, NAME, stream);
        o.window = window;
        let stop = Arc::new(AtomicBool::new(false));
        let writer = thread::spawn(move || {
            let mut l = Load::new(o);
            let t = Instant::now();
            l.run(writes, &stop, true).map(|()| (l.done().len(), t.elapsed()))
        });
        assert!(turn_until(s, 20_000, |_| writer.is_finished()), "load ends");
        writer.join().unwrap().unwrap()
    };
    let (before, _) = run(&s, 30, 4, 0x5eed);
    assert_eq!(before, 30);
    assert_eq!(times.count(), 0, "nothing timed before the start");
    times.start();
    let (after, took) = run(&s, 50, 1, 0x5eee);
    assert_eq!(after, 50);
    // The link thread counts an answer just after the socket takes it, so
    // the client may read the last before it is counted.
    assert!(turn_until(&s, 1_000, |_| times.count() >= 50), "{}", times.count());
    assert_eq!(times.count(), 50, "each answered write timed once");
    let longest = times.quantile(1_000_000);
    assert!(longest > 0 && u128::from(longest) <= took.as_nanos() + 1_000, "{longest} ns within {took:?}");
    let (more, _) = run(&s, 20, 8, 0x5eef);
    assert_eq!(more, 20);
    assert!(turn_until(&s, 1_000, |_| times.count() >= 70), "{}", times.count());
    assert_eq!(times.count(), 70, "a window of 8: each still once");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The pins' options on one server (spec/SHELL.md 5.5, "The server pins"):
/// a fill of every row first, then timed writes of 100-byte values to
/// drawn rows, one in flight and each after the next 1 ms mark.
#[test]
fn load_fills_then_writes_one_a_mark() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 1;
    o.rows = 300;
    o.spread = true;
    o.fill = true;
    o.draw = 9;
    o.bytes = 100;
    o.marks = 1_000_000;
    o.frame = 1;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let mut l = Load::new(o);
    let shown = l.shown();
    let writer = thread::spawn(move || {
        let r = l.run(340, &st, true).map(|()| l.done().to_vec());
        (r, Instant::now())
    });
    assert!(turn_until(&s, 10_000, |_| shown.filled.load(Ordering::Acquire)), "the fill ends");
    let filled = Instant::now();
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    let (done, end) = writer.join().unwrap();
    let mut numbers: Vec<u64> = done.unwrap().iter().map(|d| d.0).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=340).collect::<Vec<_>>(), "each write answered once");
    // 40 timed writes, one a mark at least: 39 marks apart, less the turn
    // that saw the fill end late.
    let took = end.duration_since(filled);
    assert!(took >= Duration::from_millis(30), "one write a mark: {took:?}");
    few_blocks(&s);
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The counted block can count (5.5's pin, planted): a line call whose
/// wake comes 50 ms after its count, sent while the loop parks, is a park
/// that ran out with an item's wake lost.
#[test]
fn a_send_whose_wake_comes_late_is_counted_a_block() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let st = Arc::clone(s.stats());
    assert_eq!(st.blocks.load(Ordering::Acquire), 0);
    let mut tries = 0;
    // A plant sent while the loop spins is taken in the spin: try again.
    while st.blocks.load(Ordering::Acquire) == 0 && tries < 50 {
        tries += 1;
        thread::sleep(Duration::from_millis(7));
        s.post_unwoken(Call::Take(Room::new(64 << 10)));
        thread::sleep(Duration::from_millis(50));
        s.wake();
        let _ = s.answer();
    }
    assert!(st.blocks.load(Ordering::Acquire) > 0, "no block counted in {tries} tries");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The kernel thread never waits for a late wake (2.1): a park that runs
/// out while a send waits takes it at once and judges the lost wake later,
/// so the send is answered within a tick, not held until its wake comes or
/// the lost wake is judged 10 ms on.
#[test]
fn a_late_wake_holds_up_no_send() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let mut times = Vec::new();
    for _ in 0..9 {
        // Idle first, so the loop parks.
        thread::sleep(Duration::from_millis(20));
        let from = Instant::now();
        s.post_unwoken(Call::Take(Room::new(64 << 10)));
        let _ = s.answer();
        times.push(from.elapsed());
        s.wake();
    }
    times.sort_unstable();
    assert!(times[4] < Duration::from_millis(8), "a send held up behind its late wake: {times:?}");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A park that runs out while a send's wake is still to come, the wake
/// then coming within 10 ms of the send, is no block: once its copies are
/// quiet the thread parks past its tick (spec/HEAL.md 2.9, "A thread's
/// turns and its park"; SHELL 2.1's block). Each send's wake comes 3 ms
/// after it, by a table just opened, whose groups are awake, so a 5 ms park
/// runs out first within some sends. Red when such a park keeps the thread
/// on its tick.
#[test]
fn a_wake_late_but_within_its_bound_leaves_the_park_long() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let st = Arc::clone(s.stats());
    let mut sent = 0;
    while st.lates.load(Ordering::Acquire) == 0 {
        assert!(sent < 200, "no park ran out before a wake");
        open(&s, &format!("late{sent}"));
        sent += 1;
        // Past the spin, so the loop parks first.
        thread::sleep(Duration::from_millis(2));
        s.post_unwoken(Call::Take(Room::new(64 << 10)));
        thread::sleep(Duration::from_millis(3));
        s.wake();
        let _ = s.answer();
    }
    // The groups go quiet, so the loop parks past its tick.
    thread::sleep(Duration::from_secs(1));
    let (ticks, t0) = (st.ticks.load(Ordering::Acquire), Instant::now());
    thread::sleep(Duration::from_secs(1));
    let (n, ms) = (st.ticks.load(Ordering::Acquire) - ticks, u64::try_from(t0.elapsed().as_millis()).unwrap());
    assert_eq!(st.blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(n * 10 < ms, "the kernel thread ticked {n} times in {ms} ms");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The panic hook's choice (2.9): a panic on any thread but the kernel
/// thread stops the process; the kernel thread's unwind to its catch.
#[test]
fn only_the_kernel_threads_panic_unwinds() {
    use ::io::server::{aborts, kernel_thread};
    assert!(!aborts(Some(&kernel_thread(0))) && !aborts(Some(&kernel_thread(7))));
    for other in [Some("fero-tape"), Some("fero-journal"), Some("fero-reader"), Some("main"), Some("fero-kernel"), None]
    {
        assert!(aborts(other), "{other:?}");
    }
}

/// A call that waits for its answer when the kernel thread ends is told so:
/// `Server::answer` panics, as it says, and never parks for ever (the
/// kernel thread unparks a caller before it ends, and a caller that parked
/// again after that would sleep on). The end is a fault: a fresh point of a
/// resource never opened, which Node faults on, answering nothing.
#[test]
fn a_call_waiting_when_the_kernel_thread_ends_is_told() {
    let (tx, rx) = std::sync::mpsc::channel();
    let _caller = thread::spawn(move || {
        let dir = Scratch::new();
        let hosts = ports(1);
        let halts: Halts = Arc::default();
        // No thread to wake: the only unpark this caller gets is a call's
        // answer, so nothing else rescues a wait that never looks again
        // (plant: a park of an hour).
        let mut o = opts(&dir, &hosts, 0, &halts);
        o.wake = None;
        let s = led(o);
        // An answer's unpark may come after its caller took the answer;
        // let it come and take it, so none is left to cut the wait short.
        thread::sleep(Duration::from_millis(100));
        thread::park_timeout(Duration::from_millis(1));
        let call = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.call(Call::Fresh { resource: 1_000 })));
        let halts = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let _ = tx.send((call.is_err(), halts));
    });
    let (told, halts) = rx.recv_timeout(Duration::from_secs(10)).expect("the caller still waits, 10 s on");
    assert!(told, "the call was answered");
    assert!(halts.len() == 1 && halts[0].starts_with("Fault("), "{halts:?}");
}

/// The stand-in main thread turns only on a wake (spec/SHELL.md 2.2, bug 1;
/// `main-wake.1`). A line call's answer unparks its caller, and that unpark
/// is often left unused while the caller spins; it is never taken for a
/// wake. A server of one idle for 2 s, and one on a disk whose every flush
/// takes 100 ms with `load` writing through 2 s: the turns are at most the
/// wakes given, plus one, each turn makes at most 3 line calls, and idle
/// there are at most 20 turns.
#[test]
fn the_stand_in_turns_only_on_a_wake() {
    // `bare`'s loop for `ms`: a wait for a wake of 100 ms at most, then a
    // turn if one came. The turns, the wakes given, the most line calls
    // in a turn.
    let watch = |s: &Server, ms: u64| {
        let st = s.stats();
        let from = st.wakes.load(Ordering::Acquire);
        let end = Instant::now() + Duration::from_millis(ms);
        let mut room = Room::new(64 << 10);
        let (mut turns, mut most) = (0u64, 0u64);
        while Instant::now() < end {
            if s.wait_wake(Duration::from_millis(100)) {
                let t = s.turn(&mut room);
                turns += 1;
                most = most.max(t.takes + t.hands);
            }
        }
        (turns, st.wakes.load(Ordering::Acquire) - from, most)
    };
    let halts: Halts = Arc::default();

    let dir = Scratch::new();
    let hosts = ports(1);
    let s = led(opts(&dir, &hosts, 0, &halts));
    let (turns, wakes, most) = watch(&s, 2_000);
    assert!(turns <= wakes + 1, "idle: {turns} turns for {wakes} wakes");
    assert!(turns <= 20, "idle: {turns} turns in 2 s");
    assert!(most <= 3, "idle: {most} line calls in a turn");
    assert!(s.stop());

    let dir = Scratch::new();
    let hosts = ports(1);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::new(slow_flush(100));
    let s = led(o);
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 256;
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(u64::MAX, &st, true).map(|()| l.done().len())
    });
    let (turns, wakes, most) = watch(&s, 2_000);
    stop.store(true, Ordering::Release);
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    let written = writer.join().unwrap().unwrap();
    assert!(written > 0, "load wrote");
    assert!(turns <= wakes + 1, "a slow disk: {turns} turns for {wakes} wakes");
    assert!(most <= 3, "a slow disk: {most} line calls in a turn");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A paused ask inbox holds its asks and parks (spec/SHELL.md 2.1's
/// back-pressure; 2.2, gap 3), with real queues. The journal's flush is
/// held by the disk; `load` floods the server, one ask a frame, so the
/// journal's queue fills, then its outbox past its cap of 64 KiB, and the
/// ask inbox pauses, cause the journal, with asks in it. For 300 ms of that
/// pause no ask is taken and the loop makes at most 2 passes a millisecond,
/// plus 50: it parks, it does not spin. Then the flush goes on: the pause
/// ends within 10 s, its time is counted, and every write is answered.
#[test]
fn a_paused_ask_inbox_holds_its_asks_and_parks() {
    const WRITES: u64 = 20_000;
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    // One seal a frame, so the frames' rows fill the journal's queue, as a
    // held seal's fewer and larger rows do not (spec/SHELL.md 2.2).
    o.run = Loop { outbox: 64 << 10, hold: 0, ..Loop::SHELL };
    let s = led(o);
    let st = Arc::clone(s.stats());
    // The journal's next flush: its segment's handle was opened as a spare.
    let pause = d.pause(&[Op::SyncData], "*-spare-*");
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 4096;
    o.frame = 1;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(WRITES, &sp, true).map(|()| l.done().len())
    });
    assert!(turn_until(&s, 10_000, |_| pause.try_arrived()), "the journal's flush is held");
    let paused = |s: &Server| s.stats().paused.load(Ordering::Acquire);
    assert!(turn_until(&s, 10_000, paused), "the ask inbox pauses");
    assert!(st.pauses[0].load(Ordering::Acquire) >= 1, "its cause: the journal's outbox");
    let from = Instant::now();
    let (asks, passes) = (st.asks.load(Ordering::Acquire), st.passes.load(Ordering::Acquire));
    thread::sleep(Duration::from_millis(300));
    let ms = u64::try_from(from.elapsed().as_millis()).unwrap();
    let (asks2, passes2) = (st.asks.load(Ordering::Acquire), st.passes.load(Ordering::Acquire));
    assert!(paused(&s), "the pause still holds");
    assert_eq!(asks2, asks, "asks taken while paused");
    assert!(passes2 - passes <= 2 * ms + 50, "{} passes in {ms} ms of pause", passes2 - passes);
    pause.go();
    assert!(turn_until(&s, 10_000, |s| !paused(s)), "the pause ends");
    assert!(st.paused_ns.load(Ordering::Acquire) > 0, "its time is counted");
    assert!(turn_until(&s, 60_000, |_| writer.is_finished()), "load ends");
    let done = writer.join().unwrap().unwrap();
    assert_eq!(done, usize::try_from(WRITES).unwrap(), "every write answered");
    few_blocks(&s);
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The tape's back-pressure at the loop (spec/SHELL.md 2.9). The tape
/// writer's write is held, its queue is two buffers and the outbox's cap 16
/// KiB, a buffer is handed at 8 KiB: `load`'s asks fill them, the ask inbox
/// pauses, the pause is counted under the tape (the fourth number), and
/// while it holds no ask is taken. The writer goes on: the pause ends and
/// the tape's outbox is empty within 2 s with no ask stepped, since only
/// the loop's own pass tries the outbox then (2 s of ticks' events are far
/// under 8 KiB and no buffer is handed by its age here, so no step hands a
/// buffer and no send flushes it).
#[test]
fn a_stalled_tape_writer_pauses_the_ask_inbox_and_its_outbox_empties_idle() {
    const WRITES: u64 = 20_000;
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.run = Loop { outbox: 16 << 10, ..Loop::SHELL };
    o.tape = ::io::tape::Dials { hand: 8 << 10, queue: 2, age_ns: u64::MAX, ..::io::tape::Dials::SHELL };
    let s = led(o);
    let st = Arc::clone(s.stats());
    let pause = d.pause(&[Op::WriteAllAt], "tape-*");
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x7a9e);
    o.window = 4096;
    o.frame = 1;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(WRITES, &sp, true).map(|()| l.done().len())
    });
    assert!(pause.arrived(), "the tape writer's first write is held");
    let paused = |s: &Server| s.stats().paused.load(Ordering::Acquire);
    assert!(turn_until(&s, 10_000, paused), "the ask inbox pauses");
    assert!(st.pauses[3].load(Ordering::Acquire) >= 1, "its cause: the tape's outbox");
    let asks = st.asks.load(Ordering::Acquire);
    thread::sleep(Duration::from_millis(300));
    assert!(paused(&s), "the pause still holds");
    assert!(st.tape_out.load(Ordering::Acquire) > 0, "no buffer waits in the outbox of a stalled writer");
    assert_eq!(st.asks.load(Ordering::Acquire), asks, "asks taken while paused");
    pause.go();
    // No turn is made after this: only the loop's own passes empty the
    // outbox, and the pause ends with it.
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end && (paused(&s) || st.tape_out.load(Ordering::Acquire) != 0) {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(!paused(&s), "the pause did not end with the writer's room");
    assert_eq!(st.tape_out.load(Ordering::Acquire), 0, "the outbox kept buffers for an idle loop");
    assert!(turn_until(&s, 60_000, |_| writer.is_finished()), "load ends");
    let done = writer.join().unwrap().unwrap();
    assert_eq!(done, usize::try_from(WRITES).unwrap(), "every write answered");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A panic on the kernel thread outside a step (spec/SHELL.md 2.9): the
/// tick's look at Node panics. It is a kernel fault as a step's is: the
/// halt is `Fault` with the text, and the tape's buffer is handed, which
/// with a hand size and an age no step reaches is the only way tape bytes
/// are on disk. Old code: the thread died with no halt and no tape; with
/// `input-recorder.5` off: no tape.
#[test]
fn a_panic_on_the_kernel_thread_outside_a_step_is_a_fault_with_its_tape() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.tape = ::io::tape::Dials { hand: 1 << 30, age_ns: u64::MAX, ..::io::tape::Dials::SHELL };
    let s = led(o);
    assert_eq!(s.tape_counts().written.load(Ordering::Acquire), 0, "a buffer was handed before the plant");
    s.stats().plant.store(true, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(20);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(s.ended(), "the kernel thread did not end");
    let halts = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert!(
        halts.len() == 1 && halts[0].starts_with("Fault(") && halts[0].contains("outside a step"),
        "the halts: {halts:?}"
    );
    let runs = s.runs().to_path_buf();
    drop(s);
    let events = common::srows::tape_events(&runs).expect("the fault wrote no tape file");
    assert!(::io::tape::events_in(&events) > 0, "the tape holds no event");
}

/// A server of one with its tape writer's first write held, and its clean
/// stop begun on a thread: the server's stats and recording folder, the
/// pause, the stop's thread, and the disk (SHELL 2.9). The tape is far
/// under its hand size and never handed by its age, so the writer's first
/// write is the clean stop's own.
fn stopping_with_a_held_writer(
    wait_ns: u64,
) -> (Arc<::io::kthread::Stats>, std::path::PathBuf, common::fault::Pause, thread::JoinHandle<bool>, Scratch) {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape = ::io::tape::Dials { wait_ns, age_ns: u64::MAX, ..::io::tape::Dials::SHELL };
    let s = led(o);
    let pause = d.pause(&[Op::WriteAllAt], "tape-*");
    let (stats, runs) = (Arc::clone(s.stats()), s.runs().to_path_buf());
    // The dir outlives the thread that stops the server: the caller holds
    // it, so a stop that ends does not remove the tape a row reads after.
    let stopper = thread::spawn(move || {
        let _keep = d;
        s.stop()
    });
    (stats, runs, pause, stopper, dir)
}

/// The clean stop waits for the writer: while the writer's first write is
/// held, the kernel thread's stop is not over; once the writer is let go,
/// it is over only after the tape's last digest is on disk. A stop that
/// waited for the outbox alone ends at once, the writer still held, and the
/// row is red.
#[test]
fn a_clean_stop_waits_for_the_tape_writer() {
    let (stats, runs, pause, stopper, _dir) = stopping_with_a_held_writer(20_000_000_000);
    assert!(pause.arrived(), "the writer never came to its write");
    thread::sleep(Duration::from_millis(300));
    assert!(!stats.tape_closed.load(Ordering::Acquire), "the stop ended with the writer still holding its buffer");
    pause.go();
    let end = Instant::now() + Duration::from_secs(10);
    while !stats.tape_closed.load(Ordering::Acquire) && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(stats.tape_closed.load(Ordering::Acquire), "the stop never ended");
    // The kernel thread's stop is over: the digest is on disk already, and
    // still there when the whole stop has ended (the dir is the row's).
    assert!(stopper.join().unwrap(), "a clean stop");
    let events = common::srows::tape_events(&runs).expect("no tape file");
    let last = common::srows::last_event(&events).map(|e| e.0);
    assert_eq!(last, Some(wire::tape::kind::DIGEST), "the tape's last event, when the stop was over");
}

/// The clean stop's wait is bounded (SHELL 2.9): with the writer held for
/// good and the dial at 400 ms, the kernel thread's stop is over after the
/// dial and well before the writer is let go. Never waiting is red (it ends
/// at once), and so is waiting for ever.
#[test]
fn a_clean_stop_gives_a_stuck_writer_its_dial_and_no_more() {
    let (stats, _runs, pause, stopper, _dir) = stopping_with_a_held_writer(400_000_000);
    assert!(pause.arrived(), "the writer never came to its write");
    let from = Instant::now();
    let end = from + Duration::from_secs(8);
    while !stats.tape_closed.load(Ordering::Acquire) && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    let waited = from.elapsed();
    assert!(stats.tape_closed.load(Ordering::Acquire), "the stop waited for ever on a held writer");
    assert!(waited >= Duration::from_millis(350), "the stop gave the writer only {waited:?}");
    assert!(waited < Duration::from_secs(4), "the stop gave the writer {waited:?}, for a dial of 400 ms");
    pause.go();
    assert!(stopper.join().unwrap(), "a clean stop");
}

/// A halt that is no clean stop and no kernel fault drops the tape's tail,
/// counted (SHELL 2.9). The journal's next flush fails, which condemns the
/// dir and halts the server; no tape buffer was handed (the hand size and
/// the age are out of reach), so the tape file is never made, and the bytes
/// of the buffer are counted in `tape-lost`. Old code: nothing counted.
#[test]
fn a_halt_that_is_no_clean_stop_counts_the_tape_it_drops() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape = ::io::tape::Dials { hand: 1 << 30, age_ns: u64::MAX, ..::io::tape::Dials::SHELL };
    let s = led(o);
    d.fail_flush("*-spare-*");
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0xd15c);
    o.window = 16;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(1 << 40, &sp, false));
    let end = Instant::now() + Duration::from_secs(20);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    stop.store(true, Ordering::Release);
    let _ = writer.join();
    assert!(s.ended(), "the kernel thread did not halt");
    let halts = halts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    // The stop has its name since V5-59: `dir-condemned`, 129 (SHELL 2.14).
    assert!(
        halts.len() == 1
            && halts[0].starts_with("Refused(")
            && halts[0].contains("\"dir-condemned\"")
            && halts[0].contains("code: 129"),
        "the halts: {halts:?}"
    );
    assert!(s.tape_counts().lost.load(Ordering::Acquire) > 0, "the tape's tail was dropped with no count");
    assert!(common::srows::tape_events(s.runs()).is_none(), "a tape was written");
}

/// `node-<k>` holds each option the Node was made from (SHELL 2.9; plant:
/// `fresh_ms` written as the election timeout, which a replay could not see
/// since it reads what was written): a server whose dials are all away from
/// their defaults, its record read back field by field. The election
/// timeout is ten ticks and `fresh_ms` twice that.
#[test]
fn node_e_holds_each_option_it_was_made_from() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let raft = kernel::Dials {
        tick_ms: 20,
        committed_per_ready: dr.committed_per_ready + 1,
        inflight_bytes: dr.inflight_bytes + 2,
        uncommitted: dr.uncommitted + 3,
        grant: dr.grant - 6,
        memory_cap: dr.memory_cap + 4,
        ping_ms: dr.ping_ms + 1,
        ping_most_ms: dr.ping_most_ms + 1,
        transfer: Some((kernel::Dials::EVERY_GROUP, 0)),
        ..dr
    };
    let flow = kernel::flow::Dials {
        ring_cap: df.ring_cap + 7,
        queue_cap: df.queue_cap + 5,
        part_cap: df.part_cap - 3,
        frame_budget: df.frame_budget + 11,
        past_cap: df.past_cap + 13,
    };
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.raft = raft;
    o.flow = flow;
    let s = Server::start(o).unwrap();
    let (runs, first) = (s.runs().to_path_buf(), s.first_chain());
    assert!(s.stop());
    let made = Made::read(&RealDisk, &runs, 0).unwrap();
    assert_eq!(made.every, ::io::server::DIGEST_EVERY);
    assert_eq!((made.me, made.hosts.as_slice(), made.project.as_str()), (0, hosts.as_slice(), PROJECT));
    // Every start's restores come from a take (spec/DISK.md 2.3 step 5).
    assert_eq!(made.raft, kernel::Dials { first_chain: first, held: true, ping_idle: true, ..raft });
    assert_eq!(made.flow, flow);
    assert_eq!((made.election_ms, made.fresh_ms, made.session_ms), (200, 400, 10_000));
    assert_ne!(made.seed, [0; 16]);
    // The index key is drawn apart from the seed (kernel DESIGN 7.2).
    assert!(made.key != [0; 16] && made.key != made.seed);
}

/// Kernel DESIGN 2.2, fix 1: a server's Node is made with the life's key. A
/// tape's digests cannot see a wrong key (no answer hangs on where a key's
/// entry sits), so this reads it: the Node `node_of` makes, from the
/// `node-<k>` a running server wrote, hashes each of its resource's groups
/// by `Key::group` of the key in that file, and by no other (not the fixed
/// key, not the seed).
#[test]
fn a_servers_node_hashes_each_group_by_a_key_from_the_life_key_in_node_e() {
    use kernel::index::Key;
    use kernel::{LineCall, NodeIn, NodeOut, Tape};
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let runs = s.runs().to_path_buf();
    assert!(s.stop());
    let mut made = Made::read(&RealDisk, &runs, 0).unwrap();
    // "k" founded in an earlier life, so it opens at once (HEAL 2.3).
    let id = [0x6b; 16];
    made.ids = vec![::io::tape::Id { name: "k".into(), dir: Dir::Id(id), home: Held::First }];
    let life = Key::new(made.key);
    let names: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let cluster = ::io::names::Cluster::new(PROJECT, &names, 0).unwrap();
    let mut node = ::io::server::node_of(&made, &cluster, [0; 16]);
    let (mut tape, mut out) = (Tape::off(), NodeOut::default());
    node.step(NodeIn::Line(LineCall::Open { name: "k", options: &[8, 0] }), &mut tape, &mut out);
    let r = out.line;
    assert_ne!(r, 0, "the resource opened");
    for g in 0..2 {
        let (group, _) = node.group(r, g).unwrap();
        assert_eq!(group.opts().key, life.group(&id, g), "group {g}");
        assert_ne!(group.opts().key, Key::FIXED.group(&id, g), "group {g} is not on the public key");
        assert_ne!(group.opts().key, Key::new(made.seed).group(&id, g), "group {g} is not on the seed");
    }
}

/// Kernel DESIGN 2.2, fix 3: `Made`'s `Debug` prints neither the life's key
/// nor its seed, as `Key`'s prints `Key(..)`: a `{:?}` of a trace, a log
/// line or a panic text must not leak them.
#[test]
fn a_made_records_debug_shows_neither_the_key_nor_the_seed() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let m = Made {
        every: 1024,
        me: 0,
        hosts: vec!["127.0.0.1:1".into()],
        disks: vec![None],
        seed: [0xC3; 16],
        key: [0xA7; 16],
        raft: dr,
        one_box: true,
        ids: Vec::new(),
        flow: df,
        fresh_ms: 1,
        session_ms: 2,
        election_ms: 3,
        project: "shop".into(),
        thread: 0,
        group: "all".into(),
        threads: ::io::tape::Threads::One,
    };
    for text in [format!("{m:?}"), format!("{m:#?}")] {
        for (what, byte) in [("key", 0xA7u8), ("seed", 0xC3)] {
            assert!(!text.contains(&format!("{byte}, {byte}")), "the {what}'s bytes in decimal: {text}");
            assert!(
                !text.to_lowercase().contains(&format!("{byte:02x}{byte:02x}")),
                "the {what}'s bytes in hex: {text}"
            );
        }
        assert!(text.contains("key: Key(..)") && text.contains("seed: Seed(..)"), "{text}");
        assert!(text.contains("shop") && text.contains("1024"), "the rest still shows: {text}");
    }
}

/// A project with a newline, spaces, a NUL and a high byte reads back
/// (`node-<k>` is one line; the project is hex in it).
#[test]
fn a_made_record_keeps_any_project_name() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let m = Made {
        every: 1024,
        me: 0,
        hosts: vec!["127.0.0.1:1".into()],
        disks: vec![None],
        seed: [3; 16],
        key: [4; 16],
        raft: dr,
        one_box: true,
        ids: Vec::new(),
        flow: df,
        fresh_ms: 1,
        session_ms: 2,
        election_ms: 3,
        project: "a b\nc\0d\u{ff}\u{1F600} ".into(),
        thread: 0,
        group: "all".into(),
        threads: ::io::tape::Threads::One,
    };
    let line = m.line();
    assert_eq!(line.matches('\n').count(), 1, "the record is one line");
    assert_eq!(Made::parse(&line), Ok(m));
}

/// SHELL.md 2.2: the loop looks at the line after each input, so a line
/// call waits at most a step or so behind the inputs. Under `load`'s flood,
/// one ask a frame, a call each millisecond for 2 s waits at most 64 steps,
/// the returns of a pass among them, counted from the loop's last look that
/// found no call; and at least 1,000 asks are taken in those 2 s.
#[test]
fn a_line_call_waits_one_step_behind_inputs() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let st = Arc::clone(s.stats());
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 4096;
    o.frame = 1;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(u64::MAX, &sp, true));
    // The flood under way.
    assert!(turn_until(&s, 10_000, |s| s.stats().asks.load(Ordering::Acquire) >= 1_000), "no flood");
    let before = st.call_wait.load(Ordering::Acquire);
    let asks = st.asks.load(Ordering::Acquire);
    let mut room = Room::new(64 << 10);
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        // A take: a line call that also keeps the main thread's items moving.
        room = s.call(Call::Take(room)).room.expect("a take gives its room back");
        thread::sleep(Duration::from_millis(1));
    }
    let waited = st.call_wait.load(Ordering::Acquire);
    let taken = st.asks.load(Ordering::Acquire) - asks;
    stop.store(true, Ordering::Release);
    assert!(turn_until(&s, 30_000, |_| writer.is_finished()), "load ends");
    writer.join().unwrap().unwrap();
    assert!(waited <= 64, "a line call waited {waited} steps (before the flood: {before})");
    assert!(taken >= 1_000, "{taken} asks taken in 2 s: no flood");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A restore held for the durable mark goes to the reader once the mark
/// reaches its last row. Writes, then a close and an open in one life: the
/// restore's last row, a hard state that only moves the commit, asked no
/// flush, so the restore is held for the empty buffer's flush, whose mark
/// is that row; the open leads again in a later term within 10 s.
#[test]
fn a_reopen_restores_at_the_mark_its_flush_gives() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let number = open(&s, NAME);
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(200, &sp, true));
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    writer.join().unwrap().unwrap();
    let applied_all = |s: &Server| {
        let st = s.stats();
        (0..2).all(|g| st.applied[g].load(Ordering::Acquire) == st.commit[g].load(Ordering::Acquire))
    };
    assert!(turn_until(&s, 5_000, applied_all), "both groups apply to their commit");
    let st = Arc::clone(s.stats());
    let (term, held) = (st.term[0].load(Ordering::Acquire), st.held.load(Ordering::Acquire));
    let _ = s.call(Call::Close { resource: number });
    open(&s, NAME);
    let again = turn_until(&s, 10_000, |s| leads(s) && s.stats().term[0].load(Ordering::Acquire) > term);
    assert!(st.held.load(Ordering::Acquire) > held, "the reopen's restore was not held: no bite here");
    assert!(again, "the reopen does not lead again in a later term");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// An idle loop gives a wake at once; only a busy one keeps the wake's gap.
/// With a gap of 500 ms, three times: a raw client's call brings a wake,
/// the turn hands in its end and its write, and the write's answer (kind 9)
/// brings the next wake within 150 ms of the first.
#[test]
fn an_idle_wake_is_given_at_once() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.run = Loop { wake_gap_ns: 500_000_000, ..Loop::SHELL };
    let s = led(o);
    let mut room = Room::new(64 << 10);
    for k in 0..3u64 {
        // Past the gap, so the call's own wake is never held.
        let _ = turn_until(&s, 600, |_| false);
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.write_all(&call_frame(77 + k)).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let mut first = None;
        while first.is_none() && Instant::now() < end {
            if s.wait_wake(Duration::from_millis(100)) && s.turn(&mut room).hands == 1 {
                first = Some(Instant::now());
            }
        }
        let first = first.expect("the call's wake and its hand-in");
        let mut answered = None;
        while answered.is_none() && Instant::now() < end {
            if s.wait_wake(Duration::from_millis(100)) && s.turn(&mut room).kinds & (1 << 9) != 0 {
                answered = Some(first.elapsed());
            }
        }
        let took = answered.expect("the write's answer came");
        assert!(took <= Duration::from_millis(150), "call {k}: the answer's wake came {took:?} after the call's");
        assert_eq!(answer_to(&mut c, 1), Some(DONE), "call {k} ends done");
    }
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A read-back is stepped from the first index the reader read, which a
/// read past a mebibyte moves on from the first asked. Three servers, a
/// memory cap of 256 KiB, both leaders on server 0; server 2 stopped while
/// `load` writes about 4 MiB; started again, it reaches the leader's commit
/// within 30 s through read-backs (the leader asked at least one), and no
/// server halts.
///
/// This row found a bug Node has since fixed (spec/SHELL.md 2.6): the
/// leader let a read-back's pin go at a tick where Raft's `recent_active`
/// was off, so a catch-up longer than an election timeout started again for
/// ever. The door table's D34 holds the fix with no clock.
#[test]
fn a_read_back_past_a_mebibyte_steps_from_the_readers_first() {
    use common::server::turn_all;
    use common::srows::member_opts;
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let raft = kernel::Dials {
        memory_cap: 256 << 10,
        transfer: Some((kernel::Dials::EVERY_GROUP, 0)),
        ..kernel::Dials::default()
    };
    let start = |me: usize| {
        let s = Server::start(member_opts(&dirs[me], &hosts, me, raft, links::Dials::default(), &halts)).unwrap();
        open(&s, NAME);
        s
    };
    let mut servers: Vec<Server> = (0..3).map(start).collect();
    let mut room = Room::new(1 << 20);
    let all: Vec<&Server> = servers.iter().collect();
    assert!(turn_all(&all, &mut room, 30_000, || leads(all[0])), "server 0 leads both groups");
    assert!(servers.pop().unwrap().stop(), "server 2 stops cleanly");
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 64;
    o.bytes = 1_000;
    o.rows = 1_000;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(4_096, &sp, true));
    let two: Vec<&Server> = servers.iter().collect();
    assert!(turn_all(&two, &mut room, 60_000, || writer.is_finished()), "load ends");
    writer.join().unwrap().unwrap();
    // Two election timeouts let server 2's pin go, and the log in memory.
    let _ = turn_all(&two, &mut room, 2_500, || false);
    let st = Arc::clone(servers[0].stats());
    let commit = [st.commit[0].load(Ordering::Acquire), st.commit[1].load(Ordering::Acquire)];
    let at_commit = |s: &Server| (0..2).all(|g| s.stats().commit[g].load(Ordering::Acquire) >= commit[g]);
    // Server 1 may still be catching up by read-backs of its own, whose
    // entries would serve server 2 too; and server 2's own pin holds the
    // rows it needs in memory until an election timeout after its stop.
    // Past both, what server 2 needs is read back.
    assert!(turn_all(&two, &mut room, 30_000, || at_commit(two[1])), "server 1 reaches the leader's commit");
    turn_all(&two, &mut room, 1_000, || false);
    let backs = st.backs.load(Ordering::Acquire);
    servers.push(start(2));
    let all: Vec<&Server> = servers.iter().collect();
    let caught = turn_all(&all, &mut room, 30_000, || at_commit(all[2]));
    let s2 = all[2].stats();
    let at = [s2.commit[0].load(Ordering::Acquire), s2.commit[1].load(Ordering::Acquire)];
    assert!(caught, "server 2 is at {at:?}, the leader was at {commit:?}");
    assert!(st.backs.load(Ordering::Acquire) > backs, "the leader asked no read-back: no bite here");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    for s in servers {
        assert!(s.stop());
    }
}

/// 2.14's rows in a live server: a table whose take is refused is broken
/// and stops alone (spec/DISK.md 2.3). The server says why by the
/// refusal's SHAPES 11.7 name, the table's folder and its words, for a
/// condemned start and a file of another root (`dir-condemned`) and a file
/// whose version it cannot read (`dir-version`), and answers another table.
/// The holds rows hold `group-tainted` and `journal-unreadable` so.
#[test]
fn a_table_whose_take_is_refused_stops_alone_and_says_why() {
    // One start that leads the table, stopped cleanly: its files are in
    // the table's `start`, read by the next start's take (spec/DISK.md 2.3).
    let life = |plant: &dyn Fn(&std::path::Path, u64, [u8; 16])| -> Vec<String> {
        let dir = Scratch::new();
        let hosts = ports(1);
        let halts: Halts = Arc::default();
        let s = led(opts(&dir, &hosts, 0, &halts));
        let (folder, word, member) = (s.folder().to_path_buf(), s.word(), s.member());
        assert!(s.stop());
        plant(&folder, word, member);
        let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
        open(&s, NAME);
        let stock = open(&s, "stock");
        assert!(turn_until(&s, 10_000, |s| s.why(NAME).is_some() && s.is_open(stock)), "{:?}", s.why(NAME));
        assert!(server::halted(&halts).is_empty(), "the server stopped: {:?}", server::halted(&halts));
        let why: Vec<String> = s.why(NAME).unwrap().split('\n').map(String::from).collect();
        assert_eq!(why[2], dir.path().join("data").join(NAME).display().to_string());
        assert!(s.stop());
        why
    };
    let condemned = life(&|folder, w, _| std::fs::write(folder.join(format!("{w:016x}-condemned")), b"").unwrap());
    assert!(condemned[..2] == ["broken", "dir-condemned"] && condemned[3].contains("flush failed"), "{condemned:?}");
    // A whole header that names a version the take cannot read (a torn one
    // is read past): a segment of format version 1, whose records' ends
    // had no length (SHAPES 6.6, 5.2 field 15).
    let version = life(&|folder, word, member| {
        let mut head = Vec::new();
        wire::file::put_header(&mut head, wire::journal::FILE_KIND, 1, &wire::file::Header { epoch: word, member });
        head.extend_from_slice(&[0u8; 64]);
        std::fs::write(folder.join(format!("{word:016x}-1")), head).unwrap();
    });
    assert!(version[..2] == ["broken", "dir-version"] && version[3].contains("data/#log/"), "{version:?}");
    // A segment of another root's id (SHAPES 6.2 field 6).
    let other = life(&|folder, word, member| {
        let mut other = member;
        other[0] ^= 0xff;
        let header = wire::file::Header { epoch: word, member: other };
        let mut seg = Vec::new();
        wire::journal::put_segment(&mut seg, &wire::journal::Segment { header, first: 1, reserve: false });
        std::fs::write(folder.join(format!("{word:016x}-1")), seg).unwrap();
    });
    assert!(other[..2] == ["broken", "dir-condemned"] && other[3].contains("another dir"), "{other:?}");
}

/// DISK 2.2: a root is at one address. One this server heard at one host
/// and then at another is kept for the last alone, and one on this
/// server's own root for none, so the next start's Node has no two hosts of
/// one peer id, which it would not start with.
#[test]
fn no_two_hosts_are_kept_with_one_root() {
    let kept = |s: &Server| {
        let names = std::fs::read_dir(s.folder()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n.contains("-hosts-")).count()
    };
    for own in [false, true] {
        let (a, b) = (Scratch::new(), Scratch::new());
        // Ports whose first place dials the second: the one on its own root
        // knows of no other place, so it dials none.
        let dials = |h: &Vec<String>| ::io::names::Cluster::new("shop", &[&h[0], &h[1]], 0).unwrap().dials(1);
        let hosts = std::iter::repeat_with(|| ports(3)).find(dials).unwrap();
        let (halts, others): (Halts, Halts) = Default::default();
        let s = led(opts(&a, &hosts, 0, &halts));
        // The other root, stopped and started again at the next address; or
        // a second server on this one's root, whose own list names no other
        // place, which a start refuses (spec/DISK.md 2.12).
        for me in if own { 1..2 } else { 1..3 } {
            let at = if own { opts(&a, &hosts[1..2], 0, &others) } else { opts(&b, &hosts, me, &others) };
            let peer = Server::start(at).unwrap();
            let heard = turn_until(&s, if own { 1_000 } else { 10_000 }, |s| kept(s) == me);
            assert!(heard != own, "own root {own}: {} hosts files with {me} hosts heard", kept(&s));
            assert!(peer.stop());
        }
        assert!(s.stop());
        assert!(led(opts(&a, &hosts, 0, &halts)).stop());
        assert!(server::halted(&halts).is_empty(), "own root {own}: {:?}", server::halted(&halts));
    }
}

/// A start that fails on the system is refused `config` (V5-61, SHELL 7.3
/// item 17): a dir that does not exist, a dir that is a file, with the
/// system's words in the sentence. Before, `Server::start` gave the
/// disk's error with no name, and the addon threw it with no code.
#[test]
fn a_start_that_fails_on_the_system_is_refused_config() {
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let base = Scratch::new();
    // A dir that does not exist.
    let mut o = opts(&base, &hosts, 0, &halts);
    o.dir = base.path().join("no").join("such").join("dir");
    let Err(r) = Server::start(o) else { panic!("a start on a dir that does not exist is a refusal") };
    assert_eq!((r.name, r.code), ("config", 120), "{r}");
    assert!(r.to_string().starts_with("config (120): the server did not start: "), "{r}");
    // A dir that is a file.
    let file = base.path().join("a-file");
    std::fs::write(&file, b"x").unwrap();
    let mut o = opts(&base, &hosts, 0, &halts);
    o.dir = file;
    let Err(r) = Server::start(o) else { panic!("a start on a file is a refusal") };
    assert_eq!((r.name, r.code), ("config", 120), "{r}");
}

/// A real process on a root whose table a live first one holds, at
/// another address, waits for it and does not stop (spec/DISK.md 2.10;
/// `dir-held` is no longer a start's refusal): once the first stops, it
/// takes the table and comes up.
#[test]
fn a_real_process_on_a_held_root_waits_and_comes_up_once_the_holder_stops() {
    use common::bare::{until, Proc};
    let dir = Scratch::new();
    let first = Proc::start_up(dir.path(), &ports(1), 0, &[]);
    let mut second = Proc::start(dir.path(), &ports(1), 0, &[]);
    thread::sleep(Duration::from_secs(2));
    assert!(second.child.try_wait().unwrap().is_none(), "the second process stopped: {:?}", second.errs());
    assert!(!second.up(), "the second process came up on a table the first holds");
    first.stop();
    assert!(until(|| second.up()), "the second process never came up: {:?}", second.errs());
    second.stop();
}

/// spec/HEAL.md 2.11 at the process: a disk that runs short refuses data
/// writes `disk-full`, each with a wait of a second, and the server goes
/// on; once space is freed it takes them again by itself. A tiny segment,
/// and from the planted point a disk with room for no new spare: the free
/// space is the segment's room and the spare's, which the writes use up.
/// The tape is off, so the room is the journal's.
#[test]
fn a_short_disk_refuses_writes_disk_full_until_space_is_freed() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape_off = true;
    let tiny = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..journal::Dials::SHELL };
    o.journal = tiny;
    let s = led(o);
    d.room(64 << 10);
    let mut l = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    l.window = 64;
    l.bytes = 1000;
    let load = Load::new(l);
    let shown = load.shown();
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    // More bytes than the disk holds: 12 MiB of values.
    let writer = thread::spawn(move || {
        let mut load = load;
        load.run(12_000, &sp, true)
    });
    let mut room = Room::new(64 << 10);
    let mut turn = |until: &dyn Fn() -> bool, secs: u64| {
        let end = Instant::now() + Duration::from_secs(secs);
        while !until() && halts.lock().unwrap().is_empty() && Instant::now() < end {
            if s.wait_wake(Duration::from_millis(5)) {
                s.turn(&mut room);
            }
        }
    };
    // Short: writes refused `disk-full`, and the answered count stands.
    turn(&|| shown.disk_full.load(Ordering::Relaxed) >= 3, 60);
    let refused = shown.disk_full.load(Ordering::Relaxed);
    assert!(refused >= 3, "{refused} writes refused disk-full; halts: {:?}", halts.lock().unwrap());
    let at = shown.answered.load(Ordering::Relaxed);
    assert!(at < 12_000, "every write was taken on a short disk");
    // Space freed: every write is taken, with no other step.
    d.room(1 << 30);
    turn(&|| writer.is_finished(), 60);
    stop.store(true, Ordering::Release);
    assert!(halts.lock().unwrap().is_empty(), "halts: {:?}", halts.lock().unwrap());
    assert!(writer.is_finished(), "the writes were not all taken once space was freed");
    assert_eq!(writer.join().unwrap(), Ok(()));
    assert_eq!(shown.answered.load(Ordering::Relaxed), 12_000);
    drop(s);
}

/// 2.14's `forbidden` (21) end to end: a call from outside in stream 0, the
/// slot leader's own, is read by a link thread, marked, and answered
/// `forbidden` by Node, on a real socket. The link table holds the mark
/// (`outside_writes_and_calls_in_stream_0_are_marked`) and the kernel's
/// door table holds the answer (`hand.rs`); this holds that the two meet.
#[test]
fn an_outside_call_in_stream_0_is_answered_forbidden_over_a_socket() {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, 0, &halts));
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.write_all(&call_frame(0)).unwrap();
    let got = Arc::new(Mutex::new(None));
    let g = Arc::clone(&got);
    let reader = thread::spawn(move || {
        let code = answer_to(&mut c, 1);
        *g.lock().unwrap() = Some(code);
    });
    let answered = turn_until(&s, 10_000, |_| got.lock().unwrap().is_some());
    reader.join().unwrap();
    assert!(answered, "the call is answered");
    assert_eq!(*got.lock().unwrap(), Some(Some(21)), "forbidden is code 21 in SHAPES 11.7");
    assert_eq!(s.links().map(|l| l.forbidden()), Some(1), "the link thread counted the ask it marked");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// A picture's walk that stops at a step's bound goes on at once, not at
/// the next input (client/DESIGN.md 2.10, "A picture across steps"; SHELL
/// 2.2's loop). The loop's tick is made 1 s, so on a quiet server of one
/// the next input is a second away: a picture of about 1 MB, 16 times the
/// bound of 64 KiB a step and in one part, came only after some 16 ticks on
/// the code before. Now the loop steps a `Tick` at once after a step whose
/// walk stopped at the bound, and both pictures are whole within 4 s.
#[test]
fn a_walk_stopped_at_the_bound_goes_on_at_once() {
    use ::io::load::watch;
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.run = Loop { tick_ns: 1_000_000_000, ..Loop::SHELL };
    let s = led_within(o, 20_000);
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 64;
    o.rows = 1000;
    o.spread = true;
    o.fill = true;
    o.bytes = 1000;
    let stop = Arc::new(AtomicBool::new(false));
    let mut l = Load::new(o);
    let shown = l.shown();
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || l.run(1000, &st, true));
    assert!(turn_until(&s, 30_000, |_| shown.filled.load(Ordering::Acquire)), "the fill ends");
    assert!(turn_until(&s, 30_000, |_| writer.is_finished()), "load ends");
    writer.join().unwrap().unwrap();
    // A quiet second, so the watch's frame finds no step under way.
    let _ = turn_until(&s, 1_000, |_| false);
    let o = watch::Opts {
        project: PROJECT.into(),
        host: hosts[0].clone(),
        resource: NAME.into(),
        links: 1,
        tls: None,
        credit: false,
    };
    let start = Instant::now();
    let (w, _threads) = watch::start(&o).unwrap();
    let whole = turn_until(&s, 30_000, |_| w.pictured.load(Ordering::Acquire) == 1);
    let took = start.elapsed();
    assert!(whole, "both pictures came");
    assert_eq!(w.rows.load(Ordering::Acquire), 1000, "every row in the pictures");
    assert_eq!(w.ended.load(Ordering::Acquire), 0, "no END");
    assert!(took < Duration::from_secs(4), "the pictures took {took:?}, a tick of 1 s each 64 KiB");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}
