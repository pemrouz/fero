//! A real life's line view held to what its main thread was given
//! (spec/SHELL.md 2.15, "As built at HT6: the picks", 3, 4 and 13): one
//! server on loopback under `group` and under `one`, `load` writing to and
//! calling both groups, the test thread its main thread and keeping each
//! take's bytes. The dir's replay must give the same bytes, take by take;
//! with a group thread's tape cut the view must end early and say so, and
//! be red where every tape still ends with a digest.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::kthread::Call;
use ::io::links;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Threads, Trace};
use common::replay::{line, viewed};
use common::srows::{member_opts, ports, Halts};
use common::Scratch;
use wire::hand::{put_hand_in, Head, Outcome};
use wire::tape::{kind, Event, Hand};
use wire::value::{put_value, Value};

/// SHAPES 10.3's item kinds the turn reads: a call taken, and more to take.
const CALL: u8 = 2;
const MORE: u8 = 13;

/// One hand-in entry that ends the call in a kind 2 item with an undefined
/// value and no write.
fn end_call(item: &[u8], out: &mut Vec<u8>) {
    let mut r = wire::Reader::new(item);
    let link = r.u32().unwrap();
    let (_verb, flags, len) = (r.u8().unwrap(), r.u8().unwrap(), r.u32().unwrap());
    let mut keys = wire::Keys::new();
    let a = wire::ask::ask(flags, r.take(u64::from(len)).unwrap(), &mut keys).unwrap();
    let group = u16::from(a.rows.slot(4095).unwrap() >= 2048);
    let (mut undefined, mut h) = (Vec::new(), Vec::new());
    put_value(&mut undefined, &Value::Undefined);
    let head = Head { resource: a.resource, group, link, ask: a.ask };
    put_hand_in(&mut h, &head, Outcome::Ended(&undefined), 0);
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&u32::try_from(h.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&h);
}

/// The main thread: each take's bytes kept, each call ended.
struct Turns {
    room: Room,
    takes: Vec<Vec<u8>>,
    calls: usize,
}

impl Turns {
    fn turn(&mut self, s: &Server) {
        loop {
            let a = s.call(Call::Take(std::mem::take(&mut self.room)));
            self.room = a.room.unwrap();
            let buf = self.room.filled(a.line).to_vec();
            let (mut at, mut more, mut hands) = (0, false, Vec::new());
            while at < buf.len() {
                let len = usize::try_from(u32::from_le_bytes(buf[at + 1..at + 5].try_into().unwrap())).unwrap();
                more = buf[at] == MORE;
                if buf[at] == CALL {
                    self.calls += 1;
                    end_call(&buf[at + 5..at + 5 + len], &mut hands);
                }
                at += 5 + len;
            }
            self.takes.push(buf);
            if !hands.is_empty() {
                let _ = s.call(Call::HandIn(hands));
            }
            if !more {
                return;
            }
        }
    }

    fn until(&mut self, s: &Server, what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !what() {
            assert!(Instant::now() < end, "the server is late");
            if s.wait_wake(Duration::from_millis(5)) {
                self.turn(s);
            }
        }
    }
}

/// The takes of a line view, in order.
fn takes(view: &[u8]) -> Vec<Vec<u8>> {
    let (mut at, mut out) = (0, Vec::new());
    while at < view.len() {
        let filled = u64::from_le_bytes(view[at + 5..at + 13].try_into().unwrap());
        let k = view[at];
        at += 13;
        if k == kind::TAKE {
            let len = usize::try_from(filled).unwrap();
            out.push(view[at..at + len].to_vec());
            at += len;
        }
        assert_ne!(k, kind::READ, "no read was made");
    }
    out
}

