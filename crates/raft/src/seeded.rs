// Licensed under the Apache License, Version 2.0. See the LICENSE and NOTICE
// files of this crate.

//! A seeded random source for the port's election timeouts, and a `Config`
//! that holds one. Not a Go file: etcd draws its timeouts from Go's global
//! source, while a host that must replay a run gives each copy a seed, so a
//! replay draws the same timeouts (spec/SHELL.md 1.2).
//!
//! The generator is splitmix64, as the simulator's election jitter is. The
//! port's `Rand` takes `&self` and must be `Send + Sync`, so the state is
//! an `AtomicU64`, which one thread touches.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::raft::{Config, Rand, RandRef, ReadOnlyOption};

/// splitmix64's step.
const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

/// splitmix64's mix of one state.
#[must_use]
pub fn mix(x: u64) -> u64 {
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A seeded generator: splitmix64 from its seed.
#[derive(Debug)]
pub struct Seeded(AtomicU64);

impl Seeded {
    /// A generator whose first state is `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Seeded {
        Seeded(AtomicU64::new(seed))
    }
}

impl Rand for Seeded {
    fn intn(&self, n: i64) -> i64 {
        let x = self.0.load(Ordering::Relaxed).wrapping_add(STEP);
        self.0.store(x, Ordering::Relaxed);
        // The port asks with n > 0; a smaller n is read as 1, so the answer
        // is 0, never a panic.
        let n = u64::try_from(n).unwrap_or(1).max(1);
        i64::try_from(mix(x) % n).unwrap_or(0)
    }
}

/// The port's random source, seeded.
#[must_use]
pub fn source(seed: u64) -> RandRef {
    Arc::new(Seeded::new(seed))
}

/// A `Config` over `storage` with Raft id `id`, its random source seeded
/// by `seed`, and every other field as etcd's zero values give it (the
/// timeouts 0, so `validate` refuses it until the host sets them; the
/// logger `None`, the port's `DiscardLogger`). The host sets the fields it
/// wants one by one, so it never names the source.
#[must_use]
pub fn config<S: crate::storage::Storage>(id: u64, storage: S, seed: u64) -> Config<S> {
    Config {
        id,
        election_tick: 0,
        heartbeat_tick: 0,
        storage,
        applied: 0,
        async_storage_writes: false,
        max_size_per_msg: 0,
        max_committed_size_per_ready: 0,
        max_uncommitted_entries_size: 0,
        max_inflight_msgs: 0,
        max_inflight_bytes: 0,
        check_quorum: false,
        pre_vote: false,
        read_only_option: ReadOnlyOption::ReadOnlySafe,
        logger: None,
        rand: source(seed),
        disable_proposal_forwarding: false,
        disable_conf_change_validation: false,
        step_down_on_removal: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{config, mix, Seeded};
    use crate::raft::Rand;
    use crate::storage::MemoryStorage;

    #[test]
    fn the_same_seed_draws_the_same_numbers_and_each_is_below_n() {
        let (a, b) = (Seeded::new(7), Seeded::new(7));
        let draws: alloc::vec::Vec<i64> = (0..100).map(|_| a.intn(10)).collect();
        assert_eq!(draws, (0..100).map(|_| b.intn(10)).collect::<alloc::vec::Vec<_>>());
        assert!(draws.iter().all(|&d| (0..10).contains(&d)));
        assert!(draws.iter().any(|&d| d != draws[0]), "the draws move");
        let c = Seeded::new(8);
        assert_ne!(draws, (0..100).map(|_| c.intn(10)).collect::<alloc::vec::Vec<_>>());
        // An n the port never gives is read as 1.
        assert_eq!(Seeded::new(1).intn(0), 0);
        assert_eq!(Seeded::new(1).intn(-5), 0);
    }

    #[test]
    fn the_mix_is_splitmix64() {
        // splitmix64 from state 0: the first output is the mix of the step.
        assert_eq!(mix(0x9e37_79b9_7f4a_7c15), 0xe220_a839_7b1d_cdaf);
    }

    #[test]
    fn a_config_holds_the_seeded_source_and_etcd_s_zero_values() {
        let c = config(3, MemoryStorage::new(), 7);
        assert_eq!((c.id, c.election_tick, c.heartbeat_tick, c.applied), (3, 0, 0, 0));
        assert!(c.logger.is_none());
        assert_eq!(c.rand.intn(1000), Seeded::new(7).intn(1000));
    }
}
