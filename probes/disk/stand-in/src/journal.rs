//! The journal writer: a round is always ready, and each form writes and
//! flushes it its own way.

use crate::segments::{Segments, HEAD, MARGIN, SEGMENT};
use crate::{must, noise, Form, Plan};
use nix::fcntl::{posix_fadvise, PosixFadviseAdvice};
use std::collections::BTreeSet;
use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// A round's rows.
const ROUND: u64 = 390 << 10;
/// The disk's block, as every common file system has it.
const BLOCK: u64 = 4 << 10;
/// The rounds `direct` has under way at a time.
const UNDER_WAY: usize = 2;

/// What a run did: when each round was down, and each flush's end and length.
/// Times are since the start.
#[derive(Default)]
pub struct Meter {
    downs: Vec<Duration>,
    flushes: Vec<(Duration, Duration)>,
    /// Segments dropped or written again to stay under the cap.
    trimmed: u64,
}

impl Meter {
    /// The reading in one line, which `table` reads back.
    pub fn line(&self, plan: &Plan, taped: u64) -> String {
        let secs = plan.reading.as_secs_f64();
        let bytes = self.downs.iter().filter(|&&d| plan.counts(d)).count() as u64 * ROUND;
        let mut took: Vec<Duration> = self.flushes.iter().filter(|f| plan.counts(f.0)).map(|f| f.1).collect();
        took.sort();
        let rate = |b: u64| b as f64 / secs / 1e6;
        let ms = |p| share(&took, p).as_secs_f64() * 1e3;
        format!(
            "{:<7} tape {:>3} journal {:.3} MB/s p50 {:.3} ms p99 {:.3} ms flushes {} taped {:.1} MB/s trimmed {}",
            plan.form.name(),
            plan.tape / 1_000_000,
            rate(bytes),
            ms(50),
            ms(99),
            took.len(),
            rate(taped),
            self.trimmed
        )
    }
}

/// The value that `p` in a hundred of the sorted `took` are at or below.
fn share(took: &[Duration], p: usize) -> Duration {
    took.get((took.len() * p).div_ceil(100).saturating_sub(1)).copied().unwrap_or_default()
}

/// The place of the next round.
struct Place {
    segs: Segments,
    seg: Arc<File>,
    at: u64,
    head: u64,
    /// The bytes a round takes in the file.
    step: u64,
    trimmed: u64,
}

impl Place {
    fn new(form: Form, mut segs: Segments) -> Place {
        // A direct write starts and ends at a block: the head has the first
        // block, and a round is filled up to a whole one. The filling is not
        // counted as journal bytes.
        let (head, step) =
            if form.past_cache() { (BLOCK, ROUND.next_multiple_of(BLOCK)) } else { (HEAD as u64, ROUND) };
        let (seg, _) = segs.next();
        Place { segs, seg, at: head, head, step, trimmed: 0 }
    }

    /// If this segment takes one more round.
    fn has_room(&self) -> bool {
        SEGMENT - self.at >= MARGIN
    }

    /// Goes to the next segment. Every round in the old one must be down
    /// first (spec/SHELL.md 2.3).
    fn switch(&mut self) {
        let (seg, trimmed) = self.segs.next();
        self.seg = seg;
        self.at = self.head;
        self.trimmed += u64::from(trimmed);
    }

    /// The next round's file and place in it. The next segment is asked for
    /// as soon as this one has no room for another round.
    fn take(&mut self) -> (Arc<File>, u64) {
        let at = self.at;
        self.at += self.step;
        if !self.has_room() {
            self.segs.ask();
        }
        (Arc::clone(&self.seg), at)
    }
}

pub fn run(plan: &Plan, segs: Segments, start: Instant) -> Meter {
    let place = Place::new(plan.form, segs);
    match plan.form {
        Form::Base | Form::Written => one_by_one(plan, place, start),
        Form::Early => early(plan, place, start),
        Form::Direct | Form::Both | Form::Through => direct(plan, place, start),
    }
}

/// One `fdatasync`: its end and its length.
fn flush(file: &File, start: Instant) -> (Duration, Duration) {
    let from = start.elapsed();
    must(file.sync_data(), "a journal flush");
    let end = start.elapsed();
    (end, end - from)
}

fn write(file: &File, at: u64, round: &[u8]) {
    must(file.write_all_at(round, at), "a journal write");
}

/// `base` and `written`: write a round, flush it, then the next.
fn one_by_one(plan: &Plan, mut place: Place, start: Instant) -> Meter {
    let round = noise(ROUND as usize);
    let mut meter = Meter::default();
    while start.elapsed() < plan.whole() {
        if !place.has_room() {
            place.switch();
        }
        let (file, at) = place.take();
        write(&file, at, &round);
        let f = flush(&file, start);
        meter.flushes.push(f);
        meter.downs.push(f.0);
    }
    meter.trimmed = place.trimmed;
    meter
}

