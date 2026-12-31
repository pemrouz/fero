//! Groups that share a fixed number of kernel threads, on real queues,
//! sockets and dirs (spec/SHELL.md 2.15).
//!
//! `every_row_of_a_thread_a_group_*` runs the rows of a thread a group
//! (`common/grows.rs`) with two resources beside `orders`, so each thread
//! holds groups of several. The others open, close and open again
//! resources whose groups cross on the threads, and `three_servers_*` runs
//! three `bare` processes, each with a number of threads of its own.
//! `IO_GROUP_ROW=<name>` runs that one row of the first.

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::kthread::Call;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server, SHARED_PIECE};
use ::io::tape::{Threads, Trace};
use wire::answer::{DONE, WRONG_CLUSTER};
use wire::ask::{AskHead, AskKind, Check, Guard, NO_PATH};
use wire::code::CONFLICT;
use wire::line::item;
use wire::tape::Event;
use wire::version::Version;

use common::bare::{cluster_up, logs, read_back, tokens, until, Draw, Proc, PROJECT};
use common::client::{call_under, head, int, part, sealed, write_under, Client};
use common::grows::{opts, red_rows, root_end};
use common::replay::{replay_dir, Replayed};
use common::scratch::founded;
use common::server::{halted, open, ports, take, turn_all, Halts};
use common::Scratch;

#[test]
fn every_row_of_a_thread_a_group_holds_on_two_shared_threads() {
    rows_on(2);
}

#[test]
fn every_row_of_a_thread_a_group_holds_on_four_shared_threads() {
    rows_on(4);
}

fn rows_on(t: u64) {
    let only = std::env::var("IO_GROUP_ROW").ok();
    let red = red_rows(Threads::Shared(t), only.as_deref());
    assert!(red.is_empty(), "red rows on {t} threads:\n{}", red.join("\n"));
}

/// A server of one that places its groups as `threads` says.
fn start(dir: &Scratch, hosts: &[String], threads: Threads, halts: &Halts) -> Server {
    Server::start(Opts { threads, ..opts(dir, hosts, 0, halts) }).unwrap()
}

fn close(s: &Server, number: u64) {
    let _ = s.call(Call::Close { resource: number });
}

/// A frame of one write, ask `ask` and number `number` of stream `stream`,
/// of row `row` in a partition of `resource`'s group `g`, which must not be
/// there when `new`.
fn write(resource: &str, ask: u64, (stream, number): (u64, u64), (g, row): (u16, &str), new: bool) -> Vec<u8> {
    let mut m = Vec::new();
    let check = Some(Check { name: resource, version: 1, incarnation: 0 });
    let h = AskHead { check, ..head(ask, AskKind::Write, stream, number, NO_PATH, 1) };
    let guard = if new { Guard::Version(Version::ZERO) } else { Guard::None };
    write_under(&mut m, &h, &[&part(g), row], Some(&int(ask)), guard);
    sealed(&m)
}

/// Sends the frame `f` gives for a fresh ask number and turns until it is
/// answered: its code. Sent again while the answer is "not now" (140 to
/// 142): the group has no leader yet.
fn told(s: &Server, c: &mut Client, room: &mut Room, ask: &mut u64, f: impl Fn(u64) -> Vec<u8>) -> u8 {
    loop {
        *ask += 1;
        let n = *ask;
        c.send(&f(n));
        assert!(turn_all(&[s], room, 10_000, || !c.codes(n).is_empty()), "ask {n} answered: {:?}", c.ended());
        match c.codes(n)[0] {
            140..=142 => thread::sleep(Duration::from_millis(5)),
            code => return code,
        }
    }
}

/// Turns by hand until `what` holds of the items taken since the call,
/// each its kind and its body; those items.
fn taken(s: &Server, room: &mut Room, why: &str, what: impl Fn(&[(u8, Vec<u8>)]) -> bool) -> Vec<(u8, Vec<u8>)> {
    let mut all = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while !what(&all) {
        assert!(Instant::now() < end, "{why}: not in 20 seconds; {} items", all.len());
        let _ = s.wait_wake(Duration::from_millis(5));
        loop {
            let mut items = take(s, room);
            let more = items.last().is_some_and(|i| i.0 == item::MORE);
            all.append(&mut items);
            if !more {
                break;
            }
        }
    }
    all
}

/// The numbers the items of kind `kind` begin with.
fn named_by(items: &[(u8, Vec<u8>)], kind: u8) -> BTreeSet<u64> {
    items.iter().filter(|i| i.0 == kind).map(|i| wire::Reader::new(&i.1).varint().unwrap()).collect()
}

