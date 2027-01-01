//! The timed readings of a follower (spec/DISK.md 2.13): readings, never
//! bars, provisional (V5-41).
//!
//! Its frame: two servers as they ship, in this one process, on one root in
//! a folder under the system's temporary folder; one table, which the first
//! holds and the second follows. The test's thread is both servers' main
//! thread and never parks. One thing is asked at a time, the next after a
//! pause of 2 ms: a write by the holder's app, from its ask to its answer,
//! and to its row at the follower's app; a write by the follower's app, to
//! its answer and to its row there; and a fresh point by each app. Then the
//! holder's own writes with no pause, and each one's row at the follower's.
//!
//! The second reading is of a group that moves (2.14), ten times, each on a
//! new root: one server holds a table with so many rows, the other follows it
//! and asks for a group once the two have been the same for 200 ms. Each app
//! writes to the group that moves, one write after another, each asked again
//! a millisecond after an answer that says it never ran. The longest write of
//! each app, from its first ask to `done`, is the pause; every other answer is
//! a failure.
//!
//! Ignored in the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test follow_time -- --ignored --nocapture`.

mod common;

use std::io::Write;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::Call;
use ::io::lease::Dials;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use wire::answer::DONE;
use wire::ask::{AskHead, AskKind, Guard, NO_PATH};
use wire::code::{MOVED, NO_LEADER, RETRY};
use wire::value::Value;

use common::client::{head, part, write_under};
use common::scratch::founded;
use common::server::{leads, open, opts, ports, take, turn_until, Halts};
use common::Scratch;

/// Things timed a run.
const EACH: u64 = 1_000;

/// The two servers, the holder first, the table's number at each.
struct Two {
    s: [(Server, u64); 2],
    room: Room,
    id: [u8; 16],
    /// The writes each server's app made.
    asks: [u64; 2],
}

impl Two {
    /// The rows of the table that server `i`'s app reads.
    fn rows(&self, i: usize) -> u64 {
        let (s, n) = &self.s[i];
        let a = s.call(Call::Read { resource: *n, form: 4, operands: Vec::new(), room: Room::new(64) });
        a.room.and_then(|r| wire::Reader::new(r.filled(a.line)).varint().ok()).unwrap_or(0)
    }

    /// Turns both servers until one of server `i`'s items is `what`.
    fn until(&mut self, i: usize, what: impl Fn(u8, &[u8]) -> bool) {
        loop {
            if self.s[1 - i].0.woke() {
                let _ = take(&self.s[1 - i].0, &mut self.room);
            }
            if self.s[i].0.woke() && take(&self.s[i].0, &mut self.room).iter().any(|(kind, body)| what(*kind, body)) {
                return;
            }
        }
    }

    /// A new row written by server `i`'s app: its times to its answer and to
    /// its row at the follower's app.
    fn write(&mut self, i: usize) -> [Duration; 2] {
        self.asks[i] += 1;
        let had = self.rows(1);
        let t = Instant::now();
        assert_eq!(self.ask(i, 0, 0, &Value::Int(1)), DONE);
        let answered = t.elapsed();
        while self.rows(1) == had {
            if self.s[1].0.woke() {
                let _ = take(&self.s[1].0, &mut self.room);
            }
        }
        [answered, t.elapsed()]
    }

    /// The last write of server `i`'s app, of a row of group `g`, handed in
    /// for the `copy`th time: its answer's code.
    fn ask(&mut self, i: usize, g: u16, copy: u64, value: &Value) -> u8 {
        let k = self.asks[i];
        let n = k << 16 | copy;
        let ask =
            AskHead { resource: self.id, check: None, copy, ..head(n, AskKind::Write, 7 + i as u64, k, NO_PATH, 1) };
        let mut m = 0u32.to_le_bytes().to_vec();
        write_under(&mut m, &ask, &[&part(g), &format!("row-{i}-{k}")], Some(value), Guard::None);
        let _ = self.s[i].0.call(Call::HandIn(m));
        let code_of = |kind: u8, body: &[u8]| {
            let mut r = wire::Reader::new(body);
            let mut said = || {
                let ask = (r.u32()?, r.varint()?).1;
                let flags = (r.u8()?, r.u8()?).1;
                let len = r.u32()?;
                Ok::<_, wire::Refused>((
                    ask,
                    wire::answer::answer(flags, r.take(len.into())?, &mut wire::Keys::new())?.code,
                ))
            };
            (kind == 9).then(|| said().ok()).flatten().filter(|(ask, _)| *ask == n).map(|(_, code)| code)
        };
        let got = std::cell::Cell::new(None);
        self.until(i, |kind, body| {
            got.set(got.get().or(code_of(kind, body)));
            got.get().is_some()
        });
        got.get().unwrap()
    }

