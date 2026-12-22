//! One server's threads put together, in this process (spec/SHELL.md 2.2,
//! "As built at H6"): a cluster of one on loopback and the real disk.
//!
//! The test thread is the stand-in main thread: it opens `orders` and,
//! after each wake, takes until a take ends without kind 13
//! (`Server::turn`); it waits for a wake 5 ms at a time, never turning
//! without one (2.2, "H6's review fixes"). `load` writes over a real socket; a raw client makes
//! one call on a path, which the turn answers with a hand-in. Then the
//! server stops cleanly, a second life boots the dir, and its open
//! restores what the first life applied, through the reader's thread.
//! The counted block (5.5) is read in both lives: it must be 0. Each life's
//! clean stop leaves its tape whole, its last event a digest of every
//! input, and `node-<E>`, what its Node was made with (2.9, "As built at
//! H7"). The rows on one server's threads (`tests/common/srows.rs`,
//! `dir-lease.7`'s bite and H7's) run here with every rule on.

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, RealDisk, SlowFlush};
use ::io::kthread::{Call, Loop};
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Made;
use ::io::timing::AskTimes;
use ::io::{journal, lease, links};
use common::fault::{FaultDisk, Op, World};
use common::{who, Scratch};
use kernel::resource_id;
use wire::answer::DONE;
use wire::ask::{begin_ask, put_call, AskHead, AskKind};
use wire::change::{put_key, Step};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::value::{put_value, Value};
use wire::Keys;

const PROJECT: &str = "shop";
const NAME: &str = "orders";

/// What the server's threads stopped with, if anything.
type Halts = Arc<Mutex<Vec<String>>>;

/// One port free on loopback now.
fn port() -> String {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
}

/// A server of `hosts`' member `me` on `dir`, the test thread its main.
fn opts(dir: &Scratch, hosts: &[String], me: usize, halts: &Halts) -> Opts {
    let h = Arc::clone(halts);
    let l = Arc::clone(halts);
    Opts {
        project: PROJECT.into(),
        hosts: hosts.to_vec(),
        me,
        dir: dir.path().to_path_buf(),
        disk: Arc::new(RealDisk),
        lease: lease::Dials::SHELL,
        journal: journal::Dials { segment: 16 << 20, margin: 6 << 20, ..journal::Dials::SHELL },
        links: links::Dials::default(),
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        run: Loop::SHELL,
        tape: ::io::tape::Dials::SHELL,
        wake: Some(::io::kthread::unpark(thread::current())),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
        threads: ::io::tape::Threads::One,
    }
}

/// Turns after each wake until `what` holds, at most `ms`: whether it did.
fn turn_until(s: &Server, ms: u64, what: impl Fn(&Server) -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut room = Room::new(64 << 10);
    while Instant::now() < end {
        // A turn only after a wake, as the page's main thread (SHELL 2.2,
        // "H6's review fixes").
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = s.turn(&mut room, None);
        }
        if what(s) {
            return true;
        }
    }
    false
}

fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

/// What a stopped life left: its tape files' events joined, checked whole
/// and behind headers that name the life; and its `node-<E>`.
fn tape_of(folder: &std::path::Path, epoch: u64, member: [u8; 16]) -> (Vec<u8>, Made) {
    let mut files: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let n = p.file_name()?.to_str()?.strip_prefix(&format!("tape-{epoch}-0-"))?.parse().ok()?;
            Some((n, p))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no tape file in {}", folder.display());
    let mut events = Vec::new();
    for (n, p) in &files {
        let bytes = std::fs::read(p).unwrap();
        let read = wire::tape::read(&bytes).unwrap();
        assert_eq!((read.header.epoch, read.header.member), (epoch, member), "tape-{epoch}-0-{n}'s header");
        assert_eq!(read.torn, 0, "a clean stop leaves no torn event");
        assert_eq!(*n, ::io::tape::events_in(&events), "a file named by its first event");
        events.extend_from_slice(read.events);
    }
    let made = Made::read(&RealDisk, folder, epoch, 0).unwrap();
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
fn clean_tape_at(folder: &std::path::Path, epoch: u64, member: [u8; 16], first: u64, hosts: &[String]) -> Made {
    let (events, made) = tape_of(folder, epoch, member);
    let kinds = kinds(&events);
    let inputs = kinds.iter().filter(|(k, _)| *k != wire::tape::kind::DIGEST).count();
    assert!(inputs > 0, "the tape holds no input");
    assert_eq!(kinds.last(), Some(&(wire::tape::kind::DIGEST, u64::try_from(inputs).unwrap())), "the last digest");
    assert_eq!((made.me, made.hosts.as_slice(), made.raft.first_chain), (0, hosts, first));
    assert_eq!((made.project.as_str(), made.every), (PROJECT, ::io::server::DIGEST_EVERY));
    assert!(made.raft.restore_at_open && made.raft.ping_idle);
    made
}

/// A raw client's call of method `m` on `[part0, "r"]` in `stream`: its
/// `HELLO` and the `ASK`, in one frame.
fn call_frame(stream: u64) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    let h = Hello {
        project: PROJECT,
        version: VERSION,
        lowest: VERSION,
        role: Role::Client,
        member: [0; 16],
        nonce: [4; 16],
    };
    put_hello(&mut f, &h).unwrap();
    let part = load::part0();
    let mut path = Vec::new();
    put_key(&mut path, &[Step::Text(&part), Step::Text("r")], &[]);
    let head = AskHead {
        ask: 1,
        kind: AskKind::Call,
        resource: resource_id(PROJECT, NAME),
        check: None,
        stream,
        number: 1,
        floor: 1,
        copy: 0,
        call_id: 1,
        time_left: 5_000,
        before: 0,
        stage: 0,
        path: &path,
        count: 0,
    };
    let at = begin_ask(&mut f, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(&mut f, "m", &v);
    end_message(&mut f, at, 0).unwrap();
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// The code of the answer to ask 1 on `s`, once it comes.
fn answer_to_one(s: &mut TcpStream) -> Option<u8> {
    let mut inb = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        while inb.len() >= 12 {
            let len = u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]]) as usize;
            if inb.len() < 12 + len {
                break;
            }
            let f: Vec<u8> = inb.drain(..12 + len).collect();
            for m in frame::read(&f, CAP).unwrap().messages() {
                if m.verb == ANSWER {
                    let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                    if a.ask == 1 {
                        return Some(a.code);
                    }
                }
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => return None,
            Ok(n) => inb.extend_from_slice(&buf[..n]),
        }
    }
}