/// Each resource just opened is told (kind 10), and a fresh point of each
/// is reached (kind 12, its byte 0): asked again while a group has no
/// leader, which ends a point at once.
fn opened(s: &Server, room: &mut Room, numbers: &[u64]) {
    let all: BTreeSet<u64> = numbers.iter().copied().collect();
    let _ = taken(s, room, "each open told", |items| named_by(items, item::OPENED).is_superset(&all));
    for &n in numbers {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let point = s.call(Call::Fresh { resource: n }).line;
            let items = taken(s, room, "a point ended", |items| named_by(items, item::FRESH).contains(&point));
            let reached = |i: &(u8, Vec<u8>)| i.0 == item::FRESH && i.1.last() == Some(&0);
            if items.iter().any(|i| reached(i) && wire::Reader::new(&i.1).varint().unwrap() == point) {
                break;
            }
            assert!(Instant::now() < end, "no point of resource {n} is reached");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Opens each of `names` once the one before it is placed, so the threads
/// each takes follow the order of the names: an open is placed when its
/// take ends, and takes end in any order (spec/DISK.md 2.10).
fn opened_in_turn(s: &Server, room: &mut Room, names: &[&str]) -> Vec<u64> {
    let mut numbers = Vec::new();
    for name in names {
        let n = open(s, name);
        opened(s, room, &[n]);
        numbers.push(n);
    }
    numbers
}

/// Each kernel thread's `node-1-<k>` in the dir.
fn node_records(dir: &Path) -> Vec<String> {
    let trace = Trace::read(&RealDisk, dir).unwrap();
    trace.lives.iter().map(|l| l.made.line()).collect()
}

/// R2: three resources on two threads, opened, closed and opened again.
#[test]
fn three_resources_open_close_and_open_again_on_two_threads() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    let mut room = Room::new(1 << 20);
    let names = ["a", "b", "c"];
    // Each open is placed at the take after its id is named (HEAL 2.3).
    let numbers = opened_in_turn(&s, &mut room, &names);
    assert_eq!(numbers, [1, 2, 3]);
    // A home thread does a little more, so the second resource's is the
    // other one, and the third's groups go as the first's.
    let seats: Vec<_> = numbers.iter().map(|&n| s.seats(n)).collect();
    assert_eq!(seats, [Some([1, 2]), Some([2, 1]), Some([1, 2])]);
    assert_eq!(open(&s, "b"), 2, "a name open already keeps its number");
    let named = |names: &[(&str, u16)]| -> String {
        // Each thread's groups rise by number, each named by its founded id
        // (HEAL 2.3).
        let hex = |n: &str| founded(dir.path(), "shop", n).iter().map(|b| format!("{b:02x}")).collect::<String>();
        names.iter().map(|(n, g)| format!("{}:{g}", hex(n))).collect::<Vec<_>>().join(",")
    };
    let views = |s: &Server| s.views().into_iter().map(|v| v.group).collect::<Vec<_>>();
    assert_eq!(
        views(&s),
        ["none".into(), named(&[("a", 0), ("b", 1), ("c", 0)]), named(&[("a", 1), ("b", 0), ("c", 1)])]
    );

    // A row in each group of each, then `b` closes.
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    let mut say = |s: &Server, room: &mut Room, name: &str, stream: u64, number: u64, g: u16, new: bool| {
        told(s, &mut c, room, &mut ask, |n| write(name, n, (stream, number), (g, "r"), new))
    };
    for (i, name) in (0u64..).zip(names) {
        for g in [0u16, 1] {
            assert_eq!(say(&s, &mut room, name, 10 + 2 * i + u64::from(g), 1, g, true), DONE, "{name} {g}");
        }
    }
    // The front publishes resource 1's copies, and none of the others its
    // threads hold: the other whose founded id is lowest (`c` when `a`'s
    // is), and its group 0 goes on alone.
    let applied = |s: &Server| s.stats().applied[0].load(Ordering::Acquire);
    let _ = turn_all(&[&s], &mut room, 50, || false);
    let before = applied(&s);
    assert!(before > 0);
    let lowest = (1u64..).zip(names).min_by_key(|(_, n)| founded(dir.path(), "shop", n)).unwrap();
    let (i, other) = if lowest.1 == "a" { (2, "c") } else { (lowest.0 - 1, lowest.1) };
    for n in 2..8 {
        assert_eq!(say(&s, &mut room, other, 10 + 2 * i, n, 0, false), DONE);
    }
    let _ = turn_all(&[&s], &mut room, 50, || false);
    assert_eq!(applied(&s), before, "`a`'s group 0 took no write");
    close(&s, 2);
    assert_eq!(s.seats(2), None);
    assert_eq!(views(&s)[1..], [named(&[("a", 0), ("c", 0)]), named(&[("a", 1), ("c", 1)])]);
    assert_eq!(say(&s, &mut room, "b", 12, 2, 0, false), WRONG_CLUSTER, "`b` is closed");
    assert_eq!(say(&s, &mut room, "a", 10, 2, 0, false), DONE, "`a` is open");
    // Opened again: a new number, the same threads, its rows back.
    let again = open(&s, "b");
    assert_eq!((again, s.seats(again)), (4, Some([2, 1])));
    opened(&s, &mut room, &[again]);
    for g in [0u16, 1] {
        assert_eq!(say(&s, &mut room, "b", 20 + u64::from(g), 1, g, true), CONFLICT, "`b`'s row in group {g} is back");
    }

    // A close gives its place back: `a` and `c` have their home on thread
    // 1 and `b` on thread 2, so the next one's is there.
    let d = open(&s, "d");
    opened(&s, &mut room, &[d]);
    assert_eq!(s.seats(d), Some([2, 1]));
    close(&s, d);
    // The first resource closed and opened again is the one published.
    close(&s, 1);
    let first = open(&s, "a");
    opened(&s, &mut room, &[first]);
    let _ = turn_all(&[&s], &mut room, 50, || false);
    let before = applied(&s);
    assert_eq!(say(&s, &mut room, "a", 10, 3, 0, false), DONE);
    assert!(turn_all(&[&s], &mut room, 5_000, || applied(&s) > before), "`a`'s state stands at {before}");

    // Many opens and closes leave no thread and no entry behind.
    for i in 0..30 {
        let n = open(&s, &format!("x{}", i % 7));
        close(&s, n);
    }
    let left = || s.views().iter().map(|v| v.stats.routes.load(Ordering::Acquire)).collect::<Vec<_>>();
    assert!(turn_all(&[&s], &mut room, 5_000, || left() == [0, 3, 3]), "each thread's table holds {:?}", left());
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    let records = node_records(dir.path());
    assert_eq!(records.len(), 3, "a front and two threads");
    for (k, r) in records.iter().enumerate() {
        let group = if k == 0 { "none" } else { "opened" };
        assert!(r.contains(&format!(" thread={k} group={group} threads=shared cores=2 ")), "{r}");
    }
    assert_same(dir.path(), false);
}

/// R3: a root call taken, then another resource of its thread closed: its
/// end still finds its thread.
#[test]
fn a_root_call_ends_after_another_resource_of_its_thread_closed() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    let mut room = Room::new(1 << 20);
    let first = opened_in_turn(&s, &mut room, &["a", "b", "c"])[0];
    assert_eq!(s.seats(3), Some([1, 2]), "`c`'s home thread holds `a`'s group 0 too");
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    // Numbered 0, as a call with no row is.
    let check = Some(Check { name: "c", version: 1, incarnation: 0 });
    let h = AskHead { check, ..head(1, AskKind::Call, 7, 0, NO_PATH, 0) };
    call_under(&mut m, &h);
    c.send(&sealed(&m));
    // Taken by hand, so the close comes between the call and its end.
    let mut hands = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while hands.is_empty() && Instant::now() < end {
        let _ = s.wait_wake(Duration::from_millis(5));
        for (_, call) in take(&s, &mut room).iter().filter(|i| i.0 == 2) {
            hands.extend(root_end(u32::from_le_bytes(call[..4].try_into().unwrap()), 1));
        }
    }
    assert!(!hands.is_empty(), "the call is taken");
    close(&s, first);
    let _ = s.call(Call::HandIn(hands));
    assert!(turn_all(&[&s], &mut room, 10_000, || !c.codes(1).is_empty()), "the call's end finds no way back");
    assert_eq!(c.codes(1), [DONE]);
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
}

