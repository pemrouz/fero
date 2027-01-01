//! A real life's line view held to what its main thread was given
//! (spec/SHELL.md 2.15): one server on loopback under `group` and under `one`, `load`
//! writing to and calling both groups, the test thread its main thread and keeping each
//! take's and each read's bytes. The dir's replay must give the same bytes,
//! call by call;
//! with a group thread's tape cut the view must end early and say so, and
//! be red where every tape still ends with a digest. A resource closed with
//! an answer still to take gives that answer its live place; and a dir
//! whose journal filled several segments replays whole.

mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::journal;
use ::io::kthread::Call;
use ::io::links;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Threads, Trace};
use common::client::{head, write_under};
use common::replay::{line, setting, viewed};
use common::server::{items, open, ports, Halts};
use common::srows::member_opts;
use common::Scratch;
use wire::ask::{AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{put_steps, Step};
use wire::line::{call, item};
use wire::slot::{part_group, slot_group, SLOT_MASK};
use wire::step::{flag, put_question, End};
use wire::tape::{kind, put_event, Event, Hand};
use wire::value::{put_value, Value};

/// Ends the call in a kind 2 item, a step, with an undefined value and no
/// write: its question, beside the others of its group.
fn end_call(item: &[u8], out: &mut BTreeMap<u16, Vec<u8>>) {
    let mut r = wire::Reader::new(item);
    let link = r.u32().unwrap();
    let (_verb, flags, len) = (r.u8().unwrap(), r.u8().unwrap(), r.u32().unwrap());
    let mut keys = wire::Keys::new();
    let a = wire::ask::ask(flags, r.take(u64::from(len)).unwrap(), &mut keys).unwrap();
    let mut undefined = Vec::new();
    put_value(&mut undefined, &Value::Undefined);
    let of = out.entry(slot_group(a.rows.slot(SLOT_MASK).unwrap())).or_default();
    put_question(of, (link, a.ask), flag::FIRST, Some(&End { code: 0, value: &undefined }), 0);
}

/// Call 6's form 1's operands: row `r` of each partition.
fn keys(partitions: &[&str]) -> Vec<u8> {
    let mut out = vec![u8::try_from(partitions.len()).unwrap()];
    for p in partitions {
        put_steps(&mut out, &[Step::Text(p), Step::Text("r")]);
    }
    out
}

/// The main thread: each take's and each read's bytes kept, each call ended.
struct Turns {
    room: Room,
    read_room: Room,
    /// What it reads after a take, while it is open.
    orders: Option<u64>,
    given: Given,
    calls: usize,
    /// How many takes gave a part of a resource's notices, which their room
    /// does not hold whole (SHELL 2.8).
    parts: usize,
}

/// What the main thread was given: the bytes of each take, each read and
/// each call 10.
#[derive(Default)]
struct Given {
    takes: Vec<Vec<u8>>,
    reads: Vec<Vec<u8>>,
    steps: Vec<Vec<u8>>,
}

impl Turns {
    /// Taking into `take` bytes, with no read.
    fn new(take: usize) -> Turns {
        let (room, read_room) = (Room::new(take), Room::new(16_384));
        Turns { room, read_room, orders: None, given: Given::default(), calls: 0, parts: 0 }
    }

    fn turn(&mut self, s: &Server) {
        loop {
            let a = s.call(Call::Take(std::mem::take(&mut self.room)));
            self.room = a.room.unwrap();
            let buf = self.room.filled(a.line).to_vec();
            let (of, mut ends) = (items(&buf), BTreeMap::new());
            for (_, call) in of.iter().filter(|i| i.0 == item::CALL) {
                self.calls += 1;
                end_call(call, &mut ends);
            }
            let more = of.last().is_some_and(|i| i.0 == item::MORE);
            // One item of notices with room for no more of its entries: the rest of them come next.
            self.parts += usize::from(matches!(of[..], [(item::NOTICES, _), (item::MORE, _)]));
            let gave = !buf.is_empty();
            self.given.takes.push(buf);
            if let Some(orders) = self.orders.filter(|_| gave) {
                // The count of rows, a pass from the first, four rows by their keys, which both
                // groups hold, and one alone (SHAPES 10.1 call 6, forms 4, 3 and 1).
                self.read(s, orders, 4, Vec::new());
                self.read(s, orders, 3, vec![0, 0]);
                self.read(s, orders, 1, keys(&["p0", "p1", "p2", "p3"]));
                self.read(s, orders, 1, keys(&["p3"]));
                for (group, asks) in ends {
                    let room = std::mem::take(&mut self.read_room);
                    let a = s.call(Call::Step { resource: orders, group, asks, room });
                    self.read_room = a.room.unwrap();
                    self.given.steps.push(self.read_room.filled(a.line).to_vec());
                }
            }
            if !more {
                return;
            }
        }
    }

    fn read(&mut self, s: &Server, resource: u64, form: u8, operands: Vec<u8>) {
        let room = std::mem::take(&mut self.read_room);
        let a = s.call(Call::Read { resource, form, operands, room });
        self.read_room = a.room.unwrap();
        self.given.reads.push(self.read_room.filled(a.line).to_vec());
    }

    /// Turns until its takes gave `n` items of kind `kind`.
    fn gives(&mut self, s: &Server, kind: u8, n: usize) {
        let end = Instant::now() + Duration::from_secs(30);
        while self.given.takes.iter().flat_map(|t| items(t)).filter(|i| i.0 == kind).count() < n {
            assert!(Instant::now() < end, "the server is late");
            if s.wait_wake(Duration::from_millis(5)) {
                self.turn(s);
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

/// The takes, the reads and the calls 10 of a line view, each in order.
fn given(view: &[u8]) -> Given {
    let (mut at, mut out) = (0, Given::default());
    while at < view.len() {
        let filled = u64::from_le_bytes(view[at + 5..at + 13].try_into().unwrap());
        let k = view[at];
        at += 13;
        let of = match k {
            kind::TAKE => &mut out.takes,
            kind::READ => &mut out.reads,
            kind::STEP => &mut out.steps,
            _ => continue,
        };
        let len = usize::try_from(filled).unwrap();
        of.push(view[at..at + len].to_vec());
        at += len;
    }
    out
}

/// One life of one server on `dir`: all the main thread was given.
fn life(dir: &Scratch, threads: Threads) -> Given {
    let (hosts, halts) = (ports(1), Halts::default());
    let o = member_opts(dir, &hosts, 0, kernel::Dials::default(), links::Dials::default(), &halts);
    let s = Server::start(Opts { threads, ..o }).unwrap();
    let orders = open(&s, "orders");
    if threads.most().is_some() {
        // A group of a second resource beside each of its own.
        open(&s, "stock");
    }
    let mut t = Turns::new(1 << 16);
    let leads = || s.stats().leads.iter().take(2).all(|l| l.load(Ordering::Acquire));
    t.until(&s, leads);
    let _ = s.call(Call::Listen { resource: orders, on: true, fields: vec![0] });
    t.orders = Some(orders);
    let half = |p: &str| part_group(p.as_bytes()) == 1;
    assert!(
        [true, false].iter().all(|h| ["p0", "p1", "p2", "p3"].iter().any(|p| half(p) == *h)),
        "rows of both groups"
    );
    let stop = Arc::new(AtomicBool::new(false));
    // Small rows into the small room, then rows of 2 KiB, whose notices need a wide one.
    for (stream, calls, bytes, room) in [(0x11, 20, 0, 300), (0x22, 0, 2_048, 1 << 16)] {
        t.room = Room::new(room);
        let o = load::Opts {
            calls,
            rows: 64,
            spread: true,
            window: 4,
            bytes,
            ..load::Opts::new("shop", &hosts, "orders", stream)
        };
        let st = Arc::clone(&stop);
        let writer = thread::spawn(move || Load::new(o).run(1_500, &st, true));
        let _ = s.call(Call::Fresh { resource: orders });
        t.until(&s, || writer.is_finished());
        writer.join().unwrap().unwrap();
    }
    // More in one go than the front's tape has room for in a second, however slow the box.
    for _ in 0..600 {
        t.read(&s, orders, 3, vec![0, 0]);
    }
    let _ = s.call(Call::Close { resource: orders });
    t.orders = None;
    t.turn(&s);
    assert!(s.stop(), "a clean stop");
    assert!(halts.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
    assert!(t.calls > 100, "{} calls ended", t.calls);
    assert!(t.parts > 0, "no take gave a part of its notices");
    t.given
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
    for threads in [Threads::One, Threads::Group, Threads::Shared(2)] {
        let dir = Scratch::new();
        let was = life(&dir, threads);
        let mut trace = Trace::read(&RealDisk, dir.path()).unwrap();
        assert_eq!(trace.lives.len(), if threads == Threads::One { 1 } else { 3 }, "threads");
        let word = match threads {
            Threads::One => "one",
            Threads::Group => "group",
            Threads::Shared(_) => "shared 2",
        };
        assert_eq!(setting(&trace.lives).as_deref(), Ok(word), "what `<E>.threads` says");
        // Files are read a piece of 1 MiB at a time (pick 12), so these take more than one.
        let rows: usize = trace.journals.iter().flat_map(|j| &j.2).map(Vec::len).sum();
        assert!(rows > 1 << 20 && trace.lives.iter().any(|l| l.tape.len() > 1 << 20), "{rows} bytes of rows");
        let (view, end) = replayed(&trace).unwrap_or_else(|e| panic!("{threads:?}: {e}"));
        assert_eq!(end, None, "{threads:?}: a clean stop loses nothing");
        let now = given(&view);
        let views =
            [("take", &now.takes, &was.takes), ("read", &now.reads, &was.reads), ("step", &now.steps, &was.steps)];
        for (what, now, was) in views {
            let some = was.iter().any(|t| !t.is_empty());
            assert!(some, "{threads:?}: a {what} that gave something");
            assert_eq!(now.len(), was.len(), "{threads:?}: a {what} a {what}");
            for (k, (s, g)) in now.iter().zip(was).enumerate() {
                assert!(s == g, "{threads:?}: {what} {k} gave {} bytes, and its replay {}", g.len(), s.len());
            }
        }
        if threads != Threads::One {
            told(&mut trace, &was);
        }
        match threads {
            Threads::One => {}
            Threads::Group => {
                named(&mut trace);
                cut(trace, &now.takes);
            }
            Threads::Shared(_) => {
                shared(&mut trace);
                cut(trace, &now.takes);
            }
        }
    }
}

/// The front's tape says what each call gave, its bytes as a tape keeps
/// them or left out for want of room (kind 30), and the replay holds it to
/// that.
fn told(trace: &mut Trace, was: &Given) {
    let whole = trace.lives[0].tape.clone();
    let at = starts(&whole);
    let says = |call: u8| -> Vec<(usize, usize)> {
        let of = |s: &&[usize]| matches!(wire::Reader::new(&whole[s[0]..]).tape_event(), Ok(Event::Gave { call: c, .. }) if c == call);
        at.windows(2).filter(of).map(|s| (s[0], s[1])).collect()
    };
    let (mut kept, mut left) = (0, 0);
    for (call, was) in [(call::TAKE, &was.takes), (call::READ, &was.reads), (call::STEP, &was.steps)] {
        let on = says(call);
        let gave: Vec<_> = was.iter().filter(|b| !b.is_empty()).collect();
        assert_eq!(on.len(), gave.len(), "call {call}: each that gave something");
        for (k, (&(from, to), b)) in on.iter().zip(gave).enumerate() {
            let [here, out] = [Some(&b[..]), None].map(|bytes| {
                let mut e = Vec::new();
                put_event(&mut e, &Event::Gave { call, gave: b.len() as u64, bytes });
                e
            });
            let says = &whole[from..to];
            assert!(says == here || says == out, "call {call}, {k}: the tape says {} bytes of {}", to - from, b.len());
            *(if says == here { &mut kept } else { &mut left }) += to - from;
        }
    }
    // The reads of whole rows of 2 KiB pass the room there is in a second.
    let room = ::io::tape::Dials::SHELL.window / 256;
    assert!(left > 0 && kept as u64 > room / 2 && (kept as u64) < room * 8, "{kept} bytes kept of {room} a second");
    assert!(!says(call::OPEN).is_empty(), "an open's number");
    let mut red = |tape: Vec<u8>, what: &str| {
        trace.lives[0].tape = tape;
        let why = replayed(trace).expect_err(what);
        assert!(why.contains("and the tape says otherwise"), "{what}: {why}");
    };
    let (from, to) = says(call::READ)[0];
    let mut other = whole.clone();
    other[to - 1] ^= 1;
    red(other, "a byte of a read's rows changed");
    red([&whole[..from], &whole[to..]].concat(), "no word of what a read gave");
    trace.lives[0].tape = whole;
}

/// A thread whose node record names a group its tape does not open, or
/// none, is not replayed, and says so.
fn named(trace: &mut Trace) {
    let mine = trace.lives[2].made.group.clone();
    let other = trace.lives[1].made.group.clone();
    assert_ne!(mine, other);
    for (group, said) in [(other, true), (String::from("none"), true), (mine, false)] {
        trace.lives[2].made.group = group;
        let why = viewed(trace, &trace.lives[2]).map(|_| ()).err().unwrap_or_default();
        assert_eq!(why.starts_with("its tape opens a group its node record"), said, "{why}");
    }
}

/// A shared thread's record names no group and says it is one, and its tape
/// opens one group of a resource at most.
fn shared(trace: &mut Trace) {
    let why = |t: &Trace, k: usize| viewed(t, &t.lives[k]).map(|_| ()).err().unwrap_or_default();
    let front = trace.lives[0].made.group.clone();
    trace.lives[0].made.group = "opened".into();
    assert!(
        why(trace, 0).starts_with("its node record says `group=opened` of thread 0 under `threads=shared`"),
        "{}",
        why(trace, 0)
    );
    trace.lives[0].made.group = front;
    trace.lives[1].made.group = "none".into();
    assert!(
        why(trace, 1).starts_with("its node record says `group=none` of thread 1 under `threads=shared`"),
        "{}",
        why(trace, 1)
    );
    trace.lives[1].made.group = "opened".into();
    assert_eq!(why(trace, 1), "");
    // The first open of thread 1's tape, its other group's behind it.
    let was = trace.lives[1].tape.clone();
    let at = starts(&was);
    let opens =
        |s: &&[usize]| matches!(wire::Reader::new(&was[s[0]..]).tape_event(), Ok(Event::Hand(Hand::Open { .. })));
    let one = at.windows(2).find(opens).expect("an open on the tape");
    let mut other = was[one[0]..one[1]].to_vec();
    // Its kind, its length, form 10, its flag (1, or 3 on group 0 where
    // it founds, spec/HEAL.md 2.3), the number, then the group: made the
    // other group's open, it founds nothing.
    assert!(other[1] < 128 && other[2] == 10 && matches!(other[3], 1 | 3) && other[4] < 128, "{other:?}");
    other[3] = 1;
    other[5] ^= 1;
    trace.lives[1].tape = [&was[..one[1]], &other, &was[one[1]..]].concat();
    assert_eq!(why(trace, 1), "its tape opens both groups of a resource on one shared thread");
    trace.lives[1].tape = was;
    // A record of another setting beside its life's own.
    let threads = std::mem::replace(&mut trace.lives[2].made.threads, Threads::Group);
    let why = setting(&trace.lives).expect_err("two settings");
    assert_eq!(why, "life 1: threads 0 and 2 were made under two settings");
    // A life seated on more threads than its record says share: its replay looks for each open on another.
    for l in &mut trace.lives {
        l.made.threads = Threads::Shared(3);
    }
    let why = replayed(trace).expect_err("a seat its record's setting does not give");
    assert!(why.contains("next part does not open group"), "{why}");
    for l in &mut trace.lives {
        l.made.threads = threads;
    }
}

/// Group 1's thread's tape cut before its last gather that a take took: a
/// take made ahead may end the tape untaken (spec/RECORDER.md 2.6).
fn cut(mut trace: Trace, seen: &[Vec<u8>]) {
    let whole = trace.lives[2].tape.clone();
    let at = starts(&whole);
    let hand =
        |s: &&[usize], h: Hand<'_>| wire::Reader::new(&whole[s[0]..]).tape_event().is_ok_and(|e| e == Event::Hand(h));
    let taken = at.windows(2).rfind(|s| hand(s, Hand::Taken)).expect("a take taken on the tape")[0];
    // No digest right before it: every tape would end with one.
    let cuts = |s: &&[usize]| s[1] < taken && whole[s[0]] != kind::DIGEST && hand(&&s[1..], Hand::Gather);
    let last = at.windows(3).rfind(cuts).expect("a gather on the tape")[1];
    trace.lives[2].tape.truncate(last);
    let (view, end) = replayed(&trace).unwrap();
    let end = end.expect("the view says where it ends");
    assert!(end.starts_with("a tape of the life lost its end: the line view ends before input "), "{end}");
    let early = given(&view).takes;
    assert!(!early.is_empty() && early.len() < seen.len() && seen.starts_with(&early), "{} takes", early.len());
    // Cut right behind an earlier digest, every tape ends with one: red.
    let digest = at.windows(2).rfind(|s| whole[s[0]] == kind::DIGEST && s[1] <= last);
    trace.lives[2].tape.truncate(digest.expect("a digest before the last gather")[1]);
    let why = replayed(&trace).expect_err("every tape ends with a digest");
    assert!(why.contains("thread 2's tape holds no part for it"), "{why}");
}

/// An own ask on local link 0: a write of row `r` of partition `p` of `name`.
fn own_ask(out: &mut Vec<u8>, ask: u64, name: &str, p: &str) {
    out.extend_from_slice(&[0; 4]);
    let check = Some(Check { name, version: 1, incarnation: 0 });
    let head = AskHead { check, ..head(ask, AskKind::Write, 0, 1, NO_PATH, 1) };
    write_under(out, &head, &[p, "r"], Some(&Value::Int(1)), Guard::None);
}

/// A resource closed with an own ask's answer not yet taken, beside
/// another's answer: the takes give both in the order the replay does. The
/// hub's merge reads the closed resource's thread as one with no resource.
#[test]
fn a_closed_resources_answer_keeps_its_place() {
    let dir = Scratch::new();
    let (hosts, halts) = (ports(1), Halts::default());
    let o = member_opts(&dir, &hosts, 0, kernel::Dials::default(), links::Dials::default(), &halts);
    let s = Server::start(Opts { threads: Threads::Group, ..o }).unwrap();
    let mut t = Turns::new(1 << 16);
    let (_, totals) = (open(&s, "orders"), open(&s, "totals"));
    t.gives(&s, item::LEADERSHIP, 4);
    let p = (0..).map(|i| format!("p{i}")).find(|p| part_group(p.as_bytes()) == 0).unwrap();
    let mut asks = Vec::new();
    own_ask(&mut asks, 1, "totals", &p);
    own_ask(&mut asks, 2, "orders", &p);
    let _ = s.call(Call::HandIn(asks));
    let _ = s.call(Call::Close { resource: totals });
    // Both answers wait on their threads by then, so one take gathers them.
    thread::sleep(Duration::from_millis(300));
    t.turn(&s);
    let both = |buf: &Vec<u8>| items(buf).iter().filter(|i| i.0 == item::ANSWERS).count() == 2;
    assert!(t.given.takes.iter().any(both), "one take with both answers");
    assert!(s.stop(), "a clean stop");
    let (view, end) = replayed(&Trace::read(&RealDisk, dir.path()).unwrap()).unwrap();
    assert_eq!(end, None);
    assert_eq!(given(&view).takes, t.given.takes);
}

/// A life whose journal filled several segments, each with room left at its
/// end, and the life after it: every row is read, so both replay.
#[test]
fn a_dir_of_several_journal_segments_replays() {
    let (dir, hosts) = (Scratch::new(), ports(1));
    let segments = || {
        // Every start's segments, `<word>-<chain>` in `data/#log/`.
        let folder = std::fs::read_dir(dir.path().join("data").join("#log")).unwrap();
        let segment = |n: &str| n.get(16..17) == Some("-") && n[17..].parse::<u64>().is_ok();
        folder.filter(|f| segment(&f.as_ref().unwrap().file_name().to_string_lossy())).count()
    };
    for n in 0..2u64 {
        let halts = Halts::default();
        let mut o = member_opts(&dir, &hosts, 0, kernel::Dials::default(), links::Dials::default(), &halts);
        o.journal = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4_096, cap: 1 << 20, ..o.journal };
        let s = Server::start(Opts { threads: Threads::Group, ..o }).unwrap();
        open(&s, "orders");
        let mut t = Turns::new(1 << 20);
        t.gives(&s, item::LEADERSHIP, 2);
        let o =
            load::Opts { window: 8, bytes: 8_192, spread: true, ..load::Opts::new("shop", &hosts, "orders", 0x31 + n) };
        let stop = Arc::new(AtomicBool::new(n == 1));
        let st = Arc::clone(&stop);
        let writer = thread::spawn(move || Load::new(o).run(60_000, &st, true));
        if n == 0 {
            // Three with rows, and the spare made after them.
            t.until(&s, || segments() > 3);
            stop.store(true, Ordering::Release);
        }
        t.until(&s, || writer.is_finished());
        writer.join().unwrap().unwrap();
        assert!(s.stop(), "a clean stop");
    }
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    // Each start's own lines begin at chain 1; life 2's take read life 1's
    // rows of the table (spec/DISK.md 2.3).
    let [(_, first, _), (_, next, _)] = &trace.journals[..] else { panic!("two folders") };
    assert_eq!((*first, *next), (1, 1), "each start's own chain numbers");
    assert!(trace.taken(2).iter().all(|(_, rows, _)| !rows.is_empty()), "life 2's take read life 1's rows");
    for l in &trace.lives {
        assert!(viewed(&trace, l).is_ok(), "life {} thread {}", l.epoch, l.thread);
    }
}

/// Two servers of one root, the older one taking the table the younger let
/// go, then taking it again above a hold made by hand: `start` names the
/// younger's lines before the older's, and the older's own from before the
/// loss among the lines read after it. Both lives replay.
#[test]
fn a_table_taken_from_a_younger_start_and_taken_again_replays() {
    taken_again_replays(Threads::Group, "orders");
    taken_again_replays(Threads::One, "orders");
    // One of fero's own, as `#sessions` is.
    taken_again_replays(Threads::Group, "#tasks");
}

fn taken_again_replays(threads: Threads, table: &str) {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let server = || {
        let hosts = ports(1);
        let o = member_opts(&dir, &hosts, 0, kernel::Dials::default(), links::Dials::default(), &halts);
        (Server::start(Opts { threads, ..o }).unwrap(), hosts)
    };
    let (older, younger) = (server(), server());
    let mut t = Turns::new(1 << 20);
    let mut writes = |(s, hosts): &(Server, Vec<String>), stream: u64| {
        let o = load::Opts { window: 8, spread: true, ..load::Opts::new("shop", hosts, table, stream) };
        let writer = thread::spawn(move || Load::new(o).run(300, &AtomicBool::new(false), true));
        t.until(s, || writer.is_finished());
        writer.join().unwrap().unwrap();
    };
    open(&younger.0, table);
    writes(&younger, 1);
    assert!(younger.0.stop(), "a clean stop");
    open(&older.0, table);
    writes(&older, 2);
    let line = "fero-hold 1 word=00000000000000aa made=1700000000000000000\n";
    let holds = dir.path().join("data").join(table).join("0");
    std::fs::write(holds.join("hold-3"), line).unwrap();
    writes(&older, 3);
    assert!(older.0.stop(), "a clean stop");
    assert!(holds.join("hold-4").exists(), "the older start never took the table again");
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    for l in &trace.lives {
        assert_eq!(viewed(&trace, l).err(), None, "{threads:?} {table}, life {} thread {}", l.epoch, l.thread);
    }
}