/// The room (2.8, "The hop's cuts, before H8", cut 2): one room goes
/// through a turn's takes, more takes and a read, its address and length
/// the same each time, and each answer runs from its first byte: a take's
/// whole items, a count's one number.
#[test]
fn one_room_goes_through_takes_and_a_read() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let resource = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] }).line;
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
            items += s.turn(&mut room, None).items;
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
        let mut i = 0;
        while i < b.len() {
            i += 5 + usize::try_from(u32::from_le_bytes([b[i + 1], b[i + 2], b[i + 3], b[i + 4]])).unwrap();
        }
        assert_eq!(i, b.len(), "a take's items run whole from the room's first byte");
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let open = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(open.line > 0, "the open's number");
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");

    // `load`: 200 writes, 8 in flight.
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(200, &st, true).map(|()| l.done().to_vec())
    });
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    let done = writer.join().unwrap().unwrap();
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
        let code = answer_to_one(&mut c);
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
    assert_eq!(st.blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(st.parks.load(Ordering::Acquire) > 0, "the loop parked");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let (folder, epoch, member, first) = (s.folder().to_path_buf(), s.epoch(), s.member(), s.first_chain());
    assert!(s.stop(), "the clean stop releases its own record");
    let made = clean_tape_at(&folder, epoch, member, first, &hosts);

    // A second life: boot reads the dir, the open restores the copies.
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    assert!(s.first_chain() > 1, "boot's next chain number");
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    let caught = turn_until(&s, 10_000, |s| leads(s) && s.stats().applied[0].load(Ordering::Acquire) > applied);
    let st = s.stats();
    assert!(caught, "the second life applies past {applied}: {}", st.applied[0].load(Ordering::Acquire));
    assert!(st.restores.load(Ordering::Acquire) >= 1, "the open asked a restore");
    assert_eq!(st.blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let (folder, epoch, member2, first) = (s.folder().to_path_buf(), s.epoch(), s.member(), s.first_chain());
    assert!(s.stop());
    assert_eq!(member2, member, "one dir, one member id");
    let again = clean_tape_at(&folder, epoch, member, first, &hosts);
    assert_ne!(again.seed, made.seed, "each life reads its own seed");
}

/// S7 (spec/SHARED.md 4): a large resource opened beside a busy one does
/// not hold it up. A second life opens a small resource and has a client
/// write to it, then opens the large one: the restore's pieces are stepped
/// one a turn, so the client's frames are stepped between them, as the tape
/// tells. Red with a restore's pieces stepped in one go, or two a turn.
#[test]
fn s7_a_large_restore_is_stepped_a_piece_a_turn_beside_a_busy_resource() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let write = |resource: &str, stream: u64, (window, bytes): (usize, usize), count: u64| {
        let o = load::Opts { window, bytes, ..load::Opts::new(PROJECT, &hosts, resource, stream) };
        let st = Arc::clone(&stop);
        thread::spawn(move || Load::new(o).run(count, &st, true).map(drop))
    };
    let ended = |s: &Server, w: thread::JoinHandle<Result<(), String>>| {
        assert!(turn_until(s, 20_000, |_| w.is_finished()), "load ends");
        w.join().unwrap().unwrap();
    };
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    ended(&s, write(NAME, 0x5eed, (1, 10_000), 1500));
    assert!(s.stop());

    // The second life: a row a piece.
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.journal.piece = 1;
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: "other".into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads the small one");
    let asks = |s: &Server| s.stats().asks.load(Ordering::Acquire);
    let (before, idle) = (s.stats().restores.load(Ordering::Acquire), asks(&s));
    let w = write("other", 0x5eee, (8, 0), 3000);
    assert!(turn_until(&s, 10_000, |s| asks(s) > idle + 100), "the client writes");
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    ended(&s, w);
    let (most, owed) = (s.stats().pieces.load(Ordering::Acquire), s.stats().owed.load(Ordering::Acquire));
    assert!(s.stats().restores.load(Ordering::Acquire) > before, "the open asked a restore");
    let (folder, epoch, member) = (s.folder().to_path_buf(), s.epoch(), s.member());
    assert!(s.stop());
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());

    let (events, _) = tape_of(&folder, epoch, member);
    let mut r = wire::Reader::new(&events);
    let (mut opened, mut pieces, mut frames, mut between) = (0, 0, 0, 0);
    while !r.is_done() {
        match r.tape_event().unwrap() {
            wire::tape::Event::Open { .. } => opened += 1,
            wire::tape::Event::Boot { .. } if opened == 2 => {
                pieces += 1;
                between += frames;
                frames = 0;
            }
            wire::tape::Event::Frame { .. } if pieces > 0 => frames += 1,
            _ => {}
        }
    }
    assert!(pieces > 1000, "a large restore: {pieces} pieces");
    assert!(between > 0, "no ask was stepped between {pieces} pieces");
    assert_eq!(most, 1, "the most pieces in one pass of the loop");
    assert_eq!(owed, 0, "parks with a piece still to step");
}