/// Each kernel thread of each life in the dir replays `same`, with some
/// inputs; but for a life killed with `SIGKILL`, any but the last when
/// `killed`, whose tape on disk may hold none.
fn assert_same(dir: &Path, killed: bool) {
    let trace = Trace::read(&RealDisk, dir).unwrap();
    let last = trace.lives.last().unwrap().epoch;
    for ((epoch, r), life) in replay_dir(dir).unwrap().iter().zip(&trace.lives) {
        let least = u64::from(!killed || *epoch == last);
        assert!(matches!(r, Replayed::Same(n) if *n >= least), "life {epoch} thread {}: {r:?}", life.thread);
    }
}

/// `n` writes to each resource named, each by a `load` of its own, while
/// the test thread turns.
fn writes(s: &Server, room: &mut Room, hosts: &[String], names: &[&str], n: u64, stream: u64) {
    let writers: Vec<_> = (0u64..)
        .zip(names)
        .map(|(i, name)| {
            let mut o = load::Opts::new("shop", hosts, name, stream + i);
            o.bytes = 400;
            thread::spawn(move || Load::new(o).run(n, &AtomicBool::new(false), true))
        })
        .collect();
    assert!(turn_all(&[s], room, 30_000, || writers.iter().all(thread::JoinHandle::is_finished)), "the loads end");
    for w in writers {
        w.join().unwrap().unwrap();
    }
}

/// R4: a dir of two lives, the first on two threads and the second on
/// three, with resources crossed on them and one closed and opened again
/// between writes: each thread's tape replays `same` from the dir alone.
/// The second life's restores were stepped in pieces of at most 64 KiB.
#[test]
fn lives_on_shared_threads_replay_the_same() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    for name in ["a", "b", "c"] {
        open(&s, name);
    }
    writes(&s, &mut room, &hosts, &["a", "b", "c"], 400, 0x100);
    close(&s, 2);
    writes(&s, &mut room, &hosts, &["a", "c"], 200, 0x200);
    open(&s, "b");
    writes(&s, &mut room, &hosts, &["a", "b", "c"], 200, 0x300);
    assert!(s.stop(), "a clean stop");
    // The next life, on another number of threads and in another order.
    let s = start(&dir, &hosts, Threads::Shared(3), &halts);
    let numbers = ["c", "a", "b"].map(|name| open(&s, name));
    assert_eq!(s.views().len(), 4, "a front and three threads");
    // `a`'s home is a thread made after the two that were there.
    opened(&s, &mut room, &numbers);
    listened(&s, &mut room, &hosts, ("a", numbers[1]));
    let on: BTreeSet<[u64; 2]> = (1..=3).filter_map(|n| s.seats(n)).collect();
    assert!(on.len() == 3 && on.iter().all(|t| t[0] != t[1]), "{on:?}");
    writes(&s, &mut room, &hosts, &["a", "b", "c"], 200, 0x400);
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_same(dir.path(), false);
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    let bytes: u64 = trace.rows(1).unwrap().iter().map(|r| r.len() as u64).sum();
    let pieces: usize = trace
        .lives
        .iter()
        .filter(|l| l.epoch == 2)
        .map(|l| {
            let read = wire::tape::read(&l.tape).unwrap();
            read.iter().filter(|e| matches!(e, Event::Boot { .. })).count()
        })
        .sum();
    // The six groups' own rows; a piece may end short of its cap by a row.
    assert!(bytes > 8 * SHARED_PIECE, "only {bytes} bytes to restore");
    assert!(pieces as u64 >= bytes / SHARED_PIECE, "{pieces} pieces for {bytes} bytes");
}

