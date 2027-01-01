//! Random races for one table's groups against a plain model (spec/DISK.md
//! 2.3 to 2.6, 2.14): four starters at a time, each a `FaultDisk` with an
//! identity of its own, each with a pause of a few ms or a crash at a random
//! call. Each takes what is free: both groups, or the one that another left.
//! The model is, for each group, the list of its lives so far: each start
//! that took it. At each take the group's hold is above every earlier life's
//! (`dir-lease.13`), the take reads every entry the earlier lives wrote, in
//! order (`.17`), the root keeps the first life's member id, and no other
//! life holds the group. Once every process is gone, a last start takes
//! both. Each starter is of this boot and pid namespace, so a dead one's
//! hold is taken at once (`dir-lease.4`).

mod common;

use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ::io::dir::Life;
use ::io::disk::Disk;
use ::io::hold::{Log, Says, Taken, Takes};
use ::io::lease::Error;
use ::io::naps::Pace;
use common::fault::{Op, World};
use common::{process, who, Scratch, DIALS};
use kernel::{Row, RowBody};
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

/// A group's lives so far, in order: each one's hold and member id; the
/// entries they wrote; and whether one holds the group now.
#[derive(Default)]
struct Lives {
    ended: Vec<(u64, [u8; 16])>,
    entries: u64,
    held: bool,
}

/// Each group taken: its number, its hold's, and the entry indexes the take
/// read.
fn groups(t: &Taken) -> Vec<(usize, u64, Vec<u64>)> {
    let index = |r: &Row| match r.body {
        RowBody::Entry { index, .. } => Some(index),
        _ => None,
    };
    let rows = |l: &Log| l.rows.iter().flatten().filter_map(index).collect();
    t.holds.iter().zip(&t.logs).map(|(h, l)| (usize::from(h.group), h.n, rows(l))).collect()
}

/// Checks a take against the lives before it.
fn check(t: &Taken, member: [u8; 16], lives: &[Lives; 2], seed: u64) {
    for (g, n, entries) in groups(t) {
        let lives = &lives[g];
        assert!(!lives.held, "seed {seed}: hold {n} of group {g} was taken while another life held it");
        for (before, m) in &lives.ended {
            assert!(n > *before, "seed {seed}: hold {n} of group {g} was taken after {before}");
            assert_eq!(member, *m, "seed {seed}: hold {n} of group {g} has another member id than {before}");
        }
        let want: Vec<u64> = (1..=lives.entries).collect();
        assert_eq!(entries, want, "seed {seed}: hold {n} of group {g} read other entries than the lives wrote");
    }
}

/// Entries of `groups`, each its number, the first index and how many, as
/// start `word`'s segment from chain 1: the last one's chain.
fn segment(root: &std::path::Path, word: u64, member: [u8; 16], groups: &[(u16, u64, u64)]) -> u64 {
    let mut out = Vec::new();
    put_segment(&mut out, &Segment { header: Header { epoch: word, member }, first: 1, reserve: false });
    let lines = groups.iter().flat_map(|&(g, from, count)| (from..from + count).map(move |i| (g, i)));
    let mut last = 0;
    for (chain, (group, index)) in (1..).zip(lines) {
        put_entry(&mut out, chain, &Group { resource: ID, group }, &Entry { index, term: 1, batch: None });
        last = chain;
    }
    fs::write(root.join("data/#log").join(format!("{word:016x}-1")), out).unwrap();
    last
}

/// Takes what is free of the table, one group at least.
fn take(takes: &Takes, life: &Life) -> Result<Taken, Error> {
    let mut pace = Pace::default();
    loop {
        let place = || common::first_file(&life.files(), 1);
        let says = Says { own_from: &place, waiting: &|_, _| {}, mine: &|_| true, seen: &|_| None };
        if let Some(t) = takes.take(TABLE, &[0, 1], &mut pace, says)? {
            return Ok(t);
        }
    }
}

/// One starter: opens the root and takes what is free under its fault, and
/// as a life writes its entries, stays a moment, and ends by a clean stop
/// or a crash.
fn starter(w: &Arc<World>, dir: &Scratch, lives: &Mutex<[Lives; 2]>, pid: u32, seed: u64) {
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
                objects: Some(dir.path().join("objects")),
                word: life.word(),
                member: life.member(),
                me,
                dials: DIALS,
                apart: true,
                held: Arc::default(),
                noted: Arc::default(),
                naps: Arc::default(),
            };
            let taken = take(&takes, &life).map_err(|e| e.to_string())?;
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
            taken.holds.iter().for_each(|h| l[usize::from(h.group)].held = true);
        }
        let marked = taken.holds[0].start.table != Table::None
            || common::mark_table(&takes, TABLE, &mut taken.holds, Table::Kept(ID)).is_ok();
        let writes: Vec<(u16, u64, u64)> = {
            let l = lives.lock().unwrap();
            let mut count = || if marked { 1 + draw.below(3) } else { 0 };
            taken.holds.iter().map(|h| (h.group, l[usize::from(h.group)].entries + 1, count())).collect()
        };
        let upto = if marked { segment(dir.path(), word, member, &writes) } else { 0 };
        thread::sleep(Duration::from_micros(draw.below(3000)));
        let mut l = lives.lock().unwrap();
        for (h, (_, _, count)) in taken.holds.iter().zip(&writes) {
            let l = &mut l[usize::from(h.group)];
            l.held = false;
            l.ended.push((h.n, member));
            l.entries += count;
        }
        if draw.below(2) == 0 {
            w.kill(pid);
        }
        drop(l);
        if draw.below(2) == 0 {
            // One group a moment before the other: another start may take
            // that one alone.
            for h in &taken.holds {
                let _ = takes.let_go([h], upto);
                thread::sleep(Duration::from_micros(draw.below(2000)));
            }
            let _ = life.release();
        }
    }
    w.kill(pid);
}

#[test]
fn random_races_keep_every_life_in_order() {
    let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(20);
    let from = std::env::var("SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let (mut opens, mut alone) = (0, 0);
    for seed in from..from + rounds {
        let (dir, w, lives) = (Scratch::new(), World::new(), Mutex::new(<[Lives; 2]>::default()));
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
            objects: Some(dir.path().join("objects")),
            word: life.word(),
            member: life.member(),
            me,
            dials: DIALS,
            apart: true,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        let taken = common::take_table(&takes, TABLE, &|| common::first_file(&life.files(), 1), &|_| {})
            .unwrap_or_else(|e| panic!("seed {seed}: the last take: {e}"));
        let lives = lives.into_inner().unwrap();
        check(&taken, life.member(), &lives, seed);
        opens += lives.iter().map(|l| l.ended.len()).sum::<usize>();
        alone += lives[0].ended.len().abs_diff(lives[1].ended.len());
    }
    let rounds = usize::try_from(rounds).unwrap();
    assert!(opens > rounds * 4 && alone > 0, "only {opens} lives in {rounds} rounds, {alone} of a group alone");
}