/// One life of one server on `dir`: every take the main thread made.
fn life(dir: &Scratch, threads: Threads) -> Vec<Vec<u8>> {
    let (hosts, halts) = (ports(1), Halts::default());
    let o = member_opts(dir, &hosts, 0, kernel::Dials::default(), links::Dials::default(), &halts);
    let s = Server::start(Opts { threads, ..o }).unwrap();
    let mut t = Turns { room: Room::new(1 << 20), takes: Vec::new(), calls: 0 };
    let orders = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
    let leads = || s.stats().leads.iter().take(2).all(|l| l.load(Ordering::Acquire));
    t.until(&s, leads);
    let _ = s.call(Call::Listen { resource: orders, on: true, fields: vec![0] });
    let stop = Arc::new(AtomicBool::new(false));
    for (stream, writes) in [(0x11, 1_500), (0x22, 500)] {
        let o = load::Opts {
            calls: 20,
            rows: 64,
            spread: true,
            window: 4,
            ..load::Opts::new("shop", &hosts, "orders", stream)
        };
        let st = Arc::clone(&stop);
        let writer = thread::spawn(move || Load::new(o).run(writes, &st, true));
        let _ = s.call(Call::Fresh { resource: orders });
        t.until(&s, || writer.is_finished());
        writer.join().unwrap().unwrap();
    }
    let _ = s.call(Call::Close { resource: orders });
    t.turn(&s);
    assert!(s.stop(), "a clean stop");
    assert!(halts.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
    assert!(t.calls > 100, "{} calls ended", t.calls);
    t.takes
}

/// Each thread of the dir's one life replayed, then its line.
fn replayed(trace: &Trace) -> Result<(Vec<u8>, Option<String>), String> {
    let views = trace.lives.iter().map(|l| viewed(trace, l).map(Some)).collect::<Result<Vec<_>, String>>()?;
    line(&trace.lives, views)
}

/// Where each event of a tape begins, and one past the last.
fn starts(tape: &[u8]) -> Vec<usize> {
    let events = wire::tape::read(tape).unwrap().events;
    let head = tape.len() - events.len();
    let mut r = wire::Reader::new(events);
    let mut out = vec![head];
    while !r.is_done() {
        r.tape_event().unwrap();
        out.push(tape.len() - usize::try_from(r.left()).unwrap());
    }
    out
}

/// The views in one test: each replay switches every rule on for the whole
/// process.
#[test]
fn a_dirs_line_view_is_what_the_main_thread_was_given() {
    for threads in [Threads::One, Threads::Group] {
        let dir = Scratch::new();
        let given = life(&dir, threads);
        let trace = Trace::read(&RealDisk, dir.path()).unwrap();
        assert_eq!(trace.lives.len(), if threads == Threads::One { 1 } else { 3 }, "threads");
        let (view, end) = replayed(&trace).unwrap_or_else(|e| panic!("{threads:?}: {e}"));
        assert_eq!(end, None, "{threads:?}: a clean stop loses nothing");
        let seen = takes(&view);
        assert!(given.iter().any(|t| !t.is_empty()), "{threads:?}: takes that gave something");
        assert_eq!(seen.len(), given.len(), "{threads:?}: a take a take");
        for (k, (s, g)) in seen.iter().zip(&given).enumerate() {
            assert!(s == g, "{threads:?}: take {k} gave {} bytes, and its replay {}", g.len(), s.len());
        }
        if threads == Threads::Group {
            cut(trace, &seen);
        }
    }
}

/// Group 1's thread's tape cut before its last gather.
fn cut(mut trace: Trace, seen: &[Vec<u8>]) {
    let whole = trace.lives[2].tape.clone();
    let at = starts(&whole);
    let gather = |s: &&[usize]| matches!(wire::Reader::new(&whole[s[0]..]).tape_event(), Ok(Event::Hand(Hand::Gather)));
    let last = at.windows(2).rfind(gather).expect("a gather on the tape")[0];
    trace.lives[2].tape.truncate(last);
    let (view, end) = replayed(&trace).unwrap();
    let end = end.expect("the view says where it ends");
    assert!(end.starts_with("a tape of the life lost its end: the line view ends before input "), "{end}");
    let early = takes(&view);
    assert!(!early.is_empty() && early.len() < seen.len() && seen.starts_with(&early), "{} takes", early.len());
    // Cut right behind an earlier digest, every tape ends with one: red.
    let digest = at.windows(2).rfind(|s| whole[s[0]] == kind::DIGEST && s[1] <= last);
    trace.lives[2].tape.truncate(digest.expect("a digest before the last gather")[1]);
    let why = replayed(&trace).expect_err("every tape ends with a digest");
    assert!(why.contains("thread 2's tape holds no part for it"), "{why}");
}