/// The rows of both groups of a resource are listened to: a row written
/// again gives a notice with its bytes before (bit 2 of its flags) for each
/// group.
fn listened(s: &Server, room: &mut Room, hosts: &[String], (name, number): (&str, u64)) {
    // Whole rows: a count of 0 fields.
    let _ = s.call(Call::Listen { resource: number, on: true, fields: vec![0] });
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    let id = founded(s.folder().parent().and_then(Path::parent).unwrap(), "shop", name);
    for g in [0u16, 1] {
        let before = |i: &(u8, Vec<u8>)| {
            i.0 == item::NOTICES && i.1[..16] == id && i.1[16..18] == g.to_le_bytes() && i.1[18] & 4 != 0
        };
        for n in 1..=3 {
            assert_eq!(
                told(s, &mut c, room, &mut ask, |a| write(name, a, (90 + u64::from(g), n), (g, "l"), false)),
                DONE
            );
        }
        c.send(&write(name, 1_000 + u64::from(g), (90 + u64::from(g), 4), (g, "l"), false));
        let _ = taken(s, room, "a notice with the row before", |items| items.iter().any(before));
    }
    let _ = s.call(Call::Listen { resource: number, on: false, fields: vec![0] });
}

/// R9: a resource closed and opened again while its writes are on their
/// way to the log, beside another whose rows are on the same threads: the
/// restore waits for the thread's last row, each open is told, and every
/// write answered `done` is there.
#[test]
fn a_reopen_behind_writes_on_their_way_loses_none() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    open(&s, "b");
    let mut a = open(&s, "a");
    opened(&s, &mut room, &[a]);
    // Rows of `b` first, so each thread's own numbers run ahead of `a`'s.
    writes(&s, &mut room, &hosts, &["b"], 200, 0x700);
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    for round in 0..40u64 {
        let asks = || s.views().iter().map(|v| v.stats.asks.load(Ordering::Acquire)).sum::<u64>();
        let from = asks();
        for n in 1..=40u64 {
            ask += 1;
            let g = u16::try_from(n % 2).unwrap();
            c.send(&write("a", ask, (0x800 + 2 * round + u64::from(g), n.div_ceil(2)), (g, &format!("r{ask}")), true));
        }
        let end = Instant::now() + Duration::from_secs(10);
        while asks() < from + 30 {
            assert!(Instant::now() < end, "round {round}: the writes come");
            std::hint::spin_loop();
        }
        close(&s, a);
        a = open(&s, "a");
        opened(&s, &mut room, &[a]);
        assert!(halted(&halts).is_empty(), "round {round}: {:?}", halted(&halts));
    }
    let _ = turn_all(&[&s], &mut room, 200, || false);
    let done: Vec<u64> = (1..=ask).filter(|&n| c.codes(n) == [DONE]).collect();
    assert!(done.len() > 40, "only {} writes were answered `done`", done.len());
    let mut c = Client::new(&hosts[0]);
    let mut n = 0;
    for w in done.iter().step_by(7) {
        let g = u16::try_from(((w - 1) % 40 + 1) % 2).unwrap();
        let row = format!("r{w}");
        let code = told(&s, &mut c, &mut room, &mut n, |a| write("a", a, (0x9000 + w, 1), (g, &row), true));
        assert_eq!(code, CONFLICT, "write {w}, answered `done`, is not there");
    }
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_same(dir.path(), false);
}

