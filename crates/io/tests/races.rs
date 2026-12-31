//! Random races for one table against a plain model (spec/DISK.md 2.3 to
//! 2.6): four starters at a time, each a `FaultDisk` with an identity of
//! its own, each with a pause of a few ms or a crash at a random call. The
//! model is the list of lives so far: each start that took the table. At
//! each take both groups' holds are above every earlier life's
//! (`dir-lease.13`), the take reads every entry the earlier lives wrote,
//! in order (`.17`), the root keeps the first life's member id, and no
//! other life holds the table. Once every process is gone, a last start
//! takes it. Each starter is of this boot and pid namespace, so a dead
//! one's hold is taken at once (`dir-lease.4`).

mod common;

use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ::io::disk::Disk;
use ::io::hold::{Taken, Takes};
use common::fault::{Op, World};
use common::jr::taken_rows;
use common::{process, who, Scratch, DIALS};
use kernel::RowBody;
use wire::file::Header;
use wire::journal::{put_entry, put_segment, Entry, Segment};
use wire::start::Table;
use wire::tape::Group;

/// The table, and the id its first life keeps.
const TABLE: &str = "a";
const ID: [u8; 16] = [9; 16];

/// SplitMix64: this file's draws, from a fixed seed.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// The lives so far, in order: each one's holds and member id; the
/// entries they wrote; and whether one holds the table now.
#[derive(Default)]
struct Lives {
    ended: Vec<([u64; 2], [u8; 16])>,
    entries: u64,
    held: bool,
}

/// The holds of a take.
fn holds(t: &Taken) -> [u64; 2] {
    [t.holds[0].n, t.holds[1].n]
}

/// The entry indexes a take read.
fn entries(t: &Taken) -> Vec<u64> {
    taken_rows(t)
        .iter()
        .filter_map(|r| match r.body {
            RowBody::Entry { index, .. } => Some(index),
            _ => None,
        })
        .collect()
}

/// Checks a take against the lives before it.
fn check(t: &Taken, member: [u8; 16], lives: &Lives, seed: u64) {
    let n = holds(t);
    assert!(!lives.held, "seed {seed}: holds {n:?} were taken while another life held the table");
    for (before, m) in &lives.ended {
        assert!(n[0] > before[0] && n[1] > before[1], "seed {seed}: holds {n:?} were taken after {before:?}");
        assert_eq!(member, *m, "seed {seed}: holds {n:?} have another member id than {before:?}");
    }
    let want: Vec<u64> = (1..=lives.entries).collect();
    assert_eq!(entries(t), want, "seed {seed}: holds {n:?} read other entries than the lives wrote");
}

/// `count` entries of group 0 from index `from`, as start `word`'s
/// segment from chain 1.
fn segment(root: &std::path::Path, word: u64, member: [u8; 16], from: u64, count: u64) {
    let mut out = Vec::new();
    put_segment(&mut out, &Segment { header: Header { epoch: word, member }, first: 1, reserve: false });
    let group = Group { resource: ID, group: 0 };
    for (chain, index) in (1..).zip(from..from + count) {
        put_entry(&mut out, chain, &group, &Entry { index, term: 1, batch: None });
    }
    fs::write(root.join("data/#log").join(format!("{word:016x}-1")), out).unwrap();
}

