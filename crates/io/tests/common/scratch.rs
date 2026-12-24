//! What every test of a real dir shares, its own file so the addon's
//! timed reading takes it too (`crates/node/tests/idle.rs`): a scratch
//! folder, and the lease table's dials.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ::io::lease::Dials;

/// The lease table's dials: a lease of 300 ms, a touch each 15 ms, a poll
/// each 5 ms (SHELL 2.4).
pub const DIALS: Dials = Dials { lease_ns: 300_000_000, touch_ns: 15_000_000, poll_ns: 5_000_000 };

/// A fresh empty folder, removed when dropped.
#[derive(Debug)]
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Scratch {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("io-lease-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