/// Two resources share one of three threads, and each has its other group
/// on a thread of its own. Both close and open again while the first one's
/// other thread is held, so its restore waits for its pair and the second
/// one's overtakes it at the reader: each restore still gets its own rows,
/// and every write is there (spec/SHELL.md 2.15).
#[test]
fn a_restore_that_overtakes_another_of_its_thread_gives_each_its_own_rows() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let s = start(&dir, &hosts, Threads::Shared(3), &halts);
    let mut numbers = ["a", "b"].map(|name| open(&s, name));
    opened(&s, &mut room, &numbers);
    let [a, b] = numbers.map(|n| s.seats(n).unwrap());
    let shared = *a.iter().find(|t| b.contains(t)).expect("three threads for four groups");
    let other = *a.iter().find(|&&t| t != shared).unwrap();
    assert!(!b.contains(&other), "{a:?} {b:?}");
    // Ten rows in each group of each.
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    let mut each = |s: &Server, room: &mut Room, stream: u64, want: u8| {
        for (k, name) in (0u64..).zip(["a", "b"]) {
            for g in [0u16, 1] {
                for n in 1..=10u64 {
                    let row = format!("r{n}");
                    // A stream of its own: a refused write holds its stream's next.
                    let at = (stream + 40 * k + 20 * u64::from(g) + n, 1);
                    let code = told(s, &mut c, room, &mut ask, |a| write(name, a, at, (g, &row), true));
                    assert_eq!(code, want, "row {row} of `{name}`'s group {g}");
                }
            }
        }
    };
    each(&s, &mut room, 0x100, DONE);
    let held = Arc::clone(&s.views()[usize::try_from(other).unwrap()].stats);
    held.gap.store(1, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while held.gap.load(Ordering::Acquire) != 2 {
        assert!(Instant::now() < end, "thread {other} never held");
        thread::sleep(Duration::from_millis(1));
    }
    for n in numbers {
        close(&s, n);
    }
    numbers = ["a", "b"].map(|name| open(&s, name));
    assert_eq!(numbers.map(|n| s.seats(n).unwrap()), [a, b], "the same threads again");
    opened(&s, &mut room, &numbers[1..]);
    assert_eq!(held.gap.swap(0, Ordering::AcqRel), 2, "`b` opened while thread {other} was held");
    opened(&s, &mut room, &numbers[..1]);
    each(&s, &mut room, 0x200, CONFLICT);
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_same(dir.path(), false);
}

/// R7: a resource of over 1,000 pieces, each one row, opens beside a flood
/// on each of its threads: the pieces and the asks take turns
/// (spec/SHELL.md 2.15). Each flood is of one group, on one thread, so one
/// thread's asks never wait in a client's window behind the other's.
#[test]
fn a_large_open_and_a_flood_beside_it_take_turns() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    open(&s, "big");
    let mut o = load::Opts::new("shop", &hosts, "big", 0x5eed);
    (o.bytes, o.window, o.rows, o.spread) = (4_000, 16, 200, true);
    let w = thread::spawn(move || Load::new(o).run(3_000, &AtomicBool::new(false), true));
    assert!(turn_all(&[&s], &mut room, 60_000, || w.is_finished()), "the load ends");
    w.join().unwrap().unwrap();
    assert!(s.stop(), "a clean stop");

    let mut o = opts(&dir, &hosts, 0, &halts);
    (o.threads, o.journal.piece) = (Threads::Shared(2), 1);
    let s = Server::start(o).unwrap();
    let busy = ["busy", "bees"];
    let numbers = busy.map(|name| open(&s, name));
    opened(&s, &mut room, &numbers);
    let homes = numbers.map(|n| s.seats(n).unwrap()[0]);
    assert_ne!(homes[0], homes[1], "their groups 0 are on one thread");
    let stop = Arc::new(AtomicBool::new(false));
    let flood: Vec<_> = (0..4)
        .map(|i| {
            let mut o = load::Opts::new("shop", &hosts, busy[i % 2], 0x1000 + i as u64);
            (o.window, o.frame) = (65_536, 1);
            let st = Arc::clone(&stop);
            thread::spawn(move || Load::new(o).run(u64::MAX, &st, false))
        })
        .collect();
    let asks = || s.views().iter().skip(1).map(|v| v.stats.asks.load(Ordering::Acquire)).min().unwrap();
    assert!(turn_all(&[&s], &mut room, 30_000, || asks() > 10_000), "the flood comes");
    let big = open(&s, "big");
    let _ = taken(&s, &mut room, "`big` told open", |items| named_by(items, item::OPENED).contains(&big));
    let most: Vec<u64> = s.views().iter().map(|v| v.stats.pieces.load(Ordering::Acquire)).collect();
    stop.store(true, Ordering::Release);
    assert!(turn_all(&[&s], &mut room, 30_000, || flood.iter().all(thread::JoinHandle::is_finished)), "it ends");
    for w in flood {
        w.join().unwrap().unwrap();
    }
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_eq!(most, [0, 1, 1], "the most pieces in a row on each thread with something waiting");
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    for l in trace.lives.iter().filter(|l| l.epoch == 2 && l.thread > 0) {
        // The asks between each piece of `big` and the next.
        let (mut opens, mut between, mut asks) = (0, Vec::new(), None);
        for e in wire::tape::read(&l.tape).unwrap().iter() {
            match e {
                Event::Hand(wire::tape::Hand::Open { .. }) => opens += 1,
                Event::Boot { .. } if opens == 3 => between.extend(asks.replace(0)),
                Event::Frame { .. } | Event::Part { .. } => asks = asks.map(|n| n + 1),
                _ => {}
            }
        }
        let (n, sum): (usize, usize) = (between.len(), between.iter().sum());
        assert!(n > 500, "thread {}: {n} pieces, under half of 1,000", l.thread);
        assert!(sum > 0, "thread {}: no ask was stepped between {n} pieces", l.thread);
        assert!(sum < 64 * n, "thread {}: {sum} asks between {n} pieces", l.thread);
    }
}

/// S11: a server of 40 resources on two threads, more copies on each than
/// one turn of its Raft ticks holds: all of them lead, three are written
/// and closed ones leave their turns, and each thread's tape replays `same`.
#[test]
fn forty_resources_on_two_threads_replay_the_same() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    let names: Vec<String> = (0..40).map(|i| format!("r{i}")).collect();
    let numbers: Vec<u64> = names.iter().map(|n| open(&s, n)).collect();
    writes(&s, &mut room, &hosts, &["r0", "r20", "r39"], 200, 0x500);
    for &n in &numbers[5..15] {
        close(&s, n);
    }
    for name in &names[10..15] {
        open(&s, name);
    }
    writes(&s, &mut room, &hosts, &["r0", "r12", "r39"], 200, 0x600);
    assert_eq!(s.views().len(), 3, "a front and two threads");
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_same(dir.path(), false);
}

