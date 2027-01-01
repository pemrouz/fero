//! What every test of a real dir shares, its own file so the addon's
//! timed reading takes it too (`crates/node/tests/idle.rs`): a scratch
//! folder, and the lease table's dials.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ::io::lease::Dials;

/// The lease table's dials: a lease of 300 ms, a touch each 15 ms, a poll
/// each 5 ms (SHELL 2.4), no group asked for, and 1 s for a turn, which a
/// server on a busy box takes in time.
pub const DIALS: Dials = Dials {
    lease_ns: 300_000_000,
    touch_ns: 15_000_000,
    poll_ns: 5_000_000,
    settle_ns: u64::MAX,
    turn_ns: 1_000_000_000,
};

/// A fresh empty folder, removed when dropped, in a folder of its own, so
/// the store beside it (`objects`, spec/HEAL.md 2.3) is its own too.
#[derive(Debug)]
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Scratch {
        Scratch::cluster(1).pop().unwrap()
    }

    /// The dirs of `n` servers of one box, `m0` to `m<n-1>` of one fresh
    /// folder, as the product lays them out: one store beside them.
    pub fn cluster(n: usize) -> Vec<Scratch> {
        static N: AtomicU32 = AtomicU32::new(0);
        let k = N.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("io-lease-{}-{k}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        (0..n)
            .map(|m| {
                let dir = root.join(format!("m{m}"));
                fs::create_dir_all(&dir).unwrap();
                Scratch(dir)
            })
            .collect()
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    /// Its dir goes, and the folder too once no other dir is left in it.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        let Some(root) = self.0.parent() else { return };
        let others = fs::read_dir(root).map(|r| r.flatten().any(|e| e.file_name() != "objects")).unwrap_or(false);
        if !others {
            let _ = fs::remove_dir_all(root);
        }
    }
}

/// The store's file beside `dir` for `name` of `project`, there once it is
/// founded.
pub fn id_file(dir: &Path, project: &str, name: &str) -> PathBuf {
    let objects = dir.parent().unwrap_or(dir).join("objects");
    objects.join(format!("id-{}", ::io::store::name_hash(project, name)))
}

/// The id the store beside `dir` holds for `name` of `project`: the one
/// founded (spec/HEAL.md 2.3; SHAPES 6.12's object).
pub fn founded(dir: &Path, project: &str, name: &str) -> [u8; 16] {
    let file = id_file(dir, project, name);
    let bytes = fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    wire::ids::read_store_id(&bytes).expect("a store object reads").id
}
