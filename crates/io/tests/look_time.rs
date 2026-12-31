//! The timed readings of the look (spec/DISK.md 2.5): readings, never bars,
//! provisional (V5-41).
//!
//! Its frame: one journal thread on `RealDisk` with the shell's dials, in a
//! folder under the system's temporary folder; 1,000 tables taken with their
//! holds on the disk, and rounds of 1, 16 and 1,000 groups, two a table. A
//! round is one buffer with one entry row of a 100-byte batch for each group,
//! marked "flush", timed from its send to its last mark, the next round sent
//! after. A's rows are of groups no table is known for, so a round looks at the
//! segment alone; B's are of the tables taken, each looked at; three runs of
//! each, A B A B A B. Then the looks alone, on the test's thread; what one
//! touch of the start's record adds with 1,000 tables held, one each 100 ms;
//! and a fresh read, from its ask to its answer, with the journal idle and with
//! rows flushed one round after another beside it.
//!
//! Ignored in the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test look_time -- --ignored --nocapture`.

mod common;

use std::io::Write;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::dir;
use ::io::disk::{Disk, RealDisk};
use ::io::journal::{Buffer, Dials, Journal, Said, Start};
use ::io::lease;
use ::io::look::Watch;
use ::io::tables::{Table, Tables};
use common::jr::{batch, chain_of, Opened};
use common::Scratch;
use kernel::{Row, RowBody};
use wire::tape::Group;

/// The groups looked at in a round, and the rounds of a run.
const SIZES: [(u16, usize); 3] = [(1, 5_000), (16, 5_000), (1_000, 500)];

/// The tables taken, all looked at by a touch, and the touches timed.
const TABLES: u16 = 1_000;
const TOUCHES: usize = 100;

/// Fresh reads a run.
const READS: usize = 5_000;

/// Group `g` of 1,000: of a table taken, or of none that is known.
fn group(g: u16, taken: bool) -> Group {
    let mut resource = [u8::from(taken); 16];
    resource[..2].copy_from_slice(&(g / 2).to_be_bytes());
    Group { resource, group: g % 2 }
}

/// The journal, and the numbers its next rows take.
struct Rounds {
    j: Journal,
    chain: u64,
    index: Vec<[u64; 2]>,
}

impl Rounds {
    /// One entry row for each of the first `n` groups, sent.
    fn send(&mut self, n: u16, taken: bool) {
        let rows = (0..n)
            .map(|g| {
                let index = &mut self.index[usize::from(g)][usize::from(taken)];
                *index += 1;
                self.chain += 1;
                let group = group(g, taken);
                let batch = batch(group, *index, 1, 100, 7);
                Row { chain: self.chain, group, body: RowBody::Entry { index: *index, term: 1, batch } }
            })
            .collect();
        self.j.send(Buffer { rows, flush: true, ..Buffer::default() }).unwrap();
    }

    /// Waits until `done` of what the journal says.
    fn until(&self, mut done: impl FnMut(&Said) -> bool) {
        loop {
            match self.j.said() {
                Some(Said::Stop(s)) => panic!("the journal stopped: {s:?}"),
                Some(Said::Lost(table, _)) => panic!("{table} is lost"),
                Some(s) if done(&s) => return,
                Some(_) => {}
                None => thread::yield_now(),
            }
        }
    }

    /// Every row so far committed: the journal keeps a number for each entry
    /// above a group's commit.
    fn commit(&mut self) {
        let mut rows = Vec::new();
        for (g, index) in (0u16..).zip(&self.index) {
            for taken in [false, true] {
                self.chain += 1;
                let body = RowBody::Hard { term: 1, vote: 0, commit: index[usize::from(taken)] };
                rows.push(Row { chain: self.chain, group: group(g, taken), body });
            }
        }
        self.j.send(Buffer { rows, flush: true, ..Buffer::default() }).unwrap();
        let last = self.chain;
        self.until(|s| matches!(s, Said::Mark(m) if chain_of(m) >= last));
    }