/// RT1's off form (spec/SHELL.md 5.5, "RT1"): with `tape_off` the server
/// answers as before, but its dir holds no tape event; `node-<E>` is still
/// written.
#[test]
fn a_server_with_its_tape_off_answers_and_records_nothing() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.tape_off = true;
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(50, &AtomicBool::new(false), true).map(|()| l.done().len())
    });
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    assert_eq!(writer.join().unwrap().unwrap(), 50, "each write answered");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let (folder, epoch) = (s.folder().to_path_buf(), s.epoch());
    assert_eq!(s.tape_counts().lost.load(Ordering::Acquire), 0, "nothing let go");
    assert!(s.stop(), "a clean stop");
    let events: usize = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            p.file_name()?.to_str()?.starts_with(&format!("tape-{epoch}-0-")).then_some(p)
        })
        .map(|p| wire::tape::read(&std::fs::read(p).unwrap()).unwrap().events.len())
        .sum();
    assert_eq!(events, 0, "no tape event with the tape off");
    let made = Made::read(&RealDisk, &folder, epoch, 0).unwrap();
    assert_eq!(made.project, PROJECT, "node-<E> is still written");
}

/// The meter (spec/SHELL.md 5.5, "PERF-09's look"): with it on, the
/// kernel thread counts each write's frame, its asks, the steps by input
/// and their time, the rows and entries it hands the journal and the
/// entries applied, and the journal thread its rounds and flushes; the
/// server answers as without it.
#[test]
fn a_server_with_its_meter_on_counts_where_its_time_goes() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let m = Arc::new(::io::meter::Meter::default());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.meter = Some(Arc::clone(&m));
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let r = |c: &std::sync::atomic::AtomicU64| c.load(Ordering::Relaxed);
    let (asks0, applied0) = (r(&m.asks), r(&m.applied));
    let o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(50, &AtomicBool::new(false), true).map(|()| l.done().len())
    });
    assert!(turn_until(&s, 20_000, |_| writer.is_finished()), "load ends");
    assert_eq!(writer.join().unwrap().unwrap(), 50, "each write answered");
    assert!(turn_until(&s, 5_000, |_| r(&m.applied) > applied0), "the writes' entries applied");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    let client = ::io::split::Input::Client as usize;
    let line = ::io::split::Input::Line as usize;
    assert_eq!(r(&m.asks) - asks0, 50, "each write's ask counted once");
    assert!(r(&m.frames) >= 1 && r(&m.steps[client]) >= r(&m.frames), "each client frame a client step");
    assert!(r(&m.step_ns[client]) > 0 && r(&m.effect_ns[client]) > 0, "a client step's time and its effects'");
    assert!(r(&m.steps[line]) >= 1, "the open and the takes are line steps");
    assert!(r(&m.entries) >= 1 && r(&m.entry_bytes) > 0 && r(&m.rows) >= r(&m.entries), "entries to the journal");
    assert!(r(&m.applying) >= 1 && r(&m.applied) >= r(&m.applying), "entries applied, in steps that applied");
    assert!(r(&m.sent) >= 1 && r(&m.tape) > 0 && r(&m.passes) >= 1, "frames out, the tape, the passes");
    assert!(r(&m.rounds) >= 1 && r(&m.flushes) >= 1 && r(&m.jrows) >= r(&m.entries), "the journal's rounds");
    assert!(r(&m.write_ns) > 0 && r(&m.flush_ns) > 0 && r(&m.jbytes) > 0, "its writes' and flushes' time");
    assert_eq!(s.stats().blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(s.stop(), "a clean stop");
}