/// `load` keeps on through a server that starts again and whose app opens
/// the table late: each write on the new link carries the resource check
/// until one is answered with it (spec/SHAPES.md 7.5 field 4), so the
/// server says `retry` before the open, not `wrong-cluster` (spec/HEAL.md
/// 2.13).
#[test]
fn load_waits_for_a_server_that_opens_its_table_late() {
    let (dir, hosts, halts) = (Scratch::new(), ports(1), Halts::default());
    let mut o = load::Opts::new(PROJECT, &hosts, "orders", 0x5eed);
    o.rate = 500;
    let mut l = Load::new(o);
    let (shown, stop) = (l.shown(), Arc::new(AtomicBool::new(false)));
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || l.run(u64::MAX, &st, true));
    let (answered, links) = (|| shown.answered.load(Ordering::Acquire), || shown.links.load(Ordering::Acquire));
    let mut room = Room::new(1 << 20);

    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    open(&s, "orders");
    assert!(turn_all(&[&s], &mut room, 10_000, || answered() > 20), "the first server start answers");
    assert!(s.stop(), "a clean stop");
    let (linked, before) = (links(), answered());

    let s = start(&dir, &hosts, Threads::Shared(2), &halts);
    assert!(turn_all(&[&s], &mut room, 10_000, || links() > linked), "load links again");
    // Long enough for the writes in flight to be told `retry` twice.
    turn_all(&[&s], &mut room, 300, || writer.is_finished());
    open(&s, "orders");
    turn_all(&[&s], &mut room, 10_000, || writer.is_finished() || answered() > before + 20);
    stop.store(true, Ordering::Release);
    turn_all(&[&s], &mut room, 10_000, || writer.is_finished());
    assert_eq!(writer.join().unwrap(), Ok(()), "load goes on");
    assert!(answered() > before + 20, "the second server start answers");
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
}

/// R5: three `bare` processes of one cluster, on 2, 3 and 4 shared
/// threads, each with the same three resources, two of them written by a
/// `load` each: the leader of the first one's group 0 is killed with
/// `SIGKILL` six times, and each comes back. No answered write is lost or
/// held twice, the three agree, and every thread's tape replays `same`.
#[test]
fn three_servers_of_different_widths_serve_one_cluster_through_kills() {
    let seed = 1;
    let mut draw = Draw::new(seed);
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let paths: Vec<&Path> = dirs.iter().map(Scratch::path).collect();
    let env = |i: usize| {
        let mut e = vec![("FERO_BARE_THREADS", "shared"), ("FERO_BARE_CORES", ["2", "3", "4"][i])];
        e.extend([("FERO_BARE_MORE", "stock,users"), ("FERO_BARE_METER", "1")]);
        e
    };
    let (hosts, mut procs) = cluster_up(&paths, env);
    let stop = Arc::new(AtomicBool::new(false));
    let loads: Vec<_> = [("orders", 0x51), ("stock", 0x52)]
        .into_iter()
        .map(|(name, stream)| {
            let mut o = load::Opts::new(PROJECT, &hosts, name, stream);
            (o.window, o.rate) = (8, 500);
            let mut l = Load::new(o);
            let (shown, st) = (l.shown(), Arc::clone(&stop));
            let t = thread::spawn(move || l.run(u64::MAX, &st, true).map(|()| l.done().to_vec()));
            (name, stream, shown, t)
        })
        .collect();
    let answered = || loads.iter().map(|l| l.2.answered.load(Ordering::Acquire)).min().unwrap_or(0);
    for round in 0..6 {
        let before = answered();
        assert!(until(|| answered() > before + 20), "round {round}: both resources answer writes");
        thread::sleep(Duration::from_millis(draw.below(40)));
        let mut leader = None;
        assert!(
            until(|| {
                leader = (0..3).filter_map(|i| procs[i].leads0().map(|t| (t, i))).max().map(|(_, i)| i);
                leader.is_some()
            }),
            "round {round}: no leader of group 0"
        );
        let k = leader.unwrap();
        procs[k].kill();
        let before = answered();
        assert!(until(|| answered() > before + 20), "round {round}: the two left answer for both resources");
        procs[k] = Proc::start_up(dirs[k].path(), &hosts, k, &env(k));
    }
    stop.store(true, Ordering::Release);
    let done: Vec<(&str, u64, Vec<u64>)> = loads
        .into_iter()
        .map(|(name, stream, _, t)| (name, stream, t.join().unwrap().unwrap().iter().map(|d| d.0).collect()))
        .collect();
    // Every copy has caught up, those of the resources opened later too:
    // a server's threads hold as many change records of the six groups as
    // the others'. (An `at` line tells of the first resource alone, and a
    // server started again catches up a resource at a time.)
    let mut held = Vec::new();
    assert!(
        until(|| {
            held = (0..3).map(|i| metered(&mut procs[i], i + 3)[0]).collect();
            held.iter().all(|&n| n == held[0])
        }),
        "the three do not settle: {held:?} change records"
    );
    procs.into_iter().for_each(Proc::stop);
    for d in &dirs {
        assert_same(d.path(), true);
    }
    let logs: Vec<_> = (0..3).map(|i| logs(&read_back(dirs[i].path()))).collect();
    assert_eq!(logs[0].len(), 6, "three resources of two groups");
    for (name, stream, done) in done {
        let id = founded(dirs[0].path(), PROJECT, name);
        let mut held = std::collections::BTreeMap::new();
        for g in [0u16, 1] {
            let key = (id, g);
            let lowest = logs.iter().map(|l| l[&key].1).min().unwrap();
            let first: Vec<_> = logs[0][&key].0.range(..=lowest).collect();
            for (i, l) in logs.iter().enumerate().skip(1) {
                assert!(first == l[&key].0.range(..=lowest).collect::<Vec<_>>(), "{name} {g} differs on server {i}");
            }
            for (n, times) in tokens(stream, first.iter().map(|(_, (_, b))| b.as_slice())) {
                *held.entry(n).or_insert(0) += times;
            }
        }
        assert!(held.values().all(|&n| n == 1), "{name}: a write held twice");
        let lost: Vec<&u64> = done.iter().filter(|n| !held.contains_key(n)).collect();
        assert!(lost.is_empty(), "{name}: answered writes not held: {lost:?}");
        assert!(done.len() > 100, "{name}: only {} writes answered", done.len());
    }
}