    /// A fresh point by server `i`'s app: its time to reached.
    fn point(&mut self, i: usize) -> [Duration; 2] {
        let t = Instant::now();
        let _ = self.s[i].0.call(Call::Fresh { resource: self.s[i].1 });
        self.until(i, |kind, body| {
            assert!(kind != 12 || body.last() == Some(&0), "a point is not reached");
            kind == 12
        });
        [t.elapsed(); 2]
    }
}

/// The p50 and the p99 of a run, in µs.
fn shown(times: impl Iterator<Item = Duration>) -> String {
    let mut times: Vec<u128> = times.map(|t| t.as_micros()).collect();
    times.sort_unstable();
    let at = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    format!("p50 {} us, p99 {} us", at(50), at(99))
}

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn a_follower_beside_its_holder() {
    let (dir, hosts, halts) = (Scratch::new(), ports(2), Halts::default());
    let start = |i: usize| Server::start(opts(&dir, &hosts[i..=i], 0, &halts)).unwrap();
    let a = start(0);
    let na = open(&a, "orders");
    assert!(turn_until(&a, 10_000, leads), "the first server does not hold the table");
    let b = start(1);
    let nb = open(&b, "orders");
    assert!(turn_until(&b, 10_000, |b| b.is_open(nb)), "the second does not follow it");
    let id = founded(dir.path(), "shop", "orders");
    let mut two = Two { s: [(a, na), (b, nb)], room: Room::new(1 << 20), id, asks: [0; 2] };
    let mut out = std::io::stderr();
    for _ in 0..2 {
        for (i, who) in [(0, "the holder's app"), (1, "the follower's app")] {
            for (pause, how) in [(2, "2 ms apart"), (0, "one after another")] {
                let mut run = |what: fn(&mut Two, usize) -> [Duration; 2]| -> Vec<[Duration; 2]> {
                    (0..EACH)
                        .map(|_| {
                            thread::sleep(Duration::from_millis(pause));
                            what(&mut two, i)
                        })
                        .collect()
                };
                let (writes, points) = (run(Two::write), run(Two::point));
                let [answer, row] = [0, 1].map(|k| shown(writes.iter().map(|w| w[k])));
                let _ = writeln!(out, "{who}, {how}: a write answered {answer}; its row at the follower {row}");
                let _ = writeln!(out, "{who}, {how}: a fresh point {}", shown(points.iter().map(|p| p[0])));
            }
        }
    }
}

/// One move: the longest write of each app, and how often its asks were told
/// that they never ran.
fn moved(rows: u64, bytes: usize) -> [(Duration, u64); 2] {
    let (dir, hosts, halts) = (Scratch::new(), ports(2), Halts::default());
    let start = |i: usize| {
        let o = opts(&dir, &hosts[i..=i], 0, &halts);
        Server::start(Opts { lease: Dials { settle_ns: 200_000_000, ..Dials::SHELL }, ..o }).unwrap()
    };
    let a = start(0);
    let na = open(&a, "orders");
    assert!(turn_until(&a, 10_000, leads), "the first server does not hold the table");
    let (b, nb, id) = (start(1), 0, founded(dir.path(), "shop", "orders"));
    let mut two = Two { s: [(a, na), (b, nb)], room: Room::new(1 << 20), id, asks: [0; 2] };
    let value = Value::Text("x".repeat(bytes));
    for _ in 0..rows {
        two.asks[0] += 1;
        assert_eq!(two.ask(0, 1, 0, &value), DONE);
    }
    two.s[1].1 = open(&two.s[1].0, "orders");
    let n = two.s[1].1;
    assert!(turn_until(&two.s[1].0, 10_000, |b| b.is_open(n)), "the second does not follow it");
    let mut longest = [(Duration::ZERO, 0); 2];
    let (mut after, lead) = (0, |two: &Two| two.s[1].0.stats().leads[1].load(Ordering::Acquire));
    while after < 200 {
        after += u64::from(lead(&two));
        for (i, longest) in longest.iter_mut().enumerate() {
            two.asks[i] += 1;
            let (t, mut copy) = (Instant::now(), 0);
            loop {
                match two.ask(i, 1, copy, &value) {
                    DONE => break,
                    RETRY | MOVED | NO_LEADER => longest.1 += 1,
                    code => panic!("an ask is cut off as the group moves: {code}"),
                }
                copy += 1;
                thread::sleep(Duration::from_millis(1));
            }
            longest.0 = longest.0.max(t.elapsed());
        }
    }
    longest
}

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn the_pause_as_a_group_moves() {
    for (rows, bytes) in [(10, 100), (20_000, 1_000)] {
        let runs: Vec<_> = (0..10).map(|_| moved(rows, bytes)).collect();
        for (i, who) in ["the last holder's app", "the next holder's app"].into_iter().enumerate() {
            let times = shown(runs.iter().map(|r| r[i].0));
            let again: u64 = runs.iter().map(|r| r[i].1).sum();
            let _ = writeln!(
                std::io::stderr(),
                "{rows} rows of {bytes} bytes, {who}: the longest write of a move {times}; {again} asks told to ask again"
            );
        }
    }
}