    /// `n` rounds: each one's time in ns, sorted.
    fn run(&mut self, groups: u16, taken: bool, n: usize) -> Vec<u64> {
        self.commit();
        timed(n, || {
            self.send(groups, taken);
            let last = self.chain;
            let t = Instant::now();
            self.until(|s| matches!(s, Said::Mark(m) if chain_of(m) >= last));
            t.elapsed()
        })
    }

    /// `READS` fresh reads of one group; when `beside`, a round of one row
    /// sent again each time the last one's mark came.
    fn reads(&mut self, beside: bool) -> Vec<u64> {
        let mut flushed = true;
        timed(READS, || {
            if beside && flushed {
                self.send(1, true);
                flushed = false;
            }
            let last = self.chain;
            let t = Instant::now();
            self.j.send(Buffer { looks: vec![group(0, true)], ..Buffer::default() }).unwrap();
            self.until(|s| {
                flushed |= matches!(s, Said::Mark(m) if chain_of(m) >= last);
                matches!(s, Said::Looked)
            });
            t.elapsed()
        })
    }
}

fn timed(n: usize, mut f: impl FnMut() -> Duration) -> Vec<u64> {
    let mut times: Vec<u64> = (0..n).map(|_| u64::try_from(f().as_nanos()).unwrap()).collect();
    times.sort_unstable();
    times
}

/// The p50 and the p99 of a sorted run, in µs.
fn shown(times: &[u64]) -> String {
    let at = |p: usize| {
        let ns = times[(times.len() * p).div_ceil(100) - 1];
        format!("{}.{}", ns / 1_000, ns % 1_000 / 100)
    };
    format!("p50 {} us, p99 {} us", at(50), at(99))
}

#[test]
#[ignore = "a timed reading: run it alone, under the box's timing lock"]
fn the_look_beside_a_round_s_flush() {
    let dir = Scratch::new();
    let opts = dir::Opts { project: "shop".into(), address: common::ADDRESS.into(), dials: lease::Dials::SHELL };
    let disk: Arc<dyn Disk> = Arc::new(RealDisk);
    let o = dir::open(Arc::clone(&disk), dir.path(), &opts, common::hook().0).unwrap();
    let o = Opened::new(o, disk, dir.path().to_path_buf(), 1);
    let j = Journal::start(o.files(), Start { next: 1, ..Start::default() }, Dials::SHELL).unwrap();
    let t = Tables::new(o.takes.clone(), j.feed(), &[]);
    let watches: Vec<Arc<Watch>> = (0..TABLES)
        .map(|k| {
            let name = format!("t{k}");
            t.want(&name).unwrap();
            t.note(group(2 * k, true).resource, &name);
            let held = |t: &mut Table| match t {
                Table::Held(_, _, w) => Some(Arc::clone(w)),
                _ => None,
            };
            loop {
                match t.with(&name, held).unwrap() {
                    Some(w) => return w,
                    None => thread::yield_now(),
                }
            }
        })
        .collect();
    let mut r = Rounds { j, chain: 0, index: vec![[0; 2]; 1_000] };
    let _ = r.run(1_000, true, 5);
    thread::sleep(Duration::from_secs(2));

    let mut out = std::io::stderr();
    for (groups, n) in SIZES {
        for k in 0..6 {
            let taken = k % 2 == 1;
            let which = if taken { 'B' } else { 'A' };
            let _ = writeln!(out, "{groups} groups, {which}: {}", shown(&r.run(groups, taken, n)));
        }
        let alone = timed(n, || {
            let t = Instant::now();
            for g in 0..groups {
                assert!(watches[usize::from(g / 2)].holds(g % 2), "group {g} is not held");
            }
            t.elapsed()
        });
        let _ = writeln!(out, "{groups} groups, the looks alone: {}", shown(&alone));
    }
    // What each touch of the start's record adds, on the lease thread.
    let touch = timed(TOUCHES, || {
        thread::sleep(Duration::from_millis(100));
        let at = Instant::now();
        t.look();
        at.elapsed()
    });
    let _ = writeln!(out, "a touch's look at {TABLES} tables: {}", shown(&touch));
    for beside in [false, true, false, true] {
        let _ = writeln!(out, "a fresh read, rows beside it {beside}: {}", shown(&r.reads(beside)));
    }
    drop(r);
    assert!(o.release().unwrap());
}