/// The meter's lines a server of four kernel threads printed.
fn meters(p: &Proc) -> Vec<String> {
    p.lines().into_iter().filter(|l| l.starts_with("meter ")).collect()
}

/// A reading of its meter, a line from each of its `threads` threads: the
/// change records its groups hold and the entries it applied, each summed.
fn metered(p: &mut Proc, threads: usize) -> [u64; 2] {
    let had = meters(p).len();
    p.tell("meter");
    assert!(until(|| meters(p).len() == had + threads), "{:?}", meters(p));
    ["records=", "applied="].map(|name| {
        let of = |l: &String| l.split(' ').find_map(|w| w.strip_prefix(name)).unwrap().parse::<u64>().unwrap();
        meters(p)[had..].iter().map(of).sum()
    })
}

/// R6: `bare`'s switches, its seats, its meter and what it refuses; and
/// shared threads when `FERO_BARE_THREADS` is unset.
#[test]
fn bare_shares_as_many_threads_as_it_is_told() {
    for (threads, cores, why) in
        [("group", "2", "for shared threads"), ("shared", "1", "2 or more"), ("shared", "x", "2 or more")]
    {
        let (hosts, dir) = (ports(1), Scratch::new());
        let mut p = Proc::start(dir.path(), &hosts, 0, &[("FERO_BARE_THREADS", threads), ("FERO_BARE_CORES", cores)]);
        assert_eq!(p.child.wait().unwrap().code(), Some(2), "{threads} with {cores}");
        assert!(until(|| p.errs().iter().any(|l| l.contains(why))), "{:?}", p.errs());
    }
    let (hosts, dir) = (ports(1), Scratch::new());
    let env = [("FERO_BARE_CORES", "3"), ("FERO_BARE_MORE", "stock,users"), ("FERO_BARE_METER", "1")];
    let mut p = Proc::start_up(dir.path(), &hosts, 0, &env);
    // Three threads made by the first two resources placed; the rest go to
    // the least loaded: the second's group 1 to thread 1, then the third's
    // two. Each is placed when its take ends, in any order (spec/DISK.md
    // 2.10), so the seats are these three, whichever resource has which.
    let mut seats: Vec<String> =
        p.lines().into_iter().filter_map(|l| Some(l.strip_prefix("seats ")?.split_once(' ')?.1.to_string())).collect();
    seats.sort();
    assert_eq!(seats, ["1 2", "2 3", "3 1"]);
    // Each of the six groups leads, and the placement and group records
    // its growth puts (spec/HEAL.md 2.4), a step or two after its lead,
    // are in before the counts are read: they hold still.
    assert!(until(|| p.leads_all(6)), "it leads each group: {:?}", p.voters());
    let mut was = metered(&mut p, 4);
    let still = until(|| {
        thread::sleep(Duration::from_millis(300));
        let now = metered(&mut p, 4);
        std::mem::replace(&mut was, now) == now
    });
    assert!(still, "the counts hold still");
    // Whichever resource is written, both counts move with its writes: 20
    // rows in both groups, two writes each, one in flight.
    for (name, stream) in [("orders", 0x7363), ("stock", 0x7364), ("users", 0x7365)] {
        thread::sleep(Duration::from_millis(50));
        let before = metered(&mut p, 4);
        let mut o = load::Opts::new(PROJECT, &hosts, name, stream);
        (o.window, o.rows, o.spread) = (1, 20, true);
        let mut l = Load::new(o);
        l.run(40, &AtomicBool::new(false), true).unwrap();
        assert_eq!(l.done().len(), 40, "each write answered");
        // The counts are as of a thread's last tick.
        thread::sleep(Duration::from_millis(50));
        let after = metered(&mut p, 4);
        assert_eq!(after[0] - before[0], 40, "{name}'s change records");
        // A batch a write; a group's new leader adds an empty entry.
        assert!((40..80).contains(&(after[1] - before[1])), "{name}'s entries: {}", after[1] - before[1]);
    }
    let groups: Vec<usize> = meters(&p)[..4]
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let group = l.strip_prefix(&format!("meter thread={k} group=")).unwrap_or_else(|| panic!("{l}"));
            group.split(' ').next().unwrap().split(',').filter(|g| *g != "none").count()
        })
        .collect();
    assert_eq!(groups, [0, 2, 2, 2], "each thread's groups");
    p.stop();
    assert_same(dir.path(), false);
}

