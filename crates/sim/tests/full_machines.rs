//! The full-stack world's machines as a set that changes (spec/HEAL.md
//! 5.1), under the Rust driver: each change a seed plans reaches the world,
//! and on today's Node, which heals nothing, each configuration that
//! changes its machines is red by its own monitor on every seed 1 to 20,
//! no other monitor red first, under both thread settings.

use core::panic::AssertUnwindSafe;
use sim::exec::{Change, Exec};
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};
use sim::full_threads::Setting;
use std::panic::catch_unwind;

/// A seed of `cfg` run whole in a fresh world under `setting`: the world
/// after, and the first monitor's red text, if any. The red is not
/// printed; the tests of this file run one at a time ([`each`]), so no
/// other test's is lost.
fn run(cfg: FullConfig, setting: Setting, seed: u64) -> (Exec<FullWorld>, Option<String>) {
    let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
    e.world_mut().set_threads(setting);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
    std::panic::set_hook(hook);
    let red = r.err().map(|p| {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    });
    (e, red)
}

/// The planned kill: its machine and its tick.
fn kill(e: &Exec<FullWorld>) -> (u32, u32) {
    e.world()
        .machines
        .changes_planned()
        .iter()
        .find_map(|c| match *c {
            Change::Kill { server, at } => Some((server, at)),
            Change::Start { .. } => None,
        })
        .expect("a kill is planned")
}

/// The three configurations' checks, one after another, under each
/// setting.
#[test]
fn each() {
    for setting in [Setting::Group, Setting::One] {
        grow_is_red_by_voters_at_tick_0(setting);
        heal_is_red_by_voters_at_the_seed_s_end(setting);
        wipe_is_red_by_new_peer_at_the_first_raft_message_to_or_from_the_new_machine(setting);
    }
}

fn grow_is_red_by_voters_at_tick_0(setting: Setting) {
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::GROW, setting, seed);
        let red = red.unwrap_or_default();
        assert!(red.starts_with("monitor: voters: machine 0's copies hold voter 2,"), "seed {seed}: {red}");
        assert_eq!((e.now(), e.world().life(1), e.world().life(2)), (0, 0, 0), "seed {seed}: machines 1 and 2 wait");
    }
}

fn heal_is_red_by_voters_at_the_seed_s_end(setting: Setting) {
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::HEAL, setting, seed);
        let red = red.unwrap_or_default();
        let (victim, at) = kill(&e);
        assert!(red.starts_with("monitor: voters: at the end "), "seed {seed}: {red}");
        assert!(red.ends_with(&format!("the peer of machine {victim}, killed for good")), "seed {seed}: {red}");
        // The heal restarted every machine down but the one killed for good.
        assert!(e.world().machines.is_gone(victim) && !e.is_up(victim), "seed {seed}: killed at tick {at}");
        assert!((0..4).all(|k| k == victim || e.is_up(k)), "seed {seed}");
    }
}

fn wipe_is_red_by_new_peer_at_the_first_raft_message_to_or_from_the_new_machine(setting: Setting) {
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::WIPE, setting, seed);
        let red = red.unwrap_or_default();
        let (victim, at) = kill(&e);
        let want = format!("monitor: new-peer: peer {} is machine {victim}'s, and machine ", victim + 1);
        assert!(red.starts_with(&want) && red.contains("machine 3"), "seed {seed}: {red}");
        assert_eq!(e.world().machines.name(3), victim);
        let life = e.world().life(3);
        assert!(life >= 1 && e.now() > at + 2, "seed {seed}: machine 3 started a crash's length after the kill");
        // Its dir was wiped: its first life starts with an empty journal, at
        // chain 1, and the journal holds a segment for each of its own
        // lives and no other.
        let firsts = e.world().journal(3).firsts();
        let lives = usize::try_from(life).expect("a life count fits a usize");
        assert_eq!((firsts.first().copied(), firsts.len()), (Some(1), lives), "seed {seed}: machine 3's journal");
    }
}