/// One starter: opens the root and takes the table under its fault, and
/// as a life writes its entries, stays a moment, and ends by a clean stop
/// or a crash.
fn starter(w: &Arc<World>, dir: &Scratch, lives: &Mutex<Lives>, pid: u32, seed: u64) {
    const OPS: [Op; 12] = [
        Op::CreateNew,
        Op::WriteAllAt,
        Op::SyncData,
        Op::HardLink,
        Op::RemoveFile,
        Op::Rename,
        Op::OpenRead,
        Op::FileIdOf,
        Op::ReadSmall,
        Op::SyncDir,
        Op::List,
        Op::CreateDir,
    ];
    let mut draw = Draw(seed.wrapping_mul(1009) + u64::from(pid));
    let d = process(w, who(pid));
    thread::sleep(Duration::from_micros(draw.below(4000)));
    let op = OPS[usize::try_from(draw.below(12)).unwrap()];
    let name = ["*", "hold*", "start*"][usize::try_from(draw.below(3)).unwrap()];
    let pause = match draw.below(4) {
        0 => {
            d.crash_at(op, name);
            None
        }
        1 => None,
        _ => Some((d.pause(&[op], name), Duration::from_micros(draw.below(12_000)))),
    };
    let opened = thread::scope(|s| {
        let t = s.spawn(|| {
            let life = common::open(&d, dir).map_err(|e| e.to_string())?;
            let me = life.lease().record().who.clone();
            let disk: Arc<dyn Disk> = d.clone();
            let takes = Takes {
                disk,
                root: dir.path().into(),
                word: life.word(),
                member: life.member(),
                me,
                dials: DIALS,
                follows: true,
                held: Arc::default(),
                noted: Arc::default(),
                naps: Arc::default(),
            };
            let taken =
                takes.take(TABLE, &|| common::first_file(&life.files(), 1), &|_| {}).map_err(|e| e.to_string())?;
            Ok::<_, String>((life, takes, taken))
        });
        if let Some((p, long)) = pause {
            while !p.try_arrived() && !t.is_finished() {
                thread::sleep(Duration::from_micros(100));
            }
            thread::sleep(long);
            p.go();
        }
        t.join().unwrap()
    });
    if let Ok((life, takes, mut taken)) = opened {
        let (word, member) = (life.word(), life.member());
        {
            let mut l = lives.lock().unwrap();
            check(&taken, member, &l, seed);
            l.held = true;
        }
        let marked =
            taken.holds[0].start.table != Table::None || takes.mark(TABLE, &mut taken.holds, Table::Kept(ID)).is_ok();
        let count = if marked { 1 + draw.below(3) } else { 0 };
        let from = lives.lock().unwrap().entries + 1;
        if count > 0 {
            segment(dir.path(), word, member, from, count);
        }
        thread::sleep(Duration::from_micros(draw.below(3000)));
        let mut l = lives.lock().unwrap();
        l.held = false;
        l.ended.push((holds(&taken), member));
        l.entries += count;
        if draw.below(2) == 0 {
            w.kill(pid);
        }
        drop(l);
        if draw.below(2) == 0 {
            let _ = taken.holds.iter().try_for_each(|h| takes.let_go(h, count));
            let _ = life.release();
        }
    }
    w.kill(pid);
}

#[test]
fn random_races_keep_every_life_in_order() {
    let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(20);
    let from = std::env::var("SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let mut opens = 0;
    for seed in from..from + rounds {
        let (dir, w, lives) = (Scratch::new(), World::new(), Mutex::new(Lives::default()));
        thread::scope(|s| {
            for k in 0..4 {
                let (dir, w, lives) = (&dir, &w, &lives);
                s.spawn(move || (0..4).for_each(|n| starter(w, dir, lives, 5000 + k * 10 + n, seed)));
            }
        });
        let last = process(&w, who(6000));
        let life = common::open(&last, &dir).unwrap_or_else(|e| panic!("seed {seed}: the last start: {e}"));
        let me = life.lease().record().who.clone();
        let disk: Arc<dyn Disk> = last.clone();
        let takes = Takes {
            disk,
            root: dir.path().into(),
            word: life.word(),
            member: life.member(),
            me,
            dials: DIALS,
            follows: true,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        let taken = takes
            .take(TABLE, &|| common::first_file(&life.files(), 1), &|_| {})
            .unwrap_or_else(|e| panic!("seed {seed}: the last take: {e}"));
        let lives = lives.into_inner().unwrap();
        check(&taken, life.member(), &lives, seed);
        opens += lives.ended.len();
    }
    assert!(opens > usize::try_from(rounds).unwrap() * 2, "only {opens} lives in {rounds} rounds");
}