/// A frame of one whole-row set of `[part(g), "t"]` in `resource`, ask
/// `ask`, write 1 of `stream`, tied to its session (spec/SURFACE.md 5.17).
fn tied(resource: &str, ask: u64, stream: u64, g: u16) -> Vec<u8> {
    let mut m = Vec::new();
    let check = Some(Check { name: resource, version: 1, incarnation: 0 });
    let h = AskHead { check, ..head(ask, AskKind::Write, stream, 1, NO_PATH, 1) };
    let at = wire::ask::begin_ask(&mut m, &h);
    let mut v = Vec::new();
    wire::value::put_value(&mut v, &int(ask));
    let (p, t) = (part(g), wire::change::Step::Text("t"));
    let rows = [wire::change::Step::Text(&p), t];
    let ty = wire::change::Type::Update;
    wire::ask::put_ask_tied_write(&mut m, false, ty, &rows, &[], None, Some(&v), Guard::None, 0, None);
    wire::frame::end_message(&mut m, at, 0).unwrap();
    sealed(&m)
}

/// Sends what `f` gives for a fresh ask number until it is told other than
/// `no-leader` or `moved` (140, 141), or `retry` (142) while `retry` is
/// still sent again, for 20 seconds at most: its code, and how many
/// `retry`s came before it.
fn told_past(
    s: &Server,
    c: &mut Client,
    room: &mut Room,
    ask: &mut u64,
    again: bool,
    f: impl Fn(u64) -> Vec<u8>,
) -> (u8, u32) {
    let (end, mut retries) = (Instant::now() + Duration::from_secs(20), 0);
    loop {
        *ask += 1;
        let n = *ask;
        c.send(&f(n));
        assert!(turn_all(&[s], room, 10_000, || !c.codes(n).is_empty()), "ask {n} answered");
        match c.codes(n)[0] {
            142 if !again => return (142, retries),
            code @ 140..=142 => {
                retries += u32::from(code == 142);
                assert!(Instant::now() < end, "still {code} after {retries} retries");
                thread::sleep(Duration::from_millis(5));
            }
            code => return (code, retries),
        }
    }
}

/// R7: a register applied on `#sessions`' thread reaches every other
/// kernel thread (form 24), so a tied write there stops being `retry`;
/// and a thread made by a later open is handed the life's known set with
/// its first open, so its first tied write is judged (`presence-rows.5`;
/// spec/SHELL.md 2.15, "A session's lapse"; spec/SURFACE.md 5.17 pick 3).
#[test]
fn a_register_reaches_every_thread_and_a_later_threads_open() {
    let (dir, halts) = (Scratch::new(), Halts::default());
    let hosts = ports(1);
    let s = start(&dir, &hosts, Threads::Group, &halts);
    let mut room = Room::new(1 << 20);
    let numbers = [open(&s, "#sessions"), open(&s, "orders")];
    opened(&s, &mut room, &numbers);
    let mut c = Client::new(&hosts[0]);
    let mut ask = 0;
    // A session whose lease row's group is `g`: orders' group `g` runs on
    // another thread.
    let session = 0x1234_5678_9abc_def1_u64;
    let key = format!("{session:016x}");
    let g = wire::slot::slot_group(wire::slot::slot_of(key.as_bytes(), wire::slot::SLOT_MASK));
    assert_ne!(s.seats(numbers[0]).unwrap()[usize::from(g)], s.seats(numbers[1]).unwrap()[usize::from(g)]);
    let (code, _) = told_past(&s, &mut c, &mut room, &mut ask, false, |n| tied("orders", n, session, g));
    assert_eq!(code, 142, "a session no thread knows");
    // Its register, then the tied write, sent again while `retry`.
    let register = |n: u64| {
        let mut m = Vec::new();
        let check = Some(Check { name: "#sessions", version: 1, incarnation: 0 });
        let h = AskHead { check, ..head(n, AskKind::Write, session, 1, NO_PATH, 1) };
        write_under(&mut m, &h, &[&key], Some(&int(n)), Guard::None);
        sealed(&m)
    };
    assert_eq!(told_past(&s, &mut c, &mut room, &mut ask, true, register).0, DONE);
    let (code, retries) = told_past(&s, &mut c, &mut room, &mut ask, true, |n| tied("orders", n, session, g));
    assert_eq!(code, DONE, "after {retries} retries");
    // A resource opened later: new threads, handed the set at their open.
    let later = open(&s, "later");
    opened(&s, &mut room, &[later]);
    let (code, retries) = told_past(&s, &mut c, &mut room, &mut ask, false, |n| tied("later", n, session, g));
    assert_eq!((code, retries), (DONE, 0), "the later threads knew the session at their open");
    assert!(s.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
    assert_same(dir.path(), false);
}