/// `early`: while a flush runs on a second thread, the next round is written
/// and the system is asked to start moving it out. A flush counts only for
/// the round written before it began (`journal.2`).
fn early(plan: &Plan, mut place: Place, start: Instant) -> Meter {
    let round = noise(ROUND as usize);
    let mut meter = Meter::default();
    let (ask, asked) = channel::<Arc<File>>();
    let (tell, told) = channel();
    let flusher = thread::spawn(move || {
        for file in asked {
            if tell.send(flush(&file, start)).is_err() {
                return;
            }
        }
    });
    let (mut file, at) = place.take();
    write(&file, at, &round);
    while start.elapsed() < plan.whole() {
        must(ask.send(Arc::clone(&file)), "the flusher");
        // The first round of a new segment waits: the old one must be down.
        let ahead = place.has_room();
        if ahead {
            let (_, at) = place.take();
            write(&file, at, &round);
            start_moving(&file, at);
        }
        let f = must(told.recv(), "the flusher");
        meter.flushes.push(f);
        meter.downs.push(f.0);
        if !ahead {
            place.switch();
            let (next, at) = place.take();
            file = next;
            write(&file, at, &round);
        }
    }
    drop(ask);
    must(flusher.join().map_err(|_| "it panicked"), "the flusher");
    meter.trimmed = place.trimmed;
    meter
}

/// Asks the system to start write-back of a round. Linux does so for
/// DONTNEED and does not wait for it. `sync_file_range` says it more
/// plainly, but `nix` has no safe call for it.
fn start_moving(file: &File, at: u64) {
    let advice = PosixFadviseAdvice::POSIX_FADV_DONTNEED;
    must(posix_fadvise(file.as_fd(), at as i64, ROUND as i64, advice), "the start of a write-back");
}

/// Which rounds are down: one counts only when it and every one before it
/// are.
#[derive(Default)]
struct Order {
    /// Rounds handed out.
    taken: u64,
    /// Every round below this is down.
    down: u64,
    /// Rounds down with one before them still under way.
    waiting: BTreeSet<u64>,
}

impl Order {
    /// Round `n`'s flush ended. Gives how many rounds count from here on.
    fn ended(&mut self, n: u64) -> u64 {
        self.waiting.insert(n);
        let before = self.down;
        while self.waiting.remove(&self.down) {
            self.down += 1;
        }
        self.down - before
    }
}

struct Shared {
    place: Place,
    order: Order,
    meter: Meter,
}

/// `direct`, `both` and `through`: each thread takes the next round, writes
/// it past the page cache and flushes it, but `through`'s write is its flush.
fn direct(plan: &Plan, place: Place, start: Instant) -> Meter {
    let shared = Mutex::new(Shared { place, order: Order::default(), meter: Meter::default() });
    let ended = Condvar::new();
    thread::scope(|s| {
        for _ in 0..UNDER_WAY {
            s.spawn(|| direct_thread(plan, &shared, &ended, start));
        }
    });
    let mut s = shared.into_inner().unwrap_or_else(PoisonError::into_inner);
    s.meter.trimmed = s.place.trimmed;
    s.meter
}

fn direct_thread(plan: &Plan, shared: &Mutex<Shared>, ended: &Condvar, start: Instant) {
    let len = ROUND.next_multiple_of(BLOCK) as usize;
    let long = noise(len + BLOCK as usize);
    let round = lined_up(&long, len);
    let lock = || -> MutexGuard<'_, Shared> { shared.lock().unwrap_or_else(PoisonError::into_inner) };
    while start.elapsed() < plan.whole() {
        let mut s = lock();
        while !s.place.has_room() {
            if s.order.down == s.order.taken {
                s.place.switch();
            } else {
                s = ended.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
        }
        let n = s.order.taken;
        s.order.taken += 1;
        let (file, at) = s.place.take();
        drop(s);
        let f = if plan.form == Form::Through {
            // The write is down when it returns, and is the flush measured.
            let from = start.elapsed();
            write(&file, at, round);
            let end = start.elapsed();
            (end, end - from)
        } else {
            write(&file, at, round);
            flush(&file, start)
        };
        let mut s = lock();
        s.meter.flushes.push(f);
        // The clock is read under the lock, so it is never before the end of
        // an earlier round.
        let down = start.elapsed();
        for _ in 0..s.order.ended(n) {
            s.meter.downs.push(down);
        }
        drop(s);
        ended.notify_all();
    }
}

/// `len` bytes of `long` from its first byte at a block's edge in memory,
/// which O_DIRECT asks for.
fn lined_up(long: &[u8], len: usize) -> &[u8] {
    let from = long.as_ptr().addr().wrapping_neg() % BLOCK as usize;
    &long[from..from + len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_counts_only_with_every_one_before_it() {
        let mut o = Order::default();
        assert_eq!(o.ended(1), 0);
        assert_eq!(o.ended(2), 0);
        assert_eq!(o.ended(0), 3);
        assert_eq!(o.ended(3), 1);
    }

    #[test]
    fn a_buffer_starts_at_a_block_wherever_the_vec_does() {
        let len = 8192;
        let long = noise(len + 2 * BLOCK as usize);
        for skip in [0, 1, 16, 4095] {
            let b = lined_up(&long[skip..], len);
            assert_eq!((b.as_ptr().addr() % BLOCK as usize, b.len()), (0, len));
        }
    }

    #[test]
    fn a_share_is_a_value_that_was_read() {
        let took: Vec<Duration> = (1..=200).map(Duration::from_millis).collect();
        assert_eq!(share(&took, 50), Duration::from_millis(100));
        assert_eq!(share(&took, 99), Duration::from_millis(198));
        assert_eq!(share(&took[..1], 99), Duration::from_millis(1));
        assert_eq!(share(&[], 50), Duration::ZERO);
    }
}
