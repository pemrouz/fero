//! The journal across a real crash (spec/SHELL.md 5.2; 2.5): a child
//! process writes the journal on the real disk and is killed with
//! `SIGKILL` at a moment a seed draws; the next life boots the dir.
//!
//! A child is this test binary run again on its test `child`, which does
//! nothing unless `IO_CRASH_CHILD` names a dir. It opens the dir, starts
//! the journal with segments of 256 KiB, so it switches, and hands it the
//! buffers `IO_CRASH_SEED` draws: rows of two groups, entries of batches
//! and empty ones, hard states and cuts, most buffers marked "flush". It
//! prints each mark as `mark <chain>`, and `done` once every row is
//! marked.
//!
//! The parent kills it once a mark reaches a chain number the seed draws,
//! and reads what it printed until its end. Then it opens the root and
//! takes its tables: every row up to the last mark printed is read back
//! with the bytes written, the rows read are the first rows written, in
//! order, with no hole, and a second life's rows, let go at a clean stop,
//! read back after them. 20 seeds.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::dir;
use ::io::disk::RealDisk;
use ::io::journal::{Buffer, Dials, Journal, Said};
use ::io::lease::stop_process;
use common::jr::{base, boot_of, chain_of, mark, rows_of, Opened, Rows, GA, GB, GC};
use common::{opts, Scratch};
use kernel::Row;

/// Segments of 256 KiB, a margin of 64 KiB, rounds of 16 KiB, rows of
/// 16 KiB at most, pieces of 64 KiB.
const D: Dials = Dials { segment: 256 << 10, margin: 64 << 10, cap: 16 << 10, row: 16 << 10, piece: 64 << 10 };

/// The buffers a seed draws.
const BUFFERS: usize = 300;

/// A small seeded source (xorshift64*), the same in child and parent.
struct Draw(u64);

