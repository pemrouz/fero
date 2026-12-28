//! Random races for one dir against a plain model (spec/SHELL.md 2.4 and
//! 5.3): four starters at a time, each a `FaultDisk` with an identity of
//! its own, each with a pause of a few ms or a crash at a random call. The
//! model is the list of lives so far. At each open the new epoch is higher
//! than every life's before it (`dir-lease.13`), the open is handed each
//! earlier life's folder with the segment that life wrote (`.15`, `.17`)
//! and the first life's member id, and no other life holds the dir. Once
//! every process is gone, a last start takes the dir.
//!
//! A holder's touches look an hour old, and so does a lock whose process
//! died before its first touch, so a dead one is taken with no wait.

mod common;

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use ::io::dir::Opened;
use common::fault::{Op, World};
use common::{process, who, Scratch, OLD};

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

/// The lives so far, in order: each one's epoch and member id; and whether
/// one holds the dir now.
#[derive(Default)]
struct Lives {
    ended: Vec<(u64, [u8; 16])>,
    held: bool,
}

/// Checks an open against the lives before it.
fn check(o: &Opened, lives: &Lives, seed: u64) {
    let epoch = o.life.epoch();
    assert!(!lives.held, "seed {seed}: epoch {epoch} was taken while another life held the dir");
    for (before, member) in &lives.ended {
        assert!(epoch > *before, "seed {seed}: epoch {epoch} was taken after {before}");
        assert_eq!(o.life.member(), *member, "seed {seed}: epoch {epoch} has another member id than {before}");
        let r = o.retired.iter().find(|r| r.epoch() == *before);
        let r = r.unwrap_or_else(|| panic!("seed {seed}: epoch {epoch} was not given the folder of {before}"));
        let f = r.open(&format!("journal-{before}-1")).unwrap();
        let read = r.read_at(&f, 0, &mut [0; 256]).unwrap();
        assert_eq!(read, 100, "seed {seed}: epoch {epoch} read {read} of 100 of {before}");
    }
}

/// One starter: opens the dir under its fault, and as a life writes its
/// segment, stays a moment, and ends by a release or a crash.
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
        Op::Hold,
        Op::SyncDir,
        Op::List,
        Op::CreateDir,
    ];
    let mut draw = Draw(seed.wrapping_mul(1009) + u64::from(pid));
    let d = process(w, who(pid));
    d.touches_behind(OLD);
    thread::sleep(Duration::from_micros(draw.below(4000)));
    let op = OPS[usize::try_from(draw.below(12)).unwrap()];
    let name = ["*", "lock*", "takeover*"][usize::try_from(draw.below(3)).unwrap()];
    let pause = match draw.below(4) {
        0 => {
            d.crash_at(op, name);
            None
        }
        1 => None,
        _ => Some((d.pause(&[op], name), Duration::from_micros(draw.below(12_000)))),
    };
    let opened = thread::scope(|s| {
        let t = s.spawn(|| common::open(&d, dir));
        if let Some((p, long)) = pause {
            while !p.try_arrived() && !t.is_finished() {
                thread::sleep(Duration::from_micros(100));
            }
            thread::sleep(long);
            p.go();
        }
        t.join().unwrap()
    });
    if let Ok(o) = opened {
        let (epoch, member) = (o.life.epoch(), o.life.member());
        {
            let mut l = lives.lock().unwrap();
            check(&o, &l, seed);
            l.held = true;
        }
        std::fs::write(o.life.folder().join(format!("journal-{epoch}-1")), [0xab; 100]).unwrap();
        thread::sleep(Duration::from_micros(draw.below(3000)));
        let mut l = lives.lock().unwrap();
        l.held = false;
        l.ended.push((epoch, member));
        if draw.below(2) == 0 {
            w.kill(pid);
        }
        drop(l);
        if draw.below(2) == 0 {
            let _ = o.life.release();
        }
    }
    w.kill(pid);
    // Through the handle of the file read, so another's lock is not touched.
    if let Ok(mut f) = std::fs::File::options().read(true).write(true).open(dir.join("lock")) {
        let mut line = String::new();
        f.read_to_string(&mut line).unwrap();
        if line.starts_with(&format!("fero-lock 1 pid={pid} ")) {
            f.set_modified(SystemTime::now() - OLD).unwrap();
        }
    }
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
        let o = common::open(&last, &dir).unwrap_or_else(|e| panic!("seed {seed}: the last start: {e}"));
        let lives = lives.into_inner().unwrap();
        check(&o, &lives, seed);
        opens += lives.ended.len();
    }
    assert!(opens > usize::try_from(rounds).unwrap() * 2, "only {opens} lives in {rounds} rounds");
}
