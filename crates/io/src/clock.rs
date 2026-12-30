//! The one file of `io` (and of `node`) that reads a clock or random bytes
//! (spec/SHELL.md 2.10). Everything it hands out is a number, so no other
//! file names a clock's type; the wall (`tests/rules.rs`) holds it.
//!
//! Node gets ticks as numbers too: each `Tick` input carries the steady
//! clock in nanoseconds and the wall clock in milliseconds, so the kernel
//! never reads a clock and a replay reads the same ones.

use std::fs::File;
use std::io::{self, Read};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The steady clock's zero: its first reading in this process.
static ZERO: OnceLock<Instant> = OnceLock::new();

/// A span as whole nanoseconds, the most a `u64` holds past that.
fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// The steady clock: nanoseconds since its first reading in this process.
/// It never goes back.
#[must_use]
pub fn steady_ns() -> u64 {
    nanos(ZERO.get_or_init(Instant::now).elapsed())
}

/// The wall clock: nanoseconds since 1970. A clock set before 1970 reads 0.
#[must_use]
pub fn wall_ns() -> u64 {
    ns_of(SystemTime::now())
}

/// The wall clock: milliseconds since 1970.
#[must_use]
pub fn wall_ms() -> u64 {
    wall_ns() / 1_000_000
}

/// A time a file holds (its modified time, say), as nanoseconds since 1970;
/// 0 for a time before 1970. Reading a file's time reads no clock.
#[must_use]
pub fn ns_of(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, nanos)
}

/// Nanoseconds since 1970 as a time a file can hold.
#[must_use]
pub fn time_of(ns: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(ns)
}

/// 16 random bytes from `/dev/urandom`: once a life for `NodeOpts.seed`,
/// once a life for `NodeOpts.index_key` (SHELL 2.9), and once a root for its
/// id (spec/DISK.md 2.9).
///
/// # Errors
/// The read's error, when the file cannot be read.
pub fn random16() -> io::Result<[u8; 16]> {
    let mut out = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut out)?;
    Ok(out)
}

/// A server start's word: a random `u64`, drawn once at the start
/// (spec/DISK.md 2.1). Every name the start makes under `data/` carries it.
///
/// # Errors
/// As [`random16`].
pub fn word() -> io::Result<u64> {
    let [a, b, c, d, e, f, g, h, ..] = random16()?;
    Ok(u64::from_le_bytes([a, b, c, d, e, f, g, h]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_never_goes_back() {
        let a = steady_ns();
        let b = steady_ns();
        assert!(b >= a);
        std::thread::sleep(Duration::from_millis(2));
        assert!(steady_ns() >= b + 1_000_000);
    }

    #[test]
    fn wall_is_after_this_code_was_written() {
        // 2026-12-01 in milliseconds since 1970.
        assert!(wall_ms() > 1_795_000_000_000);
        assert_eq!(wall_ns() / 1_000_000 / 1000, wall_ms() / 1000);
    }

    #[test]
    fn a_file_time_goes_there_and_back() {
        for ns in [0, 1, 1_795_000_000_123_456_789, u64::from(u32::MAX)] {
            assert_eq!(ns_of(time_of(ns)), ns);
        }
        assert_eq!(ns_of(UNIX_EPOCH - Duration::from_secs(1)), 0);
    }

    #[test]
    fn random_bytes_differ() {
        assert_ne!(random16().unwrap(), random16().unwrap());
        assert_ne!(word().unwrap(), word().unwrap());
    }
}
