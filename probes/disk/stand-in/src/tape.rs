//! The tape writer: 64 KiB at a time, never flushed, at a fixed rate.

use crate::{must, noise, Plan};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const PIECE: u64 = 64 << 10;

/// The tape's file, or none at rate 0.
pub fn open(plan: &Plan, folder: &Path) -> Option<File> {
    let new = || OpenOptions::new().write(true).create_new(true).open(folder.join("tape"));
    (plan.tape > 0).then(|| must(new(), "the tape's file"))
}

/// Writes to the run's end. Gives the bytes written inside the reading. Each
/// piece has a set time, so a tape that was held up writes what it owes at
/// once, as a recorder with a full queue does.
pub fn run(plan: &Plan, file: &File, start: Instant) -> u64 {
    let piece = noise(PIECE as usize);
    let mut inside = 0;
    for n in 0u64.. {
        let due = Duration::from_nanos((u128::from(n * PIECE) * 1_000_000_000 / u128::from(plan.tape)) as u64);
        if due >= plan.whole() || start.elapsed() >= plan.whole() {
            break;
        }
        thread::sleep(due.saturating_sub(start.elapsed()));
        must(file.write_all_at(&piece, n * PIECE), "a tape write");
        if plan.counts(start.elapsed()) {
            inside += PIECE;
        }
    }
    inside
}