impl Draw {
    fn new(seed: u64) -> Draw {
        Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// What a seed writes: its buffers, each with its "flush", and the pause
/// after each, in microseconds.
fn script(seed: u64) -> Vec<(Buffer, u64)> {
    let mut d = Draw::new(seed);
    let mut r = Rows::from(1);
    // Each group's next index.
    let mut next = [1u64, 1u64];
    let mut out = Vec::new();
    for _ in 0..BUFFERS {
        let mut rows = Vec::new();
        for _ in 0..=d.below(6) {
            let gi = usize::try_from(d.below(2)).unwrap();
            let g = [GA, GB][gi];
            match d.below(10) {
                0..=5 => {
                    let len = 55 + usize::try_from(d.below(3_000)).unwrap();
                    rows.extend(r.entries(g, 1, len));
                    next[gi] += 1;
                }
                6 => {
                    rows.push(r.empty(g));
                    next[gi] += 1;
                }
                7 | 8 => rows.push(r.hard(g, (next[gi] - 1) / 2)),
                _ if next[gi] > 1 => {
                    let from = next[gi] - 1 - d.below((next[gi] - 1).min(3));
                    rows.push(r.cut(g, from));
                    next[gi] = from;
                }
                _ => {}
            }
        }
        if rows.is_empty() {
            continue;
        }
        let flush = d.below(4) != 0;
        out.push((Buffer { thread: 0, rows, flush, ..Buffer::default() }, d.below(400)));
    }
    out
}

/// Every row a seed writes, in chain order.
fn rows_of_script(seed: u64) -> Vec<Row> {
    script(seed).into_iter().flat_map(|(b, _)| b.rows).collect()
}

/// The child's side: see the module's page.
#[test]
fn child() {
    let Some(at) = std::env::var_os("IO_CRASH_CHILD") else { return };
    let seed: u64 = std::env::var("IO_CRASH_SEED").unwrap().parse().unwrap();
    let life = dir::open(Arc::new(RealDisk), Path::new(&at), &opts(), stop_process()).unwrap();
    let o = Opened::new(life, Arc::new(RealDisk), Path::new(&at).to_path_buf(), 1);
    let b = boot_of(&o).unwrap();
    let j = Journal::start(o.files(), b.start, D).unwrap();
    let mut out = std::io::stdout();
    let said = |j: &Journal, out: &mut std::io::Stdout| {
        while let Some(s) = j.said() {
            match s {
                Said::Mark(m) => writeln!(out, "mark {}", chain_of(&m)).unwrap(),
                Said::Stop(s) => panic!("the journal stopped: {s:?}"),
                Said::Free(_) | Said::Looked | Said::Lost(..) => {}
            }
            out.flush().unwrap();
        }
    };
    let script = script(seed);
    let last = script.last().and_then(|(b, _)| b.rows.last()).map_or(0, |r| r.chain);
    for (buffer, pause) in script {
        j.send(buffer).unwrap();
        said(&j, &mut out);
        thread::sleep(Duration::from_micros(pause));
    }
    j.send(Buffer { thread: 0, rows: Vec::new(), flush: true, ..Buffer::default() }).unwrap();
    for m in mark(&j, last).unwrap() {
        writeln!(out, "mark {m}").unwrap();
    }
    writeln!(out, "done").unwrap();
    out.flush().unwrap();
    thread::sleep(Duration::from_secs(30));
    std::process::exit(1);
}

/// Runs a child on `dir` with `seed` and kills it once a mark reaches
/// `at`, or once it is done. The last mark it printed.
fn crash(dir: &Scratch, seed: u64, at: u64) -> u64 {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads", "1"])
        .env("IO_CRASH_CHILD", dir.path())
        .env("IO_CRASH_SEED", seed.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    let mut last = 0;
    let mut killed = false;
    for line in out.lines() {
        let line = line.unwrap();
        // The test runner may have begun its own line (`test child ... `).
        if let Some(m) = line.find("mark ").and_then(|k| line[k + 5..].trim().parse::<u64>().ok()) {
            last = last.max(m);
        }
        if !killed && (last >= at || line.contains("done")) {
            child.kill().unwrap();
            killed = true;
        }
    }
    if !killed {
        child.kill().unwrap();
    }
    child.wait().unwrap();
    last
}

/// The root opened as life `k`.
fn open_here(dir: &Scratch, k: usize) -> Opened {
    let (on, _) = common::hook();
    let life = dir::open(Arc::new(RealDisk), dir.path(), &opts(), on).unwrap();
    Opened::new(life, Arc::new(RealDisk), dir.path().to_path_buf(), base(k))
}

#[test]
fn a_killed_life_loses_no_marked_row_and_the_next_follows_on() {
    let mut most = 0;
    for seed in 1..=20u64 {
        let want = rows_of_script(seed);
        let at = 1 + Draw::new(seed ^ 0xc0ffee).below(u64::try_from(want.len()).unwrap());
        let dir = Scratch::new();
        let marked = crash(&dir, seed, at);

        let o = open_here(&dir, 2);
        let b = boot_of(&o).unwrap_or_else(|e| panic!("seed {seed}: the takes: {e}"));
        let read = rows_of(&b);
        let n = read.len();
        // The killed child's segments: `<word>-<chain>` of another word.
        let me = format!("{:016x}-", o.word());
        let theirs = |n: &str| !n.starts_with(&me) && n.get(17..).is_some_and(|c| c.parse::<u64>().is_ok());
        let segments = std::fs::read_dir(dir.path().join("data").join("#log"))
            .map(|d| d.flatten().filter(|e| theirs(&e.file_name().to_string_lossy())).count())
            .unwrap_or(0);
        most = most.max(segments);
        assert!(
            u64::try_from(n).unwrap() >= marked,
            "seed {seed}: the takes read to chain {n}, but the child's mark reached {marked}"
        );
        assert!(read.iter().map(|r| r.chain).eq(1..=u64::try_from(n).unwrap()), "seed {seed}: a hole");
        assert!(read[..] == want[..n], "seed {seed}: a row read back is not the row written");

        // A second life's rows follow on, let go at its clean stop.
        let next = b.start.next;
        let j = Journal::start(o.files(), b.start, D).unwrap();
        let second = Rows::from(next).entries(GC, 20, 500);
        j.send(Buffer { thread: 0, rows: second.clone(), flush: true, ..Buffer::default() }).unwrap();
        mark(&j, next + 19).unwrap();
        drop(j);
        assert!(o.release_to(next + 19).unwrap());

        let o = open_here(&dir, 3);
        let again = rows_of(&boot_of(&o).unwrap_or_else(|e| panic!("seed {seed}: the third takes: {e}")));
        assert_eq!(again.len(), n + 20, "seed {seed}");
        assert!(again[..n] == read[..], "seed {seed}: the first life's rows read again differ");
        assert!(again[n..] == second[..], "seed {seed}: the second life's rows");
        assert!(o.release().unwrap());
        // Shown with `--nocapture`: where each seed's child was killed.
        let _ = writeln!(
            std::io::stderr(),
            "seed {seed}: killed at mark {marked} of {}, the takes read {n} from {segments} segments",
            want.len()
        );
    }
    assert!(most >= 3, "no seed's journal switched segments twice: {most} at most");
}