/// The asks' timing (spec/SHELL.md 5.5, "The server pins"): nothing is
/// counted before it starts; after, each answered write is counted once,
/// matched by its link and ask number, in time no longer than the client
/// saw.
#[test]
fn each_ask_is_timed_once_from_its_read_to_its_answer() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let times = Arc::new(AskTimes::default());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.asks = Some(Arc::clone(&times));
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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
    assert_eq!(s.stats().blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The counted block can count (5.5's pin, planted): a line call whose
/// wake comes 50 ms after its count, sent while the loop parks, is a park
/// that ran out with an item's wake lost.
#[test]
fn a_send_whose_wake_comes_late_is_counted_a_block() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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

/// The panic hook's choice (2.9, "As built at H7"): a panic on any thread
/// but the kernel thread stops the process; the kernel thread's unwind to
/// its catch.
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
/// `Server::answer` panics, as it says, and never parks for ever (found at
/// H7: the kernel thread unparks a caller before it ends, and a caller that
/// parked again after that slept on). The end is a fault: a fresh point of
/// a resource never opened, which Node faults on, answering nothing.
#[test]
fn a_call_waiting_when_the_kernel_thread_ends_is_told() {
    let (tx, rx) = std::sync::mpsc::channel();
    let _caller = thread::spawn(move || {
        let dir = Scratch::new();
        let hosts = vec![port()];
        let halts: Halts = Arc::default();
        // No thread to wake: the only unpark this caller gets is a call's
        // answer, so nothing else rescues a wait that never looks again
        // (the review's plant P9': a park of an hour).
        let mut o = opts(&dir, &hosts, 0, &halts);
        o.wake = None;
        let s = Server::start(o).unwrap();
        let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
        assert!(turn_until(&s, 10_000, leads), "the server leads");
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

/// The stand-in main thread turns only on a wake (spec/SHELL.md 2.2, "H6's
/// review fixes", bug 1; `main-wake.1`). A line call's answer unparks its
/// caller, and that unpark is often left unused while the caller spins; it
/// is never taken for a wake. A server of one idle for 2 s, and one on a
/// disk whose every flush takes 100 ms with `load` writing through 2 s: the
/// turns are at most the wakes given, plus one, each turn makes at most 3
/// line calls, and idle there are at most 20 turns.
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
                let t = s.turn(&mut room, None);
                turns += 1;
                most = most.max(t.takes + t.hands);
            }
        }
        (turns, st.wakes.load(Ordering::Acquire) - from, most)
    };
    let halts: Halts = Arc::default();

    let dir = Scratch::new();
    let hosts = vec![port()];
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let (turns, wakes, most) = watch(&s, 2_000);
    assert!(turns <= wakes + 1, "idle: {turns} turns for {wakes} wakes");
    assert!(turns <= 20, "idle: {turns} turns in 2 s");
    assert!(most <= 3, "idle: {most} line calls in a turn");
    assert!(s.stop());

    let dir = Scratch::new();
    let hosts = vec![port()];
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::new(SlowFlush { ms: 100 });
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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
/// back-pressure; 2.2, "H6's review fixes", gap 3), with real queues. The
/// journal's flush is held by the disk; `load` floods the server, one ask
/// a frame, so the journal's queue fills, then its outbox past its cap of
/// 64 KiB, and the ask inbox pauses, cause the journal, with asks in it.
/// For 300 ms of that pause no ask is taken and the loop makes at most 2
/// passes a millisecond, plus 50: it parks, it does not spin. Then the
/// flush goes on: the pause ends within 10 s, its time is counted, and
/// every write is answered.
#[test]
fn a_paused_ask_inbox_holds_its_asks_and_parks() {
    const WRITES: u64 = 20_000;
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.run = Loop { outbox: 64 << 10, ..Loop::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let st = Arc::clone(s.stats());
    // The journal's next flush: its segment's handle was opened as a spare.
    let pause = d.pause(&[Op::SyncData], "spare-*");
    let mut o = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    o.window = 4096;
    o.frame = 1;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(WRITES, &sp, true).map(|()| l.done().len())
    });
    assert!(pause.arrived(), "the journal's flush is held");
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
    assert_eq!(st.blocks.load(Ordering::Acquire), 0, "the counted block");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The tape's back-pressure at the loop (spec/SHELL.md 2.9, "H7's review
/// fixes", pick 1; the review's plants P6 and P7). The tape writer's write
/// is held, its queue is two buffers and the outbox's cap 16 KiB, a buffer
/// is handed at 8 KiB: `load`'s asks fill them, the ask inbox pauses, the
/// pause is counted under the tape (the fourth number), and while it holds
/// no ask is taken. The writer goes on: the pause ends and the tape's
/// outbox is empty within 250 ms with no ask stepped, since only the loop's
/// own pass tries the outbox then (a tick's event is far under 8 KiB, so no
/// step hands a buffer and no send flushes it).
#[test]
fn a_stalled_tape_writer_pauses_the_ask_inbox_and_its_outbox_empties_idle() {
    const WRITES: u64 = 20_000;
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.run = Loop { outbox: 16 << 10, ..Loop::SHELL };
    o.tape = ::io::tape::Dials { hand: 8 << 10, queue: 2, ..::io::tape::Dials::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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
    let end = Instant::now() + Duration::from_millis(250);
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

/// A panic on the kernel thread outside a step (spec/SHELL.md 2.9, "H7's
/// review fixes", pick 2): the tick's look at Node panics. It is a kernel
/// fault as a step's is: the halt is `Fault` with the text, and the tape's
/// buffer is handed, which with a hand size no step reaches is the only
/// way tape bytes are on disk. Old code: the thread died with no halt and
/// no tape; with `input-recorder.5` off: no tape.
#[test]
fn a_panic_on_the_kernel_thread_outside_a_step_is_a_fault_with_its_tape() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.tape = ::io::tape::Dials { hand: 1 << 30, ..::io::tape::Dials::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "the server leads");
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
    let (folder, epoch) = (s.folder().to_path_buf(), s.epoch());
    drop(s);
    let events = common::srows::tape_events(&folder, epoch).expect("the fault wrote no tape file");
    assert!(::io::tape::events_in(&events) > 0, "the tape holds no event");
}

/// A server of one with its tape writer's first write held, and its clean
/// stop begun on a thread: the server's stats, folder and epoch, the
/// pause, the stop's thread, and the disk (SHELL 2.9, "H7's review
/// fixes", pick 3). The tape is far under its hand size, so the writer's
/// first write is the clean stop's own.
fn stopping_with_a_held_writer(
    wait_ns: u64,
) -> (Arc<::io::kthread::Stats>, std::path::PathBuf, u64, common::fault::Pause, thread::JoinHandle<bool>, Scratch) {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape = ::io::tape::Dials { wait_ns, ..::io::tape::Dials::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "the server leads");
    let pause = d.pause(&[Op::WriteAllAt], "tape-*");
    let (stats, folder, epoch) = (Arc::clone(s.stats()), s.folder().to_path_buf(), s.epoch());
    // The dir outlives the thread that stops the server: the caller holds
    // it, so a stop that ends does not remove the tape a row reads after.
    let stopper = thread::spawn(move || {
        let _keep = d;
        s.stop()
    });
    (stats, folder, epoch, pause, stopper, dir)
}

/// The clean stop waits for the writer (the review's plant P14): while the
/// writer's first write is held, the kernel thread's stop is not over; once
/// the writer is let go, it is over only after the tape's last digest is on
/// disk. A stop that waited for the outbox alone ends at once, the writer
/// still held, and the row is red.
#[test]
fn a_clean_stop_waits_for_the_tape_writer() {
    let (stats, folder, epoch, pause, stopper, _dir) = stopping_with_a_held_writer(20_000_000_000);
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
    let events = common::srows::tape_events(&folder, epoch).expect("no tape file");
    let last = common::srows::last_event(&events).map(|e| e.0);
    assert_eq!(last, Some(wire::tape::kind::DIGEST), "the tape's last event, when the stop was over");
}

/// The clean stop's wait is bounded (SHELL 2.9, "H7's review fixes", pick
/// 3): with the writer held for good and the dial at 400 ms, the kernel
/// thread's stop is over after the dial and well before the writer is let
/// go. Never waiting is red (it ends at once), and so is waiting for ever.
#[test]
fn a_clean_stop_gives_a_stuck_writer_its_dial_and_no_more() {
    let (stats, _folder, _epoch, pause, stopper, _dir) = stopping_with_a_held_writer(400_000_000);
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
/// counted (SHELL 2.9, "H7's review fixes", pick 4). The journal's next
/// flush fails, which condemns the dir and halts the server; no tape buffer
/// was handed (the hand size is out of reach), so the tape file is never
/// made, and the bytes of the buffer are counted in `tape-lost`. Old code:
/// nothing counted.
#[test]
fn a_halt_that_is_no_clean_stop_counts_the_tape_it_drops() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let d = FaultDisk::new(who(41), &World::new());
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape = ::io::tape::Dials { hand: 1 << 30, ..::io::tape::Dials::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "the server leads");
    d.fail_flush("spare-*");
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
    assert!(common::srows::tape_events(s.folder(), s.epoch()).is_none(), "a tape was written");
}

/// `node-<E>` holds each option the Node was made from (SHELL 2.9, "H7's
/// review fixes", pick 6; the review's plant P11, `fresh_ms` written as
/// the election timeout, which a replay could not see since it reads what
/// was written): a server whose dials are all away from their defaults, its
/// record read back field by field. The election timeout is ten ticks and
/// `fresh_ms` twice that.
#[test]
fn node_e_holds_each_option_it_was_made_from() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let raft = kernel::Dials {
        tick_ms: 20,
        committed_per_ready: dr.committed_per_ready + 1,
        inflight_bytes: dr.inflight_bytes + 2,
        uncommitted: dr.uncommitted + 3,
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.raft = raft;
    o.flow = flow;
    let s = Server::start(o).unwrap();
    let (folder, epoch, first) = (s.folder().to_path_buf(), s.epoch(), s.first_chain());
    assert!(s.stop());
    let made = Made::read(&RealDisk, &folder, epoch, 0).unwrap();
    assert_eq!(made.every, ::io::server::DIGEST_EVERY);
    assert_eq!((made.me, made.hosts.as_slice(), made.project.as_str()), (0, hosts.as_slice(), PROJECT));
    assert_eq!(
        made.raft,
        kernel::Dials { first_chain: first, held: first > 1, restore_at_open: true, ping_idle: true, ..raft }
    );
    assert_eq!(made.flow, flow);
    assert_eq!((made.election_ms, made.fresh_ms, made.session_ms), (200, 400, 10_000));
    assert_ne!(made.seed, [0; 16]);
    // The index key is drawn apart from the seed (kernel DESIGN 7.2).
    assert!(made.key != [0; 16] && made.key != made.seed);
}

/// Kernel DESIGN 2.2, "HK's review fixes", fix 1: a server's Node is made
/// with the life's key. A tape's digests cannot see a wrong key (no answer
/// hangs on where a key's entry sits), so this reads it: the Node `node_of`
/// makes, from the `node-<E>` a running server wrote, hashes each of its
/// resource's groups by `Key::group` of the key in that file, and by no
/// other (not the fixed key, not the seed).
#[test]
fn a_servers_node_hashes_each_group_by_a_key_from_the_life_key_in_node_e() {
    use kernel::index::Key;
    use kernel::{LineCall, NodeIn, NodeOut, Tape};
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let (folder, epoch) = (s.folder().to_path_buf(), s.epoch());
    assert!(s.stop());
    let made = Made::read(&RealDisk, &folder, epoch, 0).unwrap();
    let life = Key::new(made.key);
    let names: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let cluster = ::io::names::Cluster::new(PROJECT, &names, 0).unwrap();
    let mut node = ::io::server::node_of(&made, &cluster);
    let (mut tape, mut out) = (Tape::off(), NodeOut::default());
    node.step(NodeIn::Line(LineCall::Open { name: "k", options: &[8, 0] }), &mut tape, &mut out);
    let r = out.line;
    assert_ne!(r, 0, "the resource opened");
    let id = resource_id(PROJECT, "k");
    for g in 0..2 {
        let (group, _) = node.group(r, g).unwrap();
        assert_eq!(group.opts().key, life.group(&id, g), "group {g}");
        assert_ne!(group.opts().key, Key::FIXED.group(&id, g), "group {g} is not on the public key");
        assert_ne!(group.opts().key, Key::new(made.seed).group(&id, g), "group {g} is not on the seed");
    }
}

/// Kernel DESIGN 2.2, "HK's review fixes", fix 3: `Made`'s `Debug` prints
/// neither the life's key nor its seed, as `Key`'s prints `Key(..)`: a
/// `{:?}` of a trace, a log line or a panic text must not leak them.
#[test]
fn a_made_records_debug_shows_neither_the_key_nor_the_seed() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let m = Made {
        every: 1024,
        me: 0,
        hosts: vec!["127.0.0.1:1".into()],
        seed: [0xC3; 16],
        key: [0xA7; 16],
        raft: dr,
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
/// (`node-<E>` is one line; the project is hex in it).
#[test]
fn a_made_record_keeps_any_project_name() {
    let (dr, df) = (kernel::Dials::default(), kernel::flow::Dials::default());
    let m = Made {
        every: 1024,
        me: 0,
        hosts: vec!["127.0.0.1:1".into()],
        seed: [3; 16],
        key: [4; 16],
        raft: dr,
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

/// The review's plant H (spec/SHELL.md 2.2, "H6's review fixes"): the
/// loop looks at the line after each input, so a line call waits at most
/// a step or so behind the inputs. Under `load`'s flood, one ask a frame,
/// a call each millisecond for 2 s waits at most 64 steps from its post to
/// its own step, the returns of a pass among them; and at least 1,000 asks
/// are taken in those 2 s.
#[test]
fn a_line_call_waits_one_step_behind_inputs() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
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

/// The review's plant J: a restore held for the durable mark goes to the
/// reader once the mark reaches its last row. Writes, then a close and an
/// open in one life: the restore's last row, a hard state that only moves
/// the commit, asked no flush, so the restore is held for the empty
/// buffer's flush, whose mark is that row; the open leads again in a later
/// term within 10 s.
#[test]
fn a_reopen_restores_at_the_mark_its_flush_gives() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let open = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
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
    let _ = s.call(Call::Close { resource: open.line });
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    let again = turn_until(&s, 10_000, |s| leads(s) && s.stats().term[0].load(Ordering::Acquire) > term);
    assert!(st.held.load(Ordering::Acquire) > held, "the reopen's restore was not held: no bite here");
    assert!(again, "the reopen does not lead again in a later term");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The review's plant P2: an idle loop gives a wake at once; only a busy
/// one keeps the wake's gap. With a gap of 500 ms, three times: a raw
/// client's call brings a wake, the turn hands in its end and its write,
/// and the write's answer (kind 9) brings the next wake within 150 ms of
/// the first.
#[test]
fn an_idle_wake_is_given_at_once() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.run = Loop { wake_gap_ns: 500_000_000, ..Loop::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let mut room = Room::new(64 << 10);
    for k in 0..3u64 {
        // Past the gap, so the call's own wake is never held.
        let _ = turn_until(&s, 600, |_| false);
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.write_all(&call_frame(77 + k)).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let mut first = None;
        while first.is_none() && Instant::now() < end {
            if s.wait_wake(Duration::from_millis(100)) && s.turn(&mut room, None).hands == 1 {
                first = Some(Instant::now());
            }
        }
        let first = first.expect("the call's wake and its hand-in");
        let mut answered = None;
        while answered.is_none() && Instant::now() < end {
            if s.wait_wake(Duration::from_millis(100)) && s.turn(&mut room, None).kinds & (1 << 9) != 0 {
                answered = Some(first.elapsed());
            }
        }
        let took = answered.expect("the write's answer came");
        assert!(took <= Duration::from_millis(150), "call {k}: the answer's wake came {took:?} after the call's");
        assert_eq!(answer_to_one(&mut c), Some(DONE), "call {k} ends done");
    }
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    assert!(s.stop());
}

/// The review's plant Y: a read-back is stepped from the first index the
/// reader read, which a read past a mebibyte moves on from the first
/// asked. Three servers, a memory cap of 256 KiB, both leaders on server
/// 0; server 2 stopped while `load` writes about 4 MiB; started again, it
/// reaches the leader's commit within 30 s through read-backs (the leader
/// asked at least one), and no server halts.
///
/// This row found a bug Node has since fixed (spec/SHELL.md 2.6, "A pin's
/// release, fixed"): the leader let a read-back's pin go whenever Raft's
/// `recent_active` was off at a tick, and with `check_quorum` Raft clears
/// it every election timeout, so a catch-up that took longer than one
/// started again for ever. Whether this catch-up takes that long hangs on
/// the box's timing; the door table's D34 holds the fix with none.
#[test]
fn a_read_back_past_a_mebibyte_steps_from_the_readers_first() {
    use common::srows::{member_opts, ports, turn_all};
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let raft = kernel::Dials {
        memory_cap: 256 << 10,
        transfer: Some((kernel::Dials::EVERY_GROUP, 0)),
        ..kernel::Dials::default()
    };
    let start = |me: usize| {
        let s = Server::start(member_opts(&dirs[me], &hosts, me, raft, links::Dials::default(), &halts)).unwrap();
        let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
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
    let st = Arc::clone(servers[0].stats());
    let commit = [st.commit[0].load(Ordering::Acquire), st.commit[1].load(Ordering::Acquire)];
    let backs = st.backs.load(Ordering::Acquire);
    servers.push(start(2));
    let all: Vec<&Server> = servers.iter().collect();
    let caught = turn_all(&all, &mut room, 30_000, || {
        let s2 = all[2].stats();
        (0..2).all(|g| s2.commit[g].load(Ordering::Acquire) >= commit[g])
    });
    let s2 = all[2].stats();
    let at = [s2.commit[0].load(Ordering::Acquire), s2.commit[1].load(Ordering::Acquire)];
    assert!(caught, "server 2 is at {at:?}, the leader was at {commit:?}");
    assert!(st.backs.load(Ordering::Acquire) > backs, "the leader asked no read-back: no bite here");
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    for s in servers {
        assert!(s.stop());
    }
}

#[test]
fn the_rows_on_one_servers_threads() {
    let mut red = Vec::new();
    for (name, row) in common::srows::SERVER_ROWS {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

/// 2.14's rows at the process: a dir boot refuses stops the start with the
/// refusal's name, never a server on a dir it cannot read. Boot's own
/// table (`tests/boot.rs`) holds each stop at the reader; this holds that
/// `Server::start` passes it on by its SHAPES 11.7 name (V5-59), for a
/// condemned dir and a file of another dir (`dir-condemned`, 129) and a
/// file whose version boot cannot read (`dir-version`, 131). A tainted
/// group (`group-tainted`, 130) is held at boot's rows, which read the
/// name the start passes on.
#[test]
fn a_dir_boot_refuses_stops_the_start_with_its_name() {
    use ::io::server::Error;
    use ::io::Refused;
    // One life, stopped cleanly: its folder is the next life's retired one.
    let life = |plant: &dyn Fn(&std::path::Path, u64, [u8; 16])| -> Refused {
        let dir = Scratch::new();
        let hosts = vec![port()];
        let halts: Halts = Arc::default();
        let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
        let (folder, epoch, member) = (s.folder().to_path_buf(), s.epoch(), s.member());
        assert!(s.stop());
        plant(&folder, epoch, member);
        match Server::start(opts(&dir, &hosts, 0, &halts)) {
            Err(Error::Refused(r)) => r,
            Ok(_) => panic!("a server started on a dir boot refuses"),
        }
    };
    let condemned = life(&|folder, epoch, _| std::fs::write(folder.join(format!("condemned-{epoch}")), b"").unwrap());
    let named = |r: &Refused| (r.name, r.code);
    assert_eq!(named(&condemned), ("dir-condemned", 129), "{condemned}");
    assert!(condemned.why.contains("flush failed"), "{condemned}");
    assert!(condemned.to_string().starts_with("dir-condemned (129): "), "{condemned}");
    // A whole header that names a version boot cannot read (a torn one is read past).
    let version = life(&|folder, epoch, member| {
        let mut head = Vec::new();
        wire::file::put_header(&mut head, wire::journal::FILE_KIND, 2, &wire::file::Header { epoch, member });
        head.extend_from_slice(&[0u8; 64]);
        std::fs::write(folder.join(format!("journal-{epoch}-1")), head).unwrap();
    });
    assert_eq!(named(&version), ("dir-version", 131), "{version}");
    assert!(version.why.contains("journal-"), "{version}");
    // A segment of another dir's member id (SHAPES 6.2 field 6).
    let other = life(&|folder, epoch, member| {
        let mut other = member;
        other[0] ^= 0xff;
        let mut seg = Vec::new();
        wire::journal::put_segment(
            &mut seg,
            &wire::journal::Segment { header: wire::file::Header { epoch, member: other }, first: 1, reserve: false },
        );
        std::fs::write(folder.join(format!("journal-{epoch}-1")), seg).unwrap();
    });
    assert_eq!(named(&other), ("dir-condemned", 129), "{other}");
    assert!(other.why.contains("another dir"), "{other}");
}

/// A start that fails on the system is refused `config` (V5-61, SHELL 7.3
/// item 17): a dir that does not exist, a dir that is a file, with the
/// system's words in the sentence. Before, `Server::start` gave the
/// disk's error with no name, and the addon threw it with no code.
#[test]
fn a_start_that_fails_on_the_system_is_refused_config() {
    use ::io::server::Error;
    let halts: Halts = Arc::default();
    let hosts = vec![port()];
    let base = Scratch::new();
    // A dir that does not exist.
    let mut o = opts(&base, &hosts, 0, &halts);
    o.dir = base.path().join("no").join("such").join("dir");
    let Err(Error::Refused(r)) = Server::start(o) else { panic!("a start on a dir that does not exist is a refusal") };
    assert_eq!((r.name, r.code), ("config", 120), "{r}");
    assert!(r.to_string().starts_with("config (120): the server did not start: "), "{r}");
    // A dir that is a file.
    let file = base.path().join("a-file");
    std::fs::write(&file, b"x").unwrap();
    let mut o = opts(&base, &hosts, 0, &halts);
    o.dir = file;
    let Err(Error::Refused(r)) = Server::start(o) else { panic!("a start on a file is a refusal") };
    assert_eq!((r.name, r.code), ("config", 120), "{r}");
}

/// The product's stop on a dir boot refuses, in a real `bare` process
/// (SHELL 2.14, V5-59): its sentence on the error stream with the name and
/// the number, `dir-condemned (129): ...`, and status 1 (V5-61: every named
/// stop exits 1; the number is in the sentence). A
/// first life stopped cleanly; a flush failure planted in its folder; the
/// second life's start refuses.
#[test]
fn a_real_process_on_a_condemned_dir_exits_1_with_the_name_and_129_in_its_sentence() {
    use common::bare::{until, Proc, LEASE};
    let dir = Scratch::new();
    let hosts = vec![port()];
    let first = Proc::start(dir.path(), &hosts, 0, LEASE);
    assert!(until(|| first.up()), "the first life did not come up");
    assert!(first.stop(), "the first life did not stop cleanly");
    let lives: Vec<u64> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_prefix('e')?.parse().ok())
        .collect();
    assert_eq!(lives.len(), 1, "one life's folder: {lives:?}");
    let epoch = lives[0];
    std::fs::write(dir.path().join(format!("e{epoch}/condemned-{epoch}")), b"").unwrap();
    let mut second = Proc::start(dir.path(), &hosts, 0, LEASE);
    let end = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = second.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the second life did not stop");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.code(), Some(1), "the exit status: 1 for every named stop");
    assert!(
        until(|| second.errs().iter().any(|l| l.starts_with("dir-condemned (129): "))),
        "the error stream: {:?}",
        second.errs()
    );
    assert!(!second.up(), "a server came up on a condemned dir");
}

/// `dir-held` stops a real process the same way (V5-61): a second process on
/// a dir a live first one holds writes `dir-held (122): ...` and exits 1.
#[test]
fn a_real_process_on_a_held_dir_exits_1_with_dir_held_in_its_sentence() {
    use common::bare::{until, Proc, LEASE};
    let dir = Scratch::new();
    let hosts = vec![port()];
    let first = Proc::start(dir.path(), &hosts, 0, LEASE);
    assert!(until(|| first.up()), "the first life did not come up");
    let mut second = Proc::start(dir.path(), &hosts, 0, LEASE);
    let end = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = second.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the second process did not stop");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.code(), Some(1), "the exit status");
    assert!(until(|| second.errs().iter().any(|l| l.starts_with("dir-held (122): "))), "{:?}", second.errs());
    assert!(first.stop(), "the first life did not stop cleanly");
}

/// 2.14's `disk-full` at the process: the journal thread's stop reaches the
/// kernel thread, which halts the process with the refusal (name and code),
/// not a hang and not a stop with no name. A tiny segment and a disk with
/// room for no spare: the loaded server fills its one segment and the
/// spare cannot be made. The tape is off, so the room is the journal's.
#[test]
fn a_full_disk_halts_the_server_disk_full() {
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.disk = Arc::clone(&d) as Arc<dyn Disk>;
    o.tape_off = true;
    let tiny = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..journal::Dials::SHELL };
    o.journal = tiny;
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    // From here no file may grow by more than a little: the spare cannot be made.
    d.room(64 << 10);
    let mut l = load::Opts::new(PROJECT, &hosts, NAME, 0x5eed);
    l.window = 256;
    let stop = Arc::new(AtomicBool::new(false));
    let sp = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(l).run(200_000, &sp, true).is_ok());
    // The stand-in's turns go on until the halt; a turn on a server whose
    // kernel thread has ended panics, which the halt makes the end of this loop.
    let end = Instant::now() + Duration::from_secs(60);
    let mut room = Room::new(64 << 10);
    while halts.lock().unwrap().is_empty() && Instant::now() < end {
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.turn(&mut room, None)));
        }
    }
    let halted = !halts.lock().unwrap().is_empty();
    stop.store(true, Ordering::Release);
    // The writer waits for answers a halted server never gives: it is left to end with the test.
    drop(writer);
    let seen = halts.lock().unwrap().clone();
    assert!(halted, "the server never halted: the disk's room was not the limit");
    assert!(seen.iter().any(|h| h.contains("disk-full") && h.contains("71")), "halts: {seen:?}");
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "this server leads both groups");
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.write_all(&call_frame(0)).unwrap();
    let got = Arc::new(Mutex::new(None));
    let g = Arc::clone(&got);
    let reader = thread::spawn(move || {
        let code = answer_to_one(&mut c);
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
/// the next input (client/DESIGN.md 2.10, "A picture across steps", pick 7
/// as amended at the review fixes; SHELL 2.2's loop). The loop's tick is
/// made 1 s, so on a quiet server of one the next input is a second away:
/// a picture of about 1 MB, 16 times the bound of 64 KiB a step and in one
/// part, came only after some 16 ticks on the code before. Now the loop
/// steps a `Tick` at once after a step whose walk stopped at the bound, and
/// both pictures are whole within 4 s.
#[test]
fn a_walk_stopped_at_the_bound_goes_on_at_once() {
    use ::io::load::watch;
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.run = Loop { tick_ns: 1_000_000_000, ..Loop::SHELL };
    let s = Server::start(o).unwrap();
    let _ = s.call(Call::Open { name: NAME.into(), options: vec![8, 0] });
    assert!(turn_until(&s, 20_000, leads), "this server leads both groups");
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
    let o = watch::Opts { project: PROJECT.into(), host: hosts[0].clone(), resource: NAME.into(), links: 1, tls: None };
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
